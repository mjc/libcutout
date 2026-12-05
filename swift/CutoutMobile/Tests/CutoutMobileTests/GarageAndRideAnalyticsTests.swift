import CutoutMobileFFI
import Foundation
import SwiftUI
import XCTest

@testable import CutoutMobile

@MainActor
final class GarageAndRideAnalyticsTests: XCTestCase {
    func testGarageReadingAgeFormattingAndBatterySummary() throws {
        let nowMs: UInt64 = 1_800_000_000_000

        XCTAssertEqual(
            GarageReadingAgeFormatter.ageText(observedAtMs: nowMs - 20_000, nowWallClockMs: nowMs),
            "Saved just now"
        )
        XCTAssertEqual(
            GarageReadingAgeFormatter.ageText(observedAtMs: nowMs - 5 * 60_000, nowWallClockMs: nowMs),
            "Saved 5m ago"
        )
        XCTAssertEqual(
            GarageReadingAgeFormatter.ageText(observedAtMs: nowMs - 2 * 3_600_000, nowWallClockMs: nowMs),
            "Saved 2h ago"
        )
        XCTAssertEqual(
            GarageReadingAgeFormatter.ageText(observedAtMs: nowMs - 3 * 86_400_000, nowWallClockMs: nowMs),
            "Saved 3d ago"
        )
        XCTAssertEqual(
            GarageReadingAgeFormatter.ageText(observedAtMs: nil, nowWallClockMs: nowMs),
            "Saved earlier"
        )

        let summary = try XCTUnwrap(
            GarageReadingAgeFormatter.savedBatterySummary(
                batteryPercent: 77,
                voltageMillivolts: 118_400,
                observedAtMs: nowMs - 2 * 3_600_000,
                nowWallClockMs: nowMs
            )
        )
        XCTAssertTrue(summary.readingText.contains("77%"))
        XCTAssertTrue(summary.readingText.contains("V"))
        XCTAssertEqual(summary.ageText, "Saved 2h ago")

        XCTAssertNil(
            GarageReadingAgeFormatter.savedBatterySummary(
                batteryPercent: nil,
                voltageMillivolts: nil,
                observedAtMs: nowMs,
                nowWallClockMs: nowMs
            )
        )
        XCTAssertNotNil(
            GarageReadingAgeFormatter.odometerSummary(odometerMillimetres: 920_000_000)
        )
        XCTAssertNil(GarageReadingAgeFormatter.odometerSummary(odometerMillimetres: nil))
    }

    func testGarageVehicleCardRendersAcrossActionStatesAndVehicleKinds() throws {
        let nowMs: UInt64 = 1_800_000_000_000
        let kinds: [MobileVehicleKindDto] = [
            .electricUnicycle, .onewheel, .scooter, .eskate, .ebike, .emoto, .unknown,
        ]
        for (index, kind) in kinds.enumerated() {
            let state: GarageVehicleConnectionActionState =
                switch index % 3 {
                case 0: .connect
                case 1: .connecting
                default: .retry
                }
            let vehicle = MobileGarageVehicleDto(
                platformIdentifier: "veh-\(index)",
                displayName: "Device \(index)",
                nickname: index == 0 ? "Trail Rig" : nil,
                vehicleKind: kind,
                lastConnectedAtMs: nowMs - 3_600_000,
                lastBatteryPercent: 77,
                lastVoltageMv: 118_400,
                lastOdometerMm: 920_000_000,
                batteryObservedAtMs: nowMs - 7_200_000
            )
            let card = GarageVehicleCard(
                vehicle: vehicle,
                actionState: state,
                nowWallClockMs: nowMs,
                onConnect: {},
                onRename: { _ in },
                onRemove: {}
            )
            .frame(width: 340)
            .padding(8)
            .background(PevDashboardColors.pageBackground)

            let renderer = ImageRenderer(content: card)
            renderer.scale = 2
            let cgImage = try XCTUnwrap(renderer.cgImage)
            XCTAssertGreaterThan(cgImage.width, 0)
            XCTAssertGreaterThan(cgImage.height, 0)
        }
    }

    func testGarageDatabaseRoundTripPersistsAndRenamesVehicles() throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(
            "CutoutMobile-GarageTests-\(UUID().uuidString)",
            isDirectory: true
        )
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: directory) }

        let database = try openRideDatabase(
            path: directory.appendingPathComponent("garage.sqlite").path
        )
        defer { try? database.shutdown() }

        try database.upsertGarageVehicle(
            record: MobileGarageVehicleUpsertDto(
                platformIdentifier: "euc-1",
                displayName: "InMotion V14",
                nickname: nil,
                vehicleKind: .electricUnicycle,
                lastConnectedAtMs: 10_000,
                lastBatteryPercent: 82,
                lastVoltageMv: 119_200,
                lastOdometerMm: 500_000_000,
                batteryObservedAtMs: 9_500
            )
        )
        try database.renameGarageVehicle(platformIdentifier: "euc-1", nickname: "Trail Rig")

        let vehicles = try database.listGarageVehicles()
        XCTAssertEqual(vehicles.count, 1)
        XCTAssertEqual(vehicles[0].nickname, "Trail Rig")
        XCTAssertEqual(vehicles[0].lastBatteryPercent, 82)

        try database.removeGarageVehicle(platformIdentifier: "euc-1")
        XCTAssertTrue(try database.listGarageVehicles().isEmpty)
    }

    func testRideHistoryPeriodRollupsFilterAndFormatMissingFields() throws {
        let nowMs: UInt64 = 1_800_000_000_000
        let dayMs: UInt64 = 24 * 60 * 60 * 1_000
        let items = [
            MobileRideHistoryRollupInputDto(
                startedAtMs: nowMs - 2 * dayMs,
                distanceMm: 10_000_000,
                durationMs: 1_000_000,
                maxSpeedMmPerS: 14_000
            ),
            MobileRideHistoryRollupInputDto(
                startedAtMs: nowMs - 15 * dayMs,
                distanceMm: 20_000_000,
                durationMs: 1_000_000,
                maxSpeedMmPerS: 18_500
            ),
            MobileRideHistoryRollupInputDto(
                startedAtMs: nowMs - 45 * dayMs,
                distanceMm: 40_000_000,
                durationMs: 2_000_000,
                maxSpeedMmPerS: nil
            ),
        ]

        let sevenDays = RideHistoryPeriodRollupCard.computeRollup(
            period: .last7Days,
            nowWallClockMs: nowMs,
            items: items
        )
        XCTAssertEqual(sevenDays.rideCount, 1)
        XCTAssertEqual(sevenDays.totalDistanceMm, 10_000_000)
        XCTAssertEqual(sevenDays.peakSpeedMmPerS, 14_000)

        let thirtyDays = RideHistoryPeriodRollupCard.computeRollup(
            period: .last30Days,
            nowWallClockMs: nowMs,
            items: items
        )
        XCTAssertEqual(thirtyDays.rideCount, 2)
        XCTAssertEqual(thirtyDays.totalDistanceMm, 30_000_000)
        XCTAssertEqual(thirtyDays.longestRideMm, 20_000_000)

        let allTime = RideHistoryPeriodRollupCard.computeRollup(
            period: .allTime,
            nowWallClockMs: nowMs,
            items: items
        )
        XCTAssertEqual(allTime.rideCount, 3)
        XCTAssertEqual(allTime.totalDistanceMm, 70_000_000)

        let emptyRollup = RideHistoryPeriodRollupCard.computeRollup(
            period: .last7Days,
            nowWallClockMs: nowMs,
            items: []
        )
        let emptyMetrics = RideHistoryPeriodRollupCard.formattedMetrics(for: emptyRollup)
        XCTAssertEqual(emptyMetrics.rideCountText, "0")
        XCTAssertEqual(emptyMetrics.longestRideText, "—")
        XCTAssertEqual(emptyMetrics.peakSpeedText, "—")
        XCTAssertEqual(emptyMetrics.averageSpeedText, "—")

        for scheme in [ColorScheme.dark, ColorScheme.light] {
            let card = RideHistoryPeriodRollupCard(
                items: items,
                period: .constant(.last30Days),
                nowWallClockMs: nowMs
            )
            .frame(width: 340)
            .padding(8)
            .environment(\.colorScheme, scheme)

            let renderer = ImageRenderer(content: card)
            renderer.scale = 2
            let cgImage = try XCTUnwrap(renderer.cgImage)
            XCTAssertGreaterThan(cgImage.width, 0)
            XCTAssertGreaterThan(cgImage.height, 0)
        }
    }

    func testGapPreservingRideDetailTimelineCursorAndReadout() throws {
        let samples = [
            MobileRideDetailSampleInputDto(
                elapsedMs: 0,
                latitudeE7: 400_000_000,
                longitudeE7: -105_000_000,
                speedMmPerS: 4_500,
                headroomPermille: 820,
                batteryPercent: 95,
                segmentId: 0
            ),
            MobileRideDetailSampleInputDto(
                elapsedMs: 2_000,
                latitudeE7: 400_001_000,
                longitudeE7: -105_000_100,
                speedMmPerS: 8_000,
                headroomPermille: 610,
                batteryPercent: 94,
                segmentId: 0
            ),
            MobileRideDetailSampleInputDto(
                elapsedMs: 12_000,
                latitudeE7: 400_008_000,
                longitudeE7: -105_000_800,
                speedMmPerS: 6_200,
                headroomPermille: 700,
                batteryPercent: 91,
                segmentId: 1
            ),
        ]

        let timeline = mobileBuildRideDetailTimeline(samples: samples)
        XCTAssertEqual(timeline.gapCount, 1)
        XCTAssertEqual(RideDetailSyncedTimelineView.speedSubpathCount(in: timeline.points), 2)

        let bands = RideDetailSyncedTimelineView.gapBands(in: timeline)
        XCTAssertEqual(bands, [RideDetailGapBand(startMs: 2_000, endMs: 12_000)])

        let connectedCursor = RideDetailSyncedTimelineView.projectCursor(
            timeline: timeline,
            listeningEvents: [],
            cursorElapsedMs: 1_800
        )
        XCTAssertFalse(connectedCursor.inGap)
        let connectedReadout = RideDetailSyncedTimelineView.readout(for: connectedCursor)
        XCTAssertNil(connectedReadout.statusBadgeText)
        XCTAssertNotEqual(connectedReadout.speedText, "—")
        XCTAssertEqual(connectedReadout.headroomText, "61%")
        XCTAssertEqual(connectedReadout.batteryText, "94%")

        let gapCursor = RideDetailSyncedTimelineView.projectCursor(
            timeline: timeline,
            listeningEvents: [],
            cursorElapsedMs: 7_000
        )
        XCTAssertTrue(gapCursor.inGap)
        XCTAssertNotNil(gapCursor.latitudeE7)
        XCTAssertNotNil(gapCursor.longitudeE7)
        let gapReadout = RideDetailSyncedTimelineView.readout(for: gapCursor)
        XCTAssertEqual(gapReadout.statusBadgeText, "Gap")
        XCTAssertEqual(gapReadout.speedText, "—")
        XCTAssertEqual(gapReadout.headroomText, "—")
        XCTAssertEqual(gapReadout.batteryText, "—")

        let timelineView = RideDetailSyncedTimelineView(
            timeline: timeline,
            listeningEvents: [],
            cursorElapsedMs: .constant(1_800)
        )
        .frame(width: 340)
        .padding(8)

        let renderer = ImageRenderer(content: timelineView)
        renderer.scale = 2
        let cgImage = try XCTUnwrap(renderer.cgImage)
        XCTAssertGreaterThan(cgImage.width, 0)
        XCTAssertGreaterThan(cgImage.height, 0)
    }

    func testListeningTrackSyncAlignsTimestampsAndHighlightsActiveTrack() throws {
        let originWallClockMs: UInt64 = 1_700_000_000_000
        let musicEvents = [
            MobileMusicRideEventDto(
                sequence: 0,
                provider: .appleMusic,
                itemIdentifier: "track-1",
                title: "First Song",
                artist: "Artist One",
                kind: .play,
                observedAtMs: originWallClockMs + 500,
                monotonicAtMs: 500,
                wallClockAtMs: originWallClockMs + 500,
                clockUncertaintyMs: 5
            ),
            MobileMusicRideEventDto(
                sequence: 1,
                provider: .appleMusic,
                itemIdentifier: nil,
                title: nil,
                artist: nil,
                kind: .providerDisconnected,
                observedAtMs: originWallClockMs + 4_000,
                monotonicAtMs: 4_000,
                wallClockAtMs: originWallClockMs + 4_000,
                clockUncertaintyMs: 5
            ),
            MobileMusicRideEventDto(
                sequence: 2,
                provider: .spotify,
                itemIdentifier: "track-2",
                title: "Second Song",
                artist: "Artist Two",
                kind: .itemChanged,
                observedAtMs: originWallClockMs + 8_000,
                monotonicAtMs: 8_000,
                wallClockAtMs: originWallClockMs + 8_000,
                clockUncertaintyMs: 5
            ),
        ]

        let listeningInputs = RideDetailTimelineBuilder.listeningEventInputs(
            from: musicEvents,
            originWallClockMs: originWallClockMs
        )
        XCTAssertEqual(listeningInputs.count, 2)
        XCTAssertEqual(listeningInputs[0].elapsedMs, 500)
        XCTAssertEqual(listeningInputs[1].elapsedMs, 8_000)

        let timeline = mobileBuildRideDetailTimeline(samples: [
            MobileRideDetailSampleInputDto(
                elapsedMs: 0,
                latitudeE7: 400_000_000,
                longitudeE7: -105_000_000,
                speedMmPerS: 5_000,
                headroomPermille: 800,
                batteryPercent: 95,
                segmentId: 0
            ),
            MobileRideDetailSampleInputDto(
                elapsedMs: 12_000,
                latitudeE7: 400_004_000,
                longitudeE7: -105_000_400,
                speedMmPerS: 6_000,
                headroomPermille: 750,
                batteryPercent: 92,
                segmentId: 1
            ),
        ])

        let firstTrackCursor = RideDetailSyncedTimelineView.projectCursor(
            timeline: timeline,
            listeningEvents: listeningInputs,
            cursorElapsedMs: 2_000
        )
        XCTAssertEqual(firstTrackCursor.activeListeningEventIndex, 0)

        let secondTrackCursor = RideDetailSyncedTimelineView.projectCursor(
            timeline: timeline,
            listeningEvents: listeningInputs,
            cursorElapsedMs: 9_000
        )
        XCTAssertEqual(secondTrackCursor.activeListeningEventIndex, 1)

        let rowsView = VStack(alignment: .leading, spacing: 6) {
            MusicTimelineRows(
                events: musicEvents,
                activeEventIndex: secondTrackCursor.activeListeningEventIndex.map(Int.init),
                onSelectEvent: { _, _ in }
            )
        }
        .frame(width: 320)
        .padding(8)

        let renderer = ImageRenderer(content: rowsView)
        renderer.scale = 2
        let cgImage = try XCTUnwrap(renderer.cgImage)
        XCTAssertGreaterThan(cgImage.width, 0)
        XCTAssertGreaterThan(cgImage.height, 0)
    }

    func testLocalizationKeysResolveInEnglishForGarageAndRideAnalytics() {
        XCTAssertEqual(pevLocalizedText("garage.section.title"), "Garage")
        XCTAssertEqual(pevLocalizedText("garage.action.connect"), "Connect")
        XCTAssertEqual(pevLocalizedText("garage.action.connecting"), "Connecting")
        XCTAssertEqual(pevLocalizedText("garage.action.retry"), "Retry")
        XCTAssertEqual(pevLocalizedText("ride_analytics.period.7d"), "7D")
        XCTAssertEqual(pevLocalizedText("ride_analytics.period.30d"), "30D")
        XCTAssertEqual(pevLocalizedText("ride_analytics.period.all"), "All")
        XCTAssertEqual(pevLocalizedText("ride_analytics.cursor.gap"), "Gap")
        XCTAssertEqual(pevLocalizedText("music.timeline.playing_at_cursor"), "Playing")
    }
}
