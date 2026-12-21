import CutoutMobileFFI
import Foundation
import SwiftUI

/// Catalog metadata for the six isolated Demo Mode vehicle profiles.
public enum DemoVehicleProfileCatalog {
    public static let allProfiles: [MobileDemoVehicleProfileDto] = [
        .electricUnicycle,
        .electricSkateboard,
        .vescBalanceBoard,
        .electricScooter,
        .electricBike,
        .electricMotorcycle,
    ]

    public static func displayName(for profile: MobileDemoVehicleProfileDto) -> String {
        switch profile {
        case .electricUnicycle: pevLocalizedText("demo.profile.euc.title")
        case .vescBalanceBoard: pevLocalizedText("demo.profile.vesc.title")
        case .electricSkateboard: pevLocalizedText("demo.profile.eskate.title")
        case .electricScooter: pevLocalizedText("demo.profile.scooter.title")
        case .electricBike: pevLocalizedText("demo.profile.ebike.title")
        case .electricMotorcycle: pevLocalizedText("demo.profile.emoto.title")
        }
    }

    public static func subtitle(for profile: MobileDemoVehicleProfileDto) -> String {
        switch profile {
        case .electricUnicycle: pevLocalizedText("demo.profile.euc.subtitle")
        case .vescBalanceBoard: pevLocalizedText("demo.profile.vesc.subtitle")
        case .electricSkateboard: pevLocalizedText("demo.profile.eskate.subtitle")
        case .electricScooter: pevLocalizedText("demo.profile.scooter.subtitle")
        case .electricBike: pevLocalizedText("demo.profile.ebike.subtitle")
        case .electricMotorcycle: pevLocalizedText("demo.profile.emoto.subtitle")
        }
    }

    public static func vehicleKind(for profile: MobileDemoVehicleProfileDto) -> MobileVehicleKindDto {
        switch profile {
        case .electricUnicycle: .electricUnicycle
        case .vescBalanceBoard: .onewheel
        case .electricSkateboard: .eskate
        case .electricScooter: .scooter
        case .electricBike: .ebike
        case .electricMotorcycle: .emoto
        }
    }

    public static func supportsHeadroom(for profile: MobileDemoVehicleProfileDto) -> Bool {
        profile != .electricSkateboard && profile != .electricBike
    }

    public static func accessibilityKey(for profile: MobileDemoVehicleProfileDto) -> String {
        switch profile {
        case .electricUnicycle: "euc"
        case .vescBalanceBoard: "vesc"
        case .electricSkateboard: "eskate"
        case .electricScooter: "scooter"
        case .electricBike: "ebike"
        case .electricMotorcycle: "emoto"
        }
    }
}

/// Picker section on Connect / Garage allowing riders to preview any demo vehicle profile.
public struct DevicePickerDemoSection: View {
    @State private var showsProfiles = false

    public let onSelectProfile: (MobileDemoVehicleProfileDto) -> Void

    public init(onSelectProfile: @escaping (MobileDemoVehicleProfileDto) -> Void) {
        self.onSelectProfile = onSelectProfile
    }

    public var body: some View {
        Button {
            showsProfiles = true
        } label: {
            HorizonFlatRow(title: "Try a demo") {
                Image(systemName: "play")
                    .font(.body.weight(.semibold))
                    .foregroundStyle(RideHorizonTheme.peach)
                    .frame(width: 22)
                    .accessibilityHidden(true)
            } trailing: {
                Image(systemName: "chevron.right")
                    .font(.footnote.weight(.semibold))
                    .foregroundStyle(RideHorizonTheme.mutedInk)
                    .accessibilityHidden(true)
            }
        }
        .buttonStyle(.plain)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("demo.picker.section")
        .navigationDestination(isPresented: $showsProfiles) {
            DemoVehicleProfilesView(
                onBack: { showsProfiles = false },
                onSelectProfile: { profile in
                    showsProfiles = false
                    onSelectProfile(profile)
                }
            )
        }
    }
}

/// In-stack Horizon chooser listing all six simulated Demo Mode vehicle profiles.
public struct DemoVehicleProfilesView: View {
    public let onBack: () -> Void
    public let onSelectProfile: (MobileDemoVehicleProfileDto) -> Void

    public init(
        onBack: @escaping () -> Void,
        onSelectProfile: @escaping (MobileDemoVehicleProfileDto) -> Void
    ) {
        self.onBack = onBack
        self.onSelectProfile = onSelectProfile
    }

    private static let trailingChevronColor = Color(red: 0x9D / 255.0, green: 0x95 / 255.0, blue: 0xAE / 255.0)

    public var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                HorizonScreenHeader(
                    style: .detail(onBack: onBack),
                    title: pevLocalizedText("demo.section.title"),
                    subtitle: pevLocalizedText("demo.section.subtitle")
                )
                .padding(.horizontal, -20)
                .accessibilityIdentifier("dashboard.back")

                ForEach(DemoVehicleProfileCatalog.allProfiles, id: \.self) { profile in
                    let title = DemoVehicleProfileCatalog.displayName(for: profile)
                    let subtitle = DemoVehicleProfileCatalog.subtitle(for: profile)
                    let key = DemoVehicleProfileCatalog.accessibilityKey(for: profile)

                    Button {
                        onSelectProfile(profile)
                    } label: {
                        HStack(spacing: 12) {
                            DemoVehicleGraphic(profile: profile)
                                .frame(width: 72, height: 59)

                            VStack(alignment: .leading, spacing: 2) {
                                Text(title)
                                    .font(.body.weight(.semibold))
                                    .foregroundStyle(RideHorizonTheme.ink)
                                    .fixedSize(horizontal: false, vertical: true)
                                Text(subtitle)
                                    .font(.subheadline)
                                    .foregroundStyle(RideHorizonTheme.mutedInk)
                                    .fixedSize(horizontal: false, vertical: true)
                            }
                            .frame(maxWidth: .infinity, alignment: .leading)

                            Image(systemName: "chevron.right")
                                .font(.footnote.weight(.semibold))
                                .foregroundStyle(Self.trailingChevronColor)
                                .accessibilityHidden(true)
                        }
                        .padding(.vertical, 10)
                        .frame(maxWidth: .infinity, minHeight: 80, alignment: .leading)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .overlay(alignment: .bottom) { RideHorizonTheme.divider.frame(height: 1) }
                    .accessibilityElement(children: .ignore)
                    .accessibilityLabel(title)
                    .accessibilityValue(subtitle)
                    .accessibilityAddTraits(.isButton)
                    .accessibilityIdentifier("demo.picker.profile.\(key)")
                }
            }
            .padding(.horizontal, 20)
            .padding(.bottom, 28)
        }
        .horizonScreenCanvas()
        .foregroundStyle(RideHorizonTheme.ink)
        .tint(RideHorizonTheme.peach)
        #if os(iOS)
            .navigationBarBackButtonHidden(true)
            .toolbarVisibility(.hidden, for: .navigationBar)
        #endif
        .accessibilityIdentifier("demo.picker.profiles")
    }
}

/// Side-profile vehicle artwork matching `horizon-app.html` `vehicle(kind, c)` (`viewBox="0 0 100 82"`).
private struct DemoVehicleGraphic: View {
    let profile: MobileDemoVehicleProfileDto

    private var accentColor: Color {
        switch profile {
        case .electricUnicycle, .electricMotorcycle:
            RideHorizonTheme.peach
        case .vescBalanceBoard, .electricScooter:
            Color(red: 0x95 / 255.0, green: 0xE5 / 255.0, blue: 0xD9 / 255.0)
        case .electricSkateboard, .electricBike:
            Color(red: 0xC3 / 255.0, green: 0x9A / 255.0, blue: 0xFD / 255.0)
        }
    }

    var body: some View {
        Canvas { context, size in
            let scale = min(size.width / 100, size.height / 82)
            let originX = (size.width - 100 * scale) / 2
            let originY = (size.height - 82 * scale) / 2
            let accent = accentColor

            func pt(_ x: CGFloat, _ y: CGFloat) -> CGPoint {
                CGPoint(x: originX + x * scale, y: originY + y * scale)
            }

            func fillCircle(_ cx: CGFloat, _ cy: CGFloat, _ r: CGFloat, _ color: Color) {
                let d = r * 2 * scale
                let rect = CGRect(x: originX + (cx - r) * scale, y: originY + (cy - r) * scale, width: d, height: d)
                context.fill(Path(ellipseIn: rect), with: .color(color))
            }

            func strokeCircle(_ cx: CGFloat, _ cy: CGFloat, _ r: CGFloat, _ color: Color, lineWidth: CGFloat) {
                let d = r * 2 * scale
                let rect = CGRect(x: originX + (cx - r) * scale, y: originY + (cy - r) * scale, width: d, height: d)
                context.stroke(Path(ellipseIn: rect), with: .color(color), lineWidth: lineWidth * scale)
            }

            func fillRect(_ x: CGFloat, _ y: CGFloat, _ w: CGFloat, _ h: CGFloat, _ rx: CGFloat, _ color: Color) {
                let rect = CGRect(x: originX + x * scale, y: originY + y * scale, width: w * scale, height: h * scale)
                context.fill(Path(roundedRect: rect, cornerRadius: rx * scale), with: .color(color))
            }

            func drawWheel(_ cx: CGFloat, _ cy: CGFloat, _ r: CGFloat) {
                fillCircle(cx, cy, r, Color(red: 0x09 / 255.0, green: 0x09 / 255.0, blue: 0x11 / 255.0))
                strokeCircle(
                    cx, cy, r, Color(red: 0x48 / 255.0, green: 0x44 / 255.0, blue: 0x55 / 255.0), lineWidth: 2
                )
                fillCircle(cx, cy, r * 0.71, Color(red: 0x28 / 255.0, green: 0x25 / 255.0, blue: 0x34 / 255.0))
                fillCircle(cx, cy, r * 0.45, Color(red: 0x0F / 255.0, green: 0x10 / 255.0, blue: 0x19 / 255.0))
                fillCircle(cx, cy, r * 0.21, accent)
            }

            func polygon(_ points: [(CGFloat, CGFloat)], closed: Bool = true) -> Path {
                var path = Path()
                guard let first = points.first else { return path }
                path.move(to: pt(first.0, first.1))
                for point in points.dropFirst() {
                    path.addLine(to: pt(point.0, point.1))
                }
                if closed { path.closeSubpath() }
                return path
            }

            switch profile {
            case .electricUnicycle:
                drawWheel(50, 47, 32)
                let shell = polygon([
                    (16, 43), (21, 22), (31, 9), (66, 9), (79, 20),
                    (84, 50), (74, 49), (68, 35), (40, 32), (30, 53), (16, 49),
                ])
                context.fill(shell, with: .color(Color(red: 0x27 / 255.0, green: 0x25 / 255.0, blue: 0x34 / 255.0)))
                context.stroke(
                    shell,
                    with: .color(Color(red: 0x70 / 255.0, green: 0x6E / 255.0, blue: 0x81 / 255.0)),
                    lineWidth: 1.6 * scale
                )
                let trim = polygon([
                    (28, 18), (37, 10), (65, 10), (77, 23), (56, 23), (51, 47), (37, 49), (44, 22),
                ])
                context.fill(trim, with: .color(accent))
                fillRect(33, 48, 37, 6, 3, Color(red: 0xA9 / 255.0, green: 0xA6 / 255.0, blue: 0xB5 / 255.0))
                fillRect(26, 26, 7, 11, 2, Color(red: 0xFF / 255.0, green: 0xF2 / 255.0, blue: 0xCA / 255.0))
                fillRect(70, 28, 7, 10, 2, Color(red: 0xFF / 255.0, green: 0x6F / 255.0, blue: 0x5F / 255.0))

            case .vescBalanceBoard:
                drawWheel(50, 48, 23)
                let deck = polygon([
                    (3, 39), (23, 45), (77, 45), (97, 39), (97, 47), (75, 54), (25, 54), (3, 47),
                ])
                context.fill(deck, with: .color(accent))
                var fender = Path()
                fender.move(to: pt(28, 44))
                fender.addQuadCurve(to: pt(72, 44), control: pt(49, 3))
                fender.closeSubpath()
                context.fill(fender, with: .color(Color(red: 0x35 / 255.0, green: 0x34 / 255.0, blue: 0x43 / 255.0)))
                context.stroke(
                    fender,
                    with: .color(Color(red: 0xAA / 255.0, green: 0xA5 / 255.0, blue: 0xBD / 255.0)),
                    lineWidth: 2 * scale
                )
                fillRect(7, 39, 17, 3, 1, Color(red: 0xFF / 255.0, green: 0xF7 / 255.0, blue: 0xCD / 255.0))

            case .electricSkateboard:
                drawWheel(20, 59, 11)
                drawWheel(80, 59, 11)
                var deck = Path()
                deck.move(to: pt(2, 35))
                deck.addQuadCurve(to: pt(98, 35), control: pt(50, 54))
                deck.addLine(to: pt(92, 45))
                deck.addQuadCurve(to: pt(8, 45), control: pt(50, 58))
                deck.closeSubpath()
                context.fill(deck, with: .color(accent))
                fillRect(28, 48, 44, 7, 2, Color(red: 0x49 / 255.0, green: 0x48 / 255.0, blue: 0x59 / 255.0))

            case .electricScooter:
                drawWheel(17, 58, 10)
                drawWheel(83, 58, 10)
                var outline = polygon([(15, 60), (65, 60), (76, 46), (72, 12), (59, 12)], closed: false)
                outline.move(to: pt(72, 12))
                outline.addLine(to: pt(84, 60))
                context.stroke(
                    outline,
                    with: .color(accent),
                    style: StrokeStyle(lineWidth: 4 * scale, lineCap: .round, lineJoin: .round)
                )

            case .electricBike, .electricMotorcycle:
                drawWheel(17, 58, 14)
                drawWheel(83, 58, 14)
                var outline = polygon([(18, 57), (35, 31), (48, 57)], closed: true)
                outline.move(to: pt(35, 31))
                outline.addLine(to: pt(70, 31))
                outline.addLine(to: pt(48, 57))
                outline.move(to: pt(84, 57))
                outline.addLine(to: pt(65, 16))
                outline.addLine(to: pt(78, 16))
                outline.move(to: pt(35, 31))
                outline.addLine(to: pt(29, 19))
                outline.move(to: pt(22, 19))
                outline.addLine(to: pt(38, 19))
                context.stroke(
                    outline,
                    with: .color(accent),
                    style: StrokeStyle(lineWidth: 4 * scale, lineCap: .round, lineJoin: .round)
                )
                if profile == .electricMotorcycle {
                    let body = polygon([(22, 23), (47, 28), (65, 19), (70, 35), (51, 50), (36, 45)])
                    context.fill(body, with: .color(accent))
                }
            }
        }
        .accessibilityHidden(true)
    }
}

/// Compact inline strip shown inside real Ride and Tune headers while Demo Mode is active.
public struct DemoSessionHeaderStrip: View {
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize

    public let isParked: Bool
    public let onToggleParked: (() -> Void)?
    public let isCharging: Bool
    public let onToggleCharging: (() -> Void)?
    public let onInjectDropout: (() -> Void)?
    public let onExit: () -> Void

    public init(
        isParked: Bool = false,
        onToggleParked: (() -> Void)? = nil,
        isCharging: Bool = false,
        onToggleCharging: (() -> Void)? = nil,
        onInjectDropout: (() -> Void)? = nil,
        onExit: @escaping () -> Void
    ) {
        self.isParked = isParked
        self.onToggleParked = onToggleParked
        self.isCharging = isCharging
        self.onToggleCharging = onToggleCharging
        self.onInjectDropout = onInjectDropout
        self.onExit = onExit
    }

    public var body: some View {
        Group {
            if dynamicTypeSize.isAccessibilitySize {
                stackedLayout
            } else {
                ViewThatFits(in: .horizontal) {
                    HStack(spacing: 8) {
                        demoBadge
                        Spacer(minLength: 4)
                        controlsRow
                    }
                    HStack(spacing: 4) {
                        demoBadge
                        Spacer(minLength: 2)
                        compactControlsRow
                    }
                    stackedLayout
                }
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 3)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(RideHorizonTheme.canvas)
        .overlay(alignment: .bottom) {
            Rectangle()
                .fill(RideHorizonTheme.divider)
                .frame(height: 1)
                .accessibilityHidden(true)
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("demo.strip")
    }

    private var demoBadge: some View {
        Text(pevLocalizedText("demo.badge"))
            .font(.caption2.weight(.black))
            .foregroundStyle(RideHorizonTheme.bannerInk)
            .lineLimit(1)
            .fixedSize(horizontal: true, vertical: false)
            .padding(.horizontal, 8)
            .padding(.vertical, 3)
            .background(Capsule().fill(RideHorizonTheme.peach))
            .accessibilityLabel(pevLocalizedText("demo.accessibility.badge"))
            .accessibilityIdentifier("demo.badge")
    }

    private var controlsRow: some View {
        HStack(spacing: 8) {
            parkedButton
            chargingButton
            dropoutButton
            exitButton
        }
    }

    private var controlsWithoutExit: some View {
        HStack(spacing: 8) {
            parkedButton
            chargingButton
            dropoutButton
        }
    }

    private var compactControlsRow: some View {
        HStack(spacing: 4) {
            parkedButton(horizontalPadding: 5)
            chargingButton(horizontalPadding: 5)
            dropoutButton(horizontalPadding: 5)
            exitButton(horizontalPadding: 6)
        }
    }

    private var stackedLayout: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 8) {
                demoBadge
                Spacer(minLength: 4)
                exitButton
            }
            controlsWithoutExit
        }
    }

    @ViewBuilder
    private var parkedButton: some View {
        parkedButton(horizontalPadding: 10)
    }

    @ViewBuilder
    private func parkedButton(horizontalPadding: CGFloat) -> some View {
        if let onToggleParked {
            Button(action: onToggleParked) {
                Label(
                    pevLocalizedText(isParked ? "demo.parked" : "demo.riding"),
                    systemImage: isParked ? "parkingsign.circle.fill" : "figure.rolling"
                )
                .font(.caption.weight(.semibold))
                .foregroundStyle(isParked ? RideHorizonTheme.bannerInk : RideHorizonTheme.ink)
                .lineLimit(1)
                .fixedSize(horizontal: true, vertical: false)
                .padding(.horizontal, horizontalPadding)
                .frame(minHeight: 34)
                .background(Capsule().fill(isParked ? RideHorizonTheme.peach : RideHorizonTheme.secondaryButtonFill))
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier("demo.parked")
        }
    }

    @ViewBuilder
    private var chargingButton: some View {
        chargingButton(horizontalPadding: 10)
    }

    @ViewBuilder
    private func chargingButton(horizontalPadding: CGFloat) -> some View {
        if let onToggleCharging {
            Button(action: onToggleCharging) {
                Label(
                    isCharging ? "Charging" : "Charge",
                    systemImage: isCharging ? "bolt.fill" : "bolt"
                )
                .font(.caption.weight(.semibold))
                .foregroundStyle(isCharging ? RideHorizonTheme.bannerInk : RideHorizonTheme.ink)
                .lineLimit(1)
                .fixedSize(horizontal: true, vertical: false)
                .padding(.horizontal, horizontalPadding)
                .frame(minHeight: 34)
                .background(Capsule().fill(isCharging ? RideHorizonTheme.peach : RideHorizonTheme.secondaryButtonFill))
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier("demo.charging")
        }
    }

    @ViewBuilder
    private var dropoutButton: some View {
        dropoutButton(horizontalPadding: 10)
    }

    @ViewBuilder
    private func dropoutButton(horizontalPadding: CGFloat) -> some View {
        if let onInjectDropout {
            Button(action: onInjectDropout) {
                Label(pevLocalizedText("demo.dropout"), systemImage: "antenna.radiowaves.left.and.right.slash")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(RideHorizonTheme.ink)
                    .lineLimit(1)
                    .fixedSize(horizontal: true, vertical: false)
                    .padding(.horizontal, horizontalPadding)
                    .frame(minHeight: 34)
                    .background(Capsule().fill(RideHorizonTheme.secondaryButtonFill))
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier("demo.dropout")
        }
    }

    private var exitButton: some View {
        exitButton(horizontalPadding: 10)
    }

    private func exitButton(horizontalPadding: CGFloat) -> some View {
        Button(action: onExit) {
            Text(pevLocalizedText("demo.exit"))
                .font(.caption.weight(.bold))
                .foregroundStyle(RideHorizonTheme.bannerInk)
                .lineLimit(1)
                .fixedSize(horizontal: true, vertical: false)
                .padding(.horizontal, horizontalPadding)
                .frame(minHeight: 34)
                .background(Capsule().fill(RideHorizonTheme.peach))
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("demo.exit")
    }
}
