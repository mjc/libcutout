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

    db.shutdown().unwrap();
}
