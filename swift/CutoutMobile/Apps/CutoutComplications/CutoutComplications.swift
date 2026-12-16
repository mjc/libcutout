import SwiftUI
import WidgetKit

private struct RideEntry: TimelineEntry {
    let date: Date
    let snapshot: WatchSnapshot?
    var current: WatchSnapshot? {
        guard let snapshot, snapshot.fresh(at: date), [.live, .charging].contains(snapshot.state) else { return nil }
        return snapshot
    }
    var observed: WatchSnapshot? {
        guard let snapshot, snapshot.hasObservedComplicationValue else { return nil }
        return snapshot
    }
}

private struct RideProvider: TimelineProvider {
    private let refreshInterval: TimeInterval = 60 * 60

    func placeholder(in context: Context) -> RideEntry {
        RideEntry(date: .now, snapshot: nil)
    }

    private func entry() -> RideEntry {
        let data = UserDefaults(suiteName: WatchSnapshot.group)?.data(forKey: WatchSnapshot.key)
        return RideEntry(date: .now, snapshot: data.flatMap { WatchSnapshot.receive($0, after: nil, at: .now) })
    }

    func getSnapshot(in context: Context, completion: @escaping (RideEntry) -> Void) {
        completion(entry())
    }

    func getTimeline(in context: Context, completion: @escaping (Timeline<RideEntry>) -> Void) {
        let first = entry()
        var entries = [first]
        if let frame = first.current {
            entries.append(RideEntry(date: frame.expires, snapshot: frame))
        }
        completion(Timeline(entries: entries, policy: .after(.now.addingTimeInterval(refreshInterval))))
    }
}

private enum Instrument: String, CaseIterable {
    case battery = "Battery"
    case margin = "Headroom"
    case speed = "Speed"
    case time = "Ride time"

    func value(_ frame: WatchSnapshot) -> String {
        switch self {
        case .battery: frame.battery.map { "\($0)%" } ?? "—"
        case .margin: frame.margin.map { $0.formatted(.number.precision(.fractionLength(0))) + "%" } ?? "—"
        case .speed: frame.speed.map { $0.formatted(.number.precision(.fractionLength(0))) + " " + frame.unit } ?? "—"
        case .time: frame.duration ?? "—"
        }
    }
}

private enum WatchHorizonPalette {
    static let canvas = Color(red: 0x12 / 255.0, green: 0x10 / 255.0, blue: 0x19 / 255.0)
    static let card = Color(red: 0x19 / 255.0, green: 0x19 / 255.0, blue: 0x1B / 255.0)
    static let gold = Color(red: 0xFF / 255.0, green: 0xAC / 255.0, blue: 0x76 / 255.0)
    static let blue = Color(red: 0x91 / 255.0, green: 0xD9 / 255.0, blue: 0xFF / 255.0)
    static let green = Color(red: 0x69 / 255.0, green: 0xE7 / 255.0, blue: 0xD0 / 255.0)
    static let gray = Color(red: 0xC4 / 255.0, green: 0xBC / 255.0, blue: 0xCF / 255.0)
    static let white = Color(red: 0xFF / 255.0, green: 0xF6 / 255.0, blue: 0xEC / 255.0)
}

private struct ComplicationView: View {
    @Environment(\.widgetFamily) private var family
    let entry: RideEntry
    let instrument: Instrument

    var body: some View {
        Group {
            if let frame = entry.current {
                switch family {
                case .accessoryInline:
                    Text("CutOut \(instrument.value(frame))")
                case .accessoryCorner:
                    Text(instrument.value(frame)).widgetCurvesContent()
                        .foregroundStyle(accentColor)
                        .widgetLabel { Text(instrument.rawValue) }
                case .accessoryCircular:
                    VStack(spacing: 0) {
                        Text(instrument.value(frame)).bold()
                            .foregroundStyle(accentColor)
                        Text(instrument.rawValue).font(.caption2)
                            .foregroundStyle(WatchHorizonPalette.gray)
                    }.widgetAccentable()
                default:
                    VStack(alignment: .leading, spacing: 2) {
                        HStack {
                            Text("CutOut").foregroundStyle(WatchHorizonPalette.gold)
                            Spacer()
                            Text(frame.sent, style: .time).foregroundStyle(WatchHorizonPalette.gray)
                        }
                        HStack {
                            Text(Instrument.speed.value(frame)).bold()
                                .foregroundStyle(WatchHorizonPalette.white)
                            Spacer()
                            Text(Instrument.battery.value(frame))
                                .foregroundStyle(WatchHorizonPalette.green)
                        }
                        Text("\(frame.marginName) margin \(Instrument.margin.value(frame))")
                            .foregroundStyle(WatchHorizonPalette.blue)
                    }
                }
            } else if let frame = entry.observed {
                switch family {
                case .accessoryInline:
                    Text("Last \(instrument.value(frame))")
                case .accessoryCorner:
                    Text(instrument.value(frame)).widgetCurvesContent()
                        .foregroundStyle(accentColor)
                        .widgetLabel { Text("Last \(instrument.rawValue)") }
                case .accessoryCircular:
                    VStack(spacing: 0) {
                        Text(instrument.value(frame)).bold()
                            .foregroundStyle(accentColor)
                        Text("Last").font(.caption2)
                            .foregroundStyle(WatchHorizonPalette.gray)
                    }.widgetAccentable()
                default:
                    VStack(alignment: .leading, spacing: 2) {
                        HStack {
                            Text("CutOut").foregroundStyle(WatchHorizonPalette.gold)
                            Spacer()
                            Text(frame.sent, style: .relative).foregroundStyle(WatchHorizonPalette.gray)
                        }
                        Text("Last observed").font(.caption).foregroundStyle(WatchHorizonPalette.gray)
                        HStack {
                            Text(Instrument.speed.value(frame)).bold()
                                .foregroundStyle(WatchHorizonPalette.white)
                            Spacer()
                            Text(Instrument.battery.value(frame))
                                .foregroundStyle(WatchHorizonPalette.green)
                        }
                        Text("\(frame.marginName) margin \(Instrument.margin.value(frame))")
                            .foregroundStyle(WatchHorizonPalette.blue)
                    }
                }
            } else if family == .accessoryRectangular {
                VStack(alignment: .leading, spacing: 2) {
                    Text("CutOut").foregroundStyle(WatchHorizonPalette.gold)
                    Text("No recent data").foregroundStyle(WatchHorizonPalette.white)
                    if let last = entry.snapshot {
                        Text(last.sent, style: .time).foregroundStyle(WatchHorizonPalette.gray)
                    }
                }
            } else {
                Label("CutOut —", systemImage: "bolt.slash")
                    .foregroundStyle(WatchHorizonPalette.gray)
            }
        }
        .lineLimit(1).minimumScaleFactor(0.5)
        .containerBackground(
            family == .accessoryRectangular ? WatchHorizonPalette.card : WatchHorizonPalette.canvas,
            for: .widget
        )
    }

    private var accentColor: Color {
        switch instrument {
        case .battery: WatchHorizonPalette.green
        case .margin: WatchHorizonPalette.blue
        case .speed, .time: WatchHorizonPalette.gold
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

@main
struct CutoutComplications: WidgetBundle {
    var body: some Widget {
        BatteryWidget()
        MarginWidget()
        SpeedWidget()
        TimeWidget()
    }
}
