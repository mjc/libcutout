import CoreLocation
import CutoutMobileFFI
import Foundation
import SwiftUI

/// Formatted rollup metrics ready for display in `RideHistoryPeriodRollupCard`.
public struct RideHistoryRollupMetrics: Equatable, Sendable {
    public let rideCountText: String
    public let totalDistanceText: String
    public let totalTimeText: String
    public let longestRideText: String
    public let peakSpeedText: String
    public let averageSpeedText: String

    public init(
        rideCountText: String,
        totalDistanceText: String,
        totalTimeText: String,
        longestRideText: String,
        peakSpeedText: String,
        averageSpeedText: String
    ) {
        self.rideCountText = rideCountText
        self.totalDistanceText = totalDistanceText
        self.totalTimeText = totalTimeText
        self.longestRideText = longestRideText
        self.peakSpeedText = peakSpeedText
        self.averageSpeedText = averageSpeedText
    }
}

/// Period rollup summary card (`7D` / `30D` / `All`) backed by Rust's `rideHistoryRollup` or
/// `mobileComputeRideHistoryRollup`.
public struct RideHistoryPeriodRollupCard: View {
    @Environment(\.rideCockpitPaletteTokens) private var environmentPalette
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.colorSchemeContrast) private var colorSchemeContrast
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize

    public let items: [MobileRideHistoryRollupInputDto]
    private let precomputedRollups: [MobileRideHistoryPeriodDto: MobileRideHistoryRollupDto]?
    @Binding public var period: MobileRideHistoryPeriodDto
    public let nowWallClockMs: UInt64
    public let speedUnit: String

    public init(
        items: [MobileRideHistoryRollupInputDto],
        period: Binding<MobileRideHistoryPeriodDto>,
        nowWallClockMs: UInt64 = UInt64(max(0, Date().timeIntervalSince1970 * 1_000)),
        speedUnit: String = RideUnits.speedUnit
    ) {
        self.items = items
        self.precomputedRollups = nil
        self._period = period
        self.nowWallClockMs = nowWallClockMs
        self.speedUnit = speedUnit
    }

    public init(
        rollups: [MobileRideHistoryPeriodDto: MobileRideHistoryRollupDto],
        period: Binding<MobileRideHistoryPeriodDto>,
        speedUnit: String = RideUnits.speedUnit
    ) {
        self.items = []
        self.precomputedRollups = rollups
        self._period = period
        self.nowWallClockMs = 0
        self.speedUnit = speedUnit
    }

    private var palette: RideCockpitPaletteTokens {
        environmentPalette
            ?? RideCockpitPaletteTokens.resolve(
                palette: .systemAdaptive,
                colorScheme: colorScheme,
                contrast: colorSchemeContrast
            )
    }

    public static func computeRollup(
        period: MobileRideHistoryPeriodDto,
        nowWallClockMs: UInt64,
        items: [MobileRideHistoryRollupInputDto]
    ) -> MobileRideHistoryRollupDto {
        mobileComputeRideHistoryRollup(
            period: period,
            nowWallClockMs: nowWallClockMs,
            items: items
        )
    }

    public static func formattedMetrics(
        for rollup: MobileRideHistoryRollupDto,
        speedUnit: String = RideUnits.speedUnit
    ) -> RideHistoryRollupMetrics {
        let placeholder = RideCockpitTelemetryFormatter.unavailablePlaceholder
        let distanceUnit = RideUnits.distanceUnit(forSpeedUnit: speedUnit)

        let totalDistanceText =
            "\(RideUnits.distanceText(millimetres: rollup.totalDistanceMm, unit: distanceUnit)) \(distanceUnit)"
        let totalTimeText = RideUnits.durationText(milliseconds: rollup.totalDurationMs)
        let longestRideText =
            rollup.longestRideMm.map {
                "\(RideUnits.distanceText(millimetres: $0, unit: distanceUnit)) \(distanceUnit)"
            } ?? placeholder
        let peakSpeedText =
            rollup.peakSpeedMmPerS.map {
                "\(RideUnits.speedText(millimetersPerSecond: $0)) \(speedUnit)"
            } ?? placeholder
        let averageSpeedText =
            rollup.averageSpeedMmPerS.map {
                "\(RideUnits.speedText(millimetersPerSecond: $0)) \(speedUnit)"
            } ?? placeholder

        return RideHistoryRollupMetrics(
            rideCountText: "\(rollup.rideCount)",
            totalDistanceText: totalDistanceText,
            totalTimeText: totalTimeText,
            longestRideText: longestRideText,
            peakSpeedText: peakSpeedText,
            averageSpeedText: averageSpeedText
        )
    }

    private var metrics: RideHistoryRollupMetrics {
        let rollup: MobileRideHistoryRollupDto
        if let precomputedRollups {
            rollup =
                precomputedRollups[period]
                ?? MobileRideHistoryRollupDto(
                    rideCount: 0,
                    totalDistanceMm: 0,
                    totalDurationMs: 0,
                    longestRideMm: nil,
                    peakSpeedMmPerS: nil,
                    averageSpeedMmPerS: nil
                )
        } else {
            rollup = Self.computeRollup(
                period: period,
                nowWallClockMs: nowWallClockMs,
                items: items
            )
        }
        return Self.formattedMetrics(for: rollup, speedUnit: speedUnit)
    }

    public var body: some View {
        let resolvedMetrics = metrics
        let columns = Array(
            repeating: GridItem(.flexible(), spacing: 8),
            count: dynamicTypeSize.isAccessibilitySize ? 2 : 3
        )

        VStack(alignment: .leading, spacing: 12) {
            Picker(pevLocalizedText("ride_analytics.rollup.period_label"), selection: $period) {
                Text(pevLocalizedText("ride_analytics.period.7d")).tag(MobileRideHistoryPeriodDto.last7Days)
                Text(pevLocalizedText("ride_analytics.period.30d")).tag(MobileRideHistoryPeriodDto.last30Days)
                Text(pevLocalizedText("ride_analytics.period.all")).tag(MobileRideHistoryPeriodDto.allTime)
            }
            .pickerStyle(.segmented)
            .accessibilityLabel(pevLocalizedText("ride_analytics.rollup.period_label"))
            .accessibilityIdentifier("ride-history.rollup-period-picker")

            LazyVGrid(columns: columns, alignment: .leading, spacing: 8) {
                metricCell(
                    label: pevLocalizedText("ride_analytics.rollup.rides"),
                    value: resolvedMetrics.rideCountText,
                    identifier: "ride-history.rollup.rides"
                )
                metricCell(
                    label: pevLocalizedText("ride_analytics.rollup.distance"),
                    value: resolvedMetrics.totalDistanceText,
                    identifier: "ride-history.rollup.distance"
                )
                metricCell(
                    label: pevLocalizedText("ride_analytics.rollup.time"),
                    value: resolvedMetrics.totalTimeText,
                    identifier: "ride-history.rollup.time"
                )
                metricCell(
                    label: pevLocalizedText("ride_analytics.rollup.longest"),
                    value: resolvedMetrics.longestRideText,
                    identifier: "ride-history.rollup.longest"
                )
                metricCell(
                    label: pevLocalizedText("ride_analytics.rollup.peak_speed"),
                    value: resolvedMetrics.peakSpeedText,
                    identifier: "ride-history.rollup.peak-speed"
                )
                metricCell(
                    label: pevLocalizedText("ride_analytics.rollup.avg_speed"),
                    value: resolvedMetrics.averageSpeedText,
                    identifier: "ride-history.rollup.avg-speed"
                )
            }
        }
        .padding(14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .fill(palette.card)
                .overlay(
                    RoundedRectangle(cornerRadius: 16, style: .continuous)
                        .stroke(palette.border, lineWidth: palette.borderWidth)
                )
        )
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("ride-history.rollup-card")
    }

    private func metricCell(label: String, value: String, identifier: String) -> some View {
        let isUnavailable = value == RideCockpitTelemetryFormatter.unavailablePlaceholder
        return VStack(alignment: .leading, spacing: 2) {
            Text(label)
                .font(.caption2.weight(.semibold))
                .foregroundStyle(palette.mutedInk)
                .lineLimit(1)
            Text(value)
                .font(.subheadline.weight(.bold).monospacedDigit())
                .foregroundStyle(isUnavailable ? palette.mutedInk : palette.ink)
                .lineLimit(1)
                .minimumScaleFactor(0.75)
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 8)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(
            RoundedRectangle(cornerRadius: 10, style: .continuous)
                .fill(palette.elevatedCard)
                .overlay(
                    RoundedRectangle(cornerRadius: 10, style: .continuous)
                        .stroke(palette.border, lineWidth: 0.75)
                )
        )
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(label)
        .accessibilityValue(isUnavailable ? pevLocalizedText("metric.availability.unavailable") : value)
        .accessibilityIdentifier(identifier)
    }
}

/// Converts stored route points and listening events into Rust timeline DTOs.
public enum RideDetailTimelineBuilder {
    private static let maxConnectedDeltaMs: UInt64 = 5_000

    public static func originWallClockMs(
        for points: [MobileRideMapPointDto],
        rideCreatedAtMs: UInt64 = 0
    ) -> UInt64 {
        if let firstPointWallMs = points.first?.wallClockUnixMs, firstPointWallMs > 0 {
            return firstPointWallMs
        }
        return rideCreatedAtMs
    }

    public static func buildTimeline(
        from points: [MobileRideMapPointDto],
        rideCreatedAtMs: UInt64 = 0
    ) -> MobileRideDetailTimelineDto {
        guard let first = points.first else {
            return mobileBuildRideDetailTimeline(samples: [])
        }
        let originWallMs = originWallClockMs(for: points, rideCreatedAtMs: rideCreatedAtMs)
        let usesWallClock = first.wallClockUnixMs > 0 && originWallMs > 0
        let firstMonotonicMs = first.monotonicMs

        var samples = [MobileRideDetailSampleInputDto]()
        samples.reserveCapacity(points.count)

        var previousPoint: MobileRideMapPointDto?
        var previousElapsedMs: UInt64 = 0

        for point in points {
            let elapsedMs: UInt64
            if usesWallClock, point.wallClockUnixMs > 0 {
                elapsedMs = point.wallClockUnixMs >= originWallMs ? point.wallClockUnixMs - originWallMs : 0
            } else {
                elapsedMs = point.monotonicMs >= firstMonotonicMs ? point.monotonicMs - firstMonotonicMs : 0
            }

            var speedMmPerS: Int32?
            if let prev = previousPoint,
                prev.segmentId == point.segmentId,
                !point.startReason.isBackgroundGap
            {
                let dtMs = elapsedMs >= previousElapsedMs ? elapsedMs - previousElapsedMs : 0
                if dtMs > 0, dtMs <= maxConnectedDeltaMs {
                    let prevLocation = CLLocation(latitude: prev.latitudeDegrees, longitude: prev.longitudeDegrees)
                    let currentLocation = CLLocation(latitude: point.latitudeDegrees, longitude: point.longitudeDegrees)
                    let meters = currentLocation.distance(from: prevLocation)
                    if meters.isFinite, meters >= 0 {
                        let mmPerS = (meters * 1_000_000.0) / Double(dtMs)
                        if mmPerS.isFinite {
                            let clamped = min(max(mmPerS.rounded(), Double(Int32.min)), Double(Int32.max))
                            speedMmPerS = Int32(clamped)
                        }
                    }
                }
            }

            let latScaled = (point.latitudeDegrees * 10_000_000.0).rounded()
            let lonScaled = (point.longitudeDegrees * 10_000_000.0).rounded()
            let latE7 =
                latScaled.isFinite
                ? Int32(min(max(latScaled, Double(Int32.min)), Double(Int32.max))) : 0
            let lonE7 =
                lonScaled.isFinite
                ? Int32(min(max(lonScaled, Double(Int32.min)), Double(Int32.max))) : 0

            samples.append(
                MobileRideDetailSampleInputDto(
                    elapsedMs: elapsedMs,
                    latitudeE7: latE7,
                    longitudeE7: lonE7,
                    speedMmPerS: speedMmPerS,
                    headroomPermille: nil,
                    batteryPercent: nil,
                    segmentId: UInt32(clamping: point.segmentId)
                )
            )
            previousPoint = point
            previousElapsedMs = elapsedMs
        }

        return mobileBuildRideDetailTimeline(samples: samples)
    }

    public static func elapsedMs(
        for event: MobileMusicRideEventDto,
        originWallClockMs: UInt64
    ) -> UInt64 {
        guard originWallClockMs > 0, event.wallClockAtMs >= originWallClockMs else { return 0 }
        return event.wallClockAtMs - originWallClockMs
    }

    public static func listeningEventInputs(
        from events: [MobileMusicRideEventDto],
        originWallClockMs: UInt64
    ) -> [MobileRideDetailListeningEventInputDto] {
        events.listeningHistoryEvents.map { event in
            MobileRideDetailListeningEventInputDto(
                elapsedMs: elapsedMs(for: event, originWallClockMs: originWallClockMs),
                trackTitle: event.timelineItemTitle,
                artist: event.artist ?? ""
            )
        }
    }
}

/// Formatted readout values for one projected `MobileRideDetailCursorDto`.
public struct RideDetailCursorReadout: Equatable, Sendable {
    public let elapsedText: String
    public let speedText: String
    public let headroomText: String
    public let batteryText: String
    public let statusBadgeText: String?
    public let isInGap: Bool

    public init(
        elapsedText: String,
        speedText: String,
        headroomText: String,
        batteryText: String,
        statusBadgeText: String?,
        isInGap: Bool
    ) {
        self.elapsedText = elapsedText
        self.speedText = speedText
        self.headroomText = headroomText
        self.batteryText = batteryText
        self.statusBadgeText = statusBadgeText
        self.isInGap = isInGap
    }
}

/// Interior gap interval where continuity broke between consecutive samples.
public struct RideDetailGapBand: Equatable, Sendable {
    public let startMs: UInt64
    public let endMs: UInt64

    public init(startMs: UInt64, endMs: UInt64) {
        self.startMs = startMs
        self.endMs = endMs
    }
}

/// Gap-preserving interactive timeline chart, accessible scrubber, and synced cursor readout bar.
public struct RideDetailSyncedTimelineView: View {
    @Environment(\.rideCockpitPaletteTokens) private var environmentPalette
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.colorSchemeContrast) private var colorSchemeContrast
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize

    public let timeline: MobileRideDetailTimelineDto
    public let listeningEvents: [MobileRideDetailListeningEventInputDto]
    @Binding public var cursorElapsedMs: UInt64
    public let speedUnit: String
    public let onCursorChange: ((MobileRideDetailCursorDto) -> Void)?

    public init(
        timeline: MobileRideDetailTimelineDto,
        listeningEvents: [MobileRideDetailListeningEventInputDto] = [],
        cursorElapsedMs: Binding<UInt64>,
        speedUnit: String = RideUnits.speedUnit,
        onCursorChange: ((MobileRideDetailCursorDto) -> Void)? = nil
    ) {
        self.timeline = timeline
        self.listeningEvents = listeningEvents
        self._cursorElapsedMs = cursorElapsedMs
        self.speedUnit = speedUnit
        self.onCursorChange = onCursorChange
    }

    private var palette: RideCockpitPaletteTokens {
        environmentPalette
            ?? RideCockpitPaletteTokens.resolve(
                palette: .systemAdaptive,
                colorScheme: colorScheme,
                contrast: colorSchemeContrast
            )
    }

    public static func projectCursor(
        timeline: MobileRideDetailTimelineDto,
        listeningEvents: [MobileRideDetailListeningEventInputDto],
        cursorElapsedMs: UInt64
    ) -> MobileRideDetailCursorDto {
        mobileProjectRideDetailCursor(
            timeline: timeline,
            listeningEvents: listeningEvents,
            cursorElapsedMs: cursorElapsedMs
        )
    }

    public static func gapBands(in timeline: MobileRideDetailTimelineDto) -> [RideDetailGapBand] {
        let points = timeline.points
        guard points.count > 1 else { return [] }
        var bands = [RideDetailGapBand]()
        for index in 1..<points.count where !points[index].connectedToPrevious {
            let start = points[index - 1].elapsedMs
            let end = points[index].elapsedMs
            if end > start {
                bands.append(RideDetailGapBand(startMs: start, endMs: end))
            }
        }
        return bands
    }

    /// Counts contiguous trace subpaths separated by `!connectedToPrevious` breaks or missing values.
    public static func speedSubpathCount(in points: [MobileRideDetailPointDto]) -> Int {
        var count = 0
        var hasPrevious = false
        for point in points {
            guard point.speedMmPerS != nil else {
                hasPrevious = false
                continue
            }
            if !point.connectedToPrevious || !hasPrevious {
                count += 1
            }
            hasPrevious = true
        }
        return count
    }

    public static func readout(
        for cursor: MobileRideDetailCursorDto,
        speedUnit: String = RideUnits.speedUnit
    ) -> RideDetailCursorReadout {
        let placeholder = RideCockpitTelemetryFormatter.unavailablePlaceholder
        let elapsedText = RideUnits.durationText(milliseconds: cursor.cursorElapsedMs)
        if cursor.inGap {
            return RideDetailCursorReadout(
                elapsedText: elapsedText,
                speedText: placeholder,
                headroomText: placeholder,
                batteryText: placeholder,
                statusBadgeText: pevLocalizedText("ride_analytics.cursor.gap"),
                isInGap: true
            )
        }
        let speedText =
            cursor.speedMmPerS.map {
                "\(RideUnits.speedText(millimetersPerSecond: $0)) \(speedUnit)"
            } ?? placeholder
        let headroomText =
            cursor.headroomPermille.map {
                "\(RideUnits.permillePercentText($0))%"
            } ?? placeholder
        let batteryText =
            cursor.batteryPercent.map {
                "\(RideUnits.percentText($0))%"
            } ?? placeholder
        return RideDetailCursorReadout(
            elapsedText: elapsedText,
            speedText: speedText,
            headroomText: headroomText,
            batteryText: batteryText,
            statusBadgeText: nil,
            isInGap: false
        )
    }

    private var cursor: MobileRideDetailCursorDto {
        Self.projectCursor(
            timeline: timeline,
            listeningEvents: listeningEvents,
            cursorElapsedMs: cursorElapsedMs
        )
    }

    private var hasSpeedTrace: Bool {
        timeline.points.contains { $0.speedMmPerS != nil }
    }

    private var hasHeadroomTrace: Bool {
        timeline.points.contains { $0.headroomPermille != nil }
    }

    private var hasBatteryTrace: Bool {
        timeline.points.contains { $0.batteryPercent != nil }
    }

    private var maxSpeedMagnitude: Double {
        let peak =
            timeline.points
            .compactMap(\.speedMmPerS)
            .map { Double($0.magnitude) }
            .max() ?? 0
        return max(1_000, peak)
    }

    public var body: some View {
        let activeCursor = cursor
        let resolvedReadout = Self.readout(for: activeCursor, speedUnit: speedUnit)

        VStack(alignment: .leading, spacing: 10) {
            headerRow(readout: resolvedReadout)

            readoutBar(readout: resolvedReadout)

            chartCanvas(cursor: activeCursor)

            scrubberSlider
        }
        .padding(14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .fill(palette.elevatedCard)
                .overlay(
                    RoundedRectangle(cornerRadius: 16, style: .continuous)
                        .stroke(palette.border, lineWidth: palette.borderWidth)
                )
        )
        .onChange(of: activeCursor) { _, updated in
            onCursorChange?(updated)
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("ride-detail.synced-timeline")
    }

    private func headerRow(readout: RideDetailCursorReadout) -> some View {
        HStack(alignment: .center, spacing: 8) {
            Text(pevLocalizedText("ride_analytics.timeline.title"))
                .font(.headline.weight(.semibold))
                .foregroundStyle(palette.ink)

            if let gapBadge = readout.statusBadgeText {
                Text(gapBadge)
                    .font(.caption2.weight(.bold))
                    .foregroundStyle(palette.warningInk)
                    .padding(.horizontal, 8)
                    .padding(.vertical, 3)
                    .background(
                        Capsule()
                            .fill(palette.warningFill)
                            .overlay(Capsule().stroke(palette.warningBorder, lineWidth: 1))
                    )
                    .accessibilityIdentifier("ride-detail.cursor-gap-badge")
            }

            Spacer(minLength: 4)

            HStack(spacing: 8) {
                if hasSpeedTrace {
                    legendChip(color: palette.accent, label: pevLocalizedText("ride_analytics.cursor.speed"))
                }
                if hasHeadroomTrace {
                    legendChip(color: palette.safe, label: pevLocalizedText("ride_analytics.cursor.headroom"))
                }
                if hasBatteryTrace {
                    legendChip(color: palette.caution, label: pevLocalizedText("ride_analytics.cursor.battery"))
                }
            }
        }
    }

    private func legendChip(color: Color, label: String) -> some View {
        HStack(spacing: 4) {
            Circle()
                .fill(color)
                .frame(width: 7, height: 7)
                .accessibilityHidden(true)
            Text(label)
                .font(.caption2.weight(.semibold))
                .foregroundStyle(palette.mutedInk)
        }
    }

    private func readoutBar(readout: RideDetailCursorReadout) -> some View {
        let columns = Array(
            repeating: GridItem(.flexible(), spacing: 6),
            count: dynamicTypeSize.isAccessibilitySize ? 2 : 4
        )
        return LazyVGrid(columns: columns, alignment: .leading, spacing: 6) {
            readoutCell(
                label: pevLocalizedText("ride_analytics.cursor.elapsed"),
                value: readout.elapsedText,
                identifier: "ride-detail.cursor-elapsed"
            )
            readoutCell(
                label: pevLocalizedText("ride_analytics.cursor.speed"),
                value: readout.isInGap ? pevLocalizedText("ride_analytics.cursor.gap") : readout.speedText,
                identifier: "ride-detail.cursor-speed"
            )
            readoutCell(
                label: pevLocalizedText("ride_analytics.cursor.headroom"),
                value: readout.headroomText,
                identifier: "ride-detail.cursor-headroom"
            )
            readoutCell(
                label: pevLocalizedText("ride_analytics.cursor.battery"),
                value: readout.batteryText,
                identifier: "ride-detail.cursor-battery"
            )
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("ride-detail.cursor-readout")
    }

    private func readoutCell(label: String, value: String, identifier: String) -> some View {
        let isPlaceholder = value == RideCockpitTelemetryFormatter.unavailablePlaceholder
        return VStack(alignment: .leading, spacing: 2) {
            Text(label)
                .font(.caption2.weight(.semibold))
                .foregroundStyle(palette.mutedInk)
                .lineLimit(1)
            Text(value)
                .font(.caption.weight(.bold).monospacedDigit())
                .foregroundStyle(isPlaceholder ? palette.mutedInk : palette.ink)
                .lineLimit(1)
                .minimumScaleFactor(0.75)
        }
        .padding(.horizontal, 8)
        .padding(.vertical, 6)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(
            RoundedRectangle(cornerRadius: 8, style: .continuous)
                .fill(palette.card)
                .overlay(
                    RoundedRectangle(cornerRadius: 8, style: .continuous)
                        .stroke(palette.border, lineWidth: 0.75)
                )
        )
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(label)
        .accessibilityValue(isPlaceholder ? pevLocalizedText("metric.availability.unavailable") : value)
        .accessibilityIdentifier(identifier)
    }

    private func chartCanvas(cursor: MobileRideDetailCursorDto) -> some View {
        let bands = Self.gapBands(in: timeline)
        let speedPeak = maxSpeedMagnitude
        let spanMs = max(1.0, Double(timeline.totalDurationMs))

        return GeometryReader { proxy in
            Canvas { context, size in
                let width = size.width
                let height = size.height
                guard width > 0, height > 0 else { return }

                let insetY: CGFloat = 8
                let plotHeight = max(1, height - insetY * 2)

                func xPos(for elapsedMs: UInt64) -> CGFloat {
                    guard timeline.totalDurationMs > 0 else { return width / 2 }
                    return width * CGFloat(max(0, min(1, Double(elapsedMs) / spanMs)))
                }

                // Shaded gap bands indicate pauses or telemetry dropouts.
                for band in bands {
                    let x0 = xPos(for: band.startMs)
                    let x1 = xPos(for: band.endMs)
                    let rect = CGRect(x: x0, y: 0, width: max(2, x1 - x0), height: height)
                    context.fill(Path(rect), with: .color(palette.mutedInk.opacity(0.16)))

                    var edge = Path()
                    edge.move(to: CGPoint(x: x0, y: 0))
                    edge.addLine(to: CGPoint(x: x0, y: height))
                    edge.move(to: CGPoint(x: x1, y: 0))
                    edge.addLine(to: CGPoint(x: x1, y: height))
                    context.stroke(
                        edge,
                        with: .color(palette.mutedInk.opacity(0.45)),
                        style: StrokeStyle(lineWidth: 1, dash: [3, 3])
                    )
                }

                // Horizontal reference grid lines.
                for fraction in [0.25, 0.5, 0.75] {
                    let y = insetY + plotHeight * CGFloat(1.0 - fraction)
                    var guide = Path()
                    guide.move(to: CGPoint(x: 0, y: y))
                    guide.addLine(to: CGPoint(x: width, y: y))
                    context.stroke(guide, with: .color(palette.border.opacity(0.45)), lineWidth: 0.75)
                }

                // Battery trace (0...100%).
                strokeGapPreservingTrace(
                    in: context,
                    points: timeline.points,
                    xPos: xPos,
                    yValue: { point in
                        point.batteryPercent.map {
                            insetY + plotHeight * CGFloat(1.0 - max(0, min(1, Double($0) / 100.0)))
                        }
                    },
                    color: palette.caution,
                    style: StrokeStyle(lineWidth: 1.5, lineCap: .round, lineJoin: .round, dash: [4, 3])
                )

                // Headroom trace (0...1000 permille).
                strokeGapPreservingTrace(
                    in: context,
                    points: timeline.points,
                    xPos: xPos,
                    yValue: { point in
                        point.headroomPermille.map {
                            insetY + plotHeight * CGFloat(1.0 - max(0, min(1, Double($0) / 1_000.0)))
                        }
                    },
                    color: palette.safe,
                    style: StrokeStyle(lineWidth: 2, lineCap: .round, lineJoin: .round)
                )

                // Speed trace (0...maxSpeedMagnitude).
                strokeGapPreservingTrace(
                    in: context,
                    points: timeline.points,
                    xPos: xPos,
                    yValue: { point in
                        point.speedMmPerS.map {
                            insetY + plotHeight * CGFloat(1.0 - max(0, min(1, Double($0.magnitude) / speedPeak)))
                        }
                    },
                    color: palette.accent,
                    style: StrokeStyle(lineWidth: 2.5, lineCap: .round, lineJoin: .round)
                )

                // Active cursor vertical line and matched sample highlight dot.
                let cursorX = xPos(for: cursor.cursorElapsedMs)
                var cursorLine = Path()
                cursorLine.move(to: CGPoint(x: cursorX, y: 0))
                cursorLine.addLine(to: CGPoint(x: cursorX, y: height))
                context.stroke(
                    cursorLine,
                    with: .color(cursor.inGap ? palette.warningBorder : palette.ink),
                    style: StrokeStyle(lineWidth: 1.75, dash: cursor.inGap ? [4, 3] : [])
                )

                if !cursor.inGap, let idx = cursor.sampleIndex.map(Int.init), timeline.points.indices.contains(idx) {
                    let matched = timeline.points[idx]
                    let dotX = xPos(for: matched.elapsedMs)
                    if let speed = matched.speedMmPerS {
                        let dotY =
                            insetY + plotHeight * CGFloat(1.0 - max(0, min(1, Double(speed.magnitude) / speedPeak)))
                        drawSampleDot(in: context, at: CGPoint(x: dotX, y: dotY), color: palette.accent)
                    } else if let headroom = matched.headroomPermille {
                        let dotY = insetY + plotHeight * CGFloat(1.0 - max(0, min(1, Double(headroom) / 1_000.0)))
                        drawSampleDot(in: context, at: CGPoint(x: dotX, y: dotY), color: palette.safe)
                    }
                }
            }
            .contentShape(Rectangle())
            .gesture(
                DragGesture(minimumDistance: 0)
                    .onChanged { value in
                        guard timeline.totalDurationMs > 0, proxy.size.width > 0 else { return }
                        let fraction = max(0, min(1, Double(value.location.x / proxy.size.width)))
                        cursorElapsedMs = UInt64((fraction * Double(timeline.totalDurationMs)).rounded())
                    }
            )
        }
        .frame(height: 112)
        .background(
            RoundedRectangle(cornerRadius: 10, style: .continuous)
                .fill(palette.card)
                .overlay(
                    RoundedRectangle(cornerRadius: 10, style: .continuous)
                        .stroke(palette.border, lineWidth: 0.75)
                )
        )
        .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
        .accessibilityHidden(true)
    }

    private func strokeGapPreservingTrace(
        in context: GraphicsContext,
        points: [MobileRideDetailPointDto],
        xPos: (UInt64) -> CGFloat,
        yValue: (MobileRideDetailPointDto) -> CGFloat?,
        color: Color,
        style: StrokeStyle
    ) {
        var path = Path()
        var hasPreviousPoint = false
        var drewAny = false

        for point in points {
            guard let y = yValue(point) else {
                hasPreviousPoint = false
                continue
            }
            let cgPoint = CGPoint(x: xPos(point.elapsedMs), y: y)
            if point.connectedToPrevious, hasPreviousPoint {
                path.addLine(to: cgPoint)
            } else {
                // Every !connectedToPrevious or gap starts a fresh subpath.
                path.move(to: cgPoint)
            }
            hasPreviousPoint = true
            drewAny = true
        }

        if drewAny {
            context.stroke(path, with: .color(color), style: style)
        }
    }

    private func drawSampleDot(in context: GraphicsContext, at center: CGPoint, color: Color) {
        let rect = CGRect(x: center.x - 4.5, y: center.y - 4.5, width: 9, height: 9)
        context.fill(Path(ellipseIn: rect), with: .color(color))
        context.stroke(Path(ellipseIn: rect), with: .color(palette.card), lineWidth: 1.5)
    }

    private var scrubberSlider: some View {
        let maxDuration = max(1.0, Double(timeline.totalDurationMs))
        let binding = Binding<Double>(
            get: { min(maxDuration, Double(cursorElapsedMs)) },
            set: { newValue in
                guard timeline.totalDurationMs > 0 else { return }
                cursorElapsedMs = UInt64(max(0, min(Double(timeline.totalDurationMs), newValue)).rounded())
            }
        )
        return Slider(value: binding, in: 0...maxDuration)
            .tint(palette.accent)
            .disabled(timeline.totalDurationMs == 0)
            .accessibilityLabel(pevLocalizedText("ride_analytics.timeline.scrubber"))
            .accessibilityValue(RideUnits.durationText(milliseconds: cursorElapsedMs))
            .accessibilityIdentifier("ride-detail.timeline-slider")
    }
}
