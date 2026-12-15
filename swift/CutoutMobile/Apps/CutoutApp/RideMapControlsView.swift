import CutoutMobile
import SwiftUI

enum RideMapHorizonColors {
    static let warmApricotFill = RideHorizonTheme.peach
    static let warmApricotInk = Color(red: 0x11 / 255.0, green: 0x0E / 255.0, blue: 0x10 / 255.0)
    static let mapSwitcherFill = Color(red: 0x1A / 255, green: 0x15 / 255, blue: 0x24 / 255)
    static let mapSwitcherActive = Color(red: 0x43 / 255, green: 0x37 / 255, blue: 0x4F / 255)
    static let mapSwitcherInactive = Color(red: 0x9C / 255, green: 0x8F / 255, blue: 0xA8 / 255)
}

struct RideMapModeSwitcher: View {
    @Binding var selection: RideMapPresentationState.Mode

    private let segments: [(String, RideMapPresentationState.Mode)]

    init(selection: Binding<RideMapPresentationState.Mode>) {
        self._selection = selection
        self.segments = [
            (localizedAppText("ride_map.mode.live"), .live),
            (localizedAppText("ride_map.mode.history"), .history),
            (localizedAppText("charging.mode"), .charging),
        ]
    }

    var body: some View {
        HStack(spacing: 3) {
            ForEach(Array(segments.enumerated()), id: \.offset) { _, segment in
                let title = segment.0
                let mode = segment.1
                let isSelected = selection == mode
                Button {
                    selection = mode
                } label: {
                    Text(title)
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(
                            isSelected
                                ? Color(red: 1, green: 0xF5 / 255.0, blue: 0xE8 / 255.0)
                                : RideMapHorizonColors.mapSwitcherInactive
                        )
                        .frame(maxWidth: .infinity, minHeight: 38)
                        .background(isSelected ? RideMapHorizonColors.mapSwitcherActive : .clear, in: Capsule())
                        .contentShape(Capsule())
                }
                .buttonStyle(.plain)
                .accessibilityAddTraits(isSelected ? .isSelected : [])
            }
        }
        .padding(4)
        .background(RideMapHorizonColors.mapSwitcherFill, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("ride-map.mode-picker")
    }
}

struct RideMapControlsView: View {
    static let minimumActionHeight: CGFloat = 56
    static let controlSpacing: CGFloat = 14

    enum ControlSet: Equatable {
        case recording
        case resumable
        case terminal
        case start
    }

    @Environment(\.rideCockpitPaletteTokens) private var paletteTokens
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.colorSchemeContrast) private var colorSchemeContrast

    let state: MobileRideMapStateDto?
    let allowedActions: [MobileRideMapActionDto]
    @Binding var isDiscardConfirmationPresented: Bool
    let pause: () -> Void
    let resume: () -> Void
    let save: () -> Void
    let stop: () -> Void
    let start: () -> Void

    private var palette: RideCockpitPaletteTokens {
        paletteTokens
            ?? RideCockpitPaletteTokens.resolve(
                palette: .systemAdaptive,
                colorScheme: colorScheme,
                contrast: colorSchemeContrast
            )
    }

    static func controlSet(for state: MobileRideMapStateDto?) -> ControlSet {
        switch state {
        case .active: .recording
        case .paused, .interrupted: .resumable
        case .stopped: .terminal
        case .draft, .saved, .discarded, .imported, nil: .start
        }
    }

    var body: some View {
        switch Self.controlSet(for: state) {
        case .recording:
            RideMapAdaptiveControls {
                if allows(.pause) { pauseButton }
                if allows(.stop) { stopButton(prominent: false) }
            }
        case .resumable:
            VStack(spacing: Self.controlSpacing) {
                if allows(.resume) || allows(.stop) {
                    RideMapAdaptiveControls {
                        if allows(.resume) { resumeButton }
                        if allows(.stop) { stopButton(prominent: false) }
                    }
                }
                if allows(.save) || allows(.discard) {
                    RideMapAdaptiveControls {
                        if allows(.save) { saveButton }
                        if allows(.discard) { discardButton }
                    }
                }
            }
        case .terminal:
            RideMapAdaptiveControls {
                if allows(.save) { saveButton }
                if allows(.discard) { discardButton }
            }
        case .start:
            if allows(.start) { startButton }
        }
    }

    private var pauseButton: some View {
        actionButton(
            title: localizedAppText("ride_map.pause"),
            systemImage: "pause.fill",
            fill: RideMapHorizonColors.warmApricotFill,
            foreground: RideMapHorizonColors.warmApricotInk,
            border: RideMapHorizonColors.warmApricotFill,
            identifier: "ride-map.pause",
            action: pause
        )
    }

    private var resumeButton: some View {
        actionButton(
            title: localizedAppText("ride_map.resume"),
            systemImage: "play.fill",
            fill: RideMapHorizonColors.warmApricotFill,
            foreground: RideMapHorizonColors.warmApricotInk,
            border: RideMapHorizonColors.warmApricotFill,
            identifier: "ride-map.resume",
            action: resume
        )
    }

    private func stopButton(prominent: Bool) -> some View {
        actionButton(
            title: localizedAppText("ride_map.stop"),
            systemImage: "stop.fill",
            role: .destructive,
            fill: RideHorizonTheme.secondaryButtonFill,
            foreground: RideHorizonTheme.ink,
            border: RideHorizonTheme.secondaryButtonFill,
            identifier: "ride-map.stop",
            action: stop
        )
    }

    private var startButton: some View {
        actionButton(
            title: localizedAppText(state == nil ? "ride_map.start" : "ride_map.start_new"),
            systemImage: "record.circle.fill",
            fill: RideMapHorizonColors.warmApricotFill,
            foreground: RideMapHorizonColors.warmApricotInk,
            border: RideMapHorizonColors.warmApricotFill,
            identifier: "ride-map.start",
            action: start
        )
    }

    private var saveButton: some View {
        actionButton(
            title: localizedAppText("ride_map.save"),
            systemImage: "checkmark.circle.fill",
            fill: RideMapHorizonColors.warmApricotFill,
            foreground: RideMapHorizonColors.warmApricotInk,
            border: RideMapHorizonColors.warmApricotFill,
            identifier: "ride-map.save",
            action: save
        )
    }

    private var discardButton: some View {
        actionButton(
            title: localizedAppText("ride_map.discard"),
            systemImage: "trash.fill",
            role: .destructive,
            fill: palette.elevatedCard,
            foreground: palette.alert,
            border: palette.warningBorder,
            borderWidth: max(1.5, palette.borderWidth),
            identifier: "ride-map.discard"
        ) {
            isDiscardConfirmationPresented = true
        }
    }

    private func actionButton(
        title: String,
        systemImage: String,
        role: ButtonRole? = nil,
        fill: Color,
        foreground: Color,
        border: Color,
        borderWidth: CGFloat? = nil,
        identifier: String,
        action: @escaping () -> Void
    ) -> some View {
        let shape = RoundedRectangle(cornerRadius: 14, style: .continuous)
        return Button(role: role, action: action) {
            Text(title)
                .font(.headline.weight(.bold))
                .multilineTextAlignment(.center)
                .fixedSize(horizontal: false, vertical: true)
                .foregroundStyle(foreground)
                .padding(.horizontal, 14)
                .frame(maxWidth: .infinity, minHeight: Self.minimumActionHeight)
                .background(fill, in: shape)
                .contentShape(shape)
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier(identifier)
    }

    private func allows(_ action: MobileRideMapActionDto) -> Bool {
        allowedActions.contains(action)
    }
}

private struct RideMapAdaptiveControls<Content: View>: View {
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize
    private let content: Content

    init(@ViewBuilder content: () -> Content) {
        self.content = content()
    }

    var body: some View {
        if dynamicTypeSize.isAccessibilitySize {
            VStack(alignment: .leading, spacing: RideMapControlsView.controlSpacing) {
                content
            }
        } else {
            ViewThatFits(in: .horizontal) {
                HStack(spacing: RideMapControlsView.controlSpacing) {
                    content
                }
                VStack(alignment: .leading, spacing: RideMapControlsView.controlSpacing) {
                    content
                }
            }
        }
    }
}
