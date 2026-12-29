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

extension RideCockpitHeroSpeed {
    static func from(
        readout: RideHeroReadout,
        captionText: String,
        gpsText: String? = nil,
        useMetricUnits: Bool = false,
        clearsVisualValue: Bool = false
    ) -> RideCockpitHeroSpeed {
        let clearsSpeed = clearsVisualValue || readout.isStale
        let isUnavailable = clearsSpeed || readout.displayValue == nil
        let valueText =
            clearsSpeed
            ? RideCockpitTelemetryFormatter.unavailablePlaceholder
            : (readout.displayValue ?? localizedAppText("ride.hero.value.unavailable"))
        let accessibilityValue =
            clearsSpeed
            ? RideHeroReadout.unavailable(freshness: .stale, severity: .caution).accessibilityValue
            : readout.accessibilityValue
        return RideCockpitHeroSpeed(
            valueText: valueText,
            unitText: readout.displayUnit ?? RideUnits.speedUnit(useMetricUnits: useMetricUnits),
            gpsText: clearsVisualValue ? nil : gpsText,
            captionText: captionText,
            accessibilityValue: accessibilityValue,
            isUnavailableOrStale: isUnavailable
        )
    }
}

extension RideHeroReadout {
    var accessibilityValue: String {
        switch self {
        case .available(let value, let unit, let freshness, let severity):
            localizedAppText(
                "ride.hero.accessibility.available",
                value,
                unit,
                localizedAppText("ride.hero.value.available"),
                localizedAppText("ride.hero.provenance.vehicle_telemetry"),
                freshness.accessibilityText,
                severity.accessibilityText
            )
        case .unavailable(let freshness, let severity):
            localizedAppText(
                "ride.hero.accessibility.unavailable",
                localizedAppText("ride.hero.value.unavailable_accessibility"),
                localizedAppText("ride.hero.provenance.vehicle_telemetry"),
                freshness.accessibilityText,
                severity.accessibilityText
            )
        }
    }
}

extension EucRideUpdateFreshness {
    fileprivate var accessibilityText: String {
        switch self {
        case .fresh: localizedAppText("ride.hero.freshness.fresh")
        case .stale: localizedAppText("ride.hero.freshness.stale")
        case .unavailable: localizedAppText("ride.hero.freshness.unavailable")
        }
    }
}

extension RideHeroSeverity {
    fileprivate var accessibilityText: String {
        switch self {
        case .nominal: localizedAppText("ride.hero.severity.nominal")
        case .caution: localizedAppText("ride.hero.severity.caution")
        case .critical: localizedAppText("ride.hero.severity.critical")
        case .unavailable: localizedAppText("ride.hero.severity.unavailable")
        }
    }
}

struct PevRideReadingsDetail: View {
    @Environment(\.dismiss) private var dismiss
    let tiles: [PevDashboardTile]
    let footpadText: String?
    var controllerRows: [RideKeyValueRow] = []

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 12) {
                HorizonScreenHeader(
                    style: .detail(onBack: { dismiss() }),
                    title: localizedAppText("ride.readings.title")
                ) {
                    Button {
                        dismiss()
                    } label: {
                        Text(localizedAppText("ride.readings.done"))
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(RideHorizonTheme.peach)
                            .frame(minWidth: 44, minHeight: 44)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("ride.readings.done")
                }
                .padding(.horizontal, -20)
                ForEach(tiles) { tile in
                    RideHorizonReadingTile(tile: tile)
                }
                ForEach(controllerRows) { row in
                    HStack(alignment: .firstTextBaseline, spacing: 12) {
                        Text(row.label).foregroundStyle(RideHorizonTheme.mutedInk)
                        Spacer(minLength: 8)
                        Text(row.value).foregroundStyle(RideHorizonTheme.peach).monospacedDigit()
                    }
                    .font(.subheadline)
                    .padding(.vertical, 13)
                    .overlay(alignment: .bottom) { RideHorizonTheme.divider.frame(height: 1) }
                    .accessibilityElement(children: .ignore)
                    .accessibilityLabel(row.label)
                    .accessibilityValue(row.accessibilityValueText)
                    .accessibilityIdentifier("ride.readings.controller.\(row.id)")
                }
                if let footpadText {
                    Text(footpadText)
                        .font(.body)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            .padding(.horizontal, 20)
            .padding(.bottom, 28)
        }
        .horizonScreenCanvas()
        .foregroundStyle(RideHorizonTheme.ink)
        .tint(RideHorizonTheme.peach)
        #if os(iOS)
            .toolbar(.hidden, for: .navigationBar)
        #endif
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("ride.readings.detail")
    }
}

struct VescRideScreenView: View {
    let liveSnapshot: VescRideSnapshot?
    let phase: SessionConnectionPhase
    let now: MonotonicMilliseconds
    let captureStatusText: String?
    let connectionStatusText: String?
    var classificationRequirement: MobileVehicleClassificationRequirementDto? = nil
    var disconnect: (() -> Void)? = nil
    var makeDrivetrainEditor: (() -> VescDrivetrainEditor?)? = nil
    var allowsVehicleKindEdit: Bool = false
    var currentConnectionToken: (@MainActor () -> ConnectionAttemptToken?)? = nil
    var onSelectVehicleKind: (@MainActor (VehicleKind, ConnectionAttemptToken) async throws -> Void)? = nil
    var phoneDrive: PhoneDriveModel? = nil
    var telemetry: TelemetrySnapshot? = nil
    var bmsSnapshot: BmsSnapshot? = nil
    var phoneLocationReadback: PhoneLocationReadback = PhoneLocationReadback(
        snapshot: MobilePhoneLocationSnapshotDto(latestSample: nil, gpsSpeed: nil)
    )
    var displayPreferences: MobileRideDisplayPreferencesDto? = nil
    var scenePreferences: MobileHorizonScenePreferencesDto = .init(season: .summer, skyTime: .sunset)
    var rideLayoutProjection: MobileHorizonRideLayoutProjectionDto? = nil
    var efficiencyProjection: MobileRideEfficiencyProjectionDto? = nil
    var operatingProjection: MobileHorizonOperatingProjectionDto? = nil
    var vescMotorConfiguration: MobileVescMotorConfigurationDto? = nil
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
    var forceTelemetryStale: Bool = false
    var onRetryLoadDisplayPreferences: (() -> Void)? = nil
    var onSaveDisplayPreferences: ((MobileRideDisplayPreferencesDto) -> Void)? = nil
    var onSaveScenePreferences: ((MobileHorizonScenePreferencesDto) -> Void)? = nil
    @State private var showsRefloatReadings = false
    @State private var showsPhoneDriveSettings = false
    @State private var drivetrainEditor: VescDrivetrainEditor?

    private var effectiveVehicleKind: MobileVehicleKindDto {
        if let rideLayoutProjection {
            return rideLayoutProjection.resolvedVehicleKind
        }
        return mobileResolveHorizonVehicleKind(
            vehicleKind: liveSnapshot?.vehicleKind ?? .unknown,
            isRefloatPackage: liveSnapshot?.application == .refloat || liveSnapshot?.application == .float,
            hasFootpad: liveSnapshot?.footpad != nil
        )
    }

    private var supportsFootpad: Bool {
        if let rideLayoutProjection { return rideLayoutProjection.showsFootpad }
        guard let liveSnapshot else { return false }
        return mobileRideSupportsFootpad(
            vehicleKind: liveSnapshot.vehicleKind,
            isRefloatPackage: liveSnapshot.application == .refloat || liveSnapshot.application == .float
        )
    }

    private var effectivePreferences: MobileRideDisplayPreferencesDto {
        displayPreferences
            ?? mobileDefaultRideDisplayPreferences(vehicleKind: liveSnapshot?.vehicleKind ?? .onewheel)
    }

    private var isTelemetryStale: Bool {
        if forceTelemetryStale { return true }
        guard phase == .live, let liveSnapshot else { return false }
        return liveSnapshot.staleTelemetryElapsed(
            at: now,
            staleAfter: RideTelemetryFreshnessPolicy.staleAfter
        ) != nil
    }

    private var effectiveProjection: MobileHeadroomTraceProjectionDto {
        if let headroomProjection { return headroomProjection }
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
            telemetry: telemetry,
            phase: phase,
            now: now,
            connectionStatusText: connectionStatusText
        )
    }

    private var warningTitle: String? {
        guard phase == .live, !isTelemetryStale else { return nil }
        return VescRideScreenPresentation.thermalWarningTitle(
            warning: liveSnapshot?.warning,
            telemetry: telemetry,
            now: now,
            isStale: isTelemetryStale,
            fallbackTitle: presentation.warningCard?.title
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
        let stale = isTelemetryStale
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

    private var headerPhoneSettings: (() -> Void)? {
        #if os(iOS)
            // The iOS dock stays reachable while the entire Ride panel accepts input.
            nil
        #else
            guard let phoneDrive, phoneDrive.canPresentSettings else { return nil }
            return { _ = phoneDrive.requestSettingsFromRideNavigation() }
        #endif
    }

    private var horizonFace: some View {
        let preferences = effectivePreferences
        let projection = effectiveProjection
        let speedReadout = RideHeroReadout.vesc(
            snapshot: liveSnapshot, now: now, useMetricUnits: preferences.useMetricUnits
        )
        let headroomIsStale = isTelemetryStale || projection.isStale
        let readings = RideCockpitTelemetryFormatter.tileReadings(
            for: preferences.tiles,
            vescSnapshot: liveSnapshot,
            telemetry: telemetry,
            bmsSnapshot: bmsSnapshot,
            phoneLocation: phoneLocationReadback,
            now: now,
            isStale: isTelemetryStale,
            useMetricUnits: preferences.useMetricUnits,
            rideDistanceMillimetres: rideDistanceMillimetres
        )
        let gpsTile = readings.first { $0.kind == .gpsSpeed }
        let heroSpeed = RideCockpitHeroSpeed.from(
            readout: speedReadout,
            captionText: localizedAppText("vesc.speed.caption"),
            gpsText: gpsTile?.isAvailable == true ? gpsTile?.value : nil,
            useMetricUnits: preferences.useMetricUnits,
            clearsVisualValue: isTelemetryStale
        )
        let freshSnapshotSpeedMmPerS = VescRideScreenPresentation.freshBoardSpeedMillimetresPerSecond(
            readout: speedReadout,
            snapshot: liveSnapshot
        )
        let summary = RideCockpitTelemetryFormatter.horizonSummaryMetrics(
            telemetry: telemetry,
            vescSnapshot: liveSnapshot,
            rideDistanceMillimetres: rideDistanceMillimetres,
            isStale: isTelemetryStale,
            warning: liveSnapshot?.warning,
            useMetricUnits: preferences.useMetricUnits,
            now: now
        )
        let batteryReading = RideCockpitTelemetryFormatter.horizonBatteryReading(telemetry: telemetry, now: now)
        let batteryPercent = batteryReading?.percent
        let batteryEstimated = batteryReading?.isEstimated ?? false
        let packVoltageText = liveSnapshot?.batteryVoltage.map {
            RideUnits.voltageText(millivolts: $0.value, fractionDigits: 1)
        }
        let showsFootpads = supportsFootpad
        let drivetrainRecoveryNeeded = VescRideScreenPresentation.shouldOfferDrivetrainRecovery(
            phase: phase,
            speedIsAvailable: speedReadout.isAvailable,
            isVescProtocol: liveSnapshot?.isVescProtocol,
            classificationRequirement: classificationRequirement,
            isDriveVehicle: mobileHorizonRideMode(vehicleKind: effectiveVehicleKind) == .drive,
            hasDrivetrainEditor: makeDrivetrainEditor != nil
        )
        let controllerContext = VescRideScreenPresentation.vehicleContext(
            vehicleKind: effectiveVehicleKind,
            telemetry: phase == .live && !isTelemetryStale && warningTitle == nil ? telemetry : nil,
            now: now
        )
        let additionalTiles = readings.filter {
            $0.kind != .tripDistance && $0.kind != .power && $0.kind != .temperature
        }
        let headroomAccessibilityValue: String = {
            if headroomIsStale {
                return
                    "\(pevLocalizedText("ride.cockpit.telemetry_lost")), \(pevLocalizedText("metric.availability.unavailable"))"
            }
            guard let permille = projection.latestHeadroomPermille else {
                return pevLocalizedText("metric.availability.unavailable")
            }
            let base = RideUnits.permillePercentText(Int(permille)) + "%"
            if let warningTitle { return "\(warningTitle), \(base)" }
            return base
        }()

        let cockpitPowerMilliwatts: Int64? = {
            guard !isTelemetryStale,
                rideLayoutProjection?.powerAvailable != false,
                RideCockpitTelemetryFormatter.powerIsFresh(telemetry: telemetry, now: now)
            else { return nil }
            return telemetry?.powerPresentation.power?.value
        }()
        let cockpitSpeedMmPerS = freshSnapshotSpeedMmPerS
        let rangeEligible = RideCockpitTelemetryFormatter.rangeLearningEligible(
            telemetry: telemetry,
            isLive: phase == .live,
            isStale: isTelemetryStale,
            now: now
        )
        let speedActionTitleValue: String? = drivetrainRecoveryNeeded ? localizedAppText("vesc.drivetrain.set") : nil
        let speedActionHandler: (() -> Void)? =
            drivetrainRecoveryNeeded
            ? { if let makeDrivetrainEditor { drivetrainEditor = makeDrivetrainEditor() } }
            : nil
        let rideDistanceValue: UInt64? =
            rideDistanceMillimetres ?? (isTelemetryStale ? nil : liveSnapshot?.tripDistance?.value)
        let cockpitFootpad: FootpadTelemetry? =
            supportsFootpad
                && (rideLayoutProjection?.footpadAvailable ?? (liveSnapshot?.footpad != nil))
                && !isTelemetryStale ? liveSnapshot?.footpad : nil
        let scenePalette = RideHorizonSceneColors.resolve(scenePreferences)
        let topBar = RideHorizonTopBar(
            title: presentation.title,
            statusText: captureStatusText ?? warningTitle ?? presentation.subtitle,
            isWarning: presentation.statusTone == .warning,
            isRecordingOrLive: presentation.statusTone != .warning,
            inkColor: scenePalette.ink,
            logoColor: scenePalette.isDay ? scenePalette.ink : scenePalette.accent,
            onOpenPhoneSettings: headerPhoneSettings,
            onDisconnect: disconnect
        )

        let horizonCharging: Bool =
            operatingProjection?.usesChargeHero == true
            || liveSnapshot?.operatingState == .charging
            || telemetry?.chargeMode == .charging
        let cockpit = RideHorizonCockpitView(
            heroSpeed: heroSpeed,
            vehicleKind: effectiveVehicleKind,
            rideLayoutProjection: rideLayoutProjection,
            vehicleContext: controllerContext,
            speedActionTitle: speedActionTitleValue,
            onSpeedAction: speedActionHandler,
            powerMilliwatts: cockpitPowerMilliwatts,
            telemetry: telemetry,
            now: now,
            speedMmPerS: cockpitSpeedMmPerS,
            isCharging: horizonCharging,
            scenePreferences: scenePreferences,
            efficiencyProjection: efficiencyProjection,
            rangeLearningEligible: rangeEligible,
            projection: projection,
            isStale: isTelemetryStale,
            warningTitle: warningTitle,
            headroomLabel: localizedAppText("vesc.duty_headroom.label"),
            headroomAccessibilityValue: headroomAccessibilityValue,
            batteryPercent: batteryPercent,
            isBatteryEstimated: batteryEstimated,
            packVoltageText: packVoltageText,
            cellSpreadMillivolts: bmsSnapshot?.cellDelta?.value,
            tripMetric: summary.trip,
            powerMetric: summary.power,
            temperatureMetric: summary.temperature,
            hasThermalWarning: liveSnapshot?.warning.isThermal == true,
            additionalTiles: additionalTiles,
            showSessionStrip: preferences.showSessionStrip,
            showEstimatedRange: preferences.showEstimatedRange,
            rideDistanceMillimetres: rideDistanceValue,
            sessionPeaks: sessionPeaks,
            useMetricUnits: preferences.useMetricUnits,
            footpad: cockpitFootpad,
            showsFootpads: showsFootpads,
            operatingProjection: operatingProjection,
            onOpenReadings: { showsRefloatReadings = true }
        ) {
            topBar
        }
        return cockpit.sheet(isPresented: $showsRefloatReadings) {
            PevRideReadingsDetail(
                tiles: dashboardTiles,
                footpadText: resolvedRefloatReadingsFootpadText,
                controllerRows: vescMotorConfigurationRows(vescMotorConfiguration)
            )
        }
    }

    var body: some View {
        Group {
            if let phoneDrive, liveSnapshot?.vehicleKind == .eskate,
                liveSnapshot?.isVescProtocol != false
            {
                PhoneDriveRideSurface(model: phoneDrive) { horizonFace }
            } else {
                horizonFace
            }
        }
        .accessibilityElement(children: .contain)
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
            VescDrivetrainEditorView(
                editor: editor,
                vehicleKind: liveSnapshot?.vehicleKind,
                allowsVehicleKindEdit: allowsVehicleKindEdit,
                currentConnectionToken: currentConnectionToken,
                onSelectVehicleKind: onSelectVehicleKind
            )
        }
        .onChange(of: phoneDrive?.navigationSettingsRequest) { _, request in
            if let request, request > 0 { showsPhoneDriveSettings = true }
        }
        .onChange(of: showsRefloatReadings) { _, _ in phoneDrive?.cancel(.navigation) }
        .onChange(of: drivetrainEditor != nil) { _, _ in phoneDrive?.cancel(.navigation) }
        .onChange(of: warningAnnouncement) { _, announcement in
            if let announcement {
                AccessibilityNotification.Announcement(announcement).post()
            }
        }
    }

    private var warningAnnouncement: String? {
        presentation.warningAnnouncement(isStale: isTelemetryStale)
    }

    var resolvedRefloatReadingsFootpadText: String? {
        guard supportsFootpad, !isTelemetryStale else { return nil }
        return liveSnapshot?.footpad?.stateDisplayText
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
        return (
            isStale: isTelemetryStale,
            clearsVisualValue: isTelemetryStale,
            warningTitle: warningTitle,
            exposesCustomize: false,
            exposesDisconnectInHeader: disconnect != nil
        )
    }
}

private struct RideHorizonReadingTile: View {
    let tile: PevDashboardTile

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(tile.label).font(.caption.weight(.semibold)).foregroundStyle(RideHorizonTheme.mutedInk)
            Text(tile.metricValue.displayText).font(.title3.weight(.bold)).foregroundStyle(RideHorizonTheme.ink)
            if !tile.unit.isEmpty || !tile.detail.isEmpty {
                Text([tile.unit, tile.detail].filter { !$0.isEmpty }.joined(separator: " · "))
                    .font(.caption).foregroundStyle(RideHorizonTheme.mutedInk)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(14)
        .background(RideHorizonTheme.cardSurface, in: RoundedRectangle(cornerRadius: 16))
        .accessibilityElement(children: .combine)
        .accessibilityValue(tile.metricValue.accessibilityValue(unit: tile.unit, detail: tile.detail))
    }
}
