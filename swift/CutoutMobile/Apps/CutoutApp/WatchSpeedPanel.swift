import SwiftUI

private enum WatchPanelPalette {
    static let canvas = Color(red: 0x12 / 255, green: 0x10 / 255, blue: 0x19 / 255)
    static let ink = Color(red: 0xFF / 255, green: 0xF5 / 255, blue: 0xE8 / 255)
    static let mutedInk = Color(red: 0x9C / 255, green: 0x8F / 255, blue: 0xA8 / 255)
    static let peach = Color(red: 0xFF / 255, green: 0xAD / 255, blue: 0x83 / 255)
    static let mint = Color(red: 0x7D / 255, green: 0xE2 / 255, blue: 0xB8 / 255)
    static let amber = Color(red: 0xF5 / 255, green: 0xB7 / 255, blue: 0x31 / 255)
    static let coral = Color(red: 0xFF / 255, green: 0x6B / 255, blue: 0x6B / 255)
    static let barTrack = Color(red: 0x24 / 255, green: 0x1D / 255, blue: 0x2D / 255)
}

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
                        .foregroundStyle(frame.recording ? WatchPanelPalette.peach : WatchPanelPalette.mutedInk)
                    Text(frame.duration ?? "—")
                    Spacer()
                }.font(.caption2)
                ZStack {
                    let ring = Circle().trim(from: 0, to: 0.69)
                    ring.stroke(WatchPanelPalette.barTrack, style: .init(lineWidth: 7, lineCap: .round))
                        .rotationEffect(.degrees(146))
                    if let speed = frame.speed {
                        Circle().trim(from: 0, to: 0.69 * min(abs(speed) / (frame.unit == "mph" ? 40 : 65), 1))
                            .stroke(WatchPanelPalette.peach, style: .init(lineWidth: 7, lineCap: .round))
                            .rotationEffect(.degrees(146))
                    }
                    VStack(spacing: 0) {
                        Text(frame.speed?.formatted(.number.precision(.fractionLength(0))) ?? "—")
                            .font(.system(size: side * 0.48, weight: .bold, design: .rounded))
                            .monospacedDigit()
                        Text(frame.unit).foregroundStyle(WatchPanelPalette.peach).font(.caption)
                    }.frame(width: side * 0.8)
                }.frame(width: side, height: side).frame(height: side * 0.81, alignment: .top)
                Spacer(minLength: 0)
                HStack {
                    readout(
                        frame.margin.map { $0.formatted(.number.precision(.fractionLength(0...1))) + "%" },
                        marginLabel ?? frame.marginName + " margin", WatchPanelPalette.peach)
                    Divider()
                    readout(frame.battery.map { "\($0)%" }, batteryLabel, WatchPanelPalette.mint)
                }.frame(height: geo.size.height * 0.24)
            }.lineLimit(1).minimumScaleFactor(0.55)
                .foregroundStyle(WatchPanelPalette.ink)
                .background(WatchPanelPalette.canvas)
        }
    }

    private func readout(_ value: String?, _ name: String, _ color: Color) -> some View {
        VStack(spacing: 0) {
            Text(value ?? "—").font(.title3.bold()).foregroundStyle(color)
            Text(name).font(.caption2).foregroundStyle(.secondary)
        }.frame(maxWidth: .infinity).accessibilityElement(children: .combine)
    }
}
