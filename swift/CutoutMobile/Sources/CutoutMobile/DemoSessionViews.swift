import CutoutMobileFFI
import Foundation
import Observation
import SwiftUI

/// Catalog metadata for the three isolated Demo Mode vehicle profiles.
public enum DemoVehicleProfileCatalog {
    public static let allProfiles: [MobileDemoVehicleProfileDto] = [
        .electricUnicycle,
        .vescBalanceBoard,
        .electricSkateboard,
    ]

    public static func displayName(for profile: MobileDemoVehicleProfileDto) -> String {
        switch profile {
        case .electricUnicycle: pevLocalizedText("demo.profile.euc.title")
        case .vescBalanceBoard: pevLocalizedText("demo.profile.vesc.title")
        case .electricSkateboard: pevLocalizedText("demo.profile.eskate.title")
        }
    }

    public static func subtitle(for profile: MobileDemoVehicleProfileDto) -> String {
        switch profile {
        case .electricUnicycle: pevLocalizedText("demo.profile.euc.subtitle")
        case .vescBalanceBoard: pevLocalizedText("demo.profile.vesc.subtitle")
        case .electricSkateboard: pevLocalizedText("demo.profile.eskate.subtitle")
        }
    }

    public static func vehicleKind(for profile: MobileDemoVehicleProfileDto) -> MobileVehicleKindDto {
        switch profile {
        case .electricUnicycle: .electricUnicycle
        case .vescBalanceBoard: .onewheel
        case .electricSkateboard: .eskate
        }
    }

    public static func supportsHeadroom(for profile: MobileDemoVehicleProfileDto) -> Bool {
        profile != .electricSkateboard
    }

    public static func accessibilityKey(for profile: MobileDemoVehicleProfileDto) -> String {
        switch profile {
        case .electricUnicycle: "euc"
        case .vescBalanceBoard: "vesc"
        case .electricSkateboard: "eskate"
        }
    }
}

/// Isolated, deterministic Demo Mode controller backed solely by `MobileDemoTelemetrySimulator`.
///
/// Demo sessions keep all telemetry, preferences, and dropout state in memory and never write
/// to `RideDatabaseHandle`, garage vehicles, ride history, or community endpoints.
@MainActor
@Observable
public final class DemoSessionModel: Identifiable {
    public static let tickIntervalMs: UInt64 = 250
    public static let staleAfterMs: UInt64 = 2_000
    public static let defaultDropoutDurationMs: UInt64 = 3_500

    public let id = UUID()
    public let profile: MobileDemoVehicleProfileDto
    private let simulator: MobileDemoTelemetrySimulator

    public private(set) var elapsedMs: UInt64
    public private(set) var latestFrame: MobileDemoTelemetryFrameDto
    public private(set) var headroomProjection: MobileHeadroomTraceProjectionDto
    public private(set) var sessionPeaks: MobileRideSessionPeaksDto
    public private(set) var isTelemetryLost: Bool
    public var displayPreferences: MobileRideDisplayPreferencesDto {
        didSet {
            let normalized = mobileNormalizeRideDisplayPreferences(preferences: displayPreferences)
            if normalized != displayPreferences {
                displayPreferences = normalized
            }
            headroomProjection = simulator.projectHeadroomTrace(
                nowMs: elapsedMs,
                staleAfterMs: Self.staleAfterMs,
                alarmThresholdPermille: displayPreferences.alarmHeadroomPermille
            )
        }
    }

    @ObservationIgnored private var dropoutWindows: [(startMs: UInt64, endMs: UInt64)] = []
    @ObservationIgnored private var tickerTask: Task<Void, Never>?

    public init(
        profile: MobileDemoVehicleProfileDto,
        initialElapsedMs: UInt64 = 0
    ) {
        let simulator = MobileDemoTelemetrySimulator(profile: profile)
        let preferences = mobileDefaultRideDisplayPreferences(
            vehicleKind: DemoVehicleProfileCatalog.vehicleKind(for: profile)
        )
        let initialFrame = simulator.step(elapsedMs: initialElapsedMs)
        let initialProjection = simulator.projectHeadroomTrace(
            nowMs: initialElapsedMs,
            staleAfterMs: Self.staleAfterMs,
            alarmThresholdPermille: preferences.alarmHeadroomPermille
        )

        self.profile = profile
        self.simulator = simulator
        self.elapsedMs = initialElapsedMs
        self.latestFrame = initialFrame
        self.headroomProjection = initialProjection
        self.sessionPeaks = simulator.sessionPeaks()
        self.isTelemetryLost = initialProjection.isStale
        self.displayPreferences = preferences
    }

    isolated deinit {
        tickerTask?.cancel()
    }

    public var supportsHeadroom: Bool {
        DemoVehicleProfileCatalog.supportsHeadroom(for: profile)
    }

    public var warningTitle: String? {
        guard !isTelemetryLost, latestFrame.warningActive else { return nil }
        if latestFrame.warningMessage == "Reduce acceleration" || latestFrame.warningMessage == nil {
            return pevLocalizedText("euc.warning.reduce_acceleration")
        }
        return latestFrame.warningMessage
    }

    public var headroomAccessibilityLabel: String {
        switch profile {
        case .electricUnicycle: pevLocalizedText("ride.cockpit.headroom.label")
        case .vescBalanceBoard: pevLocalizedText("ride.cockpit.headroom.label")
        case .electricSkateboard: pevLocalizedText("ride.cockpit.headroom.label")
        }
    }

    public var telemetrySnapshot: TelemetrySnapshot {
        Self.telemetrySnapshot(from: latestFrame)
    }

    public var tileReadings: [RideCockpitTileReading] {
        RideCockpitTelemetryFormatter.tileReadings(
            for: displayPreferences.tiles,
            telemetry: isTelemetryLost ? nil : telemetrySnapshot,
            bmsSnapshot: nil,
            phoneLocation: PhoneLocationReadback(
                snapshot: MobilePhoneLocationSnapshotDto(latestSample: nil, gpsSpeed: nil)
            ),
            now: MonotonicMilliseconds(elapsedMs),
            isStale: isTelemetryLost
        )
    }

    public func start() {
        guard tickerTask == nil else { return }
        tickerTask = Task { @MainActor [weak self] in
            while !Task.isCancelled {
                do {
                    try await Task.sleep(for: .milliseconds(Self.tickIntervalMs))
                } catch {
                    return
                }
                guard let self, !Task.isCancelled else { return }
                self.advance(byMs: Self.tickIntervalMs)
            }
        }
    }

    public func stop() {
        tickerTask?.cancel()
        tickerTask = nil
    }

    public func advance(byMs deltaMs: UInt64 = DemoSessionModel.tickIntervalMs) {
        step(toMs: elapsedMs &+ deltaMs)
    }

    public func step(toMs targetElapsedMs: UInt64) {
        elapsedMs = targetElapsedMs
        latestFrame = simulator.step(elapsedMs: targetElapsedMs)
        headroomProjection = simulator.projectHeadroomTrace(
            nowMs: targetElapsedMs,
            staleAfterMs: Self.staleAfterMs,
            alarmThresholdPermille: displayPreferences.alarmHeadroomPermille
        )
        sessionPeaks = simulator.sessionPeaks()
        let insideDropout = dropoutWindows.contains { window in
            targetElapsedMs >= window.startMs && targetElapsedMs < window.endMs
        }
        isTelemetryLost = headroomProjection.isStale || insideDropout
    }

    public func injectDropout(durationMs: UInt64 = DemoSessionModel.defaultDropoutDurationMs) {
        guard durationMs > 0 else { return }
        let startMs = elapsedMs
        simulator.injectDropout(startMs: startMs, durationMs: durationMs)
        dropoutWindows.append((startMs: startMs, endMs: startMs &+ durationMs))
        headroomProjection = simulator.projectHeadroomTrace(
            nowMs: elapsedMs,
            staleAfterMs: Self.staleAfterMs,
            alarmThresholdPermille: displayPreferences.alarmHeadroomPermille
        )
        isTelemetryLost = true
    }

    public func reset() {
        simulator.reset()
        dropoutWindows.removeAll()
        step(toMs: 0)
    }

    public static func telemetrySnapshot(from frame: MobileDemoTelemetryFrameDto) -> TelemetrySnapshot {
        let current: BatteryCurrent =
            if frame.batteryCurrentMilliamps > 0 {
                .currentOut(milliamps: UInt32(frame.batteryCurrentMilliamps))
            } else if frame.batteryCurrentMilliamps < 0 {
                .currentIn(milliamps: UInt32(clamping: -Int64(frame.batteryCurrentMilliamps)))
            } else {
                .zero
            }

        let pwm = frame.pwmPermille.map { DutyCycle(permille: Int16(clamping: min($0, 1_000))) }
        let motorCurrent = frame.motorCurrentMilliamps.map { PhaseCurrent(value: $0) }
        let pitch = frame.pitchMillidegrees.map { Angle(value: $0) }
        let roll = frame.rollMillidegrees.map { Angle(value: $0) }

        return TelemetrySnapshot(
            at: MonotonicMilliseconds(frame.elapsedMs),
            speed: Speed(value: frame.speedMmPerS),
            voltage: Voltage(value: Int32(clamping: frame.voltageMillivolts)),
            batteryCurrent: current,
            motorCurrent: motorCurrent,
            power: Power(value: Int64(frame.powerMilliwatts)),
            controllerTemperature: Temperature(value: frame.temperatureMillicelsius),
            pwm: pwm,
            distance: Distance(value: frame.odometerMm),
            tripDistance: Distance(value: frame.tripDistanceMm),
            pitch: pitch,
            roll: roll,
            batteryLevelReported: BatteryLevel(value: frame.batteryPercent)
        )
    }
}

/// Picker section on Connect / Garage allowing riders to preview any demo vehicle profile.
public struct DevicePickerDemoSection: View {
    @Environment(\.rideCockpitPaletteTokens) private var environmentPalette
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.colorSchemeContrast) private var colorSchemeContrast
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize

    public let onSelectProfile: (MobileDemoVehicleProfileDto) -> Void

    public init(onSelectProfile: @escaping (MobileDemoVehicleProfileDto) -> Void) {
        self.onSelectProfile = onSelectProfile
    }

    private var palette: RideCockpitPaletteTokens {
        environmentPalette
            ?? RideCockpitPaletteTokens.resolve(
                palette: .systemAdaptive,
                colorScheme: colorScheme,
                contrast: colorSchemeContrast
            )
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            VStack(alignment: .leading, spacing: 4) {
                Text(pevLocalizedText("demo.section.title"))
                    .font(.headline.weight(.semibold))
                    .foregroundStyle(palette.ink)
                    .accessibilityAddTraits(.isHeader)
                Text(pevLocalizedText("demo.section.subtitle"))
                    .font(.subheadline)
                    .foregroundStyle(palette.mutedInk)
                    .fixedSize(horizontal: false, vertical: true)
            }

            ForEach(DemoVehicleProfileCatalog.allProfiles, id: \.self) { profile in
                let kind = DemoVehicleProfileCatalog.vehicleKind(for: profile)
                let title = DemoVehicleProfileCatalog.displayName(for: profile)
                let subtitle = DemoVehicleProfileCatalog.subtitle(for: profile)
                let key = DemoVehicleProfileCatalog.accessibilityKey(for: profile)

                Button {
                    onSelectProfile(profile)
                } label: {
                    Group {
                        if dynamicTypeSize.isAccessibilitySize {
                            VStack(alignment: .leading, spacing: 12) {
                                profileSummary(kind: kind, title: title, subtitle: subtitle)
                                startBadge
                            }
                        } else {
                            HStack(spacing: 12) {
                                profileSummary(kind: kind, title: title, subtitle: subtitle)
                                startBadge
                            }
                        }
                    }
                    .padding(14)
                    .frame(maxWidth: .infinity, minHeight: 56, alignment: .leading)
                    .background(
                        RoundedRectangle(cornerRadius: 18, style: .continuous)
                            .fill(palette.card)
                            .overlay(
                                RoundedRectangle(cornerRadius: 18, style: .continuous)
                                    .stroke(palette.border, lineWidth: palette.borderWidth)
                            )
                    )
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(title)
                .accessibilityValue(subtitle)
                .accessibilityAddTraits(.isButton)
                .accessibilityIdentifier("demo.picker.profile.\(key)")
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("demo.picker.section")
    }

    private func profileSummary(kind: MobileVehicleKindDto, title: String, subtitle: String) -> some View {
        HStack(spacing: 12) {
            GarageVehicleSilhouette(vehicleKind: kind)
                .frame(width: 44, height: 44)
            VStack(alignment: .leading, spacing: 2) {
                Text(title)
                    .font(.body.weight(.semibold))
                    .foregroundStyle(palette.ink)
                    .fixedSize(horizontal: false, vertical: true)
                Text(subtitle)
                    .font(.caption)
                    .foregroundStyle(palette.mutedInk)
                    .fixedSize(horizontal: false, vertical: true)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    private var startBadge: some View {
        Text(pevLocalizedText("demo.action.start"))
            .font(.subheadline.weight(.bold))
            .foregroundStyle(palette.accentInk)
            .padding(.horizontal, 14)
            .padding(.vertical, 8)
            .frame(minHeight: 36)
            .background(
                RoundedRectangle(cornerRadius: 10, style: .continuous)
                    .fill(palette.accent)
            )
    }
}

/// Interactive isolated Demo cockpit reusing production `RideCockpit` components.
public struct DemoSessionView: View {
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.colorSchemeContrast) private var colorSchemeContrast
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize

    @Bindable public var model: DemoSessionModel
    public let onExit: () -> Void
    public let speedUnit: String

    @State private var showsDisplaySettings = false

    public init(
        model: DemoSessionModel,
        speedUnit: String = RideUnits.speedUnit,
        onExit: @escaping () -> Void
    ) {
        self.model = model
        self.speedUnit = speedUnit
        self.onExit = onExit
    }

    private var palette: RideCockpitPaletteTokens {
        RideCockpitPaletteTokens.resolve(
            palette: model.displayPreferences.palette,
            colorScheme: colorScheme,
            contrast: colorSchemeContrast
        )
    }

    public var body: some View {
        let resolvedPalette = palette
        let frame = model.latestFrame
        let packVoltageText = RideUnits.voltageText(millivolts: frame.voltageMillivolts, fractionDigits: 1)

        let speedDisplay =
            model.isTelemetryLost
            ? RideCockpitTelemetryFormatter.unavailablePlaceholder
            : RideUnits.speedText(millimetersPerSecond: frame.speedMmPerS)
        let heroSpeed = RideCockpitHeroSpeed(
            valueText: speedDisplay,
            unitText: speedUnit,
            captionText: pevLocalizedText("ride_analytics.cursor.speed"),
            accessibilityValue: model.isTelemetryLost
                ? pevLocalizedText("metric.availability.unavailable")
                : "\(speedDisplay) \(speedUnit)",
            isUnavailableOrStale: model.isTelemetryLost
        )

        Group {
            if model.supportsHeadroom {
                let summary = RideCockpitTelemetryFormatter.horizonSummaryMetrics(
                    telemetry: model.telemetrySnapshot,
                    rideDistanceMillimetres: frame.tripDistanceMm,
                    isStale: model.isTelemetryLost,
                    speedUnit: speedUnit
                )
                let extraTiles = model.tileReadings.filter {
                    $0.kind != .tripDistance && $0.kind != .power && $0.kind != .temperature
                }
                let headroomAccessibilityValue: String = {
                    if model.isTelemetryLost {
                        return
                            "\(pevLocalizedText("ride.cockpit.telemetry_lost")), \(pevLocalizedText("metric.availability.unavailable"))"
                    }
                    guard let permille = model.headroomProjection.latestHeadroomPermille else {
                        return pevLocalizedText("metric.availability.unavailable")
                    }
                    let base = RideUnits.permillePercentText(permille) + "%"
                    if let warningTitle = model.warningTitle {
                        return "\(warningTitle), \(base)"
                    }
                    return base
                }()

                RideHorizonCockpitView(
                    heroSpeed: heroSpeed,
                    projection: model.headroomProjection,
                    isStale: model.isTelemetryLost,
                    warningTitle: model.warningTitle,
                    headroomLabel: model.headroomAccessibilityLabel,
                    headroomAccessibilityValue: headroomAccessibilityValue,
                    headroomAccessibilityIdentifier: "demo.headroom",
                    batteryPercent: Int(frame.batteryPercent),
                    isBatteryEstimated: false,
                    packVoltageText: packVoltageText,
                    cellSpreadMillivolts: nil,
                    batteryAccessibilityIdentifier: "demo.battery",
                    tripMetric: summary.trip,
                    powerMetric: summary.power,
                    temperatureMetric: summary.temperature,
                    additionalTiles: extraTiles,
                    showSessionStrip: model.displayPreferences.showSessionStrip,
                    rideDistanceMillimetres: model.isTelemetryLost ? nil : frame.tripDistanceMm,
                    sessionPeaks: model.sessionPeaks,
                    speedUnit: speedUnit,
                    tilesAccessibilityIdentifier: "demo.tiles",
                    sessionStripAccessibilityIdentifier: "demo.session-strip"
                ) {
                    demoHorizonHeader(frame: frame)
                } footer: {
                    actionControls(palette: RideHorizonTheme.cockpitPalette)
                }
            } else {
                VStack(spacing: 0) {
                    demoHeader(palette: resolvedPalette, frame: frame)

                    ScrollView(.vertical, showsIndicators: false) {
                        VStack(alignment: .leading, spacing: 10) {
                            speedHero(palette: resolvedPalette, frame: frame)
                            if model.isTelemetryLost {
                                RideCockpitStatusBanner(
                                    kind: .stale,
                                    palette: resolvedPalette
                                )
                                .accessibilityIdentifier("demo.stale")
                            } else if let warningTitle = model.warningTitle {
                                RideCockpitStatusBanner(
                                    kind: .warning(title: warningTitle),
                                    palette: resolvedPalette
                                )
                                .accessibilityIdentifier("demo.warning")
                            }

                            RideCockpitBatteryBar(
                                batteryPercent: Int(frame.batteryPercent),
                                isEstimated: false,
                                packVoltageText: packVoltageText,
                                cellSpreadMillivolts: nil,
                                isStale: model.isTelemetryLost,
                                palette: resolvedPalette,
                                compact: false
                            )
                            .accessibilityIdentifier("demo.battery")

                            RideCockpitTileDeck(
                                readings: model.tileReadings,
                                palette: resolvedPalette,
                                compact: false
                            )
                            .accessibilityIdentifier("demo.tiles")

                            if model.displayPreferences.showSessionStrip {
                                RideCockpitSessionStrip(
                                    rideDistanceMillimetres: model.isTelemetryLost ? nil : frame.tripDistanceMm,
                                    sessionPeaks: model.sessionPeaks,
                                    palette: resolvedPalette,
                                    compact: false,
                                    speedUnit: speedUnit
                                )
                                .accessibilityIdentifier("demo.session-strip")
                            }

                            actionControls(palette: resolvedPalette)
                        }
                        .padding(.horizontal, 16)
                        .padding(.bottom, 24)
                    }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
                .background(resolvedPalette.canvas.ignoresSafeArea())
                .foregroundStyle(resolvedPalette.ink)
            }
        }
        .sheet(isPresented: $showsDisplaySettings) {
            RideDisplaySettingsSheet(
                vehicleKind: DemoVehicleProfileCatalog.vehicleKind(for: model.profile),
                preferences: model.displayPreferences,
                onUpdate: { updated in
                    model.displayPreferences = updated
                }
            )
        }
        .task(id: model.id) {
            model.start()
        }
        .onDisappear {
            model.stop()
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("demo.screen")
    }

    private func demoHorizonHeader(frame: MobileDemoTelemetryFrameDto) -> some View {
        HStack(spacing: 8) {
            Text(pevLocalizedText("demo.badge"))
                .font(.caption2.weight(.black))
                .foregroundStyle(RideHorizonTheme.bannerInk)
                .padding(.horizontal, 8)
                .padding(.vertical, 3)
                .background(Capsule().fill(RideHorizonTheme.amber))
                .accessibilityLabel(pevLocalizedText("demo.accessibility.badge"))
                .accessibilityIdentifier("demo.badge")

            VStack(alignment: .leading, spacing: 1) {
                Text(DemoVehicleProfileCatalog.displayName(for: frame.profile))
                    .font(.subheadline.weight(.bold))
                    .foregroundStyle(RideHorizonTheme.ink)
                    .lineLimit(1)
                Text(
                    "\(pevLocalizedText("demo.status.isolated")) · \(RideUnits.durationText(milliseconds: model.elapsedMs))"
                )
                .font(.caption2.weight(.medium).monospacedDigit())
                .foregroundStyle(RideHorizonTheme.mutedInk)
                .lineLimit(1)
            }
            .frame(maxWidth: .infinity, alignment: .leading)

            Button {
                showsDisplaySettings = true
            } label: {
                Image(systemName: "slider.horizontal.3")
                    .font(.body.weight(.semibold))
                    .foregroundStyle(RideHorizonTheme.ink)
                    .frame(width: 44, height: 44)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(pevLocalizedText("ride.display.customize"))
            .accessibilityIdentifier("demo.customize")

            Button(action: onExit) {
                Text(pevLocalizedText("demo.action.exit"))
                    .font(.caption.weight(.bold))
                    .foregroundStyle(RideHorizonTheme.ink)
                    .padding(.horizontal, 11)
                    .frame(minHeight: 34)
                    .background(Capsule().fill(Color.white.opacity(0.14)))
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier("demo.exit")
        }
        .frame(minHeight: 40)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("dashboard.top.navigation")
    }

    private func demoHeader(
        palette: RideCockpitPaletteTokens,
        frame: MobileDemoTelemetryFrameDto
    ) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 10) {
                Text(pevLocalizedText("demo.badge"))
                    .font(.caption.weight(.black))
                    .foregroundStyle(palette.accentInk)
                    .padding(.horizontal, 9)
                    .padding(.vertical, 4)
                    .background(Capsule().fill(palette.caution))
                    .accessibilityLabel(pevLocalizedText("demo.accessibility.badge"))
                    .accessibilityIdentifier("demo.badge")

                VStack(alignment: .leading, spacing: 1) {
                    Text(DemoVehicleProfileCatalog.displayName(for: frame.profile))
                        .font(.subheadline.weight(.bold))
                        .foregroundStyle(palette.ink)
                        .lineLimit(1)
                    Text(
                        "\(pevLocalizedText("demo.status.isolated")) · \(RideUnits.durationText(milliseconds: model.elapsedMs))"
                    )
                    .font(.caption.weight(.medium).monospacedDigit())
                    .foregroundStyle(palette.mutedInk)
                    .lineLimit(1)
                }
                .frame(maxWidth: .infinity, alignment: .leading)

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
                .accessibilityIdentifier("demo.customize")

                Button(action: onExit) {
                    Text(pevLocalizedText("demo.action.exit"))
                        .font(.subheadline.weight(.bold))
                        .foregroundStyle(palette.controlInk)
                        .padding(.horizontal, 12)
                        .frame(minHeight: 38)
                        .background(
                            Capsule().fill(palette.controlFill)
                        )
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("demo.exit")
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 10)
        .background(palette.card)
        .overlay(alignment: .bottom) {
            Rectangle()
                .fill(palette.border)
                .frame(height: 1)
                .accessibilityHidden(true)
        }
    }

    private func speedHero(
        palette: RideCockpitPaletteTokens,
        frame: MobileDemoTelemetryFrameDto
    ) -> some View {
        let speedDisplay =
            model.isTelemetryLost
            ? RideCockpitTelemetryFormatter.unavailablePlaceholder
            : RideUnits.speedText(millimetersPerSecond: frame.speedMmPerS)
        let pointSize: CGFloat = dynamicTypeSize.isAccessibilitySize ? 54 : 68

        return VStack(spacing: 2) {
            HStack(alignment: .firstTextBaseline, spacing: 6) {
                Text(speedDisplay)
                    .font(.system(size: pointSize, weight: .bold))
                    .monospacedDigit()
                    .tracking(-pointSize * 0.04)
                    .foregroundStyle(model.isTelemetryLost ? palette.mutedInk : palette.ink)
                Text(speedUnit)
                    .font(.title3.weight(.semibold))
                    .foregroundStyle(palette.mutedInk)
            }
            .lineLimit(1)
            .minimumScaleFactor(0.6)
        }
        .frame(maxWidth: .infinity)
        .padding(.vertical, 6)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(pevLocalizedText("ride_analytics.cursor.speed"))
        .accessibilityValue(
            model.isTelemetryLost
                ? pevLocalizedText("metric.availability.unavailable")
                : "\(speedDisplay) \(speedUnit)"
        )
        .accessibilityIdentifier("demo.speed")
    }

    private func actionControls(palette: RideCockpitPaletteTokens) -> some View {
        let layout =
            dynamicTypeSize.isAccessibilitySize
            ? AnyLayout(VStackLayout(spacing: 10))
            : AnyLayout(HStackLayout(spacing: 10))
        return layout {
            Button {
                model.injectDropout()
            } label: {
                Label(
                    pevLocalizedText("demo.action.test_dropout"),
                    systemImage: "antenna.radiowaves.left.and.right.slash"
                )
                .font(.subheadline.weight(.bold))
                .foregroundStyle(palette.ink)
                .frame(maxWidth: .infinity, minHeight: 46)
                .background(
                    RoundedRectangle(cornerRadius: 12, style: .continuous)
                        .fill(palette.elevatedCard)
                        .overlay(
                            RoundedRectangle(cornerRadius: 12, style: .continuous)
                                .stroke(palette.border, lineWidth: palette.borderWidth)
                        )
                )
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier("demo.test_dropout")

            Button(action: onExit) {
                Text(pevLocalizedText("demo.action.exit"))
                    .font(.subheadline.weight(.bold))
                    .foregroundStyle(palette.accentInk)
                    .frame(maxWidth: .infinity, minHeight: 46)
                    .background(
                        RoundedRectangle(cornerRadius: 12, style: .continuous)
                            .fill(palette.accent)
                    )
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier("demo.exit_footer")
        }
        .padding(.top, 4)
    }
}
