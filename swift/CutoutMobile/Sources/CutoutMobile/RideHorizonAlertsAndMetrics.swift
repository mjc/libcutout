import CutoutMobileFFI
import Foundation
import Observation
import SwiftUI

/// Screen-wide visual warning state exposed to Horizon hosts for outer edge and tab tinting.
public enum RideHorizonVisualAlert: Equatable, Sendable {
    case none
    case caution
    case alarm
    case stale

    public var tabAccent: Color {
        switch self {
        case .none: RideHorizonTheme.peach
        case .caution: Color(red: 0xff / 255, green: 0x9f / 255, blue: 0x16 / 255)
        case .alarm: Color(red: 0xff / 255, green: 0x36 / 255, blue: 0x26 / 255)
        case .stale: RideHorizonTheme.mutedInk
        }
    }

    var edgeColor: Color? {
        switch self {
        case .caution: Color(red: 1, green: 0xc0 / 255.0, blue: 0x63 / 255.0)
        case .alarm: Color(red: 1, green: 0x77 / 255.0, blue: 0x6d / 255.0)
        case .none, .stale: nil
        }
    }

    var edgeWidth: CGFloat {
        switch self {
        case .caution: 2.5
        case .alarm: 5.0
        case .none, .stale: 0
        }
    }

    var washTint: Color? {
        switch self {
        case .caution: Color(red: 1.0, green: 0x9F / 255.0, blue: 0x16 / 255.0)
        case .alarm: Color(red: 1.0, green: 0x36 / 255.0, blue: 0x26 / 255.0)
        case .none, .stale: nil
        }
    }

    var washOpacity: Double {
        switch self {
        case .caution: 0.055
        case .alarm: 0.105
        case .none, .stale: 0
        }
    }

    var edgeGlowOpacity: Double {
        switch self {
        case .caution: 0.38
        case .alarm: 0.52
        case .none, .stale: 0
        }
    }

    var badgeFill: Color {
        edgeColor ?? RideHorizonTheme.badgeDarkFill
    }

    var badgeForeground: Color {
        switch self {
        case .caution, .alarm: RideHorizonTheme.badgeWarningInk
        case .none, .stale: RideHorizonTheme.instrumentIvory
        }
    }
}

/// Propagates the active Horizon warning alert level from nested Ride views to the shell.
public struct RideHorizonAlertPreferenceKey: PreferenceKey {
    public static let defaultValue: RideHorizonVisualAlert = .none

    public static func reduce(value: inout RideHorizonVisualAlert, nextValue: () -> RideHorizonVisualAlert) {
        let next = nextValue()
        if next != .none {
            value = next
        }
    }
}

private struct HorizonHostOwnsWarningEdgeKey: EnvironmentKey {
    static let defaultValue = false
}

/// A fixed sample for rendering the production cockpit at a known point in time.
struct HorizonMotionSample: Sendable {
    let elapsed: TimeInterval
    let reduceMotion: Bool
}

private struct HorizonMotionSampleKey: EnvironmentKey {
    static let defaultValue: HorizonMotionSample? = nil
}

extension EnvironmentValues {
    public var horizonHostOwnsWarningEdge: Bool {
        get { self[HorizonHostOwnsWarningEdgeKey.self] }
        set { self[HorizonHostOwnsWarningEdgeKey.self] = newValue }
    }

    var horizonMotionSample: HorizonMotionSample? {
        get { self[HorizonMotionSampleKey.self] }
        set { self[HorizonMotionSampleKey.self] = newValue }
    }

    var horizonReduceMotion: Bool {
        horizonMotionSample?.reduceMotion ?? accessibilityReduceMotion
    }
}

/// Single full-screen ambient warning wash matching `warningLight()` in `horizon-drive.html`.
///
/// Rendered once over the entire cockpit frame (portrait, compact, or landscape) so there is
/// no double wash over the sky and no seam between the scenic header and lower panel.
struct RideHorizonWarningWashOverlay: View {
    let alert: RideHorizonVisualAlert

    var body: some View {
        if let tint = alert.washTint {
            let edgeAlpha = alert.edgeGlowOpacity
            ZStack {
                tint.opacity(alert.washOpacity)

                LinearGradient(
                    stops: [
                        .init(color: tint.opacity(edgeAlpha), location: 0),
                        .init(color: tint.opacity(0.10), location: 0.08),
                        .init(color: tint.opacity(0), location: 0.24),
                        .init(color: tint.opacity(0), location: 0.76),
                        .init(color: tint.opacity(0.10), location: 0.92),
                        .init(color: tint.opacity(edgeAlpha), location: 1),
                    ],
                    startPoint: .leading,
                    endPoint: .trailing
                )

                LinearGradient(
                    stops: [
                        .init(color: tint.opacity(edgeAlpha), location: 0),
                        .init(color: tint.opacity(0.10), location: 0.05),
                        .init(color: tint.opacity(0), location: 0.17),
                        .init(color: tint.opacity(0), location: 0.83),
                        .init(color: tint.opacity(0.10), location: 0.95),
                        .init(color: tint.opacity(edgeAlpha), location: 1),
                    ],
                    startPoint: .top,
                    endPoint: .bottom
                )
            }
            .ignoresSafeArea()
            .allowsHitTesting(false)
            .accessibilityHidden(true)
        }
    }
}

/// Non-interactive outer edge border for low-headroom (2.5pt amber) and alarm (5pt coral) states.
public struct RideHorizonWarningEdgeOverlay: View {
    let alert: RideHorizonVisualAlert

    public init(alert: RideHorizonVisualAlert) {
        self.alert = alert
    }

    public var body: some View {
        if let edgeColor = alert.edgeColor, alert.edgeWidth > 0 {
            RoundedRectangle(cornerRadius: 29, style: .continuous)
                .strokeBorder(edgeColor, lineWidth: alert.edgeWidth)
                .ignoresSafeArea()
                .allowsHitTesting(false)
                .accessibilityHidden(true)
        }
    }
}

/// Evaluates Horizon status banner and headroom accent state from projection and warning inputs.
enum RideHorizonStatusState: Equatable {
    case healthy
    case caution
    case deviceCaution(title: String)
    case alarm(title: String)
    case stale
    case unavailable

    static func resolve(
        isStale: Bool,
        warningTitle: String?,
        warningSeverity: MobileHorizonWarningSeverityDto? = nil,
        headroomPermille: Int?,
        trend: MobileHeadroomTrendDto,
        alarmThresholdPermille: UInt16
    ) -> RideHorizonStatusState {
        let title = warningTitle.flatMap { $0.isEmpty ? nil : $0 }
        let critical = title != nil && warningSeverity != .caution
        let clampedHeadroom = headroomPermille.map { UInt16(max(0, min(1_000, $0))) }
        let severity = mobileResolveHorizonMarginSeverity(
            input: MobileHorizonMarginInputDto(
                headroomPermille: clampedHeadroom,
                alarmThresholdPermille: alarmThresholdPermille,
                trend: trend,
                isStale: isStale,
                hasActiveWarning: critical
            )
        )
        if severity != .alarm && severity != .stale, let title, warningSeverity == .caution {
            return .deviceCaution(title: title)
        }
        switch severity {
        case .healthy:
            return .healthy
        case .caution:
            return .caution
        case .alarm:
            if critical, let title { return .alarm(title: title) }
            return .alarm(title: pevLocalizedText("ride.cockpit.horizon.headroom_alarm"))
        case .stale:
            return .stale
        case .unavailable:
            return .unavailable
        }
    }

    var visualAlert: RideHorizonVisualAlert {
        switch self {
        case .healthy: .none
        case .caution, .deviceCaution: .caution
        case .alarm: .alarm
        case .stale: .stale
        case .unavailable: .none
        }
    }

    var headroomColor: Color {
        switch self {
        case .healthy: RideHorizonTheme.instrumentIvory
        case .caution, .deviceCaution: Color(red: 1.0, green: 0xBD / 255.0, blue: 0x60 / 255.0)
        case .alarm: Color(red: 1.0, green: 0x76 / 255.0, blue: 0x6B / 255.0)
        case .stale, .unavailable: RideHorizonTheme.instrumentMuted
        }
    }

    var pillSpec: (text: String, fill: Color, foreground: Color, identifier: String)? {
        switch self {
        case .healthy, .unavailable:
            nil
        case .caution:
            (
                pevLocalizedText("ride.cockpit.horizon.low_headroom"),
                RideHorizonVisualAlert.caution.badgeFill,
                RideHorizonVisualAlert.caution.badgeForeground,
                "ride.cockpit.caution"
            )
        case .deviceCaution(let title):
            (
                title,
                RideHorizonVisualAlert.caution.badgeFill,
                RideHorizonVisualAlert.caution.badgeForeground,
                "ride.cockpit.warning"
            )
        case .alarm(let title):
            (
                title,
                RideHorizonVisualAlert.alarm.badgeFill,
                RideHorizonVisualAlert.alarm.badgeForeground,
                "ride.cockpit.warning"
            )
        case .stale:
            (
                pevLocalizedText("ride.cockpit.telemetry_lost"),
                RideHorizonVisualAlert.stale.badgeFill,
                RideHorizonVisualAlert.stale.badgeForeground,
                "ride.cockpit.stale"
            )
        }
    }

    var bannerSpec: (text: String, fill: Color, identifier: String)? {
        pillSpec.map { ($0.text, $0.fill, $0.identifier) }
    }
}

/// Unified rounded pill badge matching `badge()` in `horizon-drive.html` (`122..358 × 34`).
///
/// Used for warning/caution/stale status plates, `Signal restored`, and single vehicle context cues.
struct RideHorizonPillBadge: View {
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize
    @ScaledMetric(relativeTo: .body) private var scaledTextSize: CGFloat = 16

    let text: String
    let fill: Color
    let foreground: Color
    var scale: CGFloat = 1.0
    var minWidth: CGFloat = 122
    var minHeight: CGFloat = 34
    var maxWidth: CGFloat = 358
    var accessibilityIdentifier: String? = nil

    private var usesLargeTextReflow: Bool {
        HorizonPortraitLayout.usesLargeTextReflow(for: dynamicTypeSize)
    }

    var body: some View {
        let fontSize = usesLargeTextReflow ? scaledTextSize : max(12, 16 * scale)
        let horizontalPadding = usesLargeTextReflow ? 18 : (21 * scale)
        let verticalPadding: CGFloat = usesLargeTextReflow ? 6 : 0
        let content = Text(text)
            .font(.system(size: fontSize, weight: .semibold))
            .tracking(-0.3 * (usesLargeTextReflow ? 1.0 : scale))
            .foregroundStyle(foreground)
            .multilineTextAlignment(.center)
            .lineLimit(usesLargeTextReflow ? 2 : 1)
            .minimumScaleFactor(usesLargeTextReflow ? 1.0 : 0.75)
            .padding(.horizontal, horizontalPadding)
            .padding(.vertical, verticalPadding)
            .frame(minWidth: minWidth, minHeight: minHeight)
            .fixedSize(horizontal: !usesLargeTextReflow, vertical: usesLargeTextReflow)
            .background(fill, in: Capsule())
            .frame(maxWidth: maxWidth)
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(text)

        if let accessibilityIdentifier {
            content.accessibilityIdentifier(accessibilityIdentifier)
        } else {
            content
        }
    }
}

/// Summary reading formatted for the Horizon bottom row (`Trip`, `Power`, `Efficiency`, `Est. range`).
public struct RideHorizonSummaryMetric: Equatable, Sendable {
    public let label: String
    public let value: String
    public let unit: String
    public let accessibilityValue: String

    public init(label: String, value: String, unit: String, accessibilityValue: String) {
        self.label = label
        self.value = value
        self.unit = unit
        self.accessibilityValue = accessibilityValue
    }

    public static func from(reading: RideCockpitTileReading) -> RideHorizonSummaryMetric {
        RideHorizonSummaryMetric(
            label: reading.label,
            value: reading.value,
            unit: reading.isAvailable ? reading.unit : "",
            accessibilityValue: reading.accessibilityValue
        )
    }

    public static func isThermalWarning(_ warning: VescRideWarning?) -> Bool {
        guard let warning else { return false }
        let dto: MobileVescRideWarningDto =
            switch warning {
            case .none: .none
            case .lowVoltage: .lowVoltage
            case .highVoltage: .highVoltage
            case .mosfetTemperature: .mosfetTemperature
            case .motorTemperature: .motorTemperature
            case .current: .current
            case .dutyPushback: .dutyPushback
            case .speedPushback: .speedPushback
            case .temperaturePushback: .temperaturePushback
            case .wheelslip: .wheelslip
            case .sensors: .sensors
            case .lowBattery: .lowBattery
            case .error: .error
            case .bmsConnection: .bmsConnection
            case .unknown: .unknown
            }
        return mobileIsThermalRideWarning(warning: dto)
    }

    public static func rangeSlot(
        range: RideHorizonSummaryMetric,
        temperature: RideHorizonSummaryMetric,
        showEstimatedRange: Bool,
        decision: MobileHorizonRangeSlotDecisionDto
    ) -> RideHorizonSummaryMetric {
        guard showEstimatedRange else { return temperature }
        switch decision {
        case .showRange, .learningEligible, .unavailable:
            return range
        case .hideForThermalWarning:
            return temperature
        }
    }

    static func learningRangeMetric(
        decision: MobileHorizonRangeSlotDecisionDto,
        isLearning: Bool
    ) -> RideHorizonSummaryMetric? {
        guard decision == .learningEligible, isLearning else { return nil }
        let learningText = pevLocalizedText("ride.horizon.learning")
        return RideHorizonSummaryMetric(
            label: pevLocalizedText("ride.horizon.range"),
            value: learningText,
            unit: "",
            accessibilityValue: learningText
        )
    }

    public static func rangeSlot(
        range: RideHorizonSummaryMetric,
        temperature: RideHorizonSummaryMetric,
        showEstimatedRange: Bool,
        hasThermalWarning: Bool
    ) -> RideHorizonSummaryMetric {
        let decision = mobileResolveHorizonRangeSlotDecision(
            input: MobileHorizonRangeSlotInputDto(
                showEstimatedRange: showEstimatedRange,
                warning: hasThermalWarning ? .temperaturePushback : nil,
                learning: MobileHorizonRangeLearningInputDto(
                    isLive: true,
                    isStale: false,
                    operatingState: nil,
                    chargeMode: nil,
                    packCapacityWh: 1,
                    batteryReported: MobileHorizonBatteryReadingDto(percent: 100, observedAtMs: 0),
                    batteryEstimated: nil,
                    nowMs: 0
                ),
                efficiencyStatus: nil,
                estimatedRangeMeters: nil
            )
        )
        return rangeSlot(
            range: range,
            temperature: temperature,
            showEstimatedRange: showEstimatedRange,
            decision: decision
        )
    }
}

/// Manages the 2.5-second `Signal restored` pill without letting live telemetry reset its timer.
@MainActor
@Observable
final class RideHorizonRestoredBannerLifecycle {
    private(set) var isVisible = false

    @ObservationIgnored private var cancelDismissal: (@MainActor () -> Void)?
    @ObservationIgnored private var generation: UInt64 = 0
    @ObservationIgnored private let scheduleDismissal:
        @MainActor (Duration, @escaping @MainActor () -> Void) -> (@MainActor () -> Void)

    init(
        scheduleDismissal:
            @escaping @MainActor (
                Duration,
                @escaping @MainActor () -> Void
            ) -> (@MainActor () -> Void) = { duration, dismiss in
                let task = Task { @MainActor in
                    do {
                        try await Task.sleep(for: duration)
                    } catch {
                        return
                    }
                    dismiss()
                }
                return { task.cancel() }
            }
    ) {
        self.scheduleDismissal = scheduleDismissal
    }

    func update(
        from previous: MobileHorizonOperatingProjectionDto?,
        to updated: MobileHorizonOperatingProjectionDto?
    ) {
        if updated?.isMissing == true {
            hide()
            return
        }

        guard updated?.isRestoredTransition == true,
            previous?.isRestoredTransition != true
        else {
            return
        }

        generation &+= 1
        let activeGeneration = generation
        cancelDismissal?()
        isVisible = true
        cancelDismissal = scheduleDismissal(.seconds(2.5)) { [weak self] in
            guard let self, self.generation == activeGeneration else { return }
            self.cancelDismissal = nil
            self.isVisible = false
        }
    }

    func stop() {
        hide()
    }

    private func hide() {
        generation &+= 1
        cancelDismissal?()
        cancelDismissal = nil
        isVisible = false
    }
}

/// Zero-centered signed power-flow instrument matching `flowTrack()` in `horizon-drive.html`.
struct HorizonPowerFlowInstrument: View {
    @Environment(\.scenePhase) private var scenePhase
    @Environment(\.horizonMotionSample) private var motionSample
    @State private var pulseStart = Date()
    @Environment(\.horizonReduceMotion) private var reduceMotion
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize
    @ScaledMetric(relativeTo: .largeTitle) private var largeValueSize: CGFloat = 47
    @ScaledMetric(relativeTo: .title) private var largeUnitSize: CGFloat = 23
    @ScaledMetric(relativeTo: .body) private var largeLabelSize: CGFloat = 17
    @ScaledMetric(relativeTo: .body) private var largeCaptionSize: CGFloat = 14

    let projection: MobileHorizonPowerFlowDto
    let isStale: Bool
    let compact: Bool
    let labelRowHeight: CGFloat
    let valueRowHeight: CGFloat
    var portraitMetrics: HorizonPortraitLayout.PortraitMetrics? = nil

    private var activeColor: Color {
        switch projection.state {
        case .draw, .idle:
            guard let mw = projection.powerMilliwatts, mw != 0 else { return RideHorizonTheme.instrumentIvory }
            return RideHorizonTheme.instrumentPeach
        case .regen:
            guard let mw = projection.powerMilliwatts, mw != 0 else { return RideHorizonTheme.instrumentIvory }
            return RideHorizonTheme.instrumentAqua
        case .coasting, .charging, .stoppedZero, .unknownDirection, .unavailable:
            return RideHorizonTheme.instrumentIvory
        }
    }

    private var title: String {
        switch projection.state {
        case .draw: "Power →"
        case .coasting: "Coasting"
        case .regen: "← Regen"
        case .charging: "Charging"
        case .idle:
            (projection.powerMilliwatts ?? 0) == 0 ? "Stopped" : "Idle draw"
        case .stoppedZero: "Stopped"
        case .unknownDirection, .unavailable: "Power"
        }
    }

    private var formattedPower: (number: String, unit: String) {
        guard projection.state != .unavailable, let mw = projection.powerMilliwatts else {
            return ("—", "")
        }
        let display = RideUnits.horizonPowerFlowDisplay(milliwatts: mw)
        return (display.text, display.unitSymbol)
    }

    private var showsStatusCaptionInsteadOfTrack: Bool {
        projection.state == .unavailable || projection.state == .unknownDirection || projection.state == .charging
    }

    private var isFlowState: Bool {
        (projection.state == .draw || projection.state == .regen || projection.state == .idle)
            && projection.normalizedMagnitudePermille > 0
            && !isStale
    }

    private var usesLargeTextReflow: Bool {
        HorizonPortraitLayout.usesLargeTextReflow(for: dynamicTypeSize)
    }

    private var statusCaption: String {
        if projection.state == .charging {
            return "External power"
        }
        return isStale ? "Signal lost" : "Flow unavailable"
    }

    private var accessibilityPowerValue: String {
        let formatted = formattedPower
        let reading = formatted.unit.isEmpty ? formatted.number : "\(formatted.number) \(formatted.unit)"
        return showsStatusCaptionInsteadOfTrack ? "\(reading), \(statusCaption)" : reading
    }

    var body: some View {
        let formatted = formattedPower
        let scale = portraitMetrics?.lowerFontScale ?? 1.0
        let numSize: CGFloat =
            usesLargeTextReflow ? largeValueSize : (portraitMetrics != nil ? 47 * scale : (compact ? 36 : 47))
        let unitSize: CGFloat =
            usesLargeTextReflow ? largeUnitSize : (portraitMetrics != nil ? 23 * scale : (compact ? 17 : 23))
        let labelSize: CGFloat =
            usesLargeTextReflow ? largeLabelSize : (portraitMetrics != nil ? 17 * scale : (compact ? 14 : 17))
        let captionSize: CGFloat =
            usesLargeTextReflow ? largeCaptionSize : (portraitMetrics != nil ? 14 * scale : (compact ? 12 : 14))
        let numberText = Text(formatted.number)
            .font(.system(size: numSize, weight: .semibold))
            .monospacedDigit()
            .tracking(-numSize * 0.045)
        let unitText = Text(" \(formatted.unit)")
            .font(.system(size: unitSize, weight: .medium))
            .tracking(-0.2 * scale)
        let valueText: Text =
            formatted.unit.isEmpty
            ? numberText
            : Text("\(numberText)\(unitText)")

        let instrumentLayout =
            portraitMetrics.map {
                AnyLayout(
                    HorizonPowerFlowReferenceLayout(
                        metrics: $0,
                        showsStatusCaption: showsStatusCaptionInsteadOfTrack
                    )
                )
            } ?? AnyLayout(VStackLayout(alignment: .leading, spacing: compact ? 3 : 4))

        instrumentLayout {
            Text(title)
                .font(.system(size: labelSize, weight: .semibold))
                .tracking(-0.3 * scale)
                .foregroundStyle(activeColor)
                .lineLimit(usesLargeTextReflow ? 2 : 1)
                .minimumScaleFactor(usesLargeTextReflow ? 1 : 0.75)
                .fixedSize(horizontal: false, vertical: usesLargeTextReflow)
                .frame(height: portraitMetrics == nil ? labelRowHeight : nil, alignment: .leading)

            Group {
                if usesLargeTextReflow {
                    VStack(alignment: .leading, spacing: 1) {
                        Text(formatted.number)
                            .font(.system(size: numSize, weight: .semibold))
                            .monospacedDigit()
                            .tracking(-numSize * 0.045)
                            .foregroundStyle(activeColor)
                        if !formatted.unit.isEmpty {
                            Text(formatted.unit)
                                .font(.system(size: unitSize, weight: .medium))
                                .tracking(-0.2)
                                .foregroundStyle(activeColor)
                        }
                    }
                    .lineLimit(2)
                    .fixedSize(horizontal: false, vertical: true)
                } else {
                    valueText
                        .foregroundStyle(activeColor)
                        .lineLimit(1)
                        .minimumScaleFactor(0.6)
                        .contentTransition(.identity)
                }
            }
            .frame(height: portraitMetrics == nil ? valueRowHeight : nil, alignment: .bottomLeading)

            if showsStatusCaptionInsteadOfTrack {
                Text(statusCaption)
                    .font(.system(size: captionSize, weight: .medium))
                    .tracking(-0.3 * scale)
                    .foregroundStyle(RideHorizonTheme.instrumentMuted)
                    .lineLimit(usesLargeTextReflow ? 2 : 1)
                    .fixedSize(horizontal: false, vertical: usesLargeTextReflow)
                    .frame(
                        height: portraitMetrics == nil ? (usesLargeTextReflow ? ceil(captionSize * 2.4) : 18) : nil,
                        alignment: .leading
                    )
                    .padding(.top, portraitMetrics == nil ? 2 : 0)
            } else if let motionSample {
                powerFlowTrack(elapsed: motionSample.elapsed)
                    .frame(height: 18)
                    .padding(.top, portraitMetrics == nil ? 2 : 0)
            } else {
                TimelineView(
                    .animation(
                        minimumInterval: 1.0 / 30.0,
                        paused: reduceMotion || !isFlowState || scenePhase != .active
                    )
                ) { timeline in
                    powerFlowTrack(elapsed: timeline.date.timeIntervalSince(pulseStart))
                }
                .frame(height: 18)
                .padding(.top, portraitMetrics == nil ? 2 : 0)
            }
        }
        .onChange(of: isFlowState ? projection.state : nil, initial: true) { _, direction in
            if direction != nil { pulseStart = Date() }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(title)
        .accessibilityValue(accessibilityPowerValue)
    }

    private func powerFlowTrack(elapsed: TimeInterval) -> some View {
        GeometryReader { proxy in
            let width = max(0, proxy.size.width)
            let center = width / 2
            let midY = proxy.size.height / 2
            let maxHalf = max(0, center - 2)
            let fraction = min(1.0, Double(projection.normalizedMagnitudePermille) / 1_000.0)
            let amount = maxHalf * CGFloat(fraction)
            let isFlowing = isFlowState && amount > 0
            let tint =
                projection.state == .regen
                ? RideHorizonTheme.instrumentAqua
                : RideHorizonTheme.instrumentPeach
            let direction: CGFloat = projection.state == .regen ? -1 : 1
            let endX = center + direction * amount

            ZStack {
                Capsule()
                    .fill(RideHorizonTheme.instrumentBase)
                    .frame(height: 8)

                if isFlowing {
                    Capsule()
                        .fill(tint)
                        .frame(width: amount, height: 8)
                        .position(x: center + direction * amount / 2, y: midY)

                    let pulse = HorizonMotion.powerPulse(elapsed: elapsed, reduceMotion: reduceMotion)
                    let pulseWidth = amount * pulse.scale
                    Capsule()
                        .fill(RideHorizonTheme.instrumentIvory.opacity(pulse.opacity))
                        .frame(width: pulseWidth, height: 3)
                        .position(x: center + direction * pulseWidth / 2, y: midY)
                }

                Rectangle()
                    .fill(RideHorizonTheme.instrumentIvory)
                    .frame(width: 2, height: 18)
                    .position(x: center, y: midY)

                if isFlowing {
                    Circle()
                        .fill(tint.opacity(0.22))
                        .frame(width: 24, height: 24)
                        .position(x: endX, y: midY)
                    Circle()
                        .fill(RideHorizonTheme.instrumentIvory)
                        .frame(width: 10, height: 10)
                        .overlay(Circle().stroke(tint, lineWidth: 2))
                        .position(x: endX, y: midY)
                }
            }
        }
    }
}

/// Horizon headroom track (`#40394C` track, fill, and `#FF7464` vertical alarm threshold tick).
struct RideHorizonHeadroomTrack: View {
    let headroomPermille: Int?
    let alarmThresholdPermille: UInt16
    let fillColor: Color

    private static let alarmMarker = Color(red: 1.0, green: 0x74 / 255.0, blue: 0x64 / 255.0)

    var body: some View {
        GeometryReader { proxy in
            let width = proxy.size.width
            let alarmFraction = max(0.0, min(1.0, Double(alarmThresholdPermille) / 1_000.0))
            let tickX = max(1, min(width - 1, width * alarmFraction))

            ZStack(alignment: .leading) {
                Capsule()
                    .fill(RideHorizonTheme.instrumentBase)
                    .frame(height: 8)

                if let headroomPermille {
                    let fraction = max(0.0, min(1.0, Double(headroomPermille) / 1_000.0))
                    Capsule()
                        .fill(fillColor)
                        .frame(width: max(0, width * fraction), height: 8)
                }

                RoundedRectangle(cornerRadius: 1, style: .continuous)
                    .fill(Self.alarmMarker)
                    .frame(width: 2, height: 18)
                    .position(x: tickX, y: proxy.size.height / 2)
            }
        }
        .frame(height: 18)
        .accessibilityHidden(true)
    }
}

/// Horizon battery track (`#40394C` track with `#FFF6EC` ivory fill).
struct RideHorizonBatteryTrack: View {
    let batteryPercent: Int?

    var body: some View {
        GeometryReader { proxy in
            let width = proxy.size.width
            ZStack(alignment: .leading) {
                Capsule()
                    .fill(RideHorizonTheme.instrumentBase)
                    .frame(height: 8)

                if let batteryPercent {
                    let fraction = max(0.0, min(1.0, Double(max(0, min(100, batteryPercent))) / 100.0))
                    Capsule()
                        .fill(RideHorizonTheme.instrumentIvory)
                        .frame(width: max(0, width * fraction), height: 8)
                }
            }
            .frame(maxHeight: .infinity, alignment: .center)
        }
        .frame(height: 18)
        .accessibilityHidden(true)
    }
}
