use crate::{RideDatabase, RideHistoryQuery, RideId, RideSource};
use cutout_core::RideHistoryPeriod;
use cutout_ride_maps::{Coordinate, LocationSample, LocationSource};
use rusqlite::Connection;
use tempfile::tempdir;
use uuid::Uuid;

fn sample_at(lat_e7: i32, lon_e7: i32, mono_ms: u64, wall_ms: u64) -> LocationSample {
    let coordinate = Coordinate::from_fixed_parts(lat_e7, lon_e7).unwrap();
    LocationSample::new(
        coordinate,
        mono_ms,
        wall_ms,
        Some(5_000),
        LocationSource::Live,
    )
}

#[test]
fn ride_history_rollup_aggregates_filtered_windows_atomically() {
    let _guard = super::test_guard();
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("rollup.sqlite");
    let db = RideDatabase::open(&db_path).unwrap();

    let now = 1_800_000_000_000_u64;
    let day = 24 * 60 * 60 * 1_000_u64;

    let recent_ride = db
        .create_started_ride_with_monotonic_start(
            RideSource::Live,
            now - 2 * day,
            Some(1_000),
            Some("wheel-a"),
        )
        .unwrap();
    db.append_location(
        recent_ride,
        sample_at(400_000_000, -105_000_000, 1_000, now - 2 * day),
    )
    .unwrap();
    db.append_location(
        recent_ride,
        sample_at(400_001_000, -105_000_000, 3_000, now - 2 * day + 2_000),
    )
    .unwrap();

    let older_ride = db
        .create_started_ride_with_monotonic_start(
            RideSource::Live,
            now - 20 * day,
            Some(1_000),
            Some("wheel-b"),
        )
        .unwrap();
    db.append_location(
        older_ride,
        sample_at(400_000_000, -105_000_000, 1_000, now - 20 * day),
    )
    .unwrap();
    db.append_location(
        older_ride,
        sample_at(400_002_000, -105_000_000, 5_000, now - 20 * day + 4_000),
    )
    .unwrap();

    let seven_days = db
        .ride_history_rollup(
            RideHistoryPeriod::Last7Days,
            now,
            RideHistoryQuery::default(),
        )
        .unwrap();
    assert_eq!(seven_days.ride_count, 1);
    assert_eq!(seven_days.total_duration_ms, 2_000);
    assert!(seven_days.total_distance_mm > 0);

    let all_time = db
        .ride_history_rollup(RideHistoryPeriod::AllTime, now, RideHistoryQuery::default())
        .unwrap();
    assert_eq!(all_time.ride_count, 2);
    assert_eq!(all_time.total_duration_ms, 6_000);
    assert!(all_time.total_distance_mm > seven_days.total_distance_mm);

    // An imported ride with completed_duration_ms and no route points must contribute its duration.
    let imported_ride = db
        .create_started_ride_with_monotonic_start(RideSource::Live, now - day, None, None)
        .unwrap();
    db.shutdown().unwrap();

    {
        let conn = Connection::open(&db_path).unwrap();
        conn.execute(
            "UPDATE rides
                SET state = 'imported', completed_duration_ms = 45000, distance_mm = 300000
              WHERE id = ?1",
            [imported_ride.uuid().to_string()],
        )
        .unwrap();
    }

    let reopened = RideDatabase::open(&db_path).unwrap();
    let with_imported = reopened
        .ride_history_rollup(
            RideHistoryPeriod::Last7Days,
            now,
            RideHistoryQuery::default(),
        )
        .unwrap();
    assert_eq!(with_imported.ride_count, 2);
    assert_eq!(with_imported.total_duration_ms, 47_000);
    reopened.shutdown().unwrap();
}

#[test]
fn project_ride_detail_timeline_handles_missing_cross_boot_and_backward_ntp() {
    let _guard = super::test_guard();
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("timeline.sqlite");
    let db = RideDatabase::open(&db_path).unwrap();

    // Missing ride returns empty timeline with origin 0.
    let missing = db
        .project_ride_detail_timeline(RideId::from_uuid(Uuid::new_v4()), 100)
        .unwrap();
    assert_eq!(missing.timeline.points, Vec::new());
    assert_eq!(missing.origin_wall_clock_ms, 0);

    // Cross-boot ride where created_mono (10_000) <= first_mono (50_000) but wall-clock delta
    // is 1 hour (3_600_000 ms) must anchor to first_wall instead of skewing listening events.
    let created_wall = 1_700_000_000_000_u64;
    let first_wall = created_wall + 3_600_000;
    let cross_boot = db
        .create_started_ride_with_monotonic_start(
            RideSource::Live,
            created_wall,
            Some(10_000),
            None,
        )
        .unwrap();
    db.append_location(
        cross_boot,
        sample_at(400_000_000, -105_000_000, 50_000, first_wall),
    )
    .unwrap();
    db.append_location(
        cross_boot,
        sample_at(400_000_500, -105_000_000, 52_000, first_wall + 2_000),
    )
    .unwrap();
    let cross_boot_projected = db.project_ride_detail_timeline(cross_boot, 100).unwrap();
    assert_eq!(cross_boot_projected.origin_wall_clock_ms, first_wall);
    assert_eq!(cross_boot_projected.timeline.points.len(), 2);
    assert_eq!(cross_boot_projected.timeline.points[0].elapsed_ms, 0);
    assert_eq!(cross_boot_projected.timeline.points[1].elapsed_ms, 2_000);

    // Wall-clock fallback with a backward NTP step (10_000 -> 9_000 -> 11_000):
    // output stays monotonic, clamped step emits no speed, and the next step uses true raw dt (2_000 ms).
    let ntp_ride = db
        .create_started_ride_with_monotonic_start(RideSource::Live, 10_000, None, None)
        .unwrap();
    db.append_location(
        ntp_ride,
        sample_at(400_000_000, -105_000_000, 1_000, 10_000),
    )
    .unwrap();
    db.append_location(
        ntp_ride,
        sample_at(400_000_100, -105_000_000, 2_000, 11_000),
    )
    .unwrap();
    db.append_location(
        ntp_ride,
        sample_at(400_000_200, -105_000_000, 3_000, 12_000),
    )
    .unwrap();
    db.shutdown().unwrap();

    // Mutate stored points directly to simulate a post-reboot monotonic reset + backward NTP step.
    {
        let conn = Connection::open(&db_path).unwrap();
        let ride_key = ntp_ride.uuid().to_string();
        conn.execute(
            "UPDATE ride_points SET monotonic_ms = 0, wall_clock_ms = 10000 WHERE ride_id = ?1 AND sequence = 0",
            [&ride_key],
        )
        .unwrap();
        conn.execute(
            "UPDATE ride_points SET monotonic_ms = 0, wall_clock_ms = 9000 WHERE ride_id = ?1 AND sequence = 1",
            [&ride_key],
        )
        .unwrap();
        conn.execute(
            "UPDATE ride_points SET monotonic_ms = 0, wall_clock_ms = 11000 WHERE ride_id = ?1 AND sequence = 2",
            [&ride_key],
        )
        .unwrap();
    }

    let reopened = RideDatabase::open(&db_path).unwrap();
    let ntp_projected = reopened
        .project_ride_detail_timeline(ntp_ride, 100)
        .unwrap();
    let pts = &ntp_projected.timeline.points;
    assert_eq!(pts.len(), 3);
    assert_eq!(pts[0].elapsed_ms, 0);
    assert_eq!(pts[1].elapsed_ms, 0);
    assert_eq!(pts[2].elapsed_ms, 1_000);
    // Clamped backward point has no derived speed.
    assert_eq!(pts[1].speed_mm_per_s, None);
    // Point 2 moved ~1.11 m over raw dt = 11_000 - 9_000 = 2_000 ms (~556 mm/s), NOT dt = 1_000 ms (~1112 mm/s).
    let step2_speed = pts[2].speed_mm_per_s.unwrap();
    assert!(
        (400..=700).contains(&step2_speed),
        "expected ~556 mm/s using raw dt=2000ms, got {step2_speed}"
    );
    reopened.shutdown().unwrap();
}

#[test]
fn project_ride_detail_timeline_falls_back_to_wall_clock_on_mid_ride_monotonic_drift() {
    let _guard = super::test_guard();
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("mid-ride-drift.sqlite");
    let db = RideDatabase::open(&db_path).unwrap();

    let origin_wall = 1_700_000_000_000_u64;
    let ride_id = db
        .create_started_ride_with_monotonic_start(RideSource::Live, origin_wall, Some(1_000), None)
        .unwrap();
    db.append_location(
        ride_id,
        sample_at(400_000_000, -105_000_000, 1_000, origin_wall),
    )
    .unwrap();
    db.append_location(
        ride_id,
        sample_at(400_000_100, -105_000_000, 3_000, origin_wall + 2_000),
    )
    .unwrap();
    db.shutdown().unwrap();

    // Simulate a reboot mid-ride where monotonic still increased (1_000 -> 3_000) while wall-clock
    // jumped 120_000 ms (exceeding MAX_CLOCK_ORIGIN_DRIFT_MS).
    {
        let conn = Connection::open(&db_path).unwrap();
        conn.execute(
            "UPDATE ride_points SET wall_clock_ms = ?1 WHERE ride_id = ?2 AND sequence = 1",
            rusqlite::params![
                i64::try_from(origin_wall + 120_000).unwrap(),
                ride_id.uuid().to_string()
            ],
        )
        .unwrap();
    }

    let reopened = RideDatabase::open(&db_path).unwrap();
    let projected = reopened.project_ride_detail_timeline(ride_id, 100).unwrap();
    assert_eq!(projected.origin_wall_clock_ms, origin_wall);
    assert_eq!(projected.timeline.points.len(), 2);
    assert_eq!(projected.timeline.points[0].elapsed_ms, 0);
    assert_eq!(projected.timeline.points[1].elapsed_ms, 120_000);
    assert!(!projected.timeline.points[1].connected_to_previous);
    reopened.shutdown().unwrap();
}

#[test]
fn project_ride_detail_timeline_excludes_discarded_rides() {
    let _guard = super::test_guard();
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("discarded-timeline.sqlite");
    let db = RideDatabase::open(&db_path).unwrap();

    let origin_wall = 1_700_000_000_000_u64;
    let ride_id = db
        .create_started_ride_with_monotonic_start(RideSource::Live, origin_wall, Some(1_000), None)
        .unwrap();
    db.append_location(
        ride_id,
        sample_at(400_000_000, -105_000_000, 1_000, origin_wall),
    )
    .unwrap();
    db.shutdown().unwrap();

    {
        let conn = Connection::open(&db_path).unwrap();
        conn.execute(
            "UPDATE rides SET state = 'discarded' WHERE id = ?1",
            [ride_id.uuid().to_string()],
        )
        .unwrap();
    }

    let reopened = RideDatabase::open(&db_path).unwrap();
    let projected = reopened.project_ride_detail_timeline(ride_id, 100).unwrap();
    assert_eq!(projected.timeline.points, Vec::new());
    assert_eq!(projected.origin_wall_clock_ms, 0);
    reopened.shutdown().unwrap();
}
