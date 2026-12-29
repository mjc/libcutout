use crate::{RideDatabase, StorageError};
use cutout_core::{
    HorizonScenePreferences, HorizonSeason, HorizonSkyTime, RideDisplayPreferences, RideFaceStyle,
    RidePalette, RideTelemetryTileKind, VehicleKind,
};
use tempfile::tempdir;

#[test]
fn charging_stop_prompt_history_round_trips_per_ride_after_database_reopen() {
    let _guard = super::test_guard();
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("charging-stop-history.sqlite");
    let first_ride = "00000000-0000-0000-0000-000000000001";
    let second_ride = "00000000-0000-0000-0000-000000000002";
    {
        let db = RideDatabase::open(&db_path).unwrap();
        assert!(
            db.charging_stop_prompt_history(first_ride)
                .unwrap()
                .is_empty()
        );
        db.save_charging_stop_prompt_location(first_ride, 400_000_000, -1_050_000_000)
            .unwrap();
        db.save_charging_stop_prompt_location(first_ride, 401_000_000, -1_051_000_000)
            .unwrap();
        db.save_charging_stop_prompt_location(first_ride, 400_000_000, -1_050_000_000)
            .unwrap();
        db.save_charging_stop_prompt_location(second_ride, 400_000_000, -1_050_000_000)
            .unwrap();
        db.shutdown().unwrap();
    }
    let reopened = RideDatabase::open(&db_path).unwrap();
    assert_eq!(
        reopened.charging_stop_prompt_history(first_ride).unwrap(),
        vec![(401_000_000, -1_051_000_000), (400_000_000, -1_050_000_000)]
    );
    assert_eq!(
        reopened.charging_stop_prompt_history(second_ride).unwrap(),
        vec![(400_000_000, -1_050_000_000)]
    );
    reopened.shutdown().unwrap();
}

#[test]
fn ride_display_preferences_round_trip_per_device_and_reopen() {
    let _guard = super::test_guard();
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("ride.sqlite");

    let custom = RideDisplayPreferences {
        face_style: RideFaceStyle::Horizon,
        palette: RidePalette::GraphiteSignal,
        tiles: vec![
            RideTelemetryTileKind::Power,
            RideTelemetryTileKind::PackVoltage,
            RideTelemetryTileKind::Pitch,
            RideTelemetryTileKind::GpsSpeed,
        ],
        show_session_strip: false,
        show_estimated_range: false,
        use_metric_units: true,
        alarm_headroom_permille: 250,
    };

    {
        let db = RideDatabase::open(&db_path).unwrap();
        assert_eq!(
            db.ride_display_preferences("wheel-a", VehicleKind::ElectricUnicycle)
                .unwrap(),
            RideDisplayPreferences::default_for_vehicle(VehicleKind::ElectricUnicycle)
        );
        db.save_ride_display_preferences("wheel-a", custom.clone())
            .unwrap();
        assert_eq!(
            db.ride_display_preferences("wheel-a", VehicleKind::ElectricUnicycle)
                .unwrap(),
            custom
        );
        // Switching vehicles loads each identity's independent choice.
        let board_default = RideDisplayPreferences::default_for_vehicle(VehicleKind::Onewheel);
        assert!(board_default.show_estimated_range);
        assert_eq!(
            db.ride_display_preferences("board-b", VehicleKind::Onewheel)
                .unwrap(),
            board_default
        );
        assert!(
            !db.ride_display_preferences("wheel-a", VehicleKind::ElectricUnicycle)
                .unwrap()
                .show_estimated_range
        );
        db.shutdown().unwrap();
    }

    // Reopen from disk to prove durable SQLite persistence.
    let reopened = RideDatabase::open(&db_path).unwrap();
    assert_eq!(
        reopened
            .ride_display_preferences("wheel-a", VehicleKind::ElectricUnicycle)
            .unwrap(),
        custom
    );
    assert!(
        !reopened
            .ride_display_preferences("wheel-a", VehicleKind::ElectricUnicycle)
            .unwrap()
            .show_estimated_range
    );
    assert!(
        reopened
            .ride_display_preferences("wheel-a", VehicleKind::ElectricUnicycle)
            .unwrap()
            .use_metric_units
    );
    reopened.shutdown().unwrap();
}

#[test]
fn ride_display_preferences_adds_range_visibility_to_existing_current_schema() {
    let _guard = super::test_guard();
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("ride-range-visibility-migration.sqlite");
    let saved = RideDisplayPreferences {
        face_style: RideFaceStyle::Horizon,
        palette: RidePalette::GraphiteSignal,
        tiles: vec![
            RideTelemetryTileKind::Power,
            RideTelemetryTileKind::TripDistance,
        ],
        show_session_strip: false,
        show_estimated_range: false,
        use_metric_units: false,
        alarm_headroom_permille: 240,
    };
    {
        let db = RideDatabase::open(&db_path).unwrap();
        db.save_ride_display_preferences("wheel-kept", saved.clone())
            .unwrap();
        db.shutdown().unwrap();
    }
    // Model a database from the prior current schema, which has no range visibility column.
    {
        let conn = rusqlite::Connection::open(&db_path).unwrap();
        conn.execute_batch(
            "BEGIN IMMEDIATE;
             ALTER TABLE ride_display_preferences RENAME TO ride_display_preferences_new;
             CREATE TABLE ride_display_preferences (
                 device_identity TEXT PRIMARY KEY NOT NULL CHECK (length(device_identity) BETWEEN 1 AND 512),
                 face_style TEXT NOT NULL CHECK (face_style IN ('horizon')),
                 palette TEXT NOT NULL CHECK (palette IN ('trail_pine', 'graphite_signal', 'system_adaptive')),
                 tiles_csv TEXT NOT NULL CHECK (length(tiles_csv) <= 512),
                 show_session_strip INTEGER NOT NULL CHECK (show_session_strip IN (0, 1)),
                 alarm_headroom_permille INTEGER NOT NULL CHECK (alarm_headroom_permille BETWEEN 50 AND 500)
             );
             INSERT INTO ride_display_preferences
                 (device_identity, face_style, palette, tiles_csv, show_session_strip, alarm_headroom_permille)
             SELECT device_identity, face_style, palette, tiles_csv, show_session_strip, alarm_headroom_permille
               FROM ride_display_preferences_new;
             DROP TABLE ride_display_preferences_new;
             COMMIT;",
        ).unwrap();
    }
    let reopened = RideDatabase::open(&db_path).unwrap();
    let migrated = reopened
        .ride_display_preferences("wheel-kept", VehicleKind::ElectricUnicycle)
        .unwrap();
    assert_eq!(migrated.face_style, saved.face_style);
    assert_eq!(migrated.palette, saved.palette);
    assert_eq!(migrated.tiles, saved.tiles);
    assert_eq!(migrated.show_session_strip, saved.show_session_strip);
    assert_eq!(
        migrated.alarm_headroom_permille,
        saved.alarm_headroom_permille
    );
    assert!(
        migrated.show_estimated_range,
        "legacy rows default to showing existing range"
    );
    assert!(
        !migrated.use_metric_units,
        "legacy rows default to imperial units"
    );
    reopened.shutdown().unwrap();
}

#[test]
fn ride_display_preferences_adds_metric_choice_without_changing_range_choice() {
    let _guard = super::test_guard();
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("ride-metric-units-migration.sqlite");
    let saved = RideDisplayPreferences {
        face_style: RideFaceStyle::Horizon,
        palette: RidePalette::TrailPine,
        tiles: vec![
            RideTelemetryTileKind::Power,
            RideTelemetryTileKind::TripDistance,
        ],
        show_session_strip: false,
        show_estimated_range: false,
        use_metric_units: false,
        alarm_headroom_permille: 225,
    };
    {
        let db = RideDatabase::open(&db_path).unwrap();
        db.save_ride_display_preferences("wheel-kept", saved.clone())
            .unwrap();
        db.shutdown().unwrap();
    }
    {
        let conn = rusqlite::Connection::open(&db_path).unwrap();
        conn.execute_batch(
            "BEGIN IMMEDIATE;
             ALTER TABLE ride_display_preferences RENAME TO ride_display_preferences_new;
             CREATE TABLE ride_display_preferences (
                 device_identity TEXT PRIMARY KEY NOT NULL CHECK (length(device_identity) BETWEEN 1 AND 512),
                 face_style TEXT NOT NULL CHECK (face_style IN ('horizon')),
                 palette TEXT NOT NULL CHECK (palette IN ('trail_pine', 'graphite_signal', 'system_adaptive')),
                 tiles_csv TEXT NOT NULL CHECK (length(tiles_csv) <= 512),
                 show_session_strip INTEGER NOT NULL CHECK (show_session_strip IN (0, 1)),
                 alarm_headroom_permille INTEGER NOT NULL CHECK (alarm_headroom_permille BETWEEN 50 AND 500),
                 show_estimated_range INTEGER NOT NULL DEFAULT 1 CHECK (show_estimated_range IN (0, 1))
             );
             INSERT INTO ride_display_preferences
                 (device_identity, face_style, palette, tiles_csv, show_session_strip, alarm_headroom_permille, show_estimated_range)
             SELECT device_identity, face_style, palette, tiles_csv, show_session_strip, alarm_headroom_permille, show_estimated_range
               FROM ride_display_preferences_new;
             DROP TABLE ride_display_preferences_new;
             COMMIT;",
        ).unwrap();
    }
    let reopened = RideDatabase::open(&db_path).unwrap();
    assert_eq!(
        reopened
            .ride_display_preferences("wheel-kept", VehicleKind::ElectricUnicycle)
            .unwrap(),
        saved
    );
    reopened.shutdown().unwrap();

    // Reopening again leaves exactly one metric preference column.
    let reopened = RideDatabase::open(&db_path).unwrap();
    reopened.shutdown().unwrap();
    let conn = rusqlite::Connection::open(&db_path).unwrap();
    let metric_columns: i64 = conn.query_row(
        "SELECT COUNT(*) FROM pragma_table_info('ride_display_preferences') WHERE name = 'use_metric_units'",
        [],
        |row| row.get(0),
    ).unwrap();
    assert_eq!(metric_columns, 1);
}

#[test]
fn ride_display_preferences_failed_legacy_rebuild_rolls_back_schema_and_rows() {
    let _guard = super::test_guard();
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("ride-display-failed-migration.sqlite");
    {
        let db = RideDatabase::open(&db_path).unwrap();
        db.save_ride_display_preferences(
            "wheel-preserved",
            RideDisplayPreferences {
                face_style: RideFaceStyle::Horizon,
                palette: RidePalette::GraphiteSignal,
                tiles: vec![
                    RideTelemetryTileKind::Power,
                    RideTelemetryTileKind::TripDistance,
                ],
                show_session_strip: false,
                show_estimated_range: false,
                use_metric_units: true,
                alarm_headroom_permille: 220,
            },
        )
        .unwrap();
        db.shutdown().unwrap();
    }
    {
        let connection = rusqlite::Connection::open(&db_path).unwrap();
        connection
            .execute_batch(
                "BEGIN IMMEDIATE;
                 ALTER TABLE ride_display_preferences RENAME TO ride_display_preferences_current;
                 CREATE TABLE ride_display_preferences (
                     device_identity TEXT PRIMARY KEY NOT NULL CHECK (length(device_identity) BETWEEN 1 AND 512),
                     face_style TEXT NOT NULL CHECK (face_style IN ('fused', 'trail_map', 'envelope_ribbon', 'road_sign', 'mechanical_counter', 'swept_arc')),
                     palette TEXT NOT NULL CHECK (palette IN ('trail_pine', 'graphite_signal', 'system_adaptive')),
                     tiles_csv TEXT NOT NULL CHECK (length(tiles_csv) <= 512),
                     show_session_strip INTEGER NOT NULL CHECK (show_session_strip IN (0, 1)),
                     show_envelope_ribbon INTEGER NOT NULL DEFAULT 1 CHECK (show_envelope_ribbon IN (0, 1)),
                     alarm_headroom_permille INTEGER NOT NULL,
                     show_estimated_range INTEGER NOT NULL DEFAULT 1 CHECK (show_estimated_range IN (0, 1))
                 );
                 INSERT INTO ride_display_preferences
                     (device_identity, face_style, palette, tiles_csv, show_session_strip, show_envelope_ribbon, alarm_headroom_permille, show_estimated_range)
                 SELECT device_identity, 'swept_arc', palette, tiles_csv, show_session_strip, 1, 501, show_estimated_range
                   FROM ride_display_preferences_current;
                 DROP TABLE ride_display_preferences_current;
                 COMMIT;",
            )
            .unwrap();
    }

    let snapshot = || {
        let connection = rusqlite::Connection::open(&db_path).unwrap();
        let schema: String = connection
            .query_row(
                "SELECT sql FROM sqlite_schema WHERE type = 'table' AND name = 'ride_display_preferences'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        let mut statement = connection
            .prepare(
                "SELECT * FROM ride_display_preferences WHERE device_identity = 'wheel-preserved'",
            )
            .unwrap();
        let columns: Vec<String> = statement.column_names().map(str::to_owned).collect();
        let values = statement
            .query_row([], |row| {
                (0..columns.len())
                    .map(|index| row.get::<_, rusqlite::types::Value>(index))
                    .collect::<rusqlite::Result<Vec<_>>>()
            })
            .unwrap();
        (schema, columns, values)
    };
    let before = snapshot();
    assert!(RideDatabase::open(&db_path).is_err());
    assert_eq!(snapshot(), before);
    let connection = rusqlite::Connection::open(&db_path).unwrap();
    assert_eq!(
        connection
            .query_row(
                "SELECT COUNT(*) FROM sqlite_schema WHERE type = 'table' AND name = 'ride_display_preferences_migrated'",
                [],
                |row| row.get::<_, i64>(0),
            )
            .unwrap(),
        0,
        "failed rebuild leaves no migration table behind"
    );
}

#[test]
fn ride_display_preferences_rejects_invalid_persisted_flags_and_thresholds() {
    let _guard = super::test_guard();
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("ride-display-invalid-values.sqlite");
    {
        let db = RideDatabase::open(&db_path).unwrap();
        db.save_ride_display_preferences(
            "wheel-invalid-units",
            RideDisplayPreferences::default_for_vehicle(VehicleKind::ElectricUnicycle),
        )
        .unwrap();
        db.save_ride_display_preferences(
            "wheel-invalid-threshold",
            RideDisplayPreferences::default_for_vehicle(VehicleKind::ElectricUnicycle),
        )
        .unwrap();
        db.shutdown().unwrap();
    }
    {
        let connection = rusqlite::Connection::open(&db_path).unwrap();
        connection
            .execute_batch(
                "PRAGMA ignore_check_constraints = ON;
                 UPDATE ride_display_preferences SET use_metric_units = 2 WHERE device_identity = 'wheel-invalid-units';
                 UPDATE ride_display_preferences SET alarm_headroom_permille = 501 WHERE device_identity = 'wheel-invalid-threshold';",
            )
            .unwrap();
    }

    let db = RideDatabase::open(&db_path).unwrap();
    assert!(matches!(
        db.ride_display_preferences("wheel-invalid-units", VehicleKind::ElectricUnicycle),
        Err(StorageError::InvalidStoredValue {
            field: "ride display use_metric_units",
            value,
        }) if value == "2"
    ));
    assert!(matches!(
        db.ride_display_preferences("wheel-invalid-threshold", VehicleKind::ElectricUnicycle),
        Err(StorageError::InvalidStoredValue {
            field: "ride display alarm headroom",
            value,
        }) if value == "501"
    ));
    db.shutdown().unwrap();
}

#[test]
fn horizon_scene_preferences_default_and_round_trip_after_reopen() {
    let _guard = super::test_guard();
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("horizon-scene.sqlite");
    let preferences = HorizonScenePreferences {
        season: HorizonSeason::Winter,
        sky_time: HorizonSkyTime::Dawn,
    };
    {
        let db = RideDatabase::open(&db_path).unwrap();
        assert_eq!(
            db.horizon_scene_preferences("wheel-a").unwrap(),
            HorizonScenePreferences::default()
        );
        assert_eq!(
            HorizonScenePreferences::default(),
            HorizonScenePreferences {
                season: HorizonSeason::Summer,
                sky_time: HorizonSkyTime::Sunset
            }
        );
        assert_eq!(
            db.save_horizon_scene_preferences("wheel-a", preferences)
                .unwrap(),
            preferences
        );
        db.shutdown().unwrap();
    }
    let reopened = RideDatabase::open(&db_path).unwrap();
    assert_eq!(
        reopened.horizon_scene_preferences("wheel-a").unwrap(),
        preferences
    );
    assert_eq!(
        reopened.horizon_scene_preferences("other").unwrap(),
        HorizonScenePreferences::default()
    );
    reopened.shutdown().unwrap();
}

#[test]
fn ride_display_preferences_normalizes_duplicates_and_clamps_threshold_on_save() {
    let _guard = super::test_guard();
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("ride.sqlite");
    let db = RideDatabase::open(&db_path).unwrap();

    db.save_ride_display_preferences(
        "wheel-a",
        RideDisplayPreferences {
            face_style: RideFaceStyle::Horizon,
            palette: RidePalette::SystemAdaptive,
            tiles: vec![
                RideTelemetryTileKind::PackVoltage,
                RideTelemetryTileKind::PackVoltage,
                RideTelemetryTileKind::Roll,
            ],
            show_session_strip: true,
            show_estimated_range: true,
            use_metric_units: false,
            alarm_headroom_permille: 10,
        },
    )
    .unwrap();

    let loaded = db
        .ride_display_preferences("wheel-a", VehicleKind::ElectricUnicycle)
        .unwrap();
    assert_eq!(loaded.face_style, RideFaceStyle::Horizon);
    assert_eq!(loaded.palette, RidePalette::SystemAdaptive);
    assert_eq!(
        loaded.tiles,
        vec![
            RideTelemetryTileKind::PackVoltage,
            RideTelemetryTileKind::Roll
        ]
    );
    assert_eq!(
        loaded.alarm_headroom_permille,
        cutout_core::MIN_ALARM_HEADROOM_PERMILLE
    );
    db.shutdown().unwrap();
}

#[test]
fn ride_display_preferences_falls_back_to_saved_default_before_vehicle_defaults() {
    let _guard = super::test_guard();
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("ride-default-fallback.sqlite");
    let db = RideDatabase::open(&db_path).unwrap();

    let setup_default = RideDisplayPreferences {
        face_style: RideFaceStyle::Horizon,
        palette: RidePalette::GraphiteSignal,
        tiles: vec![
            RideTelemetryTileKind::Power,
            RideTelemetryTileKind::PackVoltage,
        ],
        show_session_strip: false,
        show_estimated_range: true,
        use_metric_units: true,
        alarm_headroom_permille: 220,
    };

    db.save_ride_display_preferences("default", setup_default.clone())
        .unwrap();

    // Newly connected vehicle without a per-device row inherits the saved "default" row.
    assert_eq!(
        db.ride_display_preferences("new-wheel", VehicleKind::ElectricUnicycle)
            .unwrap(),
        setup_default
    );

    // Explicit per-device row overrides the shared "default" row.
    let device_specific = RideDisplayPreferences {
        face_style: RideFaceStyle::Horizon,
        palette: RidePalette::TrailPine,
        tiles: vec![RideTelemetryTileKind::ControllerTemperature],
        show_session_strip: true,
        show_estimated_range: true,
        use_metric_units: false,
        alarm_headroom_permille: 180,
    };
    db.save_ride_display_preferences("new-wheel", device_specific.clone())
        .unwrap();
    assert_eq!(
        db.ride_display_preferences("new-wheel", VehicleKind::ElectricUnicycle)
            .unwrap(),
        device_specific
    );

    db.shutdown().unwrap();
}

#[test]
fn ride_display_preferences_upgrades_five_and_six_face_tables_to_horizon() {
    for (name, old_check, old_value) in [
        (
            "five-face",
            "'fused', 'trail_map', 'envelope_ribbon', 'road_sign', 'mechanical_counter'",
            "trail_map",
        ),
        (
            "six-face",
            "'fused', 'trail_map', 'envelope_ribbon', 'road_sign', 'mechanical_counter', 'swept_arc'",
            "swept_arc",
        ),
    ] {
        let _guard = super::test_guard();
        let dir = tempdir().unwrap();
        let db_path = dir.path().join(format!("ride-upgrade-{name}.sqlite"));
        let seed_prefs = RideDisplayPreferences {
            face_style: RideFaceStyle::Horizon,
            palette: RidePalette::GraphiteSignal,
            tiles: vec![
                RideTelemetryTileKind::Power,
                RideTelemetryTileKind::TripDistance,
            ],
            show_session_strip: false,
            show_estimated_range: true,
            use_metric_units: false,
            alarm_headroom_permille: 270,
        };
        {
            let db = RideDatabase::open(&db_path).unwrap();
            db.save_ride_display_preferences("wheel-legacy", seed_prefs.clone())
                .unwrap();
            db.shutdown().unwrap();
        }

        // Replace table with the legacy CHECK constraint and row value to verify schema upgrade on open.
        {
            let conn = rusqlite::Connection::open(&db_path).unwrap();
            conn.execute_batch(&format!(
                "BEGIN IMMEDIATE;
                 ALTER TABLE ride_display_preferences RENAME TO ride_display_preferences_old;
                 CREATE TABLE ride_display_preferences (
                     device_identity TEXT PRIMARY KEY NOT NULL CHECK (length(device_identity) BETWEEN 1 AND 512),
                     face_style TEXT NOT NULL CHECK (face_style IN ({old_check})),
                     palette TEXT NOT NULL CHECK (palette IN ('trail_pine', 'graphite_signal', 'system_adaptive')),
                     tiles_csv TEXT NOT NULL CHECK (length(tiles_csv) <= 512),
                     show_session_strip INTEGER NOT NULL CHECK (show_session_strip IN (0, 1)),
                     show_envelope_ribbon INTEGER NOT NULL DEFAULT 1 CHECK (show_envelope_ribbon IN (0, 1)),
                     alarm_headroom_permille INTEGER NOT NULL CHECK (alarm_headroom_permille BETWEEN 50 AND 500)
                 );
                 INSERT INTO ride_display_preferences
                     (device_identity, face_style, palette, tiles_csv, show_session_strip, show_envelope_ribbon, alarm_headroom_permille)
                 SELECT device_identity, '{old_value}', palette, tiles_csv, show_session_strip, 1, alarm_headroom_permille
                   FROM ride_display_preferences_old;
                 DROP TABLE ride_display_preferences_old;
                 COMMIT;"
            ))
            .unwrap();
        }

        let db = RideDatabase::open(&db_path).unwrap();
        let migrated = db
            .ride_display_preferences("wheel-legacy", VehicleKind::ElectricUnicycle)
            .unwrap();
        assert_eq!(migrated, seed_prefs);
        db.shutdown().unwrap();

        let reopened = RideDatabase::open(&db_path).unwrap();
        assert_eq!(
            reopened
                .ride_display_preferences("wheel-legacy", VehicleKind::ElectricUnicycle)
                .unwrap(),
            seed_prefs
        );
        reopened.shutdown().unwrap();
    }
}
