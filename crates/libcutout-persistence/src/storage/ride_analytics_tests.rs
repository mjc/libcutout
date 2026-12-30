use crate::{RideDatabase, RideHistoryQuery, RideId, RideSource, RideTelemetrySampleWrite};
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

    let seed_ride = |started_at: u64, wheel: &str, end_lat: i32, end_mono: u64, end_at: u64| {
        let ride = db
            .create_started_ride_with_monotonic_start(
                RideSource::Live,
                started_at,
                Some(1_000),
                Some(wheel),
            )
            .unwrap();
        db.append_location(
            ride,
            sample_at(400_000_000, -105_000_000, 1_000, started_at),
        )
        .unwrap();
        db.append_location(ride, sample_at(end_lat, -105_000_000, end_mono, end_at))
            .unwrap();
    };
    seed_ride(
        now - 2 * day,
        "wheel-a",
        400_001_000,
        3_000,
        now - 2 * day + 2_000,
    );
    seed_ride(
        now - 20 * day,
        "wheel-b",
        400_002_000,
        5_000,
        now - 20 * day + 4_000,
    );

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

    // A one-row page must still yield both vehicles and exact totals for each period.
    let snapshot = db
        .ride_history_snapshot(
            None,
            crate::QueryLimit::new(1).unwrap(),
            now,
            RideHistoryQuery::default(),
        )
        .unwrap();
    assert_eq!(snapshot.page.rides().len(), 1);
    assert!(snapshot.page.next_cursor().is_some());
    assert_eq!(snapshot.vehicles.len(), 2);
    assert_eq!(snapshot.last_7_days, seven_days);
    assert_eq!(snapshot.last_30_days.ride_count, 2);
    assert_eq!(snapshot.all_time, all_time);
    assert_eq!(
        snapshot.analytics,
        db.ride_history_analytics(now, RideHistoryQuery::default())
            .unwrap()
    );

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
fn listed_ride_duration_matches_filtered_rollup_for_imported_and_empty_rides() {
    let _guard = super::test_guard();
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("ride-duration.sqlite");
    let db = RideDatabase::open(&db_path).unwrap();
    let now = 1_800_000_000_000_u64;

    let imported = db
        .create_started_ride_with_monotonic_start(RideSource::Live, now - 1_000, Some(1_000), None)
        .unwrap();
    db.append_location(
        imported,
        sample_at(400_000_000, -105_000_000, 2_000, now + 100_000),
    )
    .unwrap();
    db.append_location(
        imported,
        sample_at(400_001_000, -105_000_000, 3_000, now + 200_000),
    )
    .unwrap();

    let empty_import = db
        .create_started_ride_with_monotonic_start(RideSource::Live, now - 500, None, None)
        .unwrap();
    db.shutdown().unwrap();

    {
        let connection = Connection::open(&db_path).unwrap();
        connection
            .execute(
                "UPDATE rides SET state = 'imported', completed_duration_ms = 45_000 WHERE id = ?1",
                [imported.uuid().to_string()],
            )
            .unwrap();
        connection
            .execute(
                "UPDATE rides SET state = 'imported', completed_duration_ms = 0 WHERE id = ?1",
                [empty_import.uuid().to_string()],
            )
            .unwrap();
    }

    let reopened = RideDatabase::open(&db_path).unwrap();
    let page = reopened
        .list_rides(None, crate::QueryLimit::new(10).unwrap())
        .unwrap();
    let listed_import = page
        .rides()
        .iter()
        .find(|ride| ride.id() == imported)
        .unwrap();
    let listed_empty = page
        .rides()
        .iter()
        .find(|ride| ride.id() == empty_import)
        .unwrap();
    assert_eq!(listed_import.duration_milliseconds(), 45_000);
    assert_eq!(listed_empty.duration_milliseconds(), 0);

    let rollup = reopened
        .ride_history_rollup(
            RideHistoryPeriod::Last30Days,
            now,
            RideHistoryQuery::default(),
        )
        .unwrap();
    assert_eq!(rollup.ride_count, 2);
    assert_eq!(rollup.total_duration_ms, 45_000);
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
    assert_eq!(projected.aggregates.max_speed_mm_per_s, None);
    reopened.shutdown().unwrap();
}

#[test]
fn project_ride_detail_timeline_preserves_pre_thinning_peak_speed_on_long_ride() {
    let _guard = super::test_guard();
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("pre-thinning-aggregates.sqlite");
    let db = RideDatabase::open(&db_path).unwrap();

    let origin_wall = 1_750_000_000_000_u64;
    let ride_id = db
        .create_started_ride_with_monotonic_start(RideSource::Live, origin_wall, Some(1_000), None)
        .unwrap();
    db.shutdown().unwrap();

    // Insert 1,200 1-Hz points directly inside one SQLite transaction: steady ~4.4 m/s except
    // one brief interior spike at sequence 413 (~22.2 m/s, 2_000 e7 lat in 1 s) that thinning
    // to 100 points will skip.
    {
        let conn = Connection::open(&db_path).unwrap();
        let tx = conn.unchecked_transaction().unwrap();
        let ride_key = ride_id.uuid().to_string();
        tx.execute(
            "INSERT INTO ride_segments
             (ride_id, segment_id, point_count, sequence, start_reason, source, started_monotonic_ms, started_wall_clock_ms)
             VALUES (?1, 0, 1200, 0, 'initial', 'live', 1000, ?2)",
            rusqlite::params![&ride_key, i64::try_from(origin_wall).unwrap()],
        )
        .unwrap();
        let mut lat_e7 = 400_000_000_i64;
        for seq in 0_i64..1_200 {
            if seq == 413 {
                lat_e7 += 2_000;
            } else if seq > 0 {
                lat_e7 += 400;
            }
            let mono_ms = 1_000 + seq * 1_000;
            let wall_ms = i64::try_from(origin_wall).unwrap() + seq * 1_000;
            tx.execute(
                "INSERT INTO ride_points
                 (ride_id, sequence, segment_id, telemetry_state, monotonic_ms, wall_clock_ms, latitude_e7, longitude_e7, source)
                 VALUES (?1, ?2, 0, 0, ?3, ?4, ?5, -1050000000, 'live')",
                rusqlite::params![&ride_key, seq, mono_ms, wall_ms, lat_e7],
            )
            .unwrap();
        }
        tx.execute(
            "UPDATE rides SET state = 'saved', point_count = 1200, distance_mm = 5500000, completed_duration_ms = 1199000 WHERE id = ?1",
            [&ride_key],
        )
        .unwrap();
        tx.commit().unwrap();
    }

    let reopened = RideDatabase::open(&db_path).unwrap();
    let projected = reopened.project_ride_detail_timeline(ride_id, 100).unwrap();
    assert!(projected.timeline.points.len() <= 100);
    // Verify the thinned timeline dropped sequence 413's ~22.2 m/s spike while pre-thinning
    // aggregates preserved the exact ~22.2 m/s peak.
    let thinned_max = projected
        .timeline
        .points
        .iter()
        .filter_map(|point| point.speed_mm_per_s)
        .max()
        .unwrap_or(0);
    let exact_max = projected.aggregates.max_speed_mm_per_s.unwrap_or(0);
    assert!(
        exact_max >= 20_000,
        "expected pre-thinning peak >= 20_000 mm/s, got {exact_max}"
    );
    assert!(
        exact_max > thinned_max,
        "expected pre-thinning max ({exact_max}) to exceed thinned max ({thinned_max})"
    );
    reopened.shutdown().unwrap();
}

#[test]
fn ride_history_analytics_exceeds_thousand_ride_cap_and_projects_more_than_eight_thumbnails() {
    let _guard = super::test_guard();
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("analytics-scale.sqlite");
    let db = RideDatabase::open(&db_path).unwrap();
    db.shutdown().unwrap();

    let now = 1_800_000_000_000_u64;
    let day = 24 * 60 * 60 * 1_000_u64;
    let longest_id = RideId::from_uuid(Uuid::new_v4());
    let mut thumb_ids = Vec::new();

    {
        let conn = Connection::open(&db_path).unwrap();
        let tx = conn.unchecked_transaction().unwrap();
        // Insert 1,050 rides inside the 56-day window; place the longest ride at index 1,040
        // (oldest beyond any 1,000-ride client pagination cap).
        for idx in 0_u64..1_050 {
            let ride_id = if idx == 1_040 {
                longest_id
            } else {
                RideId::from_uuid(Uuid::new_v4())
            };
            if idx < 12 {
                thumb_ids.push(ride_id);
            }
            let ride_key = ride_id.uuid().to_string();
            let created_ms = now - (idx * 60_000) - day;
            let distance_mm = if idx == 1_040 {
                42_000_000_i64
            } else {
                1_000_000_i64
            };
            tx.execute(
                "INSERT INTO rides (id, source, state, created_at_ms, updated_at_ms, point_count, distance_mm, completed_duration_ms)
                 VALUES (?1, 'live', 'saved', ?2, ?2, ?3, ?4, 60000)",
                rusqlite::params![
                    &ride_key,
                    i64::try_from(created_ms).unwrap(),
                    if idx < 12 { 3_i64 } else { 0_i64 },
                    distance_mm
                ],
            )
            .unwrap();

            if idx < 12 {
                tx.execute(
                    "INSERT INTO ride_segments
                     (ride_id, segment_id, point_count, sequence, start_reason, source, started_monotonic_ms, started_wall_clock_ms)
                     VALUES (?1, 0, 3, 0, 'initial', 'live', 1000, ?2)",
                    rusqlite::params![&ride_key, i64::try_from(created_ms).unwrap()],
                )
                .unwrap();
                for step in 0_i64..3 {
                    tx.execute(
                        "INSERT INTO ride_points
                         (ride_id, sequence, segment_id, telemetry_state, monotonic_ms, wall_clock_ms, latitude_e7, longitude_e7, source)
                         VALUES (?1, ?2, 0, 0, ?3, ?4, ?5, -1050000000, 'live')",
                        rusqlite::params![
                            &ride_key,
                            step,
                            1_000 + step * 1_000,
                            i64::try_from(created_ms).unwrap() + step * 1_000,
                            400_000_000 + step * 1_200,
                        ],
                    )
                    .unwrap();
                }
            }
        }
        tx.commit().unwrap();
    }

    let reopened = RideDatabase::open(&db_path).unwrap();
    let analytics = reopened
        .ride_history_analytics(now, RideHistoryQuery::default())
        .unwrap();
    assert_eq!(analytics.weekly_buckets.len(), 8);
    let total_weekly_rides: u32 = analytics
        .weekly_buckets
        .iter()
        .map(|bucket| bucket.ride_count)
        .sum();
    assert_eq!(total_weekly_rides, 1_050);
    assert_eq!(
        analytics.personal_records.longest_ride_id.as_deref(),
        Some(longest_id.uuid().to_string().as_str())
    );
    assert_eq!(analytics.personal_records.longest_ride_mm, Some(42_000_000));

    assert_eq!(
        analytics.personal_records.fastest_ride_id,
        Some(thumb_ids[0].uuid().to_string())
    );
    let exact_peak = reopened
        .project_ride_detail_timeline(thumb_ids[0], 2)
        .unwrap()
        .aggregates
        .max_speed_mm_per_s;
    assert!(exact_peak.is_some());
    assert_eq!(
        analytics.personal_records.fastest_speed_mm_per_s,
        exact_peak
    );

    let thumbnails = reopened.project_route_thumbnails(thumb_ids, 24).unwrap();
    assert_eq!(thumbnails.len(), 12);
    assert!(thumbnails.iter().all(|thumb| thumb.points.len() == 3));
    reopened.shutdown().unwrap();
}

#[test]
fn project_route_thumbnails_preserves_temporal_dropout_breaks_within_one_segment() {
    let _guard = super::test_guard();
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("thumbnail-dropout.sqlite");
    let db = RideDatabase::open(&db_path).unwrap();
    db.shutdown().unwrap();

    let ride_id = RideId::from_uuid(Uuid::new_v4());
    let ride_key = ride_id.uuid().to_string();
    let base_wall = 1_800_000_000_000_i64;
    {
        let conn = Connection::open(&db_path).unwrap();
        let tx = conn.unchecked_transaction().unwrap();
        tx.execute(
            "INSERT INTO rides (id, source, state, created_at_ms, updated_at_ms, point_count, distance_mm, completed_duration_ms)
             VALUES (?1, 'live', 'saved', ?2, ?2, 4, 40000, 12000)",
            rusqlite::params![&ride_key, base_wall],
        )
        .unwrap();
        tx.execute(
            "INSERT INTO ride_segments
             (ride_id, segment_id, point_count, sequence, start_reason, source, started_monotonic_ms, started_wall_clock_ms)
             VALUES (?1, 0, 4, 0, 'initial', 'live', 1000, ?2)",
            rusqlite::params![&ride_key, base_wall],
        )
        .unwrap();
        // 10s gap between sequence 1 (2000ms) and sequence 2 (12000ms) inside the same stored segment 0.
        for (seq, mono_ms, lat) in [
            (0_i64, 1_000_i64, 400_000_000_i64),
            (1_i64, 2_000_i64, 400_001_000_i64),
            (2_i64, 12_000_i64, 400_010_000_i64),
            (3_i64, 13_000_i64, 400_011_000_i64),
        ] {
            tx.execute(
                "INSERT INTO ride_points
                 (ride_id, sequence, segment_id, telemetry_state, monotonic_ms, wall_clock_ms, latitude_e7, longitude_e7, source)
                 VALUES (?1, ?2, 0, 0, ?3, ?4, ?5, -1050000000, 'live')",
                rusqlite::params![&ride_key, seq, mono_ms, base_wall + mono_ms, lat],
            )
            .unwrap();
        }
        tx.commit().unwrap();
    }

    {
        let conn = Connection::open(&db_path).unwrap();
        let peak = crate::storage::route_prefix_peak(&conn, ride_id, 1).unwrap();
        assert!(peak.is_some_and(|speed| speed > 0));
        assert_eq!(
            crate::storage::route_prefix_peak(&conn, ride_id, 2).unwrap(),
            peak
        );
    }
    let reopened = RideDatabase::open(&db_path).unwrap();
    let thumbnails = reopened
        .project_route_thumbnails(vec![ride_id], 24)
        .unwrap();
    assert_eq!(thumbnails.len(), 1);
    let pts = &thumbnails[0].points;
    assert_eq!(pts.len(), 4);
    assert!(!pts[0].connected_to_previous);
    assert!(pts[1].connected_to_previous);
    assert!(!pts[2].connected_to_previous);
    assert!(pts[3].connected_to_previous);
    reopened.shutdown().unwrap();
}

#[allow(
    clippy::too_many_lines,
    reason = "Exercises multi-phase ride measurement reconstruction, multi-budget invariance, and discard cleanup."
)]
#[test]
fn persisted_measurements_reconstruct_before_thinning_across_charge_stops_gaps_and_reopen() {
    use cutout_core::ride_energy::UnknownIntervalReason;
    use cutout_core::ride_peaks::SpeedPeakEvidence;
    use cutout_core::{BatteryCurrent, Measured, RideOperatingState, Voltage};
    use cutout_ride_maps::{LocationAdmission, RideEvent};

    let _guard = super::test_guard();
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("ride-measurements.sqlite");
    let db = RideDatabase::open(&db_path).unwrap();
    let base_wall = 1_800_000_000_000_u64;
    let ride_id = db.create_started_live_ride(base_wall, 1_000, None).unwrap();

    // Only 2 GPS route points over a 25s span so route GPS points stay sparse/gapped
    // while electrical measurements run at 250ms cadence without inventing route points.
    assert_eq!(
        db.append_location(
            ride_id,
            sample_at(400_000_000, -105_000_000, 1_001, base_wall + 1_001),
        )
        .unwrap(),
        LocationAdmission::Accepted
    );

    let record = |mono_ms: u64,
                  segment_id: Option<u32>,
                  pack_id: Option<u32>,
                  voltage_mv: Option<i32>,
                  current: Option<BatteryCurrent>,
                  operating_state: RideOperatingState,
                  charger_connected: Option<bool>,
                  phase_current_ma: Option<i32>,
                  pwm_permille: Option<u16>,
                  wheel_speed_mm_per_s: Option<i32>,
                  gps_speed_mm_per_s: Option<i32>,
                  battery_percent: Option<u8>| RideTelemetrySampleWrite {
        ride_id,
        segment_id,
        pack_id,
        monotonic_ms: mono_ms,
        wall_clock_ms: base_wall + mono_ms,
        voltage: voltage_mv.map(|mv| Measured::reported(Voltage::from_millivolts(mv))),
        battery_current: current.map(Measured::reported),
        operating_state,
        charger_connected,
        phase_current_ma,
        pwm_permille,
        wheel_speed_mm_per_s,
        gps_speed_mm_per_s,
        battery_percent,
    };

    // Segment 0: 1.0s propulsion at 100W (50V * 2A = 27,777 uWh) + sustained 550 permille PWM
    for step in 0..=4_u64 {
        let mono_ms = 1_000 + step * 250;
        db.record_ride_measurement(record(
            mono_ms,
            Some(0),
            Some(1),
            Some(50_000),
            Some(BatteryCurrent::current_out(2_000)),
            RideOperatingState::Riding,
            Some(false),
            Some(-3_000),
            Some(550),
            Some(4_000),
            Some(4_100),
            Some(85),
        ))
        .unwrap();
    }
    // Measured zero current (distinct from missing) & downlink regen (50V * 2A in * 0.5s = 13,888 uWh)
    db.record_ride_measurement(record(
        2_250,
        Some(0),
        Some(1),
        Some(50_000),
        Some(BatteryCurrent::Zero),
        RideOperatingState::Standing,
        Some(false),
        Some(0),
        Some(100),
        Some(0),
        Some(0),
        Some(84),
    ))
    .unwrap();
    for mono_ms in [2_500_u64, 3_000] {
        db.record_ride_measurement(record(
            mono_ms,
            Some(0),
            Some(1),
            Some(50_000),
            Some(BatteryCurrent::current_in(2_000)),
            RideOperatingState::Riding,
            Some(false),
            Some(-4_500),
            Some(610),
            Some(5_000),
            Some(5_000),
            Some(84),
        ))
        .unwrap();
    }
    // Missing current with wheel spin peak (does not invent zero current or corroborated GPS speed)
    db.record_ride_measurement(record(
        3_250,
        Some(0),
        Some(1),
        Some(50_000),
        None,
        RideOperatingState::Riding,
        Some(false),
        Some(-9_000),
        Some(780),
        Some(18_000),
        Some(0),
        Some(84),
    ))
    .unwrap();

    // Pause for Charge stop 1 (qualified charging allowed during paused ride; non-charging rejected!)
    db.transition_at(ride_id, RideEvent::Pause, 4_000).unwrap();
    assert!(
        db.record_ride_measurement(record(
            4_100,
            Some(0),
            Some(1),
            Some(50_000),
            Some(BatteryCurrent::current_out(1_000)),
            RideOperatingState::Parked,
            Some(false),
            Some(0),
            Some(0),
            Some(0),
            None,
            Some(84),
        ))
        .is_err(),
        "non-charging paused observation must not be recorded"
    );
    for mono_ms in [10_000_u64, 11_000] {
        db.record_ride_measurement(record(
            mono_ms,
            Some(0),
            Some(1),
            Some(50_000),
            Some(BatteryCurrent::current_in(4_000)),
            RideOperatingState::Charging,
            Some(true),
            Some(0),
            Some(0),
            Some(0),
            None,
            Some(86),
        ))
        .unwrap();
    }

    // Resume into pack 2 + Charge stop 2
    db.transition_at(ride_id, RideEvent::Resume, 12_000)
        .unwrap();
    for mono_ms in [12_250_u64, 13_250] {
        db.record_ride_measurement(record(
            mono_ms,
            Some(1),
            Some(2),
            Some(50_000),
            Some(BatteryCurrent::current_out(2_000)),
            RideOperatingState::Riding,
            Some(false),
            Some(-2_000),
            Some(420),
            Some(6_000),
            Some(6_000),
            Some(90),
        ))
        .unwrap();
    }
    db.transition_at(ride_id, RideEvent::Pause, 14_000).unwrap();
    for mono_ms in [20_000_u64, 21_000] {
        db.record_ride_measurement(record(
            mono_ms,
            Some(1),
            Some(2),
            Some(50_000),
            Some(BatteryCurrent::current_in(2_000)),
            RideOperatingState::Charging,
            Some(true),
            None,
            None,
            Some(0),
            None,
            Some(92),
        ))
        .unwrap();
    }

    db.transition_at(ride_id, RideEvent::Stop, 22_000).unwrap();
    db.transition_at(ride_id, RideEvent::Save, 22_100).unwrap();

    // Electrical samples must NOT create route points.
    assert_eq!(
        db.route_points(ride_id, None, crate::QueryLimit::new(100).unwrap())
            .unwrap()
            .points()
            .len(),
        1
    );

    let before_reopen = db.project_ride_measurements(ride_id).unwrap();
    db.shutdown().unwrap();

    let reopened = RideDatabase::open(&db_path).unwrap();
    let after_reopen = reopened.project_ride_measurements(ride_id).unwrap();
    assert_eq!(before_reopen, after_reopen);
    assert_eq!(after_reopen.energy.charge_sessions.len(), 2);
    assert_eq!(after_reopen.energy.zero_sample_count, 1);
    assert_eq!(after_reopen.energy.used_uwh, 55_555);
    assert_eq!(after_reopen.energy.regenerated_uwh, 13_888);
    assert_eq!(after_reopen.energy.recharged_uwh, 83_332);
    assert!(
        after_reopen
            .energy
            .unknown_interval_counts
            .iter()
            .any(|(reason, _)| *reason == UnknownIntervalReason::PackChangedOrUnknown)
    );
    assert_eq!(after_reopen.peaks.phase_current_peak.unwrap().value, 9_000);
    assert_eq!(
        after_reopen.peaks.instantaneous_pwm_peak.unwrap().value,
        780
    );
    assert_eq!(
        after_reopen.peaks.raw_speed_peak_evidence,
        SpeedPeakEvidence::WheelSpin
    );
    assert_eq!(
        after_reopen.peaks.corroborated_speed_peak.unwrap().value,
        6_000
    );

    // Report matches identically across small & large timeline display budgets before thinning.
    let small_budget = reopened.project_ride_detail_timeline(ride_id, 2).unwrap();
    let large_budget = reopened.project_ride_detail_timeline(ride_id, 600).unwrap();
    assert_eq!(small_budget.measurements, after_reopen);
    assert_eq!(large_budget.measurements, after_reopen);
    assert_eq!(small_budget.aggregates.max_pwm_permille, Some(780));
    assert_eq!(small_budget.aggregates.battery_start_percent, Some(85));
    assert_eq!(small_budget.aggregates.battery_end_percent, Some(92));

    // Discarding a ride deletes its stored telemetry measurements cleanly.
    let discard_id = reopened
        .create_started_live_ride(base_wall + 30_000, 30_000, None)
        .unwrap();
    reopened
        .record_ride_measurement(RideTelemetrySampleWrite {
            ride_id: discard_id,
            segment_id: Some(0),
            pack_id: Some(1),
            monotonic_ms: 30_500,
            wall_clock_ms: base_wall + 30_500,
            voltage: Some(Measured::reported(Voltage::from_millivolts(50_000))),
            battery_current: Some(Measured::reported(BatteryCurrent::Zero)),
            operating_state: RideOperatingState::Standing,
            charger_connected: Some(false),
            phase_current_ma: None,
            pwm_permille: None,
            wheel_speed_mm_per_s: Some(0),
            gps_speed_mm_per_s: None,
            battery_percent: Some(50),
        })
        .unwrap();
    reopened
        .transition_at(discard_id, RideEvent::Discard, 31_000)
        .unwrap();
    reopened.shutdown().unwrap();

    let conn = Connection::open(&db_path).unwrap();
    let remaining: u64 = conn
        .query_row(
            "SELECT COUNT(*) FROM ride_telemetry_samples WHERE ride_id = ?1",
            [discard_id.uuid().to_string()],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(remaining, 0);
}

fn measurement_sample(
    ride_id: RideId,
    monotonic_ms: u64,
    base_wall: u64,
    wheel_speed_mm_per_s: i32,
) -> RideTelemetrySampleWrite {
    use cutout_core::{BatteryCurrent, Measured, RideOperatingState, Voltage};
    RideTelemetrySampleWrite {
        ride_id,
        segment_id: Some(0),
        pack_id: Some(1),
        monotonic_ms,
        wall_clock_ms: base_wall + monotonic_ms,
        voltage: Some(Measured::reported(Voltage::from_millivolts(50_000))),
        battery_current: Some(Measured::reported(BatteryCurrent::current_out(1_000))),
        operating_state: RideOperatingState::Riding,
        charger_connected: Some(false),
        phase_current_ma: None,
        pwm_permille: Some(300),
        wheel_speed_mm_per_s: Some(wheel_speed_mm_per_s),
        gps_speed_mm_per_s: None,
        battery_percent: Some(80),
    }
}

fn stored_measurement_monotonic_ms(conn: &Connection, ride_id: RideId) -> Vec<u64> {
    let mut stmt = conn
        .prepare(
            "SELECT monotonic_ms FROM ride_telemetry_samples WHERE ride_id = ?1 ORDER BY sequence ASC",
        )
        .unwrap();
    stmt.query_map([ride_id.uuid().to_string()], |row| row.get::<_, i64>(0))
        .unwrap()
        .map(|row| u64::try_from(row.unwrap()).unwrap())
        .collect()
}

fn hold_worker_gate(
    db: &RideDatabase,
    ride_id: RideId,
    base_wall: u64,
) -> (std::sync::mpsc::SyncSender<()>, crate::PendingLocationWrite) {
    let (entered_tx, entered_rx) = std::sync::mpsc::sync_channel(0);
    let (release_tx, release_rx) = std::sync::mpsc::sync_channel(0);
    let gate = db
        .enqueue_location_with_worker_gate_for_test(
            ride_id,
            sample_at(397_000_000, -1_049_000_000, 1_000, base_wall + 1_000),
            cutout_ride_maps::RideMapSegmentId::new(0),
            cutout_ride_maps::RouteTelemetryState::GpsOnly,
            entered_tx,
            release_rx,
        )
        .unwrap();
    entered_rx.recv().unwrap();
    (release_tx, gate)
}

#[test]
fn queued_ride_measurement_surfaces_row_failure_instead_of_losing_it() {
    let _guard = super::test_guard();
    RideDatabase::clear_measurement_failure_injection_for_test();
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("rides.sqlite");
    let db = RideDatabase::open(&db_path).unwrap();
    let base_wall = 1_700_000_000_000_u64;
    let ride_id = db.create_started_live_ride(base_wall, 1_000, None).unwrap();

    let conn = Connection::open(&db_path).unwrap();
    conn.execute_batch(
        "CREATE TRIGGER reject_ride_measurement
         BEFORE INSERT ON ride_telemetry_samples
         BEGIN
             SELECT RAISE(ABORT, 'injected row failure');
         END;",
    )
    .unwrap();

    let ticket = db
        .queue_ride_measurement(measurement_sample(ride_id, 1_500, base_wall, 3_000))
        .unwrap();
    let result = ticket.wait_result();
    let stored = stored_measurement_monotonic_ms(&conn, ride_id);
    assert_eq!(stored, Vec::<u64>::new());
    let err = result.unwrap_err().to_string();
    assert!(
        err.contains("injected row failure"),
        "unexpected error: {err}"
    );
    db.shutdown().unwrap();
}

#[test]
fn queued_ride_measurement_batch_keeps_good_rows_and_order_with_one_bad_row() {
    let _guard = super::test_guard();
    RideDatabase::clear_measurement_failure_injection_for_test();
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("rides.sqlite");
    let db = RideDatabase::open(&db_path).unwrap();
    let base_wall = 1_700_000_000_000_u64;
    let ride_id = db.create_started_live_ride(base_wall, 1_000, None).unwrap();

    let conn = Connection::open(&db_path).unwrap();
    conn.execute_batch(
        "CREATE TRIGGER reject_bad_row
         BEFORE INSERT ON ride_telemetry_samples
         WHEN NEW.monotonic_ms = 2000
         BEGIN
             SELECT RAISE(ABORT, 'injected row failure');
         END;",
    )
    .unwrap();

    let (release, gate) = hold_worker_gate(&db, ride_id, base_wall);
    let t1 = db
        .queue_ride_measurement(measurement_sample(ride_id, 1_500, base_wall, 3_000))
        .unwrap();
    let t2 = db
        .queue_ride_measurement(measurement_sample(ride_id, 2_000, base_wall, 4_000))
        .unwrap();
    let t3 = db
        .queue_ride_measurement(measurement_sample(ride_id, 2_500, base_wall, 5_000))
        .unwrap();
    release.send(()).unwrap();
    let _ = gate.wait_result().unwrap();

    assert!(t1.wait_result().is_ok());
    let bad = t2.wait_result().unwrap_err().to_string();
    assert!(
        bad.contains("injected row failure"),
        "unexpected error: {bad}"
    );
    assert!(t3.wait_result().is_ok());
    assert_eq!(
        stored_measurement_monotonic_ms(&conn, ride_id),
        vec![1_500, 2_500]
    );
    db.shutdown().unwrap();
}

#[test]
fn queued_ride_measurement_batch_begin_failure_retries_once_then_fails_all() {
    let _guard = super::test_guard();
    RideDatabase::clear_measurement_failure_injection_for_test();
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("rides.sqlite");
    let db = RideDatabase::open(&db_path).unwrap();
    let base_wall = 1_700_000_000_000_u64;
    let ride_id = db.create_started_live_ride(base_wall, 1_000, None).unwrap();
    let conn = Connection::open(&db_path).unwrap();

    let (release, gate) = hold_worker_gate(&db, ride_id, base_wall);
    let t1 = db
        .queue_ride_measurement(measurement_sample(ride_id, 1_500, base_wall, 3_000))
        .unwrap();
    let t2 = db
        .queue_ride_measurement(measurement_sample(ride_id, 2_000, base_wall, 4_000))
        .unwrap();
    let t3 = db
        .queue_ride_measurement(measurement_sample(ride_id, 2_500, base_wall, 5_000))
        .unwrap();
    RideDatabase::inject_measurement_begin_failures_for_test(2);
    release.send(()).unwrap();
    let _ = gate.wait_result().unwrap();

    for ticket in [t1, t2, t3] {
        let err = ticket.wait_result().unwrap_err().to_string();
        assert!(
            err.contains("injected begin failure"),
            "unexpected error: {err}"
        );
    }
    assert_eq!(
        stored_measurement_monotonic_ms(&conn, ride_id),
        Vec::<u64>::new()
    );
    RideDatabase::clear_measurement_failure_injection_for_test();
    db.shutdown().unwrap();
}

#[test]
fn queued_ride_measurement_batch_begin_failure_retries_and_commits_in_order() {
    let _guard = super::test_guard();
    RideDatabase::clear_measurement_failure_injection_for_test();
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("rides.sqlite");
    let db = RideDatabase::open(&db_path).unwrap();
    let base_wall = 1_700_000_000_000_u64;
    let ride_id = db.create_started_live_ride(base_wall, 1_000, None).unwrap();
    let conn = Connection::open(&db_path).unwrap();

    let (release, gate) = hold_worker_gate(&db, ride_id, base_wall);
    let t1 = db
        .queue_ride_measurement(measurement_sample(ride_id, 1_500, base_wall, 3_000))
        .unwrap();
    let t2 = db
        .queue_ride_measurement(measurement_sample(ride_id, 2_000, base_wall, 4_000))
        .unwrap();
    let t3 = db
        .queue_ride_measurement(measurement_sample(ride_id, 2_500, base_wall, 5_000))
        .unwrap();
    RideDatabase::inject_measurement_begin_failures_for_test(1);
    release.send(()).unwrap();
    let _ = gate.wait_result().unwrap();

    assert!(t1.wait_result().is_ok());
    assert!(t2.wait_result().is_ok());
    assert!(t3.wait_result().is_ok());
    assert_eq!(
        stored_measurement_monotonic_ms(&conn, ride_id),
        vec![1_500, 2_000, 2_500]
    );
    RideDatabase::clear_measurement_failure_injection_for_test();
    db.shutdown().unwrap();
}

#[test]
fn queued_ride_measurement_batch_commit_failure_retries_once_then_fails_all() {
    let _guard = super::test_guard();
    RideDatabase::clear_measurement_failure_injection_for_test();
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("rides.sqlite");
    let db = RideDatabase::open(&db_path).unwrap();
    let base_wall = 1_700_000_000_000_u64;
    let ride_id = db.create_started_live_ride(base_wall, 1_000, None).unwrap();
    let conn = Connection::open(&db_path).unwrap();

    let (release, gate) = hold_worker_gate(&db, ride_id, base_wall);
    let t1 = db
        .queue_ride_measurement(measurement_sample(ride_id, 1_500, base_wall, 3_000))
        .unwrap();
    let t2 = db
        .queue_ride_measurement(measurement_sample(ride_id, 2_000, base_wall, 4_000))
        .unwrap();
    let t3 = db
        .queue_ride_measurement(measurement_sample(ride_id, 2_500, base_wall, 5_000))
        .unwrap();
    RideDatabase::inject_measurement_commit_failures_for_test(2);
    release.send(()).unwrap();
    let _ = gate.wait_result().unwrap();

    for ticket in [t1, t2, t3] {
        let err = ticket.wait_result().unwrap_err().to_string();
        assert!(
            err.contains("injected commit failure"),
            "unexpected error: {err}"
        );
    }
    assert_eq!(
        stored_measurement_monotonic_ms(&conn, ride_id),
        Vec::<u64>::new()
    );
    RideDatabase::clear_measurement_failure_injection_for_test();
    db.shutdown().unwrap();
}

#[test]
fn queued_ride_measurement_batch_commit_failure_retries_and_commits_in_order() {
    let _guard = super::test_guard();
    RideDatabase::clear_measurement_failure_injection_for_test();
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("rides.sqlite");
    let db = RideDatabase::open(&db_path).unwrap();
    let base_wall = 1_700_000_000_000_u64;
    let ride_id = db.create_started_live_ride(base_wall, 1_000, None).unwrap();
    let conn = Connection::open(&db_path).unwrap();

    let (release, gate) = hold_worker_gate(&db, ride_id, base_wall);
    let t1 = db
        .queue_ride_measurement(measurement_sample(ride_id, 1_500, base_wall, 3_000))
        .unwrap();
    let t2 = db
        .queue_ride_measurement(measurement_sample(ride_id, 2_000, base_wall, 4_000))
        .unwrap();
    let t3 = db
        .queue_ride_measurement(measurement_sample(ride_id, 2_500, base_wall, 5_000))
        .unwrap();
    RideDatabase::inject_measurement_commit_failures_for_test(1);
    release.send(()).unwrap();
    let _ = gate.wait_result().unwrap();

    assert!(t1.wait_result().is_ok());
    assert!(t2.wait_result().is_ok());
    assert!(t3.wait_result().is_ok());
    assert_eq!(
        stored_measurement_monotonic_ms(&conn, ride_id),
        vec![1_500, 2_000, 2_500]
    );
    RideDatabase::clear_measurement_failure_injection_for_test();
    db.shutdown().unwrap();
}

#[test]
fn queued_ride_measurement_batch_ignores_dropped_receiver() {
    let _guard = super::test_guard();
    RideDatabase::clear_measurement_failure_injection_for_test();
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("rides.sqlite");
    let db = RideDatabase::open(&db_path).unwrap();
    let base_wall = 1_700_000_000_000_u64;
    let ride_id = db.create_started_live_ride(base_wall, 1_000, None).unwrap();
    let conn = Connection::open(&db_path).unwrap();

    let (release, gate) = hold_worker_gate(&db, ride_id, base_wall);
    let t1 = db
        .queue_ride_measurement(measurement_sample(ride_id, 1_500, base_wall, 3_000))
        .unwrap();
    let t2 = db
        .queue_ride_measurement(measurement_sample(ride_id, 2_000, base_wall, 4_000))
        .unwrap();
    let t3 = db
        .queue_ride_measurement(measurement_sample(ride_id, 2_500, base_wall, 5_000))
        .unwrap();
    drop(t2);
    release.send(()).unwrap();
    let _ = gate.wait_result().unwrap();

    assert!(t1.wait_result().is_ok());
    assert!(t3.wait_result().is_ok());
    assert_eq!(
        stored_measurement_monotonic_ms(&conn, ride_id),
        vec![1_500, 2_000, 2_500]
    );
    db.shutdown().unwrap();
}

#[test]
fn queued_ride_measurement_batch_commit_failure_preserves_row_error() {
    let _guard = super::test_guard();
    RideDatabase::clear_measurement_failure_injection_for_test();
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("rides.sqlite");
    let db = RideDatabase::open(&db_path).unwrap();
    let base_wall = 1_700_000_000_000_u64;
    let ride_id = db.create_started_live_ride(base_wall, 1_000, None).unwrap();
    let conn = Connection::open(&db_path).unwrap();
    conn.execute_batch(
        "CREATE TRIGGER reject_bad_row
         BEFORE INSERT ON ride_telemetry_samples
         WHEN NEW.monotonic_ms = 2000
         BEGIN
             SELECT RAISE(ABORT, 'injected row failure');
         END;",
    )
    .unwrap();

    let (release, gate) = hold_worker_gate(&db, ride_id, base_wall);
    let t1 = db
        .queue_ride_measurement(measurement_sample(ride_id, 1_500, base_wall, 3_000))
        .unwrap();
    let t2 = db
        .queue_ride_measurement(measurement_sample(ride_id, 2_000, base_wall, 4_000))
        .unwrap();
    let t3 = db
        .queue_ride_measurement(measurement_sample(ride_id, 2_500, base_wall, 5_000))
        .unwrap();
    RideDatabase::inject_measurement_commit_failures_for_test(2);
    release.send(()).unwrap();
    let _ = gate.wait_result().unwrap();

    assert!(
        t1.wait_result()
            .unwrap_err()
            .to_string()
            .contains("injected commit failure")
    );
    assert!(
        t2.wait_result()
            .unwrap_err()
            .to_string()
            .contains("injected row failure")
    );
    assert!(
        t3.wait_result()
            .unwrap_err()
            .to_string()
            .contains("injected commit failure")
    );
    assert_eq!(
        stored_measurement_monotonic_ms(&conn, ride_id),
        Vec::<u64>::new()
    );
    RideDatabase::clear_measurement_failure_injection_for_test();
    db.shutdown().unwrap();
}

#[test]
fn queued_ride_measurement_returns_queue_full_and_finished_ride_rejection() {
    let _guard = super::test_guard();
    RideDatabase::clear_measurement_failure_injection_for_test();
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("rides.sqlite");
    let db = RideDatabase::open(&db_path).unwrap();
    let base_wall = 1_700_000_000_000_u64;
    let ride_id = db.create_started_live_ride(base_wall, 1_000, None).unwrap();

    let (release, gate) = hold_worker_gate(&db, ride_id, base_wall);
    let mut tickets = Vec::new();
    let mut saw_queue_full = false;
    for idx in 0..200_u64 {
        match db.queue_ride_measurement(measurement_sample(ride_id, 1_500 + idx, base_wall, 3_000))
        {
            Ok(ticket) => tickets.push(ticket),
            Err(crate::StorageError::QueueFull) => {
                saw_queue_full = true;
                break;
            }
            Err(other) => panic!("unexpected error while filling queue: {other}"),
        }
    }
    assert!(saw_queue_full);
    release.send(()).unwrap();
    let _ = gate.wait_result().unwrap();
    for ticket in tickets {
        assert!(ticket.wait_result().is_ok());
    }

    db.transition_at(ride_id, cutout_ride_maps::RideEvent::Stop, 5_000)
        .unwrap();
    let late = db
        .queue_ride_measurement(measurement_sample(ride_id, 5_500, base_wall, 0))
        .unwrap()
        .wait_result();
    assert!(matches!(
        late,
        Err(crate::StorageError::InvalidRideState(
            cutout_ride_maps::RideLifecycleState::Stopped
        ))
    ));
    db.shutdown().unwrap();
}
