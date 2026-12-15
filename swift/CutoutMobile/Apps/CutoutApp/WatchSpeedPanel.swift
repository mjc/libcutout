import SwiftUI

struct WatchSpeedPanel: View {
    let frame: WatchSnapshot
    var marginLabel: String? = nil
    var batteryLabel = "Battery"

    var body: some View {
        GeometryReader { geo in
            let side = min(geo.size.width * 0.76, geo.size.height * 0.77)
            VStack(spacing: 0) {
                HStack {
                    Image(systemName: frame.recording ? "record.circle.fill" : "clock")
                        .foregroundStyle(frame.recording ? Color.orange : Color.secondary)
                    Text(frame.duration ?? "—")
                    Spacer()
                }.font(.caption2)
                ZStack {
                    let ring = Circle().trim(from: 0, to: 0.69)
                    ring.stroke(Color.gray.opacity(0.45), style: .init(lineWidth: 7, lineCap: .round))
                        .rotationEffect(.degrees(146))
                    if let speed = frame.speed {
                        Circle().trim(from: 0, to: 0.69 * min(abs(speed) / (frame.unit == "mph" ? 40 : 65), 1))
                            .stroke(Color.orange, style: .init(lineWidth: 7, lineCap: .round))
                            .rotationEffect(.degrees(146))
                    }
                    VStack(spacing: 0) {
                        Text(frame.speed?.formatted(.number.precision(.fractionLength(0))) ?? "—")
                            .font(.system(size: side * 0.48, weight: .bold, design: .rounded))
                            .monospacedDigit()
                        Text(frame.unit).foregroundStyle(Color.orange).font(.caption)
                    }.frame(width: side * 0.8)
                }.frame(width: side, height: side).frame(height: side * 0.81, alignment: .top)
                Spacer(minLength: 0)
                HStack {
                    readout(
                        frame.margin.map { $0.formatted(.number.precision(.fractionLength(0...1))) + "%" },
                        marginLabel ?? frame.marginName + " margin", Color.orange)
                    Divider()
                    readout(frame.battery.map { "\($0)%" }, batteryLabel, Color.green)
                }.frame(height: geo.size.height * 0.24)
            }.lineLimit(1).minimumScaleFactor(0.55)
        }
    }

    private func readout(_ value: String?, _ name: String, _ color: Color) -> some View {
        VStack(spacing: 0) {
            Text(value ?? "—").font(.title3.bold()).foregroundStyle(color)
            Text(name).font(.caption2).foregroundStyle(.secondary)
        }.frame(maxWidth: .infinity).accessibilityElement(children: .combine)
    }
}
