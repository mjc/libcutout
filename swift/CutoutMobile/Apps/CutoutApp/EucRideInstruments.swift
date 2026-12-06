import CutoutMobile
import CutoutMobileFFI
import SwiftUI

/// Shared instrument composition; vehicle adapters supply meaning and supported readings.
struct PevRideInstrumentLayout<Header: View, Primary: View, Summary: View, Secondary: View>: View {
    @Environment(\.musicCompactPlayerFrame) private var musicCompactPlayerFrame
    let header: Header
    let primary: (Bool) -> Primary
    let summary: Summary
    let secondary: Secondary
    let spacing: CGFloat
    let bottomPadding: CGFloat
    let ink: Color
    let canvas: Color
    let landscapeOverride: Bool?

    init(
        spacing: CGFloat = 12,
        bottomPadding: CGFloat = 28,
        ink: Color = PevColors.primaryText,
        canvas: Color = PevColors.pageBackground,
        landscapeOverride: Bool? = nil,
        @ViewBuilder header: () -> Header,
        @ViewBuilder primary: @escaping (Bool) -> Primary,
        @ViewBuilder summary: () -> Summary,
        @ViewBuilder secondary: () -> Secondary
    ) {
        self.header = header()
        self.primary = primary
        self.summary = summary()
        self.secondary = secondary()
        self.spacing = spacing
        self.bottomPadding = bottomPadding
        self.ink = ink
        self.canvas = canvas
        self.landscapeOverride = landscapeOverride
    }

    var body: some View {
        GeometryReader { geometry in
            let height = RideViewportLayout.visibleHeight(
                in: geometry, musicPlayerFrame: musicCompactPlayerFrame,
                bottomSafeAreaInset: geometry.safeAreaInsets.bottom)
            let landscape = landscapeOverride ?? (geometry.size.width > height)
            VStack(spacing: spacing) {
                header
                if landscape {
                    HStack(spacing: 24) {
                        primary(true)
                        VStack(spacing: 12) {
                            summary
                            secondary
                        }
                        .frame(width: min(320, geometry.size.width * 0.4))
                    }
                } else {
                    primary(false).frame(maxHeight: .infinity)
                    summary
                    secondary
                }
            }
            .padding(.horizontal, 24)
            .padding(.top, landscape ? 8 : 0)
            .padding(.bottom, bottomPadding)
            .frame(width: geometry.size.width, height: height, alignment: .top)
            .foregroundStyle(ink)
        }
        .background(canvas)
    }
}

/// The approved Ride face keeps speed above its main instrument in portrait,
/// and places them alongside one another when the available space is wide.
struct PevRidePrimaryInstruments<Accessory: View, Instrument: View>: View {
    let speed: RideHeroReadout
    let caption: String
    let landscape: Bool
    let speedAccessory: Accessory
    let instrument: (CGSize) -> Instrument
    let speedFraction: CGFloat
    let muted: Color
    let clearsVisualValue: Bool

    init(
        speed: RideHeroReadout, caption: String, landscape: Bool,
        speedFraction: CGFloat = 0.42,
        muted: Color = PevColors.muted,
        clearsVisualValue: Bool = false,
        @ViewBuilder speedAccessory: () -> Accessory,
        @ViewBuilder instrument: @escaping (CGSize) -> Instrument
    ) {
        self.speed = speed
        self.caption = caption
        self.landscape = landscape
        self.speedAccessory = speedAccessory()
        self.instrument = instrument
        self.speedFraction = speedFraction
        self.muted = muted
        self.clearsVisualValue = clearsVisualValue
    }

    var body: some View {
        GeometryReader { geometry in
            let speedHeight = geometry.size.height * (landscape ? 1 : speedFraction)
            let speedWidth = geometry.size.width * (landscape ? 0.22 : 0.44)
            let instrumentSize = CGSize(
                width: geometry.size.width * (landscape ? 0.5 : 1),
                height: landscape ? geometry.size.height : max(0, geometry.size.height - speedHeight - 4)
            )
            let layout = landscape ? AnyLayout(HStackLayout(spacing: 24)) : AnyLayout(VStackLayout(spacing: 4))
            layout {
                VStack(spacing: 0) {
                    PevRideSpeedReading(
                        speed: speed, caption: caption,
                        pointSize: min(170, speedWidth, speedHeight * 0.88),
                        muted: muted,
                        clearsVisualValue: clearsVisualValue
                    )
                    speedAccessory
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .frame(height: landscape ? nil : speedHeight)
                instrument(instrumentSize)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
    }
}

extension PevRidePrimaryInstruments where Accessory == EmptyView {
    init(
        speed: RideHeroReadout, caption: String, landscape: Bool,
        @ViewBuilder instrument: @escaping (CGSize) -> Instrument
    ) {
        self.init(
            speed: speed, caption: caption, landscape: landscape, speedAccessory: { EmptyView() },
            instrument: instrument)
    }
}

/// Presentation only: values and PWM applicability come from the existing ride projection.
struct EucRideInstruments: View {
    @Environment(\.verticalSizeClass) private var verticalSizeClass
    @Environment(\.musicCompactPlayerFrame) private var musicCompactPlayerFrame
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.colorSchemeContrast) private var colorSchemeContrast
    @State private var showsReadings = false
    @State private var showsDisplaySettings = false

    let title: String
    let subtitle: String
    let statusTone: PevDashboardStatusPillTone
    let captureStatusText: String?
    let speed: RideHeroReadout
    let headroom: PevSafetyBar?
    let headroomNumber: String?
    let batteryProgress: Double?
    let tiles: [PevDashboardTile]
    let gpsSpeed: PevDashboardTile
    var disconnect: (() -> Void)? = nil
    var telemetry: TelemetrySnapshot? = nil
    var bmsSnapshot: BmsSnapshot? = nil
    var phoneLocationReadback: PhoneLocationReadback? = nil
    var now: MonotonicMilliseconds = MonotonicMilliseconds(0)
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
    var isStale: Bool = false
    var warningTitle: String? = nil
    var isLoadingDisplayPreferences: Bool = false
    var displayPreferencesLoadError: String? = nil
    var displayPreferencesError: String? = nil
    var onRetryLoadDisplayPreferences: (() -> Void)? = nil
    var onSaveDisplayPreferences: ((MobileRideDisplayPreferencesDto) -> Void)? = nil

    private var effectivePreferences: MobileRideDisplayPreferencesDto {
        displayPreferences
            ?? MobileRideDisplayPreferencesDto(
                faceStyle: .fused,
                palette: .graphiteSignal,
                tiles: [.packVoltage, .power, .temperature, .gpsSpeed],
                showSessionStrip: false,
                showEnvelopeRibbon: true,
                alarmHeadroomPermille: 200
            )
    }

    private var effectiveProjection: MobileHeadroomTraceProjectionDto {
        if let headroomProjection {
            return headroomProjection
        }
        let permille: Int? = {
            guard !isStale, let headroom, case .available = headroom.metricValue, let progress = headroom.progress
            else { return nil }
            return Int((max(0, min(1, progress)) * 1_000).rounded())
        }()
        return RideCockpitTelemetryFormatter.singleSampleProjection(
            headroomPermille: permille,
            isStale: isStale,
            alarmThresholdPermille: effectivePreferences.alarmHeadroomPermille
        )
    }

    private var effectiveIsStale: Bool {
        isStale || effectiveProjection.isStale
    }

    private var batteryPercentValue: Int? {
        if let reported = telemetry?.batteryLevelReported {
            return Int(reported.value)
        }
        if let estimated = telemetry?.batteryLevelEstimated {
            return Int(estimated.value)
        }
        if let batteryProgress {
            return Int((max(0, min(1, batteryProgress)) * 100).rounded())
        }
        return nil
    }

    private var isBatteryEstimated: Bool {
        guard let telemetry else { return false }
        return telemetry.batteryLevelReported == nil && telemetry.batteryLevelEstimated != nil
    }

    private var packVoltageText: String? {
        if let voltage = telemetry?.voltage {
            return RideUnits.voltageText(millivolts: voltage.value, fractionDigits: 1)
        }
        if let tile = tile(.packVoltage), case .available(let display, _) = tile.metricValue {
            return display
        }
        return nil
    }

    private var tileReadings: [RideCockpitTileReading] {
        if let telemetry {
            return RideCockpitTelemetryFormatter.tileReadings(
                for: effectivePreferences.tiles,
                telemetry: telemetry,
                bmsSnapshot: bmsSnapshot,
                phoneLocation: phoneLocationReadback
                    ?? PhoneLocationReadback(
                        snapshot: MobilePhoneLocationSnapshotDto(latestSample: nil, gpsSpeed: nil)
                    ),
                now: now,
                isStale: effectiveIsStale,
                speedUnit: speed.displayUnit ?? RideUnits.speedUnit
            )
        }
        return RideCockpitTelemetryFormatter.tileReadings(
            for: effectivePreferences.tiles,
            legacyTiles: tiles,
            gpsSpeed: gpsSpeed,
            isStale: effectiveIsStale
        )
    }

    var body: some View {
        let prefs = effectivePreferences
        let palette = RideCockpitPaletteTokens.resolve(
            palette: prefs.palette,
            colorScheme: colorScheme,
            contrast: colorSchemeContrast
        )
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
            let fullPortraitLayoutHeight: CGFloat = 580
            let scaleBasis = visibleHeight >= fullPortraitLayoutHeight ? fullPortraitLayoutHeight : visibleHeight
            let compact = !landscape && scaleBasis < 560
            let constrainedScale = max(0.50, min(1, (scaleBasis - 220) / 360))
            let speedPointSize: CGFloat = landscape ? min(116, geometry.size.width * 0.18) : 72 * constrainedScale
            let spacing: CGFloat = compact ? 5 : 7

            VStack(spacing: spacing) {
                header(palette: palette)
                if landscape {
                    HStack(alignment: .top, spacing: 18) {
                        VStack(spacing: 8) {
                            PevRideSpeedReading(
                                speed: speed,
                                caption: localizedAppText("euc.speed.caption"),
                                pointSize: speedPointSize,
                                muted: palette.mutedInk,
                                clearsVisualValue: effectiveIsStale
                            )
                            .frame(maxWidth: .infinity)
                            RideCockpitHeadroomInstrument(
                                faceStyle: prefs.faceStyle,
                                palette: palette,
                                projection: effectiveProjection,
                                showEnvelopeRibbon: prefs.showEnvelopeRibbon,
                                isStale: effectiveIsStale,
                                warningTitle: warningTitle,
                                compact: true,
                                accessibilityLabelText: localizedAppText("ride.safety.pwm_headroom"),
                                accessibilityValueOverride: headroomAccessibilityValue
                            )
                            .accessibilityIdentifier("euc.ride.headroom")
                        }
                        .frame(maxWidth: .infinity)

                        VStack(spacing: 6) {
                            if prefs.showSessionStrip {
                                RideCockpitSessionStrip(
                                    rideDistanceMillimetres: rideDistanceMillimetres ?? telemetry?.tripDistance?.value,
                                    sessionPeaks: sessionPeaks,
                                    palette: palette,
                                    compact: true,
                                    speedUnit: speed.displayUnit ?? RideUnits.speedUnit
                                )
                            }
                            RideCockpitBatteryBar(
                                batteryPercent: batteryPercentValue,
                                isEstimated: isBatteryEstimated,
                                packVoltageText: packVoltageText,
                                cellSpreadMillivolts: bmsSnapshot?.cellDelta?.value,
                                isStale: effectiveIsStale,
                                palette: palette,
                                compact: true,
                                onTap: { showsReadings = true }
                            )
                            RideCockpitTileDeck(
                                readings: tileReadings,
                                palette: palette,
                                compact: true,
                                tileMinHeight: 34
                            )
                        }
                        .frame(width: min(360, geometry.size.width * 0.48))
                    }
                } else {
                    PevRideSpeedReading(
                        speed: speed,
                        caption: localizedAppText("euc.speed.caption"),
                        pointSize: speedPointSize,
                        muted: palette.mutedInk,
                        clearsVisualValue: effectiveIsStale
                    )
                    .frame(maxWidth: .infinity)
                    .frame(height: speedPointSize * 1.05)

                    RideCockpitHeadroomInstrument(
                        faceStyle: prefs.faceStyle,
                        palette: palette,
                        projection: effectiveProjection,
                        showEnvelopeRibbon: prefs.showEnvelopeRibbon,
                        isStale: effectiveIsStale,
                        warningTitle: warningTitle,
                        compact: compact,
                        accessibilityLabelText: localizedAppText("ride.safety.pwm_headroom"),
                        accessibilityValueOverride: headroomAccessibilityValue
                    )
                    .accessibilityIdentifier("euc.ride.headroom")

                    if prefs.showSessionStrip {
                        RideCockpitSessionStrip(
                            rideDistanceMillimetres: rideDistanceMillimetres ?? telemetry?.tripDistance?.value,
                            sessionPeaks: sessionPeaks,
                            palette: palette,
                            compact: compact,
                            speedUnit: speed.displayUnit ?? RideUnits.speedUnit
                        )
                    }

                    RideCockpitBatteryBar(
                        batteryPercent: batteryPercentValue,
                        isEstimated: isBatteryEstimated,
                        packVoltageText: packVoltageText,
                        cellSpreadMillivolts: bmsSnapshot?.cellDelta?.value,
                        isStale: effectiveIsStale,
                        palette: palette,
                        compact: compact,
                        onTap: { showsReadings = true }
                    )

                    RideCockpitTileDeck(
                        readings: tileReadings,
                        palette: palette,
                        compact: compact,
                        tileMinHeight: compact ? 32 : 42
                    )
                }
            }
            .padding(.horizontal, 16)
            .padding(.top, landscape ? 8 : 0)
            .padding(.bottom, compact ? 6 : 10)
            .frame(width: geometry.size.width, height: visibleHeight, alignment: .top)
            .foregroundStyle(palette.ink)
        }
        .background(palette.canvas.ignoresSafeArea())
        .sheet(isPresented: $showsReadings) {
            PevRideReadingsDetail(tiles: tiles + [gpsSpeed], footpadText: nil)
        }
        .sheet(isPresented: $showsDisplaySettings) {
            if let onSaveDisplayPreferences {
                RideDisplaySettingsSheet(
                    vehicleKind: .electricUnicycle,
                    preferences: prefs,
                    isLoading: isLoadingDisplayPreferences,
                    loadError: displayPreferencesLoadError,
                    saveError: displayPreferencesError,
                    onRetryLoad: onRetryLoadDisplayPreferences,
                    onUpdate: onSaveDisplayPreferences
                )
            }
        }
    }

    private var headroomAccessibilityValue: String {
        guard !effectiveIsStale else {
            return PevDashboardMetricValue.unavailable.accessibilityText
        }
        if let headroom {
            return headroom.metricValue.accessibilityText
        }
        if let latest = effectiveProjection.latestHeadroomPermille {
            return RideUnits.permillePercentText(latest) + "%"
        }
        return PevDashboardMetricValue.unavailable.accessibilityText
    }

    private func header(palette: RideCockpitPaletteTokens) -> some View {
        HStack(spacing: 4) {
            PevRideStatusHeader(
                title: title, subtitle: subtitle, statusTone: statusTone,
                captureStatusText: captureStatusText, quietStatus: true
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
    }

    private func tile(_ kind: PevDashboardTileKind) -> PevDashboardTile? {
        tiles.first { $0.kind == kind }
    }
}

/// Shared speed typography; the caller supplies its typed vehicle readout and caption.
struct PevRideSpeedReading: View {
    let speed: RideHeroReadout
    let caption: String
    let pointSize: CGFloat
    var muted: Color = PevColors.muted
    var clearsVisualValue: Bool = false

    var resolvedDisplayText: String {
        clearsVisualValue
            ? RideCockpitTelemetryFormatter.unavailablePlaceholder
            : (speed.displayValue ?? localizedAppText("ride.hero.value.unavailable"))
    }

    var resolvedAccessibilityValue: String {
        clearsVisualValue
            ? RideHeroReadout.unavailable(freshness: .stale, severity: .caution).accessibilityValue
            : speed.accessibilityValue
    }

    var body: some View {
        let value = Text(resolvedDisplayText)
            .font(.system(size: pointSize, weight: .bold))
            .monospacedDigit()
            .tracking(-pointSize * 0.055)
        let unit = Text(speed.displayUnit ?? RideUnits.speedUnit)
            .font(.title3.weight(.semibold))
            .foregroundStyle(muted)
        Text("\(value) \(unit)")
            .lineLimit(1)
            .minimumScaleFactor(0.5)
            .accessibilityLabel(caption)
            .accessibilityValue(resolvedAccessibilityValue)
            .accessibilityIdentifier("ride.hero.speed")
    }
}

struct PevInstrumentReading: View {
    let label: String
    let value: PevDashboardMetricValue
    let unit: String
    let pointSize: CGFloat
    let identifier: String
    var alignment: HorizontalAlignment = .leading
    var showsDisclosure = false
    var showsProgress = false
    var progress: Double? = nil
    var detail = ""
    var ink: Color = PevColors.primaryText
    var muted: Color = PevColors.muted

    var body: some View {
        visualContent
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(label)
            .accessibilityValue(value.accessibilityValue(unit: unit, detail: detail))
            .accessibilityIdentifier(identifier)
    }

    var visualContent: some View {
        VStack(alignment: alignment, spacing: pointSize > 60 ? 18 : 5) {
            HStack(spacing: 6) {
                Text(label)
                if showsDisclosure {
                    Image(systemName: "chevron.forward")
                        .font(.caption2.weight(.semibold))
                }
            }
            .font(
                pointSize > 60
                    ? .title3.weight(.semibold)
                    : pointSize > 30 ? .subheadline.weight(.medium) : .caption.weight(.medium)
            )
            .foregroundStyle(pointSize > 60 ? ink : muted)
            .lineLimit(1)
            .minimumScaleFactor(0.75)
            HStack(alignment: .firstTextBaseline, spacing: 3) {
                Text(value.displayText)
                    .font(.system(size: pointSize, weight: .semibold))
                    .monospacedDigit()
                    .tracking(-pointSize * 0.035)
                if value != .unavailable {
                    Text(unit)
                        .font(
                            pointSize > 60
                                ? .system(size: pointSize * 0.4, weight: .semibold)
                                : pointSize > 30 ? .title3 : .caption
                        )
                        .foregroundStyle(muted)
                }
            }
            .lineLimit(1)
            .minimumScaleFactor(0.6)
            if showsProgress {
                GeometryReader { geometry in
                    Capsule().fill(PevColors.cardStroke)
                        .overlay(alignment: .leading) {
                            if let progress {
                                Capsule().fill(PevColors.primaryText)
                                    .frame(width: geometry.size.width * max(0, min(1, progress)))
                            }
                        }
                }
                .frame(width: 93, height: 4)
                .accessibilityHidden(true)
            }
        }
    }
}

struct EucHeadroomGauge: View {
    @Environment(\.colorScheme) private var colorScheme
    let headroom: PevSafetyBar?
    var percentage: String? = nil

    var displayedProgress: Double? {
        guard let headroom, case .available = headroom.metricValue else { return nil }
        return headroom.progress.map { max(0, min(1, $0)) }
    }

    var body: some View {
        PevRideReserveGauge(
            label: localizedAppText("ride.safety.pwm_headroom"),
            valueText: percentage ?? headroom?.metricValue.displayText
                ?? PevDashboardMetricValue.unavailable.displayText,
            unit: percentage == nil ? "" : RideUnits.percentUnit,
            progress: displayedProgress, accent: accent
        )
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(localizedAppText("ride.safety.pwm_headroom"))
        .accessibilityValue(
            headroom?.metricValue.accessibilityText ?? PevDashboardMetricValue.unavailable.accessibilityText
        )
        .accessibilityIdentifier("euc.ride.headroom")
    }

    private var accent: Color { colorScheme == .dark ? PevColors.yellow : PevColors.primaryText }
}

/// Shared semicircular instrument; callers supply the metric's meaning and validated progress.
struct PevRideReserveGauge: View {
    @Environment(\.layoutDirection) private var layoutDirection
    let label: String
    let valueText: String
    let unit: String
    let progress: Double?
    let accent: Color
    var track: Color = PevColors.cardStroke
    var ink: Color = PevColors.primaryText
    var muted: Color = PevColors.muted
    var showsScale = true
    var compact = false
    var valueScale: CGFloat = 0.23

    var body: some View {
        GeometryReader { geometry in
            let width = min(360, geometry.size.width, max(0, geometry.size.height - (compact ? 30 : 60)) * 2)
            let height = width / 2
            VStack(spacing: compact ? 6 : 12) {
                Text(label)
                    .font(compact ? .caption.weight(.semibold) : .title3.weight(.semibold))
                    .foregroundStyle(ink)
                    .lineLimit(1)
                    .minimumScaleFactor(0.7)
                ZStack(alignment: .bottom) {
                    EucHeadroomArc()
                        .stroke(track, style: StrokeStyle(lineWidth: compact ? 4 : 10, lineCap: .round))
                    if let progress, progress > 0 {
                        EucHeadroomArc()
                            .trim(from: 0, to: max(0, min(1, progress)))
                            .stroke(accent, style: StrokeStyle(lineWidth: compact ? 4 : 10, lineCap: .round))
                            .scaleEffect(x: layoutDirection == .rightToLeft ? -1 : 1, y: 1)
                    }
                    headroomValue(pointSize: min(84, width * valueScale))
                        .padding(.bottom, 4)
                }
                .frame(width: max(0, width - 12), height: max(0, height - 6))
                if showsScale {
                    HStack {
                        Text(0.formatted())
                        Spacer()
                        Text(100.formatted())
                    }
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(muted)
                    .frame(width: max(0, width - 12))
                    .accessibilityHidden(true)
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }

    private func headroomValue(pointSize: CGFloat) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 4) {
            Text(valueText)
                .font(.system(size: pointSize, weight: .bold))
            if !unit.isEmpty {
                Text(unit)
                    .font(.system(size: pointSize * 0.4, weight: .semibold))
            }
        }
        .monospacedDigit()
        .tracking(-2)
        .foregroundStyle(accent)
        .lineLimit(1)
        .minimumScaleFactor(0.5)
    }

}

private struct EucHeadroomArc: Shape {
    func path(in rect: CGRect) -> Path {
        var path = Path()
        path.addArc(
            center: CGPoint(x: rect.midX, y: rect.maxY), radius: rect.width / 2,
            startAngle: .degrees(180), endAngle: .degrees(0), clockwise: false
        )
        return path
    }
}
