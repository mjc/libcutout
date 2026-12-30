import CutoutMobileFFI
import Foundation
import SQLite3
import XCTest

@testable import CutoutMobile

private let vescReply: [UInt8] = [
    2, 20, 157, 7, 1, 2, 97, 98, 99, 49, 50, 51, 0, 117, 115, 101, 114, 104, 97, 115, 104,
    0, 38, 208, 3,
]

final class RideMapStateTests: XCTestCase {
    func testAsyncHistoryWriteMapsTerminalStorageErrorAndPreservesPolicy() async throws {
        let state = MobileRideMapState()
        let started = try await state.startGpsOnlyCommand(atMs: 1_000, musicHistoryPolicy: .opaqueItem)
        let rideID = try XCTUnwrap(started.rideID)
        var connection: OpaquePointer?
        XCTAssertEqual(sqlite3_open(MobileRideMapState.debugDatabasePath, &connection), SQLITE_OK)
        defer {
            sqlite3_exec(connection, "DROP TRIGGER reject_history_update", nil, nil, nil)
            sqlite3_close(connection)
            _ = try? state.stop(atMs: 2_000)
            _ = try? state.discard()
        }
        XCTAssertEqual(
            sqlite3_exec(
                connection,
                "CREATE TRIGGER reject_history_update BEFORE UPDATE ON ride_music_history WHEN NEW.ride_id = '\(rideID)' BEGIN SELECT RAISE(ABORT, 'history write denied'); END",
                nil, nil, nil), SQLITE_OK)

        do {
            try await state.setMusicHistoryPolicyAsync(.humanReadable)
            XCTFail("The rejected durable write must throw")
        } catch let MobileRideMapError.storageError(message) {
            XCTAssertEqual(message, "ride database storage failure")
        } catch {
            XCTFail("Expected the mapped storage error, received \(error)")
        }
        XCTAssertEqual(state.currentMusicHistoryPolicy(), .opaqueItem)
    }

    func testGpsOnlyCommandPublishesSavedMusicPolicyWithCreatedRide() async throws {
        for policy in [MobileMusicHistoryPolicyDto.disabled, .opaqueItem, .humanReadable] {
            let state = MobileRideMapState()
            let started = try await state.startGpsOnlyCommand(atMs: 1_000, musicHistoryPolicy: policy)

            XCTAssertEqual(started.state, .active)
            XCTAssertEqual(state.currentSnapshot()?.rideID, started.rideID)
            XCTAssertEqual(state.currentMusicHistoryPolicy(), policy)
            let history = try await state.currentMusicHistoryAsync()
            XCTAssertTrue(history?.events.isEmpty ?? true)
            switch policy {
            case .disabled: XCTAssertEqual(history?.status, .disabled)
            case .opaqueItem: XCTAssertEqual(history?.status, .redacted)
            case .humanReadable: XCTAssertEqual(history?.status, .available)
            }
        }
    }

    func testActiveSnapshotCarriesAsyncLocationRecordingToken() throws {
        let state = MobileRideMapState()

        let started = try state.startGpsOnly(atMs: 1_000)
        XCTAssertEqual(started.recordingToken?.rideId, started.rideID)
        XCTAssertNotNil(started.recordingToken)
        XCTAssertEqual(started.commandToken?.rideId, started.rideID)
        XCTAssertEqual(started.commandToken?.generation, started.recordingToken?.generation)

        let stopped = try state.stop(atMs: 2_000)
        XCTAssertNil(stopped.recordingToken)
        XCTAssertEqual(stopped.commandToken?.rideId, stopped.rideID)
        XCTAssertGreaterThan(
            try XCTUnwrap(stopped.commandToken?.generation),
            try XCTUnwrap(started.commandToken?.generation)
        )
    }

    func testSnapshotCarriesRustSelectedLocationRecoveryAction() async throws {
        let state = MobileRideMapState()
        let started = try state.startGpsOnly(atMs: 1_000)

        let denied = try state.observeLocationEnvironment(
            MobileRideMapLocationEnvironmentDto(
                authorization: .denied,
                servicesEnabled: true,
                temporarilyUnavailable: false
            ))

        XCTAssertEqual(denied.recoveryAction, .openSettings)
        XCTAssertEqual(
            state.currentSnapshot(atMs: 1_100)?.locationAcquisition?.recoveryAction,
            .openSettings
        )

        let paused = try await state.performLifecycleCommand(
            event: .pause, expected: try XCTUnwrap(started.commandToken), atMs: 1_200)
        XCTAssertEqual(
            paused.locationAcquisition?.recoveryAction,
            MobileRideMapLocationRecoveryActionDto.none
        )
    }

    func testLocationBatchOutcomeCarriesItsMatchingSnapshot() throws {
        let state = MobileRideMapState()
        let started = try state.startGpsOnly(atMs: 100)
        defer {
            _ = try? state.stop(atMs: 2_000)
            _ = try? state.discard()
        }
        let sample = MobilePhoneLocationSampleDto(
            wallClockUnixMs: 1_700_000_001_000,
            sourceTimestampUnixSeconds: nil,
            latitudeDegrees: 39.7392,
            longitudeDegrees: -104.9903,
            altitudeMeters: 1_600,
            horizontalAccuracyMeters: 4,
            verticalAccuracyMeters: nil,
            speedMetersPerSecond: nil,
            speedAccuracyMetersPerSecond: nil,
            courseDegrees: nil,
            courseAccuracyDegrees: nil
        )

        let outcomes = try state.ingestLocationBatchOutcomes(
            recordingToken: started.recordingToken,
            receiptMonotonicMs: 1_000,
            receiptWallClockUnixMs: 1_700_000_001_000,
            samples: [sample]
        )

        let pending = try XCTUnwrap(outcomes.first)
        XCTAssertEqual(outcomes.count, 1)
        XCTAssertNotNil(pending.requestID)
        XCTAssertEqual(pending.rideID, started.rideID)
        XCTAssertEqual(pending.snapshot.rideID, started.rideID)
        XCTAssertEqual(pending.snapshot.revision, started.revision)
        XCTAssertEqual(pending.snapshot.summary.pointCount, 0)
        guard case .pending = pending.decision else {
            return XCTFail("durable route admission should initially be pending, got \(pending.decision)")
        }

    }

    func testNativeLocationCallbackPersistsEveryPointAcrossRustWriteGroups() throws {
        let state = MobileRideMapState()
        let started = try state.startGpsOnly(atMs: 100)
        defer {
            _ = try? state.stop(atMs: 400_000)
            _ = try? state.discard()
        }
        let samples = (0..<322).map { index in
            MobilePhoneLocationSampleDto(
                wallClockUnixMs: 1_700_000_001_000 + UInt64(index) * 1_000,
                sourceTimestampUnixSeconds: nil,
                latitudeDegrees: 39.7392 + Double(index) * 0.00001,
                longitudeDegrees: -104.9903,
                altitudeMeters: 1_600,
                horizontalAccuracyMeters: 4,
                verticalAccuracyMeters: nil,
                speedMetersPerSecond: nil,
                speedAccuracyMetersPerSecond: nil,
                courseDegrees: nil,
                courseAccuracyDegrees: nil
            )
        }

        let outcomes = try state.ingestLocationCallbackOutcomes(
            recordingToken: started.recordingToken,
            receiptMonotonicMs: 323_000,
            receiptWallClockUnixMs: 1_700_000_323_000,
            samples: samples
        )
        let accepted = outcomes.filter {
            if case .accepted = $0.decision { return true }
            return false
        }
        XCTAssertEqual(accepted.count, samples.count)
        XCTAssertEqual(state.currentSnapshot(atMs: 323_000)?.summary.pointCount, 322)
        let points = try state.pointsAfter(afterCursor: nil, limit: 500).points
        XCTAssertEqual(points.count, 322)
        XCTAssertEqual(points.first?.monotonicMs, 1_000)
        XCTAssertEqual(points.last?.monotonicMs, 322_000)
    }

    func testOversizedLocationBatchMapsToTypedError() throws {
        let state = MobileRideMapState()
        let started = try state.startGpsOnly(atMs: 100)
        defer {
            _ = try? state.stop(atMs: 2_000)
            _ = try? state.discard()
        }
        let sample = MobilePhoneLocationSampleDto(
            wallClockUnixMs: 1_700_000_001_000,
            sourceTimestampUnixSeconds: nil,
            latitudeDegrees: 39.7392,
            longitudeDegrees: -104.9903,
            altitudeMeters: 1_600,
            horizontalAccuracyMeters: 4,
            verticalAccuracyMeters: nil,
            speedMetersPerSecond: nil,
            speedAccuracyMetersPerSecond: nil,
            courseDegrees: nil,
            courseAccuracyDegrees: nil
        )

        XCTAssertThrowsError(
            try state.ingestLocationBatchOutcomes(
                recordingToken: started.recordingToken,
                receiptMonotonicMs: 1_000,
                receiptWallClockUnixMs: 1_700_000_001_000,
                samples: Array(repeating: sample, count: 257)
            )
        ) { error in
            XCTAssertEqual(error as? MobileRideMapError, .locationBatchTooLarge)
        }
    }

    func testMusicHistoryProjectsRustRetentionAndObservationTime() throws {
        let state = MobileRideMapState()
        XCTAssertNil(state.currentMusicHistory())
        _ = try state.startGpsOnly(atMs: 1_000)
        XCTAssertEqual(state.currentMusicHistory()?.status, .missing)
        try state.setMusicHistoryPolicy(.humanReadable)
        let snapshot = MobileMusicSnapshotDto(
            provider: .spotify, sessionId: "session", state: .playing,
            item: MobileMusicItemDto(identifier: "track", title: "Song", artist: "Artist"),
            positionMilliseconds: 10, durationMilliseconds: 100, observedAtMs: 2_000,
            capabilities: MobileMusicCapabilitiesDto(
                previous: false, play: true, pause: true, next: true, openProvider: true)
        )
        XCTAssertEqual(
            try state.recordMusicEvent(
                snapshot: snapshot, kind: .play,
                monotonicAtMs: 3_000, wallClockAtMs: 1_700_000_003_000, clockUncertaintyMs: 5), .recorded)
        XCTAssertEqual(state.currentMusicHistory()?.events.first?.observedAtMs, 2_000)
        try state.setMusicHistoryPolicy(.opaqueItem)
        XCTAssertEqual(state.currentMusicHistory()?.status, .redacted)
        let redactedEvents = state.currentMusicEvents()
        XCTAssertEqual(redactedEvents.count, 1)
        XCTAssertEqual(redactedEvents.first?.itemIdentifier, "track")
        XCTAssertNil(redactedEvents.first?.title)
        XCTAssertNil(redactedEvents.first?.artist)
        try state.setMusicHistoryPolicy(.disabled)
        XCTAssertEqual(state.currentMusicHistory()?.status, .disabled)
        XCTAssertTrue(state.currentMusicEvents().isEmpty)
        _ = try state.stop(atMs: 4_000)
        _ = try state.discard()
        XCTAssertNil(state.currentMusicHistory())
    }

    func testStoredMusicHistoryAsyncUsesPollableRustQuery() async throws {
        let state = MobileRideMapState()
        _ = try state.startGpsOnly(atMs: 1_000)
        try state.setMusicHistoryPolicy(.humanReadable)
        let snapshot = MobileMusicSnapshotDto(
            provider: .spotify,
            sessionId: "session",
            state: .playing,
            item: MobileMusicItemDto(identifier: "track", title: "Song", artist: "Artist"),
            positionMilliseconds: 10,
            durationMilliseconds: 100,
            observedAtMs: 2_000,
            capabilities: MobileMusicCapabilitiesDto(
                previous: false, play: true, pause: true, next: true, openProvider: true)
        )
        _ = try state.recordMusicEvent(
            snapshot: snapshot,
            kind: .play,
            monotonicAtMs: 3_000,
            wallClockAtMs: 1_700_000_003_000,
            clockUncertaintyMs: 5
        )
        let rideID = try XCTUnwrap(state.currentSnapshot()?.rideID)

        let history = try await state.storedMusicHistoryAsync(rideID: rideID)

        XCTAssertEqual(history.status, .available)
        XCTAssertEqual(history.events.map(\.title), ["Song"])
    }

    func testMusicHistoryPolicyIsProjectedFromRustAndResetsForNewRide() throws {
        let state = MobileRideMapState()

        XCTAssertEqual(state.currentMusicHistoryPolicy(), .disabled)
        _ = try state.startGpsOnly(atMs: 1_000)
        try state.setMusicHistoryPolicy(.humanReadable)
        XCTAssertEqual(state.currentMusicHistoryPolicy(), .humanReadable)

        _ = try state.stop(atMs: 2_000)
        _ = try state.save()
        _ = try state.startGpsOnly(atMs: 3_000)
        XCTAssertEqual(state.currentMusicHistoryPolicy(), .disabled)
    }

    func testDeletingStoredMusicHistoryPreservesRide() async throws {
        let state = MobileRideMapState()
        _ = try state.startGpsOnly(atMs: 1_000)
        try state.setMusicHistoryPolicy(.humanReadable)
        let snapshot = MobileMusicSnapshotDto(
            provider: .appleMusic,
            sessionId: "session",
            state: .playing,
            item: MobileMusicItemDto(
                identifier: "track-1",
                title: "Song",
                artist: "Artist"
            ),
            positionMilliseconds: nil,
            durationMilliseconds: nil,
            observedAtMs: 1_100,
            capabilities: MobileMusicCapabilitiesDto(
                previous: false,
                play: false,
                pause: true,
                next: true,
                openProvider: true
            )
        )
        XCTAssertEqual(
            try state.recordMusicEvent(
                snapshot: snapshot,
                kind: .play,
                monotonicAtMs: 1_100,
                wallClockAtMs: 1_700_000_000_000,
                clockUncertaintyMs: 5
            ),
            .recorded
        )

        let rideID = try state.stop(atMs: 2_000).rideID
        _ = try state.save()
        let beforeDelete = try await state.storedMusicHistoryAsync(rideID: rideID)
        XCTAssertEqual(beforeDelete.events.count, 1)

        try await state.deleteMusicHistoryAsync(rideID: rideID)

        let afterDelete = try await state.storedMusicHistoryAsync(rideID: rideID)
        XCTAssertTrue(afterDelete.events.isEmpty)
        XCTAssertEqual(try state.storedHistoryRide(rideID: rideID)?.rideID, rideID)
    }

    func testHistoryContextOverviewBudgetIsBounded() {
        XCTAssertEqual(
            MobileRideMapHistoryContextBudget.overview,
            MobileRideMapHistoryContextBudget(
                historyPageLimit: 50,
                maxRoutes: 8,
                perRouteBudget: 512,
                totalPointBudget: 4_096
            )
        )
        XCTAssertLessThanOrEqual(
            MobileRideMapHistoryContextBudget.overview.perRouteBudget
                * MobileRideMapHistoryContextBudget.overview.maxRoutes,
            MobileRideMapHistoryContextBudget.overview.totalPointBudget
        )
    }

    func testRouteProjectionPresenceDistinguishesEmptyRideFromEmptyViewport() {
        let emptyRide = MobileRideMapRouteProjection(
            points: [],
            segments: [],
            sourcePointCount: 0,
            sourceSegmentCount: 0,
            candidatePointCount: 0,
            candidateSegmentCount: 0,
            displayedSegmentCount: 0,
            backgroundGapCount: 0,
            presence: .emptyRide
        )
        let emptyViewport = MobileRideMapRouteProjection(
            points: [],
            segments: [],
            sourcePointCount: 2,
            sourceSegmentCount: 1,
            candidatePointCount: 0,
            candidateSegmentCount: 0,
            displayedSegmentCount: 0,
            backgroundGapCount: 0,
            presence: .emptyViewport
        )

        XCTAssertEqual(emptyRide.presence, .emptyRide)
        XCTAssertEqual(emptyViewport.presence, .emptyViewport)
    }

    func testHistoryContextProjectionStoresOnlyBoundedRouteProjections() {
        let route = MobileRideMapHistoryContextRoute(
            rideID: "ride-1",
            projection: MobileRideMapRouteProjection(
                points: [],
                segments: [],
                sourcePointCount: 2_000,
                sourceSegmentCount: 2,
                candidatePointCount: 512,
                candidateSegmentCount: 1,
                displayedSegmentCount: 1,
                backgroundGapCount: 0,
                canonicalStartSequence: 0,
                canonicalEndSequence: 1_999,
                canonicalStartVisible: false,
                canonicalEndVisible: false,
                presence: .visible
            )
        )
        let context = MobileRideMapHistoryContextProjection(
            routes: [route],
            sourceHistoryRouteCount: 8,
            contextRouteCount: 1,
            totalDisplayPointCount: 512,
            routesOmittedByBudget: true,
            historyPageHasMore: true
        )

        XCTAssertEqual(context.routes.map(\.rideID), ["ride-1"])
        XCTAssertEqual(context.totalDisplayPointCount, 512)
        XCTAssertTrue(context.routesOmittedByBudget)
        XCTAssertTrue(context.historyPageHasMore)
    }

    func testHistoryContextProjectionExcludesSelectedRideAndUsesRustBudget() async throws {
        let state = MobileRideMapState()
        let fixtureStartMs: UInt64 = 4_000_000_000_000
        _ = try state.startGpsOnly(atMs: fixtureStartMs)
        _ = await settle(
            state,
            try state.ingestLocation(
                monotonicMs: fixtureStartMs + 1,
                wallClockUnixMs: 1_700_000_000_101,
                latitudeDegrees: 39.7392,
                longitudeDegrees: -104.9903,
                horizontalAccuracyMeters: 4
            ))
        _ = try state.stop(atMs: fixtureStartMs + 100)
        _ = try state.save()

        _ = try state.startGpsOnly(atMs: fixtureStartMs + 200)
        _ = await settle(
            state,
            try state.ingestLocation(
                monotonicMs: fixtureStartMs + 201,
                wallClockUnixMs: 1_700_000_000_301,
                latitudeDegrees: 39.7393,
                longitudeDegrees: -104.9902,
                horizontalAccuracyMeters: 4
            ))
        let selectedRideID = try state.stop(atMs: fixtureStartMs + 300).rideID
        _ = try state.save()

        let projection = try state.projectStoredHistoryContext(
            filter: MobileRideHistoryFilterDto(
                createdAfterMilliseconds: nil,
                vehicleIdentity: nil,
                searchText: nil,
                includeShortRides: true
            ),
            selectedRideID: selectedRideID,
            budget: MobileRideMapHistoryContextBudget(
                historyPageLimit: 50,
                maxRoutes: 1,
                perRouteBudget: 1,
                totalPointBudget: 1
            )
        )

        XCTAssertLessThanOrEqual(projection.routes.count, 1)
        XCTAssertFalse(projection.routes.contains { $0.rideID == selectedRideID })
        XCTAssertGreaterThanOrEqual(projection.contextRouteCount, UInt64(projection.routes.count))
        XCTAssertLessThanOrEqual(projection.totalDisplayPointCount, 1)
    }

    func testHistoricalVehicleDisplayNameAndFilterOptionsComeFromRustDeviceTable() throws {
        let database = try XCTUnwrap(MobileRideMapState.debugDatabase)
        // The convenience state finishes and discards any active debug ride left by an earlier
        // test before this test creates its durable history fixture.
        let state = MobileRideMapState()
        let platformIdentifier = "corebluetooth-history-\(UUID().uuidString)"

        let rideID = try state.startGpsOnly(atMs: 1_000).rideID
        try database.updateRideMapMetadata(
            id: MobileRideIdDto(bytes: withUnsafeBytes(of: UUID(uuidString: rideID)!) { Data($0) }),
            candidateVehicle: nil,
            associatedVehicle: platformIdentifier,
            associatedAtMilliseconds: 1_001,
            lastTelemetryAtMilliseconds: nil
        )
        try database.saveDeviceName(
            platformIdentifier: platformIdentifier,
            displayName: "NF2557",
            updatedAtMilliseconds: 1_001
        )
        _ = try state.stop(atMs: 2_000)
        _ = try state.save()

        let page = try database.listRidesFiltered(
            cursor: nil,
            filter: MobileRideHistoryFilterDto(
                createdAfterMilliseconds: nil,
                vehicleIdentity: platformIdentifier,
                searchText: nil,
                includeShortRides: true
            ),
            limit: 50
        )
        XCTAssertEqual(page.rides.first?.associatedVehicle, platformIdentifier)
        XCTAssertEqual(page.rides.first?.associatedVehicleName, "NF2557")
        XCTAssertTrue(
            try state.storedHistoryPage(cursor: nil, limit: 50).summaries.contains {
                $0.rideID == rideID
            },
            "The unfiltered library query continues to include short saved rides"
        )
        let options = try database.listRideHistoryVehicleOptions()
        XCTAssertTrue(
            options.contains(
                MobileRideHistoryVehicleOptionDto(
                    platformIdentifier: platformIdentifier,
                    displayName: "NF2557"
                )
            ))
    }

    // CutoutMobileTests and CutoutAppTests are separate test modules, so this
    // small durable-write waiter intentionally stays local to each target.
    private func settle(
        _ state: MobileRideMapState,
        _ decision: MobileRideMapDecisionDto
    ) async -> MobileRideMapDecisionDto {
        guard case .pending = decision else { return decision }
        let clock = ContinuousClock()
        let deadline = clock.now.advanced(by: .seconds(10))
        while clock.now < deadline, !Task.isCancelled {
            let outcomes = state.pollLocationWrites()
            if outcomes.count > 1 {
                XCTFail("one location admission produced multiple terminal outcomes")
            }
            if let terminal = outcomes.first {
                return terminal
            }
            try? await Task.sleep(for: .milliseconds(1))
        }
        XCTFail("timed out waiting for durable ride-map location outcome")
        return decision
    }

    private func settleAdmission(
        _ state: MobileRideMapState,
        _ admission: MobileRideMapConnectionAdmission
    ) async throws -> MobileRideMapSnapshotDto? {
        let clock = ContinuousClock()
        let deadline = clock.now.advanced(by: .seconds(10))
        while clock.now < deadline, !Task.isCancelled {
            switch try state.pollVerifiedConnectionAdmission(admission) {
            case .pending:
                try? await Task.sleep(for: .milliseconds(1))
            case .completed(let snapshot):
                return snapshot
            }
        }
        XCTFail("timed out waiting for verified ride-map admission")
        return nil
    }

    func testStorageUnavailableStateCannotCreateAnInMemoryRide() async {
        let state = MobileRideMapState(storageUnavailable: "database unavailable")

        XCTAssertEqual(state.currentMusicHistory()?.status, .unavailable)
        XCTAssertEqual(state.initializationError, .storageError("database unavailable"))
        XCTAssertNil(state.currentSnapshot())
        XCTAssertEqual(state.pollLocationWrites(), [.storageError(message: "database unavailable")])
        XCTAssertThrowsError(
            try state.startGpsOnly(atMs: 100)
        ) { error in
            XCTAssertEqual(error as? MobileRideMapError, .storageError("database unavailable"))
        }
        XCTAssertThrowsError(
            try state.ingestLocation(
                monotonicMs: 100,
                wallClockUnixMs: 1_700_000_000_100,
                latitudeDegrees: 39.7392,
                longitudeDegrees: -104.9903,
                horizontalAccuracyMeters: 4
            )
        ) { error in
            XCTAssertEqual(error as? MobileRideMapError, .storageError("database unavailable"))
        }
        XCTAssertThrowsError(
            try state.storedHistoryPage(cursor: nil, limit: 10)
        ) { error in
            XCTAssertEqual(error as? MobileRideMapError, .storageError("database unavailable"))
        }
        XCTAssertThrowsError(
            try state.storedHistoryRide(rideID: "missing")
        ) { error in
            XCTAssertEqual(error as? MobileRideMapError, .storageError("database unavailable"))
        }
        XCTAssertThrowsError(
            try state.storedPointsAfter(rideId: "missing", afterCursor: nil, limit: 10)
        ) { error in
            XCTAssertEqual(error as? MobileRideMapError, .storageError("database unavailable"))
        }
        do {
            try await state.deleteMusicHistoryAsync(rideID: "missing")
            XCTFail("expected storageError")
        } catch {
            XCTAssertEqual(error as? MobileRideMapError, .storageError("database unavailable"))
        }
    }

    func testMapStateReportsTypedAdmissionReasons() throws {
        let state = MobileRideMapState()

        do {
            let decision = try state.ingestLocation(
                monotonicMs: 1,
                wallClockUnixMs: 1_700_000_000_001,
                latitudeDegrees: 39.7392,
                longitudeDegrees: -104.9903,
                horizontalAccuracyMeters: 4
            )
            // A discarded debug snapshot remains addressable but is no longer
            // recordable; both representations are typed no-active outcomes.
            XCTAssertEqual(decision, .ignored(reason: .rideNotRecording))
        } catch {
            XCTAssertEqual(error as? MobileRideMapError, .noActiveRide)
        }

        _ = try state.startGpsOnly(atMs: 100)
        _ = try state.ingestLocation(
            monotonicMs: 100,
            wallClockUnixMs: 1_700_000_000_100,
            latitudeDegrees: 39.7392,
            longitudeDegrees: -104.9903,
            horizontalAccuracyMeters: 4
        )
        XCTAssertEqual(
            try state.ingestLocation(
                monotonicMs: 100,
                wallClockUnixMs: 1_700_000_000_100,
                latitudeDegrees: 39.7392,
                longitudeDegrees: -104.9903,
                horizontalAccuracyMeters: 4
            ),
            .ignored(reason: .duplicateLocation)
        )
        XCTAssertEqual(
            try state.ingestLocation(
                monotonicMs: 99,
                wallClockUnixMs: 1_700_000_000_099,
                latitudeDegrees: 39.7393,
                longitudeDegrees: -104.9902,
                horizontalAccuracyMeters: 4
            ),
            .rejected(reason: .timestampOutOfOrder)
        )
        XCTAssertEqual(
            try state.ingestLocation(
                monotonicMs: 102,
                wallClockUnixMs: 1_700_000_000_102,
                latitudeDegrees: 39.7393,
                longitudeDegrees: -104.9902,
                horizontalAccuracyMeters: 100_001
            ),
            .rejected(reason: .accuracyTooLow)
        )
    }

    func testMapStateRejectsStaleTelemetryWithoutReassigningAnOpenRide() async throws {
        let state = MobileRideMapState()
        let connectionState = CutoutSessionStateHandle()
        _ = try state.startGpsOnly(atMs: 100)

        func verify(_ identifier: String, atMs: UInt64) throws -> ConnectionAttemptToken {
            let token = try XCTUnwrap(
                connectionState.beginConnectionAttempt(platformIdentifier: identifier, nowMs: atMs).token
            )
            _ = connectionState.connectionLinkEstablished(token: token)
            _ = connectionState.observeConnectionNotification(token: token, bytes: Data(vescReply))
            _ = connectionState.resolveDeviceSession(
                token: token,
                identificationComplete: false,
                nowMs: atMs + 1
            )
            return token
        }

        let firstToken = try verify("pev-1", atMs: 100)
        let firstAdmission = try state.beginVerifiedConnectionAdmission(
            connectionState: connectionState,
            token: firstToken,
            atMs: 200
        )
        let firstResult = try await settleAdmission(state, firstAdmission)
        let first = try XCTUnwrap(firstResult)
        XCTAssertEqual(first.associatedVehicle, "pev-1")
        XCTAssertEqual(
            try state.observeTelemetryForVerifiedConnection(
                connectionState: connectionState,
                token: firstToken,
                atMs: 200,
                speedObservation: nil
            ),
            .observed
        )

        let secondToken = try verify("pev-2", atMs: 300)
        let secondAdmission = try state.beginVerifiedConnectionAdmission(
            connectionState: connectionState,
            token: secondToken,
            atMs: 300
        )
        let secondResult = try await settleAdmission(state, secondAdmission)
        let second = try XCTUnwrap(secondResult)
        XCTAssertEqual(first.rideID, second.rideID)
        XCTAssertEqual(second.associatedVehicle, "pev-1")
        XCTAssertThrowsError(
            try state.observeTelemetryForVerifiedConnection(
                connectionState: connectionState,
                token: firstToken,
                atMs: 400,
                speedObservation: nil
            )
        ) { error in
            XCTAssertEqual(error as? MobileRideMapError, .staleConnection)
        }
        XCTAssertEqual(
            try state.observeTelemetryForVerifiedConnection(
                connectionState: connectionState,
                token: secondToken,
                atMs: 500,
                speedObservation: nil
            ),
            .notAssociated
        )
    }

    func testMapStateKeepsLifecycleAndRouteProjectionTyped() async throws {
        let state = MobileRideMapState()

        let connectionState = CutoutSessionStateHandle()
        let token = try XCTUnwrap(
            connectionState.beginConnectionAttempt(platformIdentifier: "pev-1", nowMs: 150).token
        )
        _ = connectionState.connectionLinkEstablished(token: token)
        _ = connectionState.observeConnectionNotification(token: token, bytes: Data(vescReply))
        _ = connectionState.resolveDeviceSession(token: token, identificationComplete: true, nowMs: 200)
        let initialAdmission = try await settleAdmission(
            state,
            try state.beginVerifiedConnectionAdmission(
                connectionState: connectionState,
                token: token,
                atMs: 200
            )
        )
        XCTAssertNil(initialAdmission)
        _ = try state.startGpsOnly(atMs: 100)
        XCTAssertEqual(
            state.currentSnapshot(atMs: 1_100)?.summary.durationMilliseconds,
            1_000
        )
        let decision = await settle(
            state,
            try state.ingestLocation(
                monotonicMs: 100,
                wallClockUnixMs: 1_700_000_000_100,
                latitudeDegrees: 39.7392,
                longitudeDegrees: -104.9903,
                horizontalAccuracyMeters: 4
            ))
        _ = try await settleAdmission(
            state,
            try state.beginVerifiedConnectionAdmission(
                connectionState: connectionState,
                token: token,
                atMs: 200
            ))

        guard case .accepted(let point) = decision else {
            return XCTFail("expected the location to be admitted")
        }
        let secondDecision = await settle(
            state,
            try state.ingestLocation(
                monotonicMs: 2_000,
                wallClockUnixMs: 1_700_000_002_000,
                latitudeDegrees: 39.7393,
                longitudeDegrees: -104.9902,
                horizontalAccuracyMeters: 4
            ))
        XCTAssertEqual(
            secondDecision,
            .accepted(
                point: MobileRideMapPointDto(
                    sequence: 1,
                    segmentId: 0,
                    startReason: .initial,
                    latitudeDegrees: 39.7393,
                    longitudeDegrees: -104.9902,
                    wallClockUnixMs: 1_700_000_002_000,
                    monotonicMs: 2_000,
                    horizontalAccuracyMeters: 4,
                    telemetryState: .associatedNoTelemetry
                )
            )
        )
        let stopped = try state.stop(atMs: 2_000)
        XCTAssertEqual(stopped.state, .stopped)
        XCTAssertEqual(point.sequence, 0)
        XCTAssertEqual(stopped.summary.pointCount, 2)
        let firstBatch = try state.pointsAfter(afterCursor: nil, limit: 1)
        XCTAssertEqual(firstBatch.points.count, 1)
        XCTAssertEqual(firstBatch.nextCursor, 0)
        XCTAssertTrue(firstBatch.hasMore)
        XCTAssertEqual(firstBatch.points.first?.startReason, .initial)
        XCTAssertEqual(
            try state.pointsAfter(afterCursor: firstBatch.nextCursor, limit: 10).points.map(\.sequence),
            [1]
        )
        XCTAssertEqual(
            try state.pointsAfter(
                afterCursor: firstBatch.nextCursor,
                limit: 10
            ).points.first?.startReason,
            .initial
        )
        XCTAssertEqual(try state.save().state, .saved)
    }

    func testMapStateProjectsBoundedLiveRouteAndRejectsInvalidBudget() async throws {
        let state = MobileRideMapState()
        _ = try state.startGpsOnly(atMs: 1_000)
        for (monotonicMs, latitudeDegrees) in [
            (1_001, 40.0),
            (2_001, 40.0001),
            (3_001, 40.0002),
            (4_001, 40.0003),
        ] {
            _ = await settle(
                state,
                try state.ingestLocation(
                    monotonicMs: UInt64(monotonicMs),
                    wallClockUnixMs: 1_700_000_000_000 + UInt64(monotonicMs),
                    latitudeDegrees: latitudeDegrees,
                    longitudeDegrees: -105.0,
                    horizontalAccuracyMeters: 3
                ))
        }

        let projection = try state.projectPoints(
            budget: 2,
            viewport: MobileGeoBoundsDto(
                minimumLatitudeDegrees: 40.0,
                maximumLatitudeDegrees: 40.0002,
                minimumLongitudeDegrees: -105.0,
                maximumLongitudeDegrees: -105.0
            ),
            privacy: .grid(e7: 1_000)
        )
        XCTAssertEqual(projection.sourcePointCount, 4)
        XCTAssertEqual(projection.sourceSegmentCount, 1)
        XCTAssertEqual(projection.candidatePointCount, 3)
        XCTAssertEqual(projection.candidateSegmentCount, 1)
        XCTAssertEqual(projection.displayedSegmentCount, 1)
        XCTAssertTrue(projection.pointsOmittedByBudget)
        XCTAssertFalse(projection.segmentsOmittedByBudget)
        XCTAssertEqual(projection.points.map(\.sequence), [0, 2])
        XCTAssertEqual(projection.points.map(\.privacyClass), [.gridRedacted, .gridRedacted])
        XCTAssertEqual(projection.points.map(\.latitudeDegrees), [40.0, 40.0002])
        XCTAssertEqual(projection.backgroundGapCount, 0)

        XCTAssertThrowsError(try state.projectPoints(budget: 0)) { error in
            XCTAssertEqual(error as? MobileRideMapError, .invalidRouteProjection)
        }
    }

    func testMapStateProjectsCanonicalBackgroundGapCount() async throws {
        let state = MobileRideMapState()
        _ = try state.startGpsOnly(atMs: 1_000)

        for (monotonicMs, latitudeDegrees) in [
            (1_001, 40.0),
            (40_001, 40.0001),
        ] {
            _ = await settle(
                state,
                try state.ingestLocation(
                    monotonicMs: UInt64(monotonicMs),
                    wallClockUnixMs: 1_700_000_000_000 + UInt64(monotonicMs),
                    latitudeDegrees: latitudeDegrees,
                    longitudeDegrees: -105.0,
                    horizontalAccuracyMeters: 3
                ))
        }

        let projection = try state.projectPoints(budget: 8)
        XCTAssertEqual(projection.backgroundGapCount, 1)
        XCTAssertEqual(projection.sourceSegmentCount, 2)
        XCTAssertEqual(projection.segments.map(\.startReason), [.initial, .backgroundGap])
    }

    func testLiveProjectionCancellationIsTypedAndLeavesCompatibilityPathUsable() async throws {
        let state = MobileRideMapState()
        _ = try state.startGpsOnly(atMs: 1_000)
        _ = await settle(
            state,
            try state.ingestLocation(
                monotonicMs: 1_001,
                wallClockUnixMs: 1_700_000_001_001,
                latitudeDegrees: 40,
                longitudeDegrees: -105,
                horizontalAccuracyMeters: 3
            ))

        let cancellation = MobileLiveRideMapProjectionCancellation()
        cancellation.cancel()
        XCTAssertThrowsError(
            try state.projectPoints(budget: 1, cancellation: cancellation)
        ) { error in
            XCTAssertEqual(error as? MobileRideMapError, .cancelled)
        }
        XCTAssertEqual(try state.projectPoints(budget: 1).points.count, 1)
        _ = try state.discard()
    }

    func testStoredProjectionHonorsRustCancellationToken() async throws {
        let state = MobileRideMapState()
        _ = try state.startGpsOnly(atMs: 1_000)
        _ = await settle(
            state,
            try state.ingestLocation(
                monotonicMs: 1_001,
                wallClockUnixMs: 1_700_000_001_001,
                latitudeDegrees: 40,
                longitudeDegrees: -105,
                horizontalAccuracyMeters: 3
            ))
        let rideID = try state.stop(atMs: 2_000).rideID
        _ = try state.save()

        let storedPage = try state.storedPointsAfter(rideId: rideID, afterCursor: nil, limit: 10)
        XCTAssertEqual(storedPage.points.first?.startReason, .initial)

        let cancellation = MobileRideMapProjectionCancellation()
        cancellation.cancel()
        XCTAssertThrowsError(
            try state.projectStoredPoints(
                rideID: rideID,
                budget: 1,
                cancellation: cancellation
            )
        ) { error in
            XCTAssertEqual(error as? MobileRideMapError, .cancelled)
        }
    }

    func testStoredProjectionUsesRustBoundedRouteContract() async throws {
        let state = MobileRideMapState()
        _ = try state.startGpsOnly(atMs: 1_000)

        for (offset, latitudeDegrees) in [
            (1_001, 40.0),
            (2_001, 40.0001),
            (3_001, 40.0002),
            (4_001, 40.0003),
        ] {
            _ = await settle(
                state,
                try state.ingestLocation(
                    monotonicMs: UInt64(offset),
                    wallClockUnixMs: 1_700_000_000_000 + UInt64(offset),
                    latitudeDegrees: latitudeDegrees,
                    longitudeDegrees: -105.0,
                    horizontalAccuracyMeters: 3
                ))
        }

        let rideID = try state.stop(atMs: 4_001).rideID
        _ = try state.save()

        let projection = try state.projectStoredPoints(rideID: rideID, budget: 2)

        XCTAssertEqual(projection.sourcePointCount, 4)
        XCTAssertLessThanOrEqual(projection.points.count, 2)
        XCTAssertEqual(projection.points.first?.sequence, 0)
        XCTAssertEqual(projection.points.last?.sequence, 3)
        XCTAssertEqual(projection.canonicalStartSequence, 0)
        XCTAssertEqual(projection.canonicalEndSequence, 3)
        XCTAssertTrue(projection.pointsOmittedByBudget)
    }

    func testCurrentRouteProjectionRetainsTheDurableRouteAfterLiveUpdates() async throws {
        let state = MobileRideMapState()
        _ = try state.startGpsOnly(atMs: 1_000)

        for (offset, latitudeDegrees) in [
            (1_001, 40.0),
            (2_001, 40.0001),
            (3_001, 40.0002),
            (4_001, 40.0003),
        ] {
            _ = await settle(
                state,
                try state.ingestLocation(
                    monotonicMs: UInt64(offset),
                    wallClockUnixMs: 1_700_000_000_000 + UInt64(offset),
                    latitudeDegrees: latitudeDegrees,
                    longitudeDegrees: -105.0,
                    horizontalAccuracyMeters: 3
                ))
        }

        let projection = try state.projectCurrentRoutePoints(budget: 2)

        XCTAssertEqual(projection.sourcePointCount, 4)
        XCTAssertEqual(projection.canonicalStartSequence, 0)
        XCTAssertEqual(projection.canonicalEndSequence, 3)
        XCTAssertEqual(projection.points.first?.sequence, 0)
        XCTAssertEqual(projection.points.last?.sequence, 3)
    }

    func testMapStatePointsAfterReturnsTheCompleteRustPagedSequence() async throws {
        let state = MobileRideMapState()
        _ = try state.startGpsOnly(atMs: 1_000)
        // Checkpoint once per Rust write queue, including the final partial batch.
        let batchSize = 64
        for start in stride(from: 0, to: 4_097, by: batchSize) {
            let offsets = start..<min(start + batchSize, 4_097)
            for offset in offsets {
                let monotonicMs = UInt64(1_001 + offset)
                // One E7 coordinate unit per millisecond keeps distinct points at about 11 m/s.
                let decision = try state.ingestLocation(
                    monotonicMs: monotonicMs,
                    wallClockUnixMs: 1_700_000_000_000 + monotonicMs,
                    latitudeDegrees: 40.0 + Double(offset) * 0.0000001,
                    longitudeDegrees: -105.0,
                    horizontalAccuracyMeters: 3
                )
                guard case .pending = decision else { return XCTFail("Point \(offset) returned \(decision)") }
            }
            let outcomes = try await state.checkpoint()
            XCTAssertEqual(outcomes.count, offsets.count)
            for outcome in outcomes {
                guard case .accepted = outcome.decision else { return XCTFail("Write returned \(outcome.decision)") }
            }
        }

        var points: [MobileRideMapPointDto] = []
        var cursor: UInt64?
        var hasMore = true
        for _ in 0..<9 {
            let page = try state.pointsAfter(afterCursor: cursor, limit: 500)
            points.append(contentsOf: page.points)
            guard page.hasMore else {
                hasMore = false
                break
            }
            guard let nextCursor = page.nextCursor, nextCursor > (cursor ?? 0) else {
                XCTFail("a paged response with more data must advance its cursor")
                hasMore = false
                break
            }
            cursor = nextCursor
        }

        XCTAssertFalse(hasMore, "the expected 4,097 points must fit in nine 500-point pages")
        XCTAssertEqual(points.map(\.sequence), Array(0...4_096))
        XCTAssertEqual(points.first?.startReason, .initial)
    }

    func testStaticLocationsAdvanceObservationWithoutAddingPointsOrCreatingAGap() async throws {
        let state = MobileRideMapState()
        _ = try state.startGpsOnly(atMs: 1_000)
        _ = await settle(
            state,
            try state.ingestLocation(
                monotonicMs: 1_000,
                wallClockUnixMs: 1_700_000_001_000,
                latitudeDegrees: 40.0,
                longitudeDegrees: -105.0,
                horizontalAccuracyMeters: 3
            ))

        for second in 2...41 {
            let monotonicMs = UInt64(second) * 1_000
            XCTAssertEqual(
                try state.ingestLocation(
                    monotonicMs: monotonicMs,
                    wallClockUnixMs: 1_700_000_000_000 + monotonicMs,
                    latitudeDegrees: 40.0,
                    longitudeDegrees: -105.0,
                    horizontalAccuracyMeters: 3
                ),
                .ignored(reason: .duplicateLocation)
            )
        }

        let stationary = try XCTUnwrap(state.currentSnapshot(atMs: 41_000))
        XCTAssertEqual(stationary.summary.pointCount, 1)
        XCTAssertEqual(stationary.summary.durationMilliseconds, 40_000)
        _ = await settle(
            state,
            try state.ingestLocation(
                monotonicMs: 42_000,
                wallClockUnixMs: 1_700_000_042_000,
                latitudeDegrees: 40.00001,
                longitudeDegrees: -105.0,
                horizontalAccuracyMeters: 3
            ))

        let points = try state.pointsAfter(afterCursor: nil, limit: 10).points
        XCTAssertEqual(points.map(\.sequence), [0, 1])
        XCTAssertEqual(points.map(\.segmentId), [0, 0])
        XCTAssertEqual(try state.projectCurrentRoutePoints(budget: 10).backgroundGapCount, 0)
    }

}
