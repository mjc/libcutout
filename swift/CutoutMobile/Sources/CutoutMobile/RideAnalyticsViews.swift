import CoreLocation
import CutoutMobileFFI
import Foundation
import MapKit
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
        let useMetric = RideUnits.isMetricSpeedUnit(speedUnit)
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
                "\(RideUnits.speedText(millimetersPerSecond: Int64($0), useMetricUnits: useMetric)) \(speedUnit)"
            } ?? placeholder
        let averageSpeedText =
            rollup.averageSpeedMmPerS.map {
                "\(RideUnits.speedText(millimetersPerSecond: Int64($0), useMetricUnits: useMetric)) \(speedUnit)"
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
        VStack(alignment: .leading, spacing: 12) {
            Text("Last 8 weeks")
                .font(.headline.weight(.bold))
                .foregroundStyle(RideHorizonTheme.ink)

            HStack(alignment: .top, spacing: 8) {
                metricCell(
                    label: pevLocalizedText("ride_analytics.rollup.distance"),
                    value: resolvedMetrics.totalDistanceText,
                    identifier: "ride-history.rollup.distance"
                )
                metricCell(
                    label: pevLocalizedText("ride_analytics.rollup.rides"),
                    value: resolvedMetrics.rideCountText,
                    identifier: "ride-history.rollup.rides"
                )
                metricCell(
                    label: pevLocalizedText("ride_analytics.rollup.avg_speed"),
                    value: resolvedMetrics.averageSpeedText,
                    identifier: "ride-history.rollup.avg-speed"
                )
            }
        }
        .padding(.vertical, 10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(RideHorizonTheme.canvas)
        .overlay(alignment: .bottom) { RideHorizonTheme.divider.frame(height: 1) }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("ride-history.rollup-card")
    }

    private func metricCell(label: String, value: String, identifier: String) -> some View {
        let isUnavailable = value == RideCockpitTelemetryFormatter.unavailablePlaceholder
        let isDistance = label == pevLocalizedText("ride_analytics.rollup.distance")
        return VStack(alignment: .leading, spacing: 2) {
            Text(label)
                .font(.caption2.weight(.semibold))
                .foregroundStyle(
                    isDistance
                        ? RideHorizonTheme.peach : RideHorizonTheme.mutedInk
                )
                .lineLimit(1)
            Text(value)
                .font(.subheadline.weight(.bold).monospacedDigit())
                .foregroundStyle(
                    isUnavailable
                        ? RideHorizonTheme.mutedInk
                        : (isDistance
                            ? RideHorizonTheme.peach : RideHorizonTheme.ink)
                )
                .lineLimit(1)
                .minimumScaleFactor(0.75)
        }
        .padding(.top, 2)
        .frame(maxWidth: .infinity, alignment: .leading)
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

    private struct DerivedSample {
        let elapsedMs: UInt64
        let latitudeE7: Int32
        let longitudeE7: Int32
        let speedMmPerS: Int32?
        let segmentId: UInt32
    }

    private static func deriveSamples(
        from points: [MobileRideMapPointDto],
        rideCreatedAtMs: UInt64
    ) -> [DerivedSample] {
        guard let first = points.first else { return [] }
        let originWallMs = originWallClockMs(for: points, rideCreatedAtMs: rideCreatedAtMs)
        let usesWallClock = first.wallClockUnixMs > 0 && originWallMs > 0
        let firstMonotonicMs = first.monotonicMs

        var samples = [DerivedSample]()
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
                DerivedSample(
                    elapsedMs: elapsedMs,
                    latitudeE7: latE7,
                    longitudeE7: lonE7,
                    speedMmPerS: speedMmPerS,
                    segmentId: UInt32(clamping: point.segmentId)
                )
            )
            previousPoint = point
            previousElapsedMs = elapsedMs
        }

        return samples
    }

    public static func buildTimeline(
        from points: [MobileRideMapPointDto],
        rideCreatedAtMs: UInt64 = 0
    ) -> MobileRideDetailTimelineDto {
        let samples = deriveSamples(from: points, rideCreatedAtMs: rideCreatedAtMs).map {
            MobileRideDetailSampleInputDto(
                elapsedMs: $0.elapsedMs,
                latitudeE7: $0.latitudeE7,
                longitudeE7: $0.longitudeE7,
                speedMmPerS: $0.speedMmPerS,
                headroomPermille: nil,
                batteryPercent: nil,
                segmentId: $0.segmentId
            )
        }
        return mobileBuildRideDetailTimeline(samples: samples)
    }

    public static func aggregateSamples(
        from points: [MobileRideMapPointDto],
        rideCreatedAtMs: UInt64 = 0
    ) -> [MobileRideDetailAggregateSampleDto] {
        deriveSamples(from: points, rideCreatedAtMs: rideCreatedAtMs).map {
            MobileRideDetailAggregateSampleDto(
                elapsedMs: $0.elapsedMs,
                speedMmPerS: $0.speedMmPerS,
                pwmPermille: nil,
                altitudeMm: nil,
                temperatureMc: nil,
                batteryPercent: nil,
                pitchMillidegrees: nil,
                accelMilliG: nil,
                segmentId: $0.segmentId
            )
        }
    }

    public static func thumbnailInputPoints(
        from points: [MobileRideMapPointDto],
        rideCreatedAtMs: UInt64 = 0
    ) -> [MobileRouteThumbnailInputPointDto] {
        deriveSamples(from: points, rideCreatedAtMs: rideCreatedAtMs).map {
            MobileRouteThumbnailInputPointDto(
                latitudeE7: $0.latitudeE7,
                longitudeE7: $0.longitudeE7,
                speedMmPerS: $0.speedMmPerS,
                segmentId: $0.segmentId
            )
        }
    }

    public static func thumbnailInputPoints(
        from points: [MobileRideDetailPointDto]
    ) -> [MobileRouteThumbnailInputPointDto] {
        mobileHistoryThumbnailPoints(points: points)
    }

    public static func thumbnailInputPoints(
        from points: [MobileRideMapRouteDisplayPoint]
    ) -> [MobileRouteThumbnailInputPointDto] {
        points.map {
            MobileRouteThumbnailInputPointDto(
                latitudeE7: Int32(clamping: Int64(($0.latitudeDegrees * 10_000_000.0).rounded())),
                longitudeE7: Int32(clamping: Int64(($0.longitudeDegrees * 10_000_000.0).rounded())),
                speedMmPerS: nil,
                segmentId: UInt32(clamping: $0.segmentId)
            )
        }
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
    @Environment(\.scenePhase) private var scenePhase
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.rideCockpitPaletteTokens) private var environmentPalette
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.colorSchemeContrast) private var colorSchemeContrast
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize

    public let timeline: MobileRideDetailTimelineDto
    public let listeningEvents: [MobileRideDetailListeningEventInputDto]
    public let projectionHandle: MobileRideDetailTimelineHandle?
    @Binding public var cursorElapsedMs: UInt64
    @State private var replayClock: MobileRideReplayClockHandle?
    @State private var replayPlaying = false
    @State private var replayRate = MobileRideReplayRateDto.normal
    @State private var lastClockPublishedElapsedMs: UInt64?
    public let speedUnit: String
    public let onCursorChange: ((MobileRideDetailCursorDto) -> Void)?

    public init(
        timeline: MobileRideDetailTimelineDto,
        listeningEvents: [MobileRideDetailListeningEventInputDto] = [],
        projectionHandle: MobileRideDetailTimelineHandle? = nil,
        cursorElapsedMs: Binding<UInt64>,
        speedUnit: String = RideUnits.speedUnit,
        onCursorChange: ((MobileRideDetailCursorDto) -> Void)? = nil
    ) {
        self.timeline = timeline
        self.listeningEvents = listeningEvents
        self.projectionHandle = projectionHandle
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
        let bounds = mobileRideReplayBounds(
            timeline: timeline,
            listeningEvents: listeningEvents,
            requestedCursorElapsedMs: cursorElapsedMs
        )
        return mobileProjectRideDetailCursor(
            timeline: timeline,
            listeningEvents: listeningEvents,
            cursorElapsedMs: bounds.cursorElapsedMs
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
        let useMetric = RideUnits.isMetricSpeedUnit(speedUnit)
        let speedText =
            cursor.speedMmPerS.map {
                "\(RideUnits.speedText(millimetersPerSecond: Int64($0), useMetricUnits: useMetric)) \(speedUnit)"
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
        let boundedElapsedMs = replayBounds(cursorElapsedMs: cursorElapsedMs).cursorElapsedMs
        return projectionHandle?.cursorAt(elapsedMs: boundedElapsedMs)
            ?? Self.projectCursor(
                timeline: timeline, listeningEvents: listeningEvents, cursorElapsedMs: boundedElapsedMs)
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

        VStack(alignment: .leading, spacing: 8) {
            readoutBar(readout: resolvedReadout)
            replayControls
                .disabled(effectiveDurationMs == 0)
            chartCanvas(cursor: activeCursor)
            scrubberSlider
            Text("Drag to follow the ride.")
                .font(.caption)
                .foregroundStyle(RideHorizonTheme.mutedInk)
        }
        .padding(.vertical, 8)
        .frame(maxWidth: .infinity, alignment: .leading)
        .onChange(of: activeCursor) { _, updated in
            onCursorChange?(updated)
        }
        .onAppear {
            ensureReplayClock()
        }
        .onChange(of: effectiveDurationMs) { _, _ in
            pauseReplay(updateCursor: false)
            replayClock = nil
            cursorElapsedMs = replayBounds(cursorElapsedMs: cursorElapsedMs).cursorElapsedMs
            ensureReplayClock()
        }
        .onChange(of: cursorElapsedMs) { _, elapsed in
            if lastClockPublishedElapsedMs == elapsed {
                lastClockPublishedElapsedMs = nil
                return
            }
            guard let replayClock else { return }
            let now = monotonicNowMs()
            let bounded = replayBounds(cursorElapsedMs: elapsed).cursorElapsedMs
            if bounded != elapsed {
                cursorElapsedMs = bounded
                return
            }
            _ = replayClock.seek(elapsedMs: bounded, nowMs: now)
            replayPlaying = replayClock.pause(nowMs: now).playing
        }
        .onChange(of: scenePhase) { _, phase in
            if phase != .active { pauseReplay() }
        }
        .onDisappear { pauseReplay(updateCursor: false) }
        .task(id: replayPlaying) {
            guard replayPlaying else { return }
            while !Task.isCancelled {
                try? await Task.sleep(for: .milliseconds(reduceMotion ? 500 : 100))
                guard !Task.isCancelled, replayPlaying, let replayClock else { return }
                let state = replayClock.tick(nowMs: monotonicNowMs())
                lastClockPublishedElapsedMs = state.elapsedMs
                cursorElapsedMs = state.elapsedMs
                replayPlaying = state.playing
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("ride-detail.synced-timeline")
    }

    private var replayControls: some View {
        HStack(spacing: 12) {
            Button {
                ensureReplayClock()
                guard let replayClock else { return }
                let state =
                    replayPlaying
                    ? replayClock.pause(nowMs: monotonicNowMs())
                    : replayClock.play(nowMs: monotonicNowMs())
                replayPlaying = state.playing
                lastClockPublishedElapsedMs = state.elapsedMs
                cursorElapsedMs = state.elapsedMs
            } label: {
                Label(
                    pevLocalizedText(replayPlaying ? "ride_analytics.replay.pause" : "ride_analytics.replay.play"),
                    systemImage: replayPlaying ? "pause.fill" : "play.fill"
                )
                .font(.subheadline.weight(.bold))
                .foregroundStyle(RideHorizonTheme.bannerInk)
                .padding(.horizontal, 16)
                .frame(minWidth: 44, minHeight: 44)
                .background(
                    RideHorizonTheme.peach.opacity(effectiveDurationMs == 0 ? 0.45 : 1),
                    in: Capsule()
                )
                .contentShape(Capsule())
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier("ride-detail.replay.toggle")

            Menu {
                ForEach([MobileRideReplayRateDto.half, .normal, .double, .quadruple], id: \.self) { rate in
                    Button(rateTitle(rate)) {
                        ensureReplayClock()
                        guard let replayClock else { return }
                        let state = replayClock.setRate(rate: rate, nowMs: monotonicNowMs())
                        replayRate = state.rate
                        replayPlaying = state.playing
                        lastClockPublishedElapsedMs = state.elapsedMs
                        cursorElapsedMs = state.elapsedMs
                    }
                }
            } label: {
                Text(rateTitle(replayRate))
                    .font(.subheadline.weight(.semibold))
                    .monospacedDigit()
                    .foregroundStyle(RideHorizonTheme.ink)
                    .padding(.horizontal, 12)
                    .frame(minWidth: 52, minHeight: 44)
                    .background(RideHorizonTheme.secondaryButtonFill, in: Capsule())
                    .contentShape(Capsule())
            }
            .accessibilityLabel(pevLocalizedText("ride_analytics.replay.rate"))
            .accessibilityValue(rateTitle(replayRate))
            .accessibilityIdentifier("ride-detail.replay.rate")

        }
    }

    private func ensureReplayClock() {
        guard replayClock == nil else { return }
        replayClock = MobileRideReplayClockHandle(durationMs: effectiveDurationMs)
        let now = monotonicNowMs()
        _ = replayClock?.setRate(rate: replayRate, nowMs: now)
        _ = replayClock?.seek(elapsedMs: replayBounds(cursorElapsedMs: cursorElapsedMs).cursorElapsedMs, nowMs: now)
    }

    private func pauseReplay(updateCursor: Bool = true) {
        guard let replayClock else { return }
        let state = replayClock.pause(nowMs: monotonicNowMs())
        replayPlaying = false
        if updateCursor {
            lastClockPublishedElapsedMs = state.elapsedMs
            cursorElapsedMs = state.elapsedMs
        }
    }

    private func rateTitle(_ rate: MobileRideReplayRateDto) -> String {
        switch rate {
        case .half: "0.5×"
        case .normal: "1×"
        case .double: "2×"
        case .quadruple: "4×"
        }
    }

    private func monotonicNowMs() -> UInt64 {
        DispatchTime.now().uptimeNanoseconds / 1_000_000
    }

    private func headerRow(readout: RideDetailCursorReadout) -> some View {
        HStack(alignment: .center, spacing: 8) {
            Text(pevLocalizedText("ride_analytics.timeline.title"))
                .font(.headline.weight(.semibold))
                .foregroundStyle(RideHorizonTheme.ink)

            if let gapBadge = readout.statusBadgeText {
                Text(gapBadge)
                    .font(.caption2.weight(.bold))
                    .foregroundStyle(palette.warningInk)
                    .padding(.horizontal, 8)
                    .padding(.vertical, 3)
                    .background(
                        Capsule()
                            .fill(RideHorizonTheme.elevatedSurface)
                            .overlay(Capsule().stroke(RideHorizonTheme.divider, lineWidth: 1))
                    )
                    .accessibilityIdentifier("ride-detail.cursor-gap-badge")
            }

            Spacer(minLength: 4)

            HStack(spacing: 8) {
                if hasSpeedTrace {
                    legendChip(color: RideHorizonTheme.peach, label: pevLocalizedText("ride_analytics.cursor.speed"))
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
        return HStack(alignment: .firstTextBaseline) {
            Text(readout.isInGap ? pevLocalizedText("ride_analytics.cursor.gap") : readout.speedText)
                .font(.title3.weight(.bold).monospacedDigit())
                .foregroundStyle(RideHorizonTheme.ink)
                .accessibilityIdentifier("ride-detail.cursor-speed")
            Spacer(minLength: 8)
            Text(readout.elapsedText)
                .font(.subheadline.weight(.bold).monospacedDigit())
                .foregroundStyle(RideHorizonTheme.peach)
                .accessibilityIdentifier("ride-detail.cursor-elapsed")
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
                .foregroundStyle(
                    isPlaceholder
                        ? RideHorizonTheme.mutedInk
                        : (identifier == "ride-detail.cursor-elapsed" ? RideHorizonTheme.peach : RideHorizonTheme.ink)
                )
                .lineLimit(1)
                .minimumScaleFactor(0.75)
        }
        .padding(.horizontal, 8)
        .padding(.vertical, 6)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(
            RoundedRectangle(cornerRadius: 8, style: .continuous)
                .fill(RideHorizonTheme.elevatedSurface)
                .overlay(
                    RoundedRectangle(cornerRadius: 8, style: .continuous)
                        .stroke(RideHorizonTheme.divider, lineWidth: 0.75)
                )
        )
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(label)
        .accessibilityValue(isPlaceholder ? pevLocalizedText("metric.availability.unavailable") : value)
        .accessibilityIdentifier(identifier)
    }

    private var effectiveDurationMs: UInt64 {
        replayBounds(cursorElapsedMs: cursorElapsedMs).effectiveDurationMs
    }

    private func replayBounds(cursorElapsedMs: UInt64) -> MobileRideReplayBoundsDto {
        mobileRideReplayBounds(
            timeline: timeline,
            listeningEvents: listeningEvents,
            requestedCursorElapsedMs: cursorElapsedMs
        )
    }

    private func chartCanvas(cursor: MobileRideDetailCursorDto) -> some View {
        let speedPeak = maxSpeedMagnitude
        let totalDuration = effectiveDurationMs
        let spanMs = max(1.0, Double(totalDuration))

        return GeometryReader { proxy in
            Canvas { context, size in
                let width = size.width
                let height = size.height
                guard width > 0, height > 0 else { return }

                let insetY: CGFloat = 8
                let plotHeight = max(1, height - insetY * 2)

                func xPos(for elapsedMs: UInt64) -> CGFloat {
                    guard totalDuration > 0 else { return width / 2 }
                    return width * CGFloat(max(0, min(1, Double(elapsedMs) / spanMs)))
                }

                // Speed trace (0...maxSpeedMagnitude).
                drawSpeedAreaTrace(
                    in: &context, points: timeline.points, xPos: xPos,
                    yValue: { point in
                        point.speedMmPerS.map {
                            insetY + plotHeight * CGFloat(1.0 - max(0, min(1, Double($0.magnitude) / speedPeak)))
                        }
                    }, baseline: insetY + plotHeight)

                // Active cursor vertical line and matched sample highlight dot.
                let cursorX = xPos(for: cursor.cursorElapsedMs)
                var cursorLine = Path()
                cursorLine.move(to: CGPoint(x: cursorX, y: 0))
                cursorLine.addLine(to: CGPoint(x: cursorX, y: height))
                context.stroke(
                    cursorLine,
                    with: .color(.white),
                    style: StrokeStyle(lineWidth: 1.75, dash: cursor.inGap ? [4, 3] : [])
                )

            }
            .contentShape(Rectangle())
            .gesture(
                DragGesture(minimumDistance: 0)
                    .onChanged { value in
                        guard totalDuration > 0, proxy.size.width > 0 else { return }
                        let fraction = max(0, min(1, Double(value.location.x / proxy.size.width)))
                        cursorElapsedMs = UInt64((fraction * Double(totalDuration)).rounded())
                    }
            )
        }
        .frame(height: 112)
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

    private func drawSpeedAreaTrace(
        in context: inout GraphicsContext,
        points: [MobileRideDetailPointDto],
        xPos: (UInt64) -> CGFloat,
        yValue: (MobileRideDetailPointDto) -> CGFloat?,
        baseline: CGFloat
    ) {
        var segment = [CGPoint]()
        func render(_ values: [CGPoint], in context: inout GraphicsContext) {
            guard let first = values.first, let last = values.last else { return }
            var area = Path()
            area.move(to: CGPoint(x: first.x, y: baseline))
            area.addLine(to: first)
            for value in values.dropFirst() { area.addLine(to: value) }
            area.addLine(to: CGPoint(x: last.x, y: baseline))
            area.closeSubpath()
            context.fill(
                area,
                with: .linearGradient(
                    Gradient(colors: [RideHorizonTheme.peach.opacity(0.38), RideHorizonTheme.peach.opacity(0.04)]),
                    startPoint: CGPoint(x: 0, y: 0), endPoint: CGPoint(x: 0, y: baseline)
                ))
            var line = Path()
            line.move(to: first)
            for value in values.dropFirst() { line.addLine(to: value) }
            context.stroke(
                line, with: .color(RideHorizonTheme.peach),
                style: StrokeStyle(lineWidth: 2.5, lineCap: .round, lineJoin: .round))
        }
        for point in points {
            guard let y = yValue(point) else {
                render(segment, in: &context)
                segment.removeAll(keepingCapacity: true)
                continue
            }
            if !point.connectedToPrevious, !segment.isEmpty {
                render(segment, in: &context)
                segment.removeAll(keepingCapacity: true)
            }
            segment.append(CGPoint(x: xPos(point.elapsedMs), y: y))
        }
        render(segment, in: &context)
    }

    private func drawSampleDot(in context: GraphicsContext, at center: CGPoint, color: Color) {
        let rect = CGRect(x: center.x - 4.5, y: center.y - 4.5, width: 9, height: 9)
        context.fill(Path(ellipseIn: rect), with: .color(color))
        context.stroke(Path(ellipseIn: rect), with: .color(RideHorizonTheme.canvas), lineWidth: 1.5)
    }

    private var scrubberSlider: some View {
        let totalDuration = effectiveDurationMs
        let maxDuration = max(1.0, Double(totalDuration))
        let binding = Binding<Double>(
            get: { Double(replayBounds(cursorElapsedMs: cursorElapsedMs).cursorElapsedMs) },
            set: { newValue in
                guard totalDuration > 0 else { return }
                let requested = UInt64(max(0, newValue).rounded())
                cursorElapsedMs = replayBounds(cursorElapsedMs: requested).cursorElapsedMs
            }
        )
        return Slider(value: binding, in: 0...maxDuration)
            .tint(RideHorizonTheme.peach)
            .disabled(totalDuration == 0)
            .accessibilityLabel(pevLocalizedText("ride_analytics.timeline.scrubber"))
            .accessibilityValue(RideUnits.durationText(milliseconds: cursorElapsedMs))
            .accessibilityIdentifier("ride-detail.timeline-slider")
    }
}

// MARK: - Speed Intensity Styling & Map Layer Switcher

/// Shared semantic colors and labels for speed intensity tiers across thumbnails, map traces, and breakdown bars.
public enum RideSpeedIntensityStyle {
    public static func color(
        for tier: MobileRideSpeedIntensityTierDto,
        palette: RideCockpitPaletteTokens
    ) -> Color {
        switch tier {
        case .cruise: palette.safe
        case .fast: palette.caution
        case .send: palette.alert
        case .unknown: palette.mutedInk
        }
    }

    public static func label(for tier: MobileRideSpeedIntensityTierDto) -> String {
        switch tier {
        case .cruise: pevLocalizedText("ride_analytics.intensity.cruise")
        case .fast: pevLocalizedText("ride_analytics.intensity.fast")
        case .send: pevLocalizedText("ride_analytics.intensity.send")
        case .unknown: pevLocalizedText("ride_analytics.intensity.unknown")
        }
    }
}

/// Map imagery preset selectable on Ride Detail.
public enum RideMapLayerStyle: String, CaseIterable, Identifiable, Sendable {
    case standard
    case satellite
    case hybrid

    public var id: String { rawValue }

    public var title: String {
        switch self {
        case .standard: pevLocalizedText("ride_analytics.map_layer.standard")
        case .satellite: pevLocalizedText("ride_analytics.map_layer.satellite")
        case .hybrid: pevLocalizedText("ride_analytics.map_layer.hybrid")
        }
    }

    public var mapStyle: MapStyle {
        switch self {
        case .standard:
            .standard(elevation: .realistic, pointsOfInterest: .excludingAll, showsTraffic: false)
        case .satellite:
            .imagery(elevation: .realistic)
        case .hybrid:
            .hybrid(elevation: .realistic, pointsOfInterest: .excludingAll)
        }
    }
}

/// Accessible segmented pill switcher for Standard / Satellite / Hybrid map imagery.
public struct RideMapLayerSwitcher: View {
    @Environment(\.rideCockpitPaletteTokens) private var environmentPalette
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.colorSchemeContrast) private var colorSchemeContrast

    @Binding public var selection: RideMapLayerStyle

    public init(selection: Binding<RideMapLayerStyle>) {
        self._selection = selection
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
        HStack(spacing: 4) {
            ForEach(RideMapLayerStyle.allCases) { style in
                let isSelected = selection == style
                Button {
                    selection = style
                } label: {
                    Text(style.title)
                        .font(.caption.weight(isSelected ? .bold : .semibold))
                        .foregroundStyle(isSelected ? palette.accentInk : palette.ink)
                        .padding(.horizontal, 10)
                        .frame(minHeight: 36)
                        .background(
                            Capsule()
                                .fill(isSelected ? palette.accent : Color.clear)
                        )
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityAddTraits(isSelected ? .isSelected : [])
                .accessibilityIdentifier("ride-map.layer.\(style.rawValue)")
            }
        }
        .padding(4)
        .frame(minHeight: 44)
        .background(
            Capsule()
                .fill(palette.card.opacity(0.94))
                .overlay(Capsule().stroke(palette.border, lineWidth: palette.borderWidth))
        )
        .accessibilityElement(children: .contain)
        .accessibilityLabel(pevLocalizedText("ride_analytics.map_layer.label"))
        .accessibilityIdentifier("ride-map.layer-switcher")
    }
}

// MARK: - 8-Week History Chart

/// Interactive 8-week mileage bar chart backed by Rust's `mobileComputeWeeklyRideSeries`.
public struct RideHistoryWeeklyChartView: View {
    @Environment(\.rideCockpitPaletteTokens) private var environmentPalette
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.colorSchemeContrast) private var colorSchemeContrast
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize

    public let items: [MobileRideHistoryRollupInputDto]
    private let precomputedBuckets: [MobileRideHistoryWeeklyBucketDto]?
    @Binding public var selectedWeek: MobileRideHistoryWeeklyBucketDto?
    public let nowWallClockMs: UInt64
    public let speedUnit: String

    public init(
        items: [MobileRideHistoryRollupInputDto],
        selectedWeek: Binding<MobileRideHistoryWeeklyBucketDto?>,
        nowWallClockMs: UInt64 = UInt64(max(0, Date().timeIntervalSince1970 * 1_000)),
        speedUnit: String = RideUnits.speedUnit
    ) {
        self.items = items
        self.precomputedBuckets = nil
        self._selectedWeek = selectedWeek
        self.nowWallClockMs = nowWallClockMs
        self.speedUnit = speedUnit
    }

    public init(
        buckets: [MobileRideHistoryWeeklyBucketDto],
        selectedWeek: Binding<MobileRideHistoryWeeklyBucketDto?>,
        speedUnit: String = RideUnits.speedUnit
    ) {
        self.items = []
        self.precomputedBuckets = buckets
        self._selectedWeek = selectedWeek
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

    public static func computeSeries(
        nowWallClockMs: UInt64,
        items: [MobileRideHistoryRollupInputDto]
    ) -> [MobileRideHistoryWeeklyBucketDto] {
        mobileComputeWeeklyRideSeries(nowWallClockMs: nowWallClockMs, items: items)
    }

    public static func matches(
        startedAtMs: UInt64,
        in bucket: MobileRideHistoryWeeklyBucketDto
    ) -> Bool {
        if bucket.weekIndex == 7 {
            return startedAtMs >= bucket.weekStartMs && startedAtMs <= bucket.weekEndMs
        }
        return startedAtMs >= bucket.weekStartMs && startedAtMs < bucket.weekEndMs
    }

    public static func filterRides<Ride>(
        _ rides: [Ride],
        bucket: MobileRideHistoryWeeklyBucketDto?,
        startedAtMs: (Ride) -> UInt64
    ) -> [Ride] {
        guard let bucket else { return rides }
        return rides.filter { matches(startedAtMs: startedAtMs($0), in: bucket) }
    }

    public static func accessibilityLabel(
        for bucket: MobileRideHistoryWeeklyBucketDto,
        speedUnit: String = RideUnits.speedUnit
    ) -> String {
        let weekTitle = pevLocalizedText(
            "ride_analytics.weekly.selected_range",
            shortDateText(for: bucket.weekStartMs)
        )
        let countText = rideCountText(for: bucket.rideCount)
        let distanceUnit = RideUnits.distanceUnit(forSpeedUnit: speedUnit)
        let distanceText =
            "\(RideUnits.distanceText(millimetres: bucket.totalDistanceMm, unit: distanceUnit)) \(distanceUnit)"
        return pevLocalizedText("ride_analytics.weekly.bar_accessibility", weekTitle, countText, distanceText)
    }

    private static func rideCountText(for count: UInt32) -> String {
        if count == 1 {
            return pevLocalizedText("ride_analytics.weekly.ride_count.one")
        }
        return pevLocalizedText("ride_analytics.weekly.ride_count.other", Int64(count))
    }

    private static func shortDateText(for ms: UInt64) -> String {
        Date(timeIntervalSince1970: Double(ms) / 1_000)
            .formatted(.dateTime.month(.abbreviated).day())
    }

    private static func compactAxisText(for ms: UInt64) -> String {
        Date(timeIntervalSince1970: Double(ms) / 1_000)
            .formatted(.dateTime.month(.defaultDigits).day())
    }

    public var body: some View {
        let buckets = precomputedBuckets ?? Self.computeSeries(nowWallClockMs: nowWallClockMs, items: items)
        let maxDistanceMm = max(1, buckets.map(\.totalDistanceMm).max() ?? 1)
        let distanceUnit = RideUnits.distanceUnit(forSpeedUnit: speedUnit)
        let maxBarHeight: CGFloat = dynamicTypeSize.isAccessibilitySize ? 88 : 72
        let weeklyBarTrack = Color(red: 0x4E / 255.0, green: 0x3F / 255.0, blue: 0x52 / 255.0)

        HStack(alignment: .bottom, spacing: 8) {
            ForEach(buckets, id: \.weekIndex) { bucket in
                let isSelected = selectedWeek?.weekIndex == bucket.weekIndex
                let ratio = Double(bucket.totalDistanceMm) / Double(maxDistanceMm)
                let barHeight: CGFloat =
                    bucket.totalDistanceMm > 0
                    ? max(8, CGFloat(ratio) * maxBarHeight)
                    : (bucket.rideCount > 0 ? 6 : 3)
                let barColor: Color =
                    (isSelected || bucket.weekIndex == 7)
                    ? RideHorizonTheme.peach
                    : weeklyBarTrack

                Button {
                    if isSelected {
                        selectedWeek = nil
                    } else {
                        selectedWeek = bucket
                    }
                } label: {
                    VStack(spacing: 4) {
                        Spacer(minLength: 0)
                        if bucket.totalDistanceMm > 0 && (isSelected || dynamicTypeSize.isAccessibilitySize) {
                            Text(
                                RideUnits.distanceText(
                                    millimetres: bucket.totalDistanceMm,
                                    unit: distanceUnit,
                                    fractionDigits: 0
                                )
                            )
                            .font(.caption2.weight(.bold).monospacedDigit())
                            .foregroundStyle(isSelected ? palette.accent : palette.mutedInk)
                            .lineLimit(1)
                            .minimumScaleFactor(0.7)
                        }
                        RoundedRectangle(cornerRadius: 6, style: .continuous)
                            .fill(barColor)
                            .frame(height: barHeight)
                    }
                    .frame(maxWidth: .infinity, minHeight: maxBarHeight, alignment: .bottom)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(Self.accessibilityLabel(for: bucket, speedUnit: speedUnit))
                .accessibilityAddTraits(isSelected ? [.isButton, .isSelected] : .isButton)
                .accessibilityIdentifier("ride-history.weekly-bar-\(bucket.weekIndex)")
            }
        }
        .frame(height: maxBarHeight)
        .padding(.vertical, 6)
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("ride-history.weekly-chart")
    }
}

// MARK: - Personal Record Chips

/// Formatted personal record chip derived from `MobileRideHistoryPersonalRecordsDto`.
public struct RideHistoryPersonalRecordChip: Identifiable, Equatable, Sendable {
    public enum Kind: String, Sendable {
        case longest
        case fastest
        case mostClimb
    }

    public let kind: Kind
    public let title: String
    public let valueText: String
    public let rideID: String
    public let symbolName: String

    public var id: Kind { kind }

    public init(
        kind: Kind,
        title: String,
        valueText: String,
        rideID: String,
        symbolName: String
    ) {
        self.kind = kind
        self.title = title
        self.valueText = valueText
        self.rideID = rideID
        self.symbolName = symbolName
    }
}

/// Horizontal scrollable PR chips backed by `mobileComputeRidePersonalRecords`, omitting nil records.
public struct RideHistoryPersonalRecordsBar: View {
    @Environment(\.rideCockpitPaletteTokens) private var environmentPalette
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.colorSchemeContrast) private var colorSchemeContrast

    public let candidates: [MobileRideHistoryRecordCandidateDto]
    private let precomputedRecords: MobileRideHistoryPersonalRecordsDto?
    public let vehicleKindFilter: MobileVehicleKindDto?
    public let speedUnit: String
    public let onSelectRide: (String) -> Void

    public init(
        candidates: [MobileRideHistoryRecordCandidateDto],
        vehicleKindFilter: MobileVehicleKindDto? = nil,
        speedUnit: String = RideUnits.speedUnit,
        onSelectRide: @escaping (String) -> Void
    ) {
        self.candidates = candidates
        self.precomputedRecords = nil
        self.vehicleKindFilter = vehicleKindFilter
        self.speedUnit = speedUnit
        self.onSelectRide = onSelectRide
    }

    public init(
        records: MobileRideHistoryPersonalRecordsDto,
        speedUnit: String = RideUnits.speedUnit,
        onSelectRide: @escaping (String) -> Void
    ) {
        self.candidates = []
        self.precomputedRecords = records
        self.vehicleKindFilter = nil
        self.speedUnit = speedUnit
        self.onSelectRide = onSelectRide
    }

    private var palette: RideCockpitPaletteTokens {
        environmentPalette
            ?? RideCockpitPaletteTokens.resolve(
                palette: .systemAdaptive,
                colorScheme: colorScheme,
                contrast: colorSchemeContrast
            )
    }

    public static func chips(
        for records: MobileRideHistoryPersonalRecordsDto,
        speedUnit: String = RideUnits.speedUnit
    ) -> [RideHistoryPersonalRecordChip] {
        let distanceUnit = RideUnits.distanceUnit(forSpeedUnit: speedUnit)
        var result = [RideHistoryPersonalRecordChip]()
        if let rideID = records.longestRideId, let distanceMm = records.longestRideMm {
            let text =
                "\(RideUnits.distanceText(millimetres: distanceMm, unit: distanceUnit)) \(distanceUnit)"
            result.append(
                RideHistoryPersonalRecordChip(
                    kind: .longest,
                    title: pevLocalizedText("ride_analytics.pr.longest"),
                    valueText: text,
                    rideID: rideID,
                    symbolName: "point.topleft.down.curvedto.point.bottomright.up"
                )
            )
        }
        if let rideID = records.fastestRideId, let speedMmPerS = records.fastestSpeedMmPerS {
            let useMetric = RideUnits.isMetricSpeedUnit(speedUnit)
            let text =
                "\(RideUnits.speedText(millimetersPerSecond: Int64(speedMmPerS), useMetricUnits: useMetric)) \(speedUnit)"
            result.append(
                RideHistoryPersonalRecordChip(
                    kind: .fastest,
                    title: pevLocalizedText("ride_analytics.pr.fastest"),
                    valueText: text,
                    rideID: rideID,
                    symbolName: "gauge.with.needle.fill"
                )
            )
        }
        if let rideID = records.mostClimbRideId, let climbMm = records.mostClimbMm {
            let climbText = RideDetailPeakTelemetryFormatter.elevationMagnitudeText(
                millimetres: climbMm,
                distanceUnit: distanceUnit
            )
            result.append(
                RideHistoryPersonalRecordChip(
                    kind: .mostClimb,
                    title: pevLocalizedText("ride_analytics.pr.most_climb"),
                    valueText: "+\(climbText)",
                    rideID: rideID,
                    symbolName: "arrow.up.right"
                )
            )
        }
        return result
    }

    public var body: some View {
        let records =
            precomputedRecords
            ?? mobileComputeRidePersonalRecords(
                candidates: candidates,
                vehicleKindFilter: vehicleKindFilter
            )
        let activeChips = Self.chips(for: records, speedUnit: speedUnit)

        if !activeChips.isEmpty {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 8) {
                    ForEach(activeChips) { chip in
                        Button {
                            onSelectRide(chip.rideID)
                        } label: {
                            HStack(spacing: 6) {
                                Image(systemName: chip.symbolName)
                                    .font(.caption.weight(.bold))
                                    .foregroundStyle(RideHorizonTheme.peach)
                                    .accessibilityHidden(true)
                                VStack(alignment: .leading, spacing: 1) {
                                    Text(chip.title)
                                        .font(.caption2.weight(.semibold))
                                        .foregroundStyle(palette.mutedInk)
                                    Text(chip.valueText)
                                        .font(.caption.weight(.bold).monospacedDigit())
                                        .foregroundStyle(RideHorizonTheme.ink)
                                }
                            }
                            .padding(.horizontal, 10)
                            .padding(.vertical, 6)
                            .frame(minHeight: 44)
                            .background(
                                RoundedRectangle(cornerRadius: 12, style: .continuous)
                                    .fill(RideHorizonTheme.elevatedSurface)
                                    .overlay(
                                        RoundedRectangle(cornerRadius: 12, style: .continuous)
                                            .stroke(RideHorizonTheme.divider, lineWidth: 1)
                                    )
                            )
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityElement(children: .ignore)
                        .accessibilityLabel(chip.title)
                        .accessibilityValue(chip.valueText)
                        .accessibilityAddTraits(.isButton)
                        .accessibilityIdentifier("ride-history.pr.\(chip.kind.rawValue)")
                    }
                }
            }
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("ride-history.pr-bar")
        }
    }
}

// MARK: - Speed-Colored Route Thumbnail

/// Compact Canvas thumbnail rendering `mobileBuildRouteThumbnailPolyline` with intensity colors and gap breaks.
public struct RideRouteThumbnailView: View {
    @Environment(\.rideCockpitPaletteTokens) private var environmentPalette
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.colorSchemeContrast) private var colorSchemeContrast

    public let points: [MobileRouteThumbnailPointDto]
    public let lineWidth: CGFloat

    public init(points: [MobileRouteThumbnailPointDto], lineWidth: CGFloat = 2.5) {
        self.points = points
        self.lineWidth = lineWidth
    }

    private var palette: RideCockpitPaletteTokens {
        environmentPalette
            ?? RideCockpitPaletteTokens.resolve(
                palette: .systemAdaptive,
                colorScheme: colorScheme,
                contrast: colorSchemeContrast
            )
    }

    nonisolated public static func buildPolyline(
        from inputPoints: [MobileRouteThumbnailInputPointDto],
        maxPoints: UInt32 = 32
    ) -> [MobileRouteThumbnailPointDto] {
        mobileBuildRouteThumbnailPolyline(points: inputPoints, maxPoints: maxPoints)
    }

    /// Counts contiguous connected stroke runs separated by `!connectedToPrevious`.
    nonisolated public static func connectedSegmentCount(in points: [MobileRouteThumbnailPointDto]) -> Int {
        guard !points.isEmpty else { return 0 }
        var count = 0
        for (index, point) in points.enumerated() {
            if index == 0 || !point.connectedToPrevious {
                count += 1
            }
        }
        return count
    }

    public var body: some View {
        Canvas { context, size in
            guard size.width > 0, size.height > 0, !points.isEmpty else { return }

            let gridColor = Color(red: 0x39 / 255, green: 0x31 / 255, blue: 0x47 / 255).opacity(0.38)
            var grid = Path()
            for fraction in [0.25, 0.5, 0.75] {
                let x = size.width * fraction
                let y = size.height * fraction
                grid.move(to: CGPoint(x: x, y: 0))
                grid.addLine(to: CGPoint(x: x, y: size.height))
                grid.move(to: CGPoint(x: 0, y: y))
                grid.addLine(to: CGPoint(x: size.width, y: y))
            }
            context.stroke(grid, with: .color(gridColor), lineWidth: 0.5)

            func cgPoint(for point: MobileRouteThumbnailPointDto) -> CGPoint {
                CGPoint(
                    x: CGFloat(point.xPermille) / 1_000.0 * size.width,
                    y: CGFloat(point.yPermille) / 1_000.0 * size.height
                )
            }

            if points.count == 1, let only = points.first {
                let center = cgPoint(for: only)
                let rect = CGRect(x: center.x - 2.5, y: center.y - 2.5, width: 5, height: 5)
                context.fill(
                    Path(ellipseIn: rect),
                    with: .color(RideSpeedIntensityStyle.color(for: only.intensity, palette: palette))
                )
                return
            }

            var drewAnyEdge = false
            for index in 1..<points.count {
                let current = points[index]
                guard current.connectedToPrevious else { continue }
                let previous = points[index - 1]
                var segment = Path()
                segment.move(to: cgPoint(for: previous))
                segment.addLine(to: cgPoint(for: current))
                context.stroke(
                    segment,
                    with: .color(RideSpeedIntensityStyle.color(for: current.intensity, palette: palette)),
                    style: StrokeStyle(lineWidth: lineWidth, lineCap: .round, lineJoin: .round)
                )
                drewAnyEdge = true
            }

            if !drewAnyEdge, let first = points.first {
                let center = cgPoint(for: first)
                let rect = CGRect(x: center.x - 2.5, y: center.y - 2.5, width: 5, height: 5)
                context.fill(
                    Path(ellipseIn: rect),
                    with: .color(RideSpeedIntensityStyle.color(for: first.intensity, palette: palette))
                )
            }
        }
        .background(
            RoundedRectangle(cornerRadius: 8, style: .continuous)
                .fill(Color(red: 0x1C / 255, green: 0x17 / 255, blue: 0x26 / 255))
                .overlay(
                    RoundedRectangle(cornerRadius: 8, style: .continuous)
                        .stroke(palette.border, lineWidth: 0.75)
                )
        )
        .accessibilityHidden(true)
    }
}

// MARK: - Month Grouping & Section Headers

/// Calendar-month group with aggregated ride count and total distance.
public struct RideHistoryMonthSection<Item>: Identifiable {
    public let id: String
    public let title: String
    public let totalDistanceMm: UInt64
    public let totalDurationMs: UInt64
    public let rides: [Item]

    public init(
        id: String,
        title: String,
        totalDistanceMm: UInt64,
        totalDurationMs: UInt64,
        rides: [Item]
    ) {
        self.id = id
        self.title = title
        self.totalDistanceMm = totalDistanceMm
        self.totalDurationMs = totalDurationMs
        self.rides = rides
    }
}

/// Groups rides into `yyyy-MM` calendar-month sections while preserving input ordering within each month.
public enum RideHistoryMonthGrouping {
    public static func group<Item>(
        _ rides: [Item],
        calendar: Calendar = .current,
        createdAtMs: (Item) -> UInt64,
        distanceMm: (Item) -> UInt64,
        durationMs: (Item) -> UInt64
    ) -> [RideHistoryMonthSection<Item>] {
        var order = [String]()
        var titles = [String: String]()
        var itemsByKey = [String: [Item]]()
        var distancesByKey = [String: UInt64]()
        var durationsByKey = [String: UInt64]()

        for ride in rides {
            let createdMs = createdAtMs(ride)
            let key: String
            let title: String
            if createdMs > 0 {
                let date = Date(timeIntervalSince1970: Double(createdMs) / 1_000)
                let components = calendar.dateComponents([.year, .month], from: date)
                let year = components.year ?? 1970
                let month = components.month ?? 1
                key = String(format: "%04d-%02d", year, month)
                var style = Date.FormatStyle.dateTime.month(.wide).year()
                style.timeZone = calendar.timeZone
                title = date.formatted(style)
            } else {
                key = "0000-00"
                title = pevLocalizedText("ride_analytics.intensity.unknown")
            }

            if itemsByKey[key] == nil {
                order.append(key)
                titles[key] = title
            }
            itemsByKey[key, default: []].append(ride)
            distancesByKey[key, default: 0] &+= distanceMm(ride)
            durationsByKey[key, default: 0] &+= durationMs(ride)
        }

        return order.map { key in
            RideHistoryMonthSection(
                id: key,
                title: titles[key] ?? key,
                totalDistanceMm: distancesByKey[key] ?? 0,
                totalDurationMs: durationsByKey[key] ?? 0,
                rides: itemsByKey[key] ?? []
            )
        }
    }
}

/// Monthly section header displaying month title, ride count, and total distance without truncation.
public struct RideHistoryMonthSectionHeader: View {
    @Environment(\.rideCockpitPaletteTokens) private var environmentPalette
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.colorSchemeContrast) private var colorSchemeContrast

    public let title: String
    public let rideCount: Int
    public let totalDistanceMm: UInt64
    public let speedUnit: String

    public init(
        title: String,
        rideCount: Int,
        totalDistanceMm: UInt64,
        speedUnit: String = RideUnits.speedUnit
    ) {
        self.title = title
        self.rideCount = rideCount
        self.totalDistanceMm = totalDistanceMm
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

    public var body: some View {
        let distanceUnit = RideUnits.distanceUnit(forSpeedUnit: speedUnit)
        let countText =
            rideCount == 1
            ? pevLocalizedText("ride_analytics.weekly.ride_count.one")
            : pevLocalizedText("ride_analytics.weekly.ride_count.other", Int64(rideCount))
        let distanceText =
            "\(RideUnits.distanceText(millimetres: totalDistanceMm, unit: distanceUnit)) \(distanceUnit)"
        let summaryText = pevLocalizedText("ride_analytics.month.summary", countText, distanceText)

        ViewThatFits(in: .horizontal) {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Text(title)
                    .font(.subheadline.weight(.bold))
                    .foregroundStyle(RideHorizonTheme.peach)
                    .fixedSize(horizontal: false, vertical: true)
                Spacer(minLength: 4)
                Text(summaryText)
                    .font(.caption.weight(.semibold).monospacedDigit())
                    .foregroundStyle(RideHorizonTheme.mutedInk)
                    .fixedSize(horizontal: false, vertical: true)
            }
            VStack(alignment: .leading, spacing: 2) {
                Text(title)
                    .font(.subheadline.weight(.bold))
                    .foregroundStyle(RideHorizonTheme.peach)
                    .fixedSize(horizontal: false, vertical: true)
                Text(summaryText)
                    .font(.caption.weight(.semibold).monospacedDigit())
                    .foregroundStyle(RideHorizonTheme.mutedInk)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.top, 8)
        .padding(.bottom, 4)
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .background(RideHorizonTheme.elevatedSurface, in: Capsule())
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.isHeader)
    }
}

// MARK: - Ride Detail Speed-Colored Trace & Legend

/// Contiguous intensity-colored polyline slice for Ride Detail maps.
public struct RideDetailColoredSegment: Identifiable, Equatable, Sendable {
    public let id: String
    public let tier: MobileRideSpeedIntensityTierDto
    public let coordinates: [CLLocationCoordinate2D]

    public let isBackgroundGap: Bool

    public init(
        id: String, tier: MobileRideSpeedIntensityTierDto, isBackgroundGap: Bool = false,
        coordinates: [CLLocationCoordinate2D]
    ) {
        self.isBackgroundGap = isBackgroundGap
        self.id = id
        self.tier = tier
        self.coordinates = coordinates
    }

    public static func == (lhs: Self, rhs: Self) -> Bool {
        lhs.id == rhs.id
            && lhs.tier == rhs.tier
            && lhs.isBackgroundGap == rhs.isBackgroundGap
            && lhs.coordinates.count == rhs.coordinates.count
            && zip(lhs.coordinates, rhs.coordinates).allSatisfy {
                $0.latitude == $1.latitude && $0.longitude == $1.longitude
            }
    }
}

/// Classifies timeline speeds via Rust's `mobileClassifyRouteIntensityTiers` and splits into
/// gap-preserving connected segments for MapKit rendering.
public enum RideDetailRouteTraceBuilder {
    public static func segments(
        from points: [MobileRideDetailPointDto],
        backgroundGapSegmentIDs: Set<UInt32> = []
    ) -> [RideDetailColoredSegment] {
        guard points.count >= 2 else { return [] }
        let tiers = mobileClassifyRouteIntensityTiers(speedsMmPerS: points.map(\.speedMmPerS))
        guard tiers.count == points.count else { return [] }

        var result = [RideDetailColoredSegment]()
        var activeTier: MobileRideSpeedIntensityTierDto?
        var activeCoordinates = [CLLocationCoordinate2D]()
        var segmentIndex = 0

        func flush() {
            if let tier = activeTier, activeCoordinates.count >= 2 {
                result.append(
                    RideDetailColoredSegment(
                        id: "seg-\(segmentIndex)-\(tier)",
                        tier: tier,
                        coordinates: activeCoordinates
                    )
                )
                segmentIndex += 1
            }
            activeTier = nil
            activeCoordinates.removeAll(keepingCapacity: true)
        }

        for index in 1..<points.count {
            let prev = points[index - 1]
            let curr = points[index]
            if !curr.connectedToPrevious || backgroundGapSegmentIDs.contains(curr.segmentId) {
                flush()
                continue
            }
            let tier = tiers[index]
            let prevCoord = coordinate(for: prev)
            let currCoord = coordinate(for: curr)
            if activeTier != tier || activeCoordinates.isEmpty {
                flush()
                activeTier = tier
                activeCoordinates = [prevCoord, currCoord]
            } else {
                activeCoordinates.append(currCoord)
            }
        }

        flush()
        return result
    }

    /// Converts Rust-grouped, gap-preserving speed-colored route segments directly into MapKit
    /// polyline inputs without re-grouping or re-classifying in Swift.
    public static func segments(
        from rustSegments: [MobileSpeedColoredRouteSegmentDto]
    ) -> [RideDetailColoredSegment] {
        var result = [RideDetailColoredSegment]()
        result.reserveCapacity(rustSegments.count)
        for (index, segment) in rustSegments.enumerated() where segment.points.count >= 2 {
            result.append(
                RideDetailColoredSegment(
                    id: "rust-seg-\(index)-\(segment.tier)",
                    tier: segment.tier,
                    isBackgroundGap: segment.isBackgroundGap,
                    coordinates: segment.points.map {
                        CLLocationCoordinate2D(
                            latitude: $0.latitudeDegrees,
                            longitude: $0.longitudeDegrees
                        )
                    }
                )
            )
        }
        return result
    }

    /// Builds full-resolution speed-colored route segments directly from Rust-projected
    /// `MobileRideMapRouteDisplayPoint`s, preserving all segments and skipping background-gap
    /// segments so the map renders them with dashed gap styling.
    public static func segments(
        from points: [MobileRideMapRouteDisplayPoint],
        segments segmentMetadata: [MobileRideMapSegmentDisplayMetadata]
    ) -> [RideDetailColoredSegment] {
        guard points.count >= 2 else { return [] }
        let backgroundGapSegmentIDs = Set(
            segmentMetadata.compactMap { $0.startReason.isBackgroundGap ? $0.segmentId : nil }
        )

        var result = [RideDetailColoredSegment]()
        var activeTier: MobileRideSpeedIntensityTierDto?
        var activeCoordinates = [CLLocationCoordinate2D]()
        var segmentIndex = 0

        func flush() {
            if let tier = activeTier, activeCoordinates.count >= 2 {
                result.append(
                    RideDetailColoredSegment(
                        id: "proj-seg-\(segmentIndex)-\(tier)",
                        tier: tier,
                        coordinates: activeCoordinates
                    )
                )
                segmentIndex += 1
            }
            activeTier = nil
            activeCoordinates.removeAll(keepingCapacity: true)
        }

        for index in 1..<points.count {
            let prev = points[index - 1]
            let curr = points[index]
            if !curr.connectedToPrevious
                || prev.segmentId != curr.segmentId
                || backgroundGapSegmentIDs.contains(curr.segmentId)
            {
                flush()
                continue
            }
            let tier = curr.speedIntensity
            let prevCoord = CLLocationCoordinate2D(latitude: prev.latitudeDegrees, longitude: prev.longitudeDegrees)
            let currCoord = CLLocationCoordinate2D(latitude: curr.latitudeDegrees, longitude: curr.longitudeDegrees)
            if activeTier != tier || activeCoordinates.isEmpty {
                flush()
                activeTier = tier
                activeCoordinates = [prevCoord, currCoord]
            } else {
                activeCoordinates.append(currCoord)
            }
        }

        flush()
        return result
    }

    private static func coordinate(for point: MobileRideDetailPointDto) -> CLLocationCoordinate2D {
        CLLocationCoordinate2D(
            latitude: Double(point.latitudeE7) / 10_000_000.0,
            longitude: Double(point.longitudeE7) / 10_000_000.0
        )
    }
}

/// Crisp floating legend pill showing Cruise / Fast / Send colors over the Ride Detail map.
public struct RideSpeedIntensityLegendPill: View {
    @Environment(\.rideCockpitPaletteTokens) private var environmentPalette
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.colorSchemeContrast) private var colorSchemeContrast

    public init() {}

    private var palette: RideCockpitPaletteTokens {
        environmentPalette
            ?? RideCockpitPaletteTokens.resolve(
                palette: .systemAdaptive,
                colorScheme: colorScheme,
                contrast: colorSchemeContrast
            )
    }

    public var body: some View {
        HStack(spacing: 10) {
            ForEach(
                [MobileRideSpeedIntensityTierDto.cruise, .fast, .send],
                id: \.self
            ) { tier in
                HStack(spacing: 4) {
                    Circle()
                        .fill(RideSpeedIntensityStyle.color(for: tier, palette: palette))
                        .frame(width: 8, height: 8)
                        .accessibilityHidden(true)
                    Text(RideSpeedIntensityStyle.label(for: tier))
                        .font(.caption2.weight(.bold))
                        .foregroundStyle(palette.ink)
                }
            }
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 6)
        .background(
            Capsule()
                .fill(palette.card.opacity(0.94))
                .overlay(Capsule().stroke(palette.border, lineWidth: palette.borderWidth))
        )
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("ride-map.intensity-legend")
    }
}

// MARK: - Ride Detail Intensity Bar & Peak Telemetry Grid

/// One cell in the hairline-divided Ride Detail peak telemetry grid.
public struct RideDetailPeakTelemetryCell: Identifiable, Equatable, Sendable {
    public let id: String
    public let label: String
    public let value: String
    public let isAvailable: Bool

    public init(id: String, label: String, value: String, isAvailable: Bool) {
        self.id = id
        self.label = label
        self.value = value
        self.isAvailable = isAvailable
    }
}

/// Truthful formatting of `MobileRideDetailTelemetryAggregatesDto` without inventing missing sensors.
public enum RideDetailPeakTelemetryFormatter {
    public static func elevationMagnitudeText(
        millimetres: UInt64,
        distanceUnit: String
    ) -> String {
        let useMetric = distanceUnit != RideUnits.distanceUnitImperial
        let display = RideUnits.elevationDisplay(millimetres: millimetres, useMetricUnits: useMetric)
        return "\(display.text) \(display.unitSymbol)"
    }

    public static func cells(
        for aggregates: MobileRideDetailTelemetryAggregatesDto,
        speedUnit: String = RideUnits.speedUnit
    ) -> [RideDetailPeakTelemetryCell] {
        let placeholder = RideCockpitTelemetryFormatter.unavailablePlaceholder
        let useMetric = RideUnits.isMetricSpeedUnit(speedUnit)
        let distanceUnit = RideUnits.distanceUnit(forSpeedUnit: speedUnit)

        let maxSpeedText = aggregates.maxSpeedMmPerS.map {
            "\(RideUnits.speedText(millimetersPerSecond: Int64($0), useMetricUnits: useMetric)) \(speedUnit)"
        }
        let avgSpeedText = aggregates.averageSpeedMmPerS.map {
            "\(RideUnits.speedText(millimetersPerSecond: Int64($0), useMetricUnits: useMetric)) \(speedUnit)"
        }

        let peakPwmText: String? = aggregates.maxPwmPermille.map { pwm in
            let pwmPct = "\(RideUnits.permillePercentText(pwm))%"
            if let heldMs = aggregates.peakPwmHeldMs, heldMs > 0 {
                return pevLocalizedText(
                    "ride_analytics.peaks.peak_pwm_held",
                    pwmPct,
                    RideUnits.durationText(milliseconds: heldMs)
                )
            }
            return pwmPct
        }

        let elevationText: String? = {
            guard aggregates.elevationGainMm != nil || aggregates.elevationLossMm != nil else { return nil }
            let gain = elevationMagnitudeText(millimetres: aggregates.elevationGainMm ?? 0, distanceUnit: distanceUnit)
            let loss = elevationMagnitudeText(millimetres: aggregates.elevationLossMm ?? 0, distanceUnit: distanceUnit)
            return "+\(gain) / -\(loss)"
        }()

        var result: [RideDetailPeakTelemetryCell] = [
            RideDetailPeakTelemetryCell(
                id: "max_speed",
                label: pevLocalizedText("ride_analytics.peaks.max_speed"),
                value: maxSpeedText ?? placeholder,
                isAvailable: maxSpeedText != nil
            ),
            RideDetailPeakTelemetryCell(
                id: "avg_speed",
                label: pevLocalizedText("ride_analytics.peaks.avg_speed"),
                value: avgSpeedText ?? placeholder,
                isAvailable: avgSpeedText != nil
            ),
            RideDetailPeakTelemetryCell(
                id: "peak_pwm",
                label: pevLocalizedText("ride_analytics.peaks.peak_pwm"),
                value: peakPwmText ?? placeholder,
                isAvailable: peakPwmText != nil
            ),
            RideDetailPeakTelemetryCell(
                id: "elevation",
                label: pevLocalizedText("ride_analytics.peaks.elevation"),
                value: elevationText ?? placeholder,
                isAvailable: elevationText != nil
            ),
        ]

        if let maxTempMc = aggregates.maxTemperatureMc {
            result.append(
                RideDetailPeakTelemetryCell(
                    id: "max_temp",
                    label: pevLocalizedText("ride_analytics.peaks.max_temp"),
                    value:
                        "\(RideUnits.temperatureText(millicelsius: maxTempMc, fractionDigits: 0)) \(RideUnits.temperatureUnit)",
                    isAvailable: true
                )
            )
        }

        if aggregates.batteryStartPercent != nil || aggregates.batteryEndPercent != nil {
            let startText = aggregates.batteryStartPercent.map { "\(RideUnits.percentText($0))%" } ?? placeholder
            let endText = aggregates.batteryEndPercent.map { "\(RideUnits.percentText($0))%" } ?? placeholder
            let batteryValue =
                aggregates.batteryUsedPercent.map { used in
                    "\(startText) → \(endText) (-\(RideUnits.percentText(used))%)"
                } ?? "\(startText) → \(endText)"
            result.append(
                RideDetailPeakTelemetryCell(
                    id: "battery",
                    label: pevLocalizedText("ride_analytics.peaks.battery"),
                    value: batteryValue,
                    isAvailable: true
                )
            )
        }

        if let maxPitch = aggregates.maxPitchMillidegrees {
            result.append(
                RideDetailPeakTelemetryCell(
                    id: "max_pitch",
                    label: pevLocalizedText("ride_analytics.peaks.max_pitch"),
                    value: "\(RideUnits.angleText(millidegrees: maxPitch, fractionDigits: 1))\(RideUnits.angleUnit)",
                    isAvailable: true
                )
            )
        }

        if let maxAccelMilliG = aggregates.maxAccelMilliG {
            let accelDisplay = RideUnits.accelGDisplay(milliG: maxAccelMilliG)
            result.append(
                RideDetailPeakTelemetryCell(
                    id: "max_accel",
                    label: pevLocalizedText("ride_analytics.peaks.max_accel"),
                    value: "\(accelDisplay.text) \(accelDisplay.unitSymbol)",
                    isAvailable: true
                )
            )
        }

        return result
    }
}

/// Proportional Cruise / Fast / Send speed intensity bar backed by Rust's aggregate permille shares.
public struct RideSpeedIntensityBar: View {
    @Environment(\.rideCockpitPaletteTokens) private var environmentPalette
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.colorSchemeContrast) private var colorSchemeContrast

    public let cruiseSharePermille: UInt16
    public let fastSharePermille: UInt16
    public let sendSharePermille: UInt16
    public let unknownSharePermille: UInt16

    public init(
        cruiseSharePermille: UInt16,
        fastSharePermille: UInt16,
        sendSharePermille: UInt16,
        unknownSharePermille: UInt16 = 0
    ) {
        self.cruiseSharePermille = cruiseSharePermille
        self.fastSharePermille = fastSharePermille
        self.sendSharePermille = sendSharePermille
        self.unknownSharePermille = unknownSharePermille
    }

    private var palette: RideCockpitPaletteTokens {
        environmentPalette
            ?? RideCockpitPaletteTokens.resolve(
                palette: .systemAdaptive,
                colorScheme: colorScheme,
                contrast: colorSchemeContrast
            )
    }

    private var knownTotalPermille: Int {
        Int(cruiseSharePermille) + Int(fastSharePermille) + Int(sendSharePermille)
    }

    private var totalPermille: Int {
        knownTotalPermille + Int(unknownSharePermille)
    }

    public var body: some View {
        if knownTotalPermille > 0 {
            let denominator = Double(max(1, totalPermille))
            let segments: [(tier: MobileRideSpeedIntensityTierDto, permille: UInt16)] = [
                (.cruise, cruiseSharePermille),
                (.fast, fastSharePermille),
                (.send, sendSharePermille),
                (.unknown, unknownSharePermille),
            ]
            .filter { $0.permille > 0 }

            VStack(alignment: .leading, spacing: 6) {
                Text(pevLocalizedText("ride_analytics.intensity.title"))
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(palette.mutedInk)

                GeometryReader { proxy in
                    HStack(spacing: 2) {
                        ForEach(segments, id: \.tier) { segment in
                            let fraction = Double(segment.permille) / denominator
                            RoundedRectangle(cornerRadius: 3, style: .continuous)
                                .fill(RideSpeedIntensityStyle.color(for: segment.tier, palette: palette))
                                .frame(width: max(3, proxy.size.width * fraction))
                        }
                    }
                }
                .frame(height: 8)
                .clipShape(Capsule())
                .accessibilityHidden(true)

                HStack(spacing: 12) {
                    ForEach(
                        [
                            (MobileRideSpeedIntensityTierDto.cruise, cruiseSharePermille),
                            (.fast, fastSharePermille),
                            (.send, sendSharePermille),
                        ],
                        id: \.0
                    ) { tier, permille in
                        HStack(spacing: 4) {
                            Circle()
                                .fill(RideSpeedIntensityStyle.color(for: tier, palette: palette))
                                .frame(width: 7, height: 7)
                                .accessibilityHidden(true)
                            Text(
                                "\(RideSpeedIntensityStyle.label(for: tier)) \(RideUnits.permillePercentText(permille))%"
                            )
                            .font(.caption2.weight(.semibold).monospacedDigit())
                            .foregroundStyle(palette.mutedInk)
                        }
                    }
                }
            }
            .accessibilityElement(children: .combine)
            .accessibilityIdentifier("ride-detail.intensity-bar")
        }
    }
}

/// Hairline-divided peak telemetry grid and intensity overview backed by `mobileComputeRideDetailAggregates`.
public struct RideDetailPeakTelemetrySection: View {
    @Environment(\.rideCockpitPaletteTokens) private var environmentPalette
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.colorSchemeContrast) private var colorSchemeContrast
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize

    public let aggregates: MobileRideDetailTelemetryAggregatesDto
    public let speedUnit: String

    public init(
        aggregates: MobileRideDetailTelemetryAggregatesDto,
        speedUnit: String = RideUnits.speedUnit
    ) {
        self.aggregates = aggregates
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

    public var body: some View {
        let cells = RideDetailPeakTelemetryFormatter.cells(for: aggregates, speedUnit: speedUnit)
        let columnsCount = dynamicTypeSize.isAccessibilitySize ? 1 : 2
        let rows = stride(from: 0, to: cells.count, by: columnsCount).map { start in
            Array(cells[start..<min(start + columnsCount, cells.count)])
        }

        VStack(alignment: .leading, spacing: 12) {
            Text(pevLocalizedText("ride_analytics.peaks.title"))
                .font(.headline.weight(.semibold))
                .foregroundStyle(palette.ink)

            RideSpeedIntensityBar(
                cruiseSharePermille: aggregates.cruiseSharePermille,
                fastSharePermille: aggregates.fastSharePermille,
                sendSharePermille: aggregates.sendSharePermille,
                unknownSharePermille: aggregates.unknownSharePermille
            )

            VStack(spacing: 0) {
                ForEach(Array(rows.enumerated()), id: \.offset) { rowIndex, rowCells in
                    if rowIndex > 0 {
                        Rectangle()
                            .fill(palette.border)
                            .frame(height: 1)
                            .accessibilityHidden(true)
                    }
                    HStack(spacing: 0) {
                        ForEach(Array(rowCells.enumerated()), id: \.element.id) { colIndex, cell in
                            if colIndex > 0 {
                                Rectangle()
                                    .fill(palette.border)
                                    .frame(width: 1)
                                    .accessibilityHidden(true)
                            }
                            VStack(alignment: .leading, spacing: 2) {
                                Text(cell.label)
                                    .font(.caption2.weight(.semibold))
                                    .foregroundStyle(palette.mutedInk)
                                    .fixedSize(horizontal: false, vertical: true)
                                Text(cell.value)
                                    .font(.subheadline.weight(.bold).monospacedDigit())
                                    .foregroundStyle(cell.isAvailable ? palette.ink : palette.mutedInk)
                                    .fixedSize(horizontal: false, vertical: true)
                            }
                            .padding(.horizontal, 12)
                            .padding(.vertical, 10)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .accessibilityElement(children: .ignore)
                            .accessibilityLabel(cell.label)
                            .accessibilityValue(
                                cell.isAvailable
                                    ? cell.value
                                    : pevLocalizedText("metric.availability.unavailable")
                            )
                            .accessibilityIdentifier("ride-detail.peak.\(cell.id)")
                        }
                        if rowCells.count < columnsCount {
                            Spacer(minLength: 0)
                                .frame(maxWidth: .infinity)
                        }
                    }
                }
            }
            .background(
                RoundedRectangle(cornerRadius: 12, style: .continuous)
                    .fill(palette.card)
                    .overlay(
                        RoundedRectangle(cornerRadius: 12, style: .continuous)
                            .stroke(palette.border, lineWidth: palette.borderWidth)
                    )
            )
            .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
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
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("ride-detail.peak-telemetry")
    }
}

public struct RideDetailMeasurementCell: Equatable, Identifiable, Sendable {
    public let id: String
    public let label: String
    public let value: String
    public let detail: String?
    public let isAvailable: Bool
    public let isSpikeWarning: Bool

    public init(
        id: String,
        label: String,
        value: String,
        detail: String? = nil,
        isAvailable: Bool,
        isSpikeWarning: Bool = false
    ) {
        self.id = id
        self.label = label
        self.value = value
        self.detail = detail
        self.isAvailable = isAvailable
        self.isSpikeWarning = isSpikeWarning
    }
}

public struct RideDetailRechargeStopItem: Equatable, Identifiable, Sendable {
    public let id: Int
    public let windowText: String
    public let energyText: String
    public let isAvailable: Bool

    public init(id: Int, windowText: String, energyText: String, isAvailable: Bool) {
        self.id = id
        self.windowText = windowText
        self.energyText = energyText
        self.isAvailable = isAvailable
    }
}

public struct RideDetailMeasurementPresentation: Equatable, Sendable {
    public let energyCells: [RideDetailMeasurementCell]
    public let peakCells: [RideDetailMeasurementCell]
    public let qualityNote: String
    public let rechargeStops: [RideDetailRechargeStopItem]
    public let hasAnyMeasuredData: Bool
}

/// Truthful formatting for separated ride energy totals, recharge stops, sustained duty,
/// and verified vs. raw peak speed. Never fabricates zero when electrical data is unavailable.
public enum RideDetailMeasurementsFormatter {
    public static func wattHoursText(
        microwattHours: UInt64,
        locale: Locale = .current
    ) -> String {
        let display = RideUnits.energyWhDisplay(microwattHours: microwattHours)
        let text = RideUnits.formattedTelemetryValue(display, locale: locale)
        return "\(text) \(display.unitSymbol)"
    }

    public static func signedWattHoursText(
        microwattHours: Int64,
        locale: Locale = .current
    ) -> String {
        let display = RideUnits.signedEnergyWhDisplay(microwattHours: microwattHours)
        let text = RideUnits.formattedTelemetryValue(display, locale: locale, includePlusSign: true)
        return "\(text) \(display.unitSymbol)"
    }

    public static func excludedIntervalsCount(for measurements: MobileRideMeasurementsDto?) -> UInt64 {
        guard let measurements else { return 0 }
        return mobileRideMeasurementsExcludedCount(gaps: measurements.excludedIntervals)
    }

    public static func qualityNote(for measurements: MobileRideMeasurementsDto?) -> String {
        guard let measurements else {
            return pevLocalizedText("ride_analytics.measurements.quality_unavailable")
        }
        switch mobileClassifyRideMeasurementQuality(report: measurements) {
        case .clean(let qualifiedIntervals):
            return pevLocalizedText(
                "ride_analytics.measurements.quality_clean",
                Int64(clamping: qualifiedIntervals)
            )
        case .mixed(let qualifiedIntervals, let excludedIntervals):
            return pevLocalizedText(
                "ride_analytics.measurements.quality_mixed",
                Int64(clamping: qualifiedIntervals),
                Int64(clamping: excludedIntervals)
            )
        case .noQualified(let excludedIntervals):
            return pevLocalizedText(
                "ride_analytics.measurements.quality_no_qualified",
                Int64(clamping: excludedIntervals)
            )
        case .unavailable:
            return pevLocalizedText("ride_analytics.measurements.quality_unavailable")
        }
    }

    public static func present(
        measurements: MobileRideMeasurementsDto?,
        speedUnit: String = RideUnits.speedUnit,
        locale: Locale = .current
    ) -> RideDetailMeasurementPresentation {
        let placeholder = RideCockpitTelemetryFormatter.unavailablePlaceholder
        let useMetric = RideUnits.isMetricSpeedUnit(speedUnit)
        let effectiveSpeedUnit = RideUnits.speedUnit(useMetricUnits: useMetric)

        let energy = measurements?.energy
        let energyCells: [RideDetailMeasurementCell] = [
            RideDetailMeasurementCell(
                id: "used",
                label: pevLocalizedText("ride_analytics.measurements.used"),
                value: energy.map { wattHoursText(microwattHours: $0.usedUwh, locale: locale) } ?? placeholder,
                isAvailable: energy != nil
            ),
            RideDetailMeasurementCell(
                id: "regenerated",
                label: pevLocalizedText("ride_analytics.measurements.regen"),
                value: energy.map { wattHoursText(microwattHours: $0.regeneratedUwh, locale: locale) } ?? placeholder,
                isAvailable: energy != nil
            ),
            RideDetailMeasurementCell(
                id: "recharged",
                label: pevLocalizedText("ride_analytics.measurements.recharged"),
                value: energy.map { wattHoursText(microwattHours: $0.rechargedUwh, locale: locale) } ?? placeholder,
                isAvailable: energy != nil
            ),
            RideDetailMeasurementCell(
                id: "net_change",
                label: pevLocalizedText("ride_analytics.measurements.net_change"),
                value: energy.map { signedWattHoursText(microwattHours: $0.netChangeUwh, locale: locale) }
                    ?? placeholder,
                isAvailable: energy != nil
            ),
        ]

        let rawEvidenceDetail: String? = measurements.flatMap { data in
            guard let raw = data.rawSpeedMmPerS else { return nil }
            let timestamp = "@ \(RideUnits.durationText(milliseconds: raw.atMs))"
            switch data.rawSpeedEvidence {
            case .gpsCorroborated:
                return "\(timestamp) · \(pevLocalizedText("ride_analytics.measurements.evidence.corroborated"))"
            case .wheelSpin:
                return "\(timestamp) · \(pevLocalizedText("ride_analytics.measurements.evidence.wheel_spin"))"
            case .gpsDisagreement:
                return "\(timestamp) · \(pevLocalizedText("ride_analytics.measurements.evidence.disagreement"))"
            case .gpsMissing:
                return "\(timestamp) · \(pevLocalizedText("ride_analytics.measurements.evidence.gps_missing"))"
            case .noSpeed:
                return timestamp
            }
        }

        var peakCells: [RideDetailMeasurementCell] = [
            RideDetailMeasurementCell(
                id: "phase_peak",
                label: pevLocalizedText("ride_analytics.measurements.phase_peak"),
                value: measurements?.phaseCurrentPeakMa.map {
                    "\(RideUnits.currentText(milliamps: $0.value, fractionDigits: 1)) \(RideUnits.currentUnit)"
                } ?? placeholder,
                detail: measurements?.phaseCurrentPeakMa.map { "@ \(RideUnits.durationText(milliseconds: $0.atMs))" },
                isAvailable: measurements?.phaseCurrentPeakMa != nil
            ),
            RideDetailMeasurementCell(
                id: "pwm_peak",
                label: pevLocalizedText("ride_analytics.measurements.pwm_peak"),
                value: measurements?.instantaneousPwmPermille.map {
                    "\(RideUnits.permillePercentText($0.value))%"
                } ?? placeholder,
                detail: measurements?.instantaneousPwmPermille.map {
                    "@ \(RideUnits.durationText(milliseconds: $0.atMs))"
                },
                isAvailable: measurements?.instantaneousPwmPermille != nil
            ),
            RideDetailMeasurementCell(
                id: "sustained_duty",
                label: pevLocalizedText("ride_analytics.measurements.sustained_duty"),
                value: measurements?.sustainedDuty.map {
                    "\(RideUnits.permillePercentText($0.averagePwmPermille))%"
                } ?? placeholder,
                detail: measurements?.sustainedDuty.map {
                    "\(RideUnits.durationText(milliseconds: $0.startMs))–\(RideUnits.durationText(milliseconds: $0.endMs))"
                },
                isAvailable: measurements?.sustainedDuty != nil
            ),
            RideDetailMeasurementCell(
                id: "verified_speed",
                label: pevLocalizedText("ride_analytics.measurements.verified_speed"),
                value: measurements?.corroboratedSpeedMmPerS.map {
                    "\(RideUnits.speedText(millimetersPerSecond: Int64($0.value), useMetricUnits: useMetric)) \(effectiveSpeedUnit)"
                } ?? placeholder,
                detail: measurements?.corroboratedSpeedMmPerS.map {
                    "@ \(RideUnits.durationText(milliseconds: $0.atMs))"
                },
                isAvailable: measurements?.corroboratedSpeedMmPerS != nil
            ),
        ]

        if let measurements, let rawSpeed = measurements.rawSpeedMmPerS {
            let isSpikeWarning = mobileSpeedEvidenceIsSpikeWarning(evidence: measurements.rawSpeedEvidence)
            peakCells.append(
                RideDetailMeasurementCell(
                    id: "raw_speed",
                    label: pevLocalizedText("ride_analytics.measurements.raw_speed"),
                    value:
                        "\(RideUnits.speedText(millimetersPerSecond: Int64(rawSpeed.value), useMetricUnits: useMetric)) \(effectiveSpeedUnit)",
                    detail: rawEvidenceDetail,
                    isAvailable: true,
                    isSpikeWarning: isSpikeWarning
                )
            )
        }

        let qualityNote = qualityNote(for: measurements)

        let rechargeStops: [RideDetailRechargeStopItem] = (measurements?.rechargeStops ?? []).enumerated().map {
            index, stop in
            let energyText: String
            if let uwh = stop.rechargedUwh {
                if let signedUwh = Int64(exactly: uwh) {
                    energyText = signedWattHoursText(microwattHours: signedUwh, locale: locale)
                } else {
                    energyText = "+\(wattHoursText(microwattHours: uwh, locale: locale))"
                }
            } else {
                energyText = placeholder
            }
            return RideDetailRechargeStopItem(
                id: index,
                windowText:
                    "\(RideUnits.durationText(milliseconds: stop.startMs))–\(RideUnits.durationText(milliseconds: stop.endMs))",
                energyText: energyText,
                isAvailable: stop.rechargedUwh != nil
            )
        }

        let hasAnyMeasuredData =
            energy != nil
            || measurements?.phaseCurrentPeakMa != nil
            || measurements?.instantaneousPwmPermille != nil
            || measurements?.sustainedDuty != nil
            || measurements?.corroboratedSpeedMmPerS != nil
            || measurements?.rawSpeedMmPerS != nil
            || !rechargeStops.isEmpty

        return RideDetailMeasurementPresentation(
            energyCells: energyCells,
            peakCells: peakCells,
            qualityNote: qualityNote,
            rechargeStops: rechargeStops,
            hasAnyMeasuredData: hasAnyMeasuredData
        )
    }
}

/// Hairline-divided energy, plug-in recharge stop, sustained duty, and verified speed section
/// backed by Rust `MobileRideMeasurementsDto`.
public struct RideDetailMeasurementsSection: View {
    @Environment(\.rideCockpitPaletteTokens) private var environmentPalette
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.colorSchemeContrast) private var colorSchemeContrast
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize

    public let measurements: MobileRideMeasurementsDto?
    public let speedUnit: String

    public init(
        measurements: MobileRideMeasurementsDto?,
        speedUnit: String = RideUnits.speedUnit
    ) {
        self.measurements = measurements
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

    public var body: some View {
        let presentation = RideDetailMeasurementsFormatter.present(
            measurements: measurements,
            speedUnit: speedUnit
        )
        let columnsCount = dynamicTypeSize.isAccessibilitySize ? 1 : 2

        VStack(alignment: .leading, spacing: 12) {
            Text(pevLocalizedText("ride_analytics.measurements.title"))
                .font(.headline.weight(.semibold))
                .foregroundStyle(palette.ink)

            Text(presentation.qualityNote)
                .font(.caption.weight(.medium))
                .foregroundStyle(palette.mutedInk)
                .fixedSize(horizontal: false, vertical: true)
                .accessibilityIdentifier("ride-detail.measurements.quality")

            measurementGrid(cells: presentation.energyCells, columnsCount: columnsCount)

            if !presentation.rechargeStops.isEmpty {
                VStack(alignment: .leading, spacing: 6) {
                    Text(pevLocalizedText("ride_analytics.measurements.recharge_stops"))
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(palette.mutedInk)
                    ForEach(presentation.rechargeStops) { stop in
                        HStack(spacing: 8) {
                            Text(stop.windowText)
                                .font(.caption.weight(.medium).monospacedDigit())
                                .foregroundStyle(palette.ink)
                            Spacer(minLength: 8)
                            Text(stop.energyText)
                                .font(.caption.weight(.bold).monospacedDigit())
                                .foregroundStyle(stop.isAvailable ? palette.safe : palette.mutedInk)
                        }
                        .accessibilityElement(children: .ignore)
                        .accessibilityLabel(stop.windowText)
                        .accessibilityValue(
                            stop.isAvailable
                                ? stop.energyText
                                : pevLocalizedText("metric.availability.unavailable")
                        )
                        .accessibilityIdentifier("ride-detail.recharge-stop.\(stop.id)")
                    }
                }
                .padding(.horizontal, 12)
                .padding(.vertical, 10)
                .background(
                    RoundedRectangle(cornerRadius: 12, style: .continuous)
                        .fill(palette.card)
                        .overlay(
                            RoundedRectangle(cornerRadius: 12, style: .continuous)
                                .stroke(palette.border, lineWidth: palette.borderWidth)
                        )
                )
            }

            measurementGrid(cells: presentation.peakCells, columnsCount: columnsCount)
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
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("ride-detail.measurements")
    }

    @ViewBuilder
    private func measurementGrid(
        cells: [RideDetailMeasurementCell],
        columnsCount: Int
    ) -> some View {
        let rows = stride(from: 0, to: cells.count, by: columnsCount).map { start in
            Array(cells[start..<min(start + columnsCount, cells.count)])
        }
        VStack(spacing: 0) {
            ForEach(Array(rows.enumerated()), id: \.offset) { rowIndex, rowCells in
                if rowIndex > 0 {
                    Rectangle()
                        .fill(palette.border)
                        .frame(height: 1)
                        .accessibilityHidden(true)
                }
                HStack(spacing: 0) {
                    ForEach(Array(rowCells.enumerated()), id: \.element.id) { colIndex, cell in
                        if colIndex > 0 {
                            Rectangle()
                                .fill(palette.border)
                                .frame(width: 1)
                                .accessibilityHidden(true)
                        }
                        VStack(alignment: .leading, spacing: 2) {
                            Text(cell.label)
                                .font(.caption2.weight(.semibold))
                                .foregroundStyle(palette.mutedInk)
                                .fixedSize(horizontal: false, vertical: true)
                            Text(cell.value)
                                .font(.subheadline.weight(.bold).monospacedDigit())
                                .foregroundStyle(
                                    cell.isSpikeWarning
                                        ? palette.caution
                                        : (cell.isAvailable ? palette.ink : palette.mutedInk)
                                )
                                .fixedSize(horizontal: false, vertical: true)
                            if let detail = cell.detail {
                                Text(detail)
                                    .font(.caption2.weight(.medium).monospacedDigit())
                                    .foregroundStyle(cell.isSpikeWarning ? palette.caution : palette.mutedInk)
                                    .fixedSize(horizontal: false, vertical: true)
                            }
                        }
                        .padding(.horizontal, 12)
                        .padding(.vertical, 10)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .accessibilityElement(children: .ignore)
                        .accessibilityLabel(cell.label)
                        .accessibilityValue(
                            cell.isAvailable
                                ? (cell.detail.map { "\(cell.value), \($0)" } ?? cell.value)
                                : pevLocalizedText("metric.availability.unavailable")
                        )
                        .accessibilityIdentifier("ride-detail.measurement.\(cell.id)")
                    }
                    if rowCells.count < columnsCount {
                        Spacer(minLength: 0)
                            .frame(maxWidth: .infinity)
                    }
                }
            }
        }
        .background(
            RoundedRectangle(cornerRadius: 12, style: .continuous)
                .fill(palette.card)
                .overlay(
                    RoundedRectangle(cornerRadius: 12, style: .continuous)
                        .stroke(palette.border, lineWidth: palette.borderWidth)
                )
        )
        .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
    }
}
