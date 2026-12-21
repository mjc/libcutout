import CutoutMobile
import CutoutMobileFFI
import Foundation
import SwiftUI

struct LightingRouteView: View {
    let model: LightingRouteModel
    let rideModel: CutoutAppModel
    var onBack: (() -> Void)? = nil
    let initialSchedule: MobileMelkScheduleDto?
    let initialScheduleConfirmation: MobileRgbLightingConfirmationStateDto?

    @State private var page: LightingControlPage = .color
    @State private var brightness = 100.0
    @State private var hue = 0.0
    @State private var saturation = 1.0
    @State private var showsPairing = false
    @State private var sessionSchedule: MobileMelkScheduleDto?
    @State private var scheduleConfirmation: MobileRgbLightingConfirmationStateDto?
    @FocusState private var isPresetNameFocused: Bool

    init(
        model: LightingRouteModel,
        rideModel: CutoutAppModel,
        onBack: (() -> Void)? = nil,
        initialSchedule: MobileMelkScheduleDto? = nil,
        initialScheduleConfirmation: MobileRgbLightingConfirmationStateDto? = nil
    ) {
        self.model = model
        self.rideModel = rideModel
        self.onBack = onBack
        self.initialSchedule = initialSchedule
        self.initialScheduleConfirmation = initialScheduleConfirmation
        _sessionSchedule = State(initialValue: initialSchedule)
        _scheduleConfirmation = State(initialValue: initialScheduleConfirmation)
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                HorizonScreenHeader(
                    style: .detail(onBack: onBack),
                    title: localizedAppText("lighting.title"),
                    subtitle: model.isReady
                        ? "\(model.accessoryAlias ?? model.peripheralName ?? localizedAppText("lighting.led_strip")) · \(localizedAppText("lighting.connection.connected"))"
                        : localizedAppText("lighting.led_strip")
                ) {
                    Button {
                        showsPairing = true
                    } label: {
                        Image(systemName: "info.circle")
                            .font(.title3)
                            .foregroundStyle(RideHorizonTheme.mutedInk)
                            .frame(width: 44, height: 44)
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(localizedAppText("lighting.accessory.details"))
                    .accessibilityIdentifier("lighting.accessory-details")
                }
                .padding(.horizontal, -20)
                .accessibilityIdentifier("lighting.header")
                #if DEBUG && targetEnvironment(simulator)
                    .accessibilityValue(model.uiTestBrightnessWriteReceipt ?? "")
                #endif
                if model.isReady {
                    readyControls
                } else {
                    LightingConnectionCard(model: model)
                    LightingUnreadyView(
                        model: model,
                        onOpenDetails: { showsPairing = true }
                    )
                }
                LightingErrorBanner(error: model.controlError)
            }
            .padding(.horizontal, 20)
            .padding(.vertical, 16)
        }
        .horizonScreenCanvas()
        .scrollDismissesKeyboard(.interactively)
        .simultaneousGesture(TapGesture().onEnded { isPresetNameFocused = false })
        .onChange(of: model.requestedBrightness) { _, value in
            brightness = Double(value)
        }
        .onChange(of: model.requestedRed) { updateColorSelection() }
        .onChange(of: model.requestedGreen) { updateColorSelection() }
        .onChange(of: model.requestedBlue) { updateColorSelection() }
        .onChange(of: model.commandStatus) { _, status in
            if sessionSchedule != nil {
                switch status {
                case .confirmed: scheduleConfirmation = .confirmed
                case .unconfirmed: scheduleConfirmation = .unconfirmed
                case .requested: scheduleConfirmation = .unknown
                case .idle: break
                }
            }
        }
        .task {
            startLighting()
        }
        .onDisappear {
            model.stopIfUnpaired()
        }
        .sheet(isPresented: $showsPairing) {
            LightingPairingSheet(model: model)
        }
        .accessibilityIdentifier("dashboard.screen.lighting")
    }

    @ViewBuilder
    private var readyControls: some View {
        VStack(alignment: .leading, spacing: 0) {
            LightingPowerToggle(model: model)
            LightingPreviewSurface(model: model, page: page)
            LightingModeRow(selection: $page)
            LightingControlSurface(model: model, page: page, hue: $hue, saturation: $saturation)
            LightingBrightnessControl(brightness: $brightness, isEnabled: model.isReady, onCommit: commitBrightness)
            if !model.presets.isEmpty || model.canSavePreset {
                LightingPresetsCard(
                    model: model, isEnabled: model.isReady, hue: $hue, saturation: $saturation,
                    isPresetNameFocused: $isPresetNameFocused)
            }
            LightingScheduleCard(
                model: model, savedSchedule: $sessionSchedule, confirmationState: $scheduleConfirmation)
            if model.commandStatus != .idle {
                LightingCommandStatusBanner(status: model.commandStatus)
            }
        }
    }

    private func startLighting() {
        model.selectVehicle(rideModel.selectedRideIdentifier)
        model.start()
        brightness = Double(model.requestedBrightness)
        updateColorSelection()
    }

    private func commitBrightness() {
        guard model.isReady else { return }
        if !model.setBrightness(UInt8(brightness.rounded())) {
            brightness = Double(model.requestedBrightness)
        }
    }

    private func updateColorSelection() {
        let selection = lightingColorSelection(
            red: model.requestedRed,
            green: model.requestedGreen,
            blue: model.requestedBlue
        )
        hue = selection.hue
        saturation = selection.saturation
    }
}

private struct LightingControlSurface: View {
    let model: LightingRouteModel
    let page: LightingControlPage
    @Binding var hue: Double
    @Binding var saturation: Double

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            switch page {
            case .color:
                LightingColorControls(model: model, hue: $hue, saturation: $saturation)
            case .effects, .music:
                LightingPlaybackControls(model: model, page: page)
            }
        }
    }
}

private struct LightingPowerToggle: View {
    let model: LightingRouteModel

    var body: some View {
        HorizonFlatRow(title: localizedAppText("lighting.power")) {
            EmptyView()
        } trailing: {
            Toggle(
                "",
                isOn: Binding(
                    get: { model.requestedPowerOn },
                    set: { _ = model.setPower($0) }
                )
            )
            .labelsHidden()
            .accessibilityLabel(localizedAppText("lighting.power"))
            .tint(RideHorizonTheme.peach)
            .disabled(!model.isReady)
            .accessibilityIdentifier("lighting.power")
        }
    }
}

private struct LightingModeRow: View {
    @Binding var selection: LightingControlPage

    var body: some View {
        HorizonFlatRow(title: localizedAppText("lighting.controls")) {
            EmptyView()
        } trailing: {
            Menu {
                ForEach(LightingControlPage.allCases, id: \.self) { page in
                    Button {
                        selection = page
                    } label: {
                        if selection == page {
                            Label(page.title, systemImage: "checkmark")
                        } else {
                            Text(page.title)
                        }
                    }
                }
            } label: {
                HStack(spacing: 6) {
                    Text(selection.title)
                        .foregroundStyle(RideHorizonTheme.peach)
                    Image(systemName: "chevron.up.chevron.down")
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(RideHorizonTheme.peach)
                }
                .frame(minWidth: 44, minHeight: 44)
                .contentShape(Rectangle())
            }
            .accessibilityLabel(localizedAppText("lighting.controls"))
            .accessibilityValue(selection.title)
            .accessibilityIdentifier("lighting.control-page")
        }
    }
}

private struct LightingConnectionCard: View {
    let model: LightingRouteModel

    var body: some View {
        LightingCard {
            HStack(alignment: .top, spacing: 12) {
                Image(systemName: "lightbulb.led.fill")
                    .font(.title2)
                    .foregroundStyle(RideHorizonTheme.peach)
                    .frame(width: 34, height: 34)
                    .background(
                        RideHorizonTheme.peach.opacity(0.14),
                        in: Circle()
                    )
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 3) {
                    Text(connectionName)
                        .font(.headline)
                    HStack(spacing: 6) {
                        if isRememberedConnecting {
                            ProgressView()
                                .controlSize(.small)
                                .accessibilityHidden(true)
                        }
                        Text(connectionSummary)
                            .font(.subheadline)
                            .foregroundStyle(connectionStatusColor)
                            .accessibilityIdentifier("lighting.connection-state")
                    }
                }
                Spacer(minLength: 8)
            }
        }
    }

    private var isRememberedConnecting: Bool {
        guard model.canEditMetadata else { return false }
        switch model.connectionState {
        case .scanning, .connecting, .discovering, .retrying:
            return true
        case .idle, .ready, .disconnected, .failed:
            return false
        }
    }

    private var connectionName: String {
        if model.isReady {
            return model.accessoryAlias ?? model.peripheralName ?? localizedAppText("lighting.led_strip")
        }
        if model.canEditMetadata {
            return model.accessoryAlias ?? model.peripheralName ?? localizedAppText("lighting.default_name")
        }
        return localizedAppText("lighting.pair.title")
    }

    private var connectionSummary: String {
        switch model.connectionState {
        case .ready: localizedAppText("lighting.connection.connected")
        case .scanning: localizedAppText("lighting.connection.scanning")
        case .connecting, .discovering: localizedAppText("lighting.connection.connecting")
        case .retrying(let attempt, let delayMilliseconds):
            localizedAppText(
                "lighting.connection.retrying",
                Int64(attempt),
                Int64(max(1, Int((delayMilliseconds + 999) / 1000)))
            )
        case .disconnected: localizedAppText("lighting.connection.not_connected")
        case .failed: localizedAppText("lighting.connection.failed")
        case .idle: localizedAppText("lighting.connection.not_connected")
        }
    }

    private var connectionStatusColor: Color {
        switch model.connectionState {
        case .ready: RideHorizonTheme.mint
        case .failed: RideHorizonTheme.coral
        default: RideHorizonTheme.peach
        }
    }
}

private struct LightingUnreadyView: View {
    let model: LightingRouteModel
    let onOpenDetails: () -> Void

    var body: some View {
        LightingCard {
            Text(localizedAppText("lighting.pair.guidance"))
                .font(.subheadline)
                .foregroundStyle(RideHorizonTheme.mutedInk)
                .fixedSize(horizontal: false, vertical: true)
                .accessibilityIdentifier("lighting.pair.guidance")

            if model.canEditMetadata {
                if model.canReconnect || model.connectionState == .idle {
                    Button {
                        model.reconnect()
                    } label: {
                        Label(
                            localizedAppText("lighting.reconnect"),
                            systemImage: "arrow.clockwise"
                        )
                        .frame(maxWidth: .infinity, minHeight: 44)
                    }
                    .buttonStyle(LightingPrimaryButtonStyle())
                    .tint(RideHorizonTheme.peach)
                    .foregroundStyle(RideHorizonTheme.bannerInk)
                    .accessibilityIdentifier("lighting.choose-accessory")
                } else {
                    HStack(spacing: 10) {
                        ProgressView()
                            .controlSize(.small)
                        Text(model.connectionState.displayText)
                            .font(.subheadline)
                            .foregroundStyle(RideHorizonTheme.mutedInk)
                    }
                    .accessibilityIdentifier("lighting.reconnecting-status")

                    Button(localizedAppText("lighting.accessory.details"), action: onOpenDetails)
                        .buttonStyle(.bordered)
                        .frame(maxWidth: .infinity)
                        .accessibilityIdentifier("lighting.choose-accessory")
                }
            } else {
                Button {
                    model.reconnect()
                } label: {
                    Label(
                        localizedAppText("lighting.find_strip"),
                        systemImage: "magnifyingglass"
                    )
                    .frame(maxWidth: .infinity, minHeight: 44)
                }
                .buttonStyle(LightingPrimaryButtonStyle())
                .tint(RideHorizonTheme.peach)
                .foregroundStyle(RideHorizonTheme.bannerInk)
                .accessibilityIdentifier("lighting.choose-accessory")

                if model.connectionState == .scanning && model.candidates.isEmpty {
                    HStack(spacing: 8) {
                        ProgressView()
                            .controlSize(.small)
                        Text(localizedAppText("lighting.scanning"))
                            .font(.footnote)
                            .foregroundStyle(RideHorizonTheme.mutedInk)
                    }
                }

                if !model.candidates.isEmpty && model.canSelectCandidate {
                    Divider()
                    Text(localizedAppText("lighting.pairing.nearby_title"))
                        .font(.headline)
                    ForEach(model.candidates) { candidate in
                        Button {
                            model.selectCandidate(candidate)
                        } label: {
                            HStack {
                                Label(
                                    candidate.name ?? localizedAppText("lighting.pairing.unknown_name"),
                                    systemImage: "lightbulb.led.fill"
                                )
                                Spacer()
                                Text(localizedAppText("lighting.dbm", Int64(candidate.rssi)))
                                    .monospacedDigit()
                                    .foregroundStyle(RideHorizonTheme.mutedInk)
                            }
                            .frame(minHeight: 44)
                        }
                        .buttonStyle(.bordered)
                        .disabled(!model.canSelectCandidate)
                        .accessibilityIdentifier("lighting.candidate.\(candidate.id)")
                    }
                }
            }
        }
    }
}

private struct LightingQuickSwatch: Identifiable, Equatable {
    let id: String
    let labelKey: String
    let red: UInt8
    let green: UInt8
    let blue: UInt8

    var color: Color {
        Color(
            red: Double(red) / 255.0,
            green: Double(green) / 255.0,
            blue: Double(blue) / 255.0
        )
    }

    static let defaults: [LightingQuickSwatch] = [
        LightingQuickSwatch(id: "white", labelKey: "lighting.swatch.white", red: 255, green: 255, blue: 255),
        LightingQuickSwatch(id: "amber", labelKey: "lighting.swatch.amber", red: 255, green: 142, blue: 83),
        LightingQuickSwatch(id: "pink", labelKey: "lighting.swatch.pink", red: 255, green: 158, blue: 187),
        LightingQuickSwatch(id: "lilac", labelKey: "lighting.swatch.lilac", red: 193, green: 158, blue: 255),
        LightingQuickSwatch(id: "blue", labelKey: "lighting.swatch.blue", red: 135, green: 206, blue: 255),
        LightingQuickSwatch(id: "mint", labelKey: "lighting.swatch.mint", red: 134, green: 232, blue: 198),
        LightingQuickSwatch(id: "ivory", labelKey: "lighting.swatch.ivory", red: 255, green: 243, blue: 201),
    ]
}

/// Illustrative sample of the selected color along a strip; does not claim live controller geometry.
private struct LightingPreviewSurface: View {
    let model: LightingRouteModel
    let page: LightingControlPage

    private var effectTempoSeconds: Double {
        if page == .music {
            return 0.68
        }
        let speed: Double
        if case .effect(_, let currentSpeed) = model.requestedPlayback {
            speed = Double(255 - currentSpeed)
        } else {
            speed = 127
        }
        return max(0.24, 1.8 - (1.56 * speed) / 255.0)
    }

    var body: some View {
        Group {
            switch page {
            case .color:
                LightingIllustrativeColorStrip(
                    red: model.requestedRed,
                    green: model.requestedGreen,
                    blue: model.requestedBlue,
                    brightness: model.requestedBrightness,
                    isPoweredOn: model.requestedPowerOn
                )
            case .effects, .music:
                LightingMeterPreview(
                    isMusic: page == .music,
                    brightness: model.requestedBrightness,
                    isPoweredOn: model.requestedPowerOn,
                    tempoSeconds: effectTempoSeconds
                )
            }
        }
        .padding(.vertical, 12)
    }
}

private struct LightingIllustrativeColorStrip: View {
    let red: UInt8
    let green: UInt8
    let blue: UInt8
    let brightness: UInt8
    let isPoweredOn: Bool

    private var sampleColor: Color {
        Color(
            red: Double(red) / 255.0,
            green: Double(green) / 255.0,
            blue: Double(blue) / 255.0
        )
    }

    var body: some View {
        GeometryReader { proxy in
            let width = max(proxy.size.width, 1)
            let height = max(proxy.size.height, 1)
            let dotCount = 30
            let horizontalInset: CGFloat = 10
            let usableWidth = max(width - horizontalInset * 2, 1)
            let outputOpacity = isPoweredOn ? Double(brightness) / 100 : 0

            ZStack {
                RoundedRectangle(cornerRadius: 18, style: .continuous)
                    .fill(Color(red: 25 / 255, green: 20 / 255, blue: 35 / 255))
                    .overlay {
                        RadialGradient(
                            colors: [sampleColor.opacity(0.30), sampleColor.opacity(0.02), .clear], center: .center,
                            startRadius: 2, endRadius: width * 0.55
                        )
                        .opacity(outputOpacity)
                        .clipShape(RoundedRectangle(cornerRadius: 18, style: .continuous))
                    }
                ForEach(0..<dotCount, id: \.self) { index in
                    let progress = Double(index) / Double(max(dotCount - 1, 1))
                    let x = horizontalInset + usableWidth * progress
                    let baseY = height * (0.39 + sin((Double(index) - 3.0) / 4.0) * 0.17)
                    Circle()
                        .fill(sampleColor)
                        .frame(width: 7, height: 7)
                        .shadow(color: sampleColor.opacity(0.78), radius: 5)
                        .opacity(outputOpacity)
                        .position(x: x, y: baseY)
                    Circle()
                        .fill(sampleColor)
                        .frame(width: 7, height: 7)
                        .shadow(color: sampleColor.opacity(0.78), radius: 5)
                        .opacity(outputOpacity)
                        .position(x: x, y: baseY + 18)
                }
            }
        }
        .frame(height: 84)
        .accessibilityHidden(true)
        .accessibilityIdentifier("lighting.illustrative-strip")
    }
}

private struct LightingMeterPreview: View {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    let isMusic: Bool
    let brightness: UInt8
    let isPoweredOn: Bool
    let tempoSeconds: Double

    private static let meterFill = Color(red: 0xAA / 255.0, green: 0xA6 / 255.0, blue: 0xB2 / 255.0)

    var body: some View {
        VStack(spacing: 6) {
            TimelineView(.animation(paused: !isPoweredOn || reduceMotion)) { context in
                let elapsed = (!isPoweredOn || reduceMotion) ? 0 : context.date.timeIntervalSinceReferenceDate
                Canvas { graphics, size in
                    let count = 30
                    let horizontalInset: CGFloat = 8
                    let usableWidth = max(size.width - horizontalInset * 2, 1)
                    let step = usableWidth / CGFloat(max(count - 1, 1))
                    let opacity = isPoweredOn ? Double(brightness) / 100.0 : 0.0
                    let phaseSpeed = (2.0 * .pi) / max(tempoSeconds, 0.24)
                    for index in 0..<count {
                        let baseHeight = 11.0 + 38.0 * pow(sin(Double(index) * 0.33), 2)
                        let pulse = 0.55 + 0.45 * sin(elapsed * phaseSpeed + Double(index) * 0.55)
                        let barHeight = CGFloat(baseHeight * (reduceMotion ? 1.0 : pulse))
                        let x = horizontalInset + CGFloat(index) * step - 2
                        let y = (size.height - barHeight) * 0.5
                        let rect = CGRect(x: x, y: y, width: 4, height: barHeight)
                        graphics.fill(
                            Path(roundedRect: rect, cornerRadius: 2),
                            with: .color(Self.meterFill.opacity(opacity))
                        )
                    }
                }
                .frame(height: 84)
            }
            Text(
                isMusic
                    ? "Controller microphone · Sample rhythm"
                    : "Tempo preview · The strip sets the colors"
            )
            .font(.caption)
            .foregroundStyle(RideHorizonTheme.mutedInk)
            .multilineTextAlignment(.center)
        }
        .accessibilityHidden(true)
        .accessibilityIdentifier("lighting.meter-preview")
    }
}

private struct LightingColorControls: View {
    let model: LightingRouteModel
    @Binding var hue: Double
    @Binding var saturation: Double
    @State private var isCustomColorExpanded = false

    var body: some View {
        LightingCard {
            HStack(spacing: 12) {
                ForEach(LightingQuickSwatch.defaults) { swatch in
                    let isSelected =
                        model.requestedPlayback == .solid
                        && model.requestedRed == swatch.red
                        && model.requestedGreen == swatch.green
                        && model.requestedBlue == swatch.blue
                    Button {
                        if model.setSolidColor(red: swatch.red, green: swatch.green, blue: swatch.blue) {
                            updateColorSelection()
                        }
                    } label: {
                        Circle()
                            .fill(swatch.color)
                            .frame(width: 38, height: 38)
                            .padding(2)
                            .overlay(
                                Circle()
                                    .stroke(
                                        isSelected ? Color.white : Color.clear,
                                        lineWidth: 2.5
                                    )
                            )
                            .frame(minWidth: 44, minHeight: 44)
                            .contentShape(Circle())
                    }
                    .buttonStyle(.plain)
                    .disabled(!model.isReady)
                    .accessibilityLabel(localizedAppText(swatch.labelKey))
                    .accessibilityAddTraits(isSelected ? .isSelected : [])
                    .accessibilityIdentifier("lighting.swatch.\(swatch.id)")
                }
            }
            .frame(maxWidth: .infinity)

            DisclosureGroup(localizedAppText("lighting.custom_color"), isExpanded: $isCustomColorExpanded) {
                VStack(alignment: .leading, spacing: 12) {
                    HStack {
                        Text(localizedAppText("lighting.solid_color")).font(.subheadline.weight(.semibold))
                        Spacer()
                        Button(action: setWhite) {
                            Image(systemName: "eyedropper")
                        }
                        .buttonStyle(.bordered)
                        .disabled(!model.isReady)
                        .accessibilityLabel(localizedAppText("lighting.set_white"))
                        .accessibilityIdentifier("lighting.color-picker.reset")
                    }
                    LightingColorWheel(
                        hue: $hue,
                        saturation: $saturation,
                        red: model.requestedRed,
                        green: model.requestedGreen,
                        blue: model.requestedBlue,
                        onUpdate: updateColor
                    )
                    .frame(maxWidth: .infinity)
                    .disabled(!model.isReady)
                    .accessibilityIdentifier("lighting.color-wheel")
                }
                .padding(.top, 8)
            }
            .tint(RideHorizonTheme.peach)
            .accessibilityIdentifier("lighting.custom-color")
        }
    }

    private func setWhite() {
        if model.setSolidColor(red: 255, green: 255, blue: 255) {
            hue = 0
            saturation = 0
        } else {
            updateColorSelection()
        }
    }

    private func updateColor(red: UInt8, green: UInt8, blue: UInt8, isFinal: Bool) {
        guard model.isReady else { return }
        if isFinal {
            if !model.setSolidColor(red: red, green: green, blue: blue) {
                updateColorSelection()
            }
        } else {
            model.previewSolidColor(red: red, green: green, blue: blue)
        }
    }

    private func updateColorSelection() {
        let selection = lightingColorSelection(
            red: model.requestedRed,
            green: model.requestedGreen,
            blue: model.requestedBlue
        )
        hue = selection.hue
        saturation = selection.saturation
    }
}

private struct LightingBrightnessControl: View {
    @Binding var brightness: Double
    let isEnabled: Bool
    let onCommit: () -> Void

    var body: some View {
        LightingCard {
            HStack {
                HorizonSectionLabel(localizedAppText("lighting.brightness"))
                Spacer()
                Text(localizedAppText("lighting.percent", Int64(brightness)))
                    .monospacedDigit()
                    .foregroundStyle(RideHorizonTheme.mutedInk)
            }
            HStack(spacing: 10) {
                Image(systemName: "sun.min")
                    .foregroundStyle(RideHorizonTheme.mutedInk)
                    .accessibilityHidden(true)
                Slider(value: $brightness, in: 0...100, step: 1) { editing in
                    if !editing, isEnabled { onCommit() }
                }
                .disabled(!isEnabled)
                .tint(RideHorizonTheme.peach)
                .accessibilityIdentifier("lighting.brightness")
                .accessibilityLabel(localizedAppText("lighting.brightness"))
                .accessibilityValue(localizedAppText("lighting.percent_accessibility", Int64(brightness)))
                Image(systemName: "sun.max")
                    .foregroundStyle(RideHorizonTheme.mutedInk)
                    .accessibilityHidden(true)
            }
        }
    }
}

private struct LightingScheduleCard: View {
    let model: LightingRouteModel
    @Binding var savedSchedule: MobileMelkScheduleDto?
    @Binding var confirmationState: MobileRgbLightingConfirmationStateDto?

    @State private var isDraftOpen = false
    @State private var draftPowerOn = true
    @State private var draftTime = Date()
    @State private var draftHasChosenTime = false
    @State private var draftDaysMask: UInt8 = 0
    @State private var draftEnabled = true

    private let weekdayLabels: [(mask: UInt8, key: String)] = [
        (1 << 0, "lighting.schedule.day.mon"),
        (1 << 1, "lighting.schedule.day.tue"),
        (1 << 2, "lighting.schedule.day.wed"),
        (1 << 3, "lighting.schedule.day.thu"),
        (1 << 4, "lighting.schedule.day.fri"),
        (1 << 5, "lighting.schedule.day.sat"),
        (1 << 6, "lighting.schedule.day.sun"),
    ]

    var body: some View {
        LightingCard {
            Toggle(
                localizedAppText("lighting.schedule"),
                isOn: Binding(
                    get: { isDraftOpen || savedSchedule?.enabled == true },
                    set: { enabled in
                        if enabled {
                            loadSavedIntoDraftIfAvailable()
                            isDraftOpen = true
                        } else {
                            isDraftOpen = false
                            if let existing = savedSchedule, existing.enabled {
                                let disabledSchedule = MobileMelkScheduleDto(
                                    powerOn: existing.powerOn,
                                    hour: existing.hour,
                                    minute: existing.minute,
                                    days: existing.days,
                                    enabled: false
                                )
                                if model.setSchedule(disabledSchedule) {
                                    savedSchedule = disabledSchedule
                                    confirmationState = .unknown
                                }
                            }
                        }
                    }
                )
            )
            .font(.headline)
            .tint(RideHorizonTheme.peach)
            .disabled(!model.isReady)
            .accessibilityIdentifier("lighting.schedule")

            if let savedSchedule, !isDraftOpen {
                scheduleSummaryRow(for: savedSchedule)
                Button(localizedAppText("lighting.schedule.edit")) {
                    loadSavedIntoDraftIfAvailable()
                    isDraftOpen = true
                }
                .buttonStyle(.bordered)
                .accessibilityIdentifier("lighting.schedule.edit")
            } else if isDraftOpen {
                Divider()
                HStack {
                    Text(
                        localizedAppText(
                            savedSchedule == nil
                                ? "lighting.schedule.new_draft"
                                : "lighting.schedule.saved_label"
                        )
                    )
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(savedSchedule == nil ? RideHorizonTheme.peach : RideHorizonTheme.mutedInk)
                    Spacer()
                    if let statusText = scheduleStatusText {
                        Text(statusText)
                            .font(.caption)
                            .foregroundStyle(scheduleStatusColor)
                            .accessibilityIdentifier("lighting.schedule.status")
                    }
                }

                Picker(localizedAppText("lighting.schedule.action"), selection: $draftPowerOn) {
                    Text(localizedAppText("lighting.schedule.turn_on")).tag(true)
                    Text(localizedAppText("lighting.schedule.turn_off")).tag(false)
                }
                .pickerStyle(.segmented)
                .accessibilityIdentifier("lighting.schedule.action")

                DatePicker(
                    localizedAppText("lighting.schedule.time"),
                    selection: Binding(
                        get: { draftTime },
                        set: { newValue in
                            draftTime = newValue
                            draftHasChosenTime = true
                        }
                    ),
                    displayedComponents: .hourAndMinute
                )
                .accessibilityIdentifier("lighting.schedule.time")

                VStack(alignment: .leading, spacing: 6) {
                    Text(localizedAppText("lighting.schedule.repeat"))
                        .font(.subheadline)
                        .foregroundStyle(RideHorizonTheme.mutedInk)
                    HStack(spacing: 6) {
                        ForEach(weekdayLabels, id: \.mask) { day in
                            let selected = (draftDaysMask & day.mask) != 0
                            Button {
                                draftDaysMask ^= day.mask
                            } label: {
                                Text(localizedAppText(day.key))
                                    .font(.caption.weight(.semibold))
                                    .frame(maxWidth: .infinity, minHeight: 36)
                                    .background(
                                        selected ? RideHorizonTheme.peach.opacity(0.24) : RideHorizonTheme.cardSurface,
                                        in: RoundedRectangle(cornerRadius: 8)
                                    )
                                    .overlay(
                                        RoundedRectangle(cornerRadius: 8)
                                            .stroke(
                                                selected ? RideHorizonTheme.peach : RideHorizonTheme.divider,
                                                lineWidth: 1
                                            )
                                    )
                            }
                            .buttonStyle(.plain)
                            .foregroundStyle(selected ? RideHorizonTheme.peach : RideHorizonTheme.ink)
                            .accessibilityAddTraits(selected ? .isSelected : [])
                            .accessibilityIdentifier("lighting.schedule.day.\(day.mask)")
                        }
                    }
                    if draftDaysMask == 0 {
                        Text(localizedAppText("lighting.schedule.once"))
                            .font(.caption)
                            .foregroundStyle(RideHorizonTheme.mutedInk)
                    }
                }

                Toggle(localizedAppText("lighting.schedule.enabled"), isOn: $draftEnabled)
                    .tint(RideHorizonTheme.peach)
                    .accessibilityIdentifier("lighting.schedule.enabled")

                HStack(spacing: 10) {
                    Button(localizedAppText("common.cancel")) {
                        isDraftOpen = false
                    }
                    .buttonStyle(.bordered)
                    .frame(minHeight: 44)
                    .accessibilityIdentifier("lighting.schedule.cancel")

                    Button {
                        submitDraft()
                    } label: {
                        Text(localizedAppText("lighting.schedule.send"))
                            .frame(maxWidth: .infinity, minHeight: 44)
                    }
                    .buttonStyle(LightingPrimaryButtonStyle())
                    .tint(RideHorizonTheme.peach)
                    .foregroundStyle(RideHorizonTheme.bannerInk)
                    .disabled(!model.isReady || (!draftHasChosenTime && savedSchedule == nil))
                    .accessibilityIdentifier("lighting.schedule.save")
                }
            }
        }
        .onChange(of: savedSchedule) { _, updated in
            if let updated {
                applyToDraft(updated)
            }
        }
    }

    private func scheduleSummaryRow(for schedule: MobileMelkScheduleDto) -> some View {
        let actionText = localizedAppText(
            schedule.powerOn ? "lighting.schedule.turn_on" : "lighting.schedule.turn_off"
        )
        let timeText = String(format: "%02d:%02d", schedule.hour, schedule.minute)
        return VStack(alignment: .leading, spacing: 4) {
            Text("\(actionText) · \(timeText)")
                .font(.subheadline.weight(.semibold))
                .monospacedDigit()
            if let statusText = scheduleStatusText {
                Text(statusText)
                    .font(.caption)
                    .foregroundStyle(scheduleStatusColor)
                    .accessibilityIdentifier("lighting.schedule.status")
            }
        }
    }

    private var scheduleStatusText: String? {
        guard savedSchedule != nil else { return nil }
        switch confirmationState {
        case .confirmed:
            return localizedAppText("lighting.status.confirmed")
        case .unconfirmed:
            return localizedAppText("lighting.status.unconfirmed")
        case .unknown, nil:
            return localizedAppText("lighting.status.pending")
        }
    }

    private var scheduleStatusColor: Color {
        switch confirmationState {
        case .confirmed: RideHorizonTheme.mint
        case .unconfirmed: RideHorizonTheme.coral
        case .unknown, nil: RideHorizonTheme.mutedInk
        }
    }

    private func loadSavedIntoDraftIfAvailable() {
        if let savedSchedule {
            applyToDraft(savedSchedule)
        } else {
            draftPowerOn = true
            draftTime = Date()
            draftHasChosenTime = false
            draftDaysMask = 0
            draftEnabled = true
        }
    }

    private func applyToDraft(_ schedule: MobileMelkScheduleDto) {
        draftPowerOn = schedule.powerOn
        draftDaysMask = schedule.days
        draftEnabled = schedule.enabled
        draftHasChosenTime = true
        var components = Calendar.current.dateComponents([.year, .month, .day], from: Date())
        components.hour = Int(schedule.hour)
        components.minute = Int(schedule.minute)
        draftTime = Calendar.current.date(from: components) ?? Date()
    }

    private func submitDraft() {
        let parts = Calendar.current.dateComponents([.hour, .minute], from: draftTime)
        guard let hour = parts.hour, let minute = parts.minute else { return }
        let schedule = MobileMelkScheduleDto(
            powerOn: draftPowerOn,
            hour: UInt8(hour),
            minute: UInt8(minute),
            days: draftDaysMask,
            enabled: draftEnabled
        )
        if model.setSchedule(schedule) {
            savedSchedule = schedule
            confirmationState = .unknown
        }
    }
}

private struct LightingCommandStatusBanner: View {
    let status: MelkLightingCommandStatus

    var body: some View {
        LightingCard {
            HStack(spacing: 10) {
                switch status {
                case .requested:
                    ProgressView()
                        .controlSize(.small)
                case .confirmed:
                    Image(systemName: "checkmark.circle.fill")
                        .foregroundStyle(RideHorizonTheme.mint)
                case .idle, .unconfirmed:
                    Image(systemName: "info.circle")
                        .foregroundStyle(RideHorizonTheme.mutedInk)
                }
                Text(statusMessage)
                    .font(.footnote)
                    .foregroundStyle(status == .confirmed ? RideHorizonTheme.mint : RideHorizonTheme.mutedInk)
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityIdentifier("lighting.command-status")
            }
        }
    }

    private var statusMessage: String {
        switch status {
        case .idle:
            ""
        case .unconfirmed:
            localizedAppText("lighting.status.unconfirmed")
        case .requested:
            localizedAppText("lighting.status.pending")
        case .confirmed:
            localizedAppText("lighting.status.confirmed")
        }
    }
}

private struct LightingPresetsCard: View {
    let model: LightingRouteModel
    let isEnabled: Bool
    @Binding var hue: Double
    @Binding var saturation: Double
    @State private var presetName = ""
    @FocusState.Binding var isPresetNameFocused: Bool

    var body: some View {
        LightingCard {
            Label(localizedAppText("lighting.preset.scenes"), systemImage: "square.stack.3d.up.fill").font(.headline)
            VStack(alignment: .leading, spacing: 10) {
                if !model.presets.isEmpty {
                    ForEach(model.presets, id: \.name) { preset in
                        Button(action: { apply(preset) }) {
                            VStack(alignment: .leading, spacing: 3) {
                                HStack {
                                    Text(preset.name)
                                    Spacer()
                                    Text(localizedAppText("lighting.percent", Int64(preset.requested.brightness)))
                                        .monospacedDigit()
                                        .foregroundStyle(.secondary)
                                }
                                Text(sceneSummary(for: preset.requested))
                                    .font(.caption)
                                    .foregroundStyle(RideHorizonTheme.mutedInk)
                            }
                        }
                        .buttonStyle(.bordered)
                        .disabled(!isEnabled)
                        .accessibilityIdentifier("lighting.preset.\(preset.name)")
                        .contextMenu {
                            Button(localizedAppText("lighting.preset.replace")) {
                                _ = model.replacePreset(named: preset.name)
                            }
                            .disabled(!model.canSavePreset)
                            Button(localizedAppText("lighting.preset.delete"), role: .destructive) {
                                _ = model.deletePreset(named: preset.name)
                            }
                        }
                    }
                }
            }
            .contentShape(Rectangle())
            .onTapGesture { isPresetNameFocused = false }
            HStack {
                TextField(localizedAppText("lighting.preset.name"), text: $presetName)
                    .textFieldStyle(.roundedBorder)
                    .focused($isPresetNameFocused)
                    .submitLabel(.done)
                    .onSubmit { isPresetNameFocused = false }
                Button(localizedAppText("lighting.save"), action: save)
                    .buttonStyle(LightingPrimaryButtonStyle())
                    .tint(RideHorizonTheme.peach)
                    .foregroundStyle(RideHorizonTheme.bannerInk)
                    .disabled(
                        !model.canSavePreset || presetName.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                    )
                    .accessibilityIdentifier("lighting.preset.save")
            }
        }
        .background {
            Rectangle()
                .fill(.clear)
                .contentShape(Rectangle())
                .onTapGesture { isPresetNameFocused = false }
        }
    }

    private func sceneSummary(for requested: MobileMelkLightingRestoreStateDto) -> String {
        switch requested.playback {
        case .effect(let pattern, let speed):
            return localizedAppText(
                "lighting.preset.effect_summary",
                LightingPatternCatalog.name(for: Int(pattern)),
                Int64(speed)
            )
        case .music(_, let sensitivity):
            return localizedAppText("lighting.preset.music_summary", Int64(sensitivity))
        case .solid, nil:
            return localizedAppText("lighting.preset.solid_summary", Int64(requested.brightness))
        }
    }

    private func apply(_ preset: MobileRgbLightingPresetDto) {
        model.applyPreset(preset)
        updateColorSelection()
    }

    private func save() {
        guard model.savePreset(named: presetName) else { return }
        presetName = ""
        isPresetNameFocused = false
    }

    private func updateColorSelection() {
        let selection = lightingColorSelection(
            red: model.requestedRed,
            green: model.requestedGreen,
            blue: model.requestedBlue
        )
        hue = selection.hue
        saturation = selection.saturation
    }
}

private struct LightingErrorBanner: View {
    let error: String?

    @ViewBuilder
    var body: some View {
        if let error {
            Label(error, systemImage: "exclamationmark.triangle")
                .font(.footnote)
                .foregroundStyle(RideHorizonTheme.amber)
                .accessibilityIdentifier("lighting.control-error")
        }
    }
}

private struct LightingCard<Content: View>: View {
    @ViewBuilder let content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            content
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

private struct LightingColorWheel: View {
    @Binding var hue: Double
    @Binding var saturation: Double
    let red: UInt8
    let green: UInt8
    let blue: UInt8
    let onUpdate: (UInt8, UInt8, UInt8, Bool) -> Void

    var body: some View {
        GeometryReader { proxy in
            let size = min(proxy.size.width, proxy.size.height)
            let radius = size / 2
            let pointerRadius = max(0, radius - 14) * saturation
            let pointerAngle = hue * 2 * .pi
            let pointerX = radius + cos(pointerAngle) * pointerRadius
            let pointerY = radius + sin(pointerAngle) * pointerRadius

            wheelCanvas(size: size, radius: radius, pointerX: pointerX, pointerY: pointerY)
                .frame(width: size, height: size)
                .contentShape(Circle())
                .gesture(
                    DragGesture(minimumDistance: 0).onChanged { value in
                        update(at: value.location, in: size, isFinal: false)
                    }.onEnded { value in
                        update(at: value.location, in: size, isFinal: true)
                    }
                )
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(localizedAppText("lighting.color_wheel"))
                .accessibilityValue(accessibilityValueText)
                .accessibilityHint(localizedAppText("lighting.color_wheel.hint"))
                .accessibilityIdentifier("lighting.color-wheel.control")
                .accessibilityRepresentation {
                    VStack {
                        Slider(value: hueAccessibilityBinding, in: 0...1)
                            .accessibilityLabel(localizedAppText("lighting.hue"))
                        Slider(value: saturationAccessibilityBinding, in: 0...1)
                            .accessibilityLabel(localizedAppText("lighting.saturation"))
                    }
                }
        }
        .aspectRatio(1, contentMode: .fit)
        .frame(maxWidth: 300)
        .frame(maxWidth: .infinity)
    }

    private func wheelCanvas(size: CGFloat, radius: CGFloat, pointerX: CGFloat, pointerY: CGFloat) -> some View {
        ZStack {
            Circle()
                .fill(
                    AngularGradient(
                        gradient: Gradient(colors: [
                            Color(red: 0.95, green: 0.18, blue: 0.22),
                            Color(red: 1.0, green: 0.68, blue: 0.16),
                            Color(red: 0.45, green: 0.82, blue: 0.34),
                            Color(red: 0.18, green: 0.78, blue: 0.78),
                            Color(red: 0.25, green: 0.48, blue: 0.95),
                            Color(red: 0.68, green: 0.35, blue: 0.92),
                            Color(red: 0.95, green: 0.18, blue: 0.22),
                        ]),
                        center: .center
                    ))
            Circle()
                .fill(
                    RadialGradient(
                        colors: [.white, .white.opacity(0)],
                        center: .center,
                        startRadius: 0,
                        endRadius: radius
                    ))
            Circle().stroke(RideHorizonTheme.divider, lineWidth: 1)
            Circle()
                .fill(
                    Color(
                        red: Double(red) / 255.0,
                        green: Double(green) / 255.0,
                        blue: Double(blue) / 255.0
                    )
                )
                .frame(width: size * 0.44, height: size * 0.44)
                .overlay(Circle().stroke(.white.opacity(0.35), lineWidth: 1))
            Circle()
                .fill(.white)
                .frame(width: 28, height: 28)
                .overlay(Circle().stroke(.black.opacity(0.5), lineWidth: 2))
                .position(x: pointerX, y: pointerY)
        }
    }

    private func update(at location: CGPoint, in size: CGFloat, isFinal: Bool) {
        let center = CGPoint(x: size / 2, y: size / 2)
        let dx = location.x - center.x
        let dy = location.y - center.y
        let radius = max(1, size / 2 - 14)
        let distance = min(radius, hypot(dx, dy))
        saturation = max(0, min(1, distance / radius))
        var angle = atan2(dy, dx) / (2 * .pi)
        if angle < 0 { angle += 1 }
        hue = angle
        let rgb = Self.rgb(hue: hue, saturation: saturation)
        onUpdate(rgb.red, rgb.green, rgb.blue, isFinal)
    }

    private func emitAccessibleColor() {
        let rgb = Self.rgb(hue: hue, saturation: saturation)
        onUpdate(rgb.red, rgb.green, rgb.blue, true)
    }

    private var accessibilityValueText: String {
        let hueDegrees = Int(hue * 360)
        let saturationPercent = Int(saturation * 100)
        return localizedAppText("lighting.color_wheel.value", Int64(hueDegrees), Int64(saturationPercent))
    }

    private var hueAccessibilityBinding: Binding<Double> {
        Binding(
            get: { hue },
            set: { newValue in
                hue = newValue
                emitAccessibleColor()
            }
        )
    }

    private var saturationAccessibilityBinding: Binding<Double> {
        Binding(
            get: { saturation },
            set: { newValue in
                saturation = newValue
                emitAccessibleColor()
            }
        )
    }

    private static func rgb(hue: Double, saturation: Double) -> (red: UInt8, green: UInt8, blue: UInt8) {
        let scaled = hue * 6
        let sector = Int(scaled.rounded(.down)) % 6
        let fraction = scaled - floor(scaled)
        let value = 1.0
        let p = value * (1 - saturation)
        let q = value * (1 - fraction * saturation)
        let t = value * (1 - (1 - fraction) * saturation)
        let channels: (Double, Double, Double) =
            switch sector {
            case 0: (value, t, p)
            case 1: (q, value, p)
            case 2: (p, value, t)
            case 3: (p, q, value)
            case 4: (t, p, value)
            default: (value, p, q)
            }
        return (
            UInt8((channels.0 * 255).rounded()),
            UInt8((channels.1 * 255).rounded()),
            UInt8((channels.2 * 255).rounded())
        )
    }
}

private struct LightingPairingSheet: View {
    let model: LightingRouteModel
    @Environment(\.dismiss) private var dismiss
    @State private var accessoryAlias = ""
    @State private var showsForgetConfirmation = false

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    pairingStatusCard
                    if model.canReconnect {
                        Button {
                            model.reconnect()
                        } label: {
                            Label(localizedAppText("lighting.retry"), systemImage: "arrow.clockwise")
                                .frame(maxWidth: .infinity)
                        }
                        .buttonStyle(LightingPrimaryButtonStyle())
                        .accessibilityIdentifier("lighting.pairing.connect")
                    }

                    if !model.candidates.isEmpty && model.canSelectCandidate {
                        LightingCard {
                            Text(localizedAppText("lighting.pairing.nearby_title"))
                                .font(.headline)
                            ForEach(model.candidates) { candidate in
                                Button {
                                    model.selectCandidate(candidate)
                                } label: {
                                    HStack {
                                        Label(
                                            candidate.name ?? localizedAppText("lighting.pairing.unknown_name"),
                                            systemImage: "lightbulb.led.fill")
                                        Spacer()
                                        Text(localizedAppText("lighting.dbm", Int64(candidate.rssi)))
                                            .monospacedDigit()
                                            .foregroundStyle(RideHorizonTheme.mutedInk)
                                    }
                                }
                                .buttonStyle(.bordered)
                                .disabled(!model.canSelectCandidate)
                                .accessibilityIdentifier("lighting.candidate.\(candidate.id)")
                            }
                        }
                    }

                    if model.canEditMetadata {
                        Toggle(
                            localizedAppText("lighting.restore.toggle"),
                            isOn: Binding(
                                get: { model.restoreEnabled },
                                set: { model.setRestoreEnabled($0) }
                            )
                        )
                        .tint(RideHorizonTheme.peach)
                        .disabled(!model.canEditMetadata)
                        .accessibilityIdentifier("lighting.restore-toggle")
                        metadataCard
                    }

                    if model.canEditMetadata {
                        Button(localizedAppText("lighting.forget"), role: .destructive) {
                            showsForgetConfirmation = true
                        }
                        .buttonStyle(.bordered)
                        .frame(maxWidth: .infinity)
                        .accessibilityIdentifier("lighting.forget-accessory")
                    }
                }
                .padding(20)
            }
            .background(RideHorizonTheme.canvas.ignoresSafeArea())
            .navigationTitle(localizedAppText("lighting.add"))
            #if os(iOS)
                .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(localizedAppText("lighting.back")) { dismiss() }
                }
            }
        }
        .task {
            accessoryAlias = model.accessoryAlias ?? ""
        }
        .confirmationDialog(
            localizedAppText("lighting.forget.confirm_title"),
            isPresented: $showsForgetConfirmation,
            titleVisibility: .visible
        ) {
            Button(localizedAppText("lighting.forget"), role: .destructive) {
                model.forgetAccessory()
                dismiss()
            }
        } message: {
            Text(localizedAppText("lighting.forget.confirm_message"))
        }
    }

    private var pairingStatusCard: some View {
        LightingCard {
            HStack(spacing: 12) {
                Image(systemName: "lightbulb.led.fill")
                    .foregroundStyle(RideHorizonTheme.peach)
                VStack(alignment: .leading, spacing: 3) {
                    Text(
                        model.isReady
                            ? model.accessoryAlias ?? model.peripheralName ?? localizedAppText("lighting.default_name")
                            : localizedAppText("lighting.default_name")
                    )
                    .font(.headline)
                    Text(
                        model.isReady
                            ? localizedAppText("lighting.connection.connected") : model.connectionState.displayText
                    )
                    .font(.subheadline)
                    .foregroundStyle(RideHorizonTheme.mutedInk)
                }
            }
        }
    }

    private var metadataCard: some View {
        LightingCard {
            Text(localizedAppText("lighting.alias"))
                .font(.headline)
            TextField(localizedAppText("lighting.alias.placeholder"), text: $accessoryAlias)
                .textFieldStyle(.roundedBorder)
                .accessibilityIdentifier("lighting.accessory-alias")

            Button(localizedAppText("lighting.save_details")) {
                model.saveAccessoryName(accessoryAlias)
            }
            .buttonStyle(.bordered)
            .frame(maxWidth: .infinity)
            .disabled(!model.canEditMetadata)
            .accessibilityIdentifier("lighting.save-accessory-details")
        }
    }
}

private struct LightingPrimaryButtonStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.headline.weight(.bold))
            .foregroundStyle(RideHorizonTheme.bannerInk)
            .padding(.horizontal, 16)
            .frame(minHeight: 54)
            .frame(maxWidth: .infinity)
            .background(
                RideHorizonTheme.peach.opacity(configuration.isPressed ? 0.82 : 1),
                in: RoundedRectangle(cornerRadius: 14)
            )
    }
}
