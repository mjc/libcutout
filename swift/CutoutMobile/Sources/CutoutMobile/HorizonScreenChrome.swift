import SwiftUI

extension RideHorizonTheme {
    public static let inputFill = Color(red: 0x22 / 255, green: 0x1C / 255, blue: 0x2D / 255)
    public static let secondaryButtonFill = Color(red: 0x26 / 255, green: 0x1F / 255, blue: 0x33 / 255)
    public static let infoCardFill = Color(red: 0x1F / 255, green: 0x1A / 255, blue: 0x2B / 255)
    public static let segmentedTrack = Color(red: 0x1C / 255, green: 0x17 / 255, blue: 0x26 / 255)
    public static let segmentedActive = Color(red: 0x43 / 255, green: 0x37 / 255, blue: 0x4F / 255)
    public static let mint = Color(red: 0x7B / 255, green: 0xE4 / 255, blue: 0xC3 / 255)
    public static let inputBorder = Color(red: 0x3B / 255, green: 0x31 / 255, blue: 0x47 / 255)
}

public struct HorizonScreenHeader<Trailing: View>: View {
    public enum Style {
        case root(brandTitle: String = "Cutout")
        case detail(onBack: (() -> Void)?)
    }

    private let style: Style
    private let title: String
    private let subtitle: String
    private let trailing: Trailing
    private var isRoot: Bool {
        if case .root = style { return true }
        return false
    }
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @ScaledMetric(relativeTo: .largeTitle) private var titleSize = 32

    public init(style: Style, title: String, subtitle: String = "", @ViewBuilder trailing: () -> Trailing) {
        self.style = style
        self.title = title
        self.subtitle = subtitle
        self.trailing = trailing()
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack {
                if case .root(let brandTitle) = style {
                    HStack(spacing: 9) {
                        HorizonBrandMark().fill(RideHorizonTheme.peach).frame(width: 22, height: 20)
                        Text(brandTitle).font(.system(size: 17, weight: .bold)).foregroundStyle(RideHorizonTheme.ink)
                    }
                    .accessibilityElement(children: .combine)
                } else if case .detail(let onBack) = style, let onBack {
                    Button(action: onBack) {
                        Image(systemName: "chevron.left").font(.system(size: 17, weight: .semibold))
                            .foregroundStyle(RideHorizonTheme.ink).frame(width: 44, height: 44)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain).accessibilityLabel("Back")
                }
                Spacer(minLength: 8)
                trailing
            }
            .frame(minHeight: 44)
            .padding(.top, 8)
            Spacer(minLength: 12)
            VStack(alignment: .leading, spacing: 3) {
                Text(title).font(.system(size: titleSize, weight: .bold, design: .default)).tracking(-0.5)
                    .foregroundStyle(RideHorizonTheme.ink).fixedSize(horizontal: false, vertical: true)
                if !subtitle.isEmpty {
                    Text(subtitle).font(.subheadline).foregroundStyle(RideHorizonTheme.ink.opacity(0.84))
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            .padding(.bottom, 18)
        }
        .padding(.horizontal, 20)
        .frame(maxWidth: .infinity, alignment: .leading)
        .fixedSize(horizontal: false, vertical: true)
        .frame(minHeight: isRoot ? 172 : 132)
        .background {
            HorizonBannerSky(compact: !isRoot)
                .ignoresSafeArea(edges: .top)
        }
        .animation(reduceMotion ? nil : .easeOut(duration: 0.2), value: title)
        .accessibilityElement(children: .contain)
    }
}

extension HorizonScreenHeader where Trailing == EmptyView {
    public init(style: Style, title: String, subtitle: String = "") {
        self.init(style: style, title: title, subtitle: subtitle) { EmptyView() }
    }
}

private struct HorizonBrandMark: Shape {
    func path(in rect: CGRect) -> Path {
        func p(_ x: CGFloat, _ y: CGFloat) -> CGPoint {
            CGPoint(x: rect.minX + x * rect.width / 27, y: rect.minY + (y - 1) * rect.height / 24)
        }
        var path = Path()
        path.move(to: p(27, 1))
        path.addLine(to: p(12, 1))
        path.addLine(to: p(0, 13))
        path.addLine(to: p(0, 25))
        path.addLine(to: p(15, 25))
        path.addLine(to: p(22, 18))
        path.addLine(to: p(8, 18))
        path.addLine(to: p(8, 15))
        path.addLine(to: p(15, 8))
        path.addLine(to: p(21, 8))
        path.closeSubpath()
        path.move(to: p(27, 10))
        path.addLine(to: p(12, 25))
        path.addLine(to: p(20, 25))
        path.addLine(to: p(27, 18))
        path.closeSubpath()
        return path
    }
}

public struct HorizonPrimaryButton: View {
    public let title: String
    public var isEnabled: Bool
    public let action: () -> Void
    public init(_ title: String, isEnabled: Bool = true, action: @escaping () -> Void) {
        self.title = title
        self.isEnabled = isEnabled
        self.action = action
    }
    public var body: some View {
        Button(action: action) {
            Text(title)
                .font(.headline.weight(.bold))
                .foregroundStyle(RideHorizonTheme.bannerInk)
                .frame(maxWidth: .infinity, minHeight: 56)
                .background(
                    RideHorizonTheme.peach.opacity(isEnabled ? 1 : 0.45),
                    in: RoundedRectangle(cornerRadius: 14)
                )
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(!isEnabled)
        .accessibilityLabel(title)
    }
}

public struct HorizonSecondaryButton: View {
    public let title: String
    public var isEnabled: Bool
    public let action: () -> Void
    public init(_ title: String, isEnabled: Bool = true, action: @escaping () -> Void) {
        self.title = title
        self.isEnabled = isEnabled
        self.action = action
    }
    public var body: some View {
        Button(action: action) {
            Text(title)
                .font(.headline.weight(.bold))
                .foregroundStyle(RideHorizonTheme.ink)
                .frame(maxWidth: .infinity, minHeight: 54)
                .background(
                    RideHorizonTheme.secondaryButtonFill.opacity(isEnabled ? 1 : 0.5),
                    in: RoundedRectangle(cornerRadius: 14)
                )
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(!isEnabled)
        .accessibilityLabel(title)
    }
}

public struct HorizonSectionLabel: View {
    public let title: String
    public init(_ title: String) { self.title = title }
    public var body: some View {
        Text(title).font(.subheadline.weight(.semibold)).foregroundStyle(RideHorizonTheme.peach).frame(
            maxWidth: .infinity, alignment: .leading
        ).accessibilityAddTraits(.isHeader)
    }
}

public struct HorizonFlatRow<Leading: View, Trailing: View>: View {
    private let title: String
    private let subtitle: String?
    private let leading: Leading
    private let trailing: Trailing
    public init(
        title: String, subtitle: String? = nil, @ViewBuilder leading: () -> Leading,
        @ViewBuilder trailing: () -> Trailing
    ) {
        self.title = title
        self.subtitle = subtitle
        self.leading = leading()
        self.trailing = trailing()
    }
    public var body: some View {
        HStack(spacing: 12) {
            leading
            VStack(alignment: .leading, spacing: 3) {
                Text(title).font(.body.weight(.medium)).foregroundStyle(RideHorizonTheme.ink)
                if let subtitle { Text(subtitle).font(.subheadline).foregroundStyle(RideHorizonTheme.mutedInk) }
            }
            Spacer(minLength: 8)
            trailing
        }
        .padding(.vertical, 13).frame(maxWidth: .infinity, alignment: .leading)
        .overlay(alignment: .bottom) { RideHorizonTheme.divider.frame(height: 1) }
        .background(RideHorizonTheme.canvas)
    }
}

extension HorizonFlatRow where Leading == EmptyView, Trailing == EmptyView {
    public init(title: String, subtitle: String? = nil) {
        self.init(title: title, subtitle: subtitle) {
            EmptyView()
        } trailing: {
            EmptyView()
        }
    }
}

public struct HorizonInfoBox: View {
    public let text: String
    public init(_ text: String) { self.text = text }
    public var body: some View {
        Text(text).font(.subheadline).foregroundStyle(RideHorizonTheme.mutedInk).frame(
            maxWidth: .infinity, alignment: .leading
        ).padding(14).background(RideHorizonTheme.infoCardFill, in: RoundedRectangle(cornerRadius: 14))
    }
}

public struct HorizonSegmentedControl<Selection: Hashable>: View {
    public struct Segment: Identifiable {
        public let title: String
        public let value: Selection
        public var id: Selection { value }
        public init(_ title: String, value: Selection) {
            self.title = title
            self.value = value
        }
    }
    private let segments: [Segment]
    @Binding private var selection: Selection
    public init(_ segments: [Segment], selection: Binding<Selection>) {
        self.segments = segments
        self._selection = selection
    }
    public var body: some View {
        HStack(spacing: 3) {
            ForEach(segments) { segment in
                Button {
                    selection = segment.value
                } label: {
                    Text(segment.title).font(.subheadline.weight(.semibold)).foregroundStyle(RideHorizonTheme.ink)
                        .frame(maxWidth: .infinity).frame(minHeight: 38)
                        .background(
                            selection == segment.value ? RideHorizonTheme.segmentedActive : .clear, in: Capsule())
                }.buttonStyle(.plain).accessibilityAddTraits(selection == segment.value ? .isSelected : [])
            }
        }.padding(4).background(RideHorizonTheme.segmentedTrack, in: Capsule()).accessibilityElement(children: .contain)
    }
}

public struct HorizonTextFieldStyle: TextFieldStyle {
    public init() {}
    public func _body(configuration: TextField<Self._Label>) -> some View {
        configuration.font(.body).foregroundStyle(RideHorizonTheme.ink).padding(.horizontal, 14).frame(minHeight: 48)
            .background(RideHorizonTheme.inputFill, in: RoundedRectangle(cornerRadius: 12))
            .overlay(RoundedRectangle(cornerRadius: 12).stroke(RideHorizonTheme.inputBorder, lineWidth: 1))
    }
}

public struct HorizonInputBox<Content: View>: View {
    private let content: Content
    public init(@ViewBuilder content: () -> Content) { self.content = content() }
    public var body: some View {
        content.padding(.horizontal, 14).frame(minHeight: 48).background(
            RideHorizonTheme.inputFill, in: RoundedRectangle(cornerRadius: 12)
        ).overlay(RoundedRectangle(cornerRadius: 12).stroke(RideHorizonTheme.inputBorder, lineWidth: 1))
    }
}

public enum HorizonVehicle: String, CaseIterable, Sendable { case euc, onewheel, skateboard, scooter, ebike, emoto }

public struct HorizonScreenCanvasModifier: ViewModifier {
    public init() {}
    public func body(content: Content) -> some View {
        content.background(RideHorizonTheme.canvas.ignoresSafeArea()).preferredColorScheme(.dark)
    }
}

extension View {
    public func horizonScreenCanvas() -> some View { modifier(HorizonScreenCanvasModifier()) }
}
