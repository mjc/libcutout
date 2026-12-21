use crate::{GarageVehicleRecord, RideDatabase, StorageError};
use cutout_core::{BatteryPackDraft, BatteryPackSelection, SeriesCount, VehicleKind};
use tempfile::tempdir;

#[test]
fn garage_vehicles_upsert_preserves_optional_fields_and_orders_most_recent_first() {
    let _guard = super::test_guard();
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("garage.sqlite");

    {
        let db = RideDatabase::open(&db_path).unwrap();
        assert_eq!(db.list_garage_vehicles().unwrap(), Vec::new());

        db.upsert_garage_vehicle(GarageVehicleRecord {
            platform_identifier: "wheel-b".to_owned(),
            display_name: "Begode Falcon".to_owned(),
            nickname: Some("Daily".to_owned()),
            vehicle_kind: VehicleKind::ElectricUnicycle,
            last_connected_at_ms: 1_000,
            last_battery_percent: Some(82),
            last_voltage_mv: Some(96_400),
            last_odometer_mm: Some(1_250_000_000),
            battery_observed_at_ms: Some(950),
        })
        .unwrap();

        db.upsert_garage_vehicle(GarageVehicleRecord {
            platform_identifier: "wheel-a".to_owned(),
            display_name: "Onewheel GT".to_owned(),
            nickname: None,
            vehicle_kind: VehicleKind::Onewheel,
            last_connected_at_ms: 2_000,
            last_battery_percent: Some(64),
            last_voltage_mv: None,
            last_odometer_mm: None,
            battery_observed_at_ms: Some(1_950),
        })
        .unwrap();

        // Reconnect wheel-b without new battery/voltage/odometer/nickname -> preserves existing values.
        db.upsert_garage_vehicle(GarageVehicleRecord {
            platform_identifier: "wheel-b".to_owned(),
            display_name: "Begode Falcon Pro".to_owned(),
            nickname: None,
            vehicle_kind: VehicleKind::Unknown,
            last_connected_at_ms: 2_000,
            last_battery_percent: None,
            last_voltage_mv: None,
            last_odometer_mm: None,
            battery_observed_at_ms: None,
        })
        .unwrap();

        // Tie on last_connected_at_ms = 2_000 orders by platform_identifier ASC: wheel-a before wheel-b.
        let listed = db.list_garage_vehicles().unwrap();
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].platform_identifier, "wheel-a");
        assert_eq!(listed[1].platform_identifier, "wheel-b");
        assert_eq!(listed[1].display_name, "Begode Falcon Pro");
        assert_eq!(listed[1].nickname.as_deref(), Some("Daily"));
        assert_eq!(listed[1].vehicle_kind, VehicleKind::ElectricUnicycle);
        assert_eq!(listed[1].last_battery_percent, Some(82));
        assert_eq!(listed[1].last_voltage_mv, Some(96_400));
        assert_eq!(listed[1].last_odometer_mm, Some(1_250_000_000));
        assert_eq!(listed[1].battery_observed_at_ms, Some(950));

        // Upsert with Some updates those fields.
        db.upsert_garage_vehicle(GarageVehicleRecord {
            platform_identifier: "wheel-b".to_owned(),
            display_name: "Begode Falcon Pro".to_owned(),
            nickname: Some("Trail".to_owned()),
            vehicle_kind: VehicleKind::ElectricUnicycle,
            last_connected_at_ms: 3_000,
            last_battery_percent: Some(51),
            last_voltage_mv: Some(89_100),
            last_odometer_mm: Some(1_270_000_000),
            battery_observed_at_ms: Some(2_990),
        })
        .unwrap();

        let after_update = db.list_garage_vehicles().unwrap();
        assert_eq!(after_update[0].platform_identifier, "wheel-b");
        assert_eq!(after_update[0].nickname.as_deref(), Some("Trail"));
        assert_eq!(after_update[0].last_battery_percent, Some(51));
        assert_eq!(after_update[0].last_voltage_mv, Some(89_100));
        assert_eq!(after_update[0].last_odometer_mm, Some(1_270_000_000));
        assert_eq!(after_update[0].battery_observed_at_ms, Some(2_990));

        db.shutdown().unwrap();
    }

    // Reopen from disk to prove durable SQLite persistence.
    let reopened = RideDatabase::open(&db_path).unwrap();
    let persisted = reopened.list_garage_vehicles().unwrap();
    assert_eq!(persisted.len(), 2);
    assert_eq!(persisted[0].platform_identifier, "wheel-b");
    assert_eq!(persisted[0].nickname.as_deref(), Some("Trail"));
    reopened.shutdown().unwrap();
}

#[test]
fn rider_battery_pack_is_isolated_persisted_and_revision_guarded() {
    let _guard = super::test_guard();
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("garage-batteries.sqlite");
    let first = garage_vehicle("vehicle-a", VehicleKind::ElectricUnicycle);
    let second = garage_vehicle("vehicle-b", VehicleKind::Onewheel);
    let draft = BatteryPackDraft::new(
        BatteryPackSelection::AmpHoursAtNominalVoltage {
            milli_amp_hours: 10_500,
            nominal_voltage_millivolts: 74_000,
        },
        Some(SeriesCount::new(20)),
        Some("vesc:li-ion:20s:10500mah".to_owned()),
    )
    .unwrap();

    let database = RideDatabase::open(&db_path).unwrap();
    database.upsert_garage_vehicle(first).unwrap();
    database.upsert_garage_vehicle(second).unwrap();
    assert_eq!(database.get_garage_battery_pack("vehicle-a").unwrap(), None);

    let saved = database
        .compare_and_set_garage_battery_pack("vehicle-a", 0, Some(draft.clone()))
        .unwrap();
    assert_eq!(saved.revision, 1);
    assert_eq!(saved.draft, Some(draft.clone()));
    assert_eq!(
        database.get_garage_battery_pack("vehicle-b").unwrap(),
        None,
        "same model/name must not share an installed-pack choice"
    );
    assert!(matches!(
        database.compare_and_set_garage_battery_pack("vehicle-a", 0, Some(draft.clone())),
        Err(StorageError::BatteryPackRevisionConflict {
            expected: 0,
            actual: 1
        })
    ));
    database.shutdown().unwrap();

    let reopened = RideDatabase::open(&db_path).unwrap();
    assert_eq!(
        reopened.get_garage_battery_pack("vehicle-a").unwrap(),
        Some(saved)
    );
    let cleared = reopened.clear_garage_battery_pack("vehicle-a", 1).unwrap();
    assert_eq!(cleared.revision, 2);
    assert_eq!(cleared.draft, None);
    assert!(matches!(
        reopened.compare_and_set_garage_battery_pack("vehicle-a", 1, Some(draft)),
        Err(StorageError::BatteryPackRevisionConflict {
            expected: 1,
            actual: 2
        })
    ));
    reopened.remove_garage_vehicle("vehicle-a").unwrap();
    reopened.remove_garage_vehicle("vehicle-a").unwrap();
    assert!(matches!(
        reopened.get_garage_battery_pack("vehicle-a"),
        Err(StorageError::NotFound)
    ));
    reopened.shutdown().unwrap();
}

#[test]
fn rider_battery_pack_rejects_invalid_identity_and_unknown_garage() {
    let _guard = super::test_guard();
    let dir = tempdir().unwrap();
    let database = RideDatabase::open(&dir.path().join("garage-battery-invalid.sqlite")).unwrap();
    assert!(matches!(
        database.compare_and_set_garage_battery_pack("missing", 0, None),
        Err(StorageError::NotFound)
    ));
    assert!(database.get_garage_battery_pack(" ").is_err());
    database.shutdown().unwrap();
}

fn garage_vehicle(platform_identifier: &str, vehicle_kind: VehicleKind) -> GarageVehicleRecord {
    GarageVehicleRecord {
        platform_identifier: platform_identifier.to_owned(),
        display_name: "same display name".to_owned(),
        nickname: None,
        vehicle_kind,
        last_connected_at_ms: 1,
        last_battery_percent: None,
        last_voltage_mv: None,
        last_odometer_mm: None,
        battery_observed_at_ms: None,
    }
}

#[test]
fn garage_vehicles_rename_remove_and_validation() {
    let _guard = super::test_guard();
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("garage-rename.sqlite");
    let db = RideDatabase::open(&db_path).unwrap();

    assert!(matches!(
        db.rename_garage_vehicle("missing-wheel", Some("Ghost")),
        Err(StorageError::NotFound)
    ));

    db.upsert_garage_vehicle(GarageVehicleRecord {
        platform_identifier: "scooter-1".to_owned(),
        display_name: "Ninebot Max".to_owned(),
        nickname: None,
        vehicle_kind: VehicleKind::Scooter,
        last_connected_at_ms: 5_000,
        last_battery_percent: Some(100),
        last_voltage_mv: Some(42_000),
        last_odometer_mm: Some(500_000),
        battery_observed_at_ms: Some(4_900),
    })
    .unwrap();

    db.rename_garage_vehicle("scooter-1", Some("  Errand Run  "))
        .unwrap();
    let renamed = db.list_garage_vehicles().unwrap();
    assert_eq!(renamed[0].nickname.as_deref(), Some("Errand Run"));

    // Blank nickname clears it.
    db.rename_garage_vehicle("scooter-1", Some("   ")).unwrap();
    let cleared = db.list_garage_vehicles().unwrap();
    assert_eq!(cleared[0].nickname, None);

    // Out-of-range battery is rejected cleanly.
    assert!(matches!(
        db.upsert_garage_vehicle(GarageVehicleRecord {
            platform_identifier: "scooter-1".to_owned(),
            display_name: "Ninebot Max".to_owned(),
            nickname: None,
            vehicle_kind: VehicleKind::Scooter,
            last_connected_at_ms: 6_000,
            last_battery_percent: Some(101),
            last_voltage_mv: None,
            last_odometer_mm: None,
            battery_observed_at_ms: Some(5_900),
        }),
        Err(StorageError::InvalidStoredValue { .. })
    ));

    db.remove_garage_vehicle("scooter-1").unwrap();
    assert_eq!(db.list_garage_vehicles().unwrap(), Vec::new());
    // Removing an absent vehicle is idempotent.
    db.remove_garage_vehicle("scooter-1").unwrap();

    db.shutdown().unwrap();
}

#[test]
fn garage_battery_snapshot_updates_atomically_without_freshening_stale_percent() {
    let _guard = super::test_guard();
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("garage-battery-atomicity.sqlite");
    let db = RideDatabase::open(&db_path).unwrap();

    // Monday: observed both battery % and pack voltage.
    db.upsert_garage_vehicle(GarageVehicleRecord {
        platform_identifier: "euc-atomic".to_owned(),
        display_name: "InMotion V14".to_owned(),
        nickname: None,
        vehicle_kind: VehicleKind::ElectricUnicycle,
        last_connected_at_ms: 10_000,
        last_battery_percent: Some(80),
        last_voltage_mv: Some(118_000),
        last_odometer_mm: None,
        battery_observed_at_ms: Some(10_000),
    })
    .unwrap();

    // Friday: voltage-only observation arrives with a newer timestamp -> must not pair Monday's 80% with Friday's timestamp.
    db.upsert_garage_vehicle(GarageVehicleRecord {
        platform_identifier: "euc-atomic".to_owned(),
        display_name: "InMotion V14".to_owned(),
        nickname: None,
        vehicle_kind: VehicleKind::ElectricUnicycle,
        last_connected_at_ms: 50_000,
        last_battery_percent: None,
        last_voltage_mv: Some(121_500),
        last_odometer_mm: Some(10_000_000),
        battery_observed_at_ms: Some(50_000),
    })
    .unwrap();

    let after_voltage_only = db.list_garage_vehicles().unwrap();
    assert_eq!(after_voltage_only[0].last_battery_percent, None);
    assert_eq!(after_voltage_only[0].last_voltage_mv, Some(121_500));
    assert_eq!(after_voltage_only[0].battery_observed_at_ms, Some(50_000));

    // Out-of-order older observation must not overwrite Friday's newer metadata, odometer, or battery snapshot.
    db.upsert_garage_vehicle(GarageVehicleRecord {
        platform_identifier: "euc-atomic".to_owned(),
        display_name: "Stale Name".to_owned(),
        nickname: None,
        vehicle_kind: VehicleKind::Onewheel,
        last_connected_at_ms: 20_000,
        last_battery_percent: Some(75),
        last_voltage_mv: Some(117_000),
        last_odometer_mm: Some(9_000_000),
        battery_observed_at_ms: Some(20_000),
    })
    .unwrap();

    let after_stale = db.list_garage_vehicles().unwrap();
    assert_eq!(after_stale[0].display_name, "InMotion V14");
    assert_eq!(after_stale[0].vehicle_kind, VehicleKind::ElectricUnicycle);
    assert_eq!(after_stale[0].last_connected_at_ms, 50_000);
    assert_eq!(after_stale[0].last_battery_percent, None);
    assert_eq!(after_stale[0].last_voltage_mv, Some(121_500));
    assert_eq!(after_stale[0].last_odometer_mm, Some(10_000_000));
    assert_eq!(after_stale[0].battery_observed_at_ms, Some(50_000));

    // Zero timestamp is normalized to None and preserves existing snapshot.
    db.upsert_garage_vehicle(GarageVehicleRecord {
        platform_identifier: "euc-atomic".to_owned(),
        display_name: "InMotion V14".to_owned(),
        nickname: None,
        vehicle_kind: VehicleKind::ElectricUnicycle,
        last_connected_at_ms: 60_000,
        last_battery_percent: Some(99),
        last_voltage_mv: None,
        last_odometer_mm: None,
        battery_observed_at_ms: Some(0),
    })
    .unwrap();

    let after_zero_ts = db.list_garage_vehicles().unwrap();
    assert_eq!(after_zero_ts[0].last_connected_at_ms, 60_000);
    assert_eq!(after_zero_ts[0].last_battery_percent, None);
    assert_eq!(after_zero_ts[0].last_voltage_mv, Some(121_500));
    assert_eq!(after_zero_ts[0].battery_observed_at_ms, Some(50_000));

    // Timestamps beyond i64::MAX fail with InvalidStoredValue rather than raw SQLite bind errors.
    // (Covered in garage_upsert_guards_same_ms_merge_stale_nickname_and_u64_bounds below.)
    db.shutdown().unwrap();
}

#[test]
fn garage_upsert_guards_same_ms_merge_stale_nickname_and_u64_bounds() {
    let _guard = super::test_guard();
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("garage-guards.sqlite");
    let db = RideDatabase::open(&db_path).unwrap();

    db.upsert_garage_vehicle(GarageVehicleRecord {
        platform_identifier: "euc-atomic".to_owned(),
        display_name: "InMotion V14".to_owned(),
        nickname: None,
        vehicle_kind: VehicleKind::ElectricUnicycle,
        last_connected_at_ms: 50_000,
        last_battery_percent: None,
        last_voltage_mv: Some(121_500),
        last_odometer_mm: Some(10_000_000),
        battery_observed_at_ms: Some(50_000),
    })
    .unwrap();

    // Same-millisecond partial battery update merges rather than wiping the peer reading.
    db.upsert_garage_vehicle(GarageVehicleRecord {
        platform_identifier: "euc-atomic".to_owned(),
        display_name: "InMotion V14".to_owned(),
        nickname: Some("Space Cadet".to_owned()),
        vehicle_kind: VehicleKind::ElectricUnicycle,
        last_connected_at_ms: 60_000,
        last_battery_percent: Some(88),
        last_voltage_mv: None,
        last_odometer_mm: None,
        battery_observed_at_ms: Some(50_000),
    })
    .unwrap();
    let after_same_ms = db.list_garage_vehicles().unwrap();
    assert_eq!(after_same_ms[0].last_battery_percent, Some(88));
    assert_eq!(after_same_ms[0].last_voltage_mv, Some(121_500));
    assert_eq!(after_same_ms[0].nickname.as_deref(), Some("Space Cadet"));

    // Out-of-order older upsert with an older nickname must not overwrite the newer nickname.
    db.upsert_garage_vehicle(GarageVehicleRecord {
        platform_identifier: "euc-atomic".to_owned(),
        display_name: "InMotion V14".to_owned(),
        nickname: Some("Old Nickname".to_owned()),
        vehicle_kind: VehicleKind::ElectricUnicycle,
        last_connected_at_ms: 40_000,
        last_battery_percent: None,
        last_voltage_mv: None,
        last_odometer_mm: None,
        battery_observed_at_ms: None,
    })
    .unwrap();
    assert_eq!(
        db.list_garage_vehicles().unwrap()[0].nickname.as_deref(),
        Some("Space Cadet")
    );

    // Timestamps beyond i64::MAX fail with InvalidStoredValue rather than raw SQLite bind errors.
    assert!(matches!(
        db.upsert_garage_vehicle(GarageVehicleRecord {
            platform_identifier: "euc-atomic".to_owned(),
            display_name: "InMotion V14".to_owned(),
            nickname: None,
            vehicle_kind: VehicleKind::ElectricUnicycle,
            last_connected_at_ms: u64::MAX,
            last_battery_percent: None,
            last_voltage_mv: None,
            last_odometer_mm: None,
            battery_observed_at_ms: None,
        }),
        Err(StorageError::InvalidStoredValue { .. })
    ));

    db.shutdown().unwrap();
}

#[test]
fn remove_garage_vehicle_clears_matching_device_pointers_only() {
    let _guard = super::test_guard();
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("garage-remove-pointers.sqlite");
    let db = RideDatabase::open(&db_path).unwrap();

    for (id, name) in [("wheel-a", "Wheel A"), ("wheel-b", "Wheel B")] {
        db.upsert_garage_vehicle(GarageVehicleRecord {
            platform_identifier: id.to_owned(),
            display_name: name.to_owned(),
            nickname: None,
            vehicle_kind: VehicleKind::ElectricUnicycle,
            last_connected_at_ms: 10_000,
            last_battery_percent: None,
            last_voltage_mv: None,
            last_odometer_mm: None,
            battery_observed_at_ms: None,
        })
        .unwrap();
    }

    db.save_selected_device("wheel-a", 11_000).unwrap();
    db.remember_last_connected_device("wheel-a", 11_000)
        .unwrap();
    // Removing a different vehicle must leave wheel-a pointers intact.
    db.remove_garage_vehicle("wheel-b").unwrap();
    assert_eq!(db.selected_device().unwrap().as_deref(), Some("wheel-a"));
    assert_eq!(
        db.last_connected_device().unwrap().as_deref(),
        Some("wheel-a")
    );

    // Removing the active vehicle clears both pointers atomically.
    db.remove_garage_vehicle("wheel-a").unwrap();
    assert_eq!(db.selected_device().unwrap(), None);
    assert_eq!(db.last_connected_device().unwrap(), None);

    db.shutdown().unwrap();
}
