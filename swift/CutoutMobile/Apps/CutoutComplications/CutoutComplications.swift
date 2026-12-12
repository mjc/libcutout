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
        guard let snapshot,
            snapshot.speed != nil || snapshot.battery != nil || snapshot.margin != nil
                || snapshot.voltage != nil || snapshot.current != nil || snapshot.watts != nil
        else { return nil }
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
                        .widgetLabel { Text(instrument.rawValue) }
                case .accessoryCircular:
                    VStack(spacing: 0) {
                        Text(instrument.value(frame)).bold()
                        Text(instrument.rawValue).font(.caption2)
                    }.widgetAccentable()
                default:
                    VStack(alignment: .leading) {
                        HStack {
                            Text("CutOut").foregroundStyle(.yellow)
                            Spacer()
                            Text(frame.sent, style: .time)
                        }
                        HStack {
                            Text(Instrument.speed.value(frame)).bold()
                            Spacer()
                            Text(Instrument.battery.value(frame)).foregroundStyle(.green)
                        }
                        Text("\(frame.marginName) margin \(Instrument.margin.value(frame))").foregroundStyle(.cyan)
                    }
                }
            } else if let frame = entry.observed {
                switch family {
                case .accessoryInline:
                    Text("Last \(instrument.value(frame))")
                case .accessoryCorner:
                    Text(instrument.value(frame)).widgetCurvesContent()
                        .widgetLabel { Text("Last \(instrument.rawValue)") }
                case .accessoryCircular:
                    VStack(spacing: 0) {
                        Text(instrument.value(frame)).bold()
                        Text("Last").font(.caption2)
                    }.widgetAccentable()
                default:
                    VStack(alignment: .leading) {
                        HStack {
                            Text("CutOut").foregroundStyle(.yellow)
                            Spacer()
                            Text(frame.sent, style: .relative)
                        }
                        Text("Last observed").font(.caption).foregroundStyle(.secondary)
                        HStack {
                            Text(Instrument.speed.value(frame)).bold()
                            Spacer()
                            Text(Instrument.battery.value(frame)).foregroundStyle(.green)
                        }
                        Text("\(frame.marginName) margin \(Instrument.margin.value(frame))").foregroundStyle(.cyan)
                    }
                }
            } else if family == .accessoryRectangular {
                VStack(alignment: .leading) {
                    Text("CutOut").foregroundStyle(.yellow)
                    Text("No recent data")
                    if let last = entry.snapshot { Text(last.sent, style: .time).foregroundStyle(.secondary) }
                }
            } else {
                Label("CutOut —", systemImage: "bolt.slash")
            }
        }
        .lineLimit(1).minimumScaleFactor(0.5)
        .containerBackground(.black, for: .widget)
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
