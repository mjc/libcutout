use crate::RideDatabase;
use cutout_core::{
    RideDisplayPreferences, RideFaceStyle, RidePalette, RideTelemetryTileKind, VehicleKind,
};
use tempfile::tempdir;

#[test]
fn ride_display_preferences_round_trip_per_device_and_reopen() {
    let _guard = super::test_guard();
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("ride.sqlite");

    let custom = RideDisplayPreferences {
        face_style: RideFaceStyle::TrailMap,
        palette: RidePalette::GraphiteSignal,
        tiles: vec![
            RideTelemetryTileKind::Power,
            RideTelemetryTileKind::PackVoltage,
            RideTelemetryTileKind::Pitch,
            RideTelemetryTileKind::GpsSpeed,
        ],
        show_session_strip: false,
        show_envelope_ribbon: false,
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
        // Unrelated vehicle keeps its own vehicle-class default.
        assert_eq!(
            db.ride_display_preferences("board-b", VehicleKind::Onewheel)
                .unwrap(),
            RideDisplayPreferences::default_for_vehicle(VehicleKind::Onewheel)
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
            face_style: RideFaceStyle::RoadSign,
            palette: RidePalette::SystemAdaptive,
            tiles: vec![
                RideTelemetryTileKind::PackVoltage,
                RideTelemetryTileKind::PackVoltage,
                RideTelemetryTileKind::Roll,
            ],
            show_session_strip: true,
            show_envelope_ribbon: true,
            alarm_headroom_permille: 10,
        },
    )
    .unwrap();

    let loaded = db
        .ride_display_preferences("wheel-a", VehicleKind::ElectricUnicycle)
        .unwrap();
    assert_eq!(loaded.face_style, RideFaceStyle::RoadSign);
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
        face_style: RideFaceStyle::RoadSign,
        palette: RidePalette::GraphiteSignal,
        tiles: vec![
            RideTelemetryTileKind::Power,
            RideTelemetryTileKind::PackVoltage,
        ],
        show_session_strip: false,
        show_envelope_ribbon: true,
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
        face_style: RideFaceStyle::TrailMap,
        palette: RidePalette::TrailPine,
        tiles: vec![RideTelemetryTileKind::ControllerTemperature],
        show_session_strip: true,
        show_envelope_ribbon: false,
        alarm_headroom_permille: 180,
    };
    db.save_ride_display_preferences("new-wheel", device_specific.clone())
        .unwrap();
    assert_eq!(
        db.ride_display_preferences("new-wheel", VehicleKind::ElectricUnicycle)
            .unwrap(),
        device_specific
    );

    let swept = RideDisplayPreferences {
        face_style: RideFaceStyle::SweptArc,
        ..device_specific
    };
    db.save_ride_display_preferences("new-wheel", swept.clone())
        .unwrap();
    assert_eq!(
        db.ride_display_preferences("new-wheel", VehicleKind::ElectricUnicycle)
            .unwrap(),
        swept
    );

    db.shutdown().unwrap();
}

#[test]
fn ride_display_preferences_upgrades_existing_table_check_constraint_for_swept_arc() {
    let _guard = super::test_guard();
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("ride-upgrade-swept-arc.sqlite");
    {
        let db = RideDatabase::open(&db_path).unwrap();
        db.save_ride_display_preferences(
            "wheel-legacy",
            RideDisplayPreferences {
                face_style: RideFaceStyle::TrailMap,
                ..RideDisplayPreferences::default_for_vehicle(VehicleKind::ElectricUnicycle)
            },
        )
        .unwrap();
        db.shutdown().unwrap();
    }

    // Replace table with the pre-swept-arc CHECK constraint to verify schema upgrade on open.
    {
        let conn = rusqlite::Connection::open(&db_path).unwrap();
        conn.execute_batch(
            "BEGIN IMMEDIATE;
             ALTER TABLE ride_display_preferences RENAME TO ride_display_preferences_old;
             CREATE TABLE ride_display_preferences (
                 device_identity TEXT PRIMARY KEY NOT NULL CHECK (length(device_identity) BETWEEN 1 AND 512),
                 face_style TEXT NOT NULL CHECK (face_style IN ('fused', 'trail_map', 'envelope_ribbon', 'road_sign', 'mechanical_counter')),
                 palette TEXT NOT NULL CHECK (palette IN ('trail_pine', 'graphite_signal', 'system_adaptive')),
                 tiles_csv TEXT NOT NULL CHECK (length(tiles_csv) <= 512),
                 show_session_strip INTEGER NOT NULL CHECK (show_session_strip IN (0, 1)),
                 show_envelope_ribbon INTEGER NOT NULL CHECK (show_envelope_ribbon IN (0, 1)),
                 alarm_headroom_permille INTEGER NOT NULL CHECK (alarm_headroom_permille BETWEEN 50 AND 500)
             );
             INSERT INTO ride_display_preferences SELECT * FROM ride_display_preferences_old;
             DROP TABLE ride_display_preferences_old;
             COMMIT;",
        )
        .unwrap();
    }

    let db = RideDatabase::open(&db_path).unwrap();
    let legacy = db
        .ride_display_preferences("wheel-legacy", VehicleKind::ElectricUnicycle)
        .unwrap();
    assert_eq!(legacy.face_style, RideFaceStyle::TrailMap);

    let swept = RideDisplayPreferences {
        face_style: RideFaceStyle::SweptArc,
        ..legacy
    };
    db.save_ride_display_preferences("wheel-legacy", swept.clone())
        .unwrap();
    assert_eq!(
        db.ride_display_preferences("wheel-legacy", VehicleKind::ElectricUnicycle)
            .unwrap(),
        swept
    );
    db.shutdown().unwrap();
}
