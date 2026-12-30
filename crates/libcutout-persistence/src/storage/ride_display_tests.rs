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
        assert_eq!(
            db.charging_stop_prompt_history(first_ride).unwrap(),
            [] as [(i32, i32); 0]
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
