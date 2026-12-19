use std::io::{Seek, SeekFrom, Write};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[path = "ride_session_marker_tests.rs"]
mod ride_session_marker_tests;

#[path = "storage/phone_control_preferences_tests.rs"]
mod phone_control_preferences_tests;

#[path = "storage/phone_drive_evidence_tests.rs"]
mod phone_drive_evidence_tests;

#[path = "storage/ride_analytics_tests.rs"]
mod ride_analytics_tests;

#[path = "storage/ride_display_tests.rs"]
mod ride_display_tests;

#[path = "storage/garage_tests.rs"]
mod garage_tests;

use crate::{
    CaptureMetadata as LiveCaptureMetadata, CaptureWriteOutcome, CaptureWriter as LiveCaptureWriter,
};
use cutout_core::{
    GattChannel, MonotonicTimestamp, PevcapCapture, PevcapEncoding, PevcapHeader,
    PevcapLocationSample, PevcapNativeWriteId, PevcapPhoneLocation, PevcapRecord,
    PevcapWriteDisposition, PevcapWriteReceipt, RawTelemetryReadback, RequestTarget,
    VescControllerId, WallClockUnixTimestamp, WriteMode,
};
use cutout_music::{
    MusicEventTiming, MusicHistoryPolicy, MusicHistoryState, MusicProvider, MusicRideEvent,
    MusicRideEventKind,
};
use cutout_ride_maps::{
    Coordinate, LocationAdmission, LocationSample, LocationSource, MAX_GAP_MILLISECONDS,
    MonotonicMilliseconds, MovingTimeAvailability, MovingTimeObservation, MovingTimeSource,
    RideAppPresence, RideAppPresenceOrder, RideEvent, RideInactivityEvidence, RouteDisplayBudget,
    RoutePrivacyGridE7, RoutePrivacyPolicy, RouteTelemetryState, RouteViewport, VehicleIdentity,
    WallClockUnixMilliseconds,
};
use rusqlite::{Connection, OptionalExtension};

use cutout_ride_maps::{RideLifecycleState, RideMapSegmentId, RideSegmentStartReason};

use super::{
    BmsVoltageSampleRecord, GeoBounds, HistoryContextBudget, LiveCaptureEventKind, LiveCaptureId,
    LiveCaptureIntegrity, LiveCaptureLocationAdmission, LiveCaptureLocationObservation,
    LiveCaptureLocationValidation, LiveCaptureState, LocationQueueMode, PevcapImportOutcome,
    PevcapImportPreview, PevcapImportWarning, PhoneAlarmPreferencesRecord, QueryLimit,
    RideDatabase, RideHistoryDistanceFilter, RideHistoryQuery, RideId, RideLocationCheckpoint,
    RideLocationObservationCheckpoint, RideMotionObservation, RideRecord, RideSource,
    RouteProjectionCancellation, StorageError, StoredPevcapCapture,
    VerifiedConnectionLifecycleMutation, VerifiedConnectionRideMetadata,
    VerifiedConnectionRideTarget, VoltageSagModelRecord, normalize_device_display_name,
};

static TEST_LOCK: Mutex<()> = Mutex::new(());
const LEGACY_NORMALIZATION_RECORDS: u64 = 130;
const PHYSICAL_DEDUP_RECORDS: u64 = 256;

#[test]
fn ride_inactivity_evidence_orders_events_survives_reopen_and_ignores_gps() {
    let _guard = test_guard();
    let path = music_test_path();
    let database = RideDatabase::open(&path).unwrap();
    let ride = database
        .create_started_live_ride(1_700_000_000_000, 1_000, None)
        .unwrap();

    let background_at = WallClockUnixMilliseconds::new(1_700_000_000_100);
    let first = database
        .observe_ride_app_presence(
            ride,
            RideAppPresenceOrder::new(1).unwrap(),
            RideAppPresence::Background,
            background_at,
        )
        .unwrap();
    assert_eq!(first.presence_observed_at(), Some(background_at));
    assert_eq!(first.app_inactive_since(), Some(background_at));

    // Receipt order, not wall-clock order, owns lifecycle ordering when the clock moves back.
    let repeated_background = WallClockUnixMilliseconds::new(1_700_000_000_050);
    let second = database
        .observe_ride_app_presence(
            ride,
            RideAppPresenceOrder::new(2).unwrap(),
            RideAppPresence::Background,
            repeated_background,
        )
        .unwrap();
    assert_eq!(second.presence_observed_at(), Some(repeated_background));
    assert_eq!(second.app_inactive_since(), Some(background_at));

    let stale_foreground = WallClockUnixMilliseconds::new(1_700_000_000_150);
    assert_eq!(
        database
            .observe_ride_app_presence(
                ride,
                RideAppPresenceOrder::new(2).unwrap(),
                RideAppPresence::Foreground,
                stale_foreground,
            )
            .unwrap(),
        second
    );

    let verified_device_at = WallClockUnixMilliseconds::new(1_700_000_000_300);
    let third = database
        .observe_verified_device_seen(ride, verified_device_at)
        .unwrap();
    assert_eq!(third.app_inactive_since(), Some(background_at));
    assert_eq!(third.last_verified_device_seen(), Some(verified_device_at));
    assert_eq!(
        database
            .observe_verified_device_seen(ride, WallClockUnixMilliseconds::new(1_700_000_000_250),)
            .unwrap(),
        third
    );

    let sample = LocationSample::new(
        Coordinate::from_degrees(40.0, -105.0).unwrap(),
        2_000,
        1_700_000_004_000,
        None,
        LocationSource::Live,
    );
    assert_eq!(
        database.append_location(ride, sample).unwrap(),
        LocationAdmission::Accepted
    );
    assert_eq!(
        database.ride_inactivity_evidence(ride).unwrap(),
        Some(third)
    );

    database.shutdown().unwrap();
    let reopened = RideDatabase::open(&path).unwrap();
    assert_eq!(
        reopened.ride_inactivity_evidence(ride).unwrap(),
        Some(third)
    );
    let snapshot = reopened
        .queue_restore_snapshot()
        .unwrap()
        .wait_result()
        .unwrap();
    assert_eq!(snapshot.ride().map(RideRecord::id), Some(ride));
    assert_eq!(snapshot.inactivity_evidence(), Some(&third));
    reopened.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn ride_inactivity_evidence_is_scoped_to_ride_and_cascades_on_delete() {
    let _guard = test_guard();
    let path = music_test_path();
    let database = RideDatabase::open(&path).unwrap();
    let first_ride = database
        .create_started_live_ride(1_700_000_000_000, 1_000, None)
        .unwrap();
    let second_ride = database
        .create_started_live_ride(1_700_000_000_001, 1_001, None)
        .unwrap();
    let first_seen = WallClockUnixMilliseconds::new(1_700_000_000_100);
    let second_seen = WallClockUnixMilliseconds::new(1_700_000_000_200);
    let first_evidence = database
        .observe_ride_app_presence(
            first_ride,
            RideAppPresenceOrder::new(1).unwrap(),
            RideAppPresence::Background,
            first_seen,
        )
        .unwrap();
    let second_evidence = database
        .observe_ride_app_presence(
            second_ride,
            RideAppPresenceOrder::new(1).unwrap(),
            RideAppPresence::Background,
            second_seen,
        )
        .unwrap();
    assert_ne!(first_evidence, second_evidence);
    assert_eq!(
        database.ride_inactivity_evidence(first_ride).unwrap(),
        Some(first_evidence)
    );
    assert_eq!(
        database.ride_inactivity_evidence(second_ride).unwrap(),
        Some(second_evidence)
    );

    database.shutdown().unwrap();
    let connection = Connection::open(&path).unwrap();
    connection
        .pragma_update(None, "foreign_keys", true)
        .unwrap();
    connection
        .execute(
            "DELETE FROM rides WHERE id = ?1",
            [first_ride.uuid().to_string()],
        )
        .unwrap();
    let evidence_count: u64 = connection
        .query_row(
            "SELECT COUNT(*) FROM ride_inactivity_evidence WHERE ride_id = ?1",
            [first_ride.uuid().to_string()],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(evidence_count, 0);
    let retained: (Option<i64>, Option<i64>) = connection
        .query_row(
            "SELECT presence_observed_at_ms, app_inactive_since_ms
             FROM ride_inactivity_evidence WHERE ride_id = ?1",
            [second_ride.uuid().to_string()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(retained, (Some(1_700_000_000_200), Some(1_700_000_000_200)));
    drop(connection);
    let _ = std::fs::remove_file(path);
}

#[test]
fn accepted_location_persists_ride_inactivity_snapshot_in_the_same_write() {
    let _guard = test_guard();
    let path = music_test_path();
    let database = RideDatabase::open(&path).unwrap();
    let ride = database
        .create_started_live_ride(1_700_000_000_000, 1_000, None)
        .unwrap();
    let mut evidence = RideInactivityEvidence::default();
    let background_at = WallClockUnixMilliseconds::new(1_700_000_000_100);
    assert!(evidence.observe_app_presence(
        RideAppPresenceOrder::new(1).unwrap(),
        RideAppPresence::Background,
        background_at,
    ));
    let sample = LocationSample::new(
        Coordinate::from_degrees(40.0, -105.0).unwrap(),
        2_000,
        1_700_000_000_200,
        None,
        LocationSource::Live,
    );

    let result = database
        .queue_location_with_checkpoint(
            ride,
            sample,
            RideMapSegmentId::new(0),
            RideSegmentStartReason::Initial,
            RouteTelemetryState::GpsOnly,
            RideLocationCheckpoint::new(None, None, evidence),
            LocationQueueMode::Bounded,
        )
        .unwrap()
        .wait_result()
        .unwrap()
        .unwrap();

    assert_eq!(result.admission(), LocationAdmission::Accepted);
    assert_eq!(
        database.ride_inactivity_evidence(ride).unwrap(),
        Some(evidence)
    );

    assert_duplicate_location_keeps_evidence(&database, ride, sample, evidence);

    let foreground = database
        .observe_ride_app_presence(
            ride,
            RideAppPresenceOrder::new(2).unwrap(),
            RideAppPresence::Foreground,
            WallClockUnixMilliseconds::new(1_700_000_000_250),
        )
        .unwrap();
    let later_sample = LocationSample::new(
        Coordinate::from_degrees(40.0001, -105.0001).unwrap(),
        3_000,
        1_700_000_000_300,
        None,
        LocationSource::Live,
    );
    let stale_context_result = database
        .queue_location_with_checkpoint(
            ride,
            later_sample,
            RideMapSegmentId::new(0),
            RideSegmentStartReason::Initial,
            RouteTelemetryState::GpsOnly,
            RideLocationCheckpoint::new(None, None, evidence),
            LocationQueueMode::Bounded,
        )
        .unwrap()
        .wait_result()
        .unwrap()
        .unwrap();
    assert_eq!(
        stale_context_result.admission(),
        LocationAdmission::Accepted
    );
    assert_eq!(
        database.ride_inactivity_evidence(ride).unwrap(),
        Some(foreground)
    );
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

fn assert_duplicate_location_keeps_evidence(
    database: &RideDatabase,
    ride: RideId,
    sample: LocationSample,
    evidence: RideInactivityEvidence,
) {
    let mut later_evidence = evidence;
    assert!(later_evidence.observe_app_presence(
        RideAppPresenceOrder::new(2).unwrap(),
        RideAppPresence::Background,
        WallClockUnixMilliseconds::new(1_700_000_000_300),
    ));
    let duplicate = database
        .queue_location_with_checkpoint(
            ride,
            sample,
            RideMapSegmentId::new(0),
            RideSegmentStartReason::Initial,
            RouteTelemetryState::GpsOnly,
            RideLocationCheckpoint::new(None, None, later_evidence),
            LocationQueueMode::Bounded,
        )
        .unwrap()
        .wait_result()
        .unwrap()
        .unwrap();
    assert_eq!(duplicate.admission(), LocationAdmission::Duplicate);
    assert_eq!(
        database.ride_inactivity_evidence(ride).unwrap(),
        Some(evidence)
    );
}

#[test]
fn verified_device_seen_is_persisted_with_the_existing_metadata_checkpoint() {
    let _guard = test_guard();
    let path = music_test_path();
    let database = RideDatabase::open(&path).unwrap();
    let ride = database
        .create_started_live_ride(1_700_000_000_000, 1_000, None)
        .unwrap();
    let mut evidence = RideInactivityEvidence::default();
    assert!(evidence.observe_app_presence(
        RideAppPresenceOrder::new(1).unwrap(),
        RideAppPresence::Background,
        WallClockUnixMilliseconds::new(1_700_000_000_100),
    ));
    assert!(
        evidence.observe_verified_device_seen(WallClockUnixMilliseconds::new(1_700_000_000_200,))
    );

    database
        .update_ride_map_metadata_with_inactivity_evidence(
            ride, None, None, None, None, None, None, evidence,
        )
        .unwrap();

    assert_eq!(
        database.ride_inactivity_evidence(ride).unwrap(),
        Some(evidence)
    );
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn ride_inactivity_rejects_ignored_insert_and_update() {
    let _guard = test_guard();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("ride-inactivity.sqlite");
    let database = RideDatabase::open(&path).unwrap();
    let insert_ride = database
        .create_started_live_ride(1_700_000_000_000, 1_000, None)
        .unwrap();
    let update_ride = database
        .create_started_live_ride(1_700_000_000_001, 1_001, None)
        .unwrap();
    let previous = database
        .observe_ride_app_presence(
            update_ride,
            RideAppPresenceOrder::new(1).unwrap(),
            RideAppPresence::Background,
            WallClockUnixMilliseconds::new(1_700_000_000_100),
        )
        .unwrap();

    let connection = Connection::open(&path).unwrap();
    connection
        .execute_batch(&format!(
            "CREATE TRIGGER ignore_ride_inactivity_insert
                 BEFORE INSERT ON ride_inactivity_evidence
                 WHEN NEW.ride_id = '{}'
                 BEGIN SELECT RAISE(IGNORE); END;
             CREATE TRIGGER ignore_ride_inactivity_update
                 BEFORE UPDATE ON ride_inactivity_evidence
                 WHEN OLD.ride_id = '{}'
                 BEGIN SELECT RAISE(IGNORE); END;",
            insert_ride.uuid(),
            update_ride.uuid()
        ))
        .unwrap();

    let ignored_insert = database.observe_ride_app_presence(
        insert_ride,
        RideAppPresenceOrder::new(1).unwrap(),
        RideAppPresence::Background,
        WallClockUnixMilliseconds::new(1_700_000_000_200),
    );
    let ignored_update = database.observe_verified_device_seen(
        update_ride,
        WallClockUnixMilliseconds::new(1_700_000_000_300),
    );
    drop(connection);
    database.shutdown().unwrap();

    assert!(matches!(
        ignored_insert,
        Err(StorageError::InvalidDatabaseIdentity)
    ));
    assert!(matches!(
        ignored_update,
        Err(StorageError::InvalidDatabaseIdentity)
    ));

    let reopened = RideDatabase::open(&path).unwrap();
    assert_eq!(
        reopened.ride_inactivity_evidence(insert_ride).unwrap(),
        None
    );
    assert_eq!(
        reopened.ride_inactivity_evidence(update_ride).unwrap(),
        Some(previous),
        "an ignored update must leave the last complete evidence intact"
    );
    reopened.shutdown().unwrap();
}

#[test]
fn inactive_live_settlement_rechecks_evidence_and_closes_at_last_material_point() {
    let _guard = test_guard();
    let path = music_test_path();
    let database = RideDatabase::open(&path).unwrap();
    let ride = database
        .create_started_live_ride(1_000, 1_000, None)
        .unwrap();
    for (at_ms, latitude) in [(1_000_u64, 40.0), (2_000, 40.0001)] {
        let sample = LocationSample::new(
            Coordinate::from_degrees(latitude, -105.0).unwrap(),
            at_ms,
            1_700_000_000_000 + at_ms,
            None,
            LocationSource::Live,
        );
        assert_eq!(
            database.append_location(ride, sample).unwrap(),
            LocationAdmission::Accepted
        );
    }
    database
        .update_ride_map_metadata_with_motion(
            ride,
            Some("wheel-a"),
            Some("wheel-a"),
            Some(2_000),
            Some(2_000),
            Some(RideMotionObservation {
                parked: true,
                observed_at_milliseconds: 2_000,
                last_stationary_at_milliseconds: Some(2_000),
            }),
        )
        .unwrap();
    let expected_evidence = database
        .observe_ride_app_presence(
            ride,
            RideAppPresenceOrder::new(1).unwrap(),
            RideAppPresence::Background,
            WallClockUnixMilliseconds::new(1_700_000_000_100),
        )
        .unwrap();
    database
        .observe_verified_device_seen(ride, WallClockUnixMilliseconds::new(1_700_000_000_300))
        .unwrap();

    assert!(matches!(
        database.settle_inactive_live_ride_with_checkpoint(
            ride,
            expected_evidence,
            1_700_010_801_000,
            2_000,
            None,
        ),
        Err(StorageError::RideInactivityConflict)
    ));
    let current_evidence = database.ride_inactivity_evidence(ride).unwrap().unwrap();
    let settled = database
        .settle_inactive_live_ride_with_checkpoint(
            ride,
            current_evidence,
            1_700_010_801_000,
            2_000,
            None,
        )
        .unwrap()
        .unwrap();

    assert_eq!(settled.lifecycle(), RideLifecycleState::Saved);
    let saved = database.find_ride(ride).unwrap().unwrap();
    assert_eq!(saved.state(), RideLifecycleState::Saved);
    assert_eq!(saved.duration_milliseconds(), 1_000);

    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn legacy_waiting_location_keeps_inactivity_evidence_absent() {
    let _guard = test_guard();
    let path = music_test_path();
    let database = RideDatabase::open(&path).unwrap();
    let ride = database
        .create_started_live_ride(1_700_000_000_000, 1_000, None)
        .unwrap();
    let sample = LocationSample::new(
        Coordinate::from_degrees(40.0, -105.0).unwrap(),
        1_000,
        1_700_000_001_000,
        None,
        LocationSource::Live,
    );

    let result = database
        .queue_location_with_moving_time_waiting_for_capacity(
            ride,
            sample,
            RideMapSegmentId::new(0),
            RideSegmentStartReason::Initial,
            RouteTelemetryState::GpsOnly,
            moving_time_observation(MovingTimeSource::PhoneGps, Some(8_000), 1_000, 1_000),
            None,
        )
        .unwrap()
        .wait_result()
        .unwrap()
        .unwrap();

    assert_eq!(result.admission(), LocationAdmission::Accepted);
    assert_eq!(database.ride_inactivity_evidence(ride).unwrap(), None);
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn inactive_live_settlement_requires_expiry_and_canonical_parked_motion() {
    let _guard = test_guard();
    let path = music_test_path();
    let database = RideDatabase::open(&path).unwrap();
    let base_wall = 1_700_000_000_000_u64;
    let start_ride = |at_ms: u64, motion: Option<RideMotionObservation>| {
        let ride = database
            .create_started_live_ride(at_ms, at_ms, Some("wheel"))
            .unwrap();
        if let Some(motion) = motion {
            database
                .update_ride_map_metadata_with_motion(
                    ride,
                    Some("wheel"),
                    Some("wheel"),
                    Some(at_ms),
                    Some(at_ms),
                    Some(motion),
                )
                .unwrap();
        }
        let evidence = database
            .observe_ride_app_presence(
                ride,
                RideAppPresenceOrder::new(1).unwrap(),
                RideAppPresence::Background,
                WallClockUnixMilliseconds::new(base_wall),
            )
            .unwrap();
        (ride, evidence)
    };
    let parked = |at_ms| {
        Some(RideMotionObservation {
            parked: true,
            observed_at_milliseconds: at_ms,
            last_stationary_at_milliseconds: Some(at_ms),
        })
    };
    let within_window = start_ride(1_000, parked(1_000));
    let unknown_motion = start_ride(2_000, None);
    let moving = start_ride(
        3_000,
        Some(RideMotionObservation {
            parked: false,
            observed_at_milliseconds: 3_000,
            last_stationary_at_milliseconds: None,
        }),
    );
    let recently_seen = start_ride(4_000, parked(4_000));
    let recently_seen_evidence = database
        .observe_verified_device_seen(
            recently_seen.0,
            WallClockUnixMilliseconds::new(base_wall + 3 * 60 * 60 * 1_000),
        )
        .unwrap();

    for ((ride, evidence), now) in [
        (within_window, base_wall + 2 * 60 * 60 * 1_000),
        (unknown_motion, base_wall + 4 * 60 * 60 * 1_000),
        (moving, base_wall + 4 * 60 * 60 * 1_000),
        (
            (recently_seen.0, recently_seen_evidence),
            base_wall + 4 * 60 * 60 * 1_000,
        ),
    ] {
        assert!(matches!(
            database.settle_inactive_live_ride_with_checkpoint(ride, evidence, now, 10_000, None,),
            Err(StorageError::RideInactivityConflict)
        ));
        assert_eq!(
            database.find_ride(ride).unwrap().unwrap().state(),
            RideLifecycleState::Active
        );
    }
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn charging_save_and_outbox_survive_reopen_without_changing_legacy_points() {
    use cutout_ride_maps::{ChargingCost, Coordinate, NewChargingSpot};
    let _guard = test_guard();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("charging.sqlite");
    let database = RideDatabase::open(&path).unwrap();
    let coordinate = Coordinate::from_degrees(40.0, -105.0).unwrap();
    let legacy = database.create_map_point("Old pin", coordinate).unwrap();
    let receipt = database
        .save_charging_spot(
            NewChargingSpot::new(coordinate, "Patio outlet", ChargingCost::Free).unwrap(),
        )
        .unwrap();
    assert!(database.charging_spot(legacy).unwrap().is_none());
    assert_eq!(
        database
            .charging_spot(receipt.point_id)
            .unwrap()
            .unwrap()
            .input
            .unwrap()
            .access_note()
            .as_str(),
        "Patio outlet"
    );
    let operation = database.next_charging_operation().unwrap().unwrap();
    assert_eq!(operation.id, receipt.operation_id);
    database.shutdown().unwrap();
    let database = RideDatabase::open(&path).unwrap();
    assert_eq!(
        database.next_charging_operation().unwrap().unwrap(),
        operation
    );
    assert!(database.charging_spot(legacy).unwrap().is_none());
    assert_eq!(
        database
            .charging_spot(receipt.point_id)
            .unwrap()
            .unwrap()
            .input
            .unwrap()
            .details()
            .supplies(),
        []
    );
    database.shutdown().unwrap();
}

#[test]
fn late_corrupt_compressed_event_fails_export_without_losing_durable_capture() {
    let _guard = test_guard();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("capture.sqlite");
    let artifact_path = directory.path().join("capture.jsonl");
    let database = RideDatabase::open(&path).unwrap();
    let writer = LiveCaptureWriter::start_with_database(
        artifact_path.clone(),
        WallClockUnixTimestamp::new(1_700_000_000_000),
        "test",
        None,
        &LiveCaptureMetadata {
            advertised_services: vec![],
            gatt_fingerprints: vec![],
            resolved_identity: None,
            annotations: vec![],
        },
        database.clone(),
    )
    .unwrap();
    // The exporter reads 32 events per page; corrupt the first event after it.
    for index in 0..33 {
        assert_eq!(
            writer.record_location(database_capture_test_location(
                index,
                i64::try_from(index).unwrap()
            )),
            CaptureWriteOutcome::Accepted
        );
        if index % 64 == 0 {
            writer.flush().unwrap();
        }
    }
    writer.flush().unwrap();
    let observer = Connection::open(&path).unwrap();
    let before: (u64, u64, u64, u64) = observer.query_row("SELECT next_sequence,stored_bytes,(SELECT COUNT(*) FROM live_capture_events),(SELECT COUNT(*) FROM live_capture_location_observations) FROM live_capture_sessions", [], |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?,row.get(3)?))).unwrap();
    assert_eq!((before.0, before.2, before.3), (33, 33, 33));
    let (mut corrupted, encoding): (Vec<u8>, i64) = observer
        .query_row(
            "SELECT payload,payload_encoding FROM live_capture_events WHERE sequence=32",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(encoding, 1);
    *corrupted.last_mut().unwrap() ^= 1;
    observer
        .execute(
            "UPDATE live_capture_events SET payload=?1 WHERE sequence=32",
            [corrupted],
        )
        .unwrap();
    let completion = writer.finish().unwrap();
    let capture_id = match completion {
        crate::CaptureWriterFinish::DatabaseFinished {
            live_capture_id,
            integrity: LiveCaptureIntegrity::Complete,
            jsonl_export: crate::CaptureJsonlExport::Failed(ref error),
            ..
        } => {
            assert!(
                error.contains("live capture payload encoding")
                    && error.contains("invalid or incomplete zlib payload"),
                "{error}"
            );
            live_capture_id
        }
        other => panic!("unexpected completion: {other:?}"),
    };
    assert!(!artifact_path.exists());
    let after: (u64, u64, u64, u64, String) = observer.query_row("SELECT next_sequence,stored_bytes,(SELECT COUNT(*) FROM live_capture_events),(SELECT COUNT(*) FROM live_capture_location_observations),state FROM live_capture_sessions", [], |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?,row.get(3)?,row.get(4)?))).unwrap();
    assert_eq!((after.0, after.1, after.2, after.3), before);
    assert_eq!(after.4, "finished");
    assert_eq!(
        database
            .live_capture(capture_id, QueryLimit::new(32).unwrap())
            .unwrap()
            .events
            .len(),
        32
    );
    assert!(
        database
            .live_capture_page(capture_id, Some(31), QueryLimit::new(1).unwrap())
            .is_err()
    );
    drop(observer);
    database.shutdown().unwrap();
}

#[test]
fn live_capture_compression_preserves_mixed_rows_after_reopen_and_reports_corruption() {
    let _guard = test_guard();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("capture.sqlite");
    let database = RideDatabase::open(&path).unwrap();
    let id = database.begin_live_capture(b"{}".to_vec(), 0).unwrap();
    let original = vec![0xaa; 65_536];
    database
        .append_live_capture_event(
            id,
            LiveCaptureEventKind::Notification,
            0,
            None,
            None,
            original.clone(),
        )
        .unwrap();
    database
        .append_live_capture_event(
            id,
            LiveCaptureEventKind::Metadata,
            1,
            None,
            None,
            b"x".to_vec(),
        )
        .unwrap();
    let observer = Connection::open(&path).unwrap();
    let legacy = b"{ \"legacy\":1.00 }\n";
    observer.execute("INSERT INTO live_capture_events(capture_id, sequence, event_kind, receipt_monotonic_ms, payload) VALUES (?1, 2, 'metadata', 2, ?2)", rusqlite::params![id.to_string(), legacy.as_slice()]).unwrap();
    observer
        .execute(
            "UPDATE live_capture_sessions SET next_sequence=3, stored_bytes=stored_bytes+?1",
            [legacy.len()],
        )
        .unwrap();
    drop(observer);
    database.shutdown().unwrap();

    let database = RideDatabase::open(&path).unwrap();
    let snapshot = database
        .live_capture(id, QueryLimit::new(3).unwrap())
        .unwrap();
    assert_eq!(snapshot.next_sequence, 3);
    assert_eq!(
        snapshot
            .events
            .iter()
            .map(|event| event.payload.as_slice())
            .collect::<Vec<_>>(),
        vec![original.as_slice(), b"x".as_slice(), legacy.as_slice()]
    );
    let page = database
        .live_capture_page(id, Some(0), QueryLimit::new(1).unwrap())
        .unwrap();
    assert_eq!(page.events[0].sequence, 1);
    assert_eq!(page.events[0].payload, b"x");
    let observer = Connection::open(&path).unwrap();
    let (logical, physical, compressed): (usize, usize, usize) = observer.query_row("SELECT stored_bytes, (SELECT SUM(length(payload)) FROM live_capture_events), (SELECT COUNT(*) FROM live_capture_events WHERE payload_encoding=1) FROM live_capture_sessions", [], |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?))).unwrap();
    assert_eq!(logical, 2 + original.len() + 1 + legacy.len());
    assert!(physical < original.len());
    assert_eq!(compressed, 1);
    let mut corrupted: Vec<u8> = observer
        .query_row(
            "SELECT payload FROM live_capture_events WHERE sequence=0",
            [],
            |row| row.get(0),
        )
        .unwrap();
    *corrupted.last_mut().unwrap() ^= 1;
    observer
        .execute(
            "UPDATE live_capture_events SET payload=?1 WHERE sequence=0",
            [corrupted],
        )
        .unwrap();
    assert!(
        database
            .live_capture(id, QueryLimit::new(3).unwrap())
            .is_err()
    );
    drop(observer);
    database.shutdown().unwrap();
}

#[test]
fn live_capture_compression_retains_logical_budget_and_rolls_back_rejected_events() {
    let _guard = test_guard();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("capture.sqlite");
    let database = RideDatabase::open(&path).unwrap();
    let id = database.begin_live_capture(b"{}".to_vec(), 0).unwrap();
    let observer = Connection::open(&path).unwrap();
    let logical_bytes = crate::storage::LIVE_CAPTURE_TOTAL_LIMIT_BYTES - 2;
    observer
        .execute(
            "UPDATE live_capture_sessions SET stored_bytes=?1",
            [logical_bytes],
        )
        .unwrap();
    let result = database.append_live_capture_event(
        id,
        LiveCaptureEventKind::Notification,
        0,
        None,
        None,
        vec![0xaa; 4096],
    );
    assert_eq!(
        result.unwrap_err().to_string(),
        StorageError::LiveCaptureLimitExceeded.to_string()
    );
    let (next, stored, events): (u64, u64, u64) = observer.query_row("SELECT next_sequence,stored_bytes,(SELECT COUNT(*) FROM live_capture_events) FROM live_capture_sessions", [], |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?))).unwrap();
    assert_eq!((next, stored, events), (0, logical_bytes, 0));
    observer
        .execute("UPDATE live_capture_sessions SET stored_bytes=2", [])
        .unwrap();
    let result = database.append_live_capture_event(
        id,
        LiveCaptureEventKind::Notification,
        0,
        None,
        None,
        vec![0xaa; 65_537],
    );
    let error = result.unwrap_err();
    match error {
        StorageError::LiveCaptureInputInvalid(_) => {}
        other => panic!("unexpected error: {other}"),
    }
    let (next, stored, events): (u64, u64, u64) = observer.query_row("SELECT next_sequence,stored_bytes,(SELECT COUNT(*) FROM live_capture_events) FROM live_capture_sessions", [], |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?))).unwrap();
    assert_eq!((next, stored, events), (0, 2, 0));
    drop(observer);
    database.shutdown().unwrap();
}

#[test]
fn diagnostic_recording_consent_defaults_off_and_survives_reopen_and_failed_write() {
    let _guard = TEST_LOCK.lock().unwrap();
    let (database, path) = music_test_database("diagnostic-consent");
    assert!(!database.automatic_diagnostic_recording_enabled().unwrap());
    database
        .save_automatic_diagnostic_recording_enabled(true)
        .unwrap();
    database.clone().shutdown().unwrap();
    assert!(database.automatic_diagnostic_recording_enabled().is_err());
    assert!(
        database
            .save_automatic_diagnostic_recording_enabled(false)
            .is_err()
    );
    let database = RideDatabase::open(&path).unwrap();
    assert!(database.automatic_diagnostic_recording_enabled().unwrap());
    database
        .save_automatic_diagnostic_recording_enabled(false)
        .unwrap();
    database.shutdown().unwrap();
    let database = RideDatabase::open(&path).unwrap();
    assert!(!database.automatic_diagnostic_recording_enabled().unwrap());
    close_music_test_database(database, path);
}

#[test]
fn diagnostic_consent_projection_recovers_with_the_same_database_service() {
    let _guard = test_guard();
    let (database, path) = music_test_database("diagnostic-consent-recovery");
    database
        .save_automatic_diagnostic_recording_enabled(true)
        .unwrap();
    database.stop_worker_for_test().unwrap();
    assert!(database.automatic_diagnostic_recording_enabled().is_err());
    // An existing storage operation performs the established transparent recovery.
    database.capabilities().unwrap();
    assert!(database.automatic_diagnostic_recording_enabled().unwrap());
    let another_handle = RideDatabase::open(&path).unwrap();
    another_handle
        .save_automatic_diagnostic_recording_enabled(false)
        .unwrap();
    assert!(!database.automatic_diagnostic_recording_enabled().unwrap());
    close_music_test_database(database, path);
}

#[test]
fn diagnostic_consent_reads_do_not_wait_for_busy_worker_and_updates_follow_commit() {
    let _guard = test_guard();
    let (database, path) = music_test_database("diagnostic-consent-busy");
    database
        .save_automatic_diagnostic_recording_enabled(true)
        .unwrap();
    let ride = database.create_ride(RideSource::Live, 1_000).unwrap();
    database.transition(ride, RideEvent::Start).unwrap();
    let (entered_sender, entered_receiver) = std::sync::mpsc::sync_channel(0);
    let (release_sender, release_receiver) = std::sync::mpsc::sync_channel(0);
    let location = LocationSample::new(
        Coordinate::from_degrees(40.0, -105.0).unwrap(),
        1_001,
        1_700_000_000_001,
        None,
        LocationSource::Live,
    );
    let pending = database
        .enqueue_location_with_worker_gate_for_test(
            ride,
            location,
            RideMapSegmentId::new(0),
            RouteTelemetryState::GpsOnly,
            entered_sender,
            release_receiver,
        )
        .unwrap();
    entered_receiver
        .recv_timeout(Duration::from_secs(1))
        .unwrap();
    let (read_sender, read_receiver) = std::sync::mpsc::sync_channel(1);
    let reader_database = database.clone();
    let reader = std::thread::spawn(move || {
        read_sender
            .send(reader_database.automatic_diagnostic_recording_enabled())
            .unwrap();
    });
    let read = read_receiver.recv_timeout(Duration::from_secs(1));
    // The saved projection must remain enabled while a new choice cannot commit.
    let save_database = database.clone();
    let saver = std::thread::spawn(move || {
        save_database.save_automatic_diagnostic_recording_enabled(false)
    });
    release_sender.send(()).unwrap();
    pending.wait_result().unwrap().unwrap();
    saver.join().unwrap().unwrap();
    reader.join().unwrap();
    assert!(
        read.unwrap().unwrap(),
        "an admission read must finish before releasing the worker"
    );
    assert!(!database.automatic_diagnostic_recording_enabled().unwrap());
    close_music_test_database(database, path);
}

#[test]
fn ride_autostart_defaults_enabled_and_survives_reopen_and_failed_write() {
    let _guard = TEST_LOCK.lock().unwrap();
    let (database, path) = music_test_database("ride-autostart");
    assert!(database.ride_autostart_enabled().unwrap());
    database.save_ride_autostart_enabled(false).unwrap();
    assert!(!database.ride_autostart_enabled().unwrap());
    database.clone().shutdown().unwrap();
    assert!(database.save_ride_autostart_enabled(true).is_err());
    let database = RideDatabase::open(&path).unwrap();
    assert!(!database.ride_autostart_enabled().unwrap());
    database.save_ride_autostart_enabled(true).unwrap();
    database.shutdown().unwrap();
    let database = RideDatabase::open(&path).unwrap();
    assert!(database.ride_autostart_enabled().unwrap());
    close_music_test_database(database, path);
}

#[test]
fn ride_autostart_migration_keeps_existing_installs_enabled() {
    let _guard = TEST_LOCK.lock().unwrap();
    let (database, path) = music_test_database("ride-autostart-migration");
    database.shutdown().unwrap();
    let connection = Connection::open(&path).unwrap();
    connection
        .execute_batch("DROP TABLE IF EXISTS ride_recording_preferences; PRAGMA user_version = 26;")
        .unwrap();
    drop(connection);
    let database = RideDatabase::open(&path).unwrap();
    assert!(database.ride_autostart_enabled().unwrap());
    database.save_ride_autostart_enabled(false).unwrap();
    assert!(!database.ride_autostart_enabled().unwrap());
    close_music_test_database(database, path);
}

#[test]
fn recording_session_starts_gps_only_and_returns_an_acquisition_token() {
    let mut session = crate::RideRecordingSession::new(None);

    let snapshot = session
        .start_gps_only(1_000, None)
        .expect("GPS-only ride starts without durable storage");

    assert_eq!(snapshot.state, RideLifecycleState::Active);
    assert_eq!(snapshot.revision, 1);
    assert_eq!(
        snapshot.recording_token.map(|token| token.generation),
        Some(1)
    );
}

fn music_event() -> MusicRideEvent {
    MusicRideEvent::new(
        MusicProvider::AppleMusic,
        Some("opaque-track".to_owned()),
        None,
        None,
        MusicRideEventKind::ItemChanged,
        MusicEventTiming {
            observed_at: None,
            monotonic_at: MonotonicTimestamp::new(110),
            wall_clock_at: WallClockUnixTimestamp::new(1_700_000_000_110),
            clock_uncertainty_milliseconds: 5,
        },
    )
    .expect("music event is valid")
}

fn music_test_database(name: &str) -> (RideDatabase, std::path::PathBuf) {
    let path = std::env::temp_dir().join(format!(
        "libcutout-music-{name}-{}.sqlite",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&path);
    let database = RideDatabase::open(&path).expect("music test database opens");
    (database, path)
}

fn close_music_test_database(database: RideDatabase, path: std::path::PathBuf) {
    database.shutdown().expect("music test database shuts down");
    let _ = std::fs::remove_file(path);
}

#[test]
fn live_capture_events_are_ordered_durable_and_recovered_by_the_database_worker() {
    let _guard = test_guard();
    let path = music_test_path();
    let database = RideDatabase::open(&path).expect("database opens");
    let capture_id = database
        .begin_live_capture(b"{\"format\":\"pevcap\"}".to_vec(), 100)
        .expect("live capture starts");
    assert_eq!(
        database
            .append_live_capture_event(
                capture_id,
                LiveCaptureEventKind::Location,
                110,
                Some(9),
                Some(1_700_000_000_110),
                b"{\"location\":1}".to_vec(),
            )
            .expect("location event is persisted"),
        0
    );
    assert_eq!(
        database
            .append_live_capture_event(
                capture_id,
                LiveCaptureEventKind::Notification,
                120,
                None,
                None,
                b"{\"notification\":2}".to_vec(),
            )
            .expect("notification event is persisted"),
        1
    );
    database
        .finish_live_capture(capture_id, 130)
        .expect("live capture finalizes");

    let snapshot = database
        .live_capture(capture_id, QueryLimit::new(10).unwrap())
        .expect("capture is readable");
    assert_eq!(snapshot.state, LiveCaptureState::Finished);
    assert_eq!(snapshot.integrity, LiveCaptureIntegrity::Complete);
    assert_eq!(snapshot.header_json, b"{\"format\":\"pevcap\"}");
    assert_eq!(
        snapshot
            .events
            .iter()
            .map(|event| (event.sequence, event.kind, event.receipt_monotonic_ms))
            .collect::<Vec<_>>(),
        [
            (0, LiveCaptureEventKind::Location, 110),
            (1, LiveCaptureEventKind::Notification, 120)
        ]
    );
    assert_eq!(snapshot.events[0].source_monotonic_offset_ms, Some(9));
    assert_eq!(
        snapshot.events[0].source_wall_clock_unix_ms,
        Some(1_700_000_000_110)
    );
    assert_eq!(snapshot.events[0].payload, b"{\"location\":1}");
    let interrupted_id = database
        .begin_live_capture(b"{\"format\":\"pevcap\"}".to_vec(), 140)
        .expect("second live capture starts");
    database
        .append_live_capture_event(
            interrupted_id,
            LiveCaptureEventKind::LinkUp,
            141,
            None,
            None,
            b"{\"link\":\"up\"}".to_vec(),
        )
        .expect("link event is persisted");

    database.shutdown().expect("database shuts down");
    let reopened = RideDatabase::open(&path).expect("database reopens");
    let recovered = reopened
        .live_capture(capture_id, QueryLimit::new(10).unwrap())
        .expect("capture survives restart");
    assert_eq!(recovered.state, LiveCaptureState::Finished);
    assert_eq!(recovered.events, snapshot.events);
    let interrupted = reopened
        .live_capture(interrupted_id, QueryLimit::new(10).unwrap())
        .expect("unfinished capture survives restart");
    assert_eq!(interrupted.state, LiveCaptureState::Interrupted);
    assert_eq!(interrupted.integrity, LiveCaptureIntegrity::Unknown);
    assert_eq!(interrupted.events[0].payload, b"{\"link\":\"up\"}");
    reopened.shutdown().expect("reopened database shuts down");
    let _ = std::fs::remove_file(path);
}

#[test]
fn live_ble_observation_is_structured_with_its_raw_event_sequence() {
    let _guard = test_guard();
    let path = music_test_path();
    let database = RideDatabase::open(&path).expect("database opens");
    let capture_id = database
        .begin_live_capture(b"{\"format\":\"pevcap\"}".to_vec(), 100)
        .expect("live capture starts");
    let characteristic = GattChannel::from_bytes([0x11; 16]);
    let service = GattChannel::from_bytes([0x22; 16]);
    let telemetry: RawTelemetryReadback = serde_json::from_slice(
        br#"{"fields":[{"id":71,"value":-12}],"float_fields":[{"id":91,"value_bits":2143294004}]}"#,
    )
    .expect("protocol telemetry fields deserialize");
    let semantic_telemetry = cutout_core::PevcapSemanticTelemetry {
        observed_at_ms: Some(MonotonicTimestamp::new(119)),
        provenance: cutout_core::PevcapTelemetryProvenance::LiveSession,
        snapshot_schema_version: 1,
        library_version: "test-build".to_owned(),
        snapshot_json: r#"{"speed":{"value":{"value":1234},"source":"reported"}}"#.to_owned(),
    };
    let record = PevcapRecord::inbound_notification(
        MonotonicTimestamp::new(120),
        characteristic,
        service,
        vec![1, 2, 3, 4],
    )
    .with_telemetry(telemetry)
    .with_semantic_telemetry(semantic_telemetry);
    let payload = record
        .to_jsonl_line()
        .expect("record serializes")
        .into_bytes();

    assert_eq!(
        database
            .append_live_capture_record(capture_id, record, payload)
            .expect("BLE event is persisted"),
        0
    );
    let mut outbound = PevcapRecord::targeted_outbound_write(
        MonotonicTimestamp::new(121),
        characteristic,
        WriteMode::WithResponse,
        vec![0xaa, 0xbb],
        RequestTarget::VescCanController {
            controller_id: VescControllerId::new(7),
        },
    );
    outbound.write_receipt = Some(PevcapWriteReceipt {
        write_id: PevcapNativeWriteId::new(u64::MAX),
        disposition: PevcapWriteDisposition::Submitted,
    });
    let outbound_payload = outbound
        .to_jsonl_line()
        .expect("outbound record serializes")
        .into_bytes();
    assert_eq!(
        database
            .append_live_capture_record(capture_id, outbound, outbound_payload)
            .expect("outbound write is persisted"),
        1
    );
    database
        .finish_live_capture(capture_id, 130)
        .expect("capture finishes");
    database.shutdown().expect("database shuts down");

    let reopened = RideDatabase::open(&path).expect("database can be reopened");
    let connection = Connection::open(&path).expect("database can be queried");
    assert_stored_live_ble_observations(&connection, &reopened, capture_id);
    drop(connection);
    reopened.shutdown().expect("reopened database shuts down");
    let _ = std::fs::remove_file(path);
}

type StoredBleObservation = (
    i64,
    String,
    Vec<u8>,
    Option<Vec<u8>>,
    Vec<u8>,
    Option<Vec<u8>>,
);

fn assert_stored_live_ble_observations(
    connection: &Connection,
    database: &RideDatabase,
    capture_id: LiveCaptureId,
) {
    let stored: StoredBleObservation = connection
        .query_row(
            "SELECT event.sequence, ble.direction, ble.characteristic_uuid,
                    ble.service_uuid, ble.transport_payload, ble.raw_telemetry_json
             FROM live_capture_events AS event
             JOIN live_capture_ble_observations AS ble
               ON ble.capture_id = event.capture_id AND ble.sequence = event.sequence
             WHERE event.capture_id = ?1",
            [capture_id.to_string()],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                ))
            },
        )
        .expect("structured BLE observation is queryable");
    assert_eq!(stored.0, 0);
    assert_eq!(stored.1, "inbound");
    assert_eq!(stored.2, [0x11; 16]);
    assert_eq!(stored.3, Some([0x22; 16].to_vec()));
    assert_eq!(stored.4, [1, 2, 3, 4]);
    assert_eq!(
        stored.5,
        Some(
            br#"{"fields":[{"id":71,"value":-12}],"float_fields":[{"id":91,"value_bits":2143294004}]}"#
                .to_vec()
        )
    );
    assert_stored_raw_ble_fields(connection, capture_id);
    assert_stored_semantic_telemetry(connection, database, capture_id);
    assert_stored_outbound_ble_observation(connection, capture_id);
}

fn assert_stored_raw_ble_fields(connection: &Connection, capture_id: LiveCaptureId) {
    let integer_field: (i64, Option<i64>, Option<Vec<u8>>) = connection
        .query_row(
            "SELECT field_id, integer_value, float_value_bits
             FROM live_capture_ble_raw_telemetry_fields
             WHERE capture_id = ?1 AND sequence = 0 AND field_kind = 'integer' AND field_index = 0",
            [capture_id.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .expect("structured integer telemetry is queryable");
    assert_eq!(integer_field, (71, Some(-12), None));
    let float_field: (i64, Option<i64>, Option<Vec<u8>>) = connection
        .query_row(
            "SELECT field_id, integer_value, float_value_bits
             FROM live_capture_ble_raw_telemetry_fields
             WHERE capture_id = ?1 AND sequence = 0 AND field_kind = 'float' AND field_index = 0",
            [capture_id.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .expect("structured float telemetry is queryable");
    assert_eq!(
        float_field,
        (91, None, Some(0x7fc0_1234_u32.to_le_bytes().to_vec()))
    );
}

fn assert_stored_semantic_telemetry(
    connection: &Connection,
    database: &RideDatabase,
    capture_id: LiveCaptureId,
) {
    let projection_rows: u64 = connection
        .query_row(
            "SELECT COUNT(*) FROM live_capture_ble_semantic_telemetry
             WHERE capture_id = ?1 AND sequence = 0",
            [capture_id.to_string()],
            |row| row.get(0),
        )
        .expect("projection count is queryable");
    assert_eq!(
        projection_rows, 0,
        "canonical event stores semantic data once"
    );
    let semantic = database
        .live_capture_semantic_telemetry(capture_id, 0)
        .expect("semantic snapshot lookup succeeds")
        .expect("semantic snapshot is recovered from the canonical event");
    assert_eq!(semantic.observed_at_ms.unwrap().get(), 119);
    assert_eq!(
        semantic.provenance,
        cutout_core::PevcapTelemetryProvenance::LiveSession
    );
    assert_eq!(semantic.snapshot_schema_version, 1);
    assert_eq!(semantic.library_version, "test-build");
    assert_eq!(
        semantic.snapshot_json,
        r#"{"speed":{"value":{"value":1234},"source":"reported"}}"#
    );
}

fn assert_stored_outbound_ble_observation(connection: &Connection, capture_id: LiveCaptureId) {
    let outbound: (String, i64, String, Vec<u8>, String, Vec<u8>) = connection
        .query_row(
            "SELECT request_target_kind, request_target_controller_id, write_mode,
                    write_id_bits, write_disposition, transport_payload
             FROM live_capture_ble_observations
             WHERE capture_id = ?1 AND sequence = 1",
            [capture_id.to_string()],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                ))
            },
        )
        .expect("outbound write metadata is queryable");
    assert_eq!(outbound.0, "vesc_can_controller");
    assert_eq!(outbound.1, 7);
    assert_eq!(outbound.2, "with_response");
    assert_eq!(outbound.3, u64::MAX.to_le_bytes());
    assert_eq!(outbound.4, "submitted");
    assert_eq!(outbound.5, [0xaa, 0xbb]);
}

#[test]
fn live_capture_finish_persists_known_admission_loss_as_incomplete() {
    let _guard = test_guard();
    let path = music_test_path();
    let database = RideDatabase::open(&path).expect("database opens");
    let capture_id = database
        .begin_live_capture(b"{\"format\":\"pevcap\"}".to_vec(), 100)
        .expect("live capture starts");
    database
        .append_live_capture_event(
            capture_id,
            LiveCaptureEventKind::Location,
            110,
            Some(10),
            Some(1_700_000_000_110),
            b"{\"location\":1}".to_vec(),
        )
        .expect("accepted event persists");
    database
        .finish_live_capture_with_integrity(
            capture_id,
            130,
            LiveCaptureIntegrity::Incomplete {
                dropped_messages: 2,
            },
        )
        .expect("partial capture finalizes with loss evidence");

    let snapshot = database
        .live_capture(capture_id, QueryLimit::new(10).unwrap())
        .expect("partial capture remains inspectable");
    assert_eq!(snapshot.state, LiveCaptureState::Finished);
    assert_eq!(
        snapshot.integrity,
        LiveCaptureIntegrity::Incomplete {
            dropped_messages: 2
        }
    );
    assert_eq!(snapshot.events.len(), 1);

    database.shutdown().expect("database shuts down");
    let reopened = RideDatabase::open(&path).expect("database reopens");
    assert_eq!(
        reopened
            .live_capture(capture_id, QueryLimit::new(10).unwrap())
            .expect("loss evidence survives restart")
            .integrity,
        LiveCaptureIntegrity::Incomplete {
            dropped_messages: 2
        }
    );
    reopened.shutdown().expect("reopened database shuts down");
    let _ = std::fs::remove_file(path);
}

#[test]
fn live_location_is_structured_and_linked_to_its_exact_raw_event() {
    let _guard = test_guard();
    let path = music_test_path();
    let database = RideDatabase::open(&path).expect("database opens");
    let capture_id = database
        .begin_live_capture(b"{\"format\":\"pevcap\"}".to_vec(), 100)
        .expect("live capture starts");
    database
        .append_live_capture_event(
            capture_id,
            LiveCaptureEventKind::Notification,
            105,
            None,
            None,
            b"{\"notification\":\"before\"}".to_vec(),
        )
        .expect("earlier event is persisted");
    let observation = LiveCaptureLocationObservation {
        location: PevcapPhoneLocation {
            wall_clock_unix_ms: 1_700_000_000_110,
            latitude_degrees: 45.123_456_789_012_3,
            longitude_degrees: -122.987_654_321_098_7,
            altitude_meters: 123.456_789_012_3,
            horizontal_accuracy_meters: Some(3.125_000_000_01),
            vertical_accuracy_meters: Some(4.25),
            speed_meters_per_second: Some(8.75),
            speed_accuracy_meters_per_second: Some(0.125),
            course_degrees: Some(271.125_000_000_1),
            course_accuracy_degrees: Some(1.75),
        },
        raw_source_timestamp_bits: Some(1_700_000_000.110_f64.to_bits()),
        simulated: Some(true),
        produced_by_accessory: Some(false),
        validation: LiveCaptureLocationValidation::Valid,
        admission: LiveCaptureLocationAdmission::Evaluated(LocationAdmission::Accepted),
    };
    let payload = b"{\"location\":{\"latitude\":45.1234567890123}}".to_vec();
    assert_eq!(
        database
            .append_live_capture_location(
                capture_id,
                110,
                Some(9),
                observation.clone(),
                payload.clone(),
            )
            .expect("structured location and raw event persist atomically"),
        1
    );
    let rejected = invalid_latitude_observation();
    let rejected_payload = b"{\"location\":{\"latitude\":91.0}}".to_vec();
    assert_eq!(
        database
            .append_live_capture_location(
                capture_id,
                115,
                Some(10),
                rejected.clone(),
                rejected_payload.clone(),
            )
            .expect("rejected location remains raw evidence"),
        2
    );
    database
        .append_live_capture_event(
            capture_id,
            LiveCaptureEventKind::LinkDown,
            120,
            None,
            None,
            b"{\"link\":\"down\"}".to_vec(),
        )
        .expect("later event is persisted");

    database.shutdown().expect("database shuts down");
    let reopened = RideDatabase::open(&path).expect("database reopens");
    let snapshot = reopened
        .live_capture(capture_id, QueryLimit::new(10).unwrap())
        .expect("capture reads after restart");
    let location_event = &snapshot.events[1];
    assert_structured_location_event(location_event, 1, &payload, &observation);
    assert_eq!(location_event.receipt_monotonic_ms, 110);
    assert_eq!(location_event.source_monotonic_offset_ms, Some(9));
    assert_eq!(
        location_event.source_wall_clock_unix_ms,
        Some(1_700_000_000_110)
    );
    assert_eq!(snapshot.events[0].location, None);
    let rejected_event = &snapshot.events[2];
    assert_structured_location_event(rejected_event, 2, &rejected_payload, &rejected);
    assert_eq!(snapshot.events[3].location, None);
    assert_eq!(snapshot.next_sequence, 4);
    reopened.shutdown().expect("reopened database shuts down");
    let _ = std::fs::remove_file(path);
}

#[test]
fn live_capture_event_pages_continue_without_duplicates_or_gaps() {
    let _guard = test_guard();
    let path = music_test_path();
    let database = RideDatabase::open(&path).expect("database opens");
    let capture_id = database
        .begin_live_capture(b"{\"format\":\"pevcap\"}".to_vec(), 100)
        .expect("live capture starts");
    for index in 0..5 {
        database
            .append_live_capture_event(
                capture_id,
                LiveCaptureEventKind::Notification,
                110 + index,
                None,
                None,
                format!("{{\"index\":{index}}}").into_bytes(),
            )
            .expect("event is persisted");
    }

    let first = database
        .live_capture_page(capture_id, None, QueryLimit::new(2).unwrap())
        .expect("first page is readable");
    let first_cursor = first.events.last().map(|event| event.sequence);
    assert_eq!(
        first
            .events
            .iter()
            .map(|event| event.sequence)
            .collect::<Vec<_>>(),
        [0, 1]
    );
    assert_eq!(first.next_sequence, 5);

    let second = database
        .live_capture_page(capture_id, first_cursor, QueryLimit::new(2).unwrap())
        .expect("second page is readable");
    let second_cursor = second.events.last().map(|event| event.sequence);
    assert_eq!(
        second
            .events
            .iter()
            .map(|event| event.sequence)
            .collect::<Vec<_>>(),
        [2, 3]
    );
    assert_eq!(second.header_json, first.header_json);
    assert_eq!(second.state, first.state);

    let third = database
        .live_capture_page(capture_id, second_cursor, QueryLimit::new(2).unwrap())
        .expect("third page is readable");
    assert_eq!(
        third
            .events
            .iter()
            .map(|event| event.sequence)
            .collect::<Vec<_>>(),
        [4]
    );
    assert_eq!(third.next_sequence, 5);
    database.shutdown().expect("database shuts down");
    let _ = std::fs::remove_file(path);
}

#[test]
fn schema_v26_migration_adds_live_capture_tables_without_touching_existing_capture_data() {
    let _guard = test_guard();
    let path = music_test_path();
    let database = RideDatabase::open(&path).expect("database opens");
    database.shutdown().expect("database shuts down");
    let connection = Connection::open(&path).expect("SQLite file opens");
    connection
        .execute_batch(
            "DROP TABLE live_capture_ble_semantic_telemetry;
             DROP TABLE live_capture_ble_raw_telemetry_fields;
             DROP TABLE live_capture_ble_observations;
             DROP TABLE live_capture_location_observations;
             DROP TABLE live_capture_events;
             DROP TABLE live_capture_sessions;
             PRAGMA user_version = 26;",
        )
        .expect("database resembles schema 26");
    drop(connection);

    let migrated = RideDatabase::open(&path).expect("schema 26 database migrates");
    let connection = Connection::open(&path).expect("migrated SQLite file opens");
    assert_eq!(
        connection
            .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
            .unwrap(),
        crate::storage::CURRENT_SCHEMA_VERSION
    );
    for table in ["live_capture_sessions", "live_capture_events"] {
        assert!(
            connection
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type = 'table' AND name = ?1)",
                    [table],
                    |row| row.get::<_, bool>(0),
                )
                .unwrap()
        );
    }
    drop(connection);
    migrated.shutdown().expect("migrated database shuts down");
    let _ = std::fs::remove_file(path);
}

fn database_capture_test_location(index: u64, source_offset_ms: i64) -> PevcapLocationSample {
    PevcapLocationSample::new(
        MonotonicTimestamp::new(12 + index),
        PevcapPhoneLocation {
            wall_clock_unix_ms: 1_700_000_000_010 + index,
            latitude_degrees: 39.7,
            longitude_degrees: -104.9,
            altitude_meters: 1.0,
            horizontal_accuracy_meters: Some(2.25),
            vertical_accuracy_meters: None,
            speed_meters_per_second: None,
            speed_accuracy_meters_per_second: None,
            course_degrees: None,
            course_accuracy_degrees: None,
        },
        Some(index.is_multiple_of(2)),
        Some(false),
    )
    .unwrap()
    .with_source_monotonic_offset_ms(Some(source_offset_ms))
}

fn assert_structured_location_event(
    event: &super::LiveCaptureEvent,
    sequence: u64,
    payload: &[u8],
    observation: &LiveCaptureLocationObservation,
) {
    assert_eq!(event.sequence, sequence);
    assert_eq!(event.kind, LiveCaptureEventKind::Location);
    assert_eq!(event.payload, payload);
    assert_eq!(event.location.as_ref(), Some(observation));
}

fn invalid_latitude_observation() -> LiveCaptureLocationObservation {
    LiveCaptureLocationObservation {
        location: PevcapPhoneLocation {
            wall_clock_unix_ms: 1_700_000_000_115,
            latitude_degrees: 91.0,
            longitude_degrees: -122.0,
            altitude_meters: 125.0,
            horizontal_accuracy_meters: None,
            vertical_accuracy_meters: None,
            speed_meters_per_second: None,
            speed_accuracy_meters_per_second: None,
            course_degrees: None,
            course_accuracy_degrees: None,
        },
        raw_source_timestamp_bits: None,
        simulated: None,
        produced_by_accessory: None,
        validation: LiveCaptureLocationValidation::Rejected(
            cutout_core::PevcapPhoneLocationError::InvalidLatitude,
        ),
        admission: LiveCaptureLocationAdmission::NotEvaluated,
    }
}

#[test]
fn database_backed_capture_writer_persists_events_on_its_worker_thread() {
    let _guard = test_guard();
    let database_path = music_test_path();
    let artifact_path = database_path.with_extension("jsonl");
    let _ = std::fs::remove_file(&artifact_path);
    let database = RideDatabase::open(&database_path).expect("database opens");
    let writer = LiveCaptureWriter::start_with_database(
        artifact_path.clone(),
        WallClockUnixTimestamp::new(1_700_000_000_000),
        "test-location-source",
        None,
        &LiveCaptureMetadata {
            advertised_services: vec![],
            gatt_fingerprints: vec![],
            resolved_identity: None,
            annotations: vec![],
        },
        database.clone(),
    )
    .expect("database-backed writer starts");
    let artifact_existed_while_recording = artifact_path.exists();
    writer.flush().expect("live database capture starts");
    assert!(writer.monitor().status().bytes_written > 0);
    assert_eq!(writer.monitor().status().physical_bytes_written, 0);
    let location = database_capture_test_location(0, 10);
    assert_eq!(
        writer.record_location(location),
        CaptureWriteOutcome::Accepted
    );
    for index in 1..=500_u64 {
        let source_offset_ms = i64::try_from(index).expect("bounded test index fits i64");
        let location = database_capture_test_location(index, source_offset_ms);
        assert_eq!(
            writer.record_location(location),
            CaptureWriteOutcome::Accepted
        );
        if index % 64 == 0 {
            writer.flush().expect("accepted batch becomes durable");
        }
    }
    assert!(!artifact_path.exists());

    let artifact = writer.finish_exported().expect("writer finalizes");
    assert!(artifact.status().physical_bytes_written > 0);
    let capture_id = artifact.live_capture_id().expect("SQLite capture identity");
    let snapshot = database
        .live_capture(capture_id, QueryLimit::new(500).unwrap())
        .expect("durable event is queryable");
    assert_eq!(snapshot.state, LiveCaptureState::Finished);
    assert_eq!(snapshot.events.len(), 500);
    assert_eq!(snapshot.next_sequence, 501);
    assert_eq!(snapshot.events[0].kind, LiveCaptureEventKind::Location);
    assert_eq!(snapshot.events[0].receipt_monotonic_ms, 12);
    assert_eq!(snapshot.events[0].source_monotonic_offset_ms, Some(10));
    assert_eq!(
        snapshot.events[0].source_wall_clock_unix_ms,
        Some(1_700_000_000_010)
    );
    let structured_location = snapshot.events[0]
        .location
        .as_ref()
        .expect("location observation is stored in typed columns");
    assert_eq!(structured_location.simulated, Some(true));
    assert_eq!(
        structured_location.validation,
        LiveCaptureLocationValidation::Valid
    );
    assert_eq!(
        structured_location.admission,
        LiveCaptureLocationAdmission::NotEvaluated
    );
    assert!(
        std::str::from_utf8(&snapshot.events[0].payload)
            .unwrap()
            .contains("source_monotonic_offset_ms")
    );
    let last_page = database
        .live_capture_page(capture_id, Some(499), QueryLimit::new(500).unwrap())
        .expect("last event is queryable");
    assert_eq!(last_page.events.len(), 1);
    assert_eq!(last_page.events[0].sequence, 500);
    assert_database_capture_export(&database_path, &artifact_path, &snapshot, &last_page);

    database.shutdown().expect("database shuts down");
    let _ = std::fs::remove_file(artifact_path);
    let _ = std::fs::remove_file(database_path);
    assert!(!artifact_existed_while_recording);
}

fn assert_database_capture_export(
    database_path: &std::path::Path,
    artifact_path: &std::path::Path,
    snapshot: &crate::LiveCaptureSnapshot,
    last_page: &crate::LiveCaptureSnapshot,
) {
    let exported = std::fs::read(artifact_path).expect("finalized export exists");
    let observer = Connection::open(database_path).unwrap();
    let compressed_events: u64 = observer
        .query_row(
            "SELECT COUNT(*) FROM live_capture_events WHERE payload_encoding = 1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(compressed_events, 501);
    let expected_export = std::iter::once(snapshot.header_json.as_slice())
        .chain(snapshot.events.iter().map(|event| event.payload.as_slice()))
        .chain(
            last_page
                .events
                .iter()
                .map(|event| event.payload.as_slice()),
        )
        .flat_map(|bytes| bytes.iter().copied().chain(std::iter::once(b'\n')))
        .collect::<Vec<_>>();
    assert_eq!(exported, expected_export);
    drop(observer);
    let mut lines = exported.split(|byte| *byte == b'\n');
    assert_eq!(lines.next(), Some(snapshot.header_json.as_slice()));
    assert_eq!(lines.next(), Some(snapshot.events[0].payload.as_slice()));
    assert_eq!(
        std::str::from_utf8(&exported)
            .expect("JSONL export is UTF-8")
            .lines()
            .count(),
        502
    );
    assert_eq!(
        exported[..exported.len() - 1]
            .rsplit(|byte| *byte == b'\n')
            .next(),
        Some(last_page.events[0].payload.as_slice())
    );
}

pub(crate) fn test_guard() -> std::sync::MutexGuard<'static, ()> {
    TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Removes the current normalized BMS view and storage from fixtures for schemas
/// written before BMS history existed.
fn remove_current_bms_storage(connection: &Connection) {
    let object_type: Option<String> = connection
        .query_row(
            "SELECT type FROM sqlite_schema WHERE name = 'bms_voltage_samples'",
            [],
            |row| row.get(0),
        )
        .optional()
        .unwrap();
    match object_type.as_deref() {
        Some("view") => connection
            .execute_batch("DROP VIEW bms_voltage_samples;")
            .unwrap(),
        Some("table") => connection
            .execute_batch("DROP TABLE bms_voltage_samples;")
            .unwrap(),
        _ => {}
    }
    connection
        .execute_batch(
            "DROP TABLE IF EXISTS bms_cell_samples;
             DROP TABLE IF EXISTS bms_sessions;
             DROP TABLE IF EXISTS bms_devices;
             DROP TABLE IF EXISTS bms_voltage_backfill_progress;
             DROP TABLE IF EXISTS bms_voltage_samples_legacy;",
        )
        .unwrap();
}

fn music_test_path() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("libcutout-music-{}.sqlite", uuid::Uuid::new_v4()))
}

#[test]
fn music_v16_migration_preserves_events_without_fabricating_observation_times() {
    let _guard = test_guard();
    let path = music_test_path();
    let database = RideDatabase::open(&path).unwrap();
    let ride = database
        .create_started_live_ride(1_700_000_000_000, 100, None)
        .unwrap();
    let event = music_event();
    database
        .save_music_event(ride, MusicHistoryPolicy::OpaqueItem, 0, event.clone())
        .unwrap();
    database.shutdown().unwrap();
    let connection = Connection::open(&path).unwrap();
    remove_current_bms_storage(&connection);
    connection
        .execute_batch(
            "ALTER TABLE ride_music_event DROP COLUMN observed_at_ms;
         ALTER TABLE ride_music_history DROP COLUMN last_observed_at_ms;
         ALTER TABLE ride_music_history DROP COLUMN deleted;
         DROP TABLE phone_alarm_preferences;
         DROP TABLE IF EXISTS ride_recording_preferences;
         DROP TABLE live_capture_ble_semantic_telemetry;
         DROP TABLE live_capture_ble_raw_telemetry_fields;
         DROP TABLE live_capture_ble_observations;
         DROP TABLE live_capture_location_observations;
         DROP TABLE live_capture_events;
         DROP TABLE live_capture_sessions;
         PRAGMA user_version = 16;",
        )
        .unwrap();
    drop(connection);
    let database = RideDatabase::open(&path).unwrap();
    assert_eq!(database.music_events(ride).unwrap(), vec![event]);
    assert_eq!(
        database.music_history(ride).unwrap().status,
        crate::MusicHistoryStatus::Redacted
    );
    database.delete_music_history(ride).unwrap();
    database.shutdown().unwrap();
    let database = RideDatabase::open(&path).unwrap();
    assert_eq!(
        database.music_history(ride).unwrap().status,
        crate::MusicHistoryStatus::Deleted
    );
    assert_eq!(
        database.music_events(ride).unwrap(),
        Vec::<MusicRideEvent>::new()
    );
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn schema_v19_migration_adds_music_history_state() {
    let _guard = test_guard();
    let (database, path) = music_test_database("v19-state");
    let ride = database
        .create_started_live_ride(1_700_000_000_000, 100, None)
        .expect("ride creates");
    database.shutdown().expect("database shuts down");
    let connection = Connection::open(&path).expect("sqlite opens");
    remove_current_bms_storage(&connection);
    connection
        .execute_batch(
            "ALTER TABLE ride_music_history DROP COLUMN state;
             DROP TABLE phone_alarm_preferences;
             DROP TABLE IF EXISTS ride_recording_preferences;
             DROP TABLE live_capture_ble_semantic_telemetry;
             DROP TABLE live_capture_ble_raw_telemetry_fields;
             DROP TABLE live_capture_ble_observations;
             DROP TABLE live_capture_location_observations;
             DROP TABLE live_capture_events;
             DROP TABLE live_capture_sessions;
             PRAGMA user_version = 19;",
        )
        .expect("legacy v19 shape creates");
    drop(connection);
    let database = RideDatabase::open(&path).expect("v19 database migrates");
    assert_eq!(
        database.music_history_state(ride).expect("state reads"),
        MusicHistoryState::Missing
    );
    database.shutdown().expect("database shuts down");
    let _ = std::fs::remove_file(path);
}

#[test]
fn pre_music_v16_migration_preserves_existing_capture_tables() {
    let _guard = test_guard();
    let path = music_test_path();
    let database = RideDatabase::open(&path).unwrap();
    database.shutdown().unwrap();

    let connection = Connection::open(&path).unwrap();
    remove_current_bms_storage(&connection);
    connection
        .execute_batch(
            "DROP TABLE ride_music_event;
             DROP TABLE ride_music_history;
             DROP TABLE phone_alarm_preferences;
             DROP TABLE IF EXISTS ride_recording_preferences;
             DROP TABLE live_capture_ble_semantic_telemetry;
             DROP TABLE live_capture_ble_raw_telemetry_fields;
             DROP TABLE live_capture_ble_observations;
             DROP TABLE live_capture_location_observations;
             DROP TABLE live_capture_events;
             DROP TABLE live_capture_sessions;
             PRAGMA user_version = 16;",
        )
        .unwrap();
    drop(connection);

    let database = RideDatabase::open(&path).unwrap();
    let connection = Connection::open(&path).unwrap();
    assert_eq!(
        connection
            .query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0))
            .unwrap(),
        crate::storage::CURRENT_SCHEMA_VERSION
    );
    for table in ["pevcap_captures", "pevcap_capture_chunks"] {
        assert!(
            connection
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type = 'table' AND name = ?1)",
                    [table],
                    |row| row.get::<_, bool>(0),
                )
                .unwrap()
        );
    }
    drop(connection);
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn music_history_rejects_reads_and_writes_when_over_capacity() {
    let _guard = test_guard();
    let path = music_test_path();
    let database = RideDatabase::open(&path).unwrap();
    let ride = database
        .create_started_live_ride(1_700_000_000_000, 100, None)
        .unwrap();
    database
        .save_music_event(ride, MusicHistoryPolicy::OpaqueItem, 0, music_event())
        .unwrap();
    let connection = Connection::open(&path).unwrap();
    connection.execute(
        "WITH RECURSIVE numbers(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM numbers WHERE n < 512)
         INSERT INTO ride_music_event
             (ride_id, sequence, provider, kind, monotonic_at_ms, wall_clock_at_ms, clock_uncertainty_milliseconds)
         SELECT ?1, n, 'apple_music', 'play', 110, 1700000000110 + n, 5 FROM numbers",
        [ride.uuid().to_string()],
    ).unwrap();
    assert!(matches!(
        database.music_events(ride),
        Err(StorageError::MusicTimelineFull)
    ));
    for sequence in [513, 514] {
        assert!(matches!(
            database.save_music_event(
                ride,
                MusicHistoryPolicy::OpaqueItem,
                sequence,
                music_event()
            ),
            Err(StorageError::MusicTimelineFull)
        ));
    }
    let count: u64 = connection
        .query_row(
            "SELECT COUNT(*) FROM ride_music_event WHERE ride_id = ?1",
            [ride.uuid().to_string()],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(count, 513);
    drop(connection);
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn music_schema_bounds_utf8_text_by_bytes() {
    let _guard = test_guard();
    let path = music_test_path();
    let database = RideDatabase::open(&path).unwrap();
    let ride = database
        .create_started_live_ride(1_700_000_000_000, 100, None)
        .unwrap();
    database.shutdown().unwrap();

    let connection = Connection::open(&path).unwrap();
    let title = "é".repeat(257);
    let result = connection.execute(
        "INSERT INTO ride_music_event
            (ride_id, sequence, provider, title, kind, monotonic_at_ms,
             wall_clock_at_ms, clock_uncertainty_milliseconds)
         VALUES (?1, 0, 'spotify', ?2, 'play', 110, 1700000000110, 5)",
        rusqlite::params![ride.uuid().to_string(), title],
    );
    assert!(
        result.is_err(),
        "music text bounds must use UTF-8 byte length"
    );
    drop(connection);
    let _ = std::fs::remove_file(path);
}

#[test]
fn music_v16_migration_rebuilds_utf8_text_bounds() {
    let _guard = test_guard();
    let path = music_test_path();
    let database = RideDatabase::open(&path).unwrap();
    let ride = database
        .create_started_live_ride(1_700_000_000_000, 100, None)
        .unwrap();
    database.shutdown().unwrap();

    let connection = Connection::open(&path).unwrap();
    remove_current_bms_storage(&connection);
    connection
        .execute_batch(
            "ALTER TABLE ride_music_event RENAME TO ride_music_event_current;
             CREATE TABLE ride_music_event (
                 ride_id TEXT NOT NULL REFERENCES rides(id) ON DELETE CASCADE,
                 sequence INTEGER NOT NULL CHECK (sequence >= 0),
                 provider TEXT NOT NULL CHECK (provider IN ('apple_music', 'spotify')),
                 item_identifier TEXT CHECK (item_identifier IS NULL OR length(item_identifier) BETWEEN 1 AND 256),
                 title TEXT CHECK (title IS NULL OR length(title) BETWEEN 1 AND 512),
                 artist TEXT CHECK (artist IS NULL OR length(artist) BETWEEN 1 AND 512),
                 kind TEXT NOT NULL CHECK (kind IN ('play', 'pause', 'skip', 'item_changed', 'provider_disconnected')),
                 monotonic_at_ms INTEGER NOT NULL CHECK (monotonic_at_ms >= 0),
                 wall_clock_at_ms INTEGER NOT NULL CHECK (wall_clock_at_ms >= 0),
                 clock_uncertainty_milliseconds INTEGER NOT NULL CHECK (clock_uncertainty_milliseconds >= 0),
                 PRIMARY KEY (ride_id, sequence)
             );",
        )
        .unwrap();
    let legacy_title = "é".repeat(300);
    connection
        .execute(
            "INSERT INTO ride_music_history (ride_id, policy) VALUES (?1, 'human_readable')",
            [ride.uuid().to_string()],
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO ride_music_event
                (ride_id, sequence, provider, title, kind, monotonic_at_ms,
                 wall_clock_at_ms, clock_uncertainty_milliseconds)
             VALUES (?1, 0, 'spotify', ?2, 'play', 110, 1700000000110, 5)",
            rusqlite::params![ride.uuid().to_string(), legacy_title],
        )
        .unwrap();
    connection
        .execute_batch(
            "DROP TABLE ride_music_event_current;
             ALTER TABLE ride_music_history DROP COLUMN last_observed_at_ms;
             ALTER TABLE ride_music_history DROP COLUMN deleted;
             DROP TABLE phone_alarm_preferences;
             DROP TABLE IF EXISTS ride_recording_preferences;
             DROP TABLE live_capture_ble_semantic_telemetry;
             DROP TABLE live_capture_ble_raw_telemetry_fields;
             DROP TABLE live_capture_ble_observations;
             DROP TABLE live_capture_location_observations;
             DROP TABLE live_capture_events;
             DROP TABLE live_capture_sessions;
             PRAGMA user_version = 16;",
        )
        .unwrap();
    drop(connection);

    let database = RideDatabase::open(&path).unwrap();
    let history = database.music_history(ride).unwrap();
    assert_eq!(history.status, crate::MusicHistoryStatus::Available);
    assert_eq!(history.events.len(), 1);
    assert_eq!(history.events[0].title(), None);
    database.shutdown().unwrap();
    let connection = Connection::open(&path).unwrap();
    let title = "é".repeat(257);
    let result = connection.execute(
        "INSERT INTO ride_music_event
            (ride_id, sequence, provider, title, kind, monotonic_at_ms,
             wall_clock_at_ms, clock_uncertainty_milliseconds)
         VALUES (?1, 1, 'spotify', ?2, 'play', 110, 1700000000110, 5)",
        rusqlite::params![ride.uuid().to_string(), title],
    );
    assert!(
        result.is_err(),
        "upgraded v16 schema must enforce byte bounds"
    );
    drop(connection);
    let _ = std::fs::remove_file(path);
}

#[test]
fn music_history_rejects_sequence_gaps_on_read() {
    let _guard = test_guard();
    let path = music_test_path();
    let database = RideDatabase::open(&path).unwrap();
    let ride = database
        .create_started_live_ride(1_700_000_000_000, 100, None)
        .unwrap();
    for sequence in 0..3 {
        database
            .save_music_event(
                ride,
                MusicHistoryPolicy::OpaqueItem,
                sequence,
                music_event(),
            )
            .unwrap();
    }
    database.shutdown().unwrap();
    let connection = Connection::open(&path).unwrap();
    connection
        .execute(
            "DELETE FROM ride_music_event WHERE ride_id = ?1 AND sequence = 1",
            [ride.uuid().to_string()],
        )
        .unwrap();
    drop(connection);

    let database = RideDatabase::open(&path).unwrap();
    assert!(matches!(
        database.music_history(ride),
        Err(StorageError::MusicSequenceGap {
            sequence: 2,
            expected: 1
        })
    ));
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn redacted_history_masks_inconsistent_durable_metadata_on_read() {
    let _guard = test_guard();
    let path = music_test_path();
    let database = RideDatabase::open(&path).unwrap();
    let ride = database
        .create_started_live_ride(1_700_000_000_000, 100, None)
        .unwrap();
    let event = MusicRideEvent::new(
        MusicProvider::Spotify,
        Some("track-1".to_owned()),
        Some("Private title".to_owned()),
        Some("Private artist".to_owned()),
        MusicRideEventKind::Play,
        MusicEventTiming {
            observed_at: None,
            monotonic_at: MonotonicTimestamp::new(110),
            wall_clock_at: WallClockUnixTimestamp::new(1_700_000_000_110),
            clock_uncertainty_milliseconds: 5,
        },
    )
    .unwrap();
    database
        .save_music_event(ride, MusicHistoryPolicy::HumanReadable, 0, event)
        .unwrap();
    database
        .save_music_history_policy(ride, MusicHistoryPolicy::OpaqueItem)
        .unwrap();
    database.shutdown().unwrap();
    let connection = Connection::open(&path).unwrap();
    connection
        .execute(
            "UPDATE ride_music_event SET title = 'Private title', artist = 'Private artist'
             WHERE ride_id = ?1",
            [ride.uuid().to_string()],
        )
        .unwrap();
    drop(connection);
    let database = RideDatabase::open(&path).unwrap();
    let history = database.music_history(ride).unwrap();
    assert_eq!(history.status, crate::MusicHistoryStatus::Redacted);
    assert_eq!(history.events.len(), 1);
    assert_eq!(
        history.events[0]
            .item_identifier()
            .map(cutout_music::MusicIdentifier::as_str),
        Some("track-1")
    );
    assert_eq!(history.events[0].title(), None);
    assert_eq!(history.events[0].artist(), None);
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn live_music_write_rejects_an_invalid_durable_prefix() {
    let _guard = test_guard();
    let path = music_test_path();
    let database = RideDatabase::open(&path).unwrap();
    let ride = database
        .create_started_live_ride(1_700_000_000_000, 100, None)
        .unwrap();
    for sequence in 0..3 {
        database
            .save_music_event(
                ride,
                MusicHistoryPolicy::HumanReadable,
                sequence,
                music_event(),
            )
            .unwrap();
    }
    database.shutdown().unwrap();
    let connection = Connection::open(&path).unwrap();
    connection
        .execute(
            "UPDATE ride_music_event SET monotonic_at_ms = 50
             WHERE ride_id = ?1 AND sequence = 1",
            [ride.uuid().to_string()],
        )
        .unwrap();
    drop(connection);
    let database = RideDatabase::open(&path).unwrap();
    database
        .transition_at(ride, RideEvent::Resume, 120)
        .unwrap();
    let result = database.record_music_event(ride, music_event());
    assert!(
        matches!(result, Err(StorageError::MusicEventOutOfOrder { .. })),
        "unexpected result: {result:?}"
    );
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn failed_policy_validation_does_not_commit_a_privacy_upgrade() {
    let _guard = test_guard();
    let path = music_test_path();
    let database = RideDatabase::open(&path).unwrap();
    let ride = database
        .create_started_live_ride(1_700_000_000_000, 100, None)
        .unwrap();
    database
        .save_music_event(ride, MusicHistoryPolicy::OpaqueItem, 0, music_event())
        .unwrap();
    database.shutdown().unwrap();
    let connection = Connection::open(&path).unwrap();
    connection
        .execute(
            "UPDATE ride_music_event SET item_identifier = ' '
             WHERE ride_id = ?1",
            [ride.uuid().to_string()],
        )
        .unwrap();
    drop(connection);
    let database = RideDatabase::open(&path).unwrap();
    assert!(
        database
            .save_music_history_policy(ride, MusicHistoryPolicy::HumanReadable)
            .is_err()
    );
    assert_eq!(
        database.music_history_policy(ride).unwrap(),
        MusicHistoryPolicy::OpaqueItem
    );
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn music_v16_migration_rejects_foreign_database_without_mutating_it() {
    let _guard = test_guard();
    let path = music_test_path();
    let connection = Connection::open(&path).unwrap();
    connection
        .execute_batch(
            "CREATE TABLE unrelated (value TEXT);
         INSERT INTO unrelated VALUES ('keep');
         DROP TABLE IF EXISTS ride_recording_preferences; PRAGMA user_version = 16;",
        )
        .unwrap();
    drop(connection);
    assert!(matches!(
        RideDatabase::open(&path),
        Err(StorageError::InvalidDatabaseIdentity)
    ));
    let connection = Connection::open(&path).unwrap();
    let version: u64 = connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(version, 16);
    let value: String = connection
        .query_row("SELECT value FROM unrelated", [], |row| row.get(0))
        .unwrap();
    assert_eq!(value, "keep");
    drop(connection);
    let _ = std::fs::remove_file(path);
}

fn pevcap_header() -> PevcapHeader {
    PevcapHeader::new(
        WallClockUnixTimestamp::new(1_700_000_000_000),
        "darwin",
        None,
        &[],
        &[],
        None,
        None,
        "test",
        [0; 32],
        &[],
    )
    .unwrap()
}

fn pevcap_phone_location(
    monotonic_ms: u64,
    latitude_degrees: f64,
    horizontal_accuracy_meters: Option<f64>,
) -> PevcapPhoneLocation {
    PevcapPhoneLocation {
        wall_clock_unix_ms: 1_700_000_000_000 + monotonic_ms,
        latitude_degrees,
        longitude_degrees: -105.0,
        altitude_meters: 1_600.0,
        horizontal_accuracy_meters,
        vertical_accuracy_meters: None,
        speed_meters_per_second: None,
        speed_accuracy_meters_per_second: None,
        course_degrees: None,
        course_accuracy_degrees: None,
    }
}

fn pevcap_location_record(
    monotonic_ms: u64,
    latitude_degrees: f64,
    horizontal_accuracy_meters: Option<f64>,
) -> PevcapRecord {
    PevcapRecord::link_up(MonotonicTimestamp::new(monotonic_ms), None).with_phone_location(
        pevcap_phone_location(monotonic_ms, latitude_degrees, horizontal_accuracy_meters),
    )
}

fn pevcap_preview_variant(
    preview: &PevcapImportPreview,
    artifact_size: u64,
    record_count: u64,
    location_count: u64,
    duration_milliseconds: u64,
    outcome: PevcapImportOutcome,
    warnings: Vec<PevcapImportWarning>,
) -> PevcapImportPreview {
    PevcapImportPreview::from_parts(
        preview.source_path().to_owned(),
        preview.encoding(),
        preview.artifact_digest().to_owned(),
        artifact_size,
        record_count,
        location_count,
        duration_milliseconds,
        outcome,
        warnings,
    )
}

fn assert_duplicate_preview_variants_rejected(
    database: &RideDatabase,
    preview: &PevcapImportPreview,
) {
    let variants = [
        pevcap_preview_variant(
            preview,
            preview.artifact_size(),
            preview.record_count() + 1,
            preview.location_count(),
            preview.duration_milliseconds(),
            preview.outcome(),
            preview.warnings().to_vec(),
        ),
        pevcap_preview_variant(
            preview,
            preview.artifact_size(),
            preview.record_count(),
            preview.location_count() + 1,
            preview.duration_milliseconds(),
            preview.outcome(),
            preview.warnings().to_vec(),
        ),
        pevcap_preview_variant(
            preview,
            preview.artifact_size(),
            preview.record_count(),
            preview.location_count(),
            preview.duration_milliseconds() + 1,
            preview.outcome(),
            preview.warnings().to_vec(),
        ),
        pevcap_preview_variant(
            preview,
            preview.artifact_size(),
            preview.record_count(),
            preview.location_count(),
            preview.duration_milliseconds(),
            PevcapImportOutcome::CaptureOnly,
            vec![PevcapImportWarning::NoRouteLocations],
        ),
        pevcap_preview_variant(
            preview,
            preview.artifact_size(),
            preview.record_count(),
            preview.location_count(),
            preview.duration_milliseconds(),
            preview.outcome(),
            vec![PevcapImportWarning::NoRouteLocations],
        ),
        pevcap_preview_variant(
            preview,
            preview.artifact_size() + 1,
            preview.record_count(),
            preview.location_count(),
            preview.duration_milliseconds(),
            preview.outcome(),
            preview.warnings().to_vec(),
        ),
    ];
    for preview in variants {
        assert!(matches!(
            database.confirm_pevcap_import(&preview, 1_700_000_000_001),
            Err(StorageError::PevcapPreviewChanged)
        ));
    }
}

fn create_legacy_schema(path: &std::path::Path, version: i64) {
    let connection = Connection::open(path).unwrap();
    connection
        .execute_batch(
            "
            CREATE TABLE rides (
                id TEXT PRIMARY KEY NOT NULL,
                source TEXT NOT NULL,
                state TEXT NOT NULL,
                created_at_ms INTEGER NOT NULL,
                updated_at_ms INTEGER NOT NULL,
                point_count INTEGER NOT NULL,
                distance_mm INTEGER NOT NULL
            );
            CREATE TABLE ride_points (
                ride_id TEXT NOT NULL,
                sequence INTEGER NOT NULL,
                monotonic_ms INTEGER NOT NULL,
                wall_clock_ms INTEGER NOT NULL,
                latitude_e7 INTEGER NOT NULL,
                longitude_e7 INTEGER NOT NULL,
                horizontal_accuracy_mm INTEGER,
                source TEXT NOT NULL,
                PRIMARY KEY (ride_id, sequence)
            );
            ",
        )
        .unwrap();
    if version >= 2 {
        connection
            .execute_batch(
                "
                CREATE TABLE selected_device (
                    id INTEGER PRIMARY KEY CHECK (id = 1),
                    platform_identifier TEXT NOT NULL,
                    updated_at_ms INTEGER NOT NULL
                );
                CREATE TABLE voltage_sag_models (
                    device_identity TEXT PRIMARY KEY NOT NULL,
                    schema_version INTEGER NOT NULL,
                    effective_resistance_milliohms INTEGER NOT NULL,
                    observations INTEGER NOT NULL,
                    hardware_verified INTEGER NOT NULL,
                    last_learned_wall_clock_ms INTEGER NOT NULL
                );
                CREATE TABLE ride_session_marker (
                    id INTEGER PRIMARY KEY CHECK (id = 1),
                    marker BLOB NOT NULL
                );
                ",
            )
            .unwrap();
    }
    connection
        .pragma_update(None, "user_version", version)
        .unwrap();
}

#[test]
fn database_owns_one_service_and_reopens_persisted_rides() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let first = RideDatabase::open(&path).unwrap();
    let second = RideDatabase::open(&path).unwrap();
    assert_eq!(first.service_id(), second.service_id());
    assert!(first.capabilities().unwrap().sqlite_version().major() >= 3);

    let ride = first
        .create_ride(RideSource::Live, 1_600_000_000_000)
        .unwrap();
    first.transition(ride, RideEvent::Start).unwrap();
    let sample = LocationSample::new(
        Coordinate::from_degrees(40.0, -105.0).unwrap(),
        1_000,
        1_700_000_000_000,
        None,
        LocationSource::Live,
    );
    assert_eq!(
        first.append_location(ride, sample).unwrap(),
        LocationAdmission::Accepted
    );
    let second_sample = LocationSample::new(
        Coordinate::from_degrees(40.001, -105.001).unwrap(),
        2_500,
        1_700_000_002_500,
        None,
        LocationSource::Live,
    );
    assert_eq!(
        first.append_location(ride, second_sample).unwrap(),
        LocationAdmission::Accepted
    );
    let export_path = std::env::temp_dir().join(format!(
        "libcutout-persistence-timestamp-{}.json",
        uuid::Uuid::new_v4()
    ));
    first.export_ride_json(ride, &export_path).unwrap();
    let export = std::fs::read_to_string(&export_path).unwrap();
    assert!(export.contains("\"created_at_ms\":1600000000000"));
    assert!(!export.contains("\"updated_at_ms\":1600000000000"));
    let _ = std::fs::remove_file(export_path);
    assert_eq!(
        first.append_location(ride, second_sample).unwrap(),
        LocationAdmission::Duplicate
    );
    first.transition(ride, RideEvent::Stop).unwrap();
    first.transition(ride, RideEvent::Save).unwrap();
    first.shutdown().unwrap();

    let reopened = RideDatabase::open(&path).unwrap();
    let summary = reopened.summary(ride).unwrap();
    assert_eq!(summary.point_count().as_u64(), 2);
    reopened.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn database_integrity_check_runs_on_demand() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-integrity-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();

    database.integrity_check().unwrap();

    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn current_database_repairs_monotonic_ride_creation_times() {
    let _guard = test_guard();
    let mut connection = Connection::open_in_memory().unwrap();
    crate::storage::create_current_schema(&connection).unwrap();
    connection
        .execute(
            "INSERT INTO rides
             (id, source, state, created_at_ms, updated_at_ms, point_count, distance_mm)
             VALUES (?1, 'live', 'saved', 1_000, 1_700_000_002_000, 2, 1)",
            ["00000000-0000-0000-0000-000000000001"],
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO ride_segments
                (ride_id, segment_id, sequence, start_reason, source,
                 started_monotonic_ms, started_wall_clock_ms)
             VALUES (?1, 0, 0, 'initial', 'live', 0, 1_700_000_000_000)",
            ["00000000-0000-0000-0000-000000000001"],
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO ride_points
             (ride_id, sequence, segment_id, telemetry_state, monotonic_ms, wall_clock_ms,
              latitude_e7, longitude_e7, horizontal_accuracy_mm, source)
             VALUES (?1, 0, 0, 0, 1_000, 1_700_000_001_000, 400000000, -105000000, NULL, 'live')",
            ["00000000-0000-0000-0000-000000000001"],
        )
        .unwrap();

    crate::storage::repair_legacy_ride_creation_times(&mut connection).unwrap();

    let (created_at_ms, monotonic_created_at_ms): (u64, Option<u64>) = connection
        .query_row(
            "SELECT created_at_ms, monotonic_created_at_ms FROM rides WHERE id = ?1",
            ["00000000-0000-0000-0000-000000000001"],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(created_at_ms, 1_700_000_001_000);
    assert_eq!(monotonic_created_at_ms, Some(1_000));
}

#[test]
fn ride_updates_follow_domain_timestamps_without_regressing() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-domain-time-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let created_at_ms = 10_000_000_000_000;
    let sample_at_ms = created_at_ms + 1_000;
    let ride = database
        .create_ride(RideSource::Live, created_at_ms)
        .unwrap();

    database.transition(ride, RideEvent::Start).unwrap();
    let sample = LocationSample::new(
        Coordinate::from_degrees(40.0, -105.0).unwrap(),
        1_000,
        sample_at_ms,
        None,
        LocationSource::Live,
    );
    assert_eq!(
        database.append_location(ride, sample).unwrap(),
        LocationAdmission::Accepted
    );
    database.transition(ride, RideEvent::Stop).unwrap();
    database.transition(ride, RideEvent::Save).unwrap();

    let page = database
        .list_rides(None, QueryLimit::new(1).unwrap())
        .unwrap();
    assert_eq!(page.rides()[0].updated_at_milliseconds(), sample_at_ms);

    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn queued_location_reports_worker_rejection() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-queued-location-error-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let ride = database.create_ride(RideSource::Live, 1_000).unwrap();
    let sample = LocationSample::new(
        Coordinate::from_degrees(40.0, -105.0).unwrap(),
        1_001,
        1_700_000_000_001,
        None,
        LocationSource::Live,
    );

    assert!(matches!(
        database.append_location_with_segment_and_telemetry(
            ride,
            sample,
            0,
            RouteTelemetryState::GpsOnly,
        ),
        Err(StorageError::InvalidRideState(RideLifecycleState::Draft))
    ));

    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn queued_location_returns_durable_admission() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-queued-location-admission-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let ride = database
        .create_ride(RideSource::Live, 1_700_000_000_000)
        .unwrap();
    database.transition(ride, RideEvent::Start).unwrap();
    let sample = LocationSample::new(
        Coordinate::from_degrees(40.0, -105.0).unwrap(),
        1_001,
        1_700_000_000_001,
        None,
        LocationSource::Live,
    );

    assert_eq!(
        database
            .append_location_with_segment_and_telemetry(
                ride,
                sample,
                0,
                RouteTelemetryState::GpsOnly,
            )
            .unwrap(),
        LocationAdmission::Accepted
    );
    assert_eq!(
        database
            .append_location_with_segment_and_telemetry(
                ride,
                sample,
                0,
                RouteTelemetryState::GpsOnly,
            )
            .unwrap(),
        LocationAdmission::Duplicate
    );

    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn durable_location_admission_matches_route_policy() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-route-policy-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let ride = database
        .create_ride(RideSource::Live, 1_700_000_000_000)
        .unwrap();
    database.transition(ride, RideEvent::Start).unwrap();

    let first = LocationSample::new(
        Coordinate::from_degrees(40.0, -105.0).unwrap(),
        1_000,
        1_700_000_000_000,
        None,
        LocationSource::Live,
    );
    assert_eq!(
        database.append_location(ride, first).unwrap(),
        LocationAdmission::Accepted
    );

    let low_accuracy = LocationSample::new(
        Coordinate::from_degrees(40.0, -105.0).unwrap(),
        1_001,
        1_700_000_000_001,
        Some(100_001),
        LocationSource::Live,
    );
    assert_eq!(
        database.append_location(ride, low_accuracy).unwrap(),
        LocationAdmission::AccuracyTooLow
    );

    let unrealistic_jump = LocationSample::new(
        Coordinate::from_degrees(40.001, -105.0).unwrap(),
        1_002,
        1_700_000_000_002,
        None,
        LocationSource::Live,
    );
    assert_eq!(
        database.append_location(ride, unrealistic_jump).unwrap(),
        LocationAdmission::UnrealisticJump
    );

    assert_eq!(database.summary(ride).unwrap().point_count().as_u64(), 1);
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn queued_location_write_returns_before_worker_completion_and_can_be_polled() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-queued-location-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let ride = database
        .create_ride(RideSource::Live, 1_700_000_000_000)
        .unwrap();
    database.transition(ride, RideEvent::Start).unwrap();
    let sample = LocationSample::new(
        Coordinate::from_degrees(40.0, -105.0).unwrap(),
        1_001,
        1_700_000_000_001,
        None,
        LocationSource::Live,
    );

    let started = Instant::now();
    let mut pending = database
        .queue_location(
            ride,
            sample,
            RideMapSegmentId::new(0),
            RideSegmentStartReason::Initial,
            RouteTelemetryState::GpsOnly,
        )
        .unwrap();
    assert!(started.elapsed() < Duration::from_millis(100));
    let result = loop {
        if let Some(result) = pending.try_result() {
            break result;
        }
        std::thread::yield_now();
    };
    let result = result.unwrap();
    assert_eq!(result.admission(), LocationAdmission::Accepted);
    assert_eq!(result.sequence(), Some(0));
    assert!(pending.try_result().is_none());

    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn queued_location_write_wait_consumes_and_does_not_lose_result() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-queued-location-consumption-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let ride = database.create_ride(RideSource::Live, 1_000).unwrap();
    database.transition(ride, RideEvent::Start).unwrap();
    let sample = LocationSample::new(
        Coordinate::from_degrees(40.0, -105.0).unwrap(),
        1_001,
        1_700_000_000_001,
        None,
        LocationSource::Live,
    );
    let mut pending = database
        .queue_location(
            ride,
            sample,
            RideMapSegmentId::new(0),
            RideSegmentStartReason::Initial,
            RouteTelemetryState::GpsOnly,
        )
        .unwrap();

    let result = pending
        .wait_result_until(Instant::now() + Duration::from_secs(1))
        .expect("worker should return a result")
        .expect("deadline should include the result")
        .expect("location write should be accepted");
    assert_eq!(result.admission(), LocationAdmission::Accepted);
    assert!(pending.try_result().is_none());
    assert!(matches!(
        pending.wait_result_until(Instant::now()),
        Ok(None)
    ));

    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn queued_location_write_can_bound_wait_for_a_delayed_worker() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-queued-location-deadline-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let ride = database.create_ride(RideSource::Live, 1_000).unwrap();
    database.transition(ride, RideEvent::Start).unwrap();

    let (entered_sender, entered_receiver) = std::sync::mpsc::sync_channel(0);
    let (release_sender, release_receiver) = std::sync::mpsc::sync_channel(0);
    database
        .install_route_projection_test_gate(entered_sender, release_receiver)
        .unwrap();
    let sample = LocationSample::new(
        Coordinate::from_degrees(40.0, -105.0).unwrap(),
        1_001,
        1_700_000_000_001,
        None,
        LocationSource::Live,
    );
    let mut pending = database
        .queue_location(
            ride,
            sample,
            RideMapSegmentId::new(0),
            RideSegmentStartReason::Initial,
            RouteTelemetryState::GpsOnly,
        )
        .unwrap();
    entered_receiver
        .recv_timeout(Duration::from_secs(1))
        .expect("location write reaches the deliberate worker gate");

    assert!(matches!(
        pending.wait_result_until(Instant::now()),
        Ok(None)
    ));
    release_sender.send(()).unwrap();
    assert!(matches!(
        pending.wait_result(),
        Ok(Ok(result)) if result.admission() == LocationAdmission::Accepted
    ));

    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn queued_location_write_can_bound_wait_for_a_worker_gate() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-queued-location-worker-gate-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let ride = database.create_ride(RideSource::Live, 1_000).unwrap();
    database.transition(ride, RideEvent::Start).unwrap();

    let (entered_sender, entered_receiver) = std::sync::mpsc::sync_channel(0);
    let (release_sender, release_receiver) = std::sync::mpsc::sync_channel(0);
    let sample = LocationSample::new(
        Coordinate::from_degrees(40.0, -105.0).unwrap(),
        1_001,
        1_700_000_000_001,
        None,
        LocationSource::Live,
    );
    let mut pending = database
        .enqueue_location_with_worker_gate_for_test(
            ride,
            sample,
            RideMapSegmentId::new(0),
            RouteTelemetryState::GpsOnly,
            entered_sender,
            release_receiver,
        )
        .unwrap();
    entered_receiver
        .recv_timeout(Duration::from_secs(1))
        .expect("location write reaches the worker gate before SQLite");

    assert!(matches!(
        pending.wait_result_until(Instant::now()),
        Ok(None)
    ));
    release_sender.send(()).unwrap();
    assert!(matches!(
        pending.wait_result(),
        Ok(Ok(result)) if result.admission() == LocationAdmission::Accepted
    ));

    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn queued_lifecycle_transition_does_not_wait_for_sqlite() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-queued-lifecycle-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let ride = database.create_ride(RideSource::Live, 1_000).unwrap();
    database
        .transition_at(ride, RideEvent::Start, 1_000)
        .unwrap();

    let (entered_sender, entered_receiver) = std::sync::mpsc::sync_channel(0);
    let (release_sender, release_receiver) = std::sync::mpsc::sync_channel(0);
    let sample = LocationSample::new(
        Coordinate::from_degrees(40.0, -105.0).unwrap(),
        1_001,
        1_700_000_000_001,
        None,
        LocationSource::Live,
    );
    let _pending_location = database
        .enqueue_location_with_worker_gate_for_test(
            ride,
            sample,
            RideMapSegmentId::new(0),
            RouteTelemetryState::GpsOnly,
            entered_sender,
            release_receiver,
        )
        .unwrap();
    entered_receiver
        .recv_timeout(Duration::from_secs(1))
        .expect("location write reaches the deliberate worker gate");

    let pending = database
        .queue_transition_at(ride, RideEvent::Pause, 1_002)
        .expect("lifecycle submission returns while SQLite is held");

    release_sender.send(()).unwrap();
    assert_eq!(pending.wait_result().unwrap(), RideLifecycleState::Paused);
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn consumed_location_write_reports_worker_failure_and_recovers() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-worker-failure-location-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let ride = database.create_ride(RideSource::Live, 1_000).unwrap();
    database.transition(ride, RideEvent::Start).unwrap();

    let (entered_sender, entered_receiver) = std::sync::mpsc::sync_channel(0);
    let sample = LocationSample::new(
        Coordinate::from_degrees(40.0, -105.0).unwrap(),
        1_001,
        1_700_000_000_001,
        None,
        LocationSource::Live,
    );
    let mut pending = database
        .enqueue_location_with_worker_failure_for_test(
            ride,
            sample,
            0,
            RouteTelemetryState::GpsOnly,
            entered_sender,
        )
        .unwrap();
    entered_receiver
        .recv_timeout(Duration::from_secs(1))
        .expect("worker consumed the location before failing");

    assert!(matches!(
        pending.wait_result_until(Instant::now() + Duration::from_secs(1)),
        Err(StorageError::ResponseDropped)
    ));
    let deadline = Instant::now() + Duration::from_secs(1);
    let mut recovery = Err(StorageError::WorkerStopped);
    while Instant::now() < deadline {
        recovery = database
            .reopen()
            .and_then(|database| database.capabilities());
        if recovery.is_ok() {
            break;
        }
        std::thread::yield_now();
    }
    assert!(
        recovery.is_ok(),
        "worker should recover in place: {recovery:?}"
    );
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn database_reopens_after_an_unexpected_worker_exit() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-worker-recovery-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let stale_handle = database.clone();

    database.stop_worker_for_test().unwrap();
    // Commands on a stale handle transparently reacquire the process-wide service.
    assert!(stale_handle.capabilities().is_ok());

    let recovered = stale_handle.reopen().unwrap();
    assert_eq!(recovered.service_id(), stale_handle.service_id());
    assert!(recovered.capabilities().is_ok());

    recovered.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn database_commands_restart_the_worker_after_an_unexpected_exit() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-worker-auto-recovery-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let service_id = database.service_id();

    database.stop_worker_for_test().unwrap();
    assert!(database.capabilities().is_ok());
    assert_eq!(database.service_id(), service_id);

    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}
#[test]
fn shutdown_prevents_stale_handles_from_restarting_the_worker() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-worker-shutdown-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let stale_handle = database.clone();

    database.begin_shutdown_for_test().unwrap();
    database.stop_worker_for_test().unwrap();
    assert!(matches!(
        stale_handle.capabilities(),
        Err(StorageError::WorkerStopped)
    ));

    drop(stale_handle);
    drop(database);
    RideDatabase::open(&path).unwrap().shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn ride_history_duration_is_derived_from_rust_monotonic_state() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-duration-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let ride = database
        .create_ride(RideSource::Live, 1_700_000_000_000)
        .unwrap();
    database.transition(ride, RideEvent::Start).unwrap();
    let first = LocationSample::new(
        Coordinate::from_degrees(40.0, -105.0).unwrap(),
        3_000,
        1_700_000_003_000,
        None,
        LocationSource::Live,
    );
    let second = LocationSample::new(
        Coordinate::from_degrees(40.0001, -105.0).unwrap(),
        5_000,
        1_700_000_005_000,
        None,
        LocationSource::Live,
    );
    database.append_location(ride, first).unwrap();
    database.append_location(ride, second).unwrap();

    let page = database
        .list_rides(None, QueryLimit::new(1).unwrap())
        .unwrap();
    assert_eq!(page.rides()[0].duration_milliseconds(), 2_000);
    assert_eq!(
        database
            .find_ride(ride)
            .unwrap()
            .unwrap()
            .duration_milliseconds(),
        2_000
    );

    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn monotonic_ride_start_is_persisted_separately_from_wall_clock_ordering() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-monotonic-ride-start-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let ride = database
        .create_ride_with_monotonic_start(RideSource::Live, 1_700_000_000_000, Some(1_000))
        .unwrap();
    database.transition(ride, RideEvent::Start).unwrap();
    database
        .append_location(
            ride,
            LocationSample::new(
                Coordinate::from_degrees(40.0, -105.0).unwrap(),
                2_000,
                1_700_000_001_000,
                None,
                LocationSource::Live,
            ),
        )
        .unwrap();
    database.shutdown().unwrap();

    let database = RideDatabase::open(&path).unwrap();
    let record = database.find_ride(ride).unwrap().unwrap();
    assert_eq!(record.created_at_milliseconds(), 1_700_000_000_000);
    assert_eq!(record.monotonic_created_at_milliseconds(), Some(1_000));
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn lifecycle_transition_uses_latest_durable_location_timestamp() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-lifecycle-watermark-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let ride = database
        .create_ride_with_monotonic_start(RideSource::Live, 1_700_000_000_000, Some(1_000))
        .unwrap();
    database
        .transition_at(ride, RideEvent::Start, 1_000)
        .unwrap();
    database
        .append_location(
            ride,
            LocationSample::new(
                Coordinate::from_degrees(40.0, -105.0).unwrap(),
                5_000,
                1_700_000_004_000,
                None,
                LocationSource::Live,
            ),
        )
        .unwrap();
    database
        .transition_at(ride, RideEvent::Pause, 3_000)
        .unwrap();

    let record = database.find_ride(ride).unwrap().unwrap();
    assert_eq!(record.paused_at_milliseconds(), Some(5_000));
    assert_eq!(record.duration_milliseconds(), 4_000);

    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}
#[test]
fn lifecycle_timing_is_persisted_across_pause_and_reopen() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-lifecycle-timing-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let ride = database
        .create_ride_with_monotonic_start(RideSource::Live, 1_700_000_000_000, Some(1_000))
        .unwrap();
    database
        .transition_at(ride, RideEvent::Start, 1_000)
        .unwrap();
    database
        .transition_at(ride, RideEvent::Pause, 3_000)
        .unwrap();
    database
        .transition_at(ride, RideEvent::Resume, 5_000)
        .unwrap();
    database
        .transition_at(ride, RideEvent::Stop, 7_000)
        .unwrap();
    let record = database.find_ride(ride).unwrap().unwrap();
    assert_eq!(record.paused_duration_milliseconds(), 2_000);
    assert_eq!(record.completed_duration_milliseconds(), 4_000);
    database.shutdown().unwrap();

    let database = RideDatabase::open(&path).unwrap();
    let restored = database.find_ride(ride).unwrap().unwrap();
    assert_eq!(restored.paused_duration_milliseconds(), 2_000);
    assert_eq!(restored.completed_duration_milliseconds(), 4_000);
    assert_eq!(restored.duration_milliseconds(), 4_000);
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn saved_ride_keeps_the_terminal_recording_watermark_after_reopen() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-terminal-watermark-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let stopped = database
        .create_ride_with_monotonic_start(RideSource::Live, 1_700_000_000_000, Some(1_000))
        .unwrap();
    for (event, at) in [
        (RideEvent::Start, 1_000),
        (RideEvent::Pause, 3_000),
        (RideEvent::Resume, 5_000),
        (RideEvent::Stop, 7_000),
        (RideEvent::Save, 50_000),
    ] {
        database.transition_at(stopped, event, at).unwrap();
    }
    let interrupted = database
        .create_ride_with_monotonic_start(RideSource::Live, 1_700_000_100_000, Some(1_000))
        .unwrap();
    for (event, at) in [
        (RideEvent::Start, 1_000),
        (RideEvent::Interrupt, 3_000),
        (RideEvent::Save, 50_000),
    ] {
        database.transition_at(interrupted, event, at).unwrap();
    }
    database.shutdown().unwrap();

    let database = RideDatabase::open(&path).unwrap();
    for (ride, watermark, duration) in [(stopped, 7_000, 4_000), (interrupted, 3_000, 2_000)] {
        let record = database.find_ride(ride).unwrap().unwrap();
        assert_eq!(record.state(), RideLifecycleState::Saved);
        assert_eq!(record.monotonic_last_event_milliseconds(), Some(watermark));
        assert_eq!(record.duration_milliseconds(), duration);
    }
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn interrupted_ride_can_resume_without_counting_downtime() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-interrupted-resume-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let ride = database
        .create_ride_with_monotonic_start(RideSource::Live, 1_700_000_000_000, Some(1_000))
        .unwrap();
    database
        .transition_at(ride, RideEvent::Start, 1_000)
        .unwrap();
    database
        .transition_at(ride, RideEvent::Interrupt, 3_000)
        .unwrap();
    assert_eq!(
        database
            .find_ride(ride)
            .unwrap()
            .unwrap()
            .duration_milliseconds(),
        2_000
    );
    database
        .transition_at(ride, RideEvent::Resume, 8_000)
        .unwrap();
    let resumed = database.find_ride(ride).unwrap().unwrap();
    assert_eq!(resumed.state(), RideLifecycleState::Active);
    assert_eq!(resumed.duration_milliseconds(), 2_000);
    database
        .append_location(
            ride,
            LocationSample::new(
                Coordinate::from_degrees(40.0, -105.0).unwrap(),
                9_000,
                1_700_000_009_000,
                None,
                LocationSource::Live,
            ),
        )
        .unwrap();
    assert_eq!(
        database
            .find_ride(ride)
            .unwrap()
            .unwrap()
            .duration_milliseconds(),
        3_000
    );
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn ride_history_separates_wall_clock_order_from_monotonic_duration() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-dual-clock-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let ride = database
        .create_ride_with_monotonic_start(RideSource::Live, 1_700_000_000_000, Some(10_000))
        .unwrap();
    database.transition(ride, RideEvent::Start).unwrap();
    database
        .append_location(
            ride,
            LocationSample::new(
                Coordinate::from_degrees(40.0, -105.0).unwrap(),
                12_500,
                1_700_000_002_500,
                None,
                LocationSource::Live,
            ),
        )
        .unwrap();

    let record = database.find_ride(ride).unwrap().unwrap();
    assert_eq!(record.created_at_milliseconds(), 1_700_000_000_000);
    assert_eq!(record.monotonic_created_at_milliseconds(), Some(10_000));
    assert_eq!(record.duration_milliseconds(), 2_500);

    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn queued_location_preserves_the_durable_admission_outcome() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-queued-location-admission-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let ride = database.create_ride(RideSource::Live, 1_000).unwrap();
    database.transition(ride, RideEvent::Start).unwrap();
    let sample = LocationSample::new(
        Coordinate::from_degrees(40.0, -105.0).unwrap(),
        1_001,
        1_700_000_000_001,
        None,
        LocationSource::Live,
    );
    assert_eq!(
        database
            .append_location_with_segment_and_telemetry(
                ride,
                sample,
                0,
                RouteTelemetryState::GpsOnly,
            )
            .unwrap(),
        LocationAdmission::Accepted
    );
    assert_eq!(
        database
            .append_location_with_segment_and_telemetry(
                ride,
                sample,
                0,
                RouteTelemetryState::GpsOnly,
            )
            .unwrap(),
        LocationAdmission::Duplicate
    );

    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn database_persists_migrated_mobile_state() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-mobile-state-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    database
        .remember_last_connected_device("  ios-local-aero  ", 41)
        .unwrap();
    database
        .save_selected_device("  ios-local-aero  ", 42)
        .unwrap();
    assert_eq!(
        database.selected_device().unwrap().as_deref(),
        Some("ios-local-aero")
    );
    database
        .save_device_name("ios-local-aero", "NF2557", 43)
        .unwrap();
    assert_eq!(
        database.device_name("ios-local-aero").unwrap().as_deref(),
        Some("NF2557")
    );
    let model = VoltageSagModelRecord {
        schema_version: 1,
        effective_resistance_milliohms: 37,
        observations: 4,
        hardware_verified: true,
        last_learned_wall_clock_milliseconds: 43,
    };
    database.save_voltage_sag_model("device-1", model).unwrap();
    assert_eq!(database.voltage_sag_model("device-1").unwrap(), Some(model));
    database.save_ride_session_marker(&[1, 2, 3]).unwrap();
    assert_eq!(database.ride_session_marker().unwrap(), Some(vec![1, 2, 3]));
    database.shutdown().unwrap();

    let reopened = RideDatabase::open(&path).unwrap();
    assert_eq!(
        reopened.last_connected_device().unwrap().as_deref(),
        Some("ios-local-aero")
    );
    assert_eq!(
        reopened.selected_device().unwrap().as_deref(),
        Some("ios-local-aero")
    );
    assert_eq!(
        reopened.device_name("ios-local-aero").unwrap().as_deref(),
        Some("NF2557")
    );
    assert_eq!(reopened.voltage_sag_model("device-1").unwrap(), Some(model));
    assert_eq!(reopened.ride_session_marker().unwrap(), Some(vec![1, 2, 3]));
    reopened.clear_selected_device().unwrap();
    reopened.clear_last_connected_device().unwrap();
    reopened.remove_voltage_sag_model("device-1").unwrap();
    reopened.clear_ride_session_marker().unwrap();
    assert_eq!(reopened.selected_device().unwrap(), None);
    assert_eq!(reopened.last_connected_device().unwrap(), None);
    assert_eq!(reopened.voltage_sag_model("device-1").unwrap(), None);
    assert_eq!(reopened.ride_session_marker().unwrap(), None);
    reopened.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn database_persists_phone_alarm_preferences_per_device() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-phone-alarms-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();

    assert_eq!(database.phone_alarm_preferences("wheel-a").unwrap(), None);
    database
        .save_phone_alarm_preferences(
            " wheel-a ",
            PhoneAlarmPreferencesRecord::new(true, 80).unwrap(),
        )
        .unwrap();
    database
        .save_phone_alarm_preferences(
            "wheel-b",
            PhoneAlarmPreferencesRecord::new(false, 65).unwrap(),
        )
        .unwrap();
    assert!(PhoneAlarmPreferencesRecord::new(true, 0).is_err());
    assert!(PhoneAlarmPreferencesRecord::new(true, 101).is_err());
    database.shutdown().unwrap();

    let reopened = RideDatabase::open(&path).unwrap();
    assert_eq!(
        reopened.phone_alarm_preferences("wheel-a").unwrap(),
        Some(PhoneAlarmPreferencesRecord::new(true, 80).unwrap())
    );
    assert_eq!(
        reopened.phone_alarm_preferences("wheel-b").unwrap(),
        Some(PhoneAlarmPreferencesRecord::new(false, 65).unwrap())
    );
    reopened.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn schema_v21_migration_adds_phone_alarm_preferences() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-phone-alarm-migration-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let connection = Connection::open(&path).unwrap();
    crate::storage::create_current_schema(&connection).unwrap();
    connection
        .execute_batch(
            "DROP TABLE phone_alarm_preferences;
             DROP TABLE IF EXISTS ride_recording_preferences; PRAGMA user_version = 21;",
        )
        .unwrap();
    drop(connection);

    let database = RideDatabase::open(&path).unwrap();
    assert_eq!(database.phone_alarm_preferences("wheel-a").unwrap(), None);
    database.shutdown().unwrap();

    let connection = Connection::open(&path).unwrap();
    let version: i64 = connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(version, crate::storage::CURRENT_SCHEMA_VERSION);
    drop(connection);
    let _ = std::fs::remove_file(path);
}

#[test]
fn schema_v23_migration_repairs_phone_alarm_preferences_gap() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-phone-alarm-v23-gap-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let connection = Connection::open(&path).unwrap();
    crate::storage::create_current_schema(&connection).unwrap();
    connection
        .execute_batch(
            "DROP TABLE phone_alarm_preferences;
             DROP TABLE IF EXISTS ride_recording_preferences; PRAGMA user_version = 23;",
        )
        .unwrap();
    drop(connection);

    let database = RideDatabase::open(&path).unwrap();
    assert_eq!(database.phone_alarm_preferences("wheel-a").unwrap(), None);
    database.shutdown().unwrap();

    let connection = Connection::open(&path).unwrap();
    let version: i64 = connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(version, crate::storage::CURRENT_SCHEMA_VERSION);
    drop(connection);
    let _ = std::fs::remove_file(path);
}

#[test]
fn vehicle_classification_migration_preserves_existing_device_metadata() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-device-classification-migration-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    database
        .remember_selected_device("controller-a", Some("My board"), 1)
        .unwrap();
    database.shutdown().unwrap();
    let connection = Connection::open(&path).unwrap();
    connection
        .execute_batch("DROP TABLE device_vehicle_classifications; PRAGMA user_version = 49;")
        .unwrap();
    drop(connection);
    let database = RideDatabase::open(&path).unwrap();
    assert_eq!(
        database.selected_device().unwrap().as_deref(),
        Some("controller-a")
    );
    assert_eq!(
        database.device_name("controller-a").unwrap().as_deref(),
        Some("My board")
    );
    assert_eq!(
        database
            .device_vehicle_classification("controller-a")
            .unwrap(),
        None
    );
    database
        .save_user_vehicle_kind("controller-a", cutout_core::VehicleKind::Eskate, 2)
        .unwrap();
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn vehicle_classification_is_per_device_and_survives_reopen_without_a_name() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-device-classification-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    database
        .save_user_vehicle_kind("  controller-a  ", cutout_core::VehicleKind::Eskate, 42)
        .unwrap();
    database
        .save_user_vehicle_kind("controller-b", cutout_core::VehicleKind::Scooter, 43)
        .unwrap();
    assert!(
        database
            .save_user_vehicle_kind("controller-a", cutout_core::VehicleKind::Unknown, 44)
            .is_err()
    );
    assert_eq!(database.device_name("controller-a").unwrap(), None);
    assert_eq!(database.selected_device().unwrap(), None);
    database.shutdown().unwrap();

    let database = RideDatabase::open(&path).unwrap();
    let choice = database
        .device_vehicle_classification("controller-a")
        .unwrap()
        .unwrap();
    assert_eq!(choice.kind(), cutout_core::VehicleKind::Eskate);
    assert_eq!(
        choice.provenance(),
        cutout_core::VehicleClassificationProvenance::UserProvided
    );
    assert_eq!(
        database
            .device_vehicle_classification("controller-b")
            .unwrap()
            .unwrap()
            .kind(),
        cutout_core::VehicleKind::Scooter
    );
    assert_eq!(
        database
            .device_vehicle_classification("controller-c")
            .unwrap(),
        None
    );
    database
        .save_device_name("controller-a", "My board", 45)
        .unwrap();
    assert_eq!(
        database
            .device_vehicle_classification("controller-a")
            .unwrap(),
        Some(choice)
    );
    database.clear_user_vehicle_kind("controller-a").unwrap();
    assert_eq!(
        database
            .device_vehicle_classification("controller-a")
            .unwrap(),
        None
    );
    assert_eq!(
        database.device_name("controller-a").unwrap().as_deref(),
        Some("My board")
    );
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn remember_selected_device_normalizes_identity_and_name_together() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-device-selection-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();

    database
        .remember_selected_device("  corebluetooth-a  ", Some("  NF2557  "), 42)
        .unwrap();

    assert_eq!(
        database.selected_device().unwrap().as_deref(),
        Some("corebluetooth-a")
    );
    assert_eq!(
        database.device_name("corebluetooth-a").unwrap().as_deref(),
        Some("NF2557")
    );

    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn ride_map_metadata_normalizes_and_bounds_text() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-map-metadata-validation-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let ride = database.create_ride(RideSource::Live, 1).unwrap();

    database
        .update_ride_map_metadata(
            ride,
            Some("  candidate  "),
            Some(" associated "),
            None,
            None,
        )
        .unwrap();
    database.transition(ride, RideEvent::Start).unwrap();
    let ride_record = database.find_ride(ride).unwrap().expect("recording ride");
    assert_eq!(ride_record.candidate_vehicle(), Some("candidate"));
    assert_eq!(ride_record.associated_vehicle(), Some("associated"));

    let too_long = "x".repeat(513);
    let error = database
        .update_ride_map_metadata(ride, Some(&too_long), None, None, None)
        .unwrap_err();
    assert!(matches!(
        error,
        StorageError::InvalidStoredValue {
            field: "candidate vehicle",
            ..
        }
    ));
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn device_names_normalize_lookup_and_bound_text() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-device-name-validation-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();

    database
        .save_device_name("  device-a  ", "  NF2557  ", 1)
        .unwrap();
    assert_eq!(
        database.device_name(" device-a ").unwrap().as_deref(),
        Some("NF2557")
    );

    let too_long = "x".repeat(513);
    let error = database
        .save_device_name("device-a", &too_long, 2)
        .unwrap_err();
    assert!(matches!(
        error,
        StorageError::InvalidStoredValue {
            field: "display name",
            ..
        }
    ));
    let error = database
        .save_device_name(&too_long, "NF2557", 3)
        .unwrap_err();
    assert!(matches!(
        error,
        StorageError::InvalidStoredValue {
            field: "platform identifier",
            ..
        }
    ));
    assert_eq!(
        normalize_device_display_name("device-a", "  device-a  ").unwrap(),
        None
    );
    assert_eq!(
        normalize_device_display_name("device-a", "  NF2557  ").unwrap(),
        Some("NF2557".to_owned())
    );
    assert_eq!(
        database
            .migrate_device_name("device-a", "  NF2557  ", 4)
            .unwrap(),
        Some("NF2557".to_owned())
    );
    assert_eq!(
        database
            .migrate_device_name("device-a", " device-a ", 5)
            .unwrap(),
        None
    );
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn database_preflights_confirms_and_deduplicates_sqlite_canonical_pevcap_artifacts() {
    let _guard = test_guard();
    let database_path = std::env::temp_dir().join(format!(
        "libcutout-persistence-pevcap-db-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let artifact_path = std::env::temp_dir().join(format!(
        "libcutout-persistence-pevcap-{}.jsonl",
        uuid::Uuid::new_v4()
    ));
    let capture = PevcapCapture::new(
        pevcap_header(),
        vec![pevcap_location_record(1, 40.0, Some(3.0))],
    );
    let artifact_bytes = capture.to_jsonl().unwrap();
    std::fs::write(&artifact_path, &artifact_bytes).unwrap();

    let database = RideDatabase::open(&database_path).unwrap();
    let preview = database
        .preflight_pevcap(&artifact_path, PevcapEncoding::Jsonl)
        .unwrap();
    assert_eq!(preview.outcome(), PevcapImportOutcome::RideAndCapture);
    assert_eq!(preview.record_count(), 1);
    assert_eq!(preview.location_count(), 1);
    let first = database
        .confirm_pevcap_import(&preview, 1_700_000_000_000)
        .unwrap();
    assert!(!first.duplicate);
    assert_eq!(first.record_count, 1);
    assert_eq!(first.location_count, 1);
    assert_eq!(first.outcome, PevcapImportOutcome::RideAndCapture);
    let ride_id = first.ride_id.unwrap();
    assert_eq!(database.summary(ride_id).unwrap().point_count().as_u64(), 1);
    let mut staging_directory = database_path.as_os_str().to_owned();
    staging_directory.push(".pevcap-imports");
    let staging_directory = std::path::PathBuf::from(staging_directory);
    assert_staging_directory_is_empty(&staging_directory);
    let duplicate_preview = database
        .preflight_pevcap(&artifact_path, PevcapEncoding::Jsonl)
        .unwrap();
    assert_eq!(
        duplicate_preview.outcome(),
        PevcapImportOutcome::AlreadyImported
    );
    assert_duplicate_preview_variants_rejected(&database, &duplicate_preview);
    std::fs::write(&artifact_path, b"changed").unwrap();
    assert!(matches!(
        database.confirm_pevcap_import(&duplicate_preview, 1_700_000_000_001),
        Err(StorageError::PevcapPreviewChanged)
    ));
    std::fs::write(&artifact_path, &artifact_bytes).unwrap();
    let duplicate_confirmation = database
        .confirm_pevcap_import(&duplicate_preview, 1_700_000_000_001)
        .unwrap();
    assert!(duplicate_confirmation.duplicate);
    assert_eq!(duplicate_confirmation.ride_id, first.ride_id);
    assert!(matches!(
        database.append_location(
            ride_id,
            LocationSample::new(
                Coordinate::from_degrees(40.1, -105.1).unwrap(),
                2,
                1_700_000_000_001,
                None,
                LocationSource::PevcapImport,
            )
        ),
        Err(StorageError::InvalidRideState(RideLifecycleState::Imported))
    ));
    let second = database
        .confirm_pevcap_import(&preview, 1_700_000_000_001)
        .unwrap();
    assert!(second.duplicate);
    assert_eq!(second.ride_id, first.ride_id);
    let retry_path = artifact_path.with_extension("retry.jsonl");
    std::fs::write(&retry_path, &artifact_bytes).unwrap();
    std::fs::remove_file(&artifact_path).unwrap();
    let retry_preview = database
        .preflight_pevcap(&retry_path, PevcapEncoding::Jsonl)
        .unwrap();
    assert!(
        database
            .confirm_pevcap_import(&retry_preview, 1_700_000_000_002)
            .unwrap()
            .duplicate
    );
    let export_path = artifact_path.with_extension("export.jsonl");
    database
        .export_pevcap_capture(&first.artifact_digest, &export_path)
        .unwrap();
    assert_eq!(
        std::fs::read(&export_path).unwrap(),
        artifact_bytes.as_bytes()
    );
    assert_staging_directory_is_empty(&staging_directory);
    database.shutdown().unwrap();
    let _ = std::fs::remove_dir(staging_directory);
    let _ = std::fs::remove_file(database_path);
    let _ = std::fs::remove_file(retry_path);
    let _ = std::fs::remove_file(export_path);
}

#[test]
fn sqlite_export_keeps_final_absent_until_verified_and_preserves_race_winner() {
    let _guard = test_guard();
    let directory = tempfile::tempdir().unwrap();
    let database = RideDatabase::open(&directory.path().join("capture.sqlite")).unwrap();
    let source = directory.path().join("source.jsonl");
    let records = (0..4)
        .map(|index| {
            PevcapRecord::inbound_notification(
                MonotonicTimestamp::new(index + 1),
                GattChannel::from_bytes([0x11; 16]),
                GattChannel::from_bytes([0x22; 16]),
                vec![u8::try_from(index).unwrap(); 20_000],
            )
        })
        .collect();
    let bytes = PevcapCapture::new(pevcap_header(), records)
        .to_jsonl()
        .unwrap();
    assert!(bytes.len() > 65_536);
    std::fs::write(&source, bytes.as_bytes()).unwrap();
    let preview = database
        .preflight_pevcap(&source, PevcapEncoding::Jsonl)
        .unwrap();
    let receipt = database
        .confirm_pevcap_import(&preview, 1_700_000_000_001)
        .unwrap();

    let interrupted_path = directory.path().join("interrupted.jsonl");
    let interrupted = database.export_pevcap_capture_with_chunk_hook(
        &receipt.artifact_digest,
        &interrupted_path,
        |_| {
            assert!(!interrupted_path.exists());
            Err(StorageError::InvalidDatabaseIdentity)
        },
    );
    assert!(interrupted.is_err());
    assert!(!interrupted_path.exists());

    let race_path = directory.path().join("race.jsonl");
    let race = database.export_pevcap_capture_with_chunk_hook(
        &receipt.artifact_digest,
        &race_path,
        |sequence| {
            if sequence == 0 {
                assert!(!race_path.exists());
                std::fs::write(&race_path, b"race winner").unwrap();
            }
            Ok(())
        },
    );
    assert!(race.is_err());
    assert_eq!(std::fs::read(race_path).unwrap(), b"race winner");

    let exported = directory.path().join("verified.jsonl");
    database
        .export_pevcap_capture(&receipt.artifact_digest, &exported)
        .unwrap();
    assert_eq!(std::fs::read(exported).unwrap(), bytes.as_bytes());
    database.shutdown().unwrap();
    let next_database = RideDatabase::open(&directory.path().join("next-capture.sqlite")).unwrap();
    next_database.shutdown().unwrap();
}

fn assert_staging_directory_is_empty(directory: &std::path::Path) {
    assert!(std::fs::read_dir(directory).unwrap().next().is_none());
}

#[test]
fn reopening_legacy_import_retires_only_verified_managed_sidecar() {
    let _guard = test_guard();
    let directory = tempfile::tempdir().unwrap();
    let database_path = directory.path().join("legacy-sidecar.sqlite");
    let source_path = directory.path().join("source.jsonl");
    let capture = PevcapCapture::new(
        pevcap_header(),
        vec![pevcap_location_record(1, 40.0, Some(3.0))],
    );
    let artifact_bytes = capture.to_jsonl().unwrap();
    std::fs::write(&source_path, artifact_bytes.as_bytes()).unwrap();
    let database = RideDatabase::open(&database_path).unwrap();
    let canonical_database_path = std::fs::canonicalize(&database_path).unwrap();
    let preview = database
        .preflight_pevcap(&source_path, PevcapEncoding::Jsonl)
        .unwrap();
    let digest = preview.artifact_digest().to_owned();
    database
        .confirm_pevcap_import(&preview, 1_700_000_000_000)
        .unwrap();
    let duplicate_preview = database
        .preflight_pevcap(&source_path, PevcapEncoding::Jsonl)
        .unwrap();
    let mut managed_directory = canonical_database_path.as_os_str().to_owned();
    managed_directory.push(".pevcap-imports");
    let managed_directory = std::path::PathBuf::from(managed_directory);
    std::fs::create_dir_all(&managed_directory).unwrap();
    let sidecar_path = managed_directory.join(format!("{digest}.jsonl"));
    std::fs::write(&sidecar_path, artifact_bytes.as_bytes()).unwrap();
    let connection = Connection::open(&database_path).unwrap();
    let transaction = connection.unchecked_transaction().unwrap();
    transaction
        .execute(
            "DELETE FROM pevcap_capture_chunks WHERE artifact_digest = ?1",
            [&digest],
        )
        .unwrap();
    for (sequence, chunk) in artifact_bytes.as_bytes().chunks(17).enumerate() {
        transaction
            .execute(
                "INSERT INTO pevcap_capture_chunks (artifact_digest, sequence, payload)
                 VALUES (?1, ?2, ?3)",
                rusqlite::params![digest, sequence, chunk],
            )
            .unwrap();
    }
    transaction
        .execute(
            "UPDATE pevcap_captures SET next_sequence = ?1 WHERE artifact_digest = ?2",
            (artifact_bytes.len().div_ceil(17), &digest),
        )
        .unwrap();
    transaction.commit().unwrap();
    connection
        .execute(
            "UPDATE pevcap_imports SET artifact_path = ?1 WHERE artifact_digest = ?2",
            (sidecar_path.to_string_lossy().as_ref(), &digest),
        )
        .unwrap();
    connection
        .execute(
            "UPDATE pevcap_imports SET artifact_size = 0 WHERE artifact_digest = ?1",
            [&digest],
        )
        .unwrap();
    connection
        .execute_batch("DROP TABLE storage_normalization_progress; PRAGMA user_version = 57;")
        .unwrap();
    drop(connection);
    database.shutdown().unwrap();

    let reopened = duplicate_confirmation_during_legacy_scan(
        &database_path,
        &digest,
        duplicate_preview,
        &source_path,
    );
    assert!(
        !sidecar_path.exists(),
        "verified redundant sidecar is retired"
    );
    let exported_path = directory.path().join("reopened-export.jsonl");
    reopened
        .export_pevcap_capture(&digest, &exported_path)
        .expect("canonical SQLite bytes remain exportable");
    assert_eq!(
        std::fs::read(&exported_path).unwrap(),
        artifact_bytes.as_bytes()
    );
    reopened.shutdown().unwrap();
}

fn duplicate_confirmation_during_legacy_scan(
    database_path: &std::path::Path,
    digest: &str,
    duplicate_preview: PevcapImportPreview,
    source_path: &std::path::Path,
) -> RideDatabase {
    let (scan_entered, scan_entered_rx) = std::sync::mpsc::sync_channel(0);
    let (scan_resume_tx, scan_resume_rx) = std::sync::mpsc::sync_channel(0);
    crate::storage::pause_legacy_archive_for_test(digest.to_owned(), scan_entered, scan_resume_rx);
    let reopened = RideDatabase::open(database_path).expect("legacy schema upgrades");
    scan_entered_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("legacy archive scan pauses after reading its first chunk");
    let duplicate = std::thread::scope(|scope| {
        let (started_tx, started_rx) = std::sync::mpsc::sync_channel(0);
        let duplicate_database = reopened.clone();
        let confirmation = scope.spawn(move || {
            started_tx.send(()).unwrap();
            duplicate_database.confirm_pevcap_import(&duplicate_preview, 1_700_000_000_001)
        });
        started_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        std::thread::sleep(Duration::from_millis(50));
        scan_resume_tx.send(()).unwrap();
        confirmation.join().unwrap().unwrap()
    });
    assert!(
        duplicate.duplicate,
        "same source is reconciled as a duplicate"
    );
    std::fs::remove_file(source_path).unwrap();
    assert!(wait_for_retired_receipt(database_path, digest));
    reopened
}

fn wait_for_retired_receipt(database_path: &std::path::Path, digest: &str) -> bool {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        let connection = Connection::open(database_path).unwrap();
        let (path, complete, cursor): (Option<String>, bool, Option<String>) = connection
            .query_row(
                "SELECT imports.artifact_path, progress.artifact_complete,
                        progress.artifact_digest
                 FROM pevcap_imports AS imports
                 CROSS JOIN storage_normalization_progress AS progress
                 WHERE imports.artifact_digest = ?1 AND progress.singleton = 1",
                [digest],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();
        if path.is_none() && complete && cursor.as_deref() == Some(digest) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

#[test]
fn reopening_file_only_legacy_import_backfills_before_sidecar_retirement() {
    let _guard = test_guard();
    let directory = tempfile::tempdir().unwrap();
    let database_path = directory.path().join("file-only-legacy.sqlite");
    let source_path = directory.path().join("source.jsonl");
    let capture = PevcapCapture::new(
        pevcap_header(),
        vec![pevcap_location_record(2, 40.0, Some(4.0))],
    );
    let artifact_bytes = capture.to_jsonl().unwrap();
    std::fs::write(&source_path, artifact_bytes.as_bytes()).unwrap();
    let database = RideDatabase::open(&database_path).unwrap();
    let canonical_database_path = std::fs::canonicalize(&database_path).unwrap();
    let preview = database
        .preflight_pevcap(&source_path, PevcapEncoding::Jsonl)
        .unwrap();
    let digest = preview.artifact_digest().to_owned();
    database
        .confirm_pevcap_import(&preview, 1_700_000_000_000)
        .unwrap();
    let mut managed_directory = canonical_database_path.as_os_str().to_owned();
    managed_directory.push(".pevcap-imports");
    let managed_directory = std::path::PathBuf::from(managed_directory);
    std::fs::create_dir_all(&managed_directory).unwrap();
    let sidecar_path = managed_directory.join(format!("{digest}.jsonl"));
    std::fs::write(&sidecar_path, artifact_bytes.as_bytes()).unwrap();
    let connection = Connection::open(&database_path).unwrap();
    connection
        .execute(
            "UPDATE pevcap_imports SET artifact_path = ?1 WHERE artifact_digest = ?2",
            (sidecar_path.to_string_lossy().as_ref(), &digest),
        )
        .unwrap();
    connection
        .execute(
            "UPDATE pevcap_imports SET artifact_size = 0 WHERE artifact_digest = ?1",
            [&digest],
        )
        .unwrap();
    connection
        .execute(
            "DELETE FROM pevcap_captures WHERE artifact_digest = ?1",
            [&digest],
        )
        .unwrap();
    connection
        .execute_batch("DROP TABLE storage_normalization_progress; PRAGMA user_version = 57;")
        .unwrap();
    drop(connection);
    database.shutdown().unwrap();
    std::fs::remove_file(&source_path).unwrap();

    let reopened = RideDatabase::open(&database_path).expect("legacy schema upgrades");
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        let path: Option<String> = Connection::open(&database_path)
            .unwrap()
            .query_row(
                "SELECT artifact_path FROM pevcap_imports WHERE artifact_digest = ?1",
                [&digest],
                |row| row.get(0),
            )
            .unwrap();
        if path.is_none() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!sidecar_path.exists(), "backfilled sidecar is retired");
    let repaired_size: u64 = Connection::open(&database_path)
        .unwrap()
        .query_row(
            "SELECT artifact_size FROM pevcap_imports WHERE artifact_digest = ?1",
            [&digest],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(repaired_size, artifact_bytes.len() as u64);
    let exported_path = directory.path().join("backfilled-export.jsonl");
    reopened
        .export_pevcap_capture(&digest, &exported_path)
        .expect("backfilled canonical bytes are exportable");
    assert_eq!(
        std::fs::read(&exported_path).unwrap(),
        artifact_bytes.as_bytes()
    );
    reopened.shutdown().unwrap();
}

#[test]
fn missing_legacy_chunk_preserves_source_and_does_not_block_later_receipts() {
    let _guard = test_guard();
    let directory = tempfile::tempdir().unwrap();
    let database_path = directory.path().join("corrupt-first-legacy.sqlite");
    let database = RideDatabase::open(&database_path).unwrap();
    let canonical_database_path = std::fs::canonicalize(&database_path).unwrap();
    let mut imports = Vec::new();
    for (index, timestamp) in [1_700_000_000_001, 1_700_000_000_002]
        .into_iter()
        .enumerate()
    {
        let source_path = directory.path().join(format!("source-{index}.jsonl"));
        let records = (0..512)
            .map(|record_timestamp| {
                pevcap_location_record(record_timestamp + timestamp, 40.0, Some(3.0))
            })
            .collect();
        let bytes = PevcapCapture::new(pevcap_header(), records)
            .to_jsonl()
            .unwrap();
        std::fs::write(&source_path, &bytes).unwrap();
        let preview = database
            .preflight_pevcap(&source_path, PevcapEncoding::Jsonl)
            .unwrap();
        let digest = preview.artifact_digest().to_owned();
        database
            .confirm_pevcap_import(&preview, 1_700_000_000_000 + index as u64)
            .unwrap();
        let mut managed_directory = canonical_database_path.as_os_str().to_owned();
        managed_directory.push(".pevcap-imports");
        let sidecar_path =
            std::path::PathBuf::from(managed_directory).join(format!("{digest}.jsonl"));
        std::fs::create_dir_all(sidecar_path.parent().unwrap()).unwrap();
        std::fs::write(&sidecar_path, &bytes).unwrap();
        let connection = Connection::open(&database_path).unwrap();
        connection
            .execute(
                "UPDATE pevcap_imports SET artifact_path = ?1 WHERE artifact_digest = ?2",
                (sidecar_path.to_string_lossy().as_ref(), &digest),
            )
            .unwrap();
        imports.push((digest, sidecar_path, bytes));
    }
    imports.sort_by(|left, right| left.0.cmp(&right.0));
    Connection::open(&database_path)
        .unwrap()
        .execute(
            "DELETE FROM pevcap_capture_chunks WHERE artifact_digest = ?1 AND sequence = 1",
            [&imports[0].0],
        )
        .unwrap();
    Connection::open(&database_path)
        .unwrap()
        .execute_batch("DROP TABLE storage_normalization_progress; PRAGMA user_version = 57;")
        .unwrap();
    database.shutdown().unwrap();

    let reopened = RideDatabase::open(&database_path).expect("legacy schema upgrades");
    let deadline = Instant::now() + Duration::from_secs(5);
    while imports[1].1.exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(imports[0].1.exists(), "source for gapped SQL is preserved");
    assert!(
        !imports[1].1.exists(),
        "a later verified sidecar is still retired"
    );
    assert_eq!(
        std::fs::read(&imports[0].1).unwrap(),
        imports[0].2.as_bytes(),
        "the known-good original survives the missing SQL chunk"
    );
    for (digest, _, bytes) in imports.iter().skip(1) {
        let export_path = directory.path().join(format!("{digest}.export.jsonl"));
        reopened
            .export_pevcap_capture(digest, &export_path)
            .expect("canonical bytes remain exportable");
        assert_eq!(std::fs::read(export_path).unwrap(), bytes.as_bytes());
    }
    reopened.shutdown().unwrap();
}

#[test]
fn backfill_contention_does_not_block_later_receipts() {
    let _guard = test_guard();
    let directory = tempfile::tempdir().unwrap();
    let database_path = directory.path().join("retry-backfill-abort.sqlite");
    let database = RideDatabase::open(&database_path).unwrap();
    let canonical_database_path = std::fs::canonicalize(&database_path).unwrap();
    let mut imports = Vec::new();
    for index in 1..=2 {
        let source_path = directory.path().join(format!("source-{index}.jsonl"));
        let bytes = PevcapCapture::new(
            pevcap_header(),
            vec![pevcap_location_record(index, 40.0, Some(3.0))],
        )
        .to_jsonl()
        .unwrap();
        std::fs::write(&source_path, &bytes).unwrap();
        let preview = database
            .preflight_pevcap(&source_path, PevcapEncoding::Jsonl)
            .unwrap();
        let digest = preview.artifact_digest().to_owned();
        database
            .confirm_pevcap_import(&preview, 1_700_000_000_000 + index)
            .unwrap();
        let mut managed_directory = canonical_database_path.as_os_str().to_owned();
        managed_directory.push(".pevcap-imports");
        let sidecar_path =
            std::path::PathBuf::from(managed_directory).join(format!("{digest}.jsonl"));
        std::fs::create_dir_all(sidecar_path.parent().unwrap()).unwrap();
        std::fs::write(&sidecar_path, &bytes).unwrap();
        Connection::open(&database_path)
            .unwrap()
            .execute(
                "UPDATE pevcap_imports SET artifact_path = ?1 WHERE artifact_digest = ?2",
                (sidecar_path.to_string_lossy().as_ref(), &digest),
            )
            .unwrap();
        imports.push((digest, sidecar_path, bytes, source_path));
    }
    imports.sort_by(|left, right| left.0.cmp(&right.0));
    let (bad_digest, bad_path, bad_bytes, _) = &imports[0];
    Connection::open(&database_path)
        .unwrap()
        .execute(
            "DELETE FROM pevcap_captures WHERE artifact_digest = ?1",
            [bad_digest],
        )
        .unwrap();
    let mut bad_sidecar = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(bad_path)
        .unwrap();
    bad_sidecar.seek(SeekFrom::Start(0)).unwrap();
    bad_sidecar.write_all(b"X").unwrap();
    bad_sidecar.sync_all().unwrap();
    drop(bad_sidecar);
    Connection::open(&database_path)
        .unwrap()
        .execute_batch("DROP TABLE storage_normalization_progress; PRAGMA user_version = 57;")
        .unwrap();
    database.shutdown().unwrap();
    for (_, _, _, source_path) in &imports {
        std::fs::remove_file(source_path).unwrap();
    }
    let (entered_tx, entered_rx) = std::sync::mpsc::sync_channel(0);
    let (resume_tx, resume_rx) = std::sync::mpsc::sync_channel(0);
    crate::storage::pause_legacy_archive_for_test(bad_digest.clone(), entered_tx, resume_rx);
    let reopened = RideDatabase::open(&database_path).expect("legacy schema upgrades");
    entered_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("backfill pauses after staging the damaged source");
    let lock_connection = Connection::open(&database_path).unwrap();
    let staged: bool = lock_connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM pevcap_captures
             WHERE artifact_digest = ?1 AND receipt_digest IS NULL
               AND written_bytes = artifact_size)",
            [bad_digest],
            |row| row.get(0),
        )
        .unwrap();
    assert!(
        staged,
        "the damaged source is staged before final verification"
    );
    lock_connection.execute_batch("BEGIN IMMEDIATE").unwrap();
    resume_tx.send(()).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    lock_connection.execute_batch("ROLLBACK").unwrap();

    let deadline = Instant::now() + Duration::from_secs(5);
    while imports[1].1.exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(bad_path.exists(), "bad legacy source remains available");
    let mut preserved = bad_bytes.clone().into_bytes();
    preserved[0] = b'X';
    assert_eq!(std::fs::read(bad_path).unwrap(), preserved);
    assert!(!imports[1].1.exists(), "the later good receipt progresses");
    reopened.shutdown().unwrap();
}

#[test]
fn file_only_backfill_keeps_sidecar_if_published_chunks_fail_readback() {
    let _guard = test_guard();
    let directory = tempfile::tempdir().unwrap();
    let database_path = directory.path().join("backfill-readback.sqlite");
    let source_path = directory.path().join("source.jsonl");
    let records = (0..512)
        .map(|timestamp| pevcap_location_record(timestamp, 40.0, Some(3.0)))
        .collect();
    let artifact_bytes = PevcapCapture::new(pevcap_header(), records)
        .to_jsonl()
        .unwrap();
    assert!(artifact_bytes.len() > 64 * 1024);
    std::fs::write(&source_path, &artifact_bytes).unwrap();
    let database = RideDatabase::open(&database_path).unwrap();
    let canonical_database_path = std::fs::canonicalize(&database_path).unwrap();
    let preview = database
        .preflight_pevcap(&source_path, PevcapEncoding::Jsonl)
        .unwrap();
    let digest = preview.artifact_digest().to_owned();
    database
        .confirm_pevcap_import(&preview, 1_700_000_000_000)
        .unwrap();
    let mut managed_directory = canonical_database_path.as_os_str().to_owned();
    managed_directory.push(".pevcap-imports");
    let sidecar_path = std::path::PathBuf::from(managed_directory).join(format!("{digest}.jsonl"));
    std::fs::create_dir_all(sidecar_path.parent().unwrap()).unwrap();
    std::fs::write(&sidecar_path, &artifact_bytes).unwrap();
    let connection = Connection::open(&database_path).unwrap();
    connection
        .execute(
            "UPDATE pevcap_imports SET artifact_path = ?1 WHERE artifact_digest = ?2",
            (sidecar_path.to_string_lossy().as_ref(), &digest),
        )
        .unwrap();
    connection
        .execute(
            "DELETE FROM pevcap_captures WHERE artifact_digest = ?1",
            [&digest],
        )
        .unwrap();
    connection
        .execute_batch("DROP TABLE storage_normalization_progress; PRAGMA user_version = 57;")
        .unwrap();
    drop(connection);
    database.shutdown().unwrap();
    std::fs::remove_file(&source_path).unwrap();

    let (first_entered_tx, first_entered_rx) = std::sync::mpsc::sync_channel(0);
    let (first_resume_tx, first_resume_rx) = std::sync::mpsc::sync_channel(0);
    crate::storage::pause_legacy_archive_for_test(
        digest.clone(),
        first_entered_tx,
        first_resume_rx,
    );
    let reopened = RideDatabase::open(&database_path).expect("legacy schema upgrades");
    first_entered_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("backfill pauses after writing its first canonical chunk");
    let (second_entered_tx, second_entered_rx) = std::sync::mpsc::sync_channel(0);
    let (second_resume_tx, second_resume_rx) = std::sync::mpsc::sync_channel(0);
    crate::storage::pause_legacy_archive_for_test(
        digest.clone(),
        second_entered_tx,
        second_resume_rx,
    );
    first_resume_tx.send(()).unwrap();
    second_entered_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("backfill pauses after writing the next canonical chunk");
    Connection::open(&database_path)
        .unwrap()
        .execute(
            "UPDATE pevcap_capture_chunks SET payload = zeroblob(length(payload))
             WHERE artifact_digest = ?1 AND sequence = 0",
            [&digest],
        )
        .unwrap();
    second_resume_tx.send(()).unwrap();
    assert!(
        wait_for_legacy_archive_completion(&database_path, &digest),
        "corrupt canonical bytes reach a durable rejection decision"
    );
    assert!(sidecar_path.exists(), "the good source is retained");
    assert_eq!(
        std::fs::read(&sidecar_path).unwrap(),
        artifact_bytes.as_bytes()
    );
    let retained_path: Option<String> = Connection::open(&database_path)
        .unwrap()
        .query_row(
            "SELECT artifact_path FROM pevcap_imports WHERE artifact_digest = ?1",
            [&digest],
            |row| row.get(0),
        )
        .unwrap();
    assert!(
        retained_path.is_some(),
        "unverified bytes keep their receipt path"
    );
    reopened.shutdown().unwrap();
}

#[test]
fn missing_legacy_sidecar_is_cleared_only_after_canonical_bytes_verify() {
    let _guard = test_guard();
    let directory = tempfile::tempdir().unwrap();
    let database_path = directory.path().join("missing-sidecar.sqlite");
    let source_path = directory.path().join("source.jsonl");
    let artifact_bytes = PevcapCapture::new(
        pevcap_header(),
        vec![pevcap_location_record(9, 40.0, Some(2.0))],
    )
    .to_jsonl()
    .unwrap();
    std::fs::write(&source_path, &artifact_bytes).unwrap();
    let database = RideDatabase::open(&database_path).unwrap();
    let preview = database
        .preflight_pevcap(&source_path, PevcapEncoding::Jsonl)
        .unwrap();
    let digest = preview.artifact_digest().to_owned();
    database
        .confirm_pevcap_import(&preview, 1_700_000_000_000)
        .unwrap();
    let canonical_database_path = std::fs::canonicalize(&database_path).unwrap();
    let mut managed_directory = canonical_database_path.as_os_str().to_owned();
    managed_directory.push(".pevcap-imports");
    let missing_path = std::path::PathBuf::from(managed_directory).join(format!("{digest}.jsonl"));
    std::fs::create_dir_all(missing_path.parent().unwrap()).unwrap();
    Connection::open(&database_path)
        .unwrap()
        .execute(
            "UPDATE pevcap_imports SET artifact_path = ?1 WHERE artifact_digest = ?2",
            (missing_path.to_string_lossy().as_ref(), &digest),
        )
        .unwrap();
    Connection::open(&database_path)
        .unwrap()
        .execute_batch("DROP TABLE storage_normalization_progress; PRAGMA user_version = 57;")
        .unwrap();
    database.shutdown().unwrap();
    std::fs::remove_file(&source_path).unwrap();

    let reopened = RideDatabase::open(&database_path).expect("legacy schema upgrades");
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut cleared = false;
    while Instant::now() < deadline {
        let path: Option<String> = Connection::open(&database_path)
            .unwrap()
            .query_row(
                "SELECT artifact_path FROM pevcap_imports WHERE artifact_digest = ?1",
                [&digest],
                |row| row.get(0),
            )
            .unwrap();
        if path.is_none() {
            cleared = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(cleared, "canonical receipt was independently verified");
    let exported_path = directory.path().join("recovered.jsonl");
    reopened
        .export_pevcap_capture(&digest, &exported_path)
        .expect("canonical data remains exportable");
    assert_eq!(
        std::fs::read(exported_path).unwrap(),
        artifact_bytes.as_bytes()
    );
    reopened.shutdown().unwrap();
}

#[test]
fn same_size_in_place_sidecar_edit_during_hashing_is_never_retired() {
    let _guard = test_guard();
    let directory = tempfile::tempdir().unwrap();
    let database_path = directory.path().join("edited-sidecar.sqlite");
    let source_path = directory.path().join("source.jsonl");
    let records = (0..512)
        .map(|timestamp| pevcap_location_record(timestamp, 40.0, Some(3.0)))
        .collect();
    let artifact_bytes = PevcapCapture::new(pevcap_header(), records)
        .to_jsonl()
        .unwrap();
    assert!(artifact_bytes.len() > 64 * 1024);
    std::fs::write(&source_path, &artifact_bytes).unwrap();
    let database = RideDatabase::open(&database_path).unwrap();
    let canonical_database_path = std::fs::canonicalize(&database_path).unwrap();
    let preview = database
        .preflight_pevcap(&source_path, PevcapEncoding::Jsonl)
        .unwrap();
    let digest = preview.artifact_digest().to_owned();
    database
        .confirm_pevcap_import(&preview, 1_700_000_000_000)
        .unwrap();
    let mut managed_directory = canonical_database_path.as_os_str().to_owned();
    managed_directory.push(".pevcap-imports");
    let sidecar_path = std::path::PathBuf::from(managed_directory).join(format!("{digest}.jsonl"));
    std::fs::create_dir_all(sidecar_path.parent().unwrap()).unwrap();
    std::fs::write(&sidecar_path, &artifact_bytes).unwrap();
    Connection::open(&database_path)
        .unwrap()
        .execute(
            "UPDATE pevcap_imports SET artifact_path = ?1 WHERE artifact_digest = ?2",
            (sidecar_path.to_string_lossy().as_ref(), &digest),
        )
        .unwrap();
    Connection::open(&database_path)
        .unwrap()
        .execute_batch("DROP TABLE storage_normalization_progress; PRAGMA user_version = 57;")
        .unwrap();
    database.shutdown().unwrap();
    std::fs::remove_file(&source_path).unwrap();

    let (entered_tx, entered_rx) = std::sync::mpsc::sync_channel(0);
    let (resume_tx, resume_rx) = std::sync::mpsc::sync_channel(0);
    crate::storage::pause_legacy_archive_for_test(digest.clone(), entered_tx, resume_rx);
    let reopened = RideDatabase::open(&database_path).expect("legacy schema upgrades");
    entered_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("worker hashed a source chunk before pausing");
    let mut edited = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&sidecar_path)
        .unwrap();
    edited.seek(SeekFrom::Start(0)).unwrap();
    edited.write_all(b"X").unwrap();
    edited.sync_all().unwrap();
    drop(edited);
    resume_tx.send(()).unwrap();
    assert!(
        wait_for_legacy_archive_completion(&database_path, &digest),
        "the changed source reaches a durable rejection decision"
    );
    assert!(sidecar_path.exists(), "changed bytes are never retired");
    let retained_path: Option<String> = Connection::open(&database_path)
        .unwrap()
        .query_row(
            "SELECT artifact_path FROM pevcap_imports WHERE artifact_digest = ?1",
            [&digest],
            |row| row.get(0),
        )
        .unwrap();
    assert!(retained_path.is_some());
    reopened.shutdown().unwrap();
}

fn wait_for_legacy_archive_completion(database_path: &std::path::Path, digest: &str) -> bool {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        let connection = Connection::open(database_path).unwrap();
        let completed: bool = connection
            .query_row(
                "SELECT artifact_complete AND artifact_digest = ?1
                 FROM storage_normalization_progress WHERE singleton = 1",
                [digest],
                |row| row.get(0),
            )
            .unwrap();
        if completed {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    false
}

fn physical_bytes(database_path: &std::path::Path) -> u64 {
    let mut total = 0_u64;
    for suffix in ["", "-wal", "-shm"] {
        let mut path = database_path.as_os_str().to_owned();
        path.push(suffix);
        if let Ok(metadata) = std::fs::metadata(std::path::PathBuf::from(path)) {
            total += metadata.len();
        }
    }
    let mut managed = database_path.as_os_str().to_owned();
    managed.push(".pevcap-imports");
    if let Ok(entries) = std::fs::read_dir(std::path::PathBuf::from(managed)) {
        for entry in entries.flatten() {
            total += entry.metadata().map_or(0, |metadata| metadata.len());
        }
    }
    total
}

fn create_legacy_semantic_fixture(
    database_path: &std::path::Path,
    records: u64,
    snapshot_json: &str,
) -> (LiveCaptureId, Vec<Vec<u8>>) {
    let database = RideDatabase::open(database_path).unwrap();
    let capture_id = database.begin_live_capture(b"{}".to_vec(), 0).unwrap();
    let mut payloads = Vec::new();
    for sequence in 0..records {
        let timestamp = MonotonicTimestamp::new(sequence + 1);
        let semantic = cutout_core::PevcapSemanticTelemetry {
            observed_at_ms: Some(timestamp),
            provenance: cutout_core::PevcapTelemetryProvenance::LiveSession,
            snapshot_schema_version: 12,
            library_version: "physical-storage-test".into(),
            snapshot_json: snapshot_json.to_owned(),
        };
        let record = PevcapRecord::inbound_notification(
            timestamp,
            GattChannel::from_bytes([0x44; 16]),
            GattChannel::from_bytes([0x55; 16]),
            vec![u8::try_from(sequence % 255).unwrap(); 32],
        )
        .with_semantic_telemetry(semantic);
        let payload = record.to_jsonl_line().unwrap().into_bytes();
        database
            .append_live_capture_record(capture_id, record, payload.clone())
            .unwrap();
        payloads.push(payload);
    }
    database
        .finish_live_capture(capture_id, records + 1)
        .unwrap();
    database.shutdown().unwrap();
    add_legacy_semantic_rows(database_path, capture_id, records, snapshot_json);
    (capture_id, payloads)
}

fn add_legacy_semantic_rows(
    database_path: &std::path::Path,
    capture_id: LiveCaptureId,
    records: u64,
    snapshot_json: &str,
) {
    let connection = Connection::open(database_path).unwrap();
    for sequence in 0..records {
        let row = if sequence == 0 {
            connection.execute(
                "INSERT INTO live_capture_ble_semantic_telemetry
                    (capture_id, sequence, observed_at_ms, provenance,
                     snapshot_schema_version, library_version, snapshot_json)
                 VALUES (?1, ?2, 99, 'replay', 99, 'independent-legacy-override', '{\"override\":true}')",
                (capture_id.to_string(), sequence),
            )
        } else {
            connection.execute(
                "INSERT INTO live_capture_ble_semantic_telemetry
                    (capture_id, sequence, observed_at_ms, provenance,
                     snapshot_schema_version, library_version, snapshot_json)
                 VALUES (?1, ?2, ?3, 'live_session', 12, 'physical-storage-test', ?4)",
                (
                    capture_id.to_string(),
                    sequence,
                    sequence + 1,
                    snapshot_json,
                ),
            )
        };
        row.unwrap();
    }
    connection
        .execute_batch("DROP TABLE storage_normalization_progress; PRAGMA user_version = 57;")
        .unwrap();
    connection
        .execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
        .unwrap();
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "Keep the logical cleanup, quiet physical compaction, and lossless comparison in one regression."
)]
fn legacy_semantic_dedup_physically_reclaims_pages_and_preserves_overrides() {
    let _guard = test_guard();
    let directory = tempfile::tempdir().unwrap();
    let database_path = directory.path().join("physical-dedup.sqlite");
    let snapshot_json = format!(r#"{{"state":"{}"}}"#, "x".repeat(7_000));
    let (capture_id, payloads) =
        create_legacy_semantic_fixture(&database_path, PHYSICAL_DEDUP_RECORDS, &snapshot_json);
    let oversized_override = format!(r#"{{"legacy":"{}"}}"#, "é".repeat(32_765));
    assert!(oversized_override.len() > crate::LIVE_CAPTURE_EVENT_LIMIT_BYTES);
    Connection::open(&database_path)
        .unwrap()
        .execute(
            "UPDATE live_capture_ble_semantic_telemetry SET snapshot_json = ?1
             WHERE capture_id = ?2 AND sequence = 0",
            (&oversized_override, capture_id.to_string()),
        )
        .unwrap();

    let before_bytes = physical_bytes(&database_path);
    let reopened = RideDatabase::open(&database_path).expect("legacy schema upgrades");
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut logical_bytes = None;
    while Instant::now() < deadline {
        let connection = Connection::open(&database_path).unwrap();
        let state: (bool, bool, bool, bool, u64) = connection
            .query_row(
                "SELECT semantic_complete, artifact_complete,
                        compaction_pending, compaction_complete,
                        (SELECT COUNT(*) FROM live_capture_ble_semantic_telemetry
                         WHERE capture_id = ?1)
                 FROM storage_normalization_progress WHERE singleton = 1",
                [capture_id.to_string()],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                    ))
                },
            )
            .unwrap();
        if state.0 && state.1 && state.2 && !state.3 {
            logical_bytes = Some(physical_bytes(&database_path));
            drop(connection);
            break;
        }
        drop(connection);
        std::thread::sleep(Duration::from_millis(50));
    }
    let logical_bytes = logical_bytes.expect("test observed deduplication before VACUUM");
    while !crate::storage::test_compaction_completed_for(&database_path) {
        assert!(
            Instant::now() < deadline,
            "quiet worker completed physical compaction"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    let after_bytes = physical_bytes(&database_path);
    let connection = Connection::open(&database_path).unwrap();
    let (compaction_complete, remaining_rows): (bool, u64) = connection
        .query_row(
            "SELECT compaction_complete,
                    (SELECT COUNT(*) FROM live_capture_ble_semantic_telemetry
                     WHERE capture_id = ?1)
             FROM storage_normalization_progress WHERE singleton = 1",
            [capture_id.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert!(
        compaction_complete,
        "physical shrink follows logical compaction"
    );
    assert_eq!(
        remaining_rows, 1,
        "only the independent legacy override remains"
    );
    drop(connection);
    eprintln!(
        "legacy semantic physical fixture: records={PHYSICAL_DEDUP_RECORDS}, canonical_payload_bytes={}, before={before_bytes}, after_logical_dedup={logical_bytes}, after_vacuum={after_bytes}",
        payloads.iter().map(Vec::len).sum::<usize>()
    );
    assert!(
        logical_bytes >= before_bytes,
        "deleting duplicate rows leaves the allocated database footprint in place"
    );
    assert!(
        after_bytes < before_bytes,
        "VACUUM shrinks the real database files"
    );
    let restored = reopened
        .live_capture(
            capture_id,
            QueryLimit::new(u32::try_from(PHYSICAL_DEDUP_RECORDS).unwrap()).unwrap(),
        )
        .unwrap();
    assert_eq!(
        restored
            .events
            .iter()
            .map(|event| event.payload.as_slice())
            .collect::<Vec<_>>(),
        payloads.iter().map(Vec::as_slice).collect::<Vec<_>>()
    );
    assert_oversized_legacy_override_is_preserved(
        &reopened,
        &database_path,
        capture_id,
        &oversized_override,
    );
    let canonical_row = reopened
        .live_capture_semantic_telemetry(capture_id, PHYSICAL_DEDUP_RECORDS - 1)
        .unwrap()
        .unwrap();
    assert_eq!(canonical_row.snapshot_json, snapshot_json);
    assert_eq!(canonical_row.snapshot_schema_version, 12);
    reopened.shutdown().unwrap();
}

fn assert_oversized_legacy_override_is_preserved(
    database: &RideDatabase,
    database_path: &std::path::Path,
    capture_id: LiveCaptureId,
    expected_json: &str,
) {
    assert!(matches!(
        database.live_capture_semantic_telemetry(capture_id, 0),
        Err(StorageError::PevcapLimitExceeded {
            resource: "semantic telemetry bytes",
            limit: 65_536,
            actual,
        }) if actual == expected_json.len() as u64
    ));
    let legacy_override: (Option<u64>, String, u16, String, String) = Connection::open(
        database_path,
    )
    .unwrap()
    .query_row(
        "SELECT observed_at_ms, provenance, snapshot_schema_version, library_version, snapshot_json
                 FROM live_capture_ble_semantic_telemetry WHERE capture_id = ?1 AND sequence = 0",
        [capture_id.to_string()],
        |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
            ))
        },
    )
    .unwrap();
    assert_eq!(legacy_override.0, Some(99));
    assert_eq!(legacy_override.1, "replay");
    assert_eq!(legacy_override.2, 99);
    assert_eq!(legacy_override.3, "independent-legacy-override");
    assert_eq!(legacy_override.4, expected_json);
}

#[test]
fn pevcap_import_keeps_a_valid_location_without_horizontal_accuracy() {
    let _guard = test_guard();
    let database_path = std::env::temp_dir().join(format!(
        "libcutout-persistence-pevcap-no-accuracy-db-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let artifact_path = std::env::temp_dir().join(format!(
        "libcutout-persistence-pevcap-no-accuracy-{}.jsonl",
        uuid::Uuid::new_v4()
    ));
    let header = PevcapHeader::new(
        WallClockUnixTimestamp::new(1_700_000_000_000),
        "darwin",
        None,
        &[],
        &[],
        None,
        None,
        "test",
        [0; 32],
        &[],
    )
    .unwrap();
    let capture = PevcapCapture::new(
        header,
        vec![
            PevcapRecord::link_up(MonotonicTimestamp::new(1), None).with_phone_location(
                PevcapPhoneLocation {
                    wall_clock_unix_ms: 1_700_000_000_000,
                    latitude_degrees: 40.0,
                    longitude_degrees: -105.0,
                    altitude_meters: 1_600.0,
                    horizontal_accuracy_meters: None,
                    vertical_accuracy_meters: None,
                    speed_meters_per_second: None,
                    speed_accuracy_meters_per_second: None,
                    course_degrees: None,
                    course_accuracy_degrees: None,
                },
            ),
        ],
    );
    std::fs::write(&artifact_path, capture.to_jsonl().unwrap()).unwrap();

    let database = RideDatabase::open(&database_path).unwrap();
    let preview = database
        .preflight_pevcap(&artifact_path, PevcapEncoding::Jsonl)
        .unwrap();
    assert_eq!(preview.location_count(), 1);
    let receipt = database
        .confirm_pevcap_import(&preview, 1_700_000_000_000)
        .unwrap();
    let ride_id = receipt.ride_id.unwrap();
    let connection = Connection::open(&database_path).unwrap();
    let accuracy: Option<i64> = connection
        .query_row(
            "SELECT horizontal_accuracy_mm FROM ride_points WHERE ride_id = ?1",
            [ride_id.uuid().to_string()],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(accuracy, None);
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(database_path);
    let _ = std::fs::remove_file(artifact_path);
}

#[test]
fn pevcap_import_deduplicates_repeated_attached_location_context() {
    let _guard = test_guard();
    let database_path = std::env::temp_dir().join(format!(
        "libcutout-persistence-pevcap-context-db-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let artifact_path = std::env::temp_dir().join(format!(
        "libcutout-persistence-pevcap-context-{}.jsonl",
        uuid::Uuid::new_v4()
    ));
    let header = PevcapHeader::new(
        WallClockUnixTimestamp::new(1_700_000_000_000),
        "darwin",
        None,
        &[],
        &[],
        None,
        None,
        "test",
        [0; 32],
        &[],
    )
    .unwrap();
    let location = PevcapPhoneLocation {
        wall_clock_unix_ms: 1_700_000_000_000,
        latitude_degrees: 40.0,
        longitude_degrees: -105.0,
        altitude_meters: 1_600.0,
        horizontal_accuracy_meters: Some(3.0),
        vertical_accuracy_meters: None,
        speed_meters_per_second: None,
        speed_accuracy_meters_per_second: None,
        course_degrees: None,
        course_accuracy_degrees: None,
    };
    let capture = PevcapCapture::new(
        header,
        vec![
            PevcapRecord::link_up(MonotonicTimestamp::new(1), None).with_phone_location(location),
            PevcapRecord::link_up(MonotonicTimestamp::new(2), None).with_phone_location(location),
        ],
    );
    std::fs::write(&artifact_path, capture.to_jsonl().unwrap()).unwrap();

    let database = RideDatabase::open(&database_path).unwrap();
    let preview = database
        .preflight_pevcap(&artifact_path, PevcapEncoding::Jsonl)
        .unwrap();
    assert_eq!(preview.location_count(), 1);
    let receipt = database
        .confirm_pevcap_import(&preview, 1_700_000_000_000)
        .unwrap();
    assert_eq!(
        database
            .summary(receipt.ride_id.unwrap())
            .unwrap()
            .point_count()
            .as_u64(),
        1
    );
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(database_path);
    let _ = std::fs::remove_file(artifact_path);
}

#[test]
fn pevcap_jsonl_and_binary_imports_preserve_merged_route_order() {
    let _guard = test_guard();
    let independent = PevcapLocationSample::new(
        MonotonicTimestamp::new(2_000),
        pevcap_phone_location(2_000, 40.00001, Some(3.0)),
        None,
        None,
    )
    .unwrap();
    let capture = PevcapCapture::new_with_locations(
        pevcap_header(),
        vec![
            PevcapRecord::link_up(MonotonicTimestamp::new(1_000), None)
                .with_phone_location(pevcap_phone_location(1_000, 40.0, Some(3.0))),
            PevcapRecord::link_up(MonotonicTimestamp::new(3_000), None)
                .with_phone_location(pevcap_phone_location(3_000, 40.0002, Some(3.0))),
        ],
        vec![independent],
    );
    let mut imported_routes = Vec::new();

    for encoding in [PevcapEncoding::Jsonl, PevcapEncoding::Binary] {
        let database_path = std::env::temp_dir().join(format!(
            "libcutout-persistence-pevcap-order-db-{}.sqlite",
            uuid::Uuid::new_v4()
        ));
        let artifact_path = std::env::temp_dir().join(format!(
            "libcutout-persistence-pevcap-order-{}.artifact",
            uuid::Uuid::new_v4()
        ));
        std::fs::write(&artifact_path, capture.encode(encoding).unwrap()).unwrap();
        let database = RideDatabase::open(&database_path).unwrap();
        let preview = database.preflight_pevcap(&artifact_path, encoding).unwrap();
        assert_eq!(preview.location_count(), 3);
        assert_eq!(preview.duration_milliseconds(), 2_000);
        let receipt = database
            .confirm_pevcap_import(&preview, 1_700_000_000_000)
            .unwrap();
        let ride_id = receipt.ride_id.unwrap();
        let ride = database.find_ride(ride_id).unwrap().unwrap();
        let route = database
            .route_points(ride_id, None, QueryLimit::new(10).unwrap())
            .unwrap()
            .points()
            .iter()
            .map(|point| {
                (
                    point.sample().monotonic_milliseconds().as_u64(),
                    point.sample().coordinate().latitude().as_i32(),
                    point.sample().coordinate().longitude().as_i32(),
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(route.len(), 3);
        assert_eq!(
            route.iter().map(|point| point.0).collect::<Vec<_>>(),
            [1_000, 2_000, 3_000]
        );
        assert_eq!(ride.duration_milliseconds(), 2_000);
        assert!(ride.average_speed_millimetres_per_second().is_some());
        imported_routes.push((
            route,
            ride.summary(),
            ride.duration_milliseconds(),
            ride.average_speed_millimetres_per_second(),
            ride.segment_count(),
        ));
        database.shutdown().unwrap();
        let _ = std::fs::remove_file(database_path);
        let _ = std::fs::remove_file(artifact_path);
    }

    assert_eq!(imported_routes[0], imported_routes[1]);
}

#[test]
fn malformed_pevcap_import_does_not_publish_an_orphan_ride() {
    let _guard = test_guard();
    let database_path = std::env::temp_dir().join(format!(
        "libcutout-persistence-malformed-pevcap-db-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let artifact_path = std::env::temp_dir().join(format!(
        "libcutout-persistence-malformed-pevcap-{}.jsonl",
        uuid::Uuid::new_v4()
    ));
    let backup_path = std::env::temp_dir().join(format!(
        "libcutout-persistence-malformed-pevcap-backup-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    std::fs::write(&artifact_path, b"not a PEVCAP document\n").unwrap();

    let database = RideDatabase::open(&database_path).unwrap();
    assert!(
        database
            .preflight_pevcap(&artifact_path, PevcapEncoding::Jsonl)
            .is_err()
    );
    database.backup_to(&backup_path).unwrap();
    database.shutdown().unwrap();

    let connection = Connection::open(&backup_path).unwrap();
    let ride_count: u64 = connection
        .query_row("SELECT COUNT(*) FROM rides", [], |row| row.get(0))
        .unwrap();
    assert_eq!(ride_count, 0);

    let _ = std::fs::remove_file(database_path);
    let _ = std::fs::remove_file(artifact_path);
    let _ = std::fs::remove_file(backup_path);
}

#[test]
fn finished_recording_is_retained_without_deriving_a_ride() {
    let _guard = test_guard();
    let directory = std::env::temp_dir().join(format!("cutout-recording-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&directory).unwrap();
    let path = directory.join("ride.sqlite");
    let source = directory.join("recording.jsonl");
    let writer = crate::CaptureWriter::start(
        source.clone(),
        WallClockUnixTimestamp::new(1234),
        "wheel-a",
        None,
        &crate::CaptureMetadata {
            advertised_services: vec![],
            gatt_fingerprints: vec![],
            resolved_identity: None,
            annotations: vec![],
        },
    )
    .unwrap();
    assert_eq!(
        writer.try_send_record(pevcap_location_record(1, 40.0, Some(3.0))),
        CaptureWriteOutcome::Accepted
    );
    let artifact = writer.finish_exported().unwrap();
    let bytes = std::fs::read(&source).unwrap();
    let database = RideDatabase::open(&path).unwrap();
    let receipt = database
        .retain_finished_capture(
            &artifact,
            cutout_core::CaptureOrigin::Manual,
            Some("GW-Falcon"),
            WallClockUnixTimestamp::new(9999),
        )
        .unwrap();
    assert_eq!(receipt.ride_id, None);
    assert_eq!(receipt.location_count, 0);
    assert_eq!(receipt.outcome, PevcapImportOutcome::CaptureOnly);
    assert_eq!(
        database
            .list_rides(None, QueryLimit::new(10).unwrap())
            .unwrap()
            .rides(),
        []
    );
    let preview = database
        .preflight_pevcap(&source, PevcapEncoding::Jsonl)
        .unwrap();
    assert_eq!(preview.outcome(), PevcapImportOutcome::AlreadyImported);
    assert!(
        database
            .confirm_pevcap_import(&preview, 10000)
            .unwrap()
            .duplicate
    );
    database.shutdown().unwrap();
    std::fs::remove_file(source).unwrap();
    let database = RideDatabase::open(&path).unwrap();
    let retry = database
        .retain_finished_capture(
            &artifact,
            cutout_core::CaptureOrigin::Manual,
            Some("GW-Falcon"),
            WallClockUnixTimestamp::new(10001),
        )
        .unwrap();
    assert!(retry.duplicate);
    assert_eq!(retry.artifact_digest, receipt.artifact_digest);
    let page = database
        .list_pevcap_captures(None, QueryLimit::new(10).unwrap())
        .unwrap();
    assert_eq!(page.captures.len(), 1);
    let recording = page.captures[0].recording.as_ref().unwrap();
    assert_eq!(recording.artifact_id, artifact.id());
    assert_eq!(recording.origin, cutout_core::CaptureOrigin::Manual);
    assert_eq!(recording.advertised_name.as_deref(), Some("GW-Falcon"));
    assert_eq!(recording.platform_identifier, "wheel-a");
    assert_eq!(recording.started_at, WallClockUnixTimestamp::new(1234));
    assert_eq!(
        database
            .pevcap_capture_chunk(&receipt.artifact_digest, 0)
            .unwrap(),
        Some(bytes)
    );
    database.shutdown().unwrap();
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn finished_capture_receipt_rejects_replacement_bytes_before_first_publication() {
    let _guard = test_guard();
    let directory = tempfile::tempdir().unwrap();
    let database_path = directory.path().join("ride.sqlite");
    let source = directory.path().join("recording.jsonl");
    let writer = crate::CaptureWriter::start(
        source.clone(),
        WallClockUnixTimestamp::new(1234),
        "wheel-a",
        None,
        &crate::CaptureMetadata {
            advertised_services: vec![],
            gatt_fingerprints: vec![],
            resolved_identity: None,
            annotations: vec![],
        },
    )
    .unwrap();
    assert_eq!(
        writer.try_send_record(PevcapRecord::link_up(MonotonicTimestamp::new(1), None)),
        CaptureWriteOutcome::Accepted
    );
    let artifact = writer.finish_exported().unwrap();
    let replacement = PevcapCapture::new(
        pevcap_header(),
        vec![PevcapRecord::link_up(MonotonicTimestamp::new(2), None)],
    );
    std::fs::write(&source, replacement.to_jsonl().unwrap()).unwrap();

    let database = RideDatabase::open(&database_path).unwrap();
    assert!(matches!(
        database.retain_finished_capture(
            &artifact,
            cutout_core::CaptureOrigin::Manual,
            Some("GW-Falcon"),
            WallClockUnixTimestamp::new(9999),
        ),
        Err(StorageError::PevcapPreviewChanged)
    ));
    assert_eq!(
        database
            .list_pevcap_captures(None, QueryLimit::new(10).unwrap())
            .unwrap()
            .captures,
        Vec::<StoredPevcapCapture>::new()
    );
    database.shutdown().unwrap();
}

#[test]
fn recorded_capture_is_not_cut_off_at_the_import_duration_limit() {
    let _guard = test_guard();
    let directory = tempfile::tempdir().unwrap();
    let database_path = directory.path().join("ride.sqlite");
    let source = directory.path().join("recording.jsonl");
    let writer = crate::CaptureWriter::start(
        source.clone(),
        WallClockUnixTimestamp::new(1234),
        "wheel-a",
        None,
        &crate::CaptureMetadata {
            advertised_services: vec![],
            gatt_fingerprints: vec![],
            resolved_identity: None,
            annotations: vec![],
        },
    )
    .unwrap();
    assert_eq!(
        writer.try_send_record(PevcapRecord::link_up(MonotonicTimestamp::new(0), None)),
        CaptureWriteOutcome::Accepted
    );
    assert_eq!(
        writer.try_send_record(PevcapRecord::link_down(MonotonicTimestamp::new(
            24 * 60 * 60 * 1_000 + 1,
        ))),
        CaptureWriteOutcome::Accepted
    );
    assert_eq!(
        writer.try_send_record(PevcapRecord::link_down(MonotonicTimestamp::new(
            24 * 60 * 60 * 1_000 + 2,
        ))),
        CaptureWriteOutcome::Accepted
    );

    let artifact = writer.finish_exported().unwrap();
    let database = RideDatabase::open(&database_path).unwrap();
    let receipt = database
        .retain_finished_capture(
            &artifact,
            cutout_core::CaptureOrigin::Manual,
            None,
            WallClockUnixTimestamp::new(9999),
        )
        .unwrap();
    assert_eq!(receipt.record_count, 3);
    let duplicate = database
        .retain_finished_capture(
            &artifact,
            cutout_core::CaptureOrigin::Manual,
            None,
            WallClockUnixTimestamp::new(10_000),
        )
        .unwrap();
    assert!(duplicate.duplicate);
    database.shutdown().unwrap();
}

#[test]
fn recorded_capture_locations_are_not_cut_off_at_the_import_duration_limit() {
    let _guard = test_guard();
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("recording.jsonl");
    let writer = crate::CaptureWriter::start(
        source.clone(),
        WallClockUnixTimestamp::new(1234),
        "wheel-a",
        None,
        &crate::CaptureMetadata {
            advertised_services: vec![],
            gatt_fingerprints: vec![],
            resolved_identity: None,
            annotations: vec![],
        },
    )
    .unwrap();
    let attached_location = pevcap_phone_location(0, 40.0, Some(3.0));
    assert_eq!(
        writer.try_send_record(
            PevcapRecord::link_up(MonotonicTimestamp::new(0), None)
                .with_phone_location(attached_location)
        ),
        CaptureWriteOutcome::Accepted
    );
    let location = |monotonic_ms| {
        PevcapLocationSample::new(
            MonotonicTimestamp::new(monotonic_ms),
            pevcap_phone_location(monotonic_ms, 40.0, Some(3.0)),
            None,
            None,
        )
        .unwrap()
    };
    assert_eq!(
        writer.record_location(location(10_000)),
        CaptureWriteOutcome::Accepted
    );
    assert_eq!(
        writer.record_location(location(24 * 60 * 60 * 1_000 + 5_000)),
        CaptureWriteOutcome::Accepted
    );
    assert_eq!(
        writer.record_location(location(24 * 60 * 60 * 1_000 + 6_000)),
        CaptureWriteOutcome::Accepted
    );

    let artifact = writer.finish_exported().unwrap();
    let database = RideDatabase::open(&directory.path().join("ride.sqlite")).unwrap();
    let receipt = database
        .retain_finished_capture(
            &artifact,
            cutout_core::CaptureOrigin::Manual,
            None,
            WallClockUnixTimestamp::new(9999),
        )
        .unwrap();
    assert!(receipt.recording.is_some());
    assert_eq!(
        receipt.location_count, 0,
        "recording publication is capture-only"
    );
    database.shutdown().unwrap();
}

#[test]
fn recording_publication_rolls_back_and_reconciles_lost_reply() {
    let _guard = test_guard();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("ride.sqlite");
    let source = directory.path().join("recording.jsonl");
    let artifact = crate::CaptureWriter::start(
        source.clone(),
        WallClockUnixTimestamp::new(1234),
        "wheel-a",
        None,
        &crate::CaptureMetadata {
            advertised_services: vec![],
            gatt_fingerprints: vec![],
            annotations: vec![],
            resolved_identity: Some(cutout_core::PevcapResolvedIdentity {
                protocol_family: Some(cutout_core::ProtocolFamily::BegodeGotway),
                model: Some(cutout_core::VerifiedValue {
                    value: "Falcon".into(),
                    verification: cutout_core::VerificationStatus::SourceVerified,
                }),
                firmware: None,
            }),
        },
    )
    .unwrap()
    .finish_exported()
    .unwrap();
    let bytes = std::fs::read(&source).unwrap();
    let database = RideDatabase::open(&path).unwrap();
    let connection = Connection::open(&path).unwrap();
    connection
        .execute_batch(
            "CREATE TRIGGER reject_recording BEFORE INSERT ON pevcap_recordings
        BEGIN SELECT RAISE(ABORT, 'injected recording publication failure'); END;",
        )
        .unwrap();
    let retain = || {
        database.retain_finished_capture(
            &artifact,
            cutout_core::CaptureOrigin::Automatic,
            Some("GW-Falcon"),
            WallClockUnixTimestamp::new(9999),
        )
    };
    match retain() {
        Err(StorageError::Sqlite(_)) => {}
        other => panic!("expected injected transaction failure, got {other:?}"),
    }
    assert_eq!(std::fs::read(&source).unwrap(), bytes);
    for table in [
        "pevcap_imports",
        "pevcap_import_work",
        "pevcap_captures",
        "pevcap_capture_chunks",
        "pevcap_recordings",
        "rides",
    ] {
        let count: u64 = connection
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(count, 0, "rollback and cleanup must leave {table} empty");
    }
    connection
        .execute_batch("DROP TRIGGER reject_recording;")
        .unwrap();
    RideDatabase::fail_next_pevcap_finish_response_for_test();
    let receipt = retain().unwrap();
    assert!(!receipt.duplicate);
    let recording = receipt.recording.as_ref().unwrap();
    assert_eq!(recording.model.as_ref().unwrap().value, "Falcon");
    assert_eq!(
        recording.model.as_ref().unwrap().verification,
        cutout_core::VerificationStatus::SourceVerified
    );
    std::fs::remove_file(&source).unwrap();
    assert!(retain().unwrap().duplicate);
    for (origin, name) in [
        (cutout_core::CaptureOrigin::Manual, Some("GW-Falcon")),
        (cutout_core::CaptureOrigin::Automatic, Some("another wheel")),
    ] {
        let result = database.retain_finished_capture(
            &artifact,
            origin,
            name,
            WallClockUnixTimestamp::new(10000),
        );
        let Err(StorageError::CaptureIdentityConflict) = result else {
            panic!("expected identity conflict, got {result:?}");
        };
    }
    assert_eq!(retain().unwrap().recording, receipt.recording);
    database.shutdown().unwrap();
}

#[test]
fn recording_schema_migrates_from_25_without_changing_existing_capture() {
    let _guard = test_guard();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("ride.sqlite");
    let source = directory.path().join("capture.jsonl");
    std::fs::write(
        &source,
        PevcapCapture::new(pevcap_header(), vec![])
            .to_jsonl()
            .unwrap(),
    )
    .unwrap();
    let database = RideDatabase::open(&path).unwrap();
    let preview = database
        .preflight_pevcap(&source, PevcapEncoding::Jsonl)
        .unwrap();
    let receipt = database.confirm_pevcap_import(&preview, 1234).unwrap();
    database.shutdown().unwrap();
    let connection = Connection::open(&path).unwrap();
    let schema = || {
        connection
            .query_row::<String, _, _>(
                "SELECT sql FROM sqlite_schema WHERE name = 'pevcap_recordings'",
                [],
                |row| row.get(0),
            )
            .unwrap()
    };
    let fresh_schema = schema();
    connection
        .execute_batch(
            "DROP TABLE pevcap_recordings;
             DROP TABLE IF EXISTS ride_recording_preferences;
             DROP TABLE live_capture_ble_semantic_telemetry;
             DROP TABLE live_capture_ble_raw_telemetry_fields;
             DROP TABLE live_capture_ble_observations;
             DROP TABLE live_capture_location_observations;
             DROP TABLE live_capture_events;
             DROP TABLE live_capture_sessions;
             PRAGMA user_version = 25;",
        )
        .unwrap();
    let database = RideDatabase::open(&path).unwrap();
    assert_eq!(schema(), fresh_schema);
    let history = database
        .list_pevcap_captures(None, QueryLimit::new(1).unwrap())
        .unwrap();
    assert_eq!(history.captures[0].artifact_digest, receipt.artifact_digest);
    assert_eq!(history.captures[0].recording, None);
    assert_eq!(
        database
            .pevcap_capture_chunk(&receipt.artifact_digest, 0)
            .unwrap(),
        Some(std::fs::read(source).unwrap())
    );
    database.shutdown().unwrap();
}

#[test]
fn recording_digest_collision_preserves_the_first_writer_identity() {
    let _guard = test_guard();
    let directory = tempfile::tempdir().unwrap();
    let finish = |name| {
        crate::CaptureWriter::start(
            directory.path().join(name),
            WallClockUnixTimestamp::new(1234),
            "wheel-a",
            None,
            &crate::CaptureMetadata {
                advertised_services: vec![],
                gatt_fingerprints: vec![],
                resolved_identity: None,
                annotations: vec![],
            },
        )
        .unwrap()
        .finish_exported()
        .unwrap()
    };
    let first = finish("first.jsonl");
    let second = finish("second.jsonl");
    assert_ne!(first.id(), second.id());
    assert_eq!(
        std::fs::read(first.path()).unwrap(),
        std::fs::read(second.path()).unwrap()
    );
    let database = RideDatabase::open(&directory.path().join("ride.sqlite")).unwrap();
    let retain = |artifact| {
        database.retain_finished_capture(
            artifact,
            cutout_core::CaptureOrigin::Manual,
            None,
            WallClockUnixTimestamp::new(9999),
        )
    };
    let receipt = retain(&first).unwrap();
    let result = retain(&second);
    let Err(StorageError::CaptureIdentityConflict) = result else {
        panic!("expected conflicting writer identity, got {result:?}");
    };
    assert!(second.path().exists());
    assert_eq!(retain(&first).unwrap().recording, receipt.recording);
    assert_eq!(
        database
            .list_pevcap_captures(None, QueryLimit::new(10).unwrap())
            .unwrap()
            .captures
            .len(),
        1
    );
    database.shutdown().unwrap();
}

#[test]
fn stored_capture_history_index_is_identical_after_schema_24_migration() {
    let _guard = test_guard();
    let directory =
        std::env::temp_dir().join(format!("cutout-history-migration-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&directory).unwrap();
    let path = directory.join("ride.sqlite");
    RideDatabase::open(&path).unwrap().shutdown().unwrap();
    let connection = Connection::open(&path).unwrap();
    let fresh_sql: String = connection
        .query_row(
            "SELECT sql FROM sqlite_schema WHERE name = 'pevcap_imports_history'",
            [],
            |row| row.get(0),
        )
        .expect("fresh schema has the capture history index");
    connection
        .execute_batch(
            "DROP INDEX pevcap_imports_history;
             DROP TABLE IF EXISTS ride_recording_preferences;
             DROP TABLE live_capture_ble_semantic_telemetry;
             DROP TABLE live_capture_ble_raw_telemetry_fields;
             DROP TABLE live_capture_ble_observations;
             DROP TABLE live_capture_location_observations;
             DROP TABLE live_capture_events;
             DROP TABLE live_capture_sessions;
             PRAGMA user_version = 24;",
        )
        .unwrap();
    drop(connection);
    RideDatabase::open(&path).unwrap().shutdown().unwrap();
    let connection = Connection::open(&path).unwrap();
    let migrated_sql: String = connection
        .query_row(
            "SELECT sql FROM sqlite_schema WHERE name = 'pevcap_imports_history'",
            [],
            |row| row.get(0),
        )
        .expect("migration adds the capture history index");
    assert_eq!(fresh_sql, migrated_sql);
    let version: i64 = connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(version, crate::storage::CURRENT_SCHEMA_VERSION);
    drop(connection);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn stored_capture_history_survives_restart_and_missing_files() {
    let _guard = test_guard();
    let directory = std::env::temp_dir().join(format!("cutout-history-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&directory).unwrap();
    let path = directory.join("ride.sqlite");
    let source = directory.join("source.pevcap");
    let database = RideDatabase::open(&path).unwrap();
    let mut expected = Vec::new();
    for (ordinal, encoding) in [PevcapEncoding::Jsonl, PevcapEncoding::Binary]
        .into_iter()
        .enumerate()
    {
        let record = if ordinal == 0 {
            PevcapRecord::link_up(MonotonicTimestamp::new(1), None)
        } else {
            pevcap_location_record(1, 40.0, Some(3.0))
        };
        let bytes = PevcapCapture::new(pevcap_header(), vec![record])
            .encode(encoding)
            .unwrap();
        std::fs::write(&source, &bytes).unwrap();
        let preview = database.preflight_pevcap(&source, encoding).unwrap();
        let receipt = database.confirm_pevcap_import(&preview, 1234).unwrap();
        expected.push((receipt.artifact_digest, encoding, bytes, receipt.ride_id));
    }
    std::fs::remove_file(&source).unwrap();
    database.shutdown().unwrap();
    let connection = Connection::open(&path).unwrap();
    connection
        .execute_batch(
            "DROP INDEX pevcap_imports_history;
             DROP TABLE IF EXISTS ride_recording_preferences;
             DROP TABLE live_capture_ble_semantic_telemetry;
             DROP TABLE live_capture_ble_raw_telemetry_fields;
             DROP TABLE live_capture_ble_observations;
             DROP TABLE live_capture_location_observations;
             DROP TABLE live_capture_events;
             DROP TABLE live_capture_sessions;
             PRAGMA user_version = 24;",
        )
        .unwrap();
    drop(connection);
    let database = RideDatabase::open(&path).unwrap();
    expected.sort_by(|left, right| right.0.cmp(&left.0));
    let mut cursor = None;
    for (index, (digest, encoding, bytes, ride_id)) in expected.into_iter().enumerate() {
        let page = database
            .list_pevcap_captures(cursor, QueryLimit::new(1).unwrap())
            .unwrap();
        assert_eq!(page.captures.len(), 1);
        let capture = &page.captures[0];
        assert_eq!(capture.artifact_digest, digest);
        assert_eq!(capture.encoding, encoding);
        assert_eq!(capture.imported_at_milliseconds, 1234);
        assert_eq!(capture.artifact_size, u64::try_from(bytes.len()).unwrap());
        assert_eq!(capture.record_count, 1);
        assert_eq!(capture.ride_id, ride_id);
        assert_eq!(capture.location_count, u64::from(ride_id.is_some()));
        assert_eq!(
            database.pevcap_capture_chunk(&digest, 0).unwrap(),
            Some(bytes)
        );
        assert_eq!(page.next_cursor.is_some(), index == 0);
        cursor = page.next_cursor;
    }
    assert_eq!(
        database
            .list_rides(None, QueryLimit::new(10).unwrap())
            .unwrap()
            .rides()
            .len(),
        1
    );
    database.shutdown().unwrap();
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn capture_only_bytes_survive_without_external_files() {
    let _guard = test_guard();
    for encoding in [PevcapEncoding::Jsonl, PevcapEncoding::Binary] {
        let directory =
            std::env::temp_dir().join(format!("cutout-sqlite-capture-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("ride.sqlite");
        let source = directory.join("source.pevcap");
        let mut record = PevcapRecord::link_up(MonotonicTimestamp::new(1), None);
        record.direction = cutout_core::PevcapDirection::Inbound;
        record.service = Some(record.characteristic);
        record.bytes = vec![0xde, 0xad, 0xbe, 0xef].into();
        let bytes = PevcapCapture::new(pevcap_header(), vec![record; 2_000])
            .encode(encoding)
            .unwrap();
        std::fs::write(&source, &bytes).unwrap();
        let database = RideDatabase::open(&path).unwrap();
        let preview = database.preflight_pevcap(&source, encoding).unwrap();
        let receipt = database
            .confirm_pevcap_import(&preview, 1_700_000_000_000)
            .unwrap();
        assert_eq!(receipt.outcome, PevcapImportOutcome::CaptureOnly);
        let staging_directory = path.with_file_name("ride.sqlite.pevcap-imports");
        assert_eq!(
            std::fs::read_dir(&staging_directory).unwrap().count(),
            0,
            "a successful SQL-backed import must not retain a second full-size artifact"
        );
        database.shutdown().unwrap();
        std::fs::remove_file(&source).unwrap();
        let database = RideDatabase::open(&path).unwrap();
        let retry_source = directory.join("retry-source.pevcap");
        std::fs::write(&retry_source, &bytes).unwrap();
        let retry_preview = database.preflight_pevcap(&retry_source, encoding).unwrap();
        let duplicate = database
            .confirm_pevcap_import(&retry_preview, 1_700_000_000_001)
            .unwrap();
        assert!(duplicate.duplicate);
        assert_eq!(duplicate.artifact_digest, receipt.artifact_digest);
        let mut reconstructed = Vec::new();
        let mut sequence = 0;
        while let Some(chunk) = database
            .pevcap_capture_chunk(&receipt.artifact_digest, sequence)
            .unwrap()
        {
            assert!(chunk.len() <= 65_536);
            reconstructed.extend(chunk);
            sequence += 1;
        }
        assert!(sequence > 1);
        assert_eq!(reconstructed, bytes);
        assert_eq!(
            database
                .list_rides(None, QueryLimit::new(10).unwrap())
                .unwrap()
                .rides(),
            []
        );
        database.shutdown().unwrap();
        let connection = Connection::open(&path).unwrap();
        let stored = connection.prepare(
            "SELECT payload FROM pevcap_capture_chunks WHERE artifact_digest = ?1 ORDER BY sequence"
        ).unwrap().query_map([&receipt.artifact_digest], |row| row.get::<_, Vec<u8>>(0))
            .unwrap().collect::<Result<Vec<_>, _>>().unwrap().concat();
        assert_eq!(stored, bytes);
        drop(connection);
        std::fs::remove_dir_all(&directory).unwrap();
    }
}

#[test]
fn original_capture_exports_from_sqlite_byte_identically_without_overwriting() {
    let _guard = test_guard();
    for encoding in [PevcapEncoding::Jsonl, PevcapEncoding::Binary] {
        let directory = std::env::temp_dir().join(format!(
            "cutout-sqlite-capture-export-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir(&directory).unwrap();
        let database_path = directory.join("ride.sqlite");
        let source_path = directory.join("source.pevcap");
        let export_path = directory.join("export.pevcap");
        let bytes = PevcapCapture::new(
            pevcap_header(),
            vec![PevcapRecord::link_up(MonotonicTimestamp::new(1), None); 2_000],
        )
        .encode(encoding)
        .unwrap();
        std::fs::write(&source_path, &bytes).unwrap();

        let database = RideDatabase::open(&database_path).unwrap();
        let preview = database.preflight_pevcap(&source_path, encoding).unwrap();
        let receipt = database
            .confirm_pevcap_import(&preview, 1_700_000_000_000)
            .unwrap();
        std::fs::remove_file(source_path).unwrap();

        assert_eq!(
            database
                .export_pevcap_capture(&receipt.artifact_digest, &export_path)
                .unwrap(),
            receipt.artifact_digest
        );
        assert_eq!(std::fs::read(&export_path).unwrap(), bytes);
        assert!(
            database
                .export_pevcap_capture(&receipt.artifact_digest, &export_path)
                .is_err()
        );
        assert_eq!(std::fs::read(&export_path).unwrap(), bytes);

        database.shutdown().unwrap();
        let connection = Connection::open(&database_path).unwrap();
        connection
            .execute(
                "UPDATE pevcap_capture_chunks SET payload = X'00'
             WHERE artifact_digest = ?1 AND sequence = 0",
                [&receipt.artifact_digest],
            )
            .unwrap();
        drop(connection);
        let database = RideDatabase::open(&database_path).unwrap();
        let corrupt_export_path = directory.join("corrupt.pevcap");
        assert!(
            database
                .export_pevcap_capture(&receipt.artifact_digest, &corrupt_export_path)
                .is_err()
        );
        assert!(!corrupt_export_path.exists());
        database.shutdown().unwrap();
        std::fs::remove_dir_all(directory).unwrap();
    }
}

#[test]
fn schema_fifteen_capture_backfill_preserves_receipts_and_rides() {
    let _guard = test_guard();
    for with_gps in [false, true] {
        let directory =
            std::env::temp_dir().join(format!("cutout-capture-backfill-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("ride.sqlite");
        let source = directory.join("source.jsonl");
        let record = if with_gps {
            pevcap_location_record(1, 40.0, Some(3.0))
        } else {
            PevcapRecord::link_up(MonotonicTimestamp::new(1), None)
        };
        let bytes = PevcapCapture::new(pevcap_header(), vec![record])
            .encode(PevcapEncoding::Jsonl)
            .unwrap();
        std::fs::write(&source, &bytes).unwrap();
        let database = RideDatabase::open(&path).unwrap();
        let preview = database
            .preflight_pevcap(&source, PevcapEncoding::Jsonl)
            .unwrap();
        let original = database
            .confirm_pevcap_import(&preview, 1_700_000_000_010)
            .unwrap();
        database.shutdown().unwrap();
        let connection = Connection::open(&path).unwrap();
        remove_current_bms_storage(&connection);
        connection
            .execute_batch(
                "DROP TABLE pevcap_capture_chunks; DROP TABLE pevcap_captures;
             DROP TABLE phone_alarm_preferences;
             DROP TABLE IF EXISTS ride_recording_preferences;
             DROP TABLE live_capture_ble_semantic_telemetry;
             DROP TABLE live_capture_ble_raw_telemetry_fields;
             DROP TABLE live_capture_ble_observations;
             DROP TABLE live_capture_location_observations;
             DROP TABLE live_capture_events;
             DROP TABLE live_capture_sessions;
             PRAGMA user_version = 15;",
            )
            .unwrap();
        drop(connection);
        let database = RideDatabase::open(&path).unwrap();
        assert_eq!(
            database
                .pevcap_capture_chunk(&original.artifact_digest, 0)
                .unwrap(),
            None
        );
        let duplicate = database
            .confirm_pevcap_import(&preview, 1_700_000_000_020)
            .unwrap();
        assert!(duplicate.duplicate);
        assert_eq!(duplicate.ride_id, original.ride_id);
        assert_eq!(
            database
                .pevcap_capture_chunk(&original.artifact_digest, 0)
                .unwrap(),
            Some(bytes)
        );
        assert_eq!(
            database
                .list_rides(None, QueryLimit::new(10).unwrap())
                .unwrap()
                .rides()
                .len(),
            usize::from(with_gps)
        );
        database.shutdown().unwrap();
        let connection = Connection::open(&path).unwrap();
        let imported_at: u64 = connection
            .query_row("SELECT imported_at_ms FROM pevcap_imports", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(imported_at, 1_700_000_000_010);
        assert!(
            connection
                .execute(
                    "UPDATE pevcap_captures SET written_bytes = written_bytes - 1",
                    []
                )
                .is_err()
        );
        drop(connection);
        std::fs::remove_dir_all(&directory).unwrap();
    }
}

#[test]
fn capture_only_pevcap_import_does_not_publish_an_empty_ride() {
    let _guard = test_guard();
    let database_path = std::env::temp_dir().join(format!(
        "libcutout-persistence-capture-only-db-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let artifact_path = std::env::temp_dir().join(format!(
        "libcutout-persistence-capture-only-{}.jsonl",
        uuid::Uuid::new_v4()
    ));
    let header = PevcapHeader::new(
        WallClockUnixTimestamp::new(1_700_000_000_000),
        "darwin",
        None,
        &[],
        &[],
        None,
        None,
        "test",
        [0; 32],
        &[],
    )
    .unwrap();
    let capture = PevcapCapture::new(
        header,
        vec![PevcapRecord::link_up(MonotonicTimestamp::new(1), None)],
    );
    std::fs::write(&artifact_path, capture.to_jsonl().unwrap()).unwrap();

    let database = RideDatabase::open(&database_path).unwrap();
    let preview = database
        .preflight_pevcap(&artifact_path, PevcapEncoding::Jsonl)
        .unwrap();
    assert_eq!(preview.outcome(), PevcapImportOutcome::CaptureOnly);
    let receipt = database
        .confirm_pevcap_import(&preview, 1_700_000_000_000)
        .unwrap();
    assert_eq!(receipt.ride_id, None);
    assert_eq!(receipt.outcome, PevcapImportOutcome::CaptureOnly);
    assert_eq!(
        database
            .list_rides(None, QueryLimit::new(10).unwrap())
            .unwrap()
            .rides(),
        []
    );
    let duplicate_preview = database
        .preflight_pevcap(&artifact_path, PevcapEncoding::Jsonl)
        .unwrap();
    assert_eq!(
        duplicate_preview.outcome(),
        PevcapImportOutcome::AlreadyImported
    );
    assert_eq!(
        duplicate_preview.warnings(),
        &[PevcapImportWarning::NoRouteLocations]
    );
    let without_warnings = pevcap_preview_variant(
        &duplicate_preview,
        duplicate_preview.artifact_size(),
        duplicate_preview.record_count(),
        duplicate_preview.location_count(),
        duplicate_preview.duration_milliseconds(),
        duplicate_preview.outcome(),
        vec![],
    );
    assert!(matches!(
        database.confirm_pevcap_import(&without_warnings, 1_700_000_000_001),
        Err(StorageError::PevcapPreviewChanged)
    ));
    let duplicate_receipt = database
        .confirm_pevcap_import(&duplicate_preview, 1_700_000_000_001)
        .unwrap();
    assert!(duplicate_receipt.duplicate);
    assert_eq!(duplicate_receipt.ride_id, None);
    assert_eq!(duplicate_receipt.outcome, PevcapImportOutcome::CaptureOnly);
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(database_path);
    let _ = std::fs::remove_file(artifact_path);
}

#[test]
fn location_only_pevcap_preflight_applies_duration_limit() {
    let _guard = test_guard();
    let database_path = std::env::temp_dir().join(format!(
        "libcutout-persistence-pevcap-location-duration-db-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let artifact_path = std::env::temp_dir().join(format!(
        "libcutout-persistence-pevcap-location-duration-{}.jsonl",
        uuid::Uuid::new_v4()
    ));
    let header = PevcapHeader::new(
        WallClockUnixTimestamp::new(1_700_000_000_000),
        "darwin",
        None,
        &[],
        &[],
        None,
        None,
        "test",
        [0; 32],
        &[],
    )
    .unwrap();
    let location = |monotonic_ms, wall_clock_unix_ms| {
        PevcapLocationSample::new(
            MonotonicTimestamp::new(monotonic_ms),
            PevcapPhoneLocation {
                wall_clock_unix_ms,
                latitude_degrees: 40.0,
                longitude_degrees: -105.0,
                altitude_meters: 1_600.0,
                horizontal_accuracy_meters: Some(3.0),
                vertical_accuracy_meters: None,
                speed_meters_per_second: None,
                speed_accuracy_meters_per_second: None,
                course_degrees: None,
                course_accuracy_degrees: None,
            },
            None,
            None,
        )
        .unwrap()
    };
    let capture = PevcapCapture::new_with_locations(
        header,
        vec![],
        vec![
            location(0, 1_700_000_000_000),
            location(24 * 60 * 60 * 1_000 + 1, 1_700_086_400_001),
        ],
    );
    std::fs::write(&artifact_path, capture.to_jsonl().unwrap()).unwrap();

    let database = RideDatabase::open(&database_path).unwrap();
    assert!(matches!(
        database.preflight_pevcap(&artifact_path, PevcapEncoding::Jsonl),
        Err(StorageError::PevcapLimitExceeded {
            resource: "duration milliseconds",
            ..
        })
    ));
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(database_path);
    let _ = std::fs::remove_file(artifact_path);
}

#[test]
fn pevcap_confirmation_rejects_a_source_changed_after_preflight() {
    let _guard = test_guard();
    let database_path = std::env::temp_dir().join(format!(
        "libcutout-persistence-changed-pevcap-db-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let artifact_path = std::env::temp_dir().join(format!(
        "libcutout-persistence-changed-pevcap-{}.jsonl",
        uuid::Uuid::new_v4()
    ));
    let header = PevcapHeader::new(
        WallClockUnixTimestamp::new(1_700_000_000_000),
        "darwin",
        None,
        &[],
        &[],
        None,
        None,
        "test",
        [0; 32],
        &[],
    )
    .unwrap();
    let original = PevcapCapture::new(
        header.clone(),
        vec![PevcapRecord::link_up(MonotonicTimestamp::new(1), None)],
    );
    std::fs::write(&artifact_path, original.to_jsonl().unwrap()).unwrap();
    let database = RideDatabase::open(&database_path).unwrap();
    let preview = database
        .preflight_pevcap(&artifact_path, PevcapEncoding::Jsonl)
        .unwrap();

    let changed = PevcapCapture::new(
        header,
        vec![PevcapRecord::link_up(MonotonicTimestamp::new(2), None)],
    );
    std::fs::write(&artifact_path, changed.to_jsonl().unwrap()).unwrap();
    assert!(matches!(
        database.confirm_pevcap_import(&preview, 1_700_000_000_000),
        Err(StorageError::PevcapPreviewChanged)
    ));
    assert_eq!(
        database
            .list_rides(None, QueryLimit::new(10).unwrap())
            .unwrap()
            .rides(),
        []
    );
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(database_path);
    let _ = std::fs::remove_file(artifact_path);
}

#[test]
fn pevcap_confirmation_reconciles_a_committed_finish_response_loss() {
    let _guard = test_guard();
    let database_path = std::env::temp_dir().join(format!(
        "libcutout-persistence-pevcap-finish-response-loss-db-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let artifact_path = std::env::temp_dir().join(format!(
        "libcutout-persistence-pevcap-finish-response-loss-{}.jsonl",
        uuid::Uuid::new_v4()
    ));
    let capture = PevcapCapture::new(
        PevcapHeader::new(
            WallClockUnixTimestamp::new(1_700_000_000_000),
            "darwin",
            None,
            &[],
            &[],
            None,
            None,
            "test",
            [0; 32],
            &[],
        )
        .unwrap(),
        vec![
            PevcapRecord::link_up(MonotonicTimestamp::new(1_000), None).with_phone_location(
                PevcapPhoneLocation {
                    wall_clock_unix_ms: 1_700_000_000_000,
                    latitude_degrees: 40.0,
                    longitude_degrees: -105.0,
                    altitude_meters: 1_600.0,
                    horizontal_accuracy_meters: Some(3.0),
                    vertical_accuracy_meters: None,
                    speed_meters_per_second: None,
                    speed_accuracy_meters_per_second: None,
                    course_degrees: None,
                    course_accuracy_degrees: None,
                },
            ),
        ],
    );
    let source_bytes = capture.to_jsonl().unwrap().into_bytes();
    std::fs::write(&artifact_path, &source_bytes).unwrap();

    let database = RideDatabase::open(&database_path).unwrap();
    let preview = database
        .preflight_pevcap(&artifact_path, PevcapEncoding::Jsonl)
        .unwrap();
    RideDatabase::fail_next_pevcap_finish_response_for_test();

    let receipt = database
        .confirm_pevcap_import(&preview, 1_700_000_000_000)
        .unwrap();
    assert!(!receipt.duplicate);
    assert_eq!(receipt.location_count, 1);
    let export_path = artifact_path.with_extension("export.jsonl");
    database
        .export_pevcap_capture(&receipt.artifact_digest, &export_path)
        .unwrap();
    assert_eq!(std::fs::read(&export_path).unwrap(), source_bytes);
    let duplicate = database
        .confirm_pevcap_import(&preview, 1_700_000_000_001)
        .unwrap();
    assert!(duplicate.duplicate);

    database.shutdown().unwrap();
    let _ = std::fs::remove_file(database_path);
    let _ = std::fs::remove_file(artifact_path);
}

#[test]
fn capture_submission_gps_snapshot_recovers_lost_publication_response() {
    let _guard = test_guard();
    let directory = tempfile::tempdir().unwrap();
    let database = RideDatabase::open(&directory.path().join("ride.sqlite")).unwrap();
    let writer = LiveCaptureWriter::start_with_database(
        directory.path().join("private-original.jsonl"),
        WallClockUnixTimestamp::new(1_700_000_000_000),
        "unsupported-wheel",
        None,
        &LiveCaptureMetadata {
            advertised_services: vec![],
            gatt_fingerprints: vec![],
            resolved_identity: None,
            annotations: vec![],
        },
        database.clone(),
    )
    .unwrap();
    assert_eq!(
        writer.try_send_record(
            PevcapRecord::inbound_notification(
                MonotonicTimestamp::new(10),
                GattChannel::from_bytes([0x11; 16]),
                GattChannel::from_bytes([0x22; 16]),
                vec![0xff, 0x00, 0xa5],
            )
            .with_phone_location(PevcapPhoneLocation {
                wall_clock_unix_ms: 1_700_000_000_010,
                latitude_degrees: 39.7,
                longitude_degrees: -104.9,
                altitude_meters: 1.0,
                horizontal_accuracy_meters: Some(3.0),
                vertical_accuracy_meters: None,
                speed_meters_per_second: None,
                speed_accuracy_meters_per_second: None,
                course_degrees: None,
                course_accuracy_degrees: None,
            })
        ),
        CaptureWriteOutcome::Accepted
    );
    let crate::CaptureWriterFinish::DatabaseFinished {
        live_capture_id,
        receipt,
        ..
    } = writer.finish_without_export().unwrap()
    else {
        panic!("database completion required");
    };
    database
        .retain_finished_database_capture(
            &receipt,
            cutout_core::CaptureOrigin::Manual,
            Some("Unverified advertisement"),
            WallClockUnixTimestamp::new(1_700_000_001_000),
        )
        .unwrap();
    let source = crate::CaptureSubmissionSource::LiveCapture(live_capture_id);
    let expected_path = directory.path().join("expected.jsonl");
    database
        .export_live_capture(live_capture_id, &expected_path)
        .unwrap();
    let expected_bytes = std::fs::read(expected_path).unwrap();

    RideDatabase::fail_next_pevcap_finish_response_for_test();
    let prepared = database.prepare_capture_submission(source).unwrap();
    assert!(!prepared.categories.location);
    assert_eq!(prepared.phase, crate::CaptureSubmissionPhase::Prepared);
    assert_eq!(
        database.prepare_capture_submission(source).unwrap(),
        prepared
    );
    assert_eq!(
        database
            .list_rides(None, QueryLimit::new(10).unwrap())
            .unwrap()
            .rides(),
        []
    );
    let recovered_path = directory.path().join("recovered.jsonl");
    database
        .export_pevcap_capture(&prepared.metadata.sha256, &recovered_path)
        .unwrap();
    assert_eq!(std::fs::read(recovered_path).unwrap(), expected_bytes);
    assert!(!directory.path().join("private-original.jsonl").exists());
}

#[test]
fn duplicate_pevcap_confirmation_rejects_tampered_reviewed_facts() {
    let _guard = test_guard();
    let database_path = std::env::temp_dir().join(format!(
        "libcutout-persistence-pevcap-duplicate-tampered-db-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let artifact_path = std::env::temp_dir().join(format!(
        "libcutout-persistence-pevcap-duplicate-tampered-{}.jsonl",
        uuid::Uuid::new_v4()
    ));
    let capture = PevcapCapture::new(
        pevcap_header(),
        vec![pevcap_location_record(1_000, 40.0, Some(3.0))],
    );
    std::fs::write(&artifact_path, capture.to_jsonl().unwrap()).unwrap();

    let database = RideDatabase::open(&database_path).unwrap();
    let preview = database
        .preflight_pevcap(&artifact_path, PevcapEncoding::Jsonl)
        .unwrap();
    let receipt = database
        .confirm_pevcap_import(&preview, 1_700_000_000_000)
        .unwrap();
    assert_duplicate_preview_variants_rejected(&database, &preview);
    assert_eq!(
        database
            .confirm_pevcap_import(&preview, 1_700_000_000_002)
            .unwrap()
            .ride_id,
        receipt.ride_id
    );
    database.shutdown().unwrap();

    let connection = Connection::open(&database_path).unwrap();
    connection
        .execute(
            "UPDATE pevcap_imports SET location_count = 0 WHERE artifact_digest = ?1",
            [&receipt.artifact_digest],
        )
        .unwrap();
    drop(connection);
    let database = RideDatabase::open(&database_path).unwrap();
    let duplicate_preview = database
        .preflight_pevcap(&artifact_path, PevcapEncoding::Jsonl)
        .unwrap();
    assert!(matches!(
        database.confirm_pevcap_import(&duplicate_preview, 1_700_000_000_003),
        Err(StorageError::PevcapPreviewChanged)
    ));
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(database_path);
    let _ = std::fs::remove_file(artifact_path);
}

#[test]
fn pevcap_confirmation_cleans_managed_artifact_when_begin_fails() {
    let _guard = test_guard();
    let database_path = std::env::temp_dir().join(format!(
        "libcutout-persistence-pevcap-begin-failure-db-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let artifact_path = std::env::temp_dir().join(format!(
        "libcutout-persistence-pevcap-begin-failure-{}.jsonl",
        uuid::Uuid::new_v4()
    ));
    let header = PevcapHeader::new(
        WallClockUnixTimestamp::new(1_700_000_000_000),
        "darwin",
        None,
        &[],
        &[],
        None,
        None,
        "test",
        [0; 32],
        &[],
    )
    .unwrap();
    let capture = PevcapCapture::new(
        header,
        vec![PevcapRecord::link_up(MonotonicTimestamp::new(1), None)],
    );
    std::fs::write(&artifact_path, capture.to_jsonl().unwrap()).unwrap();

    let database = RideDatabase::open(&database_path).unwrap();
    let preview = database
        .preflight_pevcap(&artifact_path, PevcapEncoding::Jsonl)
        .unwrap();
    assert!(database.confirm_pevcap_import(&preview, u64::MAX).is_err());
    let mut managed_directory = database_path.as_os_str().to_owned();
    managed_directory.push(".pevcap-imports");
    let managed_directory = std::path::PathBuf::from(managed_directory);
    let managed_entries = match std::fs::read_dir(&managed_directory) {
        Ok(entries) => entries.count(),
        Err(_) => 0,
    };
    assert_eq!(managed_entries, 0);
    database.shutdown().unwrap();
    let _ = std::fs::remove_dir(managed_directory);
    let _ = std::fs::remove_file(database_path);
    let _ = std::fs::remove_file(artifact_path);
}

#[test]
fn pevcap_begin_failure_preserves_preexisting_managed_artifact() {
    let _guard = test_guard();
    let directory = tempfile::tempdir().unwrap();
    let database_path = directory.path().join("ride.sqlite");
    let source_path = directory.path().join("source.jsonl");
    let bytes = PevcapCapture::new(
        pevcap_header(),
        vec![PevcapRecord::link_up(MonotonicTimestamp::new(1), None)],
    )
    .to_jsonl()
    .unwrap();
    std::fs::write(&source_path, &bytes).unwrap();
    let database = RideDatabase::open(&database_path).unwrap();
    let preview = database
        .preflight_pevcap(&source_path, PevcapEncoding::Jsonl)
        .unwrap();
    let mut managed_directory = database_path.as_os_str().to_owned();
    managed_directory.push(".pevcap-imports");
    let managed_directory = std::path::PathBuf::from(managed_directory);
    std::fs::create_dir(&managed_directory).unwrap();
    let accepted_path = managed_directory.join(format!("{}.jsonl", preview.artifact_digest()));
    std::fs::write(&accepted_path, &bytes).unwrap();

    assert!(database.confirm_pevcap_import(&preview, u64::MAX).is_err());
    assert_eq!(std::fs::read_to_string(&accepted_path).unwrap(), bytes);
    assert_eq!(std::fs::read_dir(managed_directory).unwrap().count(), 1);
    database.shutdown().unwrap();
}

#[test]
fn pevcap_preflight_rejects_artifact_and_duration_limit_overruns() {
    let _guard = test_guard();
    let database_path = std::env::temp_dir().join(format!(
        "libcutout-persistence-pevcap-limits-db-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&database_path).unwrap();
    let oversized_path = std::env::temp_dir().join(format!(
        "libcutout-persistence-oversized-pevcap-{}.jsonl",
        uuid::Uuid::new_v4()
    ));
    std::fs::File::create(&oversized_path)
        .unwrap()
        .set_len(cutout_core::MAX_CAPTURE_SUBMISSION_BYTES + 1)
        .unwrap();
    assert!(matches!(
        database.preflight_pevcap(&oversized_path, PevcapEncoding::Jsonl),
        Err(StorageError::PevcapLimitExceeded {
            resource: "artifact bytes",
            ..
        })
    ));

    let long_path = std::env::temp_dir().join(format!(
        "libcutout-persistence-long-pevcap-{}.jsonl",
        uuid::Uuid::new_v4()
    ));
    let header = PevcapHeader::new(
        WallClockUnixTimestamp::new(1_700_000_000_000),
        "darwin",
        None,
        &[],
        &[],
        None,
        None,
        "test",
        [0; 32],
        &[],
    )
    .unwrap();
    let capture = PevcapCapture::new(
        header,
        vec![
            PevcapRecord::link_up(MonotonicTimestamp::new(0), None),
            PevcapRecord::link_down(MonotonicTimestamp::new(86_400_001)),
        ],
    );
    std::fs::write(&long_path, capture.to_jsonl().unwrap()).unwrap();
    assert!(matches!(
        database.preflight_pevcap(&long_path, PevcapEncoding::Jsonl),
        Err(StorageError::PevcapLimitExceeded {
            resource: "duration milliseconds",
            ..
        })
    ));
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(database_path);
    let _ = std::fs::remove_file(oversized_path);
    let _ = std::fs::remove_file(long_path);
}

#[test]
fn reopen_removes_abandoned_pevcap_work_and_draft_ride() {
    let _guard = test_guard();
    let database_path = std::env::temp_dir().join(format!(
        "libcutout-persistence-abandoned-pevcap-db-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let canonical_database_path = database_path
        .parent()
        .unwrap()
        .canonicalize()
        .unwrap()
        .join(database_path.file_name().unwrap());
    let mut managed_directory = canonical_database_path.as_os_str().to_owned();
    managed_directory.push(".pevcap-imports");
    let managed_directory = std::path::PathBuf::from(managed_directory);
    std::fs::create_dir_all(&managed_directory).unwrap();
    let managed_path = managed_directory.join("abandoned.jsonl");
    let committed_stage_path = managed_directory.join(format!(".stage-{}.tmp", "2".repeat(64)));
    let external_path = std::env::temp_dir().join(format!(
        "libcutout-persistence-unmanaged-pevcap-{}.jsonl",
        uuid::Uuid::new_v4()
    ));
    std::fs::write(&managed_path, b"abandoned").unwrap();
    std::fs::write(&committed_stage_path, b"orphaned post-commit stage").unwrap();
    std::fs::write(&external_path, b"outside managed storage").unwrap();
    let database = RideDatabase::open(&database_path).unwrap();
    database.shutdown().unwrap();
    let ride_id = uuid::Uuid::new_v4().to_string();
    let connection = Connection::open(&database_path).unwrap();
    connection
        .execute(
            "INSERT INTO rides
                (id, source, state, created_at_ms, updated_at_ms, point_count, distance_mm)
             VALUES (?1, 'pevcap_import', 'draft', 1, 1, 0, 0)",
            [&ride_id],
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO pevcap_import_work (artifact_digest, artifact_path, ride_id)
             VALUES (?1, ?2, ?3)",
            rusqlite::params!["0".repeat(64), managed_path.to_string_lossy(), ride_id],
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO pevcap_import_work (artifact_digest, artifact_path, ride_id)
             VALUES (?1, ?2, ?3)",
            rusqlite::params!["1".repeat(64), external_path.to_string_lossy(), ride_id],
        )
        .unwrap();
    drop(connection);

    let reopened = RideDatabase::open(&database_path).unwrap();
    assert!(!managed_path.exists());
    assert!(!committed_stage_path.exists());
    assert!(external_path.exists());
    assert_eq!(
        reopened
            .list_rides(None, QueryLimit::new(10).unwrap())
            .unwrap()
            .rides(),
        []
    );
    reopened.shutdown().unwrap();
    let connection = Connection::open(&database_path).unwrap();
    let work_count: u64 = connection
        .query_row("SELECT COUNT(*) FROM pevcap_import_work", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(work_count, 0);
    drop(connection);
    let _ = std::fs::remove_file(database_path);
    let _ = std::fs::remove_file(external_path);
    let _ = std::fs::remove_dir(managed_directory);
}

#[test]
fn legacy_schema_versions_migrate_to_the_current_schema() {
    let _guard = test_guard();
    for version in [1_i64, 2_i64] {
        let path = std::env::temp_dir().join(format!(
            "libcutout-persistence-legacy-v{version}-{}.sqlite",
            uuid::Uuid::new_v4()
        ));
        create_legacy_schema(&path, version);
        let ride_id = uuid::Uuid::new_v4().to_string();
        let connection = Connection::open(&path).unwrap();
        connection
            .execute(
                "INSERT INTO rides
                    (id, source, state, created_at_ms, updated_at_ms, point_count, distance_mm)
                 VALUES (?1, 'live', 'saved', 10, 20, 1, 1234)",
                [&ride_id],
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO ride_points
                    (ride_id, sequence, monotonic_ms, wall_clock_ms, latitude_e7,
                     longitude_e7, horizontal_accuracy_mm, source)
                 VALUES (?1, 0, 1, 2, 400000000, -1050000000, NULL, 'live')",
                [&ride_id],
            )
            .unwrap();
        if version >= 2 {
            connection
                .execute(
                    "INSERT INTO selected_device (id, platform_identifier, updated_at_ms)
                     VALUES (1, 'legacy-device', 42)",
                    [],
                )
                .unwrap();
        }
        drop(connection);
        let database = RideDatabase::open(&path)
            .unwrap_or_else(|error| panic!("schema v{version} migration failed: {error:?}"));
        database.shutdown().unwrap();

        let connection = Connection::open(&path).unwrap();
        let current_version: i64 = connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(current_version, crate::storage::CURRENT_SCHEMA_VERSION);
        let music_tables: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM sqlite_schema
                 WHERE type = 'table' AND name IN ('ride_music_history', 'ride_music_event')",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(music_tables, 2);
        drop(connection);

        let reopened = RideDatabase::open(&path).unwrap();
        reopened.shutdown().unwrap();

        let connection = Connection::open(&path).unwrap();
        let devices_table: String = connection
            .query_row(
                "SELECT name FROM sqlite_master WHERE type = 'table' AND name = 'devices'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(devices_table, "devices");
        let pevcap_table: String = connection
            .query_row(
                "SELECT name FROM sqlite_master WHERE type = 'table' AND name = 'pevcap_imports'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(pevcap_table, "pevcap_imports");
        let persisted_ride: (String, u64, u64) = connection
            .query_row(
                "SELECT id, point_count, distance_mm FROM rides WHERE id = ?1",
                [&ride_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();
        assert_eq!(persisted_ride, (ride_id, 1, 1234));
        if version >= 2 {
            let selected: String = connection
                .query_row(
                    "SELECT platform_identifier FROM selected_device WHERE singleton_key = ?1",
                    [crate::storage::SelectedDeviceKey::VALUE.blob()],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(selected, "legacy-device");
        }
        let _ = std::fs::remove_file(path);
    }
}

#[test]
fn newer_schema_is_rejected_without_resetting_the_database() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-newer-schema-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let connection = Connection::open(&path).unwrap();
    connection
        .pragma_update(None, "user_version", 99_i64)
        .unwrap();
    drop(connection);

    assert!(matches!(
        RideDatabase::open(&path),
        Err(StorageError::UnsupportedSchemaVersion(99))
    ));
    let connection = Connection::open(&path).unwrap();
    let version: i64 = connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(version, 99);
    let _ = std::fs::remove_file(path);
}

#[test]
#[allow(clippy::type_complexity)]
fn bms_voltage_samples_are_durable_without_a_ride_and_duplicate_batches_are_idempotent() {
    type BmsSampleRow = (String, u64, u64, u16, Option<u16>, Option<u16>, i32);
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-bms-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let samples = [
        BmsVoltageSampleRecord::new("wheel-a", "session-a", 1, 1_000, 2_000, 45, 4_193)
            .unwrap()
            .with_pack_identity(Some(1), Some(15)),
        BmsVoltageSampleRecord::new("wheel-a", "session-a", 2, 1_000, 2_000, 46, 4_192)
            .unwrap()
            .with_pack_identity(Some(1), Some(16)),
    ];

    database.record_bms_voltage_samples(&samples).unwrap();
    database.record_bms_voltage_samples(&samples).unwrap();
    database.shutdown().unwrap();

    let connection = Connection::open(&path).unwrap();
    let rows: Vec<BmsSampleRow> = connection
        .prepare(
            "SELECT device_identity, monotonic_ms, wall_clock_ms, observation_index,
                    pack_index, pack_observation_index, millivolts
             FROM bms_voltage_samples
             ORDER BY observation_index",
        )
        .unwrap()
        .query_map([], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
                row.get(6)?,
            ))
        })
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        rows,
        vec![
            (
                "wheel-a".to_owned(),
                1_000,
                2_000,
                45,
                Some(1),
                Some(15),
                4_193
            ),
            (
                "wheel-a".to_owned(),
                1_000,
                2_000,
                46,
                Some(1),
                Some(16),
                4_192
            ),
        ]
    );
    drop(connection);
    let _ = std::fs::remove_file(path);
}

#[test]
fn queued_bms_samples_do_not_wait_for_a_busy_sqlite_worker() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-queued-bms-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let ride = database.create_ride(RideSource::Live, 1_000).unwrap();
    database.transition(ride, RideEvent::Start).unwrap();

    let (entered_sender, entered_receiver) = std::sync::mpsc::sync_channel(0);
    let (release_sender, release_receiver) = std::sync::mpsc::sync_channel(0);
    let location = LocationSample::new(
        Coordinate::from_degrees(40.0, -105.0).unwrap(),
        1_001,
        1_700_000_000_001,
        None,
        LocationSource::Live,
    );
    let _pending_location = database
        .enqueue_location_with_worker_gate_for_test(
            ride,
            location,
            RideMapSegmentId::new(0),
            RouteTelemetryState::GpsOnly,
            entered_sender,
            release_receiver,
        )
        .unwrap();
    entered_receiver
        .recv_timeout(Duration::from_secs(1))
        .expect("location write reaches the deliberate worker gate");

    let samples = vec![
        BmsVoltageSampleRecord::new("wheel-a", "session-a", 1, 1_000, 2_000, 45, 4_193).unwrap(),
    ];
    let mut pending = database
        .queue_bms_voltage_samples(samples)
        .expect("submission returns without waiting for SQLite");
    assert!(pending.try_result().is_none());

    release_sender.send(()).unwrap();
    pending.wait_result().unwrap();
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn queued_live_ride_start_does_not_wait_for_a_busy_sqlite_worker() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-queued-live-start-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let ride = database
        .create_started_live_ride(1_000, 100, Some("wheel-a"))
        .unwrap();

    let (entered_sender, entered_receiver) = std::sync::mpsc::sync_channel(0);
    let (release_sender, release_receiver) = std::sync::mpsc::sync_channel(0);
    let location = LocationSample::new(
        Coordinate::from_degrees(40.0, -105.0).unwrap(),
        1_001,
        1_700_000_000_001,
        None,
        LocationSource::Live,
    );
    let _pending_location = database
        .enqueue_location_with_worker_gate_for_test(
            ride,
            location,
            RideMapSegmentId::new(0),
            RouteTelemetryState::GpsOnly,
            entered_sender,
            release_receiver,
        )
        .unwrap();
    entered_receiver
        .recv_timeout(Duration::from_secs(1))
        .expect("location write reaches the deliberate worker gate");

    let mut pending = database
        .queue_create_started_live_ride(2_000, 200, Some("wheel-a"))
        .expect("ride creation returns without waiting for SQLite");
    assert!(pending.try_result().is_none());

    release_sender.send(()).unwrap();
    let created = pending
        .wait_result()
        .expect("queued ride creation succeeds after the worker resumes");
    assert_ne!(created, ride);
    assert_eq!(
        database.find_ride(created).unwrap().unwrap().state(),
        RideLifecycleState::Active
    );
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn ride_checkpoint_waits_for_preceding_location_writes() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-ride-checkpoint-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let ride = database
        .create_started_live_ride(1_000, 100, Some("wheel-a"))
        .unwrap();

    let (entered_sender, entered_receiver) = std::sync::mpsc::sync_channel(0);
    let (release_sender, release_receiver) = std::sync::mpsc::sync_channel(0);
    let location = LocationSample::new(
        Coordinate::from_degrees(40.0, -105.0).unwrap(),
        1_001,
        1_700_000_000_001,
        None,
        LocationSource::Live,
    );
    let pending_location = database
        .enqueue_location_with_worker_gate_for_test(
            ride,
            location,
            RideMapSegmentId::new(0),
            RouteTelemetryState::GpsOnly,
            entered_sender,
            release_receiver,
        )
        .unwrap();
    entered_receiver
        .recv_timeout(Duration::from_secs(1))
        .expect("location write reaches the deliberate worker gate");

    let mut checkpoint = database.queue_ride_checkpoint().unwrap();
    assert!(checkpoint.try_result().is_none());

    release_sender.send(()).unwrap();
    checkpoint.wait_result().unwrap();
    assert_eq!(
        pending_location.wait_result().unwrap().unwrap().admission(),
        LocationAdmission::Accepted
    );
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn blocking_ride_checkpoint_waits_for_capacity_in_a_full_worker_queue() {
    let _guard = test_guard();
    let (database, path) = music_test_database("full-checkpoint");
    let ride = database.create_started_live_ride(1_000, 100, None).unwrap();
    let (entered_sender, entered_receiver) = std::sync::mpsc::sync_channel(0);
    let (release_sender, release_receiver) = std::sync::mpsc::sync_channel(0);
    let pending = database
        .enqueue_location_with_worker_gate_for_test(
            ride,
            LocationSample::new(
                Coordinate::from_degrees(40.0, -105.0).unwrap(),
                1_001,
                1_700_000_000_001,
                None,
                LocationSource::Live,
            ),
            RideMapSegmentId::new(0),
            RouteTelemetryState::GpsOnly,
            entered_sender,
            release_receiver,
        )
        .unwrap();
    entered_receiver
        .recv_timeout(Duration::from_secs(1))
        .unwrap();
    let mut queued = Vec::new();
    loop {
        match database.queue_ride_checkpoint() {
            Ok(checkpoint) => queued.push(checkpoint),
            Err(StorageError::QueueFull) => break,
            Err(error) => panic!("unexpected checkpoint error: {error}"),
        }
    }
    let checkpoint_database = database.clone();
    let (completed_sender, completed_receiver) = std::sync::mpsc::sync_channel(1);
    let checkpoint = std::thread::spawn(move || {
        completed_sender
            .send(checkpoint_database.wait_for_ride_checkpoint())
            .unwrap();
    });
    let early = completed_receiver.recv_timeout(Duration::from_millis(50));
    release_sender.send(()).unwrap();
    let result = match early {
        Ok(result) => result,
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => completed_receiver
            .recv_timeout(Duration::from_secs(2))
            .unwrap(),
        Err(error) => panic!("checkpoint worker disconnected: {error}"),
    };
    checkpoint.join().unwrap();
    pending.wait_result().unwrap().unwrap();
    for checkpoint in queued {
        checkpoint.wait_result().unwrap();
    }
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
    assert!(
        result.is_ok(),
        "checkpoint must wait instead of rejecting capacity: {result:?}"
    );
}

#[test]
fn background_location_submission_waits_for_capacity_without_losing_the_point() {
    let _guard = test_guard();
    let (database, path) = music_test_database("full-location-queue");
    let ride = database.create_started_live_ride(1_000, 100, None).unwrap();
    let sample = |at| {
        LocationSample::new(
            Coordinate::from_degrees(40.0, -105.0).unwrap(),
            at,
            1_700_000_000_000 + at,
            None,
            LocationSource::Live,
        )
    };
    let (entered_sender, entered_receiver) = std::sync::mpsc::sync_channel(0);
    let (release_sender, release_receiver) = std::sync::mpsc::sync_channel(0);
    let first = database
        .enqueue_location_with_worker_gate_for_test(
            ride,
            sample(1_001),
            RideMapSegmentId::new(0),
            RouteTelemetryState::GpsOnly,
            entered_sender,
            release_receiver,
        )
        .unwrap();
    entered_receiver
        .recv_timeout(Duration::from_secs(1))
        .unwrap();
    let mut queued = Vec::new();
    loop {
        match database.queue_ride_checkpoint() {
            Ok(checkpoint) => queued.push(checkpoint),
            Err(StorageError::QueueFull) => break,
            Err(error) => panic!("unexpected checkpoint error: {error}"),
        }
    }
    let nonblocking = database.queue_location(
        ride,
        sample(2_001),
        RideMapSegmentId::new(0),
        RideSegmentStartReason::Initial,
        RouteTelemetryState::GpsOnly,
    );
    let recorder_database = database.clone();
    let (completed_sender, completed_receiver) = std::sync::mpsc::sync_channel(1);
    let recorder = std::thread::spawn(move || {
        completed_sender
            .send(recorder_database.queue_location_waiting_for_capacity(
                ride,
                sample(2_001),
                RideMapSegmentId::new(0),
                RideSegmentStartReason::Initial,
                RouteTelemetryState::GpsOnly,
            ))
            .unwrap();
    });
    let early = completed_receiver.recv_timeout(Duration::from_millis(50));
    let waited = early.is_err();
    release_sender.send(()).unwrap();
    let result = match early {
        Ok(result) => result,
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => completed_receiver
            .recv_timeout(Duration::from_secs(2))
            .unwrap(),
        Err(error) => panic!("location submission disconnected: {error}"),
    };
    recorder.join().unwrap();
    first.wait_result().unwrap().unwrap();
    for checkpoint in queued {
        checkpoint.wait_result().unwrap();
    }
    assert!(matches!(nonblocking, Err(StorageError::QueueFull)));
    let pending = result.expect("background location must wait for capacity, not reject the point");
    assert!(waited, "submission must wait while the queue is full");
    assert_eq!(
        pending.wait_result().unwrap().unwrap().admission(),
        LocationAdmission::Accepted
    );
    database.wait_for_ride_checkpoint().unwrap();
    assert_eq!(database.summary(ride).unwrap().point_count().as_u64(), 2);
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn lifecycle_transition_succeeds_behind_sixty_four_pending_locations_on_gated_worker() {
    let _guard = test_guard();
    let (database, path) = music_test_database("transition-behind-64-locations");
    let ride = database.create_started_live_ride(1_000, 100, None).unwrap();
    let sample = |index: u64| {
        let monotonic_ms = 1_001 + index * 1_000;
        let lat = 40.0 + f64::from(u32::try_from(index).unwrap()) * 0.000_01;
        LocationSample::new(
            Coordinate::from_degrees(lat, -105.0).unwrap(),
            monotonic_ms,
            1_700_000_000_000 + monotonic_ms,
            None,
            LocationSource::Live,
        )
    };
    let (entered_sender, entered_receiver) = std::sync::mpsc::sync_channel(0);
    let (release_sender, release_receiver) = std::sync::mpsc::sync_channel(0);
    let gate = database
        .enqueue_location_with_worker_gate_for_test(
            ride,
            sample(0),
            RideMapSegmentId::new(0),
            RouteTelemetryState::GpsOnly,
            entered_sender,
            release_receiver,
        )
        .unwrap();
    entered_receiver
        .recv_timeout(Duration::from_secs(1))
        .unwrap();
    let mut locations = Vec::with_capacity(64);
    for index in 1..=64_u64 {
        locations.push(
            database
                .queue_location(
                    ride,
                    sample(index),
                    RideMapSegmentId::new(0),
                    RideSegmentStartReason::Initial,
                    RouteTelemetryState::GpsOnly,
                )
                .unwrap(),
        );
    }
    let stop = database
        .queue_transition_at(ride, RideEvent::Stop, 66_000)
        .expect("stop transition must retain headroom behind 64 queued locations");
    release_sender.send(()).unwrap();
    gate.wait_result().unwrap().unwrap();
    for pending in locations {
        pending.wait_result().unwrap().unwrap();
    }
    assert_eq!(stop.wait_result().unwrap(), RideLifecycleState::Stopped);
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn queued_ride_restore_snapshot_does_not_wait_for_a_busy_sqlite_worker() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-queued-ride-restore-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    database
        .remember_last_connected_device("wheel-a", 1_000)
        .unwrap();
    let ride = database
        .create_started_live_ride(1_000, 100, Some("wheel-a"))
        .unwrap();
    let location = LocationSample::new(
        Coordinate::from_degrees(40.0, -105.0).unwrap(),
        1_001,
        1_700_000_000_001,
        None,
        LocationSource::Live,
    );
    database.append_location(ride, location).unwrap();

    let (entered_sender, entered_receiver) = std::sync::mpsc::sync_channel(0);
    let (release_sender, release_receiver) = std::sync::mpsc::sync_channel(0);
    let _pending_location = database
        .enqueue_location_with_worker_gate_for_test(
            ride,
            LocationSample::new(
                Coordinate::from_degrees(40.00001, -105.0).unwrap(),
                1_002,
                1_700_000_000_002,
                None,
                LocationSource::Live,
            ),
            RideMapSegmentId::new(0),
            RouteTelemetryState::GpsOnly,
            entered_sender,
            release_receiver,
        )
        .unwrap();
    entered_receiver
        .recv_timeout(Duration::from_secs(1))
        .expect("location write reaches the deliberate worker gate");

    let mut pending = database
        .queue_restore_snapshot()
        .expect("restore snapshot returns without waiting for SQLite");
    assert!(pending.try_result().is_none());

    release_sender.send(()).unwrap();
    let snapshot = pending
        .wait_result()
        .expect("restore snapshot completes after the worker resumes");
    assert_eq!(snapshot.last_connected_device(), Some("wheel-a"));
    assert_eq!(snapshot.ride().map(RideRecord::id), Some(ride));
    assert_eq!(snapshot.route_points().len(), 1);
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn verified_connection_admission_is_compound_and_does_not_wait_for_sqlite() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-verified-connection-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let ride = database
        .create_started_live_ride(1_000, 100, Some("wheel-a"))
        .unwrap();
    database
        .remember_selected_device("wheel-a", None, 1_000)
        .unwrap();

    let (entered_sender, entered_receiver) = std::sync::mpsc::sync_channel(0);
    let (release_sender, release_receiver) = std::sync::mpsc::sync_channel(0);
    let location = LocationSample::new(
        Coordinate::from_degrees(40.0, -105.0).unwrap(),
        1_001,
        1_700_000_000_001,
        None,
        LocationSource::Live,
    );
    let _pending_location = database
        .enqueue_location_with_worker_gate_for_test(
            ride,
            location,
            RideMapSegmentId::new(0),
            RouteTelemetryState::GpsOnly,
            entered_sender,
            release_receiver,
        )
        .unwrap();
    entered_receiver
        .recv_timeout(Duration::from_secs(1))
        .expect("location write reaches the deliberate worker gate");

    let mut pending = database
        .queue_verified_connection_admission(
            "wheel-a",
            2_000,
            vec![
                VerifiedConnectionLifecycleMutation::Transition {
                    ride_id: ride,
                    event: RideEvent::Stop,
                    occurred_at_ms: 2_000,
                    monotonic_at_ms: Some(200),
                },
                VerifiedConnectionLifecycleMutation::Transition {
                    ride_id: ride,
                    event: RideEvent::Save,
                    occurred_at_ms: 2_001,
                    monotonic_at_ms: Some(201),
                },
            ],
            Some(VerifiedConnectionRideMetadata {
                target: VerifiedConnectionRideTarget::Existing(ride),
                candidate_vehicle: Some("wheel-a".to_owned()),
                associated_vehicle: Some("wheel-a".to_owned()),
                associated_at_ms: Some(200),
                last_telemetry_at_ms: None,
                moving_time_source_boundary_at_ms: None,
            }),
            None,
        )
        .expect("verified connection command enters the existing bounded worker");
    assert!(pending.try_result().is_none());

    release_sender.send(()).unwrap();
    let outcome = pending.wait_result().unwrap();
    assert!(outcome.selected_device_matches);
    assert_eq!(outcome.created_ride_id, None);
    assert_eq!(
        database.last_connected_device().unwrap().as_deref(),
        Some("wheel-a")
    );
    let saved = database.find_ride(ride).unwrap().unwrap();
    assert_eq!(saved.state(), RideLifecycleState::Saved);
    assert_eq!(saved.associated_vehicle(), Some("wheel-a"));
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn verified_connection_admission_rolls_back_lifecycle_and_history_together() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-verified-connection-rollback-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    database
        .remember_selected_device("wheel-a", None, 1_000)
        .unwrap();
    let ride = database
        .create_started_live_ride(1_000, 100, Some("wheel-a"))
        .unwrap();

    let pending = database
        .queue_verified_connection_admission(
            "wheel-a",
            2_000,
            vec![VerifiedConnectionLifecycleMutation::Transition {
                ride_id: ride,
                event: RideEvent::Stop,
                occurred_at_ms: 2_000,
                monotonic_at_ms: Some(200),
            }],
            Some(VerifiedConnectionRideMetadata {
                target: VerifiedConnectionRideTarget::Existing(RideId::new()),
                candidate_vehicle: Some("wheel-a".to_owned()),
                associated_vehicle: Some("wheel-a".to_owned()),
                associated_at_ms: Some(200),
                last_telemetry_at_ms: None,
                moving_time_source_boundary_at_ms: None,
            }),
            None,
        )
        .unwrap();

    assert!(matches!(pending.wait_result(), Err(StorageError::NotFound)));
    assert_eq!(
        database.find_ride(ride).unwrap().unwrap().state(),
        RideLifecycleState::Active
    );
    assert_eq!(database.last_connected_device().unwrap(), None);
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn verified_connection_music_default_failure_rolls_back_new_ride_and_connection() {
    let _guard = test_guard();
    let (database, path) = music_test_database("verified-connection-music-rollback");
    database
        .remember_selected_device("wheel-a", None, 1_000)
        .unwrap();
    let connection = Connection::open(&path).unwrap();
    connection.execute_batch("CREATE TRIGGER reject_music_policy BEFORE INSERT ON ride_music_history BEGIN SELECT RAISE(ABORT, 'injected music policy failure'); END;").unwrap();
    let mutations = vec![VerifiedConnectionLifecycleMutation::StartLive {
        created_at_ms: 2_000,
        monotonic_created_at_ms: 200,
        candidate_vehicle: Some("wheel-a".to_owned()),
        music_history_policy: MusicHistoryPolicy::HumanReadable,
    }];
    let failed = database
        .queue_verified_connection_admission("wheel-a", 2_000, mutations.clone(), None, None)
        .unwrap()
        .wait_result();
    assert!(failed.is_err());
    assert_eq!(
        database
            .list_rides(None, QueryLimit::new(10).unwrap())
            .unwrap()
            .rides()
            .len(),
        0
    );
    assert_eq!(database.last_connected_device().unwrap(), None);

    connection
        .execute_batch("DROP TRIGGER reject_music_policy;")
        .unwrap();
    let admitted = database
        .queue_verified_connection_admission("wheel-a", 2_000, mutations, None, None)
        .unwrap()
        .wait_result()
        .unwrap();
    let ride_id = admitted.created_ride_id.unwrap();
    assert_eq!(
        database.music_history_policy(ride_id).unwrap(),
        MusicHistoryPolicy::HumanReadable
    );
    assert_eq!(
        database.last_connected_device().unwrap().as_deref(),
        Some("wheel-a")
    );
    close_music_test_database(database, path);
}

#[test]
fn unselected_verified_connection_skips_automatic_lifecycle_mutations() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-unselected-connection-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    database
        .remember_selected_device("wheel-a", None, 1_000)
        .unwrap();

    let outcome = database
        .queue_verified_connection_admission(
            "wheel-b",
            2_000,
            vec![VerifiedConnectionLifecycleMutation::StartLive {
                created_at_ms: 2_000,
                monotonic_created_at_ms: 200,
                candidate_vehicle: Some("wheel-b".to_owned()),
                music_history_policy: MusicHistoryPolicy::HumanReadable,
            }],
            None,
            None,
        )
        .unwrap()
        .wait_result()
        .unwrap();

    assert!(!outcome.selected_device_matches);
    assert_eq!(outcome.created_ride_id, None);
    assert_eq!(
        database
            .list_rides(None, QueryLimit::new(10).unwrap())
            .unwrap()
            .rides(),
        []
    );
    assert_eq!(
        database.last_connected_device().unwrap().as_deref(),
        Some("wheel-b")
    );
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn unselected_verified_connection_uses_its_metadata_branch_without_starting_a_ride() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-unselected-metadata-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    database
        .remember_selected_device("wheel-a", None, 1_000)
        .unwrap();
    let existing_ride = database
        .create_started_live_ride(1_000, 100, Some("wheel-a"))
        .unwrap();

    let outcome = database
        .queue_verified_connection_admission(
            "wheel-b",
            2_000,
            vec![VerifiedConnectionLifecycleMutation::StartLive {
                created_at_ms: 2_000,
                monotonic_created_at_ms: 200,
                candidate_vehicle: Some("wheel-b".to_owned()),
                music_history_policy: MusicHistoryPolicy::HumanReadable,
            }],
            Some(VerifiedConnectionRideMetadata {
                target: VerifiedConnectionRideTarget::Created,
                candidate_vehicle: Some("wheel-b".to_owned()),
                associated_vehicle: Some("wheel-b".to_owned()),
                associated_at_ms: Some(200),
                last_telemetry_at_ms: None,
                moving_time_source_boundary_at_ms: None,
            }),
            Some(VerifiedConnectionRideMetadata {
                target: VerifiedConnectionRideTarget::Existing(existing_ride),
                candidate_vehicle: Some("wheel-b".to_owned()),
                associated_vehicle: Some("wheel-b".to_owned()),
                associated_at_ms: Some(200),
                last_telemetry_at_ms: None,
                moving_time_source_boundary_at_ms: None,
            }),
        )
        .unwrap()
        .wait_result()
        .unwrap();

    assert!(!outcome.selected_device_matches);
    assert_eq!(outcome.created_ride_id, None);
    let existing = database.find_ride(existing_ride).unwrap().unwrap();
    assert_eq!(existing.state(), RideLifecycleState::Active);
    assert_eq!(existing.associated_vehicle(), Some("wheel-b"));
    assert_eq!(
        database
            .list_rides(None, QueryLimit::new(10).unwrap())
            .unwrap()
            .rides()
            .len(),
        1
    );
}

#[test]
fn bms_voltage_constructor_requires_distinct_event_identities_for_successive_samples() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-bms-events-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let samples = [
        BmsVoltageSampleRecord::new("wheel-a", "session-a", 1, 1_000, 2_000, 45, 4_177).unwrap(),
        BmsVoltageSampleRecord::new("wheel-a", "session-a", 2, 1_000, 2_000, 45, 4_209).unwrap(),
        BmsVoltageSampleRecord::new("wheel-a", "session-a", 3, 1_001, 2_001, 45, 4_209).unwrap(),
    ];
    database.record_bms_voltage_samples(&samples).unwrap();
    database.record_bms_voltage_samples(&samples).unwrap();
    database.shutdown().unwrap();

    let connection = Connection::open(&path).unwrap();
    let events: Vec<(u64, u64, i32)> = connection
        .prepare(
            "SELECT event_sequence, monotonic_ms, millivolts FROM bms_voltage_samples
             ORDER BY event_sequence",
        )
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        events,
        vec![(1, 1_000, 4_177), (2, 1_000, 4_209), (3, 1_001, 4_209)]
    );
    drop(connection);
    let _ = std::fs::remove_file(path);
}

#[test]
fn version_20_database_adds_device_scoped_bms_history_without_resetting_existing_data() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-bms-migration-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let connection = Connection::open(&path).unwrap();
    crate::storage::create_current_schema(&connection).unwrap();
    remove_current_bms_storage(&connection);
    connection
        .execute_batch(
            "DROP TABLE last_connected_device;
             DROP TABLE phone_alarm_preferences;
             PRAGMA application_id = 1129665615;
             DROP TABLE IF EXISTS ride_recording_preferences; PRAGMA user_version = 20;",
        )
        .unwrap();
    drop(connection);

    let database = RideDatabase::open(&path).unwrap();
    database.shutdown().unwrap();

    let connection = Connection::open(&path).unwrap();
    let version: i64 = connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(version, crate::storage::CURRENT_SCHEMA_VERSION);
    let object_type: String = connection
        .query_row(
            "SELECT type FROM sqlite_schema WHERE name = 'bms_voltage_samples'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(object_type, "view");
    for table in ["bms_devices", "bms_sessions", "bms_cell_samples"] {
        assert!(
            connection
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type = 'table' AND name = ?1)",
                    [table],
                    |row| row.get::<_, bool>(0),
                )
                .unwrap(),
            "normalized BMS storage table {table} exists"
        );
    }
    drop(connection);
    let _ = std::fs::remove_file(path);
}

#[test]
fn version_21_bms_history_preserves_existing_samples_with_legacy_event_identities() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-bms-v21-migration-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let connection = Connection::open(&path).unwrap();
    crate::storage::create_current_schema(&connection).unwrap();
    remove_current_bms_storage(&connection);
    connection
        .execute_batch(
            "DROP TABLE last_connected_device;
             CREATE TABLE bms_voltage_samples (
                 device_identity TEXT NOT NULL,
                 monotonic_ms INTEGER NOT NULL,
                 wall_clock_ms INTEGER NOT NULL,
                 observation_index INTEGER NOT NULL,
                 pack_index INTEGER,
                 pack_observation_index INTEGER,
                 millivolts INTEGER NOT NULL,
                 PRIMARY KEY (device_identity, monotonic_ms, wall_clock_ms, observation_index)
             );
             INSERT INTO bms_voltage_samples
                 (device_identity, monotonic_ms, wall_clock_ms, observation_index,
                  pack_index, pack_observation_index, millivolts)
             VALUES ('wheel-a', 1000, 2000, 45, 1, 15, 4193);
             PRAGMA application_id = 1129665615;
             DROP TABLE IF EXISTS ride_recording_preferences; PRAGMA user_version = 21;",
        )
        .unwrap();
    drop(connection);

    let database = RideDatabase::open(&path).unwrap();
    database.shutdown().unwrap();

    let connection = Connection::open(&path).unwrap();
    assert!(
        connection
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_schema
                 WHERE type = 'table' AND name = 'last_connected_device')",
                [],
                |row| row.get::<_, bool>(0),
            )
            .unwrap()
    );
    let sample: (String, u64, u64, u16, Option<u16>, Option<u16>, i32) = connection
        .query_row(
            "SELECT session_identifier, event_sequence, monotonic_ms, observation_index,
                    pack_index, pack_observation_index, millivolts
             FROM bms_voltage_samples",
            [],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                    row.get(6)?,
                ))
            },
        )
        .unwrap();
    assert_eq!(
        sample,
        ("legacy".to_owned(), 1, 1_000, 45, Some(1), Some(15), 4_193)
    );
    drop(connection);
    let _ = std::fs::remove_file(path);
}

#[test]
fn version_20_database_with_v21_bms_shape_runs_the_remaining_migrations() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-bms-v20-shortcut-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let connection = Connection::open(&path).unwrap();
    crate::storage::create_current_schema(&connection).unwrap();
    remove_current_bms_storage(&connection);
    connection
        .execute_batch(
            "DROP TABLE last_connected_device;
             CREATE TABLE bms_voltage_samples (
                 device_identity TEXT NOT NULL,
                 session_identifier TEXT NOT NULL,
                 event_sequence INTEGER NOT NULL,
                 monotonic_ms INTEGER NOT NULL,
                 wall_clock_ms INTEGER NOT NULL,
                 observation_index INTEGER NOT NULL,
                 pack_index INTEGER,
                 pack_observation_index INTEGER,
                 millivolts INTEGER NOT NULL,
                 PRIMARY KEY (device_identity, session_identifier, event_sequence, observation_index)
             );
             PRAGMA application_id = 1129665615;
             DROP TABLE IF EXISTS ride_recording_preferences; PRAGMA user_version = 20;",
        )
        .unwrap();
    drop(connection);

    let database = RideDatabase::open(&path).unwrap();
    database.shutdown().unwrap();

    let connection = Connection::open(&path).unwrap();
    assert_eq!(
        connection
            .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
            .unwrap(),
        crate::storage::CURRENT_SCHEMA_VERSION
    );
    assert!(
        connection
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_schema
                 WHERE type = 'table' AND name = 'last_connected_device')",
                [],
                |row| row.get::<_, bool>(0),
            )
            .unwrap()
    );
    drop(connection);

    let reopened = RideDatabase::open(&path).unwrap();
    reopened.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn database_indexes_trails_and_map_points_with_rtree() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-spatial-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    if !database.capabilities().unwrap().has_rtree() {
        database.shutdown().unwrap();
        let _ = std::fs::remove_file(path);
        return;
    }
    let trail = database.create_trail("Front Range").unwrap();
    let start = Coordinate::from_degrees(40.0, -105.0).unwrap();
    let end = Coordinate::from_degrees(40.001, -105.001).unwrap();
    database.append_trail_segment(trail, 0, start, end).unwrap();
    let bounds = GeoBounds::new(39.9, 40.1, -105.1, -104.9).unwrap();
    let segments = database
        .trail_segments_in_bounds(bounds, None, QueryLimit::new(1).unwrap())
        .unwrap();
    assert_eq!(segments.segments().len(), 1);
    let point = database.create_map_point("Charge", start).unwrap();
    let points = database
        .map_points_in_bounds(bounds, None, QueryLimit::new(1).unwrap())
        .unwrap();
    assert_eq!(points.points().len(), 1);
    assert_eq!(points.points()[0].id, point);
    database.rebuild_spatial_indexes().unwrap();
    assert_eq!(
        database
            .map_points_in_bounds(bounds, None, QueryLimit::new(1).unwrap())
            .unwrap()
            .points(),
        points.points()
    );
    let backup_path = std::env::temp_dir().join(format!(
        "libcutout-persistence-backup-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    database.backup_to(&backup_path).unwrap();
    assert!(backup_path.is_file());
    let ride = database.create_ride(RideSource::Live, 1).unwrap();
    let export_path = std::env::temp_dir().join(format!(
        "libcutout-persistence-export-{}.json",
        uuid::Uuid::new_v4()
    ));
    database.export_ride_json(ride, &export_path).unwrap();
    assert!(
        std::fs::read_to_string(&export_path)
            .unwrap()
            .contains("schema_version")
    );
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
    let _ = std::fs::remove_file(backup_path);
    let _ = std::fs::remove_file(export_path);
}

#[test]
fn spatial_queries_validate_page_and_cross_the_antimeridian() {
    let _guard = test_guard();
    assert!(matches!(
        GeoBounds::new(f64::NAN, 1.0, 2.0, 3.0),
        Err(StorageError::InvalidGeographicBounds)
    ));
    assert!(matches!(
        GeoBounds::new(2.0, 1.0, 2.0, 3.0),
        Err(StorageError::InvalidGeographicBounds)
    ));

    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-antimeridian-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    if !database.capabilities().unwrap().has_rtree() {
        database.shutdown().unwrap();
        let _ = std::fs::remove_file(path);
        return;
    }
    for (name, longitude) in [("west", -179.5), ("east", 179.5), ("outside", 0.0)] {
        database
            .create_map_point(name, Coordinate::from_degrees(0.0, longitude).unwrap())
            .unwrap();
    }
    let bounds = GeoBounds::new(-1.0, 1.0, 179.0, -179.0).unwrap();
    let first = database
        .map_points_in_bounds(bounds, None, QueryLimit::new(1).unwrap())
        .unwrap();
    assert_eq!(first.points().len(), 1);
    assert!(first.next_cursor().is_some());
    let second = database
        .map_points_in_bounds(bounds, first.next_cursor(), QueryLimit::new(1).unwrap())
        .unwrap();
    assert_eq!(second.points().len(), 1);
    assert!(second.next_cursor().is_none());
    let mut names = [
        first.points()[0].name.as_str(),
        second.points()[0].name.as_str(),
    ];
    names.sort_unstable();
    assert_eq!(names, ["east", "west"]);
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn database_rejects_an_unrelated_current_version_schema() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-unrelated-schema-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let connection = Connection::open(&path).unwrap();
    connection
        .execute_batch("CREATE TABLE unrelated (id INTEGER); PRAGMA user_version = 3;")
        .unwrap();
    drop(connection);

    assert!(matches!(
        RideDatabase::open(&path),
        Err(StorageError::InvalidDatabaseIdentity)
    ));
    let _ = std::fs::remove_file(path);
}

#[test]
fn current_schema_uses_uuid_singleton_keys_and_keeps_device_names_non_unique() {
    let _guard = test_guard();
    let connection = Connection::open_in_memory().unwrap();
    crate::storage::create_current_schema(&connection).unwrap();

    for table in ["selected_device", "ride_session_marker"] {
        let columns: Vec<(String, String)> = connection
            .prepare(&format!("PRAGMA table_info({table})"))
            .unwrap()
            .query_map([], |row| Ok((row.get(1)?, row.get(2)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(columns[0].0, "singleton_key");
        assert_eq!(columns[0].1, "BLOB");
        assert!(!columns.iter().any(|(name, _)| name == "id"));
    }

    let device_columns: Vec<(String, String)> = connection
        .prepare("PRAGMA table_info(devices)")
        .unwrap()
        .query_map([], |row| Ok((row.get(1)?, row.get(2)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        device_columns[0],
        ("platform_identifier".to_owned(), "TEXT".to_owned())
    );
    assert_eq!(
        device_columns[1],
        ("display_name".to_owned(), "TEXT".to_owned())
    );

    connection
        .execute(
            "INSERT INTO devices (platform_identifier, display_name, updated_at_ms)
             VALUES ('corebluetooth-a', 'NF2557', 1), ('corebluetooth-b', 'NF2557', 2)",
            [],
        )
        .unwrap();
    let count: u64 = connection
        .query_row(
            "SELECT COUNT(*) FROM devices WHERE display_name = 'NF2557'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(count, 2);
    assert!(
        connection
            .execute(
                "INSERT INTO devices (platform_identifier, display_name, updated_at_ms)
             VALUES ('corebluetooth-a', 'Renamed NF2557', 3)",
                [],
            )
            .is_err()
    );
}

#[test]
fn spatial_domain_ids_are_uuid_backed_and_rtree_keys_are_internal() {
    let _guard = test_guard();
    let connection = Connection::open_in_memory().unwrap();
    crate::storage::create_current_schema(&connection).unwrap();

    let map_point_columns: Vec<(String, String, i64, i64)> = connection
        .prepare("PRAGMA table_info(map_points)")
        .unwrap()
        .query_map([], |row| {
            Ok((row.get(1)?, row.get(2)?, row.get(3)?, row.get(5)?))
        })
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(map_point_columns[0], ("id".into(), "BLOB".into(), 1, 1));
    assert_eq!(map_point_columns[1].0, "name");

    let trail_segment_columns: Vec<(String, String, i64, i64)> = connection
        .prepare("PRAGMA table_info(trail_segments)")
        .unwrap()
        .query_map([], |row| {
            Ok((row.get(1)?, row.get(2)?, row.get(3)?, row.get(5)?))
        })
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert!(
        !trail_segment_columns
            .iter()
            .any(|(name, _, _, _)| name == "id")
    );
    assert_eq!(
        trail_segment_columns
            .iter()
            .find(|(name, _, _, _)| name == "trail_id")
            .map(|(_, _, _, pk)| *pk),
        Some(1)
    );
    assert_eq!(
        trail_segment_columns
            .iter()
            .find(|(name, _, _, _)| name == "sequence")
            .map(|(_, _, _, pk)| *pk),
        Some(2)
    );

    for table in ["map_point_spatial_keys", "trail_segment_spatial_keys"] {
        let exists: bool = connection
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type = 'table' AND name = ?1)",
                [table],
                |row| row.get(0),
            )
            .unwrap();
        assert!(exists, "missing {table}");
    }
    let map_key_sql: String = connection
        .query_row(
            "SELECT sql FROM sqlite_schema WHERE name = 'map_point_spatial_keys'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert!(map_key_sql.contains("rtree_id"));
    assert!(!map_key_sql.contains(" id INTEGER PRIMARY KEY"));
}

#[test]
fn schema_v13_spatial_rows_migrate_without_integer_domain_ids() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-spatial-identity-migration-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let connection = Connection::open(&path).unwrap();
    crate::storage::create_current_schema(&connection).unwrap();
    remove_current_bms_storage(&connection);
    connection
        .execute_batch(
            "PRAGMA foreign_keys = OFF;
             DROP TABLE map_points_rtree;
             DROP TABLE map_point_spatial_keys;
             DROP TABLE map_points;
             DROP TABLE trail_segments_rtree;
             DROP TABLE trail_segment_spatial_keys;
             DROP TABLE trail_segments;
             CREATE TABLE trail_segments (
                 id INTEGER PRIMARY KEY,
                 trail_id TEXT NOT NULL REFERENCES trails(id) ON DELETE CASCADE,
                 sequence INTEGER NOT NULL,
                 start_lat_e7 INTEGER NOT NULL,
                 start_lon_e7 INTEGER NOT NULL,
                 end_lat_e7 INTEGER NOT NULL,
                 end_lon_e7 INTEGER NOT NULL,
                 UNIQUE (trail_id, sequence)
             );
             CREATE VIRTUAL TABLE trail_segments_rtree
                 USING rtree_i32(id, min_lat_e7, max_lat_e7, min_lon_e7, max_lon_e7);
             CREATE TABLE map_points (
                 id INTEGER PRIMARY KEY,
                 name TEXT NOT NULL,
                 latitude_e7 INTEGER NOT NULL,
                 longitude_e7 INTEGER NOT NULL
             );
             CREATE VIRTUAL TABLE map_points_rtree
                 USING rtree_i32(id, min_lat_e7, max_lat_e7, min_lon_e7, max_lon_e7);
             INSERT INTO trails (id, name)
             VALUES ('00000000-0000-0000-0000-000000000001', 'Legacy trail');
             INSERT INTO trail_segments
                 (id, trail_id, sequence, start_lat_e7, start_lon_e7, end_lat_e7, end_lon_e7)
             VALUES (7, '00000000-0000-0000-0000-000000000001', 0,
                     400000000, -1050000000, 400010000, -1050010000);
             INSERT INTO map_points (id, name, latitude_e7, longitude_e7)
             VALUES (11, 'Legacy point', 400000000, -1050000000);
             INSERT INTO trail_segments_rtree
                 VALUES (7, 400000000, 400010000, -1050010000, -1050000000);
             INSERT INTO map_points_rtree
                 VALUES (11, 400000000, 400000000, -1050000000, -1050000000);
             PRAGMA application_id = 1129665615;
             DROP TABLE pevcap_capture_chunks;
             DROP TABLE pevcap_captures;
             DROP TABLE phone_alarm_preferences;
             DROP TABLE IF EXISTS ride_recording_preferences; PRAGMA user_version = 13;",
        )
        .unwrap();
    drop(connection);

    let database = RideDatabase::open(&path).unwrap();
    let bounds = GeoBounds::new(39.9, 40.1, -105.1, -104.9).unwrap();
    assert_eq!(
        database
            .trail_segments_in_bounds(bounds, None, QueryLimit::new(10).unwrap())
            .unwrap()
            .segments()
            .len(),
        1
    );
    let points = database
        .map_points_in_bounds(bounds, None, QueryLimit::new(10).unwrap())
        .unwrap();
    assert_eq!(points.points().len(), 1);
    assert_eq!(points.points()[0].name, "Legacy point");
    assert_ne!(points.points()[0].id.uuid(), uuid::Uuid::nil());
    database.shutdown().unwrap();

    let connection = Connection::open(&path).unwrap();
    let version: i64 = connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(version, crate::storage::CURRENT_SCHEMA_VERSION);
    let rtree_id: i64 = connection
        .query_row(
            "SELECT rtree_id FROM trail_segment_spatial_keys",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(rtree_id, 7);
    let point_id_type: String = connection
        .query_row(
            "SELECT type FROM pragma_table_info('map_points') WHERE name = 'id'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(point_id_type, "BLOB");
    drop(connection);
    let _ = std::fs::remove_file(path);
}

#[test]
fn schema_v12_singleton_rows_migrate_to_uuid_keys_without_data_loss() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-singleton-key-migration-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let connection = Connection::open(&path).unwrap();
    crate::storage::create_current_schema(&connection).unwrap();
    remove_current_bms_storage(&connection);
    connection
        .execute_batch(
            "DROP TABLE selected_device;
             DROP TABLE ride_session_marker;
             CREATE TABLE selected_device (
                 id INTEGER PRIMARY KEY CHECK (id = 1),
                 platform_identifier TEXT NOT NULL,
                 updated_at_ms INTEGER NOT NULL
             );
             CREATE TABLE ride_session_marker (
                 id INTEGER PRIMARY KEY CHECK (id = 1),
                 marker BLOB NOT NULL
             );
             INSERT INTO selected_device (id, platform_identifier, updated_at_ms)
             VALUES (1, 'corebluetooth-a', 42);
             INSERT INTO ride_session_marker (id, marker) VALUES (1, X'010203');
             PRAGMA application_id = 1129665615;
             DROP TABLE pevcap_capture_chunks;
             DROP TABLE pevcap_captures;
             DROP TABLE phone_alarm_preferences;
             DROP TABLE IF EXISTS ride_recording_preferences; PRAGMA user_version = 12;",
        )
        .unwrap();
    drop(connection);

    let database = RideDatabase::open(&path).unwrap();
    assert_eq!(
        database.selected_device().unwrap().as_deref(),
        Some("corebluetooth-a")
    );
    assert_eq!(database.ride_session_marker().unwrap(), Some(vec![1, 2, 3]));
    database.shutdown().unwrap();

    let connection = Connection::open(&path).unwrap();
    let version: i64 = connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(version, crate::storage::CURRENT_SCHEMA_VERSION);
    let selected_key_length: u64 = connection
        .query_row(
            "SELECT length(singleton_key) FROM selected_device",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(selected_key_length, 16);
    assert!(
        !connection
            .prepare("PRAGMA table_info(selected_device)")
            .unwrap()
            .query_map([], |row| row.get::<_, String>(1))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
            .contains(&"id".to_owned())
    );
    let _ = std::fs::remove_file(path);
}

#[test]
fn reopen_recovers_recording_rides_and_reports_them_in_bootstrap() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-recovery-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let ride = database.create_ride(RideSource::Live, 10).unwrap();
    database.transition(ride, RideEvent::Start).unwrap();
    database.shutdown().unwrap();

    let reopened = RideDatabase::open(&path).unwrap();
    assert_eq!(reopened.bootstrap().recovered_rides(), &[ride]);
    let page = reopened
        .list_rides(None, QueryLimit::new(10).unwrap())
        .unwrap();
    let recovered = page
        .rides()
        .iter()
        .find(|candidate| candidate.id() == ride)
        .unwrap();
    assert_eq!(recovered.state(), RideLifecycleState::Interrupted);
    reopened.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn settling_a_recovered_ride_and_replacement_is_atomic() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-recovery-replacement-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let ride = database.create_ride(RideSource::Live, 10).unwrap();
    database.transition_at(ride, RideEvent::Start, 100).unwrap();
    database.shutdown().unwrap();

    let database = RideDatabase::open(&path).unwrap();
    let replacement = database
        .settle_recovered_ride(ride, false, 20, 200, Some("pev-1"))
        .unwrap()
        .expect("automatic recovery creates its replacement");
    assert_ne!(replacement, ride);
    assert_eq!(
        database.find_ride(ride).unwrap().unwrap().state(),
        RideLifecycleState::Saved
    );
    let replacement_record = database.find_ride(replacement).unwrap().unwrap();
    assert_eq!(replacement_record.state(), RideLifecycleState::Active);
    assert_eq!(replacement_record.candidate_vehicle(), Some("pev-1"));
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn expired_interrupted_ride_duration_ends_at_its_last_recorded_point() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-recovery-last-point-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let ride = database.create_ride(RideSource::Live, 1_000).unwrap();
    database
        .transition_at(ride, RideEvent::Start, 1_000)
        .unwrap();
    let point = LocationSample::new(
        Coordinate::from_degrees(40.0, -105.0).unwrap(),
        10_000,
        1_700_000_010_000,
        None,
        LocationSource::Live,
    );
    assert_eq!(
        database.append_location(ride, point).unwrap(),
        LocationAdmission::Accepted
    );
    let clock_only = LocationSample::new(
        point.coordinate(),
        20_000,
        1_700_000_020_000,
        None,
        LocationSource::Live,
    );
    assert_eq!(
        database
            .checkpoint_location_observation(RideLocationObservationCheckpoint {
                ride_id: ride,
                expected_point_sequence: 0,
                observation: clock_only,
            })
            .unwrap(),
        super::RideLocationObservationCheckpointOutcome::Applied
    );
    database
        .transition_at(ride, RideEvent::Interrupt, 20_000)
        .unwrap();
    assert_eq!(
        database
            .find_ride(ride)
            .unwrap()
            .unwrap()
            .last_recorded_point_duration_milliseconds()
            .map(cutout_ride_maps::RideDurationMilliseconds::as_u64),
        Some(9_000)
    );

    database
        .settle_recovered_ride(ride, false, 1_700_010_000_000, 20_000, None)
        .unwrap();

    let saved = database.find_ride(ride).unwrap().unwrap();
    assert_eq!(saved.state(), RideLifecycleState::Saved);
    assert_eq!(saved.duration_milliseconds(), 9_000);
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn expired_interrupted_ride_does_not_subtract_a_pause_after_its_last_point() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-recovery-last-point-pause-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let ride = database.create_ride(RideSource::Live, 1_000).unwrap();
    database
        .transition_at(ride, RideEvent::Start, 1_000)
        .unwrap();
    let point = LocationSample::new(
        Coordinate::from_degrees(40.0, -105.0).unwrap(),
        10_000,
        1_700_000_010_000,
        None,
        LocationSource::Live,
    );
    assert_eq!(
        database.append_location(ride, point).unwrap(),
        LocationAdmission::Accepted
    );
    database
        .transition_at(ride, RideEvent::Pause, 15_000)
        .unwrap();
    database
        .transition_at(ride, RideEvent::Resume, 20_000)
        .unwrap();
    database
        .transition_at(ride, RideEvent::Interrupt, 25_000)
        .unwrap();

    database
        .settle_recovered_ride(ride, false, 1_700_010_000_000, 25_000, None)
        .unwrap();

    let saved = database.find_ride(ride).unwrap().unwrap();
    assert_eq!(saved.state(), RideLifecycleState::Saved);
    assert_eq!(saved.duration_milliseconds(), 9_000);
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn expired_interrupted_ride_without_a_recorded_point_keeps_legacy_duration() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-recovery-no-point-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let ride = database.create_ride(RideSource::Live, 1_000).unwrap();
    database
        .transition_at(ride, RideEvent::Start, 1_000)
        .unwrap();
    database
        .transition_at(ride, RideEvent::Interrupt, 20_000)
        .unwrap();
    assert_eq!(
        database
            .find_ride(ride)
            .unwrap()
            .unwrap()
            .last_recorded_point_duration_milliseconds(),
        None
    );

    database
        .settle_recovered_ride(ride, false, 1_700_010_000_000, 20_000, None)
        .unwrap();

    assert_eq!(
        database
            .find_ride(ride)
            .unwrap()
            .unwrap()
            .duration_milliseconds(),
        19_000
    );
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn expired_paused_interrupted_ride_uses_pause_boundary_instead_of_point_checkpoint() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-recovery-explicit-pause-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let ride = database.create_ride(RideSource::Live, 1_000).unwrap();
    database
        .transition_at(ride, RideEvent::Start, 1_000)
        .unwrap();
    let point = LocationSample::new(
        Coordinate::from_degrees(40.0, -105.0).unwrap(),
        10_000,
        1_700_000_010_000,
        None,
        LocationSource::Live,
    );
    assert_eq!(
        database.append_location(ride, point).unwrap(),
        LocationAdmission::Accepted
    );
    database
        .transition_at(ride, RideEvent::Pause, 15_000)
        .unwrap();
    database.shutdown().unwrap();

    let database = RideDatabase::open(&path).unwrap();
    assert_eq!(database.bootstrap().recovered_rides(), &[ride]);
    let recovered = database.find_ride(ride).unwrap().unwrap();
    assert_eq!(recovered.state(), RideLifecycleState::Interrupted);
    assert_eq!(recovered.paused_at_milliseconds(), Some(15_000));
    assert_eq!(recovered.duration_milliseconds(), 14_000);
    assert_eq!(
        recovered
            .last_recorded_point_duration_milliseconds()
            .map(cutout_ride_maps::RideDurationMilliseconds::as_u64),
        Some(9_000)
    );

    database
        .settle_recovered_ride(ride, false, 1_700_010_000_000, 20_000, None)
        .unwrap();

    let saved = database.find_ride(ride).unwrap().unwrap();
    assert_eq!(saved.state(), RideLifecycleState::Saved);
    assert_eq!(saved.duration_milliseconds(), 14_000);
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn failed_recovered_settlement_rolls_back_and_can_retry_with_point_checkpoint() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-recovery-checkpoint-retry-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let ride = database.create_ride(RideSource::Live, 1_000).unwrap();
    database
        .transition_at(ride, RideEvent::Start, 1_000)
        .unwrap();
    let point = LocationSample::new(
        Coordinate::from_degrees(40.0, -105.0).unwrap(),
        10_000,
        1_700_000_010_000,
        None,
        LocationSource::Live,
    );
    assert_eq!(
        database.append_location(ride, point).unwrap(),
        LocationAdmission::Accepted
    );
    database
        .transition_at(ride, RideEvent::Interrupt, 20_000)
        .unwrap();

    assert!(
        database
            .settle_recovered_ride(ride, false, 1_700_010_000_000, 20_000, Some(""))
            .is_err()
    );
    let interrupted = database.find_ride(ride).unwrap().unwrap();
    assert_eq!(interrupted.state(), RideLifecycleState::Interrupted);
    assert_eq!(
        interrupted
            .last_recorded_point_duration_milliseconds()
            .map(cutout_ride_maps::RideDurationMilliseconds::as_u64),
        Some(9_000)
    );

    database
        .settle_recovered_ride(ride, false, 1_700_010_000_000, 20_000, None)
        .unwrap();
    let saved = database.find_ride(ride).unwrap().unwrap();
    assert_eq!(saved.state(), RideLifecycleState::Saved);
    assert_eq!(saved.duration_milliseconds(), 9_000);
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn generic_interrupted_save_keeps_the_recorded_lifecycle_duration() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-generic-interrupted-save-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let ride = database.create_ride(RideSource::Live, 1_000).unwrap();
    database
        .transition_at(ride, RideEvent::Start, 1_000)
        .unwrap();
    let point = LocationSample::new(
        Coordinate::from_degrees(40.0, -105.0).unwrap(),
        10_000,
        1_700_000_010_000,
        None,
        LocationSource::Live,
    );
    assert_eq!(
        database.append_location(ride, point).unwrap(),
        LocationAdmission::Accepted
    );
    database
        .transition_at(ride, RideEvent::Interrupt, 20_000)
        .unwrap();

    database
        .transition_at(ride, RideEvent::Save, 20_000)
        .unwrap();

    let saved = database.find_ride(ride).unwrap().unwrap();
    assert_eq!(saved.state(), RideLifecycleState::Saved);
    assert_eq!(saved.duration_milliseconds(), 19_000);
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn accepted_live_point_with_unknown_duration_clears_prior_checkpoint() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-checkpoint-clearing-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let ride = database.create_ride(RideSource::Live, 1_000).unwrap();
    database
        .transition_at(ride, RideEvent::Start, 1_000)
        .unwrap();
    let first_point = LocationSample::new(
        Coordinate::from_degrees(40.0, -105.0).unwrap(),
        10_000,
        1_700_000_010_000,
        None,
        LocationSource::Live,
    );
    assert_eq!(
        database.append_location(ride, first_point).unwrap(),
        LocationAdmission::Accepted
    );
    assert_eq!(
        database
            .find_ride(ride)
            .unwrap()
            .unwrap()
            .last_recorded_point_duration_milliseconds()
            .map(cutout_ride_maps::RideDurationMilliseconds::as_u64),
        Some(9_000)
    );

    let connection = Connection::open(&path).unwrap();
    connection
        .execute(
            "UPDATE rides SET monotonic_created_at_ms = NULL WHERE id = ?1",
            [ride.uuid().to_string()],
        )
        .unwrap();
    drop(connection);
    let second_point = LocationSample::new(
        Coordinate::from_degrees(40.0001, -105.0).unwrap(),
        11_000,
        1_700_000_011_000,
        None,
        LocationSource::Live,
    );
    assert_eq!(
        database.append_location(ride, second_point).unwrap(),
        LocationAdmission::Accepted
    );
    assert_eq!(
        database
            .find_ride(ride)
            .unwrap()
            .unwrap()
            .last_recorded_point_duration_milliseconds(),
        None
    );
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn invalid_recovered_point_checkpoint_is_rejected_without_settlement() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-invalid-checkpoint-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let ride = database.create_ride(RideSource::Live, 1_000).unwrap();
    database
        .transition_at(ride, RideEvent::Start, 1_000)
        .unwrap();
    let point = LocationSample::new(
        Coordinate::from_degrees(40.0, -105.0).unwrap(),
        10_000,
        1_700_000_010_000,
        None,
        LocationSource::Live,
    );
    assert_eq!(
        database.append_location(ride, point).unwrap(),
        LocationAdmission::Accepted
    );
    database
        .transition_at(ride, RideEvent::Interrupt, 20_000)
        .unwrap();
    let connection = Connection::open(&path).unwrap();
    connection
        .execute(
            "UPDATE rides SET last_recorded_point_duration_ms = 20_000 WHERE id = ?1",
            [ride.uuid().to_string()],
        )
        .unwrap();
    drop(connection);

    assert!(matches!(
        database.settle_recovered_ride(ride, false, 1_700_010_000_000, 20_000, None),
        Err(StorageError::InvalidStoredValue {
            field: "rides.last_recorded_point_duration_ms",
            value,
        }) if value == "20000"
    ));
    let still_interrupted = database.find_ride(ride).unwrap().unwrap();
    assert_eq!(still_interrupted.state(), RideLifecycleState::Interrupted);
    assert_eq!(still_interrupted.duration_milliseconds(), 19_000);
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn ride_history_and_route_queries_are_stably_bounded() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-bounded-history-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let mut rides = Vec::new();
    for created_at in [10_u64, 20, 30] {
        let ride = database.create_ride(RideSource::Live, created_at).unwrap();
        database.transition(ride, RideEvent::Start).unwrap();
        database.transition(ride, RideEvent::Stop).unwrap();
        database.transition(ride, RideEvent::Save).unwrap();
        rides.push(ride);
    }

    let first = database
        .list_rides(None, QueryLimit::new(2).unwrap())
        .unwrap();
    assert_eq!(first.rides().len(), 2);
    assert_eq!(first.rides()[0].id(), rides[2]);
    assert_eq!(first.rides()[1].id(), rides[1]);
    let second = database
        .list_rides(first.next_cursor(), QueryLimit::new(2).unwrap())
        .unwrap();
    assert_eq!(second.rides().len(), 1);
    assert_eq!(second.rides()[0].id(), rides[0]);
    let selected = database.find_ride(rides[0]).unwrap().expect("saved ride");
    assert_eq!(selected.id(), rides[0]);
    assert!(database.find_ride(RideId::new()).unwrap().is_none());

    let ride = database.create_ride(RideSource::Live, 40).unwrap();
    database.transition(ride, RideEvent::Start).unwrap();
    for sequence in 0_u32..3 {
        let sample = LocationSample::new(
            Coordinate::from_degrees(40.0 + f64::from(sequence) / 10_000.0, -105.0).unwrap(),
            u64::from(sequence + 1) * 1_000,
            1_700_000_000_000 + u64::from(sequence + 1) * 1_000,
            None,
            LocationSource::Live,
        );
        assert_eq!(
            database.append_location(ride, sample).unwrap(),
            LocationAdmission::Accepted
        );
    }
    let first = database
        .route_points(ride, None, QueryLimit::new(2).unwrap())
        .unwrap();
    assert_eq!(first.points().len(), 2);
    assert_eq!(first.points()[0].sequence(), 0);
    assert_eq!(first.points()[1].sequence(), 1);
    let second = database
        .route_points(ride, first.next_cursor(), QueryLimit::new(2).unwrap())
        .unwrap();
    assert_eq!(second.points().len(), 1);
    assert_eq!(second.points()[0].sequence(), 2);
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn expired_durable_route_projection_returns_a_typed_deadline() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-route-projection-deadline-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let ride = database.create_ride(RideSource::Live, 40).unwrap();
    let cancellation = RouteProjectionCancellation::with_deadline(
        Instant::now()
            .checked_sub(Duration::from_millis(1))
            .unwrap(),
    );

    let error = database
        .project_route_points_cancellable(
            ride,
            None,
            RouteDisplayBudget::new(2).unwrap(),
            RoutePrivacyPolicy::Precise,
            &cancellation,
        )
        .expect_err("an expired projection must not enter the worker");

    assert!(matches!(error, StorageError::DeadlineExceeded));
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn cancelled_in_flight_route_projection_leaves_worker_usable() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-route-projection-recovery-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let ride = database.create_ride(RideSource::Live, 40).unwrap();
    database.transition(ride, RideEvent::Start).unwrap();
    for sequence in 0_u64..4 {
        let sample = LocationSample::new(
            Coordinate::from_degrees(
                40.0 + f64::from(u32::try_from(sequence).unwrap()) / 10_000.0,
                -105.0,
            )
            .unwrap(),
            (sequence + 1) * 1_000,
            1_700_000_000_000 + (sequence + 1) * 1_000,
            None,
            LocationSource::Live,
        );
        assert_eq!(
            database.append_location(ride, sample).unwrap(),
            LocationAdmission::Accepted
        );
    }

    let (entered_sender, entered_receiver) = std::sync::mpsc::sync_channel(0);
    let (release_sender, release_receiver) = std::sync::mpsc::sync_channel(0);
    database
        .install_route_projection_test_gate(entered_sender, release_receiver)
        .unwrap();

    let cancellation = RouteProjectionCancellation::new();
    let projection_database = database.clone();
    let projection_cancellation = cancellation.clone();
    let projection = std::thread::spawn(move || {
        projection_database.project_route_points_cancellable(
            ride,
            None,
            RouteDisplayBudget::new(2).unwrap(),
            RoutePrivacyPolicy::Precise,
            &projection_cancellation,
        )
    });

    entered_receiver
        .recv_timeout(Duration::from_secs(1))
        .expect("projection reached a deliberately slow SQLite callback");
    cancellation.cancel();
    release_sender
        .send(())
        .expect("projection callback is released after cancellation");

    let error = projection
        .join()
        .expect("projection thread does not panic")
        .expect_err("an active projection reports typed cancellation");
    assert!(matches!(error, StorageError::Cancelled));

    assert!(database.find_ride(ride).unwrap().is_some());
    let next_sample = LocationSample::new(
        Coordinate::from_degrees(40.001, -105.0).unwrap(),
        5_000,
        1_700_000_005_000,
        None,
        LocationSource::Live,
    );
    assert_eq!(
        database.append_location(ride, next_sample).unwrap(),
        LocationAdmission::Accepted
    );

    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn durable_history_context_projection_excludes_selected_and_bounds_each_route() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-history-context-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let mut rides = Vec::new();
    for ride_index in 0..3_u64 {
        let ride = database
            .create_ride(RideSource::Live, 1_700_000_000_000 + ride_index * 10_000)
            .unwrap();
        database.transition(ride, RideEvent::Start).unwrap();
        for point_index in 0..4_u64 {
            let sample = LocationSample::new(
                Coordinate::from_degrees(
                    40.0 + f64::from(u32::try_from(ride_index).unwrap()) / 100.0
                        + f64::from(u32::try_from(point_index).unwrap()) / 10_000.0,
                    -105.0,
                )
                .unwrap(),
                (point_index + 1) * 1_000,
                1_700_000_000_000 + ride_index * 10_000 + (point_index + 1) * 1_000,
                None,
                LocationSource::Live,
            );
            assert_eq!(
                database.append_location(ride, sample).unwrap(),
                LocationAdmission::Accepted
            );
        }
        rides.push(ride);
    }

    let projection = database
        .project_history_context(
            RideHistoryQuery::default(),
            Some(rides[1]),
            HistoryContextBudget::new(10, 2, 3, 4).unwrap(),
            None,
            RoutePrivacyPolicy::grid(RoutePrivacyGridE7::new(1_000).unwrap()),
        )
        .unwrap();

    assert_eq!(projection.source_history_route_count(), 3);
    assert_eq!(projection.context_route_count(), 2);
    assert_eq!(projection.routes().len(), 2);
    assert!(projection.routes_omitted_by_budget());
    assert!(!projection.history_page_has_more());
    assert_eq!(projection.total_display_point_count(), 4);
    assert!(projection.routes().iter().all(|route| {
        route.ride_id() != rides[1]
            && route.projection().points().len() <= 3
            && route.projection().points().iter().all(|point| {
                point.privacy_class() == cutout_ride_maps::RoutePrivacyClass::GridRedacted
            })
    }));

    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn durable_history_context_projection_reports_aggregate_budget_omissions() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-history-context-budget-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    for ride_index in 0..3_u64 {
        let ride = database
            .create_ride(RideSource::Live, 1_700_000_000_000 + ride_index * 10_000)
            .unwrap();
        database.transition(ride, RideEvent::Start).unwrap();
        for point_index in 0..2_u64 {
            let sample = LocationSample::new(
                Coordinate::from_degrees(
                    40.0 + f64::from(u32::try_from(ride_index).unwrap()) / 100.0
                        + f64::from(u32::try_from(point_index).unwrap()) / 10_000.0,
                    -105.0,
                )
                .unwrap(),
                (point_index + 1) * 1_000,
                1_700_000_000_000 + ride_index * 10_000 + (point_index + 1) * 1_000,
                None,
                LocationSource::Live,
            );
            assert_eq!(
                database.append_location(ride, sample).unwrap(),
                LocationAdmission::Accepted
            );
        }
    }

    let projection = database
        .project_history_context(
            RideHistoryQuery::default(),
            None,
            HistoryContextBudget::new(10, 3, 3, 2).unwrap(),
            None,
            RoutePrivacyPolicy::Precise,
        )
        .unwrap();

    assert_eq!(projection.context_route_count(), 3);
    assert_eq!(projection.routes().len(), 1);
    assert_eq!(projection.total_display_point_count(), 2);
    assert!(projection.routes_omitted_by_budget());

    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn filtered_ride_history_queries_stay_rust_owned_and_bounded() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-filtered-history-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let first = database.create_ride(RideSource::Live, 10).unwrap();
    let second = database.create_ride(RideSource::Live, 20).unwrap();
    for ride in [first, second] {
        database.transition(ride, RideEvent::Start).unwrap();
        database.transition(ride, RideEvent::Stop).unwrap();
        database.transition(ride, RideEvent::Save).unwrap();
    }
    database.save_device_name("device-a", "NF2557", 30).unwrap();
    database
        .update_ride_map_metadata(first, None, Some("device-a"), None, None)
        .unwrap();

    let date_filtered = database
        .list_rides_filtered(
            None,
            QueryLimit::new(10).unwrap(),
            RideHistoryQuery::new(Some(15), None, None, RideHistoryDistanceFilter::AllRides),
        )
        .unwrap();
    assert_eq!(
        date_filtered
            .rides()
            .iter()
            .map(RideRecord::id)
            .collect::<Vec<_>>(),
        vec![second]
    );

    let vehicle_filtered = database
        .list_rides_filtered(
            None,
            QueryLimit::new(10).unwrap(),
            RideHistoryQuery::new(
                None,
                Some("device-a"),
                None,
                RideHistoryDistanceFilter::AllRides,
            ),
        )
        .unwrap();
    assert_eq!(
        vehicle_filtered
            .rides()
            .iter()
            .map(RideRecord::id)
            .collect::<Vec<_>>(),
        vec![first]
    );
    assert_eq!(
        vehicle_filtered.rides()[0].associated_vehicle_name(),
        Some("NF2557")
    );
    assert_eq!(
        database
            .list_ride_history_vehicle_options()
            .unwrap()
            .into_iter()
            .map(|option| (
                option.platform_identifier().to_owned(),
                option.display_name().map(str::to_owned)
            ))
            .collect::<Vec<_>>(),
        vec![("device-a".to_owned(), Some("NF2557".to_owned()))]
    );

    let name_searched = database
        .list_rides_filtered(
            None,
            QueryLimit::new(10).unwrap(),
            RideHistoryQuery::new(
                None,
                None,
                Some("nf2557"),
                RideHistoryDistanceFilter::AllRides,
            ),
        )
        .unwrap();
    assert_eq!(
        name_searched
            .rides()
            .iter()
            .map(RideRecord::id)
            .collect::<Vec<_>>(),
        vec![first]
    );

    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn filtered_single_ride_lookup_retains_matching_rows_beyond_the_first_page() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-filtered-single-ride-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let selected = database.create_ride(RideSource::Live, 10).unwrap();
    let newer_matching = database.create_ride(RideSource::Live, 20).unwrap();
    let excluded = database.create_ride(RideSource::Live, 30).unwrap();
    for ride in [selected, newer_matching, excluded] {
        database.transition(ride, RideEvent::Start).unwrap();
        database.transition(ride, RideEvent::Stop).unwrap();
        database.transition(ride, RideEvent::Save).unwrap();
    }
    database
        .update_ride_map_metadata(selected, None, Some("matching-device"), None, None)
        .unwrap();
    database
        .update_ride_map_metadata(newer_matching, None, Some("matching-device"), None, None)
        .unwrap();

    let query = RideHistoryQuery::new(
        None,
        Some("matching-device"),
        None,
        RideHistoryDistanceFilter::AllRides,
    );
    let first_page = database
        .list_rides_filtered(None, QueryLimit::new(1).unwrap(), query.clone())
        .unwrap();
    assert_eq!(
        first_page
            .rides()
            .iter()
            .map(RideRecord::id)
            .collect::<Vec<_>>(),
        vec![newer_matching]
    );
    assert!(first_page.next_cursor().is_some());

    assert_eq!(
        database
            .find_ride_filtered(selected, query.clone())
            .unwrap()
            .map(|ride| ride.id()),
        Some(selected),
        "a selected matching ride outside page one remains available by id"
    );
    assert_eq!(
        database.find_ride_filtered(excluded, query).unwrap(),
        None,
        "the id lookup must not reinsert a ride excluded by active history filters"
    );

    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn history_distance_filter_excludes_short_rides_before_pagination() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-history-distance-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let (above, exact, below, newer_above) = create_history_distance_fixtures(&database);

    let over_five_hundred_feet = RideHistoryQuery::new(
        Some(1),
        Some("distance-device"),
        Some("nf2557"),
        RideHistoryDistanceFilter::OverFiveHundredFeet,
    );
    let filtered_page = database
        .list_rides_filtered(
            None,
            QueryLimit::new(1).unwrap(),
            over_five_hundred_feet.clone(),
        )
        .unwrap();
    assert_eq!(
        filtered_page
            .rides()
            .iter()
            .map(RideRecord::id)
            .collect::<Vec<_>>(),
        vec![newer_above]
    );
    let cursor_page = database
        .list_rides_filtered(
            filtered_page.next_cursor(),
            QueryLimit::new(1).unwrap(),
            over_five_hundred_feet.clone(),
        )
        .unwrap();
    assert_eq!(
        cursor_page
            .rides()
            .iter()
            .map(RideRecord::id)
            .collect::<Vec<_>>(),
        vec![above]
    );
    let projection = database
        .project_history_context(
            over_five_hundred_feet.clone(),
            None,
            HistoryContextBudget::new(10, 3, 3, 2).unwrap(),
            None,
            RoutePrivacyPolicy::Precise,
        )
        .unwrap();
    assert_eq!(projection.source_history_route_count(), 2);
    assert_eq!(
        database
            .find_ride_filtered(above, over_five_hundred_feet.clone())
            .unwrap()
            .map(|ride| ride.id()),
        Some(above)
    );
    assert_eq!(
        database
            .find_ride_filtered(exact, over_five_hundred_feet.clone())
            .unwrap(),
        None,
        "the 500-foot boundary is exclusive"
    );
    assert_eq!(
        database
            .find_ride_filtered(below, over_five_hundred_feet)
            .unwrap(),
        None
    );

    let all_rides = database
        .list_rides_filtered(
            None,
            QueryLimit::new(10).unwrap(),
            RideHistoryQuery::new(None, None, None, RideHistoryDistanceFilter::AllRides),
        )
        .unwrap();
    assert_eq!(
        all_rides
            .rides()
            .iter()
            .map(RideRecord::id)
            .collect::<Vec<_>>(),
        vec![newer_above, below, exact, above],
        "the explicit AllRides override retains short saved rides"
    );

    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

fn create_saved_history_distance_ride(
    database: &RideDatabase,
    created_at: u64,
    longitude_delta: i32,
) -> RideId {
    let ride = database.create_ride(RideSource::Live, created_at).unwrap();
    database.transition(ride, RideEvent::Start).unwrap();
    let first = LocationSample::new(
        Coordinate::from_fixed_parts(0, 0).unwrap(),
        1_000_u64,
        created_at,
        Some(1_000),
        LocationSource::Live,
    );
    let second = LocationSample::new(
        Coordinate::from_fixed_parts(-13_705, longitude_delta).unwrap(),
        1_001_000_u64,
        created_at + 1_000,
        Some(1_000),
        LocationSource::Live,
    );
    assert_eq!(
        database.append_location(ride, first).unwrap(),
        LocationAdmission::Accepted
    );
    assert_eq!(
        database.append_location(ride, second).unwrap(),
        LocationAdmission::Accepted
    );
    database.transition(ride, RideEvent::Stop).unwrap();
    database.transition(ride, RideEvent::Save).unwrap();
    ride
}

fn create_history_distance_fixtures(database: &RideDatabase) -> (RideId, RideId, RideId, RideId) {
    // At latitude zero these fixed-point coordinate pairs round to the exact persisted
    // millimetre values on either side of, and at, 500 feet (152,400 mm).
    let above = create_saved_history_distance_ride(database, 10, 140);
    let exact = create_saved_history_distance_ride(database, 20, 131);
    let below = create_saved_history_distance_ride(database, 30, 121);
    let newer_above = create_saved_history_distance_ride(database, 40, 140);
    database
        .save_device_name("distance-device", "NF2557", 50)
        .unwrap();
    for ride in [above, exact, below, newer_above] {
        database
            .update_ride_map_metadata(ride, None, Some("distance-device"), None, None)
            .unwrap();
    }
    for (ride, expected_distance) in [(above, 152_401), (exact, 152_400), (below, 152_399)] {
        let saved_distance = database
            .find_ride(ride)
            .unwrap()
            .unwrap()
            .summary()
            .distance_millimetres();
        assert_eq!(saved_distance, expected_distance);
    }
    (above, exact, below, newer_above)
}

#[test]
fn rolling_ride_history_window_includes_recent_days_and_its_inclusive_boundary() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-rolling-history-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();

    // October 2, 2026 UTC minus 30 * 24 hours. A ride from September 27
    // is comfortably inside the rolling window; the exact cutoff is included.
    let now_ms = 1_790_942_400_000;
    let cutoff_ms = now_ms - 2_592_000_000;
    let before_cutoff = database
        .create_ride(RideSource::Live, cutoff_ms - 1)
        .unwrap();
    let at_cutoff = database.create_ride(RideSource::Live, cutoff_ms).unwrap();
    let september_27 = database
        .create_ride(RideSource::Live, 1_790_510_400_000)
        .unwrap();
    for ride in [before_cutoff, at_cutoff, september_27] {
        database.transition(ride, RideEvent::Start).unwrap();
        database.transition(ride, RideEvent::Stop).unwrap();
        database.transition(ride, RideEvent::Save).unwrap();
    }

    let page = database
        .list_rides_filtered(
            None,
            QueryLimit::new(10).unwrap(),
            RideHistoryQuery::new(
                Some(cutoff_ms),
                None,
                None,
                RideHistoryDistanceFilter::AllRides,
            ),
        )
        .unwrap();
    assert_eq!(
        page.rides().iter().map(RideRecord::id).collect::<Vec<_>>(),
        vec![september_27, at_cutoff]
    );

    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn filtered_history_escapes_like_wildcards() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-filtered-wildcards-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let wildcard_decoy = database.create_ride(RideSource::Live, 30).unwrap();
    let wildcard_literal = database.create_ride(RideSource::Live, 40).unwrap();
    for ride in [wildcard_decoy, wildcard_literal] {
        database.transition(ride, RideEvent::Start).unwrap();
        database.transition(ride, RideEvent::Stop).unwrap();
        database.transition(ride, RideEvent::Save).unwrap();
    }
    database
        .save_device_name("device-decoy", "name-Xliteral", 41)
        .unwrap();
    database
        .save_device_name("device_%\\literal", "name_%\\literal", 42)
        .unwrap();
    database
        .update_ride_map_metadata(wildcard_decoy, None, Some("device-decoy"), None, None)
        .unwrap();
    database
        .update_ride_map_metadata(
            wildcard_literal,
            None,
            Some("device_%\\literal"),
            None,
            None,
        )
        .unwrap();
    let literal_search = database
        .list_rides_filtered(
            None,
            QueryLimit::new(10).unwrap(),
            RideHistoryQuery::new(
                None,
                None,
                Some("name_%\\literal"),
                RideHistoryDistanceFilter::AllRides,
            ),
        )
        .unwrap();
    assert_eq!(
        literal_search
            .rides()
            .iter()
            .map(RideRecord::id)
            .collect::<Vec<_>>(),
        vec![wildcard_literal]
    );
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn version_eight_migration_adds_monotonic_ride_start_column() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-legacy-v8-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let connection = Connection::open(&path).unwrap();
    crate::storage::create_current_schema(&connection).unwrap();
    remove_current_bms_storage(&connection);
    connection
        .execute_batch(
            "
            ALTER TABLE rides DROP COLUMN monotonic_created_at_ms;
            ALTER TABLE rides DROP COLUMN monotonic_last_event_ms;
            ALTER TABLE rides DROP COLUMN paused_at_ms;
            ALTER TABLE rides DROP COLUMN paused_duration_ms;
            ALTER TABLE rides DROP COLUMN completed_duration_ms;
            DROP TABLE devices;
            PRAGMA application_id = 1129665615;
            DROP TABLE pevcap_capture_chunks;
            DROP TABLE pevcap_captures;
            DROP TABLE phone_alarm_preferences;
            DROP TABLE IF EXISTS ride_recording_preferences; PRAGMA user_version = 8;
            ",
        )
        .unwrap();
    drop(connection);

    let database = RideDatabase::open(&path).unwrap();
    database.shutdown().unwrap();

    let connection = Connection::open(&path).unwrap();
    let version: i64 = connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    let has_monotonic_start: bool = connection
        .query_row(
            "SELECT EXISTS(
                 SELECT 1 FROM pragma_table_info('rides')
                 WHERE name = 'monotonic_created_at_ms'
             )",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(version, crate::storage::CURRENT_SCHEMA_VERSION);
    assert!(has_monotonic_start);

    let _ = std::fs::remove_file(path);
}

#[test]
fn ride_history_excludes_explicitly_discarded_rides() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-discarded-history-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let discarded = database.create_ride(RideSource::Live, 10).unwrap();
    database.transition(discarded, RideEvent::Start).unwrap();
    database.transition(discarded, RideEvent::Stop).unwrap();
    database.transition(discarded, RideEvent::Discard).unwrap();
    assert!(matches!(
        database.music_history_state(discarded),
        Err(StorageError::NotFound)
    ));

    let saved = database.create_ride(RideSource::Live, 20).unwrap();
    database.transition(saved, RideEvent::Start).unwrap();
    database.transition(saved, RideEvent::Stop).unwrap();
    database.transition(saved, RideEvent::Save).unwrap();

    let page = database
        .list_rides(None, QueryLimit::new(10).unwrap())
        .unwrap();
    assert_eq!(page.rides().len(), 1);
    assert_eq!(page.rides()[0].id(), saved);

    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn ride_history_persists_map_association_metadata() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-map-metadata-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let ride = database.create_ride(RideSource::Live, 10).unwrap();
    database
        .update_ride_map_metadata(ride, Some("pev-1"), None, None, None)
        .unwrap();
    database
        .update_ride_map_metadata(ride, None, Some("pev-1"), Some(20), Some(21))
        .unwrap();
    database.transition(ride, RideEvent::Start).unwrap();
    database.transition(ride, RideEvent::Stop).unwrap();
    database.transition(ride, RideEvent::Save).unwrap();

    let page = database
        .list_rides(None, QueryLimit::new(10).unwrap())
        .unwrap();
    let record = page
        .rides()
        .iter()
        .find(|record| record.id() == ride)
        .unwrap();
    assert_eq!(record.candidate_vehicle(), None);
    assert_eq!(record.associated_vehicle(), Some("pev-1"));
    assert_eq!(record.associated_at_milliseconds(), Some(20));
    assert_eq!(record.last_telemetry_at_milliseconds(), Some(21));

    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn route_points_persist_telemetry_provenance() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-map-telemetry-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let ride = database.create_ride(RideSource::Live, 10).unwrap();
    database.transition(ride, RideEvent::Start).unwrap();
    let sample = LocationSample::new(
        Coordinate::from_degrees(40.0, -105.0).unwrap(),
        11,
        1_700_000_000_011,
        Some(3_000),
        LocationSource::Live,
    );
    database
        .append_location_with_segment_and_telemetry(
            ride,
            sample,
            0,
            RouteTelemetryState::AssociatedFresh,
        )
        .unwrap();
    let page = database
        .route_points(ride, None, QueryLimit::new(10).unwrap())
        .unwrap();
    assert_eq!(
        page.points()[0].telemetry_state(),
        RouteTelemetryState::AssociatedFresh
    );

    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn route_projection_is_bounded_viewport_aware_and_cancellable() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-route-projection-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let ride = database.create_ride(RideSource::Live, 10).unwrap();
    database.transition(ride, RideEvent::Start).unwrap();
    for sequence in 0_u32..100 {
        let sequence_ms = u64::from(sequence);
        let sample = LocationSample::new(
            Coordinate::from_degrees(40.0 + f64::from(sequence) / 1_000_000.0, -105.0).unwrap(),
            1_000 + sequence_ms * 1_000,
            1_700_000_000_000 + sequence_ms * 1_000,
            None,
            LocationSource::Live,
        );
        assert_eq!(
            database.append_location(ride, sample).unwrap(),
            LocationAdmission::Accepted
        );
    }

    let projection = database
        .project_route_points(
            ride,
            None,
            RouteDisplayBudget::new(8).unwrap(),
            RoutePrivacyPolicy::Precise,
        )
        .unwrap();
    assert_eq!(projection.source_point_count(), 100);
    assert!(projection.source_revision() > 0);
    assert_eq!(projection.points().len(), 8);

    let viewport = RouteViewport::new(
        cutout_ride_maps::LatitudeE7::new(400_000_000),
        cutout_ride_maps::LatitudeE7::new(400_000_050),
        cutout_ride_maps::LongitudeE7::new(-1_050_000_000),
        cutout_ride_maps::LongitudeE7::new(-1_049_999_000),
    )
    .unwrap();
    let visible = database
        .project_route_points(
            ride,
            Some(viewport),
            RouteDisplayBudget::new(8).unwrap(),
            RoutePrivacyPolicy::Precise,
        )
        .unwrap();
    assert_ne!(visible.points(), []);
    assert!(visible.points().iter().all(|point| {
        viewport.minimum_latitude().as_i32() <= point.coordinate().latitude().as_i32()
            && point.coordinate().latitude().as_i32() <= viewport.maximum_latitude().as_i32()
    }));

    let antimeridian = RouteViewport::new(
        cutout_ride_maps::LatitudeE7::new(-900_000_000),
        cutout_ride_maps::LatitudeE7::new(900_000_000),
        cutout_ride_maps::LongitudeE7::new(1_790_000_000),
        cutout_ride_maps::LongitudeE7::new(-1_790_000_000),
    )
    .unwrap();
    assert!(antimeridian.crosses_antimeridian());
    let antimeridian_projection = database
        .project_route_points(
            ride,
            Some(antimeridian),
            RouteDisplayBudget::new(8).unwrap(),
            RoutePrivacyPolicy::Precise,
        )
        .unwrap();
    assert_eq!(antimeridian_projection.points(), []);

    let cancellation = RouteProjectionCancellation::new();
    cancellation.cancel();
    assert!(matches!(
        database.project_route_points_cancellable(
            ride,
            None,
            RouteDisplayBudget::new(8).unwrap(),
            RoutePrivacyPolicy::Precise,
            &cancellation,
        ),
        Err(StorageError::Cancelled)
    ));

    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn route_projection_revision_changes_when_points_share_a_wall_clock_timestamp() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-route-projection-revision-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let ride = database.create_ride(RideSource::Live, 10).unwrap();
    database.transition(ride, RideEvent::Start).unwrap();

    for (monotonic_ms, latitude) in [(1_000, 40.0), (2_000, 40.00001)] {
        let sample = LocationSample::new(
            Coordinate::from_degrees(latitude, -105.0).unwrap(),
            monotonic_ms,
            1_700_000_000_000,
            None,
            LocationSource::Live,
        );
        assert_eq!(
            database.append_location(ride, sample).unwrap(),
            LocationAdmission::Accepted
        );
    }

    let projection = database
        .project_route_points(
            ride,
            None,
            RouteDisplayBudget::new(8).unwrap(),
            RoutePrivacyPolicy::Precise,
        )
        .unwrap();
    assert_eq!(projection.source_revision(), 2);
    assert_eq!(projection.source_point_count(), 2);

    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn route_projection_camera_bounds_include_points_omitted_by_display_lod() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-route-camera-bounds-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let ride = database.create_ride(RideSource::Live, 10).unwrap();
    database.transition(ride, RideEvent::Start).unwrap();

    for (sequence, latitude) in [(0_u64, 40.0), (1, 40.01), (2, 40.0)] {
        let sample = LocationSample::new(
            Coordinate::from_degrees(latitude, -105.0).unwrap(),
            1_000 + sequence * 60_000,
            1_700_000_000_000 + sequence * 60_000,
            None,
            LocationSource::Live,
        );
        assert_eq!(
            database.append_location(ride, sample).unwrap(),
            LocationAdmission::Accepted
        );
    }

    let projection = database
        .project_route_points(
            ride,
            None,
            RouteDisplayBudget::new(2).unwrap(),
            RoutePrivacyPolicy::Precise,
        )
        .unwrap();
    assert_eq!(projection.points().len(), 2);
    let display_region = projection.camera_region().unwrap();
    let canonical_region = projection.canonical_camera_region().unwrap();
    assert!(
        canonical_region.latitude_span_degrees() > display_region.latitude_span_degrees(),
        "canonical bounds must include extrema omitted by display LOD: canonical={canonical_region:?}, display={display_region:?}"
    );
    assert!((canonical_region.center_latitude_degrees() - 40.005).abs() < 0.000_001);

    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn route_projection_preserves_each_segment_metadata() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-segment-projection-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let ride = database.create_ride(RideSource::Live, 10).unwrap();
    database.transition(ride, RideEvent::Start).unwrap();

    let first = LocationSample::new(
        Coordinate::from_degrees(40.0, -105.0).unwrap(),
        1_000,
        1_700_000_000_000,
        None,
        LocationSource::Live,
    );
    assert_eq!(
        database
            .append_location_with_segment(ride, first, 0)
            .unwrap(),
        LocationAdmission::Accepted
    );
    let second = LocationSample::new(
        Coordinate::from_degrees(40.000_01, -105.0).unwrap(),
        1_001 + MAX_GAP_MILLISECONDS,
        1_700_000_000_001 + MAX_GAP_MILLISECONDS,
        None,
        LocationSource::Live,
    );
    assert_eq!(
        database
            .append_location_with_segment(ride, second, 1)
            .unwrap(),
        LocationAdmission::Accepted
    );

    let projection = database
        .project_route_points(
            ride,
            None,
            RouteDisplayBudget::new(8).unwrap(),
            RoutePrivacyPolicy::Precise,
        )
        .unwrap();
    assert_eq!(projection.source_segment_count(), 2);
    assert_eq!(projection.background_gap_count(), 1);
    assert_eq!(projection.segments().len(), 2);
    assert_eq!(
        projection.segments()[0].start_reason(),
        RideSegmentStartReason::Initial
    );
    assert_eq!(
        projection.segments()[0]
            .canonical_point_count()
            .unwrap()
            .as_u64(),
        1
    );
    assert_eq!(
        projection.segments()[1].start_reason(),
        RideSegmentStartReason::BackgroundGap
    );
    assert_eq!(
        projection.segments()[1]
            .canonical_point_count()
            .unwrap()
            .as_u64(),
        1
    );

    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn route_projection_ignores_empty_segment_rows() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-empty-segment-projection-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).unwrap();
    let ride = database.create_ride(RideSource::Live, 10).unwrap();
    database.transition(ride, RideEvent::Start).unwrap();
    let sample = LocationSample::new(
        Coordinate::from_degrees(40.0, -105.0).unwrap(),
        1_000,
        1_700_000_000_000,
        None,
        LocationSource::Live,
    );
    assert_eq!(
        database.append_location(ride, sample).unwrap(),
        LocationAdmission::Accepted
    );
    database.shutdown().unwrap();

    let connection = Connection::open(&path).unwrap();
    connection
        .execute(
            "INSERT INTO ride_segments
                (ride_id, segment_id, point_count, sequence, start_reason, source,
                 started_monotonic_ms, ended_monotonic_ms,
                 started_wall_clock_ms, ended_wall_clock_ms)
             VALUES (?1, 1, 0, 1, 'background_gap', 'live', 2_000, 2_000,
                     1_700_000_001_000, 1_700_000_001_000)",
            [ride.uuid().to_string()],
        )
        .unwrap();
    drop(connection);

    let database = RideDatabase::open(&path).unwrap();
    let projection = database
        .project_route_points(
            ride,
            None,
            RouteDisplayBudget::new(8).unwrap(),
            RoutePrivacyPolicy::Precise,
        )
        .unwrap();
    assert_eq!(projection.source_segment_count(), 1);
    assert_eq!(projection.background_gap_count(), 0);

    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn migrated_ride_tables_enforce_the_current_constraints() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-migrated-constraints-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    create_legacy_schema(&path, 1);
    let database = RideDatabase::open(&path).unwrap();
    database.shutdown().unwrap();

    let connection = Connection::open(&path).unwrap();
    assert!(
        connection
            .execute(
                "INSERT INTO rides
                    (id, source, state, created_at_ms, updated_at_ms, point_count, distance_mm)
                 VALUES ('bad', 'not-a-source', 'active', 0, 0, -1, -1)",
                [],
            )
            .is_err()
    );
    assert!(
        connection
            .execute(
                "INSERT INTO ride_points
                    (ride_id, sequence, monotonic_ms, wall_clock_ms, latitude_e7,
                     longitude_e7, horizontal_accuracy_mm, source)
                 VALUES ('missing', 0, 0, 0, 0, 0, NULL, 'live')",
                [],
            )
            .is_err()
    );
    let _ = std::fs::remove_file(path);
}

#[test]
fn fresh_ride_points_enforce_segment_foreign_keys() {
    let _guard = test_guard();
    let connection = Connection::open_in_memory().unwrap();
    crate::storage::create_current_schema(&connection).unwrap();
    connection
        .execute(
            "INSERT INTO rides
                (id, source, state, created_at_ms, updated_at_ms, point_count, distance_mm)
             VALUES ('ride', 'live', 'active', 0, 0, 0, 0)",
            [],
        )
        .unwrap();
    assert!(
        connection
            .execute(
                "INSERT INTO ride_points
                (ride_id, sequence, segment_id, telemetry_state, monotonic_ms, wall_clock_ms,
                 latitude_e7, longitude_e7, horizontal_accuracy_mm, source)
             VALUES ('ride', 0, 99, 0, 0, 0, 0, 0, NULL, 'live')",
                [],
            )
            .is_err()
    );
}

#[test]
fn music_event_text_constraints_measure_utf8_bytes() {
    let _guard = test_guard();
    let connection = Connection::open_in_memory().unwrap();
    crate::storage::create_current_schema(&connection).unwrap();
    connection
        .execute(
            "INSERT INTO rides
                (id, source, state, created_at_ms, updated_at_ms, point_count, distance_mm)
             VALUES ('ride', 'live', 'active', 0, 0, 0, 0)",
            [],
        )
        .unwrap();
    let title = "é".repeat(257);
    let result = connection.execute(
        "INSERT INTO ride_music_event
            (ride_id, sequence, provider, item_identifier, title, artist, kind,
             monotonic_at_ms, wall_clock_at_ms, clock_uncertainty_milliseconds)
         VALUES ('ride', 0, 'apple_music', 'track', ?1, NULL, 'play', 0, 0, 0)",
        [&title],
    );

    let error = result.expect_err("music text bounds must use UTF-8 byte length");
    assert!(error.to_string().contains("ride_music_event_title_bytes"));
}

#[test]
fn history_query_preserves_typed_timestamp_and_vehicle_identity() {
    let query = RideHistoryQuery::new(
        Some(15),
        Some(" device-a "),
        None,
        RideHistoryDistanceFilter::AllRides,
    );

    assert_eq!(
        query.created_after_timestamp(),
        Some(WallClockUnixMilliseconds::new(15))
    );
    assert_eq!(
        query.vehicle_identity(),
        Some(&VehicleIdentity::new("device-a").unwrap())
    );
}

#[test]
fn music_history_round_trips_and_can_be_deleted_without_deleting_ride() {
    let _guard = test_guard();
    let path = music_test_path();
    let database = RideDatabase::open(&path).unwrap();
    let ride = database
        .create_started_live_ride(1_700_000_000_000, 100, None)
        .unwrap();
    let event = music_event();

    database
        .save_music_event(ride, MusicHistoryPolicy::OpaqueItem, 0, event.clone())
        .unwrap();
    assert_eq!(database.music_events(ride).unwrap(), vec![event]);

    database.delete_music_history(ride).unwrap();
    assert_eq!(
        database.music_events(ride).unwrap(),
        Vec::<MusicRideEvent>::new()
    );
    assert!(database.find_ride(ride).unwrap().is_some());
    close_music_test_database(database, path);
}
#[test]
fn music_history_state_distinguishes_missing_disabled_redacted_and_deleted() {
    let _guard = test_guard();
    let (database, path) = music_test_database("history-state");
    let ride = database
        .create_started_live_ride(1_700_000_000_000, 100, None)
        .unwrap();

    assert_eq!(
        database.music_history_state(ride).unwrap(),
        MusicHistoryState::Missing
    );

    database
        .save_music_history_policy(ride, MusicHistoryPolicy::Disabled)
        .unwrap();
    assert_eq!(
        database.music_history_state(ride).unwrap(),
        MusicHistoryState::Disabled
    );

    database
        .save_music_history_policy(ride, MusicHistoryPolicy::HumanReadable)
        .unwrap();

    database
        .save_music_event(ride, MusicHistoryPolicy::HumanReadable, 0, music_event())
        .unwrap();
    assert_eq!(
        database.music_history_state(ride).unwrap(),
        MusicHistoryState::HumanReadable
    );

    database
        .save_music_history_policy(ride, MusicHistoryPolicy::OpaqueItem)
        .unwrap();
    assert_eq!(
        database.music_history_state(ride).unwrap(),
        MusicHistoryState::Redacted
    );

    database.delete_music_history(ride).unwrap();
    assert_eq!(
        database.music_history_state(ride).unwrap(),
        MusicHistoryState::Deleted
    );
    close_music_test_database(database, path);
}

#[test]
fn music_history_with_state_returns_consistent_history_and_state() {
    let _guard = test_guard();
    let (database, path) = music_test_database("history-with-state");
    let ride = database
        .create_started_live_ride(1_700_000_000_000, 100, None)
        .unwrap();

    let (history, state) = database.music_history_with_state(ride).unwrap();
    assert_eq!(state, MusicHistoryState::Missing);
    assert_eq!(history.status, crate::MusicHistoryStatus::Missing);
    assert_eq!(history.events, []);

    let event = music_event();
    database
        .save_music_event(ride, MusicHistoryPolicy::HumanReadable, 0, event.clone())
        .unwrap();
    let (history, state) = database.music_history_with_state(ride).unwrap();
    assert_eq!(state, MusicHistoryState::HumanReadable);
    assert_eq!(history.status, crate::MusicHistoryStatus::Available);
    assert_eq!(history.events, vec![event]);

    database.delete_music_history(ride).unwrap();
    let (history, state) = database.music_history_with_state(ride).unwrap();
    assert_eq!(state, MusicHistoryState::Deleted);
    assert_eq!(history.status, crate::MusicHistoryStatus::Deleted);
    assert_eq!(history.events, []);

    close_music_test_database(database, path);
}

#[test]
fn ride_export_includes_privacy_filtered_music_history() {
    let _guard = test_guard();
    let (database, path) = music_test_database("export-music");
    let ride = database
        .create_started_live_ride(1_700_000_000_000, 100, None)
        .unwrap();
    let event = MusicRideEvent::new(
        MusicProvider::AppleMusic,
        Some("opaque-track".to_owned()),
        Some("Song".to_owned()),
        Some("Artist".to_owned()),
        MusicRideEventKind::ItemChanged,
        MusicEventTiming {
            observed_at: None,
            monotonic_at: MonotonicTimestamp::new(110),
            wall_clock_at: WallClockUnixTimestamp::new(1_700_000_000_110),
            clock_uncertainty_milliseconds: 5,
        },
    )
    .unwrap();
    database
        .save_music_event(ride, MusicHistoryPolicy::HumanReadable, 0, event)
        .unwrap();
    let export_path = std::env::temp_dir().join(format!(
        "libcutout-music-export-{}.json",
        uuid::Uuid::new_v4()
    ));
    let read_export = || {
        let export: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&export_path).unwrap()).unwrap();
        std::fs::remove_file(&export_path).unwrap();
        export
    };

    database.export_ride_json(ride, &export_path).unwrap();
    let export = read_export();
    assert_eq!(export["schema_version"], 2);
    assert_eq!(export["music_history"]["state"], "human_readable");
    assert_eq!(export["music_history"]["events"][0]["sequence"], 0);
    assert_eq!(export["music_history"]["events"][0]["title"], "Song");
    assert_eq!(export["music_history"]["events"][0]["artist"], "Artist");

    database
        .save_music_history_policy(ride, MusicHistoryPolicy::OpaqueItem)
        .unwrap();
    database.export_ride_json(ride, &export_path).unwrap();
    let export = read_export();
    assert_eq!(export["music_history"]["state"], "redacted");
    assert_eq!(
        export["music_history"]["events"][0]["item_identifier"],
        "opaque-track"
    );
    assert!(export["music_history"]["events"][0]["title"].is_null());
    assert!(export["music_history"]["events"][0]["artist"].is_null());

    database.delete_music_history(ride).unwrap();
    database.export_ride_json(ride, &export_path).unwrap();
    let export = read_export();
    assert_eq!(export["music_history"]["state"], "deleted");
    assert_eq!(
        export["music_history"]["events"]
            .as_array()
            .unwrap()
            .as_slice(),
        [] as [serde_json::Value; 0]
    );

    close_music_test_database(database, path);
}

#[test]
fn music_history_policy_downgrade_redacts_existing_display_metadata() {
    let _guard = test_guard();
    let path = music_test_path();
    let database = RideDatabase::open(&path).unwrap();
    let ride = database
        .create_started_live_ride(1_700_000_000_000, 100, None)
        .unwrap();
    let event = MusicRideEvent::new(
        MusicProvider::Spotify,
        Some("track-1".to_owned()),
        Some("Song".to_owned()),
        Some("Artist".to_owned()),
        MusicRideEventKind::Play,
        MusicEventTiming {
            observed_at: None,
            monotonic_at: MonotonicTimestamp::new(110),
            wall_clock_at: WallClockUnixTimestamp::new(1_700_000_000_110),
            clock_uncertainty_milliseconds: 5,
        },
    )
    .unwrap();
    database
        .save_music_event(ride, MusicHistoryPolicy::HumanReadable, 0, event)
        .unwrap();
    database
        .save_music_history_policy(ride, MusicHistoryPolicy::OpaqueItem)
        .unwrap();
    let stored = database.music_events(ride).unwrap();
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].title(), None);
    assert_eq!(stored[0].artist(), None);
    let conflict = database
        .save_music_event(
            ride,
            MusicHistoryPolicy::HumanReadable,
            1,
            MusicRideEvent::new(
                MusicProvider::Spotify,
                Some("track-2".to_owned()),
                Some("Should not persist".to_owned()),
                None,
                MusicRideEventKind::ItemChanged,
                MusicEventTiming {
                    observed_at: None,
                    monotonic_at: MonotonicTimestamp::new(120),
                    wall_clock_at: WallClockUnixTimestamp::new(1_700_000_000_120),
                    clock_uncertainty_milliseconds: 5,
                },
            )
            .unwrap(),
        )
        .expect_err("a stale readable policy must not override opaque storage");
    assert!(matches!(conflict, StorageError::MusicPolicyConflict));
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn music_history_allows_post_ride_redaction_without_reopening_writes() {
    let _guard = test_guard();
    let path = music_test_path();
    let database = RideDatabase::open(&path).unwrap();
    let ride = database
        .create_started_live_ride(1_700_000_000_000, 100, None)
        .unwrap();
    let event = MusicRideEvent::new(
        MusicProvider::Spotify,
        Some("spotify:local:Private+Artist:Private+Album:Private+Title:180".to_owned()),
        Some("Private title".to_owned()),
        Some("Private artist".to_owned()),
        MusicRideEventKind::Play,
        MusicEventTiming {
            observed_at: None,
            monotonic_at: MonotonicTimestamp::new(110),
            wall_clock_at: WallClockUnixTimestamp::new(1_700_000_000_110),
            clock_uncertainty_milliseconds: 5,
        },
    )
    .unwrap();
    database
        .save_music_event(ride, MusicHistoryPolicy::HumanReadable, 0, event)
        .unwrap();
    database.transition(ride, RideEvent::Stop).unwrap();
    database
        .save_music_history_policy(ride, MusicHistoryPolicy::OpaqueItem)
        .unwrap();
    let stored = database.music_events(ride).unwrap();
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].item_identifier(), None);
    assert_eq!(stored[0].title(), None);
    assert_eq!(stored[0].artist(), None);
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn music_event_sequence_conflict_is_rejected() {
    let _guard = test_guard();
    let path = music_test_path();
    let database = RideDatabase::open(&path).unwrap();
    let ride = database
        .create_started_live_ride(1_700_000_000_000, 100, None)
        .unwrap();
    database
        .save_music_event(ride, MusicHistoryPolicy::OpaqueItem, 0, music_event())
        .unwrap();
    let conflicting = MusicRideEvent::new(
        MusicProvider::AppleMusic,
        Some("different-track".to_owned()),
        None,
        None,
        MusicRideEventKind::Pause,
        MusicEventTiming {
            observed_at: None,
            monotonic_at: MonotonicTimestamp::new(120),
            wall_clock_at: WallClockUnixTimestamp::new(1_700_000_000_120),
            clock_uncertainty_milliseconds: 5,
        },
    )
    .unwrap();
    let error = database
        .save_music_event(ride, MusicHistoryPolicy::OpaqueItem, 0, conflicting)
        .expect_err("a reused sequence must not be silently ignored");
    assert!(matches!(
        error,
        StorageError::MusicSequenceConflict { sequence: 0 }
    ));
    close_music_test_database(database, path);
}

#[test]
fn music_event_sequence_requires_contiguous_order_and_monotonic_time() {
    let _guard = test_guard();
    let path = music_test_path();
    let database = RideDatabase::open(&path).unwrap();
    let ride = database
        .create_started_live_ride(1_700_000_000_000, 100, None)
        .unwrap();
    let error = database
        .save_music_event(ride, MusicHistoryPolicy::OpaqueItem, 1, music_event())
        .expect_err("the first sequence must be zero");
    assert!(matches!(
        error,
        StorageError::MusicSequenceGap {
            sequence: 1,
            expected: 0
        }
    ));
    database
        .save_music_event(ride, MusicHistoryPolicy::OpaqueItem, 0, music_event())
        .unwrap();
    let older = MusicRideEvent::new(
        MusicProvider::AppleMusic,
        Some("older".to_owned()),
        None,
        None,
        MusicRideEventKind::Pause,
        MusicEventTiming {
            observed_at: None,
            monotonic_at: MonotonicTimestamp::new(100),
            wall_clock_at: WallClockUnixTimestamp::new(1_700_000_000_100),
            clock_uncertainty_milliseconds: 5,
        },
    )
    .unwrap();
    let error = database
        .save_music_event(ride, MusicHistoryPolicy::OpaqueItem, 1, older)
        .expect_err("music timestamps must be monotonic");
    assert!(matches!(
        error,
        StorageError::MusicEventOutOfOrder { sequence: 1 }
    ));
    close_music_test_database(database, path);
}

#[test]
fn music_event_timestamps_must_fit_sqlite_integer() {
    let _guard = test_guard();
    let path = music_test_path();
    let database = RideDatabase::open(&path).unwrap();
    let ride = database
        .create_started_live_ride(1_700_000_000_000, 100, None)
        .unwrap();

    let wall_clock_overflow = MusicRideEvent::new(
        MusicProvider::AppleMusic,
        Some("track-wall-clock".to_owned()),
        None,
        None,
        MusicRideEventKind::Play,
        MusicEventTiming {
            observed_at: None,
            monotonic_at: MonotonicTimestamp::new(110),
            wall_clock_at: WallClockUnixTimestamp::new(u64::MAX),
            clock_uncertainty_milliseconds: 5,
        },
    )
    .unwrap();
    assert!(matches!(
        database.save_music_event(ride, MusicHistoryPolicy::OpaqueItem, 0, wall_clock_overflow,),
        Err(StorageError::InvalidStoredValue {
            field: "music wall clock timestamp",
            ..
        })
    ));

    let uncertainty_overflow = MusicRideEvent::new(
        MusicProvider::AppleMusic,
        Some("track-uncertainty".to_owned()),
        None,
        None,
        MusicRideEventKind::Play,
        MusicEventTiming {
            observed_at: None,
            monotonic_at: MonotonicTimestamp::new(110),
            wall_clock_at: WallClockUnixTimestamp::new(1_700_000_000_110),
            clock_uncertainty_milliseconds: u64::MAX,
        },
    )
    .unwrap();
    assert!(matches!(
        database.save_music_event(
            ride,
            MusicHistoryPolicy::OpaqueItem,
            0,
            uncertainty_overflow,
        ),
        Err(StorageError::InvalidStoredValue {
            field: "music clock uncertainty",
            ..
        })
    ));

    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}
#[test]
fn lowering_music_history_policy_redacts_existing_display_metadata() {
    let _guard = test_guard();
    let (database, path) = music_test_database("policy-redaction");
    let ride = database
        .create_started_live_ride(1_700_000_000_000, 100, None)
        .unwrap();
    let event = MusicRideEvent::new(
        MusicProvider::AppleMusic,
        Some("opaque-track".to_owned()),
        Some("Song".to_owned()),
        Some("Artist".to_owned()),
        MusicRideEventKind::ItemChanged,
        MusicEventTiming {
            observed_at: None,
            monotonic_at: MonotonicTimestamp::new(110),
            wall_clock_at: WallClockUnixTimestamp::new(1_700_000_000_110),
            clock_uncertainty_milliseconds: 5,
        },
    )
    .unwrap();

    database
        .save_music_event(ride, MusicHistoryPolicy::HumanReadable, 0, event)
        .unwrap();
    database
        .save_music_history_policy(ride, MusicHistoryPolicy::OpaqueItem)
        .unwrap();

    let redacted = database.music_events(ride).unwrap();
    assert_eq!(redacted.len(), 1);
    assert_eq!(
        redacted[0]
            .item_identifier()
            .map(cutout_music::MusicIdentifier::as_str),
        Some("opaque-track")
    );
    assert_eq!(redacted[0].title(), None);
    assert_eq!(redacted[0].artist(), None);
    close_music_test_database(database, path);
}

#[test]
fn recovery_metadata_preserves_background_gaps_without_route_projection() {
    let _guard = test_guard();
    let path = std::env::temp_dir().join(format!(
        "libcutout-persistence-background-gap-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let database = RideDatabase::open(&path).expect("database opens");
    let ride = database.create_ride(RideSource::Live, 10).unwrap();
    database.transition(ride, RideEvent::Start).unwrap();
    let first = LocationSample::new(
        Coordinate::from_degrees(40.0, -105.0).unwrap(),
        1_000,
        1_700_000_000_000,
        None,
        LocationSource::Live,
    );
    assert_eq!(
        database
            .append_location_with_segment(ride, first, 0)
            .unwrap(),
        LocationAdmission::Accepted
    );
    let after_gap = LocationSample::new(
        Coordinate::from_degrees(40.000_01, -105.0).unwrap(),
        1_001 + MAX_GAP_MILLISECONDS,
        1_700_000_000_001 + MAX_GAP_MILLISECONDS,
        None,
        LocationSource::Live,
    );
    assert_eq!(
        database
            .append_location_with_segment(ride, after_gap, 1)
            .unwrap(),
        LocationAdmission::Accepted
    );
    let found = database
        .find_ride(ride)
        .expect("find succeeds")
        .expect("ride exists");
    let recovered = database
        .newest_recoverable_ride()
        .expect("recovery metadata loads")
        .expect("stopped ride remains recoverable");
    let page = database
        .list_rides(None, QueryLimit::new(10).unwrap())
        .expect("history loads");
    assert_eq!(found.background_gap_count(), 1);
    assert_eq!(recovered.background_gap_count(), 1);
    assert_eq!(page.rides()[0].background_gap_count(), 1);
    assert_eq!(recovered.segment_count(), 2);
    database.shutdown().expect("database shuts down");
    let _ = std::fs::remove_file(path);
}

fn moving_time_observation(
    source: MovingTimeSource,
    speed_mm_s: Option<i32>,
    source_at_ms: u64,
    receipt_at_ms: u64,
) -> MovingTimeObservation {
    MovingTimeObservation {
        source,
        speed_millimetres_per_second: speed_mm_s,
        source_at: MonotonicMilliseconds::new(source_at_ms),
        receipt_at: MonotonicMilliseconds::new(receipt_at_ms),
    }
}

fn moving_time_wheel_motion(at_ms: u64) -> RideMotionObservation {
    RideMotionObservation {
        parked: false,
        observed_at_milliseconds: at_ms,
        last_stationary_at_milliseconds: None,
    }
}

#[test]
fn moving_time_pause_is_stable_and_resume_excludes_the_pause_gap() {
    let _guard = test_guard();
    let path = music_test_path();
    let database = RideDatabase::open(&path).unwrap();
    let ride = database
        .create_started_live_ride(1_000, 1_000, Some("wheel-a"))
        .unwrap();
    database
        .update_ride_map_metadata_with_moving_time(
            ride,
            Some("wheel-a"),
            Some("wheel-a"),
            Some(1_000),
            Some(1_000),
            Some(moving_time_wheel_motion(1_000)),
            Some(moving_time_observation(
                MovingTimeSource::Vehicle,
                Some(1_000),
                1_000,
                1_000,
            )),
        )
        .unwrap();
    database
        .update_ride_map_metadata_with_moving_time(
            ride,
            Some("wheel-a"),
            Some("wheel-a"),
            Some(2_000),
            Some(2_000),
            Some(moving_time_wheel_motion(2_000)),
            Some(moving_time_observation(
                MovingTimeSource::Vehicle,
                Some(1_000),
                2_000,
                2_000,
            )),
        )
        .unwrap();

    database
        .transition_at(ride, RideEvent::Pause, 2_000)
        .unwrap();
    let paused = database
        .find_ride(ride)
        .unwrap()
        .unwrap()
        .moving_time_summary_at(MonotonicMilliseconds::new(2_000));
    let later_while_paused = database
        .find_ride(ride)
        .unwrap()
        .unwrap()
        .moving_time_summary_at(MonotonicMilliseconds::new(20_000));
    assert_eq!(
        paused, later_while_paused,
        "pause must close the moving-time interval"
    );

    database
        .transition_at(ride, RideEvent::Resume, 10_000)
        .unwrap();
    let at_resume = database
        .find_ride(ride)
        .unwrap()
        .unwrap()
        .moving_time_summary_at(MonotonicMilliseconds::new(10_000));
    assert_eq!(paused.moving.as_u64(), at_resume.moving.as_u64());
    let after_resume_without_fresh_source = database
        .find_ride(ride)
        .unwrap()
        .unwrap()
        .moving_time_summary_at(MonotonicMilliseconds::new(11_000));
    assert_eq!(
        paused.moving.as_u64(),
        after_resume_without_fresh_source.moving.as_u64()
    );
    assert!(after_resume_without_fresh_source.unknown.as_u64() >= 1_000);
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn lifecycle_results_carry_the_checkpoint_committed_with_the_row() {
    let _guard = test_guard();
    let path = music_test_path();
    let database = RideDatabase::open(&path).unwrap();
    let creation = database
        .create_started_live_ride_with_checkpoint(1_000, 1_000, None)
        .unwrap();
    let ride = creation.ride_id();
    let created_record = database.find_ride(ride).unwrap().unwrap();
    assert_eq!(creation.lifecycle(), RideLifecycleState::Active);
    assert_eq!(
        creation.checkpoint(),
        created_record.moving_time_checkpoint()
    );

    let paused = database
        .transition_at_with_checkpoint(ride, RideEvent::Pause, 2_000)
        .unwrap();
    let paused_record = database.find_ride(ride).unwrap().unwrap();
    assert_eq!(paused.lifecycle(), RideLifecycleState::Paused);
    assert_eq!(paused.checkpoint(), paused_record.moving_time_checkpoint());

    database
        .transition_at(ride, RideEvent::Resume, 3_000)
        .unwrap();
    database
        .transition_at(ride, RideEvent::Stop, 4_000)
        .unwrap();
    let discarded = database
        .transition_at_with_checkpoint(ride, RideEvent::Discard, 5_000)
        .unwrap();
    assert_eq!(discarded.lifecycle(), RideLifecycleState::Discarded);
    assert!(database.find_ride(ride).unwrap().is_none());

    let connection = Connection::open(&path).unwrap();
    let (revision, moving, observed, unknown, cursor): (u64, u64, u64, u64, Option<u64>) =
        connection
            .query_row(
                "SELECT moving_time_revision, moving_time_ms,
                        moving_time_observed_ms, moving_time_unknown_ms,
                        moving_time_cursor_ms
                 FROM rides WHERE id = ?1",
                [ride.uuid().to_string()],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                    ))
                },
            )
            .unwrap();
    let parts = discarded.checkpoint().continuation().state_parts();
    assert_eq!(revision, discarded.checkpoint().revision());
    assert_eq!(moving, parts.moving_milliseconds);
    assert_eq!(observed, parts.observed_milliseconds);
    assert_eq!(unknown, parts.unknown_milliseconds);
    assert_eq!(cursor, parts.cursor_milliseconds);

    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn discarding_a_stopped_complete_moving_time_checkpoint_preserves_closed_totals() {
    let _guard = test_guard();
    let path = music_test_path();
    let database = RideDatabase::open(&path).unwrap();
    let creation = database
        .create_started_live_ride_with_checkpoint(1_000, 1_000, None)
        .unwrap();
    let ride = creation.ride_id();

    for (at_ms, latitude) in [(1_000_u64, 40.0), (2_000, 40.0001)] {
        let sample = LocationSample::new(
            Coordinate::from_degrees(latitude, -105.0).unwrap(),
            at_ms,
            1_700_000_000_000 + at_ms,
            None,
            LocationSource::Live,
        );
        let result = database
            .queue_location_with_moving_time(
                ride,
                sample,
                RideMapSegmentId::new(0),
                RideSegmentStartReason::Initial,
                RouteTelemetryState::GpsOnly,
                moving_time_observation(MovingTimeSource::PhoneGps, Some(8_000), at_ms, at_ms),
                None,
            )
            .unwrap()
            .wait_result()
            .unwrap()
            .unwrap();
        assert_eq!(result.admission(), LocationAdmission::Accepted);
    }

    let stopped = database
        .transition_at_with_checkpoint(ride, RideEvent::Stop, 3_000)
        .unwrap();
    assert_eq!(stopped.lifecycle(), RideLifecycleState::Stopped);
    let stopped_parts = stopped.checkpoint().continuation().state_parts();
    assert_eq!(stopped_parts.availability, MovingTimeAvailability::Complete);
    assert_eq!(stopped_parts.moving_milliseconds, 2_000);
    assert_eq!(stopped_parts.observed_milliseconds, 2_000);
    assert_eq!(stopped_parts.unknown_milliseconds, 0);
    assert_eq!(stopped_parts.cursor_milliseconds, None);

    let discarded = database
        .transition_at_with_checkpoint(ride, RideEvent::Discard, 4_000)
        .unwrap();
    assert_eq!(discarded.lifecycle(), RideLifecycleState::Discarded);
    let discarded_parts = discarded.checkpoint().continuation().state_parts();
    assert_eq!(
        discarded_parts.moving_milliseconds,
        stopped_parts.moving_milliseconds
    );
    assert_eq!(
        discarded_parts.observed_milliseconds,
        stopped_parts.observed_milliseconds
    );
    assert_eq!(
        discarded_parts.unknown_milliseconds,
        stopped_parts.unknown_milliseconds
    );
    assert_eq!(discarded_parts.cursor_milliseconds, None);
    assert_eq!(
        discarded_parts.availability,
        MovingTimeAvailability::Complete
    );

    let connection = Connection::open(&path).unwrap();
    let (state, moving, observed, unknown, cursor, availability): (
        String,
        u64,
        u64,
        u64,
        Option<u64>,
        String,
    ) = connection
        .query_row(
            "SELECT state, moving_time_ms, moving_time_observed_ms,
                    moving_time_unknown_ms, moving_time_cursor_ms,
                    moving_time_availability
             FROM rides WHERE id = ?1",
            [ride.uuid().to_string()],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                ))
            },
        )
        .unwrap();
    assert_eq!(state, "discarded");
    assert_eq!(
        (moving, observed, unknown, cursor, availability.as_str()),
        (2_000, 2_000, 0, None, "complete")
    );

    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn recovered_ride_replacement_returns_its_transaction_checkpoint() {
    let _guard = test_guard();
    let path = music_test_path();
    let database = RideDatabase::open(&path).unwrap();
    let ride = database
        .create_started_live_ride(1_000, 1_000, Some("wheel-a"))
        .unwrap();
    database
        .transition_at(ride, RideEvent::Interrupt, 2_000)
        .unwrap();

    let replacement = database
        .settle_recovered_ride_with_checkpoint(ride, false, 3_000, 3_000, Some("wheel-b"))
        .unwrap()
        .unwrap();
    let replacement_record = database.find_ride(replacement.ride_id()).unwrap().unwrap();
    assert_eq!(replacement.lifecycle(), RideLifecycleState::Active);
    assert_eq!(
        replacement.checkpoint(),
        replacement_record.moving_time_checkpoint()
    );

    let no_replacement = database
        .create_started_live_ride(4_000, 4_000, Some("wheel-c"))
        .unwrap();
    database
        .transition_at(no_replacement, RideEvent::Interrupt, 5_000)
        .unwrap();
    assert_eq!(
        database
            .settle_recovered_ride(no_replacement, false, 6_000, 6_000, None)
            .unwrap(),
        None,
        "the legacy result is reserved for a newly created replacement"
    );

    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn moving_time_restore_clears_open_epoch_without_changing_plain_reads() {
    let _guard = test_guard();
    let path = music_test_path();
    let database = RideDatabase::open(&path).unwrap();
    let ride = database
        .create_started_live_ride(1_000, 1_000, Some("wheel-a"))
        .unwrap();
    for at in [1_000, 2_000] {
        database
            .update_ride_map_metadata_with_moving_time(
                ride,
                Some("wheel-a"),
                Some("wheel-a"),
                Some(at),
                Some(at),
                Some(moving_time_wheel_motion(at)),
                Some(moving_time_observation(
                    MovingTimeSource::Vehicle,
                    Some(1_000),
                    at,
                    at,
                )),
            )
            .unwrap();
    }
    let before = database.find_ride(ride).unwrap().unwrap();
    let before_revision = before.moving_time_checkpoint().revision();
    let before_total = before
        .moving_time_summary_at(MonotonicMilliseconds::new(2_000))
        .moving
        .as_u64();
    database.shutdown().unwrap();

    let reopened = RideDatabase::open(&path).unwrap();
    let first_plain_read = reopened.find_ride(ride).unwrap().unwrap();
    let second_plain_read = reopened.find_ride(ride).unwrap().unwrap();
    assert_eq!(
        first_plain_read.moving_time_checkpoint().revision(),
        second_plain_read.moving_time_checkpoint().revision(),
        "plain history reads must not reset or revise the continuation"
    );
    let snapshot = reopened
        .queue_restore_snapshot()
        .unwrap()
        .wait_result()
        .unwrap();
    let restored = snapshot.ride().unwrap();
    let parts = restored
        .moving_time_checkpoint()
        .continuation()
        .state_parts();
    assert_eq!(
        restored.moving_time_checkpoint().revision(),
        before_revision + 1
    );
    assert_eq!(parts.moving_milliseconds, before_total);
    assert_eq!(parts.cursor_milliseconds, None);
    assert_eq!(parts.vehicle, None);
    assert_eq!(parts.phone_gps, None);
    assert_eq!(parts.availability, MovingTimeAvailability::Partial);
    reopened.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn moving_time_active_disconnect_closes_old_source_epoch() {
    let _guard = test_guard();
    let path = music_test_path();
    let database = RideDatabase::open(&path).unwrap();
    let ride = database
        .create_started_live_ride(1_000, 1_000, Some("wheel-a"))
        .unwrap();
    for at in [1_000, 2_000] {
        database
            .update_ride_map_metadata_with_moving_time(
                ride,
                Some("wheel-a"),
                Some("wheel-a"),
                Some(at),
                Some(at),
                Some(moving_time_wheel_motion(at)),
                Some(moving_time_observation(
                    MovingTimeSource::Vehicle,
                    Some(1_000),
                    at,
                    at,
                )),
            )
            .unwrap();
    }
    database
        .transition_at(ride, RideEvent::Interrupt, 2_000)
        .unwrap();
    database
        .transition_at(ride, RideEvent::Resume, 10_000)
        .unwrap();
    let after_reconnect = database
        .find_ride(ride)
        .unwrap()
        .unwrap()
        .moving_time_summary_at(MonotonicMilliseconds::new(11_000));
    assert_eq!(after_reconnect.moving.as_u64(), 1_000);
    assert!(after_reconnect.unknown.as_u64() >= 1_000);
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn moving_time_expired_recovery_uses_last_point_prefix() {
    let _guard = test_guard();
    let path = music_test_path();
    let database = RideDatabase::open(&path).unwrap();
    let ride_with_prefix = database
        .create_started_live_ride(1_000, 1_000, Some("wheel-a"))
        .unwrap();
    for at in [1_000, 2_000] {
        database
            .update_ride_map_metadata_with_moving_time(
                ride_with_prefix,
                Some("wheel-a"),
                Some("wheel-a"),
                Some(at),
                Some(at),
                Some(moving_time_wheel_motion(at)),
                Some(moving_time_observation(
                    MovingTimeSource::Vehicle,
                    Some(1_000),
                    at,
                    at,
                )),
            )
            .unwrap();
    }
    let point = LocationSample::new(
        Coordinate::from_degrees(40.0, -105.0).unwrap(),
        2_000,
        1_700_000_002_000,
        None,
        LocationSource::Live,
    );
    let result = database
        .queue_location_with_moving_time(
            ride_with_prefix,
            point,
            RideMapSegmentId::new(0),
            RideSegmentStartReason::Initial,
            RouteTelemetryState::GpsOnly,
            moving_time_observation(MovingTimeSource::PhoneGps, Some(0), 2_000, 2_000),
            None,
        )
        .unwrap()
        .wait_result()
        .unwrap()
        .unwrap();
    assert_eq!(result.admission(), LocationAdmission::Accepted);
    assert_eq!(
        database
            .find_ride(ride_with_prefix)
            .unwrap()
            .unwrap()
            .last_recorded_point_moving_time()
            .moving
            .as_u64(),
        1_000
    );
    database
        .transition_at(ride_with_prefix, RideEvent::Interrupt, 3_000)
        .unwrap();
    database
        .settle_recovered_ride(ride_with_prefix, false, 4_000, 4_000, None)
        .unwrap();
    let settled_prefix = database.find_ride(ride_with_prefix).unwrap().unwrap();
    assert_eq!(
        settled_prefix
            .moving_time_checkpoint()
            .continuation()
            .state_parts()
            .moving_milliseconds,
        1_000
    );
    assert_eq!(
        settled_prefix.elapsed_time(),
        cutout_ride_maps::ElapsedTimeSummary::Complete {
            duration: cutout_ride_maps::ElapsedTimeMilliseconds::new(1_000),
        }
    );
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn elapsed_time_start_uses_the_validated_lifecycle_watermark() {
    let _guard = test_guard();
    let path = music_test_path();
    let database = RideDatabase::open(&path).unwrap();
    let ride = database
        .create_ride_with_monotonic_start(RideSource::Live, 1_700_000_000_000, Some(1_000))
        .unwrap();
    database.transition_at(ride, RideEvent::Start, 500).unwrap();
    assert_eq!(
        database
            .find_ride(ride)
            .unwrap()
            .unwrap()
            .elapsed_time_summary_at(MonotonicMilliseconds::new(1_000)),
        cutout_ride_maps::ElapsedTimeSummary::Complete {
            duration: cutout_ride_maps::ElapsedTimeMilliseconds::new(0)
        }
    );
    database
        .transition_at(ride, RideEvent::Stop, 1_010)
        .unwrap();
    assert_eq!(
        database.find_ride(ride).unwrap().unwrap().elapsed_time(),
        cutout_ride_maps::ElapsedTimeSummary::Complete {
            duration: cutout_ride_maps::ElapsedTimeMilliseconds::new(10)
        }
    );
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn elapsed_time_counts_pause_and_projects_without_writes() {
    let _guard = test_guard();
    let path = music_test_path();
    let database = RideDatabase::open(&path).unwrap();
    let ride = database.create_started_live_ride(0, 0, None).unwrap();
    database.transition_at(ride, RideEvent::Pause, 60).unwrap();
    database
        .transition_at(ride, RideEvent::Resume, 180)
        .unwrap();
    let before = database.find_ride(ride).unwrap().unwrap();
    let revision = before.moving_time_checkpoint().revision();
    assert_eq!(
        before.elapsed_time_summary_at(MonotonicMilliseconds::new(240)),
        cutout_ride_maps::ElapsedTimeSummary::Complete {
            duration: cutout_ride_maps::ElapsedTimeMilliseconds::new(240),
        }
    );
    let after = database.find_ride(ride).unwrap().unwrap();
    assert_eq!(after.moving_time_checkpoint().revision(), revision);
    assert_eq!(
        after.elapsed_time_summary_at(MonotonicMilliseconds::new(240)),
        before.elapsed_time_summary_at(MonotonicMilliseconds::new(240))
    );
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn elapsed_time_counts_same_process_interruption_and_freezes_on_save() {
    let _guard = test_guard();
    let path = music_test_path();
    let database = RideDatabase::open(&path).unwrap();
    let ride = database.create_started_live_ride(0, 0, None).unwrap();
    database
        .transition_at(ride, RideEvent::Interrupt, 60)
        .unwrap();
    database
        .transition_at(ride, RideEvent::Resume, 180)
        .unwrap();
    database.transition_at(ride, RideEvent::Stop, 240).unwrap();
    database
        .transition_at(ride, RideEvent::Save, 1_000)
        .unwrap();
    assert_eq!(
        database.find_ride(ride).unwrap().unwrap().elapsed_time(),
        cutout_ride_maps::ElapsedTimeSummary::Complete {
            duration: cutout_ride_maps::ElapsedTimeMilliseconds::new(240),
        }
    );
    database.shutdown().unwrap();

    let reopened = RideDatabase::open(&path).unwrap();
    assert_eq!(
        reopened.find_ride(ride).unwrap().unwrap().elapsed_time(),
        cutout_ride_maps::ElapsedTimeSummary::Complete {
            duration: cutout_ride_maps::ElapsedTimeMilliseconds::new(240),
        }
    );
    reopened.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn elapsed_time_point_receipt_advances_without_moving_evidence() {
    let _guard = test_guard();
    let path = music_test_path();
    let database = RideDatabase::open(&path).unwrap();
    let ride = database
        .create_started_live_ride(1_000, 1_000, None)
        .unwrap();
    let sample = LocationSample::new(
        Coordinate::from_degrees(40.0, -105.0).unwrap(),
        1_060,
        1_700_000_000_060,
        None,
        LocationSource::Live,
    );
    database
        .queue_location(
            ride,
            sample,
            RideMapSegmentId::new(0),
            RideSegmentStartReason::Initial,
            RouteTelemetryState::GpsOnly,
        )
        .unwrap()
        .wait_result()
        .unwrap()
        .unwrap();
    let record = database.find_ride(ride).unwrap().unwrap();
    assert_eq!(
        record.last_recorded_point_elapsed_time(),
        cutout_ride_maps::ElapsedTimeSummary::Complete {
            duration: cutout_ride_maps::ElapsedTimeMilliseconds::new(60),
        }
    );
    assert_eq!(
        record.elapsed_time_summary_at(MonotonicMilliseconds::new(1_060)),
        record.last_recorded_point_elapsed_time()
    );
    assert_eq!(record.moving_time_checkpoint().revision(), 1);
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn elapsed_time_restart_marks_prefix_partial_without_counting_unknown_gap() {
    let _guard = test_guard();
    let path = music_test_path();
    let database = RideDatabase::open(&path).unwrap();
    let ride = database.create_started_live_ride(0, 0, None).unwrap();
    let first_point = LocationSample::new(
        Coordinate::from_degrees(40.0, -105.0).unwrap(),
        60,
        1_700_000_000_060,
        None,
        LocationSource::Live,
    );
    database
        .queue_location(
            ride,
            first_point,
            RideMapSegmentId::new(0),
            RideSegmentStartReason::Initial,
            RouteTelemetryState::GpsOnly,
        )
        .unwrap()
        .wait_result()
        .unwrap()
        .unwrap();
    database
        .queue_restore_snapshot()
        .unwrap()
        .wait_result()
        .unwrap();
    assert_eq!(
        database.find_ride(ride).unwrap().unwrap().elapsed_time(),
        cutout_ride_maps::ElapsedTimeSummary::Partial {
            duration: cutout_ride_maps::ElapsedTimeMilliseconds::new(60),
        }
    );
    let resumed_point = LocationSample::new(
        Coordinate::from_degrees(40.0001, -105.0).unwrap(),
        1_000,
        1_700_000_001_000,
        None,
        LocationSource::Live,
    );
    database
        .queue_location(
            ride,
            resumed_point,
            RideMapSegmentId::new(0),
            RideSegmentStartReason::Initial,
            RouteTelemetryState::GpsOnly,
        )
        .unwrap()
        .wait_result()
        .unwrap()
        .unwrap();
    assert_eq!(
        database
            .find_ride(ride)
            .unwrap()
            .unwrap()
            .elapsed_time_summary_at(MonotonicMilliseconds::new(1_060)),
        cutout_ride_maps::ElapsedTimeSummary::Partial {
            duration: cutout_ride_maps::ElapsedTimeMilliseconds::new(120),
        }
    );
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn restored_pause_reopens_elapsed_epoch_at_fresh_metadata_receipt() {
    let _guard = test_guard();
    let path = music_test_path();
    let database = RideDatabase::open(&path).unwrap();
    let ride = database.create_started_live_ride(0, 0, None).unwrap();
    database.transition_at(ride, RideEvent::Pause, 60).unwrap();
    database
        .queue_restore_snapshot()
        .unwrap()
        .wait_result()
        .unwrap();
    database
        .update_ride_map_metadata_with_moving_time(ride, None, None, None, Some(1_000), None, None)
        .unwrap();
    assert_eq!(
        database
            .find_ride(ride)
            .unwrap()
            .unwrap()
            .elapsed_time_summary_at(MonotonicMilliseconds::new(1_060)),
        cutout_ride_maps::ElapsedTimeSummary::Partial {
            duration: cutout_ride_maps::ElapsedTimeMilliseconds::new(120),
        }
    );
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn moving_time_expired_recovery_is_unavailable_without_reconstructible_prefix() {
    let _guard = test_guard();
    let path = music_test_path();
    let database = RideDatabase::open(&path).unwrap();
    let ride_without_prefix = database
        .create_started_live_ride(10_000, 10_000, Some("wheel-b"))
        .unwrap();
    database
        .update_ride_map_metadata_with_moving_time(
            ride_without_prefix,
            Some("wheel-b"),
            Some("wheel-b"),
            Some(12_000),
            Some(12_000),
            Some(moving_time_wheel_motion(12_000)),
            Some(moving_time_observation(
                MovingTimeSource::Vehicle,
                Some(1_000),
                12_000,
                12_000,
            )),
        )
        .unwrap();
    let older_point = LocationSample::new(
        Coordinate::from_degrees(40.0, -105.0).unwrap(),
        11_000,
        1_700_000_011_000,
        None,
        LocationSource::Live,
    );
    let result = database
        .queue_location_with_moving_time(
            ride_without_prefix,
            older_point,
            RideMapSegmentId::new(0),
            RideSegmentStartReason::Initial,
            RouteTelemetryState::GpsOnly,
            moving_time_observation(MovingTimeSource::PhoneGps, Some(0), 11_000, 12_000),
            None,
        )
        .unwrap()
        .wait_result()
        .unwrap()
        .unwrap();
    assert_eq!(result.admission(), LocationAdmission::Accepted);
    assert_eq!(
        database
            .find_ride(ride_without_prefix)
            .unwrap()
            .unwrap()
            .last_recorded_point_elapsed_time(),
        cutout_ride_maps::ElapsedTimeSummary::Unavailable
    );
    assert_eq!(
        database
            .find_ride(ride_without_prefix)
            .unwrap()
            .unwrap()
            .last_recorded_point_moving_time()
            .availability,
        MovingTimeAvailability::Unavailable
    );
    database
        .transition_at(ride_without_prefix, RideEvent::Interrupt, 13_000)
        .unwrap();
    database
        .settle_recovered_ride(ride_without_prefix, false, 14_000, 14_000, None)
        .unwrap();
    let unavailable = database.find_ride(ride_without_prefix).unwrap().unwrap();
    assert_eq!(
        unavailable
            .moving_time_checkpoint()
            .continuation()
            .state_parts()
            .availability,
        MovingTimeAvailability::Unavailable
    );
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn moving_time_location_and_checkpoint_roll_back_together_then_retry_once() {
    let _guard = test_guard();
    let path = music_test_path();
    let database = RideDatabase::open(&path).unwrap();
    let ride = database
        .create_started_live_ride(1_000, 1_000, None)
        .unwrap();
    let observer = Connection::open(&path).unwrap();
    observer
        .execute_batch(
            "CREATE TRIGGER reject_moving_time_checkpoint
             BEFORE UPDATE OF moving_time_revision ON rides
             BEGIN SELECT RAISE(ABORT, 'injected moving-time commit failure'); END;",
        )
        .unwrap();
    let sample = LocationSample::new(
        Coordinate::from_degrees(40.0, -105.0).unwrap(),
        1_000,
        1_700_000_000_000,
        None,
        LocationSource::Live,
    );
    let failed = database
        .queue_location_with_moving_time(
            ride,
            sample,
            RideMapSegmentId::new(0),
            RideSegmentStartReason::Initial,
            RouteTelemetryState::GpsOnly,
            moving_time_observation(MovingTimeSource::PhoneGps, Some(1_000), 1_000, 1_000),
            None,
        )
        .unwrap()
        .wait_result()
        .unwrap();
    assert!(failed.is_err());
    let unchanged = database.find_ride(ride).unwrap().unwrap();
    assert_eq!(unchanged.summary().point_count().as_u64(), 0);
    assert_eq!(unchanged.moving_time_checkpoint().revision(), 0);
    assert_eq!(
        unchanged
            .moving_time_checkpoint()
            .elapsed_time_continuation(),
        cutout_ride_maps::ElapsedTimeContinuation::started(MonotonicMilliseconds::new(1_000))
    );
    assert_eq!(
        unchanged.last_recorded_point_elapsed_time(),
        cutout_ride_maps::ElapsedTimeSummary::Unavailable
    );
    observer
        .execute_batch("DROP TRIGGER reject_moving_time_checkpoint;")
        .unwrap();

    let accepted = database
        .queue_location_with_moving_time(
            ride,
            sample,
            RideMapSegmentId::new(0),
            RideSegmentStartReason::Initial,
            RouteTelemetryState::GpsOnly,
            moving_time_observation(MovingTimeSource::PhoneGps, Some(1_000), 1_000, 1_000),
            None,
        )
        .unwrap()
        .wait_result()
        .unwrap()
        .unwrap();
    assert_eq!(accepted.admission(), LocationAdmission::Accepted);
    assert_eq!(accepted.moving_time_checkpoint().revision(), 1);
    assert_eq!(
        accepted
            .moving_time_checkpoint()
            .elapsed_time_at(MonotonicMilliseconds::new(1_000)),
        cutout_ride_maps::ElapsedTimeSummary::Complete {
            duration: cutout_ride_maps::ElapsedTimeMilliseconds::new(0),
        }
    );
    let point_elapsed: Option<u64> = observer
        .query_row(
            "SELECT last_recorded_point_elapsed_time_ms FROM rides WHERE id = ?1",
            [ride.uuid().to_string()],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(point_elapsed, Some(0));
    let final_point_count: u64 = observer
        .query_row(
            "SELECT point_count FROM rides WHERE id = ?1",
            [ride.uuid().to_string()],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(final_point_count, 1);
    drop(observer);
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn moving_time_cached_wheel_replay_does_not_refresh_original_expiry() {
    let _guard = test_guard();
    let path = music_test_path();
    let database = RideDatabase::open(&path).unwrap();
    let ride = database
        .create_started_live_ride(1_000, 1_000, Some("wheel-a"))
        .unwrap();
    database
        .update_ride_map_metadata_with_moving_time(
            ride,
            Some("wheel-a"),
            Some("wheel-a"),
            Some(1_000),
            Some(1_000),
            Some(moving_time_wheel_motion(1_000)),
            Some(moving_time_observation(
                MovingTimeSource::Vehicle,
                Some(1_000),
                1_000,
                1_000,
            )),
        )
        .unwrap();

    let first = LocationSample::new(
        Coordinate::from_degrees(40.0, -105.0).unwrap(),
        2_000,
        1_700_000_002_000,
        None,
        LocationSource::Live,
    );
    let first_result = database
        .queue_location_with_moving_time(
            ride,
            first,
            RideMapSegmentId::new(0),
            RideSegmentStartReason::Initial,
            RouteTelemetryState::GpsOnly,
            moving_time_observation(MovingTimeSource::PhoneGps, Some(0), 2_000, 2_000),
            Some(moving_time_observation(
                MovingTimeSource::Vehicle,
                Some(1_000),
                1_000,
                2_000,
            )),
        )
        .unwrap()
        .wait_result()
        .unwrap()
        .unwrap();
    assert_eq!(first_result.admission(), LocationAdmission::Accepted);

    let second = LocationSample::new(
        Coordinate::from_degrees(40.000_001, -105.0).unwrap(),
        2_500,
        1_700_000_002_500,
        None,
        LocationSource::Live,
    );
    let second_result = database
        .queue_location_with_moving_time(
            ride,
            second,
            RideMapSegmentId::new(0),
            RideSegmentStartReason::Initial,
            RouteTelemetryState::GpsOnly,
            moving_time_observation(MovingTimeSource::PhoneGps, None, 2_500, 2_500),
            Some(moving_time_observation(
                MovingTimeSource::Vehicle,
                Some(1_000),
                1_000,
                2_500,
            )),
        )
        .unwrap()
        .wait_result()
        .unwrap()
        .unwrap();
    assert_eq!(second_result.admission(), LocationAdmission::Accepted);
    let checkpoint = second_result.moving_time_checkpoint();
    let parts = checkpoint.continuation().state_parts();
    assert_eq!(parts.vehicle.unwrap().source_at_milliseconds, 1_000);
    assert_eq!(
        checkpoint
            .projected_at(MonotonicMilliseconds::new(5_000))
            .moving
            .as_u64(),
        2_000,
        "replaying the cached wheel sample must not extend its two-second source expiry"
    );

    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn moving_time_paired_observations_require_a_shared_receipt() {
    let _guard = test_guard();
    let path = music_test_path();
    let database = RideDatabase::open(&path).unwrap();
    let ride = database
        .create_started_live_ride(1_000, 1_000, Some("wheel-a"))
        .unwrap();
    let mismatched_receipt = database.queue_location_with_moving_time(
        ride,
        LocationSample::new(
            Coordinate::from_degrees(40.0, -105.0).unwrap(),
            3_000,
            1_700_000_003_000,
            None,
            LocationSource::Live,
        ),
        RideMapSegmentId::new(0),
        RideSegmentStartReason::Initial,
        RouteTelemetryState::GpsOnly,
        moving_time_observation(MovingTimeSource::PhoneGps, None, 3_000, 3_000),
        Some(moving_time_observation(
            MovingTimeSource::Vehicle,
            Some(1_000),
            2_000,
            2_999,
        )),
    );
    assert!(mismatched_receipt.is_err());
    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn verified_connection_generation_boundary_clears_cached_wheel_freshness() {
    let _guard = test_guard();
    let path = music_test_path();
    let database = RideDatabase::open(&path).unwrap();
    database
        .remember_selected_device("wheel-a", None, 1_000)
        .unwrap();
    let ride = database
        .create_started_live_ride(1_000, 1_000, Some("wheel-a"))
        .unwrap();
    database
        .update_ride_map_metadata_with_moving_time(
            ride,
            Some("wheel-a"),
            Some("wheel-a"),
            Some(1_000),
            Some(1_500),
            Some(moving_time_wheel_motion(1_500)),
            Some(moving_time_observation(
                MovingTimeSource::Vehicle,
                Some(1_000),
                1_500,
                1_500,
            )),
        )
        .unwrap();

    let before = database.find_ride(ride).unwrap().unwrap();
    let expected_at_boundary = before
        .moving_time_checkpoint()
        .projected_at(MonotonicMilliseconds::new(2_000));
    let pending = database
        .queue_verified_connection_admission(
            "wheel-a",
            2_000,
            Vec::new(),
            Some(VerifiedConnectionRideMetadata {
                target: VerifiedConnectionRideTarget::Existing(ride),
                candidate_vehicle: Some("wheel-a".to_owned()),
                associated_vehicle: Some("wheel-a".to_owned()),
                associated_at_ms: Some(2_000),
                last_telemetry_at_ms: Some(2_000),
                moving_time_source_boundary_at_ms: Some(2_000),
            }),
            None,
        )
        .unwrap();
    let admission = pending.wait_result().unwrap();

    let after = database.find_ride(ride).unwrap().unwrap();
    let committed = admission
        .committed_ride_checkpoint
        .expect("the metadata transaction returns its committed ride checkpoint");
    assert_eq!(committed.ride_id(), ride);
    assert_eq!(committed.checkpoint(), after.moving_time_checkpoint());
    assert!(after.moving_time_checkpoint().revision() > before.moving_time_checkpoint().revision());
    assert_eq!(
        after
            .moving_time_checkpoint()
            .projected_at(MonotonicMilliseconds::new(2_000))
            .moving
            .as_u64(),
        expected_at_boundary.moving.as_u64()
    );
    assert_eq!(
        after
            .moving_time_checkpoint()
            .projected_at(MonotonicMilliseconds::new(4_000))
            .moving
            .as_u64(),
        expected_at_boundary.moving.as_u64(),
        "the new connection generation must not inherit old wheel freshness"
    );

    database.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn malformed_moving_time_source_pairs_fail_closed_on_fresh_and_migrated_reads() {
    let _guard = test_guard();
    for (migrated, speed_column) in [
        (false, "moving_time_phone_speed_mm_s"),
        (false, "moving_time_vehicle_speed_mm_s"),
        (true, "moving_time_phone_speed_mm_s"),
        (true, "moving_time_vehicle_speed_mm_s"),
    ] {
        let path = music_test_path();
        let database = RideDatabase::open(&path).unwrap();
        let ride = database
            .create_started_live_ride(1_000, 1_000, Some("wheel-a"))
            .unwrap();
        database
            .transition_at(ride, RideEvent::Stop, 2_000)
            .unwrap();
        database.shutdown().unwrap();

        let connection = Connection::open(&path).unwrap();
        connection
            .pragma_update(None, "ignore_check_constraints", "ON")
            .unwrap();
        connection
            .execute(
                &format!("UPDATE rides SET {speed_column} = 500 WHERE id = ?1"),
                [ride.uuid().to_string()],
            )
            .unwrap();
        if migrated {
            connection
                .pragma_update(None, "user_version", 41_i64)
                .unwrap();
        }
        drop(connection);

        let reopened = RideDatabase::open(&path).unwrap();
        assert!(
            reopened.find_ride(ride).is_err(),
            "a mismatched {speed_column}/source pair must fail hydration (migrated={migrated})"
        );
        reopened.shutdown().unwrap();
        let _ = std::fs::remove_file(path);
    }
}

#[test]
fn battery_current_snapshot_versions_survive_storage_without_relabeling() {
    let _guard = test_guard();
    let path = music_test_path();
    let database = RideDatabase::open(&path).expect("database opens");
    let capture_id = database.begin_live_capture(b"{}".to_vec(), 0).unwrap();
    let snapshots = [
        (
            1_u16,
            r#"{"battery_current":{"value":{"value":-2000},"source":"reported"}}"#,
        ),
        (
            2_u16,
            r#"{"battery_current":{"value":{"unknown":{"milliamps":2000}},"source":"reported"}}"#,
        ),
        (
            2_u16,
            r#"{"battery_current":{"value":{"in":{"milliamps":2000}},"source":"reported"}}"#,
        ),
    ];
    for (index, (version, json)) in snapshots.iter().enumerate() {
        let at = index as u64 + 1;
        let record = PevcapRecord::inbound_notification(
            MonotonicTimestamp::new(at),
            GattChannel::from_bytes([0x11; 16]),
            GattChannel::from_bytes([0x22; 16]),
            vec![0xff, 0xf0],
        )
        .with_semantic_telemetry(cutout_core::PevcapSemanticTelemetry {
            observed_at_ms: Some(MonotonicTimestamp::new(at)),
            provenance: cutout_core::PevcapTelemetryProvenance::LiveSession,
            snapshot_schema_version: *version,
            library_version: "current-direction-test".into(),
            snapshot_json: (*json).into(),
        });
        let payload = record.to_jsonl_line().unwrap().into_bytes();
        database
            .append_live_capture_record(capture_id, record, payload)
            .unwrap();
    }
    database.finish_live_capture(capture_id, 10).unwrap();
    database.shutdown().unwrap();
    let connection = Connection::open(&path).unwrap();
    let canonical_projection_rows: u64 = connection
        .query_row(
            "SELECT COUNT(*) FROM live_capture_ble_semantic_telemetry WHERE capture_id = ?1",
            [capture_id.to_string()],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(canonical_projection_rows, 0);
    connection
        .execute(
            "INSERT INTO live_capture_ble_semantic_telemetry
                (capture_id, sequence, observed_at_ms, provenance,
                 snapshot_schema_version, library_version, snapshot_json)
             VALUES (?1, 0, 99, 'replay', 9, 'legacy-independent-override', '{\"legacy\":true}')",
            [capture_id.to_string()],
        )
        .unwrap();
    drop(connection);
    let reopened = RideDatabase::open(&path).unwrap();
    let restored = reopened
        .live_capture(capture_id, QueryLimit::new(10).unwrap())
        .unwrap();
    assert_eq!(restored.events.len(), 3);
    for (event, (version, json)) in restored.events.iter().zip(snapshots) {
        assert_snapshot_record_and_projection(&reopened, capture_id, event, version, json);
    }
    reopened.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn semantic_snapshot_byte_bound_is_enforced_before_public_append_and_roundtrips_at_limit() {
    let _guard = test_guard();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("semantic-snapshot-limit.sqlite");
    let mut database = RideDatabase::open(&path).unwrap();
    let capture_id = database.begin_live_capture(b"{}".to_vec(), 0).unwrap();
    let channel = GattChannel::from_bytes([0x11; 16]);
    let oversized_json = format!("{{\"v\":\"{}a\"}}", "é".repeat(32_764));
    assert_eq!(oversized_json.len(), 65_537);
    let oversized =
        PevcapRecord::inbound_notification(MonotonicTimestamp::new(1), channel, channel, vec![1])
            .with_semantic_telemetry(cutout_core::PevcapSemanticTelemetry {
                observed_at_ms: Some(MonotonicTimestamp::new(1)),
                provenance: cutout_core::PevcapTelemetryProvenance::LiveSession,
                snapshot_schema_version: 1,
                library_version: "limit-test".into(),
                snapshot_json: oversized_json,
            });
    let small_event = br#"{"kind":"record","record":{}}"#.to_vec();
    let error = database
        .append_live_capture_record(capture_id, oversized, small_event.clone())
        .expect_err("an unreadable oversized independent projection must be rejected");
    assert!(matches!(
        error,
        StorageError::PevcapLimitExceeded {
            resource: "semantic telemetry bytes",
            limit: 65_536,
            actual: 65_537,
        }
    ));
    let unchanged = database
        .live_capture(capture_id, QueryLimit::new(2).unwrap())
        .unwrap();
    assert_eq!(unchanged.next_sequence, 0);
    assert_eq!(unchanged.events.len(), 0);
    database.shutdown().unwrap();
    let observer = Connection::open(&path).unwrap();
    let (stored_bytes, event_rows, ble_rows, semantic_rows): (u64, u64, u64, u64) = observer
        .query_row(
            "SELECT stored_bytes,
                    (SELECT COUNT(*) FROM live_capture_events WHERE capture_id = ?1),
                    (SELECT COUNT(*) FROM live_capture_ble_observations WHERE capture_id = ?1),
                    (SELECT COUNT(*) FROM live_capture_ble_semantic_telemetry WHERE capture_id = ?1)
             FROM live_capture_sessions WHERE capture_id = ?1",
            [capture_id.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .unwrap();
    assert_eq!(
        (stored_bytes, event_rows, ble_rows, semantic_rows),
        (2, 0, 0, 0)
    );
    drop(observer);
    database = RideDatabase::open(&path).unwrap();
    let capture_id = database.begin_live_capture(b"{}".to_vec(), 0).unwrap();

    let exact_json = format!("{{\"v\":\"{}\"}}", "é".repeat(32_764));
    assert_eq!(exact_json.len(), 65_536);
    let exact =
        PevcapRecord::inbound_notification(MonotonicTimestamp::new(2), channel, channel, vec![2])
            .with_semantic_telemetry(cutout_core::PevcapSemanticTelemetry {
                observed_at_ms: Some(MonotonicTimestamp::new(2)),
                provenance: cutout_core::PevcapTelemetryProvenance::Replay,
                snapshot_schema_version: 1,
                library_version: "limit-test".into(),
                snapshot_json: exact_json.clone(),
            });
    assert_eq!(
        database
            .append_live_capture_record(capture_id, exact, small_event)
            .unwrap(),
        0
    );
    assert_eq!(
        database
            .live_capture_semantic_telemetry(capture_id, 0)
            .unwrap()
            .unwrap()
            .snapshot_json,
        exact_json
    );
    database.shutdown().unwrap();
}

fn assert_snapshot_record_and_projection(
    database: &RideDatabase,
    capture_id: LiveCaptureId,
    event: &crate::LiveCaptureEvent,
    version: u16,
    json: &str,
) {
    let decoded: serde_json::Value = serde_json::from_slice(&event.payload).unwrap();
    assert_eq!(
        decoded["record"]["semantic_telemetry"]["snapshot_schema_version"],
        version
    );
    assert_eq!(
        decoded["record"]["semantic_telemetry"]["snapshot_json"],
        json
    );
    let telemetry = database
        .live_capture_semantic_telemetry(capture_id, event.sequence)
        .unwrap()
        .expect("canonical event retains semantic telemetry");
    if event.sequence == 0 {
        assert_eq!(telemetry.snapshot_schema_version, 9);
        assert_eq!(telemetry.library_version, "legacy-independent-override");
        assert_eq!(telemetry.snapshot_json, r#"{"legacy":true}"#);
        assert_eq!(telemetry.observed_at_ms.unwrap().get(), 99);
        assert_eq!(
            telemetry.provenance,
            cutout_core::PevcapTelemetryProvenance::Replay
        );
    } else {
        assert_eq!(telemetry.snapshot_schema_version, version);
        assert_eq!(telemetry.library_version, "current-direction-test");
        assert_eq!(telemetry.snapshot_json, json);
        assert_eq!(
            telemetry.observed_at_ms.unwrap().get(),
            event.receipt_monotonic_ms
        );
        assert_eq!(
            telemetry.provenance,
            cutout_core::PevcapTelemetryProvenance::LiveSession
        );
    }
}

#[test]
fn reopening_legacy_capture_removes_only_its_redundant_semantic_projection() {
    let _guard = test_guard();
    let path = music_test_path();
    let database = RideDatabase::open(&path).expect("database opens");
    let capture_id = database.begin_live_capture(b"{}".to_vec(), 0).unwrap();
    let telemetry = cutout_core::PevcapSemanticTelemetry {
        observed_at_ms: Some(MonotonicTimestamp::new(7)),
        provenance: cutout_core::PevcapTelemetryProvenance::LiveSession,
        snapshot_schema_version: 3,
        library_version: "legacy-normalization-test".into(),
        snapshot_json: r#"{"value":{"mV":52100},"unknown":{"future":true}}"#.into(),
    };
    let record = PevcapRecord::inbound_notification(
        MonotonicTimestamp::new(7),
        GattChannel::from_bytes([0x11; 16]),
        GattChannel::from_bytes([0x22; 16]),
        vec![0xde, 0xad, 0xbe, 0xef],
    )
    .with_semantic_telemetry(telemetry.clone());
    let payload = record.to_jsonl_line().unwrap().into_bytes();
    database
        .append_live_capture_record(capture_id, record, payload.clone())
        .unwrap();
    database.finish_live_capture(capture_id, 8).unwrap();
    database.shutdown().unwrap();

    let connection = Connection::open(&path).unwrap();
    connection
        .execute(
            "INSERT INTO live_capture_ble_semantic_telemetry
                (capture_id, sequence, observed_at_ms, provenance,
                 snapshot_schema_version, library_version, snapshot_json)
             VALUES (?1, 0, 7, 'live_session', 3, 'legacy-normalization-test', ?2)",
            (capture_id.to_string(), &telemetry.snapshot_json),
        )
        .unwrap();
    connection
        .execute_batch("DROP TABLE storage_normalization_progress; PRAGMA user_version = 57;")
        .unwrap();
    drop(connection);

    let reopened = RideDatabase::open(&path).expect("legacy schema upgrades");
    let recovered = reopened
        .live_capture_semantic_telemetry(capture_id, 0)
        .unwrap()
        .expect("semantic snapshot remains available");
    assert_eq!(recovered, telemetry);
    let events = reopened
        .live_capture(capture_id, QueryLimit::new(1).unwrap())
        .unwrap();
    assert_eq!(events.events[0].payload, payload);
    let connection = Connection::open(&path).unwrap();
    let remaining: u64 = connection
        .query_row(
            "SELECT COUNT(*) FROM live_capture_ble_semantic_telemetry WHERE capture_id = ?1",
            [capture_id.to_string()],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(remaining, 0, "the redundant legacy projection is removed");
    drop(connection);
    reopened.shutdown().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn legacy_semantic_normalization_batches_yield_to_database_commands() {
    let _guard = test_guard();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("legacy-normalization-batches.sqlite");
    let database = RideDatabase::open(&path).expect("database opens");
    let capture_id = database.begin_live_capture(b"{}".to_vec(), 0).unwrap();
    let channel = GattChannel::from_bytes([0x33; 16]);
    let snapshot_json = r#"{"unknown":{"future":true},"speed":{"value":1234}}"#;
    for sequence in 0..LEGACY_NORMALIZATION_RECORDS {
        let timestamp = MonotonicTimestamp::new(sequence + 1);
        let semantic = cutout_core::PevcapSemanticTelemetry {
            observed_at_ms: Some(timestamp),
            provenance: cutout_core::PevcapTelemetryProvenance::LiveSession,
            snapshot_schema_version: 9,
            library_version: "normalization-batch-test".into(),
            snapshot_json: snapshot_json.into(),
        };
        let record = PevcapRecord::inbound_notification(
            timestamp,
            channel,
            channel,
            vec![u8::try_from(sequence % 255).unwrap(), 0xa5],
        )
        .with_semantic_telemetry(semantic);
        let payload = record.to_jsonl_line().unwrap().into_bytes();
        database
            .append_live_capture_record(capture_id, record, payload)
            .unwrap();
    }
    database
        .finish_live_capture(capture_id, LEGACY_NORMALIZATION_RECORDS + 1)
        .unwrap();
    database.shutdown().unwrap();

    let connection = Connection::open(&path).unwrap();
    for sequence in 0..LEGACY_NORMALIZATION_RECORDS {
        connection
            .execute(
                "INSERT INTO live_capture_ble_semantic_telemetry
                    (capture_id, sequence, observed_at_ms, provenance,
                     snapshot_schema_version, library_version, snapshot_json)
                 VALUES (?1, ?2, ?3, 'live_session', 9,
                         'normalization-batch-test', ?4)",
                rusqlite::params![
                    capture_id.to_string(),
                    sequence,
                    i64::try_from(sequence + 1).unwrap(),
                    snapshot_json,
                ],
            )
            .unwrap();
    }
    connection
        .execute_batch("DROP TABLE storage_normalization_progress; PRAGMA user_version = 57;")
        .unwrap();
    drop(connection);

    let reopened = RideDatabase::open(&path).expect("legacy schema upgrades");
    // This ordinary worker request must be serviced between bounded normalization batches.
    let page = reopened
        .live_capture(capture_id, QueryLimit::new(1).unwrap())
        .expect("capture queries remain responsive during normalization");
    assert_eq!(page.events.len(), 1);
    assert_eq!(page.events[0].sequence, 0);
    let telemetry = reopened
        .live_capture_semantic_telemetry(capture_id, LEGACY_NORMALIZATION_RECORDS - 1)
        .unwrap()
        .unwrap();
    assert_eq!(telemetry.snapshot_json, snapshot_json);
    let connection = Connection::open(&path).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let remaining = loop {
        let remaining: u64 = connection
            .query_row(
                "SELECT COUNT(*) FROM live_capture_ble_semantic_telemetry WHERE capture_id = ?1",
                [capture_id.to_string()],
                |row| row.get(0),
            )
            .unwrap();
        if remaining == 0 || Instant::now() >= deadline {
            break remaining;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    assert_eq!(remaining, 0, "all batches complete after worker idle time");
    drop(connection);
    reopened.shutdown().unwrap();
}

fn settings_count_capture(encoding: PevcapEncoding, count: usize) -> Vec<u8> {
    let observation: cutout_core::CaptureSettingsObservation = serde_json::from_value(serde_json::json!({
        "capture_id":"776fc772-f8d4-4b15-9100-904222052d0f",
        "profile":{"profile_id":"manual_unknown_device","pev_category":"euc","model":null,"firmware":null,"selection":"manual"},
        "observed_at_ms":5,"recorded_at_ms":30,"source":"manufacturer_app",
        "values":[{"setting_id":"display_brightness","value":{"kind":"entered","value":"125"},"unit":"%","note":"as shown"}],
        "note":null
    })).unwrap();
    let capture = PevcapCapture::new(pevcap_header(), vec![]);
    let mut bytes = capture.encode(encoding).unwrap();
    match encoding {
        PevcapEncoding::Jsonl => {
            let line = observation.to_jsonl_line().unwrap();
            for _ in 0..count {
                bytes.extend_from_slice(line.as_bytes());
                bytes.push(b'\n');
            }
        }
        PevcapEncoding::Binary => {
            // The current empty envelope ends in its zero settings count. Write the
            // input section directly without asking the encoder to emit an invalid count.
            bytes.truncate(bytes.len() - 4);
            bytes.extend_from_slice(&u32::try_from(count).unwrap().to_le_bytes());
            let payload = serde_json::to_vec(&observation).unwrap();
            let length = u32::try_from(payload.len()).unwrap().to_le_bytes();
            for _ in 0..count {
                bytes.extend_from_slice(&length);
                bytes.extend_from_slice(&payload);
            }
        }
    }
    bytes
}

#[test]
fn pevcap_preflight_rejects_excess_settings_before_publication_and_imports_exact_limit() {
    let _guard = test_guard();
    for encoding in [PevcapEncoding::Jsonl, PevcapEncoding::Binary] {
        let directory = tempfile::tempdir().unwrap();
        let database = RideDatabase::open(&directory.path().join("ride.sqlite")).unwrap();
        let limit = cutout_core::MAX_CAPTURE_SETTINGS_OBSERVATIONS;
        let oversized = directory.path().join("oversized.capture");
        std::fs::write(&oversized, settings_count_capture(encoding, limit + 1)).unwrap();
        assert!(matches!(
            database.preflight_pevcap(&oversized, encoding),
            Err(StorageError::PevcapImport(_))
        ));
        assert_eq!(
            database
                .list_pevcap_captures(None, QueryLimit::new(10).unwrap())
                .unwrap()
                .captures,
            []
        );
        assert_eq!(
            database
                .list_rides(None, QueryLimit::new(10).unwrap())
                .unwrap()
                .rides(),
            []
        );
        let source = directory.path().join("exact-limit.capture");
        let original = settings_count_capture(encoding, limit);
        std::fs::write(&source, &original).unwrap();
        let preview = database.preflight_pevcap(&source, encoding).unwrap();
        assert_eq!(preview.outcome(), PevcapImportOutcome::CaptureOnly);
        let receipt = database
            .confirm_pevcap_import(&preview, 1_700_000_001_000)
            .unwrap();
        assert_eq!(receipt.ride_id, None);
        assert_eq!(
            database
                .list_pevcap_captures(None, QueryLimit::new(10).unwrap())
                .unwrap()
                .captures
                .len(),
            1
        );
        let exported = directory.path().join("exported.capture");
        database
            .export_pevcap_capture(&receipt.artifact_digest, &exported)
            .unwrap();
        let retained = std::fs::read(exported).unwrap();
        assert_eq!(retained, original);
        let decoded = PevcapCapture::decode(&retained, encoding).unwrap();
        assert_eq!(decoded.settings_observations.len(), limit);

        database.shutdown().unwrap();
    }
}
