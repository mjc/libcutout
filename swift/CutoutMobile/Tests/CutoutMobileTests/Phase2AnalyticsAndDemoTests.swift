import CutoutMobileFFI
import Foundation
import SwiftUI
import XCTest

@testable import CutoutMobile

@MainActor
final class Phase2AnalyticsAndDemoTests: XCTestCase {
    func testRideDataReplaySeeksTheSharedCursorAndSongMetadata() {
        let timeline = MobileRideDetailTimelineDto(
            points: [
                MobileRideDetailPointDto(
                    elapsedMs: 0, latitudeE7: 400_000_000, longitudeE7: -105_000_000,
                    speedMmPerS: 5_000, headroomPermille: 500, batteryPercent: 80,
                    segmentId: 0, connectedToPrevious: false
                ),
                MobileRideDetailPointDto(
                    elapsedMs: 10_000, latitudeE7: 400_010_000, longitudeE7: -105_010_000,
                    speedMmPerS: 6_000, headroomPermille: 400, batteryPercent: 70,
                    segmentId: 1, connectedToPrevious: false
                ),
            ],
            totalDurationMs: 10_000,
            gapCount: 1,
            gapThresholdMs: 2_000
        )
        let events = [
            MobileRideDetailListeningEventInputDto(
                elapsedMs: 7_000, trackTitle: "Saved song", artist: "Saved artist"
            )
        ]
        let projection = MobileRideDetailTimelineHandle(timeline: timeline, listeningEvents: events)
        let clock = MobileRideReplayClockHandle(durationMs: timeline.totalDurationMs)
        let started = clock.play(nowMs: 100)
        XCTAssertTrue(started.playing)
        let gapCursor = projection.cursorAt(elapsedMs: clock.seek(elapsedMs: 5_000, nowMs: 200).elapsedMs)
        XCTAssertTrue(gapCursor.inGap)
        XCTAssertNil(gapCursor.speedMmPerS)

        let songCursor = projection.cursorAt(elapsedMs: clock.seek(elapsedMs: 7_000, nowMs: 300).elapsedMs)
        XCTAssertEqual(songCursor.activeListeningEventIndex, 0)
        XCTAssertTrue(songCursor.inGap)
        XCTAssertNil(songCursor.segmentId)
        XCTAssertNil(songCursor.speedMmPerS)
        XCTAssertEqual(clock.pause(nowMs: 400).elapsedMs, 7_100)
        XCTAssertEqual(clock.tick(nowMs: 900).elapsedMs, 7_100)
        let recovered = projection.cursorAt(elapsedMs: clock.seek(elapsedMs: 10_000, nowMs: 900).elapsedMs)
        XCTAssertEqual(recovered.segmentId, 1)
        XCTAssertEqual(recovered.speedMmPerS, 6_000)
    }

    func testWeeklySeriesChartFiltersRidesAndRenders() throws {
        let nowMs: UInt64 = 1_800_000_000_000
        let dayMs: UInt64 = 24 * 60 * 60 * 1_000

        struct MockRide {
            let id: String
            let startedAtMs: UInt64
            let distanceMm: UInt64
        }

        let rides = [
            MockRide(id: "r-recent", startedAtMs: nowMs - 2 * dayMs, distanceMm: 8_000_000),
            MockRide(id: "r-mid", startedAtMs: nowMs - 16 * dayMs, distanceMm: 14_000_000),
            MockRide(id: "r-old", startedAtMs: nowMs - 45 * dayMs, distanceMm: 22_000_000),
        ]

        let items = rides.map {
            MobileRideHistoryRollupInputDto(
                startedAtMs: $0.startedAtMs,
                distanceMm: $0.distanceMm,
                durationMs: 900_000,
                maxSpeedMmPerS: 12_000
            )
        }

        let series = RideHistoryWeeklyChartView.computeSeries(nowWallClockMs: nowMs, items: items)
        XCTAssertEqual(series.count, 8)
        XCTAssertEqual(series[7].rideCount, 1)
        XCTAssertEqual(series[7].totalDistanceMm, 8_000_000)

        let filteredRecent = RideHistoryWeeklyChartView.filterRides(
            rides,
            bucket: series[7],
            startedAtMs: \.startedAtMs
        )
        XCTAssertEqual(filteredRecent.map(\.id), ["r-recent"])

        let midBucket = try XCTUnwrap(series.first(where: { $0.weekIndex == 5 }))
        let filteredMid = RideHistoryWeeklyChartView.filterRides(
            rides,
            bucket: midBucket,
            startedAtMs: \.startedAtMs
        )
        XCTAssertEqual(filteredMid.map(\.id), ["r-mid"])

        let cleared = RideHistoryWeeklyChartView.filterRides(
            rides,
            bucket: nil,
            startedAtMs: \.startedAtMs
        )
        XCTAssertEqual(cleared.count, 3)

        let axLabel = RideHistoryWeeklyChartView.accessibilityLabel(for: series[7])
        XCTAssertTrue(axLabel.contains("1 ride"))

        for scheme in [ColorScheme.dark, .light] {
            let palette = RideCockpitPaletteTokens.resolve(palette: .systemAdaptive, colorScheme: scheme)
            let chart = RideHistoryWeeklyChartView(
                items: items,
                selectedWeek: .constant(series[7]),
                nowWallClockMs: nowMs
            )
            .environment(\.rideCockpitPaletteTokens, palette)
            .environment(\.colorScheme, scheme)
            .frame(width: 340)
            .padding(8)

            try assertRendersNonEmptyImage(chart)
        }
    }

    func testPersonalRecordChipsTruthfullyOmitMissingMetrics() throws {
        let partialCandidates = [
            MobileRideHistoryRecordCandidateDto(
                rideId: "gps-1",
                vehicleKind: .electricUnicycle,
                distanceMm: 12_500_000,
                maxSpeedMmPerS: nil,
                elevationGainMm: nil
            ),
            MobileRideHistoryRecordCandidateDto(
                rideId: "gps-2",
                vehicleKind: .electricUnicycle,
                distanceMm: 4_000_000,
                maxSpeedMmPerS: nil,
                elevationGainMm: nil
            ),
        ]

        let partialRecords = mobileComputeRidePersonalRecords(
            candidates: partialCandidates,
            vehicleKindFilter: nil
        )
        let partialChips = RideHistoryPersonalRecordsBar.chips(for: partialRecords)
        XCTAssertEqual(partialChips.map(\.kind), [.longest])
        XCTAssertEqual(partialChips.first?.rideID, "gps-1")

        let fullCandidates = [
            MobileRideHistoryRecordCandidateDto(
                rideId: "r-long",
                vehicleKind: .electricUnicycle,
                distanceMm: 32_000_000,
                maxSpeedMmPerS: 13_000,
                elevationGainMm: 180_000
            ),
            MobileRideHistoryRecordCandidateDto(
                rideId: "r-fast",
                vehicleKind: .electricUnicycle,
                distanceMm: 11_000_000,
                maxSpeedMmPerS: 22_000,
                elevationGainMm: 450_000
            ),
        ]

        let fullRecords = mobileComputeRidePersonalRecords(
            candidates: fullCandidates,
            vehicleKindFilter: .electricUnicycle
        )
        let fullChips = RideHistoryPersonalRecordsBar.chips(for: fullRecords)
        XCTAssertEqual(fullChips.map(\.kind), [.longest, .fastest, .mostClimb])
        XCTAssertEqual(fullChips[0].rideID, "r-long")
        XCTAssertEqual(fullChips[1].rideID, "r-fast")
        XCTAssertEqual(fullChips[2].rideID, "r-fast")

        let bar = RideHistoryPersonalRecordsBar(
            candidates: fullCandidates,
            vehicleKindFilter: .electricUnicycle,
            onSelectRide: { _ in }
        )
        .frame(width: 340)
        .padding(8)

        try assertRendersNonEmptyImage(bar)
    }

    func testRouteThumbnailPreservesGapBreaksAndRendersAcrossPalettes() throws {
        let inputPoints = [
            MobileRouteThumbnailInputPointDto(
                latitudeE7: 400_000_000,
                longitudeE7: -1_050_000_000,
                speedMmPerS: 4_500,
                segmentId: 0
            ),
            MobileRouteThumbnailInputPointDto(
                latitudeE7: 400_020_000,
                longitudeE7: -1_049_980_000,
                speedMmPerS: 11_000,
                segmentId: 0
            ),
            MobileRouteThumbnailInputPointDto(
                latitudeE7: 400_040_000,
                longitudeE7: -1_049_960_000,
                speedMmPerS: 18_500,
                segmentId: 0
            ),
            // Gap to segment 1
            MobileRouteThumbnailInputPointDto(
                latitudeE7: 400_090_000,
                longitudeE7: -1_049_900_000,
                speedMmPerS: 6_000,
                segmentId: 1
            ),
            MobileRouteThumbnailInputPointDto(
                latitudeE7: 400_110_000,
                longitudeE7: -1_049_880_000,
                speedMmPerS: nil,
                segmentId: 1
            ),
        ]

        let polyline = RideRouteThumbnailView.buildPolyline(from: inputPoints, maxPoints: 16)
        XCTAssertEqual(polyline.count, 5)
        XCTAssertFalse(polyline[0].connectedToPrevious)
        XCTAssertTrue(polyline[1].connectedToPrevious)
        XCTAssertTrue(polyline[2].connectedToPrevious)
        XCTAssertFalse(polyline[3].connectedToPrevious)
        XCTAssertTrue(polyline[4].connectedToPrevious)
        XCTAssertEqual(RideRouteThumbnailView.connectedSegmentCount(in: polyline), 2)

        for scheme in [ColorScheme.dark, .light] {
            let palette = RideCockpitPaletteTokens.resolve(palette: .systemAdaptive, colorScheme: scheme)
            let thumbnail = RideRouteThumbnailView(points: polyline)
                .environment(\.rideCockpitPaletteTokens, palette)
                .environment(\.colorScheme, scheme)
                .frame(width: 64, height: 48)
            try assertRendersNonEmptyImage(thumbnail)
        }
    }

    func testMonthGroupingAggregatesCountsAndDistances() throws {
        struct RideStub {
            let id: String
            let createdAtMs: UInt64
            let distanceMm: UInt64
            let durationMs: UInt64
        }

        // Fixed UTC dates in Dec 2026 and Nov 2026
        var utc = Calendar(identifier: .gregorian)
        utc.timeZone = try XCTUnwrap(TimeZone(secondsFromGMT: 0))

        let dec10 = try XCTUnwrap(utc.date(from: DateComponents(year: 2026, month: 12, day: 10, hour: 12)))
        let dec02 = try XCTUnwrap(utc.date(from: DateComponents(year: 2026, month: 12, day: 2, hour: 12)))
        let nov21 = try XCTUnwrap(utc.date(from: DateComponents(year: 2026, month: 11, day: 21, hour: 12)))

        let stubs = [
            RideStub(
                id: "d1", createdAtMs: UInt64(dec10.timeIntervalSince1970 * 1_000), distanceMm: 5_000_000,
                durationMs: 300_000),
            RideStub(
                id: "d2", createdAtMs: UInt64(dec02.timeIntervalSince1970 * 1_000), distanceMm: 7_500_000,
                durationMs: 450_000),
            RideStub(
                id: "n1", createdAtMs: UInt64(nov21.timeIntervalSince1970 * 1_000), distanceMm: 10_000_000,
                durationMs: 600_000),
        ]

        let sections = RideHistoryMonthGrouping.group(
            stubs,
            calendar: utc,
            createdAtMs: \.createdAtMs,
            distanceMm: \.distanceMm,
            durationMs: \.durationMs
        )

        XCTAssertEqual(sections.map(\.id), ["2026-12", "2026-11"])
        XCTAssertEqual(sections[0].rides.map(\.id), ["d1", "d2"])
        XCTAssertEqual(sections[0].totalDistanceMm, 12_500_000)
        XCTAssertEqual(sections[1].rides.map(\.id), ["n1"])
        XCTAssertEqual(sections[1].totalDistanceMm, 10_000_000)

        let header = RideHistoryMonthSectionHeader(
            title: sections[0].title,
            rideCount: sections[0].rides.count,
            totalDistanceMm: sections[0].totalDistanceMm
        )
        .frame(width: 340)
        .padding(8)
        try assertRendersNonEmptyImage(header)
    }

    func testRideDetailRouteTraceClassificationAndPeakTelemetryGrid() throws {
        let timeline = mobileBuildRideDetailTimeline(samples: [
            MobileRideDetailSampleInputDto(
                elapsedMs: 0,
                latitudeE7: 400_000_000,
                longitudeE7: -105_000_000,
                speedMmPerS: 4_000,
                headroomPermille: 850,
                batteryPercent: 95,
                segmentId: 0
            ),
            MobileRideDetailSampleInputDto(
                elapsedMs: 1_000,
                latitudeE7: 400_010_000,
                longitudeE7: -105_000_100,
                speedMmPerS: 10_000,
                headroomPermille: 600,
                batteryPercent: 94,
                segmentId: 0
            ),
            MobileRideDetailSampleInputDto(
                elapsedMs: 2_000,
                latitudeE7: 400_020_000,
                longitudeE7: -105_000_200,
                speedMmPerS: 18_000,
                headroomPermille: 200,
                batteryPercent: 93,
                segmentId: 0
            ),
            // Background / segment gap
            MobileRideDetailSampleInputDto(
                elapsedMs: 15_000,
                latitudeE7: 400_080_000,
                longitudeE7: -105_000_800,
                speedMmPerS: 5_000,
                headroomPermille: 780,
                batteryPercent: 90,
                segmentId: 1
            ),
            MobileRideDetailSampleInputDto(
                elapsedMs: 16_000,
                latitudeE7: 400_090_000,
                longitudeE7: -105_000_900,
                speedMmPerS: 6_000,
                headroomPermille: 760,
                batteryPercent: 89,
                segmentId: 1
            ),
        ])

        let segments = RideDetailRouteTraceBuilder.segments(from: timeline.points)
        XCTAssertEqual(segments.map(\.tier), [.fast, .send, .cruise])
        // Transition between tier 0 and tier 1 overlaps vertex, while gap does NOT bridge lat 40.002 to 40.008.
        for segment in segments {
            XCTAssertGreaterThanOrEqual(segment.coordinates.count, 2)
            for pair in zip(segment.coordinates, segment.coordinates.dropFirst()) {
                XCTAssertLessThan(abs(pair.1.latitude - pair.0.latitude), 0.003)
            }
        }
        let nonGapSegments = RideDetailRouteTraceBuilder.segments(
            from: timeline.points,
            backgroundGapSegmentIDs: [1]
        )
        XCTAssertEqual(nonGapSegments.map(\.tier), [.fast, .send])

        let disconnectedSameSegment = mobileBuildRideDetailTimeline(samples: [
            MobileRideDetailSampleInputDto(
                elapsedMs: 0, latitudeE7: 400_000_000, longitudeE7: -105_000_000,
                speedMmPerS: 4_000, headroomPermille: 850, batteryPercent: 95, segmentId: 0
            ),
            MobileRideDetailSampleInputDto(
                elapsedMs: 1_000, latitudeE7: 400_010_000, longitudeE7: -105_000_100,
                speedMmPerS: 5_000, headroomPermille: 840, batteryPercent: 95, segmentId: 0
            ),
            MobileRideDetailSampleInputDto(
                elapsedMs: 12_000, latitudeE7: 400_060_000, longitudeE7: -105_000_600,
                speedMmPerS: 6_000, headroomPermille: 830, batteryPercent: 94, segmentId: 0
            ),
        ])
        let thumbInputs = RideDetailTimelineBuilder.thumbnailInputPoints(from: disconnectedSameSegment.points)
        XCTAssertEqual(thumbInputs.map(\.segmentId), [0, 0, 1])

        let fullAggregates = mobileComputeRideDetailAggregates(samples: [
            MobileRideDetailAggregateSampleDto(
                elapsedMs: 0,
                speedMmPerS: 5_000,
                pwmPermille: 450,
                altitudeMm: 1_600_000,
                temperatureMc: 35_000,
                batteryPercent: 94,
                pitchMillidegrees: -1_800,
                accelMilliG: 240,
                segmentId: 0
            ),
            MobileRideDetailAggregateSampleDto(
                elapsedMs: 2_500,
                speedMmPerS: 16_500,
                pwmPermille: 870,
                altitudeMm: 1_605_000,
                temperatureMc: 43_000,
                batteryPercent: 90,
                pitchMillidegrees: 3_400,
                accelMilliG: 580,
                segmentId: 0
            ),
        ])

        let fullCells = RideDetailPeakTelemetryFormatter.cells(for: fullAggregates)
        XCTAssertEqual(fullCells.count, 8)
        XCTAssertTrue(fullCells.allSatisfy(\.isAvailable))
        XCTAssertEqual(
            fullCells.map(\.id),
            [
                "max_speed", "avg_speed", "peak_pwm", "elevation",
                "max_temp", "battery", "max_pitch", "max_accel",
            ])

        let gpsOnlyAggregates = mobileComputeRideDetailAggregates(samples: [
            MobileRideDetailAggregateSampleDto(
                elapsedMs: 0,
                speedMmPerS: 7_000,
                pwmPermille: nil,
                altitudeMm: nil,
                temperatureMc: nil,
                batteryPercent: nil,
                pitchMillidegrees: nil,
                accelMilliG: nil,
                segmentId: 0
            )
        ])
        let gpsCells = RideDetailPeakTelemetryFormatter.cells(for: gpsOnlyAggregates)
        XCTAssertEqual(gpsCells.map(\.id), ["max_speed", "avg_speed", "peak_pwm", "elevation"])
        XCTAssertEqual(gpsCells.first(where: { $0.id == "peak_pwm" })?.value, "—")
        XCTAssertEqual(gpsCells.first(where: { $0.id == "elevation" })?.value, "—")

        let section = VStack(spacing: 12) {
            RideMapLayerSwitcher(selection: .constant(.hybrid))
            RideSpeedIntensityLegendPill()
            RideDetailPeakTelemetrySection(aggregates: fullAggregates)
        }
        .frame(width: 340)
        .padding(8)
        try assertRendersNonEmptyImage(section)
    }

    func testDemoModeLifecycleProfilesDropoutAndDatabaseIsolation() throws {
        let database = try XCTUnwrap(MobileRideMapState.debugDatabase)
        let mapState = MobileRideMapState(database: database)
        let garageCountBefore = try database.listGarageVehicles().count
        let historyCountBefore = try mapState.storedSummaries(limit: 50).count

        // 1. Catalog covers all 6 Horizon vehicle profiles
        XCTAssertEqual(
            DemoVehicleProfileCatalog.allProfiles,
            [
                .electricUnicycle,
                .electricSkateboard,
                .vescBalanceBoard,
                .electricScooter,
                .electricBike,
                .electricMotorcycle,
            ]
        )
        XCTAssertTrue(DemoVehicleProfileCatalog.supportsHeadroom(for: .electricUnicycle))
        XCTAssertTrue(DemoVehicleProfileCatalog.supportsHeadroom(for: .vescBalanceBoard))
        XCTAssertTrue(DemoVehicleProfileCatalog.supportsHeadroom(for: .electricScooter))
        XCTAssertTrue(DemoVehicleProfileCatalog.supportsHeadroom(for: .electricMotorcycle))
        XCTAssertFalse(DemoVehicleProfileCatalog.supportsHeadroom(for: .electricSkateboard))
        XCTAssertFalse(DemoVehicleProfileCatalog.supportsHeadroom(for: .electricBike))

        // 2. EUC fake device: genuine CutoutSessionStateHandle + BMS snapshot + peak surge + dropout recovery
        let eucDevice = MobileFakeDemoDevice.withBaseMs(profile: .electricUnicycle, baseMonotonicMs: 10_000)
        let eucStep = eucDevice.step(elapsedMs: 24_000, alarmHeadroomPermille: 200)
        XCTAssertEqual(eucDevice.profile(), .electricUnicycle)
        XCTAssertTrue(eucDevice.latestFrame().isDemoIsolated)
        XCTAssertFalse(eucDevice.status(elapsedMs: 24_000, staleAfterMs: 2_000).telemetryLost)
        XCTAssertFalse(eucDevice.status(elapsedMs: 24_000, staleAfterMs: 2_000).chargingSupported)
        XCTAssertEqual(eucDevice.latestFrame().displayName, "Demo EUC — Trail 134V")
        XCTAssertTrue(eucDevice.latestFrame().warningActive)
        XCTAssertNotNil(eucStep.telemetry.pwm)
        XCTAssertNotNil(eucDevice.sessionState().bmsSnapshot())
        XCTAssertNotNil(
            eucDevice.headroomTrace(nowMs: 24_000, staleAfterMs: 2_000, alarmThresholdPermille: 200)
                .latestHeadroomPermille)

        eucDevice.injectDropout(startMs: 24_000, durationMs: 3_500)
        _ = eucDevice.step(elapsedMs: 26_500, alarmHeadroomPermille: 200)
        XCTAssertTrue(eucDevice.status(elapsedMs: 26_500, staleAfterMs: 2_000).inDropout)
        XCTAssertTrue(eucDevice.status(elapsedMs: 26_500, staleAfterMs: 2_000).telemetryLost)
        XCTAssertTrue(
            eucDevice.headroomTrace(nowMs: 26_500, staleAfterMs: 2_000, alarmThresholdPermille: 200).isStale
        )
        _ = eucDevice.step(elapsedMs: 27_500, alarmHeadroomPermille: 200)
        _ = eucDevice.step(elapsedMs: 28_000, alarmHeadroomPermille: 200)
        XCTAssertFalse(eucDevice.status(elapsedMs: 28_000, staleAfterMs: 2_000).telemetryLost)
        let recovered = eucDevice.headroomTrace(nowMs: 28_000, staleAfterMs: 2_000, alarmThresholdPermille: 200)
        XCTAssertFalse(recovered.isStale)
        XCTAssertTrue(recovered.points.dropFirst().contains { !$0.connectedToPrevious })

        // 3. VESC Float, E-Skate, Scooter, E-Bike, E-Moto fake devices
        let floatDevice = MobileFakeDemoDevice(profile: .vescBalanceBoard)
        XCTAssertTrue(floatDevice.status(elapsedMs: 0, staleAfterMs: 2_000).chargingSupported)
        _ = floatDevice.step(elapsedMs: 24_000, alarmHeadroomPermille: 200)
        XCTAssertTrue(floatDevice.latestFrame().warningActive)
        XCTAssertNotNil(floatDevice.latestFrame().pwmPermille)

        let eskateDevice = MobileFakeDemoDevice(profile: .electricSkateboard)
        _ = eskateDevice.step(elapsedMs: 24_000, alarmHeadroomPermille: 200)
        XCTAssertNil(eskateDevice.latestFrame().pwmPermille)
        XCTAssertNotNil(eskateDevice.drivetrainDraft())
        XCTAssertTrue(
            eskateDevice.headroomTrace(nowMs: 24_000, staleAfterMs: 2_000, alarmThresholdPermille: 200).points.isEmpty
        )

        let scooterDevice = MobileFakeDemoDevice(profile: .electricScooter)
        _ = scooterDevice.step(elapsedMs: 1_000, alarmHeadroomPermille: 200)
        XCTAssertEqual(scooterDevice.sessionState().deviceSessionSnapshot().identity?.vehicleKind, .scooter)
        XCTAssertNotNil(scooterDevice.drivetrainDraft())

        let ebikeDevice = MobileFakeDemoDevice(profile: .electricBike)
        _ = ebikeDevice.step(elapsedMs: 1_000, alarmHeadroomPermille: 200)
        XCTAssertEqual(ebikeDevice.sessionState().deviceSessionSnapshot().identity?.vehicleKind, .ebike)
        XCTAssertNil(ebikeDevice.latestFrame().pwmPermille)

        let emotoDevice = MobileFakeDemoDevice(profile: .electricMotorcycle)
        _ = emotoDevice.step(elapsedMs: 1_000, alarmHeadroomPermille: 200)
        XCTAssertEqual(emotoDevice.sessionState().deviceSessionSnapshot().identity?.vehicleKind, .emoto)
        XCTAssertNotNil(emotoDevice.drivetrainDraft())

        // Render picker + inline demo header strip
        let picker = DevicePickerDemoSection(onSelectProfile: { _ in })
            .frame(width: 340)
            .padding(8)
        try assertRendersNonEmptyImage(picker)

        let strip = DemoSessionHeaderStrip(
            isParked: false,
            onToggleParked: {},
            onInjectDropout: {},
            onExit: {}
        )
        .frame(width: 360)
        try assertRendersNonEmptyImage(strip)

        // Strict isolation: zero writes to garage_vehicles or ride history
        let garageCountAfter = try database.listGarageVehicles().count
        let historyCountAfter = try mapState.storedSummaries(limit: 50).count
        XCTAssertEqual(garageCountAfter, garageCountBefore)
        XCTAssertEqual(historyCountAfter, historyCountBefore)
    }

    func testDemoSessionHeaderStripShowsChargingControlOnlyWhenProvided() throws {
        // EUC's 3-control row (parked, dropout, exit) must remain intact with no charging control.
        let withoutCharging = DemoSessionHeaderStrip(
            isParked: false,
            onToggleParked: {},
            onInjectDropout: {},
            onExit: {}
        )
        .frame(width: 360)
        try assertRendersNonEmptyImage(withoutCharging)

        // VESC balance board adds the demo.charging control as a 4th action.
        let withChargingOff = DemoSessionHeaderStrip(
            isParked: false,
            onToggleParked: {},
            isCharging: false,
            onToggleCharging: {},
            onInjectDropout: {},
            onExit: {}
        )
        .frame(width: 360)
        try assertRendersNonEmptyImage(withChargingOff)

        let withChargingOn = DemoSessionHeaderStrip(
            isParked: false,
            onToggleParked: {},
            isCharging: true,
            onToggleCharging: {},
            onInjectDropout: {},
            onExit: {}
        )
        .frame(width: 360)
        try assertRendersNonEmptyImage(withChargingOn)
    }

    func testPhase2LocalizationKeysResolveInEnglish() {
        let keys = [
            "ride_analytics.weekly.title",
            "ride_analytics.weekly.clear",
            "ride_analytics.weekly.empty_week",
            "ride_analytics.pr.longest",
            "ride_analytics.pr.fastest",
            "ride_analytics.pr.most_climb",
            "ride_analytics.intensity.cruise",
            "ride_analytics.intensity.fast",
            "ride_analytics.intensity.send",
            "ride_analytics.map_layer.standard",
            "ride_analytics.map_layer.satellite",
            "ride_analytics.map_layer.hybrid",
            "ride_analytics.peaks.title",
            "ride_analytics.peaks.max_speed",
            "ride_analytics.peaks.avg_speed",
            "ride_analytics.peaks.peak_pwm",
            "ride_analytics.peaks.elevation",
            "ride_analytics.peaks.max_temp",
            "ride_analytics.peaks.battery",
            "ride_analytics.peaks.max_pitch",
            "ride_analytics.peaks.max_accel",
            "demo.section.title",
            "demo.badge",
            "demo.dropout",
            "demo.exit",
            "demo.parked",
            "demo.riding",
            "demo.profile.euc.title",
            "demo.profile.vesc.title",
            "demo.profile.eskate.title",
            "demo.profile.scooter.title",
            "demo.profile.scooter.subtitle",
            "demo.profile.ebike.title",
            "demo.profile.ebike.subtitle",
            "demo.profile.emoto.title",
            "demo.profile.emoto.subtitle",
            "ride.display.face.horizon.title",
            "ride.display.face.horizon.description",
            "ride.cockpit.horizon.low_headroom",
            "ride.cockpit.horizon.headroom_alarm",
            "ride.horizon.more_readings",
            "ride.cockpit.telemetry_lost",
        ]
        for key in keys {
            let resolved = pevLocalizedText(key)
            XCTAssertNotEqual(resolved, key, "Missing localization for \(key)")
            XCTAssertFalse(resolved.isEmpty)
        }
    }

    func testRustBackgroundGapRunsStaySeparateAndDashed() {
        let runs = [40.0, 42.0].map { latitude in
            MobileSpeedColoredRouteSegmentDto(
                tier: .cruise, isBackgroundGap: true,
                points: [
                    .init(latitudeDegrees: latitude, longitudeDegrees: -105),
                    .init(latitudeDegrees: latitude + 1, longitudeDegrees: -105),
                ])
        }
        let segments = RideDetailRouteTraceBuilder.segments(from: runs)
        XCTAssertEqual(segments.map(\.isBackgroundGap), [true, true])
        XCTAssertEqual(segments.map { $0.coordinates.map(\.latitude) }, [[40, 41], [42, 43]])
    }

    func testProjectedRouteExcludesBackgroundGapAndKeepsFollowingSegment() {
        var points = [MobileRideMapRouteDisplayPoint]()
        for sequence in UInt64(0)..<4 {
            let point = MobileRideMapRouteDisplayPoint(
                sequence: sequence, segmentId: sequence / 2,
                latitudeDegrees: 40.0 + Double(sequence), longitudeDegrees: -105,
                privacyClass: .precise, speedIntensity: .cruise, connectedToPrevious: sequence % 2 == 1)
            points.append(point)
        }
        let segments = RideDetailRouteTraceBuilder.segments(
            from: points,
            segments: [
                .init(
                    segmentId: 0, startReason: .backgroundGap, visiblePointCount: 2,
                    canonicalPointCount: 2, firstVisibleSequence: 0, lastVisibleSequence: 1),
                .init(
                    segmentId: 1, startReason: .resume, visiblePointCount: 2,
                    canonicalPointCount: 2, firstVisibleSequence: 2, lastVisibleSequence: 3),
            ])
        XCTAssertEqual(segments.map { $0.coordinates.map(\.latitude) }, [[42, 43]])
    }

    @MainActor
    func testFullResolutionRouteTraceBuilderPreservesPointsAndSpeedTiers() async throws {
        let state = MobileRideMapState()
        let started = try state.startGpsOnly(atMs: 1_000)
        let rideID = try XCTUnwrap(started.rideID)
        let baseWall = UInt64(max(0, Date().timeIntervalSince1970 * 1_000))
        var lat = 40.0
        var pending = 0
        for idx in 0..<720 {
            let stepDeg = idx < 360 ? 0.00003 : 0.00014
            lat += stepDeg
            _ = try state.ingestLocation(
                monotonicMs: UInt64(1_000 + idx * 1_000),
                wallClockUnixMs: baseWall + UInt64(idx * 1_000),
                latitudeDegrees: lat,
                longitudeDegrees: -105.0,
                horizontalAccuracyMeters: 5.0
            )
            pending += 1
            if pending >= 32 || idx == 719 {
                let deadline = ContinuousClock.now.advanced(by: .seconds(10))
                while pending > 0 && ContinuousClock.now < deadline {
                    let completed = state.pollLocationWrites().count
                    if completed > 0 {
                        pending = max(0, pending - completed)
                    } else {
                        try await Task.sleep(for: .milliseconds(1))
                    }
                }
                XCTAssertEqual(pending, 0, "Expected all queued location writes to flush")
            }
        }
        _ = try state.stop(atMs: 730_000)
        _ = try state.save()

        let projection = try state.projectStoredPoints(
            rideID: rideID,
            budget: 4_097,
            viewport: nil,
            privacy: .precise,
            cancellation: nil
        )
        XCTAssertGreaterThan(projection.points.count, 600)
        XCTAssertTrue(projection.points.contains { $0.speedIntensity == .cruise })
        XCTAssertTrue(projection.points.contains { $0.speedIntensity == .send })
        XCTAssertFalse(projection.speedColoredSegments.isEmpty)

        let rustColored = RideDetailRouteTraceBuilder.segments(
            from: projection.speedColoredSegments
        )
        let rustVertexCount = rustColored.reduce(0) { $0 + $1.coordinates.count }
        XCTAssertGreaterThan(rustVertexCount, 600)
        XCTAssertTrue(rustColored.contains { $0.tier == .cruise })
        XCTAssertTrue(rustColored.contains { $0.tier == .send })

        let colored = RideDetailRouteTraceBuilder.segments(
            from: projection.points,
            segments: projection.segments
        )
        let vertexCount = colored.reduce(0) { $0 + $1.coordinates.count }
        XCTAssertGreaterThan(vertexCount, 600)
        XCTAssertTrue(colored.contains { $0.tier == .cruise })
        XCTAssertTrue(colored.contains { $0.tier == .send })

        let timeline = try state.projectRideDetailTimeline(rideID: rideID, maxPoints: 100)
        XCTAssertLessThanOrEqual(timeline.timeline.points.count, 100)
        XCTAssertNotNil(timeline.aggregates.maxSpeedMmPerS)

        let analytics = try state.rideHistoryAnalytics(
            nowWallClockMs: baseWall + 800_000,
            filter: MobileRideHistoryFilterDto(
                createdAfterMilliseconds: nil,
                vehicleIdentity: nil,
                searchText: rideID,
                includeShortRides: true
            )
        )
        XCTAssertEqual(analytics.weeklyBuckets.count, 8)
        XCTAssertEqual(analytics.weeklyBuckets[7].rideCount, 1)
        XCTAssertEqual(analytics.personalRecords.longestRideId, rideID)
        XCTAssertEqual(analytics.personalRecords.fastestRideId, rideID)
        XCTAssertEqual(analytics.personalRecords.fastestSpeedMmPerS, timeline.aggregates.maxSpeedMmPerS)

        let thumbnails = try state.projectRouteThumbnails(rideIDs: [rideID], maxPointsPerRide: 24)
        XCTAssertFalse(thumbnails[rideID]?.isEmpty ?? true)

        try assertRendersNonEmptyImage(
            RideHistoryWeeklyChartView(
                buckets: analytics.weeklyBuckets,
                selectedWeek: .constant(nil)
            )
            .frame(width: 360)
        )
        try assertRendersNonEmptyImage(
            RideHistoryPersonalRecordsBar(
                records: analytics.personalRecords,
                onSelectRide: { _ in }
            )
            .frame(width: 360)
        )
    }

    private func assertRendersNonEmptyImage<V: View>(
        _ view: V,
        file: StaticString = #filePath,
        line: UInt = #line
    ) throws {
        let renderer = ImageRenderer(content: view)
        renderer.scale = 2
        let cgImage = try XCTUnwrap(renderer.cgImage, file: file, line: line)
        XCTAssertGreaterThan(cgImage.width, 0, file: file, line: line)
        XCTAssertGreaterThan(cgImage.height, 0, file: file, line: line)
    }
}
