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

    public static func description(
        for faceStyle: MobileRideFaceStyleDto,
        vehicleKind: MobileVehicleKindDto
    ) -> String {
        switch mobileHorizonRideMode(vehicleKind: vehicleKind) {
        case .balance:
            description(for: faceStyle)
        case .drive:
            pevLocalizedText("ride.display.face.horizon.description.drive")
        case .unavailable:
            pevLocalizedText("ride.display.face.horizon.description.unavailable")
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
    let onPreviewRide: (() -> Void)?

    public init(
        vehicleKind: MobileVehicleKindDto,
        preferences: MobileRideDisplayPreferencesDto,
        isLoading: Bool = false,
        loadError: String? = nil,
        saveError: String? = nil,
        onRetryLoad: (() -> Void)? = nil,
        onUpdate: @escaping (MobileRideDisplayPreferencesDto) -> Void,
        scenePreferences: MobileHorizonScenePreferencesDto = .init(season: .summer, skyTime: .sunset),
        onUpdateScene: ((MobileHorizonScenePreferencesDto) -> Void)? = nil,
        onPreviewRide: (() -> Void)? = nil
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
        self.onPreviewRide = onPreviewRide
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
                .padding(.horizontal, -20)
                ZStack(alignment: .topLeading) {
                    RideHorizonBackdrop(scene: scenePreferences)
                    Text(
                        "\(RideUnits.speedText(millimetersPerSecond: 12_700, useMetricUnits: preferences.useMetricUnits)) \(RideUnits.speedUnit(useMetricUnits: preferences.useMetricUnits))"
                    ).font(.system(size: 34, weight: .bold)).tracking(-1).foregroundStyle(
                        RideHorizonSceneColors.resolve(scenePreferences).ink
                    ).padding(14)
                }
                .aspectRatio(16 / 9, contentMode: .fill)
                .frame(maxHeight: 155)
                .clipShape(RoundedRectangle(cornerRadius: 16))
                .accessibilityIdentifier("ride.display.preview")

                VStack(alignment: .leading, spacing: 12) {
                    HorizonSectionLabel("Season")
                    ScrollView(.horizontal, showsIndicators: false) {
                        HStack(spacing: 8) {
                            ForEach(
                                [
                                    (MobileHorizonSeasonDto.spring, "Spring"),
                                    (.summer, "Summer"),
                                    (.autumn, "Autumn"),
                                    (.winter, "Winter"),
                                ],
                                id: \.0
                            ) { season, label in
                                sceneChip(label, selected: scenePreferences.season == season) {
                                    onUpdateScene?(
                                        MobileHorizonScenePreferencesDto(
                                            season: season,
                                            skyTime: scenePreferences.skyTime
                                        )
                                    )
                                }
                                .accessibilityIdentifier("ride.display.horizon.season.\(season)")
                            }
                        }
                    }

                    HorizonSectionLabel("Sky")
                    ScrollView(.horizontal, showsIndicators: false) {
                        HStack(spacing: 8) {
                            ForEach(
                                [
                                    (MobileHorizonSkyTimeDto.dawn, "Dawn"),
                                    (.sunrise, "Sunrise"),
                                    (.morning, "Morning"),
                                    (.noon, "Noon"),
                                    (.afternoon, "Afternoon"),
                                    (.sunset, "Sunset"),
                                    (.dusk, "Dusk"),
                                    (.night, "Night"),
                                ],
                                id: \.0
                            ) { skyTime, label in
                                sceneChip(label, selected: scenePreferences.skyTime == skyTime) {
                                    onUpdateScene?(
                                        MobileHorizonScenePreferencesDto(
                                            season: scenePreferences.season,
                                            skyTime: skyTime
                                        )
                                    )
                                }
                                .accessibilityIdentifier("ride.display.horizon.sky.\(skyTime)")
                            }
                        }
                    }
                }
                .disabled(editsDisabled)
                if isLoading {
                    HStack(spacing: 10) {
                        ProgressView()
                            .tint(RideHorizonTheme.peach)
                        Text(pevLocalizedText("ride.display.title"))
                            .foregroundStyle(RideHorizonTheme.mutedInk)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(14)
                    .background(RideHorizonTheme.infoCardFill, in: RoundedRectangle(cornerRadius: 14))
                    .accessibilityIdentifier("ride.display.loading")
                }
                if let loadError {
                    VStack(alignment: .leading, spacing: 10) {
                        Text(loadError)
                            .font(.subheadline)
                            .foregroundStyle(RideHorizonTheme.coral)
                            .accessibilityIdentifier("ride.display.load-error")
                        if let onRetryLoad {
                            HorizonSecondaryButton(pevLocalizedText("garage.action.retry"), action: onRetryLoad)
                                .accessibilityIdentifier("ride.display.retry-load")
                        }
                    }
                    .padding(14)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(RideHorizonTheme.infoCardFill, in: RoundedRectangle(cornerRadius: 14))
                }
                if let saveError {
                    Text(saveError)
                        .font(.subheadline)
                        .foregroundStyle(RideHorizonTheme.coral)
                        .padding(14)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(RideHorizonTheme.infoCardFill, in: RoundedRectangle(cornerRadius: 14))
                        .accessibilityIdentifier("ride.display.save-error")
                }

                VStack(spacing: 0) {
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

                if mobileHorizonRideMode(vehicleKind: vehicleKind) == .balance {
                    VStack(alignment: .leading, spacing: 10) {
                        HorizonSectionLabel("Headroom indicator · \(alarmPercent)%")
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
                        .tint(RideHorizonTheme.peach)
                        .accessibilityLabel(pevLocalizedText("ride.display.alarm_headroom"))
                        .accessibilityValue("\(alarmPercent)%")
                        .accessibilityIdentifier("ride.display.alarm-slider")
                    }
                    .disabled(editsDisabled)
                } else if mobileHorizonRideMode(vehicleKind: vehicleKind) == .drive {
                    HorizonInfoBox("Power flow shows when you draw power, coast or regenerate.")
                        .accessibilityIdentifier("ride.display.drive-note")
                }

                VStack(alignment: .leading, spacing: 16) {
                    VStack(alignment: .leading, spacing: 6) {
                        HorizonSectionLabel(pevLocalizedText("ride.display.section.face"))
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
                                        Text(
                                            RideDisplayPreferencesCatalog.description(
                                                for: style, vehicleKind: vehicleKind)
                                        )
                                        .font(.footnote)
                                        .foregroundStyle(RideHorizonTheme.mutedInk)
                                    }
                                    Spacer(minLength: 8)
                                    if preferences.faceStyle == style {
                                        Image(systemName: "checkmark")
                                            .font(.body.weight(.semibold))
                                            .foregroundStyle(RideHorizonTheme.peach)
                                    }
                                }
                                .padding(.vertical, 10)
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .overlay(alignment: .bottom) { RideHorizonTheme.divider.frame(height: 1) }
                                .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                            .accessibilityAddTraits(preferences.faceStyle == style ? .isSelected : [])
                            .accessibilityIdentifier("ride.display.face.\(style)")
                        }
                    }

                    if !preferences.tiles.isEmpty {
                        VStack(alignment: .leading, spacing: 0) {
                            HorizonSectionLabel(pevLocalizedText("ride.display.section.tile_order"))
                                .padding(.bottom, 6)
                            ForEach(Array(preferences.tiles.enumerated()), id: \.element) { index, tile in
                                HorizonFlatRow(
                                    title: RideCockpitTelemetryFormatter.title(for: tile),
                                    leading: { EmptyView() },
                                    trailing: {
                                        HStack(spacing: 4) {
                                            Button {
                                                moveTile(from: index, offset: -1)
                                            } label: {
                                                Image(systemName: "arrow.up")
                                                    .foregroundStyle(
                                                        index == 0 ? RideHorizonTheme.mutedInk : RideHorizonTheme.peach
                                                    )
                                                    .frame(width: 32, height: 32)
                                            }
                                            .buttonStyle(.plain)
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
                                                    .foregroundStyle(
                                                        index == preferences.tiles.count - 1
                                                            ? RideHorizonTheme.mutedInk : RideHorizonTheme.peach
                                                    )
                                                    .frame(width: 32, height: 32)
                                            }
                                            .buttonStyle(.plain)
                                            .disabled(index == preferences.tiles.count - 1)
                                            .accessibilityLabel(
                                                pevLocalizedText(
                                                    "ride.display.tile.move_down",
                                                    RideCockpitTelemetryFormatter.title(for: tile)
                                                )
                                            )
                                        }
                                    }
                                )
                            }
                        }
                    }

                    VStack(alignment: .leading, spacing: 0) {
                        HorizonSectionLabel(pevLocalizedText("ride.display.section.tiles"))
                            .padding(.bottom, 6)
                        ForEach(availableTiles, id: \.self) { tile in
                            HorizonFlatRow(
                                title: RideCockpitTelemetryFormatter.title(for: tile),
                                leading: { EmptyView() },
                                trailing: {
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
                                    .labelsHidden()
                                    .accessibilityIdentifier("ride.display.tile.\(tile)")
                                }
                            )
                        }
                    }
                }
                .disabled(editsDisabled)

                VStack(spacing: 12) {
                    HorizonPrimaryButton("Preview Ride", isEnabled: !editsDisabled && onPreviewRide != nil) {
                        onPreviewRide?()
                    }
                    .accessibilityIdentifier("ride.display.preview-ride")
                    HorizonSecondaryButton(pevLocalizedText("music.done")) { dismiss() }
                        .accessibilityIdentifier("ride.display.done")
                    Button {
                        let defaults = mobileDefaultRideDisplayPreferences(vehicleKind: vehicleKind)
                        onUpdate(mobileNormalizeRideDisplayPreferences(preferences: defaults))
                    } label: {
                        Text(pevLocalizedText("ride.display.reset_default"))
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(RideHorizonTheme.coral.opacity(isLoading ? 0.5 : 1))
                            .frame(maxWidth: .infinity, minHeight: 44)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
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

    private func sceneChip(_ title: String, selected: Bool, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(title)
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(selected ? RideHorizonTheme.bannerInk : RideHorizonTheme.ink)
                .padding(.horizontal, 14)
                .padding(.vertical, 8)
                .background(
                    selected ? RideHorizonTheme.peach : RideHorizonTheme.secondaryButtonFill,
                    in: RoundedRectangle(cornerRadius: 10)
                )
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(selected ? .isSelected : [])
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
    let onPreviewRide: (() -> Void)?

    public init(
        vehicleKind: MobileVehicleKindDto,
        preferences: MobileRideDisplayPreferencesDto,
        isLoading: Bool = false,
        loadError: String? = nil,
        saveError: String? = nil,
        onRetryLoad: (() -> Void)? = nil,
        onUpdate: @escaping (MobileRideDisplayPreferencesDto) -> Void,
        scenePreferences: MobileHorizonScenePreferencesDto = .init(season: .summer, skyTime: .sunset),
        onUpdateScene: ((MobileHorizonScenePreferencesDto) -> Void)? = nil,
        onPreviewRide: (() -> Void)? = nil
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
        self.onPreviewRide = onPreviewRide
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
                onUpdateScene: onUpdateScene,
                onPreviewRide: onPreviewRide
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
