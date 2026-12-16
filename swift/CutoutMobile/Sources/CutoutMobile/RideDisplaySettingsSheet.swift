import CutoutMobileFFI
import SwiftUI

/// Helper metadata for Ride cockpit face styles and tiles.
public enum RideDisplayPreferencesCatalog {
    public static let allFaceStyles: [MobileRideFaceStyleDto] = [
        .horizon
    ]

    public static func title(for faceStyle: MobileRideFaceStyleDto) -> String {
        switch faceStyle {
        case .horizon: pevLocalizedText("ride.display.face.horizon.title")
        }
    }

    public static func description(for faceStyle: MobileRideFaceStyleDto) -> String {
        switch faceStyle {
        case .horizon: pevLocalizedText("ride.display.face.horizon.description")
        }
    }

}

/// Reusable Horizon settings surface for the Ride cockpit face, alarm gate, and telemetry tiles.
public struct RideDisplaySettingsView: View {
    let vehicleKind: MobileVehicleKindDto
    let preferences: MobileRideDisplayPreferencesDto
    let isLoading: Bool
    let loadError: String?
    let saveError: String?
    let onRetryLoad: (() -> Void)?
    let onUpdate: (MobileRideDisplayPreferencesDto) -> Void
    let scenePreferences: MobileHorizonScenePreferencesDto
    let onUpdateScene: ((MobileHorizonScenePreferencesDto) -> Void)?

    public init(
        vehicleKind: MobileVehicleKindDto,
        preferences: MobileRideDisplayPreferencesDto,
        isLoading: Bool = false,
        loadError: String? = nil,
        saveError: String? = nil,
        onRetryLoad: (() -> Void)? = nil,
        onUpdate: @escaping (MobileRideDisplayPreferencesDto) -> Void,
        scenePreferences: MobileHorizonScenePreferencesDto = .init(season: .summer, skyTime: .sunset),
        onUpdateScene: ((MobileHorizonScenePreferencesDto) -> Void)? = nil
    ) {
        self.vehicleKind = vehicleKind
        self.preferences = preferences
        self.isLoading = isLoading
        self.loadError = loadError
        self.saveError = saveError
        self.onRetryLoad = onRetryLoad
        self.onUpdate = onUpdate
        self.scenePreferences = scenePreferences
        self.onUpdateScene = onUpdateScene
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

    @Environment(\.dismiss) private var dismiss

    public var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 20) {
                HorizonScreenHeader(
                    style: .detail(onBack: { dismiss() }),
                    title: pevLocalizedText("ride.display.title"),
                    subtitle: "Horizon"
                )
                Section {
                    ZStack(alignment: .topLeading) {
                        RideHorizonBackdrop(scene: scenePreferences)
                        Text(
                            "\(RideUnits.speedText(millimetresPerSecond: 12_700, useMetricUnits: preferences.useMetricUnits)) \(RideUnits.speedUnit(useMetricUnits: preferences.useMetricUnits))"
                        ).font(.system(size: 34, weight: .bold)).tracking(-1).foregroundStyle(
                            RideHorizonSceneColors.resolve(scenePreferences).ink
                        ).padding(14)
                    }
                    .aspectRatio(16 / 9, contentMode: .fill)
                    .frame(maxHeight: 155)
                    .clipShape(RoundedRectangle(cornerRadius: 16))
                    .accessibilityIdentifier("ride.display.preview")
                }
                Section("Horizon scene") {
                    Picker(
                        "Season",
                        selection: Binding(
                            get: { scenePreferences.season },
                            set: {
                                onUpdateScene?(
                                    MobileHorizonScenePreferencesDto(season: $0, skyTime: scenePreferences.skyTime))
                            }
                        )
                    ) {
                        Text("Spring").tag(MobileHorizonSeasonDto.spring)
                        Text("Summer").tag(MobileHorizonSeasonDto.summer)
                        Text("Autumn").tag(MobileHorizonSeasonDto.autumn)
                        Text("Winter").tag(MobileHorizonSeasonDto.winter)
                    }
                    Picker(
                        "Sky",
                        selection: Binding(
                            get: { scenePreferences.skyTime },
                            set: {
                                onUpdateScene?(
                                    MobileHorizonScenePreferencesDto(season: scenePreferences.season, skyTime: $0))
                            }
                        )
                    ) {
                        Text("Dawn").tag(MobileHorizonSkyTimeDto.dawn)
                        Text("Sunrise").tag(MobileHorizonSkyTimeDto.sunrise)
                        Text("Morning").tag(MobileHorizonSkyTimeDto.morning)
                        Text("Noon").tag(MobileHorizonSkyTimeDto.noon)
                        Text("Afternoon").tag(MobileHorizonSkyTimeDto.afternoon)
                        Text("Sunset").tag(MobileHorizonSkyTimeDto.sunset)
                        Text("Dusk").tag(MobileHorizonSkyTimeDto.dusk)
                        Text("Night").tag(MobileHorizonSkyTimeDto.night)
                    }
                }
                .disabled(editsDisabled)
                if isLoading {
                    Section {
                        HStack(spacing: 10) {
                            ProgressView()
                            Text(pevLocalizedText("ride.display.title"))
                                .foregroundStyle(RideHorizonTheme.mutedInk)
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

                Section {
                    HorizonFlatRow(
                        title: pevLocalizedText("ride.display.metric_units"),
                        leading: {
                            Image(systemName: "speedometer").foregroundStyle(RideHorizonTheme.peach)
                        },
                        trailing: {
                            Toggle(
                                pevLocalizedText("ride.display.metric_units"),
                                isOn: Binding(
                                    get: { preferences.useMetricUnits },
                                    set: { enabled in update { $0.useMetricUnits = enabled } }
                                )
                            )
                            .labelsHidden()
                            .accessibilityIdentifier("ride.display.metric-units")
                        }
                    )
                    HorizonFlatRow(
                        title: pevLocalizedText("ride.display.show_estimated_range"),
                        leading: {
                            Image(systemName: "point.topleft.down.curvedto.point.bottomright.up")
                                .foregroundStyle(RideHorizonTheme.peach)
                        },
                        trailing: {
                            Toggle(
                                pevLocalizedText("ride.display.show_estimated_range"),
                                isOn: Binding(
                                    get: { preferences.showEstimatedRange },
                                    set: { enabled in update { $0.showEstimatedRange = enabled } }
                                )
                            )
                            .labelsHidden()
                            .accessibilityIdentifier("ride.display.show-estimated-range")
                        }
                    )
                    HorizonFlatRow(
                        title: pevLocalizedText("ride.display.session_strip"),
                        leading: {
                            Image(systemName: "rectangle.bottomthird.inset.filled").foregroundStyle(
                                RideHorizonTheme.peach)
                        },
                        trailing: {
                            Toggle(
                                pevLocalizedText("ride.display.session_strip"),
                                isOn: Binding(
                                    get: { preferences.showSessionStrip },
                                    set: { enabled in update { $0.showSessionStrip = enabled } }
                                )
                            )
                            .labelsHidden()
                            .accessibilityIdentifier("ride.display.session-strip")
                        }
                    )
                }
                .disabled(editsDisabled)

                VStack(alignment: .leading, spacing: 10) {
                    Text("Headroom indicator · \(alarmPercent)%")
                        .font(.subheadline.weight(.semibold)).foregroundStyle(RideHorizonTheme.peach)
                        .accessibilityIdentifier("ride.display.alarm-label")
                    Slider(
                        value: Binding(
                            get: { Double(alarmPercent) },
                            set: { newValue in
                                let clamped = max(5, min(50, Int(newValue.rounded())))
                                update { $0.alarmHeadroomPermille = UInt16(clamped * 10) }
                            }
                        ), in: 5...50, step: 1
                    )
                    .accessibilityLabel(pevLocalizedText("ride.display.alarm_headroom"))
                    .accessibilityValue("\(alarmPercent)%")
                    .accessibilityIdentifier("ride.display.alarm-slider")
                }
                .disabled(editsDisabled)

                Group {
                    Section(pevLocalizedText("ride.display.section.face")) {
                        ForEach(RideDisplayPreferencesCatalog.allFaceStyles, id: \.self) { style in
                            Button {
                                update { $0.faceStyle = style }
                            } label: {
                                HStack(alignment: .center, spacing: 12) {
                                    RideHorizonPreviewThumbnail()
                                    VStack(alignment: .leading, spacing: 2) {
                                        Text(RideDisplayPreferencesCatalog.title(for: style))
                                            .font(.body.weight(.semibold))
                                            .foregroundStyle(RideHorizonTheme.ink)
                                        Text(RideDisplayPreferencesCatalog.description(for: style))
                                            .font(.footnote)
                                            .foregroundStyle(RideHorizonTheme.mutedInk)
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

                    if !preferences.tiles.isEmpty {
                        Section {
                            ForEach(Array(preferences.tiles.enumerated()), id: \.element) { index, tile in
                                HStack(spacing: 10) {
                                    Text(RideCockpitTelemetryFormatter.title(for: tile))
                                        .foregroundStyle(RideHorizonTheme.ink)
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
                    HorizonPrimaryButton("Preview Ride", isEnabled: !editsDisabled) {}
                        .accessibilityIdentifier("ride.display.preview-ride")
                    HorizonSecondaryButton(pevLocalizedText("music.done")) { dismiss() }
                        .accessibilityIdentifier("ride.display.done")
                    Button(pevLocalizedText("ride.display.reset_default"), role: .destructive) {
                        let defaults = mobileDefaultRideDisplayPreferences(vehicleKind: vehicleKind)
                        onUpdate(mobileNormalizeRideDisplayPreferences(preferences: defaults))
                    }
                    .disabled(isLoading)
                    .accessibilityIdentifier("ride.display.reset")
                }
            }
            .padding(.horizontal, 20)
            .padding(.bottom, 28)
        }
        .horizonScreenCanvas()
        .tint(RideHorizonTheme.peach)
        #if os(iOS)
            .toolbar(.hidden, for: .navigationBar)
        #endif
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
    let scenePreferences: MobileHorizonScenePreferencesDto
    let onUpdateScene: ((MobileHorizonScenePreferencesDto) -> Void)?

    public init(
        vehicleKind: MobileVehicleKindDto,
        preferences: MobileRideDisplayPreferencesDto,
        isLoading: Bool = false,
        loadError: String? = nil,
        saveError: String? = nil,
        onRetryLoad: (() -> Void)? = nil,
        onUpdate: @escaping (MobileRideDisplayPreferencesDto) -> Void,
        scenePreferences: MobileHorizonScenePreferencesDto = .init(season: .summer, skyTime: .sunset),
        onUpdateScene: ((MobileHorizonScenePreferencesDto) -> Void)? = nil
    ) {
        self.vehicleKind = vehicleKind
        self.preferences = preferences
        self.isLoading = isLoading
        self.loadError = loadError
        self.saveError = saveError
        self.onRetryLoad = onRetryLoad
        self.onUpdate = onUpdate
        self.scenePreferences = scenePreferences
        self.onUpdateScene = onUpdateScene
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
                onUpdate: onUpdate,
                scenePreferences: scenePreferences,
                onUpdateScene: onUpdateScene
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
