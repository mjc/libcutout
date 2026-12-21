import CutoutMobileFFI
import SwiftUI

/// Helper metadata and formatters for the Horizon Ride display settings surface.
public enum RideDisplayPreferencesCatalog {
    public static let allFaceStyles: [MobileRideFaceStyleDto] = [
        .horizon
    ]

    public static let allSeasons: [MobileHorizonSeasonDto] = [
        .spring,
        .summer,
        .autumn,
        .winter,
    ]

    public static let allSkyTimes: [MobileHorizonSkyTimeDto] = [
        .dawn,
        .sunrise,
        .morning,
        .noon,
        .afternoon,
        .sunset,
        .dusk,
        .night,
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

    public static func headerSubtitle(
        vehicleTitle: String?,
        faceStyle: MobileRideFaceStyleDto = .horizon
    ) -> String {
        let faceTitle = title(for: faceStyle)
        let trimmed = vehicleTitle?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        guard !trimmed.isEmpty else { return faceTitle }
        return "\(trimmed) · \(faceTitle)"
    }

    public static func previewSpeedText(
        millimetersPerSecond: Int32?,
        useMetricUnits: Bool
    ) -> String {
        let unit = RideUnits.speedUnit(useMetricUnits: useMetricUnits)
        guard let millimetersPerSecond else {
            return "— \(unit)"
        }
        let value = RideUnits.speedText(
            millimetersPerSecond: Int64(millimetersPerSecond),
            useMetricUnits: useMetricUnits
        )
        return "\(value) \(unit)"
    }

    public static func previewSpeedAccessibilityValue(
        millimetersPerSecond: Int32?,
        useMetricUnits: Bool
    ) -> String {
        guard let millimetersPerSecond else {
            return pevLocalizedText("ride.display.speed_unavailable")
        }
        return previewSpeedText(
            millimetersPerSecond: millimetersPerSecond,
            useMetricUnits: useMetricUnits
        )
    }

    public static func seasonTitle(for season: MobileHorizonSeasonDto) -> String {
        switch season {
        case .spring: pevLocalizedText("ride.display.season.spring")
        case .summer: pevLocalizedText("ride.display.season.summer")
        case .autumn: pevLocalizedText("ride.display.season.autumn")
        case .winter: pevLocalizedText("ride.display.season.winter")
        }
    }

    public static func skyTitle(for skyTime: MobileHorizonSkyTimeDto) -> String {
        switch skyTime {
        case .dawn: pevLocalizedText("ride.display.sky.dawn")
        case .sunrise: pevLocalizedText("ride.display.sky.sunrise")
        case .morning: pevLocalizedText("ride.display.sky.morning")
        case .noon: pevLocalizedText("ride.display.sky.noon")
        case .afternoon: pevLocalizedText("ride.display.sky.afternoon")
        case .sunset: pevLocalizedText("ride.display.sky.sunset")
        case .dusk: pevLocalizedText("ride.display.sky.dusk")
        case .night: pevLocalizedText("ride.display.sky.night")
        }
    }
}

/// Horizon Ride display settings matching the Tune → Ride display walkthrough.
///
/// Additional persisted controls absent from the primary walkthrough (units, estimated range,
/// scene season/sky, telemetry tiles, ordering, and reset) live behind a collapsed secondary
/// disclosure so the main screen stays focused on previewing and tuning the active mode.
public struct RideDisplaySettingsView: View {
    let vehicleKind: MobileVehicleKindDto
    let vehicleTitle: String?
    let preferences: MobileRideDisplayPreferencesDto
    let isLoading: Bool
    let loadError: String?
    let saveError: String?
    let onRetryLoad: (() -> Void)?
    let onUpdate: (MobileRideDisplayPreferencesDto) -> Void
    let scenePreferences: MobileHorizonScenePreferencesDto
    let onUpdateScene: ((MobileHorizonScenePreferencesDto) -> Void)?
    let onPreviewRide: (() -> Void)?
    let previewSpeedMillimetersPerSecond: Int32?
    let previewSpeedProvider: (() -> Int32?)?

    @Environment(\.dismiss) private var dismiss
    @State private var showsMoreOptions = false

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
        onPreviewRide: (() -> Void)? = nil,
        vehicleTitle: String? = nil,
        previewSpeedMillimetersPerSecond: Int32? = nil,
        previewSpeedProvider: (() -> Int32?)? = nil
    ) {
        self.vehicleKind = vehicleKind
        self.vehicleTitle = vehicleTitle
        self.preferences = preferences
        self.isLoading = isLoading
        self.loadError = loadError
        self.saveError = saveError
        self.onRetryLoad = onRetryLoad
        self.onUpdate = onUpdate
        self.scenePreferences = scenePreferences
        self.onUpdateScene = onUpdateScene
        self.onPreviewRide = onPreviewRide
        self.previewSpeedMillimetersPerSecond = previewSpeedMillimetersPerSecond
        self.previewSpeedProvider = previewSpeedProvider
    }

    private var editsDisabled: Bool {
        isLoading || loadError != nil
    }

    private var alarmPercent: Int {
        max(5, min(50, Int(preferences.alarmHeadroomPermille / 10)))
    }

    private var rideMode: MobileHorizonRideModeDto {
        mobileHorizonRideMode(vehicleKind: vehicleKind)
    }

    private var availableTiles: [MobileRideTelemetryTileKindDto] {
        mobileAllRideTelemetryTiles()
    }

    public var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                HorizonScreenHeader(
                    style: .detail(onBack: { dismiss() }),
                    title: pevLocalizedText("ride.display.title"),
                    subtitle: RideDisplayPreferencesCatalog.headerSubtitle(
                        vehicleTitle: vehicleTitle,
                        faceStyle: preferences.faceStyle
                    )
                )
                .padding(.horizontal, -20)

                if isLoading {
                    loadingBanner
                }
                if let loadError {
                    loadErrorBanner(loadError)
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

                previewCard

                HorizonFlatRow(title: pevLocalizedText("ride.display.session_strip")) {
                    EmptyView()
                } trailing: {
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
                .disabled(editsDisabled)

                modeSpecificSection
                    .disabled(editsDisabled)

                HorizonPrimaryButton(
                    pevLocalizedText("ride.display.preview_ride"),
                    isEnabled: !editsDisabled && onPreviewRide != nil
                ) {
                    onPreviewRide?()
                }
                .accessibilityIdentifier("ride.display.preview-ride")

                secondaryOptionsDisclosure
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

    private var loadingBanner: some View {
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

    private func loadErrorBanner(_ message: String) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            Text(message)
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

    private var previewCard: some View {
        ZStack(alignment: .topLeading) {
            RideHorizonBackdrop(scene: scenePreferences)
            RideDisplayPreviewSpeedLabel(
                useMetricUnits: preferences.useMetricUnits,
                ink: RideHorizonSceneColors.resolve(scenePreferences).ink,
                staticSpeedMillimetersPerSecond: previewSpeedMillimetersPerSecond,
                speedProvider: previewSpeedProvider
            )
        }
        .frame(maxWidth: .infinity)
        .frame(height: 152)
        .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("ride.display.preview")
    }

    @ViewBuilder
    private var modeSpecificSection: some View {
        switch rideMode {
        case .balance:
            VStack(alignment: .leading, spacing: 10) {
                HorizonSectionLabel(
                    pevLocalizedText("ride.display.headroom_indicator", Int64(alarmPercent))
                )
                .accessibilityIdentifier("ride.display.alarm-label")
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
                .tint(RideHorizonTheme.peach)
                .accessibilityLabel(pevLocalizedText("ride.display.alarm_headroom"))
                .accessibilityValue("\(alarmPercent)%")
                .accessibilityIdentifier("ride.display.alarm-slider")
            }
        case .drive:
            HorizonInfoBox(pevLocalizedText("ride.display.drive_note"))
                .accessibilityIdentifier("ride.display.drive-note")
        case .unavailable:
            HorizonInfoBox(pevLocalizedText("ride.display.unavailable_note"))
                .accessibilityIdentifier("ride.display.unavailable-note")
        }
    }

    private var secondaryOptionsDisclosure: some View {
        DisclosureGroup(isExpanded: $showsMoreOptions) {
            VStack(alignment: .leading, spacing: 20) {
                VStack(spacing: 0) {
                    HorizonFlatRow(title: pevLocalizedText("ride.display.metric_units")) {
                        Image(systemName: "speedometer")
                            .foregroundStyle(RideHorizonTheme.peach)
                    } trailing: {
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

                    HorizonFlatRow(title: pevLocalizedText("ride.display.show_estimated_range")) {
                        Image(systemName: "point.topleft.down.curvedto.point.bottomright.up")
                            .foregroundStyle(RideHorizonTheme.peach)
                    } trailing: {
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
                }
                .disabled(editsDisabled)

                if onUpdateScene != nil {
                    sceneControls
                        .disabled(editsDisabled)
                }

                tileControls
                    .disabled(editsDisabled)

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
            .padding(.top, 12)
        } label: {
            Text(pevLocalizedText("ride.display.more_options"))
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(RideHorizonTheme.mutedInk)
                .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                .contentShape(Rectangle())
                .accessibilityIdentifier("ride.display.more-options")
        }
        .overlay(alignment: .top) {
            RideHorizonTheme.divider.frame(height: 1)
        }
        .padding(.top, 6)
    }

    private var sceneControls: some View {
        VStack(alignment: .leading, spacing: 12) {
            HorizonSectionLabel(pevLocalizedText("ride.display.section.season"))
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 8) {
                    ForEach(RideDisplayPreferencesCatalog.allSeasons, id: \.self) { season in
                        sceneChip(
                            RideDisplayPreferencesCatalog.seasonTitle(for: season),
                            selected: scenePreferences.season == season
                        ) {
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

            HorizonSectionLabel(pevLocalizedText("ride.display.section.sky"))
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 8) {
                    ForEach(RideDisplayPreferencesCatalog.allSkyTimes, id: \.self) { skyTime in
                        sceneChip(
                            RideDisplayPreferencesCatalog.skyTitle(for: skyTime),
                            selected: scenePreferences.skyTime == skyTime
                        ) {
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
    }

    private var tileControls: some View {
        VStack(alignment: .leading, spacing: 16) {
            if !preferences.tiles.isEmpty {
                VStack(alignment: .leading, spacing: 0) {
                    HorizonSectionLabel(pevLocalizedText("ride.display.section.tile_order"))
                        .padding(.bottom, 6)
                    ForEach(Array(preferences.tiles.enumerated()), id: \.element) { index, tile in
                        HorizonFlatRow(title: RideCockpitTelemetryFormatter.title(for: tile)) {
                            EmptyView()
                        } trailing: {
                            HStack(spacing: 4) {
                                Button {
                                    moveTile(from: index, offset: -1)
                                } label: {
                                    Image(systemName: "arrow.up")
                                        .foregroundStyle(
                                            index == 0 ? RideHorizonTheme.mutedInk : RideHorizonTheme.peach
                                        )
                                        .frame(width: 44, height: 44)
                                        .contentShape(Rectangle())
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
                                        .frame(width: 44, height: 44)
                                        .contentShape(Rectangle())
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
                    }
                }
            }

            VStack(alignment: .leading, spacing: 0) {
                HorizonSectionLabel(pevLocalizedText("ride.display.section.tiles"))
                    .padding(.bottom, 6)
                ForEach(availableTiles, id: \.self) { tile in
                    HorizonFlatRow(title: RideCockpitTelemetryFormatter.title(for: tile)) {
                        EmptyView()
                    } trailing: {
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
                }
            }
        }
    }

    private func sceneChip(_ title: String, selected: Bool, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(title)
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(selected ? RideHorizonTheme.bannerInk : RideHorizonTheme.ink)
                .padding(.horizontal, 14)
                .padding(.vertical, 8)
                .frame(minHeight: 36)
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

/// Keeps live telemetry observation isolated to the preview card speed readout so
/// incoming packets never invalidate the surrounding settings tree.
private struct RideDisplayPreviewSpeedLabel: View {
    let useMetricUnits: Bool
    let ink: Color
    let staticSpeedMillimetersPerSecond: Int32?
    let speedProvider: (() -> Int32?)?
    @ScaledMetric(relativeTo: .largeTitle) private var speedSize: CGFloat = 40

    var body: some View {
        if let speedProvider {
            TimelineView(.periodic(from: .now, by: 1)) { _ in
                speedText(speedProvider())
            }
        } else {
            speedText(staticSpeedMillimetersPerSecond)
        }
    }

    private func speedText(_ speed: Int32?) -> some View {
        Text(
            RideDisplayPreferencesCatalog.previewSpeedText(
                millimetersPerSecond: speed,
                useMetricUnits: useMetricUnits
            )
        )
        .font(.system(size: speedSize, weight: .semibold))
        .monospacedDigit()
        .tracking(-speedSize * 0.045)
        .foregroundStyle(ink)
        .lineLimit(1)
        .minimumScaleFactor(0.65)
        .padding(14)
        .accessibilityLabel(pevLocalizedText("ride.display.preview_speed"))
        .accessibilityValue(
            RideDisplayPreferencesCatalog.previewSpeedAccessibilityValue(
                millimetersPerSecond: speed,
                useMetricUnits: useMetricUnits
            )
        )
        .accessibilityIdentifier("ride.display.preview-speed")
    }
}

/// Sheet wrapper presenting `RideDisplaySettingsView` with its compact Horizon back button.
public struct RideDisplaySettingsSheet: View {
    let vehicleKind: MobileVehicleKindDto
    let vehicleTitle: String?
    let preferences: MobileRideDisplayPreferencesDto
    let isLoading: Bool
    let loadError: String?
    let saveError: String?
    let onRetryLoad: (() -> Void)?
    let onUpdate: (MobileRideDisplayPreferencesDto) -> Void
    let scenePreferences: MobileHorizonScenePreferencesDto
    let onUpdateScene: ((MobileHorizonScenePreferencesDto) -> Void)?
    let onPreviewRide: (() -> Void)?
    let previewSpeedMillimetersPerSecond: Int32?
    let previewSpeedProvider: (() -> Int32?)?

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
        onPreviewRide: (() -> Void)? = nil,
        vehicleTitle: String? = nil,
        previewSpeedMillimetersPerSecond: Int32? = nil,
        previewSpeedProvider: (() -> Int32?)? = nil
    ) {
        self.vehicleKind = vehicleKind
        self.vehicleTitle = vehicleTitle
        self.preferences = preferences
        self.isLoading = isLoading
        self.loadError = loadError
        self.saveError = saveError
        self.onRetryLoad = onRetryLoad
        self.onUpdate = onUpdate
        self.scenePreferences = scenePreferences
        self.onUpdateScene = onUpdateScene
        self.onPreviewRide = onPreviewRide
        self.previewSpeedMillimetersPerSecond = previewSpeedMillimetersPerSecond
        self.previewSpeedProvider = previewSpeedProvider
    }

    public var body: some View {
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
            onPreviewRide: onPreviewRide,
            vehicleTitle: vehicleTitle,
            previewSpeedMillimetersPerSecond: previewSpeedMillimetersPerSecond,
            previewSpeedProvider: previewSpeedProvider
        )
    }
}
