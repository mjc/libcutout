import CutoutMobile
import SwiftUI

struct DeviceGlyph: View {
    let row: DevicePickerRow

    var body: some View {
        GeometryReader { proxy in
            let size = proxy.size
            let side = min(proxy.size.width, proxy.size.height)
            let line = max(2, side * 0.08)

            ZStack {
                switch row.glyphKind {
                case .electricUnicycle:
                    EucGlyph(color: RideHorizonTheme.peach, lineWidth: line, size: size)
                case .onewheel:
                    OnewheelGlyph(
                        color: RideHorizonTheme.peach, accent: RideHorizonTheme.mint, lineWidth: line, size: size)
                case .scooter:
                    ScooterGlyph(color: RideHorizonTheme.mint, lineWidth: line, size: size)
                case .hoverboard:
                    HoverboardGlyph(
                        color: Color(red: 0xC2 / 255, green: 0x9C / 255, blue: 0xFF / 255),
                        lineWidth: line, size: size)
                case .systemSymbol:
                    Circle()
                        .fill(RideHorizonTheme.secondaryButtonFill)
                    Image(systemName: row.symbolName)
                        .font(.system(size: side * 0.42, weight: .bold))
                        .foregroundStyle(RideHorizonTheme.peach)
                }
            }
            .frame(width: proxy.size.width, height: proxy.size.height)
        }
    }
}

struct EucGlyph: View {
    let color: Color
    let lineWidth: CGFloat
    let size: CGSize

    var body: some View {
        let side = min(size.width, size.height)
        ZStack {
            Circle()
                .fill(Color(red: 0x1E / 255, green: 0x19 / 255, blue: 0x29 / 255))
            Circle()
                .stroke(Color(red: 0x68 / 255, green: 0x60 / 255, blue: 0x72 / 255), lineWidth: lineWidth * 0.7)
            Circle()
                .fill(Color(red: 0x12 / 255, green: 0x10 / 255, blue: 0x19 / 255))
                .frame(width: side * 0.23, height: side * 0.23)
            RoundedRectangle(cornerRadius: side * 0.08)
                .fill(color)
                .frame(width: side * 0.38, height: side * 0.76)
                .overlay(alignment: .top) {
                    RoundedRectangle(cornerRadius: side * 0.035)
                        .fill(RideHorizonTheme.ink)
                        .frame(width: side * 0.20, height: side * 0.11)
                        .padding(.top, side * 0.11)
                }
                .overlay(alignment: .bottom) {
                    RoundedRectangle(cornerRadius: side * 0.025)
                        .fill(Color(red: 0xFF / 255, green: 0x7D / 255, blue: 0x6E / 255))
                        .frame(width: side * 0.12, height: side * 0.12)
                        .padding(.bottom, side * 0.07)
                }
        }
        .frame(width: size.width, height: size.height)
    }
}

struct OnewheelGlyph: View {
    let color: Color
    let accent: Color
    let lineWidth: CGFloat
    let size: CGSize

    var body: some View {
        let side = min(size.width, size.height)
        ZStack {
            Capsule()
                .fill(accent)
                .frame(width: side * 0.95, height: side * 0.18)
                .overlay {
                    Capsule().stroke(RideHorizonTheme.ink.opacity(0.6), lineWidth: lineWidth * 0.45)
                }
                .offset(y: -side * 0.04)
            Circle()
                .fill(Color(red: 0x1E / 255, green: 0x19 / 255, blue: 0x29 / 255))
                .frame(width: side * 0.46, height: side * 0.46)
                .overlay { Circle().stroke(color, lineWidth: lineWidth * 0.65) }
            Capsule()
                .fill(color)
                .frame(width: side * 0.72, height: side * 0.09)
                .offset(y: -side * 0.17)
        }
        .frame(width: size.width, height: size.height)
    }
}

struct ScooterGlyph: View {
    let color: Color
    let lineWidth: CGFloat
    let size: CGSize

    var body: some View {
        let side = min(size.width, size.height)
        ZStack {
            Circle()
                .stroke(color, lineWidth: lineWidth * 0.85)
                .frame(width: side * 0.23, height: side * 0.23)
                .offset(x: -side * 0.30, y: side * 0.22)
            Circle()
                .stroke(color, lineWidth: lineWidth * 0.85)
                .frame(width: side * 0.23, height: side * 0.23)
                .offset(x: side * 0.32, y: side * 0.22)
            Path { path in
                path.move(to: CGPoint(x: side * 0.20, y: side * 0.29))
                path.addLine(to: CGPoint(x: side * 0.48, y: side * 0.74))
                path.addLine(to: CGPoint(x: side * 0.75, y: side * 0.74))
                path.move(to: CGPoint(x: side * 0.48, y: side * 0.74))
                path.addLine(to: CGPoint(x: side * 0.26, y: side * 0.74))
                path.move(to: CGPoint(x: side * 0.20, y: side * 0.29))
                path.addLine(to: CGPoint(x: side * 0.34, y: side * 0.29))
            }
            .stroke(color, style: StrokeStyle(lineWidth: lineWidth, lineCap: .round, lineJoin: .round))
            .frame(width: side, height: side)
        }
        .frame(width: size.width, height: size.height)
    }
}

struct HoverboardGlyph: View {
    let color: Color
    let lineWidth: CGFloat
    let size: CGSize

    var body: some View {
        let side = min(size.width, size.height)
        ZStack {
            HStack(spacing: side * 0.31) {
                Circle()
                    .fill(Color(red: 0x1E / 255, green: 0x19 / 255, blue: 0x29 / 255))
                    .frame(width: side * 0.25, height: side * 0.25)
                    .overlay { Circle().stroke(color, lineWidth: lineWidth * 0.75) }
                Circle()
                    .fill(Color(red: 0x1E / 255, green: 0x19 / 255, blue: 0x29 / 255))
                    .frame(width: side * 0.25, height: side * 0.25)
                    .overlay { Circle().stroke(color, lineWidth: lineWidth * 0.75) }
            }
            Capsule()
                .fill(color)
                .frame(width: side * 0.92, height: side * 0.12)
                .overlay { Capsule().stroke(RideHorizonTheme.ink.opacity(0.4), lineWidth: lineWidth * 0.4) }
                .offset(y: -side * 0.08)
        }
        .frame(width: size.width, height: size.height)
    }
}
