import CutoutMobileFFI
import SwiftUI

/// Helper metadata for Ride cockpit face styles, palettes, and tiles.
public enum RideDisplayPreferencesCatalog {
    public static let allFaceStyles: [MobileRideFaceStyleDto] = [
        .fused,
        .trailMap,
        .envelopeRibbon,
        .roadSign,
        .mechanicalCounter,
        .sweptArc,
    ]

    public static let allPalettes: [MobileRidePaletteDto] = [
        .trailPine,
        .graphiteSignal,
        .systemAdaptive,
    ]

    public static func title(for faceStyle: MobileRideFaceStyleDto) -> String {
        switch faceStyle {
        case .fused: pevLocalizedText("ride.display.face.fused.title")
        case .trailMap: pevLocalizedText("ride.display.face.trail_map.title")
        case .envelopeRibbon: pevLocalizedText("ride.display.face.envelope_ribbon.title")
        case .roadSign: pevLocalizedText("ride.display.face.road_sign.title")
        case .mechanicalCounter: pevLocalizedText("ride.display.face.mechanical_counter.title")
        case .sweptArc: pevLocalizedText("ride.display.face.swept_arc.title")
        }
    }

    public static func description(for faceStyle: MobileRideFaceStyleDto) -> String {
        switch faceStyle {
        case .fused: pevLocalizedText("ride.display.face.fused.description")
        case .trailMap: pevLocalizedText("ride.display.face.trail_map.description")
        case .envelopeRibbon: pevLocalizedText("ride.display.face.envelope_ribbon.description")
        case .roadSign: pevLocalizedText("ride.display.face.road_sign.description")
        case .mechanicalCounter: pevLocalizedText("ride.display.face.mechanical_counter.description")
        case .sweptArc: pevLocalizedText("ride.display.face.swept_arc.description")
        }
    }

    public static func title(for palette: MobileRidePaletteDto) -> String {
        switch palette {
        case .trailPine: pevLocalizedText("ride.display.palette.trail_pine.title")
        case .graphiteSignal: pevLocalizedText("ride.display.palette.graphite_signal.title")
        case .systemAdaptive: pevLocalizedText("ride.display.palette.system_adaptive.title")
        }
    }

    public static func description(for palette: MobileRidePaletteDto) -> String {
        switch palette {
        case .trailPine: pevLocalizedText("ride.display.palette.trail_pine.description")
        case .graphiteSignal: pevLocalizedText("ride.display.palette.graphite_signal.description")
        case .systemAdaptive: pevLocalizedText("ride.display.palette.system_adaptive.description")
        }
    }
}

/// Reusable Form for configuring the Ride cockpit face, palette, alarm gate, and telemetry tiles.
public struct RideDisplaySettingsView: View {
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.colorSchemeContrast) private var colorSchemeContrast

    let vehicleKind: MobileVehicleKindDto
    let preferences: MobileRideDisplayPreferencesDto
    let isLoading: Bool
    let loadError: String?
    let saveError: String?
    let onRetryLoad: (() -> Void)?
    let onUpdate: (MobileRideDisplayPreferencesDto) -> Void

    public init(
        vehicleKind: MobileVehicleKindDto,
        preferences: MobileRideDisplayPreferencesDto,
        isLoading: Bool = false,
        loadError: String? = nil,
        saveError: String? = nil,
        onRetryLoad: (() -> Void)? = nil,
        onUpdate: @escaping (MobileRideDisplayPreferencesDto) -> Void
    ) {
        self.vehicleKind = vehicleKind
        self.preferences = preferences
        self.isLoading = isLoading
        self.loadError = loadError
        self.saveError = saveError
        self.onRetryLoad = onRetryLoad
        self.onUpdate = onUpdate
    }

    private var editsDisabled: Bool {
        isLoading || loadError != nil
    }

    private var alarmPercent: Int {
        max(5, min(50, Int(preferences.alarmHeadroomPermille / 10)))
    }

    private var availableTiles: [MobileRideTelemetryTileKindDto] {
        mobileAllRideTelemetryTiles()
    }

    public var body: some View {
        Form {
            if isLoading {
                Section {
                    HStack(spacing: 10) {
                        ProgressView()
                        Text(pevLocalizedText("ride.display.title"))
                            .foregroundStyle(.secondary)
                    }
                    .accessibilityIdentifier("ride.display.loading")
                }
            }
            if let loadError {
                Section {
                    Text(loadError)
                        .foregroundStyle(.red)
                        .accessibilityIdentifier("ride.display.load-error")
                    if let onRetryLoad {
                        Button(pevLocalizedText("garage.action.retry"), action: onRetryLoad)
                            .accessibilityIdentifier("ride.display.retry-load")
                    }
                }
            }
            if let saveError {
                Section {
                    Text(saveError)
                        .foregroundStyle(.red)
                        .accessibilityIdentifier("ride.display.save-error")
                }
            }

            Group {
                Section(pevLocalizedText("ride.display.section.face")) {
                    ForEach(RideDisplayPreferencesCatalog.allFaceStyles, id: \.self) { style in
                        Button {
                            update { $0.faceStyle = style }
                        } label: {
                            HStack(alignment: .top, spacing: 12) {
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(RideDisplayPreferencesCatalog.title(for: style))
                                        .font(.body.weight(.semibold))
                                        .foregroundStyle(.primary)
                                    Text(RideDisplayPreferencesCatalog.description(for: style))
                                        .font(.footnote)
                                        .foregroundStyle(.secondary)
                                }
                                Spacer(minLength: 8)
                                if preferences.faceStyle == style {
                                    Image(systemName: "checkmark")
                                        .font(.body.weight(.semibold))
                                        .foregroundStyle(.tint)
                                }
                            }
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityAddTraits(preferences.faceStyle == style ? .isSelected : [])
                        .accessibilityIdentifier("ride.display.face.\(style)")
                    }
                }

                Section(pevLocalizedText("ride.display.section.palette")) {
                    ForEach(RideDisplayPreferencesCatalog.allPalettes, id: \.self) { palette in
                        let previewTokens = RideCockpitPaletteTokens.resolve(
                            palette: palette,
                            colorScheme: colorScheme,
                            contrast: colorSchemeContrast
                        )
                        Button {
                            update { $0.palette = palette }
                        } label: {
                            HStack(spacing: 12) {
                                HStack(spacing: 3) {
                                    Circle()
                                        .fill(previewTokens.canvas)
                                        .overlay(Circle().stroke(previewTokens.border, lineWidth: 1))
                                        .frame(width: 14, height: 14)
                                    Circle()
                                        .fill(previewTokens.safe)
                                        .frame(width: 14, height: 14)
                                    Circle()
                                        .fill(previewTokens.caution)
                                        .frame(width: 14, height: 14)
                                }
                                .accessibilityHidden(true)

                                VStack(alignment: .leading, spacing: 2) {
                                    Text(RideDisplayPreferencesCatalog.title(for: palette))
                                        .font(.body.weight(.semibold))
                                        .foregroundStyle(.primary)
                                    Text(RideDisplayPreferencesCatalog.description(for: palette))
                                        .font(.footnote)
                                        .foregroundStyle(.secondary)
                                }
                                Spacer(minLength: 8)
                                if preferences.palette == palette {
                                    Image(systemName: "checkmark")
                                        .font(.body.weight(.semibold))
                                        .foregroundStyle(.tint)
                                }
                            }
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityAddTraits(preferences.palette == palette ? .isSelected : [])
                        .accessibilityIdentifier("ride.display.palette.\(palette)")
                    }
                }

                Section {
                    Stepper(
                        value: Binding(
                            get: { alarmPercent },
                            set: { newPercent in
                                let clamped = max(5, min(50, newPercent))
                                update { $0.alarmHeadroomPermille = UInt16(clamped * 10) }
                            }
                        ),
                        in: 5...50,
                        step: 5
                    ) {
                        LabeledContent(
                            pevLocalizedText("ride.display.alarm_headroom"),
                            value: "\(alarmPercent)%"
                        )
                    }
                    .accessibilityIdentifier("ride.display.alarm-stepper")

                    Slider(
                        value: Binding(
                            get: { Double(alarmPercent) },
                            set: { newValue in
                                let clamped = max(5, min(50, Int(newValue.rounded())))
                                update { $0.alarmHeadroomPermille = UInt16(clamped * 10) }
                            }
                        ),
                        in: 5...50,
                        step: 1
                    )
                    .accessibilityLabel(pevLocalizedText("ride.display.alarm_headroom"))
                    .accessibilityValue("\(alarmPercent)%")
                    .accessibilityIdentifier("ride.display.alarm-slider")

                    Toggle(
                        pevLocalizedText("ride.display.session_strip"),
                        isOn: Binding(
                            get: { preferences.showSessionStrip },
                            set: { enabled in
                                update { $0.showSessionStrip = enabled }
                            }
                        )
                    )
                    .accessibilityIdentifier("ride.display.session-strip")

                    if preferences.faceStyle == .fused {
                        Toggle(
                            pevLocalizedText("ride.display.envelope_ribbon"),
                            isOn: Binding(
                                get: { preferences.showEnvelopeRibbon },
                                set: { enabled in
                                    update { $0.showEnvelopeRibbon = enabled }
                                }
                            )
                        )
                        .accessibilityIdentifier("ride.display.envelope-ribbon")
                    }
                } header: {
                    Text(pevLocalizedText("ride.display.section.instruments"))
                }

                if !preferences.tiles.isEmpty {
                    Section {
                        ForEach(Array(preferences.tiles.enumerated()), id: \.element) { index, tile in
                            HStack(spacing: 10) {
                                Text(RideCockpitTelemetryFormatter.title(for: tile))
                                    .foregroundStyle(.primary)
                                Spacer(minLength: 8)
                                Button {
                                    moveTile(from: index, offset: -1)
                                } label: {
                                    Image(systemName: "arrow.up")
                                        .frame(width: 32, height: 32)
                                }
                                .buttonStyle(.borderless)
                                .disabled(index == 0)
                                .accessibilityLabel(
                                    pevLocalizedText(
                                        "ride.display.tile.move_up",
                                        RideCockpitTelemetryFormatter.title(for: tile)
                                    )
                                )

                                Button {
                                    moveTile(from: index, offset: 1)
                                } label: {
                                    Image(systemName: "arrow.down")
                                        .frame(width: 32, height: 32)
                                }
                                .buttonStyle(.borderless)
                                .disabled(index == preferences.tiles.count - 1)
                                .accessibilityLabel(
                                    pevLocalizedText(
                                        "ride.display.tile.move_down",
                                        RideCockpitTelemetryFormatter.title(for: tile)
                                    )
                                )
                            }
                        }
                        .onMove { source, destination in
                            update { prefs in
                                prefs.tiles.move(fromOffsets: source, toOffset: destination)
                            }
                        }
                    } header: {
                        Text(pevLocalizedText("ride.display.section.tile_order"))
                    }
                }

                Section(pevLocalizedText("ride.display.section.tiles")) {
                    ForEach(availableTiles, id: \.self) { tile in
                        Toggle(
                            RideCockpitTelemetryFormatter.title(for: tile),
                            isOn: Binding(
                                get: { preferences.tiles.contains(tile) },
                                set: { enabled in
                                    update { prefs in
                                        if enabled {
                                            if !prefs.tiles.contains(tile) {
                                                prefs.tiles.append(tile)
                                            }
                                        } else {
                                            prefs.tiles.removeAll { $0 == tile }
                                        }
                                    }
                                }
                            )
                        )
                        .accessibilityIdentifier("ride.display.tile.\(tile)")
                    }
                }

            }
            .disabled(editsDisabled)

            Section {
                Button(pevLocalizedText("ride.display.reset_default"), role: .destructive) {
                    let defaults = mobileDefaultRideDisplayPreferences(vehicleKind: vehicleKind)
                    onUpdate(mobileNormalizeRideDisplayPreferences(preferences: defaults))
                }
                .disabled(isLoading)
                .accessibilityIdentifier("ride.display.reset")
            }
        }
        .formStyle(.grouped)
        .navigationTitle(pevLocalizedText("ride.display.title"))
        .accessibilityIdentifier("ride.display.settings")
    }

    private func moveTile(from index: Int, offset: Int) {
        let target = index + offset
        guard preferences.tiles.indices.contains(index), preferences.tiles.indices.contains(target) else {
            return
        }
        update { prefs in
            prefs.tiles.swapAt(index, target)
        }
    }

    private func update(_ mutate: (inout MobileRideDisplayPreferencesDto) -> Void) {
        var draft = preferences
        mutate(&draft)
        onUpdate(mobileNormalizeRideDisplayPreferences(preferences: draft))
    }
}

/// Sheet wrapper presenting `RideDisplaySettingsView` with a Done toolbar button.
public struct RideDisplaySettingsSheet: View {
    @Environment(\.dismiss) private var dismiss

    let vehicleKind: MobileVehicleKindDto
    let preferences: MobileRideDisplayPreferencesDto
    let isLoading: Bool
    let loadError: String?
    let saveError: String?
    let onRetryLoad: (() -> Void)?
    let onUpdate: (MobileRideDisplayPreferencesDto) -> Void

    public init(
        vehicleKind: MobileVehicleKindDto,
        preferences: MobileRideDisplayPreferencesDto,
        isLoading: Bool = false,
        loadError: String? = nil,
        saveError: String? = nil,
        onRetryLoad: (() -> Void)? = nil,
        onUpdate: @escaping (MobileRideDisplayPreferencesDto) -> Void
    ) {
        self.vehicleKind = vehicleKind
        self.preferences = preferences
        self.isLoading = isLoading
        self.loadError = loadError
        self.saveError = saveError
        self.onRetryLoad = onRetryLoad
        self.onUpdate = onUpdate
    }

    public var body: some View {
        NavigationStack {
            RideDisplaySettingsView(
                vehicleKind: vehicleKind,
                preferences: preferences,
                isLoading: isLoading,
                loadError: loadError,
                saveError: saveError,
                onRetryLoad: onRetryLoad,
                onUpdate: onUpdate
            )
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button {
                        dismiss()
                    } label: {
                        Text(pevLocalizedText("music.done"))
                            .frame(minWidth: 44, minHeight: 44)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("ride.display.done")
                }
            }
        }
    }
}
