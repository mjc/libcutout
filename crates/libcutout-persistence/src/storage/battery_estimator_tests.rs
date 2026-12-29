use super::*;
use cutout_core::{
    BATTERY_OCV_BINS, BatteryEsrSnapshot, BatteryEstimatorChemistry, BatteryOcvSnapshot,
    BatterySocAnchorSource, BatterySocSnapshot,
};
use tempfile::tempdir;

fn sample_ocv_snapshot(chemistry: BatteryEstimatorChemistry) -> BatteryOcvSnapshot {
    let mut q_bins_microamp_hours = [0_u32; BATTERY_OCV_BINS];
    let mut p_bins = [0_u16; BATTERY_OCV_BINS];
    for i in 0..BATTERY_OCV_BINS {
        q_bins_microamp_hours[i] = 100_000 + u32::try_from(i).unwrap() * 25_000;
        p_bins[i] = 10_000 + u16::try_from(i).unwrap() * 500;
    }
    BatteryOcvSnapshot {
        chemistry,
        cells: 16,
        rated_ah_milliamp_hours: 12_500,
        update_count: 42,
        q_bins_microamp_hours,
        p_bins,
    }
}

fn sample_state(pack_fingerprint: u64, updated_at_ms: u64) -> PersistedBatteryEstimatorState {
    PersistedBatteryEstimatorState {
        pack_fingerprint,
        updated_at_ms,
        esr: Some(BatteryEsrSnapshot {
            r_ohm_milliohms: 185,
            r_std_milliohms: 14,
            r_sq_permille: 840,
            update_count: 19,
            fit_age_ms: 4_500,
            valid: true,
        }),
        ocv: Some(sample_ocv_snapshot(BatteryEstimatorChemistry::LiPo)),
        soc: Some(BatterySocSnapshot {
            chemistry: BatteryEstimatorChemistry::LiPo,
            cells: 16,
            rated_ah_milliamp_hours: 12_500,
            soc_permille: 642,
            ah_remaining_microamp_hours: 7_623_750,
            anchor_source: BatterySocAnchorSource::RestedOcv,
            observation_duration_ms: 123_456,
            updated_at_ms,
        }),
    }
}

#[test]
fn fresh_schema_v70_and_v69_upgrade_create_verified_tables_and_preserve_data() {
    let _guard = crate::tests::test_guard();
    let dir = tempdir().unwrap();
    let fresh_path = dir.path().join("fresh.sqlite");
    let db = RideDatabase::open(&fresh_path).unwrap();
    assert_eq!(
        db.battery_estimator_preferences("wheel-fresh").unwrap(),
        PersistedBatteryEstimatorPreferences::default()
    );
    db.shutdown().unwrap();

    let fresh_conn = Connection::open(&fresh_path).unwrap();
    let fresh_version: i64 = fresh_conn
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(fresh_version, CURRENT_SCHEMA_VERSION);
    battery_estimator::verify_schema(&fresh_conn).unwrap();

    // Model an existing schema v69 database with ride_display_preferences rows and no v70 tables.
    let upgrade_path = dir.path().join("v69.sqlite");
    {
        let db = RideDatabase::open(&upgrade_path).unwrap();
        let saved_display = cutout_core::RideDisplayPreferences {
            use_metric_units: true,
            ..cutout_core::RideDisplayPreferences::default_for_vehicle(
                cutout_core::VehicleKind::ElectricUnicycle,
            )
        };
        db.save_ride_display_preferences("wheel-kept", saved_display)
            .unwrap();
        db.shutdown().unwrap();
    }
    {
        let conn = Connection::open(&upgrade_path).unwrap();
        conn.execute_batch(
            "DROP TABLE battery_estimator_preferences;
             DROP TABLE battery_estimator_state;
             PRAGMA user_version = 69;",
        )
        .unwrap();
    }

    let reopened = RideDatabase::open(&upgrade_path).unwrap();
    assert!(
        !reopened
            .battery_estimator_preferences("wheel-kept")
            .unwrap()
            .enabled
    );
    assert!(
        reopened
            .ride_display_preferences("wheel-kept", cutout_core::VehicleKind::ElectricUnicycle)
            .unwrap()
            .use_metric_units
    );
    reopened.shutdown().unwrap();

    let migrated_conn = Connection::open(&upgrade_path).unwrap();
    let migrated_version: i64 = migrated_conn
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(migrated_version, CURRENT_SCHEMA_VERSION);
    battery_estimator::verify_schema(&migrated_conn).unwrap();
}

#[test]
fn preferences_default_round_trip_isolate_devices_and_delete() {
    let _guard = crate::tests::test_guard();
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("estimator-prefs.sqlite");
    let device_a = "ble:same-model:serial-001";
    let device_b = "ble:same-model:serial-002";

    let prefs_a = PersistedBatteryEstimatorPreferences {
        enabled: true,
        mode: PersistedBatteryEstimatorMode::Coulomb,
        chemistry_override: Some(BatteryEstimatorChemistry::LiPo),
        esr_override_milliohms: Some(275),
        ocv_learning_enabled: false,
        updated_at_ms: 1_750_000_000_123,
    };

    {
        let db = RideDatabase::open(&db_path).unwrap();
        let defaults = db.battery_estimator_preferences(device_a).unwrap();
        assert!(!defaults.enabled);
        assert_eq!(defaults.mode, PersistedBatteryEstimatorMode::Esr);
        assert_eq!(defaults.chemistry_override, None);
        assert_eq!(defaults.esr_override_milliohms, None);
        assert!(defaults.ocv_learning_enabled);

        db.save_battery_estimator_preferences(device_a, &prefs_a)
            .unwrap();
        assert_eq!(db.battery_estimator_preferences(device_a).unwrap(), prefs_a);
        // Same-model sibling device remains isolated at disabled defaults.
        assert_eq!(
            db.battery_estimator_preferences(device_b).unwrap(),
            PersistedBatteryEstimatorPreferences::default()
        );
        // Trimmed surrounding whitespace resolves to the same device row.
        assert_eq!(
            db.battery_estimator_preferences(&format!("  {device_a}  "))
                .unwrap(),
            prefs_a
        );
        db.shutdown().unwrap();
    }

    let reopened = RideDatabase::open(&db_path).unwrap();
    assert_eq!(
        reopened.battery_estimator_preferences(device_a).unwrap(),
        prefs_a
    );
    assert!(
        reopened
            .delete_battery_estimator_preferences(device_a)
            .unwrap()
    );
    assert!(
        !reopened
            .delete_battery_estimator_preferences(device_a)
            .unwrap()
    );
    let restored_default = reopened.battery_estimator_preferences(device_a).unwrap();
    assert!(!restored_default.enabled);
    assert_eq!(
        restored_default,
        PersistedBatteryEstimatorPreferences::default()
    );
    reopened.shutdown().unwrap();
}

#[test]
fn invalid_device_identities_and_preference_overrides_are_rejected() {
    let _guard = crate::tests::test_guard();
    let dir = tempdir().unwrap();
    let db = RideDatabase::open(&dir.path().join("estimator-invalid.sqlite")).unwrap();
    let overlong = "a".repeat(513);

    for bad in ["", "   ", "\t\n", overlong.as_str()] {
        assert!(matches!(
            db.battery_estimator_preferences(bad),
            Err(StorageError::InvalidStoredValue {
                field: "device identity",
                ..
            })
        ));
        assert!(matches!(
            db.save_battery_estimator_preferences(
                bad,
                &PersistedBatteryEstimatorPreferences::default()
            ),
            Err(StorageError::InvalidStoredValue {
                field: "device identity",
                ..
            })
        ));
        assert!(matches!(
            db.delete_battery_estimator_preferences(bad),
            Err(StorageError::InvalidStoredValue {
                field: "device identity",
                ..
            })
        ));
        assert!(matches!(
            db.load_battery_estimator_state(bad, 1),
            Err(StorageError::InvalidStoredValue {
                field: "device identity",
                ..
            })
        ));
        assert!(matches!(
            db.save_battery_estimator_state(bad, &sample_state(1, 1)),
            Err(StorageError::InvalidStoredValue {
                field: "device identity",
                ..
            })
        ));
        assert!(matches!(
            db.clear_battery_estimator_state(bad),
            Err(StorageError::InvalidStoredValue {
                field: "device identity",
                ..
            })
        ));
    }

    let bad_esr = PersistedBatteryEstimatorPreferences {
        esr_override_milliohms: Some(0),
        ..PersistedBatteryEstimatorPreferences::default()
    };
    assert!(matches!(
        db.save_battery_estimator_preferences("wheel-a", &bad_esr),
        Err(StorageError::InvalidStoredValue {
            field: "battery estimator esr_override_milliohms",
            ..
        })
    ));

    let bad_chem = PersistedBatteryEstimatorPreferences {
        chemistry_override: Some(BatteryEstimatorChemistry::Unknown),
        ..PersistedBatteryEstimatorPreferences::default()
    };
    assert!(matches!(
        db.save_battery_estimator_preferences("wheel-a", &bad_chem),
        Err(StorageError::InvalidStoredValue {
            field: "battery estimator chemistry_override",
            ..
        })
    ));

    db.shutdown().unwrap();
}

#[test]
fn state_round_trips_high_bit_fingerprint_isolates_mismatches_and_clears() {
    let _guard = crate::tests::test_guard();
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("estimator-state.sqlite");
    let device = "ble:board-alpha";
    // Exercise sign-bit round-tripping through SQLite signed INTEGER storage.
    let pack_fp = 0xFEDC_BA98_7654_3210_u64;
    let state = sample_state(pack_fp, 1_750_000_010_000);

    {
        let db = RideDatabase::open(&db_path).unwrap();
        assert_eq!(
            db.load_battery_estimator_state(device, pack_fp).unwrap(),
            None
        );
        db.save_battery_estimator_state(device, &state).unwrap();
        assert_eq!(
            db.load_battery_estimator_state(device, pack_fp).unwrap(),
            Some(state)
        );
        // Different pack fingerprint must never leak prior pack state.
        assert_eq!(
            db.load_battery_estimator_state(device, pack_fp ^ 1)
                .unwrap(),
            None
        );
        // Different device with identical pack fingerprint remains isolated.
        assert_eq!(
            db.load_battery_estimator_state("ble:board-beta", pack_fp)
                .unwrap(),
            None
        );
        db.shutdown().unwrap();
    }

    let reopened = RideDatabase::open(&db_path).unwrap();
    assert_eq!(
        reopened
            .load_battery_estimator_state(device, pack_fp)
            .unwrap(),
        Some(state)
    );
    // Saving blank/partial state for the same pack fingerprint must preserve learned columns.
    let blank_same_pack = PersistedBatteryEstimatorState {
        pack_fingerprint: pack_fp,
        updated_at_ms: state.updated_at_ms + 1_000,
        esr: None,
        ocv: None,
        soc: None,
    };
    reopened
        .save_battery_estimator_state(device, &blank_same_pack)
        .unwrap();
    assert_eq!(
        reopened
            .load_battery_estimator_state(device, pack_fp)
            .unwrap(),
        Some(state)
    );
    // Saving for a different pack fingerprint replaces the row cleanly.
    let next_pack_fp = pack_fp ^ 0xFF;
    let blank_next_pack = PersistedBatteryEstimatorState {
        pack_fingerprint: next_pack_fp,
        updated_at_ms: state.updated_at_ms + 2_000,
        esr: None,
        ocv: None,
        soc: None,
    };
    reopened
        .save_battery_estimator_state(device, &blank_next_pack)
        .unwrap();
    assert_eq!(
        reopened
            .load_battery_estimator_state(device, next_pack_fp)
            .unwrap(),
        Some(blank_next_pack)
    );
    assert!(reopened.clear_battery_estimator_state(device).unwrap());
    assert!(!reopened.clear_battery_estimator_state(device).unwrap());
    assert_eq!(
        reopened
            .load_battery_estimator_state(device, pack_fp)
            .unwrap(),
        None
    );
    reopened.shutdown().unwrap();
}

#[test]
fn corrupt_or_partial_state_columns_are_rejected_on_decode() {
    let _guard = crate::tests::test_guard();
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("estimator-corrupt.sqlite");
    let pack_fp = 0x0123_4567_89AB_CDEF_u64;
    let device = "ble:corrupt-check";

    {
        let db = RideDatabase::open(&db_path).unwrap();
        db.save_battery_estimator_state(device, &sample_state(pack_fp, 5_000))
            .unwrap();
        db.shutdown().unwrap();
    }

    let conn = Connection::open(&db_path).unwrap();
    // Partial ESR group.
    conn.execute(
        "UPDATE battery_estimator_state SET esr_r_std_milliohms = NULL WHERE device_identity = ?1",
        [device],
    )
    .unwrap();
    let db = RideDatabase::open(&db_path).unwrap();
    assert!(matches!(
        db.load_battery_estimator_state(device, pack_fp),
        Err(StorageError::InvalidStoredValue {
            field: "battery estimator esr state",
            ..
        })
    ));
    db.shutdown().unwrap();

    // Restore ESR, then corrupt OCV blob length while CHECK constraints are bypassed.
    conn.execute_batch(&format!(
        "PRAGMA ignore_check_constraints = ON;
         UPDATE battery_estimator_state
            SET esr_r_std_milliohms = 14,
                ocv_q_bins_le = X'010203'
          WHERE device_identity = '{device}';"
    ))
    .unwrap();
    let db = RideDatabase::open(&db_path).unwrap();
    assert!(matches!(
        db.load_battery_estimator_state(device, pack_fp),
        Err(StorageError::InvalidStoredValue {
            field: "battery estimator ocv_q_bins_le",
            ..
        })
    ));
    db.shutdown().unwrap();

    // Restore OCV blob, then leave partial SoC columns.
    let valid_q = vec![0_u8; BATTERY_OCV_BINS * 4];
    conn.execute(
        "UPDATE battery_estimator_state
            SET ocv_q_bins_le = ?1,
                soc_anchor_source = NULL
          WHERE device_identity = ?2",
        params![valid_q, device],
    )
    .unwrap();
    let db = RideDatabase::open(&db_path).unwrap();
    assert!(matches!(
        db.load_battery_estimator_state(device, pack_fp),
        Err(StorageError::InvalidStoredValue {
            field: "battery estimator soc state",
            ..
        })
    ));
    db.shutdown().unwrap();
}
