import CutoutMobile
import SwiftUI

enum RideMapHorizonColors {
    static let warmApricotFill = Color(red: 1.0, green: 0x96 / 255.0, blue: 0x6E / 255.0)
    static let warmApricotInk = Color(red: 0x11 / 255.0, green: 0x0E / 255.0, blue: 0x10 / 255.0)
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
                if allows(.stop) { stopButton(prominent: true) }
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
            fill: prominent ? palette.elevatedCard : palette.warningFill,
            foreground: prominent ? palette.ink : palette.warningInk,
            border: prominent ? palette.border : palette.warningBorder,
            borderWidth: max(1.5, palette.borderWidth),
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
        let shape = RoundedRectangle(cornerRadius: 16, style: .continuous)
        let resolvedBorderWidth = borderWidth ?? max(1.5, palette.borderWidth)
        return Button(role: role, action: action) {
            HStack(spacing: 8) {
                Image(systemName: systemImage)
                    .font(.system(size: 18, weight: .bold))
                    .accessibilityHidden(true)
                Text(title)
                    .font(.headline.weight(.bold))
                    .multilineTextAlignment(.center)
                    .fixedSize(horizontal: false, vertical: true)
            }
            .foregroundStyle(foreground)
            .padding(.horizontal, 14)
            .padding(.vertical, 10)
            .frame(maxWidth: .infinity, minHeight: Self.minimumActionHeight)
            .background(fill, in: shape)
            .overlay {
                shape.strokeBorder(border, lineWidth: resolvedBorderWidth)
            }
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
