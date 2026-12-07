import CutoutMobile
import SwiftUI

extension RideCockpitHeroSpeed {
    static func from(
        readout: RideHeroReadout,
        captionText: String,
        gpsText: String? = nil,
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
            unitText: readout.displayUnit ?? RideUnits.speedUnit,
            gpsText: clearsVisualValue ? nil : gpsText,
            captionText: captionText,
            accessibilityValue: accessibilityValue,
            isUnavailableOrStale: isUnavailable
        )
    }
}

enum PevRideHeroStyle {
    case electricUnicycle
    case vesc

    static let electricUnicycleSpeedPointSize: CGFloat = 138
    static let unitPointSize: CGFloat = 24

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

struct PevRideHeroSection: View {
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.colorSchemeContrast) private var colorSchemeContrast

    let style: PevRideHeroStyle
    let title: String
    let subtitle: String
    let statusTone: PevDashboardStatusPillTone
    let captureStatusText: String?
    let speedReadout: RideHeroReadout
    let speedCaption: String
    var speedPointSize: CGFloat = 124
    var gpsSpeed: PevDashboardTile? = nil
    var compactLayout = false
    var palette: RideCockpitPaletteTokens? = nil
    var isStale = false
    var clearsVisualValue = false
    var warningTitle: String? = nil
    var onOpenDisplaySettings: (() -> Void)? = nil

    private var resolvedPalette: RideCockpitPaletteTokens {
        palette
            ?? RideCockpitPaletteTokens.resolve(
                palette: .systemAdaptive,
                colorScheme: colorScheme,
                contrast: colorSchemeContrast
            )
    }

    var resolvedDisplaySpeedText: String {
        (clearsVisualValue || speedReadout.isStale)
            ? RideCockpitTelemetryFormatter.unavailablePlaceholder
            : (speedReadout.displayValue ?? localizedAppText("ride.hero.value.unavailable"))
    }

    var resolvedSpeedAccessibilityValue: String {
        (clearsVisualValue || speedReadout.isStale)
            ? RideHeroReadout.unavailable(freshness: .stale, severity: .caution).accessibilityValue
            : speedReadout.accessibilityValue
    }

    var body: some View {
        let displaySpeedText = resolvedDisplaySpeedText
        let speedAccessibilityValue = resolvedSpeedAccessibilityValue

        VStack(spacing: 6) {
            HStack(alignment: .top, spacing: 8) {
                PevRideStatusHeader(
                    title: title, subtitle: subtitle, statusTone: statusTone,
                    captureStatusText: captureStatusText
                )
                if let onOpenDisplaySettings {
                    Button(action: onOpenDisplaySettings) {
                        Image(systemName: "slider.horizontal.3")
                            .font(.body.weight(.semibold))
                            .foregroundStyle(resolvedPalette.ink)
                            .frame(width: 44, height: 44)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(pevLocalizedText("ride.display.customize"))
                    .accessibilityIdentifier("ride.display.customize")
                }
            }

            if isStale {
                RideCockpitStatusBanner(
                    kind: .stale,
                    palette: resolvedPalette,
                    compact: true
                )
                .accessibilityIdentifier("ride.cockpit.stale")
            } else if let warningTitle, !warningTitle.isEmpty {
                RideCockpitStatusBanner(
                    kind: .warning(title: warningTitle),
                    palette: resolvedPalette,
                    compact: true
                )
                .accessibilityIdentifier("ride.cockpit.warning")
            }

            HStack(alignment: .center, spacing: 8) {
                Text(displaySpeedText)
                    .font(
                        dynamicTypeSize.isAccessibilitySize
                            ? .title2.weight(.black) : .system(size: speedPointSize, weight: .black)
                    )
                    .monospacedDigit()
                    .lineLimit(1)
                    .minimumScaleFactor(dynamicTypeSize.isAccessibilitySize ? 1 : 0.4)
                    .accessibilityLabel(speedCaption)
                    .accessibilityValue(speedAccessibilityValue)
                    .accessibilityIdentifier("ride.hero.speed")
                VStack(alignment: .leading, spacing: 8) {
                    Text(speedReadout.displayUnit ?? RideUnits.speedUnit)
                        .font(dynamicTypeSize.isAccessibilitySize ? .caption.weight(.bold) : .headline.weight(.bold))
                        .lineLimit(1)
                        .minimumScaleFactor(dynamicTypeSize.isAccessibilitySize ? 1 : 0.6)
                        .foregroundStyle(PevColors.muted)
                    if let gpsSpeed, !dynamicTypeSize.isAccessibilitySize || !compactLayout {
                        Text("GPS \(gpsSpeed.value)")
                            .font(.caption.weight(.semibold))
                            .monospacedDigit()
                            .lineLimit(1)
                            .minimumScaleFactor(dynamicTypeSize.isAccessibilitySize ? 1 : 0.6)
                            .foregroundStyle(PevColors.muted)
                            .accessibilityLabel(gpsSpeed.label)
                            .accessibilityValue(
                                gpsSpeed.metricValue.accessibilityValue(unit: gpsSpeed.unit, detail: gpsSpeed.detail)
                            )
                            .accessibilityIdentifier("ride.gps.speed")
                    }
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .foregroundStyle(PevColors.primaryText)
    }
}

struct PevRideStatusHeader: View {
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize
    let title: String
    let subtitle: String
    let statusTone: PevDashboardStatusPillTone
    let captureStatusText: String?
    var quietStatus = false

    var body: some View {
        let headerLayout =
            dynamicTypeSize.isAccessibilitySize
            ? AnyLayout(VStackLayout(alignment: .leading, spacing: 6))
            : AnyLayout(HStackLayout(spacing: 8))
        headerLayout {
            HStack(spacing: 8) {
                Text(title)
                    .font(
                        dynamicTypeSize.isAccessibilitySize
                            ? .caption.weight(.semibold) : .headline.weight(.semibold)
                    )
                    .fixedSize(horizontal: false, vertical: true)
                Circle()
                    .fill(PevColors.red)
                    .frame(width: 8, height: 8)
                    .opacity(captureStatusText == nil ? 0 : 1)
                    .accessibilityLabel(captureStatusText ?? "")
                    .accessibilityHidden(captureStatusText == nil)
                    .accessibilityIdentifier("ride.recording.indicator")
                Spacer(minLength: 0)
            }
            .layoutPriority(1)
            status
                .lineLimit(dynamicTypeSize.isAccessibilitySize ? nil : 1)
                .minimumScaleFactor(dynamicTypeSize.isAccessibilitySize ? 1 : 0.6)
                .layoutPriority(1)
        }
        .frame(maxWidth: .infinity, minHeight: 34, alignment: .leading)
        .accessibilityElement(children: .contain)
        .accessibilityHeading(.h1)
        .accessibilityLabel("\(title), \(subtitle)")
        .accessibilityValue(statusTone == .warning ? pevLocalizedText("status.accessibility.warning") : "")
        .accessibilityIdentifier("ride.hero.status")
    }

    @ViewBuilder
    private var status: some View {
        if quietStatus && statusTone != .warning {
            HStack(spacing: 6) {
                Circle().fill(PevColors.muted).frame(width: 6, height: 6)
                    .accessibilityHidden(true)
                Text(subtitle).font(.subheadline.weight(.medium))
            }
            .foregroundStyle(PevColors.muted)
        } else {
            PevDashboardStatusPill(title: subtitle, tone: statusTone)
        }
    }
}
