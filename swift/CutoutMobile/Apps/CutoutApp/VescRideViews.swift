import Accessibility
import CutoutMobile
import CutoutMobileFFI
import SwiftUI

struct RidePhoneSettingsGearButton: View {
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Image(systemName: "gearshape")
                .font(.system(size: 20, weight: .semibold))
                .frame(width: 44, height: 44)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(localizedAppText("phone_control.settings"))
        .accessibilityIdentifier("ride.phone-control.settings")
    }
}

struct VescRideScreenView: View {
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.colorSchemeContrast) private var colorSchemeContrast
    @Environment(\.horizontalSizeClass) private var horizontalSizeClass
    @Environment(\.verticalSizeClass) private var verticalSizeClass
    @Environment(\.musicCompactPlayerFrame) private var musicCompactPlayerFrame
    let liveSnapshot: VescRideSnapshot?
    let phase: SessionConnectionPhase
    let now: MonotonicMilliseconds
    let captureStatusText: String?
    let connectionStatusText: String?
    var disconnect: (() -> Void)? = nil
    var makeDrivetrainEditor: (() -> VescDrivetrainEditor?)? = nil
    var phoneDrive: PhoneDriveModel? = nil
    var telemetry: TelemetrySnapshot? = nil
    var bmsSnapshot: BmsSnapshot? = nil
    var phoneLocationReadback: PhoneLocationReadback = PhoneLocationReadback(
        snapshot: MobilePhoneLocationSnapshotDto(latestSample: nil, gpsSpeed: nil)
    )
    var displayPreferences: MobileRideDisplayPreferencesDto? = nil
    var headroomProjection: MobileHeadroomTraceProjectionDto? = nil
    var sessionPeaks: MobileRideSessionPeaksDto = MobileRideSessionPeaksDto(
        maxSpeedMmPerS: nil,
        minHeadroomPermille: nil,
        peakPwmPermille: nil,
        startBatteryPercent: nil,
        latestBatteryPercent: nil,
        batteryUsedPercent: nil,
        maxPowerMilliwatts: nil,
        maxTemperatureMillicelsius: nil
    )
    var rideDistanceMillimetres: UInt64? = nil
    var isLoadingDisplayPreferences: Bool = false
    var displayPreferencesLoadError: String? = nil
    var displayPreferencesError: String? = nil
    var onRetryLoadDisplayPreferences: (() -> Void)? = nil
    var onSaveDisplayPreferences: ((MobileRideDisplayPreferencesDto) -> Void)? = nil
    @State private var showsStandardReadings = false
    @State private var showsRefloatReadings = false
    @State private var showsPhoneDriveSettings = false
    @State private var showsDisplaySettings = false
    @State private var drivetrainEditor: VescDrivetrainEditor?

    private var effectivePreferences: MobileRideDisplayPreferencesDto {
        displayPreferences
            ?? mobileDefaultRideDisplayPreferences(
                vehicleKind: liveSnapshot?.vehicleKind ?? .onewheel
            )
    }

    private var cockpitPalette: RideCockpitPaletteTokens {
        RideCockpitPaletteTokens.resolve(
            palette: effectivePreferences.palette,
            colorScheme: colorScheme,
            contrast: colorSchemeContrast
        )
    }

    private var isTelemetryStale: Bool {
        guard phase == .live, let liveSnapshot else { return false }
        return liveSnapshot.staleTelemetryElapsed(
            at: now,
            staleAfter: RideTelemetryFreshnessPolicy.staleAfter
        ) != nil
    }

    private var effectiveRefloatProjection: MobileHeadroomTraceProjectionDto {
        if let headroomProjection {
            return headroomProjection
        }
        let permille = liveSnapshot?.dutyHeadroom.map { Int($0.value) * 10 }
        return RideCockpitTelemetryFormatter.singleSampleProjection(
            headroomPermille: permille,
            isStale: isTelemetryStale,
            alarmThresholdPermille: effectivePreferences.alarmHeadroomPermille
        )
    }

    private var presentation: VescRideScreenPresentation {
        VescRideScreenPresentation(
            snapshot: liveSnapshot,
            phase: phase,
            now: now,
            connectionStatusText: connectionStatusText
        )
    }

    private func staleClearedTile(_ tile: PevDashboardTile, stale: Bool) -> PevDashboardTile {
        guard stale else { return tile }
        return PevDashboardTile(
            kind: tile.kind,
            label: tile.label,
            metricValue: .unavailable,
            unit: tile.unit,
            detail: "",
            accent: tile.accent
        )
    }

    var dashboardTiles: [PevDashboardTile] {
        let stale = isTelemetryStale || effectiveRefloatProjection.isStale
        guard liveSnapshot != nil else {
            return VescRideScreenPresentation(
                snapshot: VescRideSnapshot(
                    title: presentation.title, vehicleKind: .unknown,
                    application: .absent, controllerState: .unknown),
                phase: phase, now: now, connectionStatusText: connectionStatusText
            ).dashboardTiles.map { staleClearedTile($0, stale: stale) }
        }
        return presentation.dashboardTiles.map { staleClearedTile($0, stale: stale) }
    }

    var body: some View {
        Group {
            if presentation.usesStandardInstruments {
                if let phoneDrive, liveSnapshot?.vehicleKind == .eskate,
                    liveSnapshot?.isVescProtocol != false
                {
                    PhoneDriveRideSurface(model: phoneDrive) { standardInstruments }
                        .environment(\.rideCockpitPaletteTokens, cockpitPalette)
                } else {
                    standardInstruments
                }
            } else {
                refloatInstruments
            }
        }
        .accessibilityElement(children: .contain)
        .sheet(isPresented: $showsDisplaySettings) {
            if let onSaveDisplayPreferences {
                RideDisplaySettingsSheet(
                    vehicleKind: liveSnapshot?.vehicleKind ?? .onewheel,
                    preferences: effectivePreferences,
                    isLoading: isLoadingDisplayPreferences,
                    loadError: displayPreferencesLoadError,
                    saveError: displayPreferencesError,
                    onRetryLoad: onRetryLoadDisplayPreferences,
                    onUpdate: onSaveDisplayPreferences
                )
            }
        }
        .sheet(
            isPresented: $showsPhoneDriveSettings,
            onDismiss: {
                guard let phoneDrive, let request = phoneDrive.dismissSettings() else { return }
                guard !phoneDrive.activateAfterSettingsDismissal(request) else { return }
                guard phoneDrive.presentSettings(for: request.token, activationFailed: true) else { return }
                showsPhoneDriveSettings = true
            }
        ) {
            if let phoneDrive {
                PhoneDriveSettingsSheet(model: phoneDrive) { request in
                    guard phoneDrive.claimActivationDismissal(request) else { return }
                    showsPhoneDriveSettings = false
                }
            }
        }
        .sheet(item: $drivetrainEditor) { editor in
            VescDrivetrainEditorView(editor: editor)
        }
        .onChange(of: phoneDrive?.navigationSettingsRequest) { _, request in
            if let request, request > 0 { showsPhoneDriveSettings = true }
        }
        .onChange(of: showsStandardReadings) { _, _ in phoneDrive?.cancel(.navigation) }
        .onChange(of: showsDisplaySettings) { _, _ in phoneDrive?.cancel(.navigation) }
        .onChange(of: drivetrainEditor != nil) { _, _ in phoneDrive?.cancel(.navigation) }
        .onChange(of: liveSnapshot?.warning) { _, warning in
            if let announcement = warning?.accessibilityAnnouncement {
                AccessibilityNotification.Announcement(announcement).post()
            }
        }
        .onChange(of: liveSnapshot?.stopReason) { _, reason in
            guard liveSnapshot?.warning == .some(.none) else { return }
            if let announcement = reason?.accessibilityAnnouncement {
                AccessibilityNotification.Announcement(announcement).post()
            }
        }
    }

    var resolvedRefloatReadingsFootpadText: String? {
        let effectiveIsStale = isTelemetryStale || effectiveRefloatProjection.isStale
        return effectiveIsStale ? nil : liveSnapshot?.footpad?.stateDisplayText
    }

    var refloatCockpitState:
        (
            isStale: Bool,
            clearsVisualValue: Bool,
            warningTitle: String?,
            exposesCustomize: Bool,
            exposesDisconnectInHeader: Bool
        )
    {
        let effectiveIsStale = isTelemetryStale || effectiveRefloatProjection.isStale
        return (
            isStale: effectiveIsStale,
            clearsVisualValue: effectiveIsStale,
            warningTitle: presentation.warningCard?.title,
            exposesCustomize: onSaveDisplayPreferences != nil,
            exposesDisconnectInHeader: disconnect != nil
        )
    }

    @ViewBuilder
    private var refloatInstruments: some View {
        let palette = cockpitPalette
        let projection = effectiveRefloatProjection
        let effectiveIsStale = isTelemetryStale || projection.isStale
        if dynamicTypeSize.isAccessibilitySize {
            PevRideDashboardShell(
                heroStyle: .vesc,
                title: presentation.title,
                subtitle: presentation.subtitle,
                statusTone: presentation.statusTone,
                captureStatusText: captureStatusText,
                speedReadout: presentation.speedReadout,
                speedCaption: localizedAppText("vesc.speed.caption"),
                palette: palette,
                isStale: effectiveIsStale,
                clearsVisualValue: effectiveIsStale,
                warningTitle: presentation.warningCard?.title,
                onOpenDisplaySettings: onSaveDisplayPreferences != nil ? { showsDisplaySettings = true } : nil
            ) {
                PevRideAccessibleReadings(
                    headroomLabel: localizedAppText("vesc.duty_headroom.label"),
                    headroom: effectiveIsStale ? .unavailable : (liveSnapshot?.dutyHeadroomMetricValue ?? .unavailable),
                    headroomProgress: effectiveIsStale ? nil : liveSnapshot?.dutyHeadroomProgress,
                    tiles: dashboardTiles,
                    footpadText: resolvedRefloatReadingsFootpadText
                )
            }
        } else {
            let prefs = effectivePreferences
            let refloatTiles = RideCockpitTelemetryFormatter.tileReadings(
                for: prefs.tiles,
                vescSnapshot: liveSnapshot,
                telemetry: telemetry,
                bmsSnapshot: bmsSnapshot,
                phoneLocation: phoneLocationReadback,
                now: now,
                isStale: effectiveIsStale
            )
            let batteryPercent = (liveSnapshot?.batteryLevelReported ?? liveSnapshot?.batteryLevelEstimated).map {
                Int($0.value)
            }
            let batteryEstimated =
                liveSnapshot?.batteryLevelReported == nil && liveSnapshot?.batteryLevelEstimated != nil
            let packVoltageText = liveSnapshot?.batteryVoltage.map {
                RideUnits.voltageText(millivolts: $0.value, fractionDigits: 1)
            }

            GeometryReader { geometry in
                let bounds = geometry.frame(in: .global)
                let obstruction = musicCompactPlayerFrame?.intersection(bounds)
                let visibleHeight =
                    obstruction.map {
                        $0.isNull || $0.isEmpty ? geometry.size.height : max(0, $0.minY - bounds.minY - 12)
                    } ?? geometry.size.height
                let landscape =
                    verticalSizeClass == .compact
                    || (verticalSizeClass == nil && geometry.size.width > geometry.size.height)
                let compact = !landscape && visibleHeight < 560
                let scale = max(0.55, min(1, (min(visibleHeight, 580) - 220) / 360))
                let speedPointSize: CGFloat = landscape ? min(110, geometry.size.width * 0.17) : 68 * scale

                VStack(spacing: compact ? 5 : 7) {
                    HStack(spacing: 4) {
                        PevRideStatusHeader(
                            title: presentation.title,
                            subtitle: presentation.subtitle,
                            statusTone: presentation.statusTone,
                            captureStatusText: captureStatusText,
                            quietStatus: true
                        )
                        if onSaveDisplayPreferences != nil {
                            Button {
                                showsDisplaySettings = true
                            } label: {
                                Image(systemName: "slider.horizontal.3")
                                    .font(.body.weight(.semibold))
                                    .foregroundStyle(palette.ink)
                                    .frame(width: 44, height: 44)
                                    .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                            .accessibilityLabel(pevLocalizedText("ride.display.customize"))
                            .accessibilityIdentifier("ride.display.customize")
                        }
                        if let disconnect {
                            Button(action: disconnect) {
                                Image(systemName: "xmark")
                                    .font(.body.weight(.semibold))
                                    .foregroundStyle(palette.ink)
                                    .frame(width: 44, height: 44)
                                    .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                            .accessibilityLabel(localizedAppText("ride.action.disconnect"))
                            .accessibilityIdentifier("dashboard.disconnect")
                        }
                    }
                    .accessibilityElement(children: .contain)
                    .accessibilityIdentifier("dashboard.top.navigation")

                    if landscape {
                        HStack(alignment: .top, spacing: 18) {
                            VStack(spacing: 6) {
                                PevRideSpeedReading(
                                    speed: presentation.speedReadout,
                                    caption: localizedAppText("vesc.speed.caption"),
                                    pointSize: speedPointSize,
                                    muted: palette.mutedInk,
                                    clearsVisualValue: effectiveIsStale
                                )
                                RideCockpitHeadroomInstrument(
                                    faceStyle: prefs.faceStyle,
                                    palette: palette,
                                    projection: projection,
                                    showEnvelopeRibbon: prefs.showEnvelopeRibbon,
                                    isStale: effectiveIsStale,
                                    warningTitle: presentation.warningCard?.title,
                                    compact: true,
                                    accessibilityLabelText: localizedAppText("vesc.duty_headroom.label")
                                )
                                RideCockpitFootpadBar(
                                    footpad: effectiveIsStale ? nil : liveSnapshot?.footpad,
                                    palette: palette,
                                    compact: true
                                )
                            }
                            .frame(maxWidth: .infinity)

                            VStack(spacing: 6) {
                                if prefs.showSessionStrip {
                                    RideCockpitSessionStrip(
                                        rideDistanceMillimetres: rideDistanceMillimetres
                                            ?? liveSnapshot?.tripDistance?.value,
                                        sessionPeaks: sessionPeaks,
                                        palette: palette,
                                        compact: true
                                    )
                                }
                                RideCockpitBatteryBar(
                                    batteryPercent: batteryPercent,
                                    isEstimated: batteryEstimated,
                                    packVoltageText: packVoltageText,
                                    cellSpreadMillivolts: bmsSnapshot?.cellDelta?.value,
                                    isStale: effectiveIsStale,
                                    palette: palette,
                                    compact: true,
                                    onTap: { showsRefloatReadings = true }
                                )
                                RideCockpitTileDeck(
                                    readings: refloatTiles,
                                    palette: palette,
                                    compact: true,
                                    tileMinHeight: 34
                                )
                            }
                            .frame(width: min(360, geometry.size.width * 0.48))
                        }
                    } else {
                        PevRideSpeedReading(
                            speed: presentation.speedReadout,
                            caption: localizedAppText("vesc.speed.caption"),
                            pointSize: speedPointSize,
                            muted: palette.mutedInk,
                            clearsVisualValue: effectiveIsStale
                        )
                        .frame(maxWidth: .infinity)
                        .frame(height: speedPointSize * 1.05)

                        RideCockpitHeadroomInstrument(
                            faceStyle: prefs.faceStyle,
                            palette: palette,
                            projection: projection,
                            showEnvelopeRibbon: prefs.showEnvelopeRibbon,
                            isStale: effectiveIsStale,
                            warningTitle: presentation.warningCard?.title,
                            compact: compact,
                            accessibilityLabelText: localizedAppText("vesc.duty_headroom.label")
                        )

                        if prefs.showSessionStrip {
                            RideCockpitSessionStrip(
                                rideDistanceMillimetres: rideDistanceMillimetres
                                    ?? liveSnapshot?.tripDistance?.value,
                                sessionPeaks: sessionPeaks,
                                palette: palette,
                                compact: compact
                            )
                        }

                        RideCockpitBatteryBar(
                            batteryPercent: batteryPercent,
                            isEstimated: batteryEstimated,
                            packVoltageText: packVoltageText,
                            cellSpreadMillivolts: bmsSnapshot?.cellDelta?.value,
                            isStale: effectiveIsStale,
                            palette: palette,
                            compact: compact,
                            onTap: { showsRefloatReadings = true }
                        )

                        RideCockpitFootpadBar(
                            footpad: effectiveIsStale ? nil : liveSnapshot?.footpad,
                            palette: palette,
                            compact: compact
                        )

                        RideCockpitTileDeck(
                            readings: refloatTiles,
                            palette: palette,
                            compact: compact,
                            tileMinHeight: compact ? 30 : 38
                        )
                    }
                }
                .padding(.horizontal, 16)
                .padding(.bottom, compact ? 6 : 8)
                .frame(width: geometry.size.width, height: visibleHeight, alignment: .top)
                .foregroundStyle(palette.ink)
            }
            .background(palette.canvas.ignoresSafeArea())
            .sheet(isPresented: $showsRefloatReadings) {
                PevRideReadingsDetail(
                    tiles: dashboardTiles,
                    footpadText: resolvedRefloatReadingsFootpadText
                )
            }
        }
    }

    private var standardInstruments: some View {
        let palette = cockpitPalette
        return PevRideInstrumentLayout(
            spacing: usesCompactPhoneInstruments ? 8 : 16,
            bottomPadding: isEskate ? 8 : 28,
            ink: isEskate ? palette.ink : PevColors.primaryText,
            canvas: isEskate ? palette.canvas : PevColors.pageBackground,
            landscapeOverride: usesCompactPhoneInstruments && horizontalSizeClass == .compact
                ? verticalSizeClass == .compact : nil
        ) {
            VStack(spacing: 6) {
                HStack(spacing: 4) {
                    PevRideStatusHeader(
                        title: presentation.title, subtitle: presentation.subtitle,
                        statusTone: presentation.statusTone, captureStatusText: captureStatusText,
                        quietStatus: true
                    )
                    .lineLimit(isEskate ? 1 : nil)
                    .minimumScaleFactor(isEskate ? 0.6 : 1)
                    if onSaveDisplayPreferences != nil {
                        Button {
                            showsDisplaySettings = true
                        } label: {
                            Image(systemName: "slider.horizontal.3")
                                .font(isEskate ? .system(size: 18, weight: .semibold) : .body.weight(.semibold))
                                .frame(width: 44, height: 44)
                                .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel(pevLocalizedText("ride.display.customize"))
                        .accessibilityIdentifier("ride.display.customize")
                    }
                    if let disconnect {
                        Button(action: disconnect) {
                            Image(systemName: "xmark")
                                .font(isEskate ? .system(size: 20, weight: .semibold) : .body.weight(.semibold))
                                .frame(width: 44, height: 44)
                                .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel(localizedAppText("ride.action.disconnect"))
                        .accessibilityIdentifier("dashboard.disconnect")
                    }
                }
                .accessibilityElement(children: .contain)
                .accessibilityIdentifier("dashboard.top.navigation")
                if dynamicTypeSize.isAccessibilitySize {
                    if isTelemetryStale {
                        RideCockpitStatusBanner(
                            kind: .stale,
                            palette: palette,
                            compact: true
                        )
                        .accessibilityIdentifier("ride.cockpit.stale")
                    } else if let warningTitle = presentation.warningCard?.title, !warningTitle.isEmpty {
                        RideCockpitStatusBanner(
                            kind: .warning(title: warningTitle),
                            palette: palette,
                            compact: true
                        )
                        .accessibilityIdentifier("ride.cockpit.warning")
                    }
                }
            }
        } primary: { landscape in
            if isEskate {
                eskatePrimaryInstruments(landscape: landscape, palette: palette)
            } else {
                PevRidePrimaryInstruments(
                    speed: presentation.speedReadout,
                    caption: localizedAppText("vesc.speed.caption"), landscape: landscape,
                    muted: PevColors.muted,
                    clearsVisualValue: isTelemetryStale,
                    speedAccessory: { drivetrainRecoveryAccessory }
                ) { size in
                    standardEnergyReading(pointSize: min(76, size.width * 0.23, size.height * 0.45))
                }
            }
        } summary: {
            standardSummaryReadings
        } secondary: {
            // At accessibility sizes the scrollable Readings sheet retains every secondary
            // measurement while the fixed Ride surface keeps room for speed and energy.
            if !dynamicTypeSize.isAccessibilitySize {
                standardSecondaryReadings
            }
        }
        .sheet(isPresented: $showsStandardReadings) {
            PevRideReadingsDetail(tiles: dashboardTiles, footpadText: nil)
        }
    }

    private var usesCompactPhoneInstruments: Bool {
        isEskate && phoneDrive?.snapshot.mode == .buttons
    }

    private var isEskate: Bool { liveSnapshot?.vehicleKind == .eskate }

    private func eskatePrimaryInstruments(
        landscape: Bool,
        palette: RideCockpitPaletteTokens
    ) -> some View {
        GeometryReader { geometry in
            let batteryReserve: CGFloat = 72
            let speedBudget = max(48, geometry.size.height - batteryReserve)
            let pointSize: CGFloat =
                if dynamicTypeSize.isAccessibilitySize {
                    min(64, geometry.size.width * 0.26, speedBudget * 0.45)
                } else if landscape {
                    min(112, geometry.size.width * 0.34, speedBudget * 0.62)
                } else {
                    min(164, geometry.size.width * 0.40, speedBudget * 0.72)
                }
            VStack(spacing: 8) {
                VStack(spacing: 0) {
                    PevRideSpeedReading(
                        speed: presentation.speedReadout,
                        caption: localizedAppText("vesc.speed.caption"),
                        pointSize: pointSize,
                        muted: palette.mutedInk,
                        clearsVisualValue: isTelemetryStale
                    )
                    drivetrainRecoveryAccessory
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                eskateBatteryReading(palette: palette)
                Spacer(minLength: 0)
            }
            .frame(width: geometry.size.width, height: geometry.size.height, alignment: .top)
        }
    }

    private func eskateBatteryReading(palette: RideCockpitPaletteTokens) -> some View {
        let tile = staleClearedTile(presentation.standardEnergyTile, stale: isTelemetryStale)
        let level = isTelemetryStale ? nil : (liveSnapshot?.batteryLevelReported ?? liveSnapshot?.batteryLevelEstimated)
        return Button {
            showsStandardReadings = true
        } label: {
            VStack(alignment: .leading, spacing: 6) {
                HStack(alignment: .firstTextBaseline, spacing: 8) {
                    Text(tile.label)
                        .font(.subheadline.weight(.medium))
                        .foregroundStyle(palette.mutedInk)
                        .layoutPriority(1)
                    Spacer(minLength: 8)
                    HStack(alignment: .firstTextBaseline, spacing: 2) {
                        Text(tile.metricValue.displayText)
                            .font(.title3.weight(.semibold))
                            .monospacedDigit()
                        if tile.metricValue != .unavailable {
                            Text(tile.unit)
                                .font(.subheadline.weight(.semibold))
                                .foregroundStyle(palette.mutedInk)
                        }
                    }
                    .fixedSize(horizontal: true, vertical: false)
                }
                Capsule()
                    .fill(palette.barTrack)
                    .frame(height: 4)
                    .overlay(alignment: .leading) {
                        if let level {
                            GeometryReader { proxy in
                                Capsule()
                                    .fill(palette.accent)
                                    .frame(
                                        width: proxy.size.width * max(0, min(1, Double(level.value) / 100))
                                    )
                            }
                        }
                    }
                    .accessibilityHidden(true)
            }
            .frame(maxWidth: .infinity, minHeight: 44, alignment: .center)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityElement(children: .ignore)
        .accessibilityAddTraits(.isButton)
        .accessibilityLabel(tile.label)
        .accessibilityValue(tile.metricValue.accessibilityValue(unit: tile.unit, detail: tile.detail))
        .accessibilityHint(localizedAppText("ride.readings.open"))
        .accessibilityIdentifier("ride.readings.open")
    }

    @ViewBuilder
    private var drivetrainRecoveryAccessory: some View {
        if phase == .live, !presentation.speedReadout.isAvailable, liveSnapshot?.isVescProtocol != false,
            let makeDrivetrainEditor
        {
            Button(localizedAppText("vesc.drivetrain.set")) {
                drivetrainEditor = makeDrivetrainEditor()
            }
            .font(usesCompactPhoneInstruments ? .caption.weight(.semibold) : .subheadline.weight(.semibold))
            .lineLimit(isEskate ? 1 : nil)
            .minimumScaleFactor(isEskate ? 0.5 : 1)
            .padding(.horizontal, 14)
            .frame(minHeight: 44)
            .background(isEskate ? cockpitPalette.elevatedCard : PevColors.cardFill, in: Capsule())
            .buttonStyle(.plain)
            .accessibilityIdentifier("vesc.drivetrain.open")
        }
    }

    private func standardEnergyReading(pointSize: CGFloat) -> some View {
        let tile = staleClearedTile(presentation.standardEnergyTile, stale: isTelemetryStale)
        return Button {
            showsStandardReadings = true
        } label: {
            PevInstrumentReading(
                label: tile.label, value: tile.metricValue, unit: tile.unit,
                pointSize: dynamicTypeSize.isAccessibilitySize ? min(52, pointSize) : pointSize,
                identifier: "vesc.ride.energy", alignment: .center,
                detail: tile.detail, ink: PevColors.primaryText, muted: PevColors.muted
            )
            .visualContent
            .frame(maxWidth: .infinity, minHeight: 44)
            .padding(.vertical, 14)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityElement(children: .ignore)
        .accessibilityAddTraits(.isButton)
        .accessibilityLabel(tile.label)
        .accessibilityValue(tile.metricValue.accessibilityValue(unit: tile.unit, detail: tile.detail))
        .accessibilityHint(localizedAppText("ride.readings.open"))
        .accessibilityIdentifier("ride.readings.open")
    }

    private var standardSummaryReadings: some View {
        HStack(alignment: .top, spacing: 24) {
            let tiles = presentation.standardSummaryTiles.map { staleClearedTile($0, stale: isTelemetryStale) }
            ForEach(Array(tiles.enumerated()), id: \.element.kind) { index, tile in
                let textAlignment: HorizontalAlignment =
                    tiles.count > 2 && index == 1 ? .center : (index == 0 ? .leading : .trailing)
                let frameAlignment: Alignment =
                    tiles.count > 2 && index == 1 ? .center : (index == 0 ? .leading : .trailing)
                PevInstrumentReading(
                    label: tile.label, value: tile.metricValue, unit: tile.unit,
                    pointSize: usesCompactPhoneInstruments ? 34 : 52, identifier: "vesc.ride.\(tile.kind)",
                    alignment: textAlignment, detail: tile.detail,
                    ink: isEskate ? cockpitPalette.ink : PevColors.primaryText,
                    muted: isEskate ? cockpitPalette.mutedInk : PevColors.muted
                )
                .frame(maxWidth: .infinity, alignment: frameAlignment)
            }
        }
        .padding(.vertical, usesCompactPhoneInstruments ? 8 : 18)
        .frame(minHeight: dynamicTypeSize.isAccessibilitySize ? nil : usesCompactPhoneInstruments ? 72 : 138)
        .overlay(alignment: .top) { Rectangle().fill(instrumentLine).frame(height: 1) }
        .overlay(alignment: .bottom) { Rectangle().fill(instrumentLine).frame(height: 1) }
    }

    private var standardSecondaryReadings: some View {
        HStack(alignment: .top, spacing: 12) {
            ForEach(
                Array(
                    presentation.standardSecondaryTiles.map { staleClearedTile($0, stale: isTelemetryStale) }
                        .enumerated()),
                id: \.element.kind
            ) { index, tile in
                PevInstrumentReading(
                    label: tile.label, value: tile.metricValue, unit: tile.unit,
                    pointSize: usesCompactPhoneInstruments ? 18 : 23, identifier: "vesc.ride.\(tile.kind)",
                    alignment: index == 0 ? .leading : index == 1 ? .center : .trailing,
                    detail: tile.detail,
                    ink: isEskate ? cockpitPalette.ink : PevColors.primaryText,
                    muted: isEskate ? cockpitPalette.mutedInk : PevColors.muted
                )
                .frame(maxWidth: .infinity, alignment: index == 0 ? .leading : index == 1 ? .center : .trailing)
            }
        }
        .frame(minHeight: usesCompactPhoneInstruments ? 42 : 64, alignment: .top)
    }

    private var instrumentLine: Color { isEskate ? cockpitPalette.border : PevColors.cardStroke }
}
