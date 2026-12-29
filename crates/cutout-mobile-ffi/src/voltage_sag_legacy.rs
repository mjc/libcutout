//! Rust-owned interpretation of legacy `UserDefaults` voltage-sag records.

use cutout_core::{EffectiveResistance, VoltageSagEstimator, VoltageSagModel};
use libcutout_persistence::{VoltageSagLegacyImport, VoltageSagModelRecord};
use serde::{Deserialize, Serialize};

use crate::{
    MobileRideDatabaseError, MobileVoltageSagModelDto, RideDatabaseHandle, map_ride_database_error,
};

const LEGACY_SCHEMA_VERSION: u16 = 1;

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct LegacyRecord {
    schema_version: u16,
    device_identity: String,
    effective_resistance_milliohms: u32,
    observations: u16,
    hardware_verified: bool,
    last_learned_wall_clock_milliseconds: i64,
}

/// Decision Rust made after inspecting one legacy defaults value.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileVoltageSagLegacyDecision {
    /// An empty defaults value is a pending database deletion.
    Tombstone,
    /// The value is malformed or fails Rust-owned identity/model validation.
    Invalid,
    /// A valid record can be copied to the database.
    Migrate {
        model: MobileVoltageSagModelDto,
        learned_at_milliseconds: u64,
    },
}

/// Outcome of atomically reconciling `SQLite` with an optional legacy `UserDefaults` record.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileVoltageSagReconcileResultDto {
    /// Active surviving model from `SQLite` after timestamp and tombstone precedence are applied.
    pub model: Option<MobileVoltageSagModelDto>,
    /// Whether the caller may remove the legacy `UserDefaults` key now that `SQLite` owns the state.
    pub clear_legacy: bool,
}

#[uniffi::export]
impl RideDatabaseHandle {
    /// Reconciles an optional legacy `UserDefaults` voltage-sag entry against `SQLite` atomically.
    ///
    /// Newer `SQLite` rows and equal-or-newer durable deletion tombstones always win over older
    /// legacy records. On error, no change is committed and the caller must keep the legacy entry
    /// so migration can retry.
    ///
    /// # Errors
    ///
    /// Returns a typed database error when the identity or worker is invalid or `SQLite` fails.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI owns boundary strings and byte buffers"
    )]
    pub fn reconcile_voltage_sag_model(
        &self,
        device_identity: String,
        legacy_bytes: Option<Vec<u8>>,
        now_milliseconds: u64,
    ) -> Result<MobileVoltageSagReconcileResultDto, MobileRideDatabaseError> {
        let legacy = legacy_bytes.map(|bytes| {
            match inspect_voltage_sag_legacy_record(device_identity.clone(), bytes) {
                MobileVoltageSagLegacyDecision::Invalid => VoltageSagLegacyImport::Invalid,
                MobileVoltageSagLegacyDecision::Tombstone => VoltageSagLegacyImport::Tombstone,
                MobileVoltageSagLegacyDecision::Migrate {
                    model,
                    learned_at_milliseconds,
                } => VoltageSagLegacyImport::Record(VoltageSagModelRecord {
                    schema_version: model.schema_version,
                    effective_resistance_milliohms: model.effective_resistance_milliohms,
                    observations: model.observations,
                    hardware_verified: model.hardware_verified,
                    last_learned_wall_clock_milliseconds: learned_at_milliseconds,
                }),
            }
        });
        let result = self
            .inner
            .reconcile_voltage_sag_model(&device_identity, legacy, now_milliseconds)
            .map_err(map_ride_database_error)?;
        Ok(MobileVoltageSagReconcileResultDto {
            model: result.active_model.map(|model| MobileVoltageSagModelDto {
                schema_version: model.schema_version,
                effective_resistance_milliohms: model.effective_resistance_milliohms,
                observations: model.observations,
                hardware_verified: model.hardware_verified,
            }),
            clear_legacy: result.clear_legacy,
        })
    }

    /// Validates a learned voltage-sag model against Rust rules and stores it in `SQLite` when it
    /// is at least as new as the existing row and strictly newer than any durable tombstone.
    ///
    /// Returns `Ok(false)` when the model fails validation without writing to `SQLite`.
    ///
    /// # Errors
    ///
    /// Returns a typed database error when the identity or worker is invalid or `SQLite` fails.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI owns boundary strings"
    )]
    pub fn save_validated_voltage_sag_model(
        &self,
        device_identity: String,
        model: MobileVoltageSagModelDto,
        learned_at_milliseconds: u64,
    ) -> Result<bool, MobileRideDatabaseError> {
        if model.schema_version != LEGACY_SCHEMA_VERSION
            || !valid_model(model.effective_resistance_milliohms, model.observations)
        {
            return Ok(false);
        }
        self.inner
            .save_voltage_sag_model(
                &device_identity,
                VoltageSagModelRecord {
                    schema_version: model.schema_version,
                    effective_resistance_milliohms: model.effective_resistance_milliohms,
                    observations: model.observations,
                    hardware_verified: model.hardware_verified,
                    last_learned_wall_clock_milliseconds: learned_at_milliseconds,
                },
            )
            .map_err(map_ride_database_error)?;
        Ok(true)
    }

    /// Removes a learned voltage-sag model and records a durable deletion tombstone at least as
    /// new as `deleted_at_milliseconds`.
    ///
    /// # Errors
    ///
    /// Returns a typed database error when the identity or worker is invalid or `SQLite` fails.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI owns boundary strings"
    )]
    pub fn remove_voltage_sag_model_at(
        &self,
        device_identity: String,
        deleted_at_milliseconds: u64,
    ) -> Result<(), MobileRideDatabaseError> {
        self.inner
            .remove_voltage_sag_model_at(&device_identity, deleted_at_milliseconds)
            .map_err(map_ride_database_error)
    }
}

/// Parses, identifies and validates a legacy record using the Rust model rules.
#[uniffi::export]
#[must_use]
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI exports own strings and byte buffers"
)]
pub fn inspect_voltage_sag_legacy_record(
    device_identity: String,
    bytes: Vec<u8>,
) -> MobileVoltageSagLegacyDecision {
    if bytes.is_empty() {
        return MobileVoltageSagLegacyDecision::Tombstone;
    }
    let Ok(record) = serde_json::from_slice::<LegacyRecord>(&bytes) else {
        return MobileVoltageSagLegacyDecision::Invalid;
    };
    if device_identity.is_empty()
        || record.device_identity != device_identity
        || record.schema_version != LEGACY_SCHEMA_VERSION
        || !valid_model(record.effective_resistance_milliohms, record.observations)
    {
        return MobileVoltageSagLegacyDecision::Invalid;
    }

    MobileVoltageSagLegacyDecision::Migrate {
        model: MobileVoltageSagModelDto {
            schema_version: record.schema_version,
            effective_resistance_milliohms: record.effective_resistance_milliohms,
            observations: record.observations,
            hardware_verified: record.hardware_verified,
        },
        learned_at_milliseconds: u64::try_from(record.last_learned_wall_clock_milliseconds)
            .unwrap_or(0),
    }
}

/// Encodes a fallback record after validating it against the Rust model rules.
#[uniffi::export]
#[must_use]
pub fn encode_voltage_sag_legacy_record(
    device_identity: String,
    model: MobileVoltageSagModelDto,
    learned_at_milliseconds: u64,
) -> Option<Vec<u8>> {
    if device_identity.is_empty()
        || model.schema_version != LEGACY_SCHEMA_VERSION
        || !valid_model(model.effective_resistance_milliohms, model.observations)
    {
        return None;
    }
    let record = LegacyRecord {
        schema_version: model.schema_version,
        device_identity,
        effective_resistance_milliohms: model.effective_resistance_milliohms,
        observations: model.observations,
        hardware_verified: model.hardware_verified,
        last_learned_wall_clock_milliseconds: i64::try_from(learned_at_milliseconds)
            .unwrap_or(i64::MAX),
    };
    serde_json::to_vec(&record).ok()
}

fn valid_model(resistance_milliohms: u32, observations: u16) -> bool {
    let model = VoltageSagModel::new(
        EffectiveResistance::from_milliohms(resistance_milliohms),
        observations,
        false,
    );
    VoltageSagEstimator::new().restore_model(model)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_record(identity: &str) -> Vec<u8> {
        serde_json::to_vec(&LegacyRecord {
            schema_version: 1,
            device_identity: identity.to_owned(),
            effective_resistance_milliohms: 125,
            observations: 7,
            hardware_verified: true,
            last_learned_wall_clock_milliseconds: 1_234,
        })
        .unwrap()
    }

    #[test]
    fn legacy_swift_json_survives_migration_and_fallback() {
        let bytes = br#"{"schemaVersion":1,"deviceIdentity":"wheel-a","effectiveResistanceMilliohms":125,"observations":7,"hardwareVerified":true,"lastLearnedWallClockMilliseconds":1234}"#;
        let MobileVoltageSagLegacyDecision::Migrate {
            model,
            learned_at_milliseconds,
        } = inspect_voltage_sag_legacy_record("wheel-a".to_owned(), bytes.to_vec())
        else {
            panic!("the record produced by Swift JSONEncoder must migrate");
        };
        assert_eq!(learned_at_milliseconds, 1234);
        let fallback =
            encode_voltage_sag_legacy_record("wheel-a".to_owned(), model, learned_at_milliseconds)
                .unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&fallback).unwrap(),
            serde_json::from_slice::<serde_json::Value>(bytes).unwrap()
        );
    }

    #[test]
    fn migration_accepts_matching_valid_record_and_clamps_negative_timestamp() {
        let bytes = serde_json::to_vec(&LegacyRecord {
            schema_version: 1,
            device_identity: "wheel-a".to_owned(),
            effective_resistance_milliohms: 125,
            observations: 7,
            hardware_verified: true,
            last_learned_wall_clock_milliseconds: -9,
        })
        .unwrap();
        assert_eq!(
            inspect_voltage_sag_legacy_record("wheel-a".to_owned(), bytes),
            MobileVoltageSagLegacyDecision::Migrate {
                model: MobileVoltageSagModelDto {
                    schema_version: 1,
                    effective_resistance_milliohms: 125,
                    observations: 7,
                    hardware_verified: true,
                },
                learned_at_milliseconds: 0,
            }
        );
    }

    #[test]
    fn migration_rejects_bad_json_identity_schema_and_model_values() {
        assert_eq!(
            inspect_voltage_sag_legacy_record("wheel-a".to_owned(), vec![0xff]),
            MobileVoltageSagLegacyDecision::Invalid
        );
        assert_eq!(
            inspect_voltage_sag_legacy_record("wheel-b".to_owned(), valid_record("wheel-a")),
            MobileVoltageSagLegacyDecision::Invalid
        );
        let mut record: LegacyRecord = serde_json::from_slice(&valid_record("wheel-a")).unwrap();
        record.schema_version = 2;
        assert_eq!(
            inspect_voltage_sag_legacy_record(
                "wheel-a".to_owned(),
                serde_json::to_vec(&record).unwrap()
            ),
            MobileVoltageSagLegacyDecision::Invalid
        );
        record.schema_version = 1;
        record.observations = 0;
        assert_eq!(
            inspect_voltage_sag_legacy_record(
                "wheel-a".to_owned(),
                serde_json::to_vec(&record).unwrap()
            ),
            MobileVoltageSagLegacyDecision::Invalid
        );
    }

    #[test]
    fn empty_value_is_a_tombstone_and_encoded_records_round_trip() {
        assert_eq!(
            inspect_voltage_sag_legacy_record("wheel-a".to_owned(), Vec::new()),
            MobileVoltageSagLegacyDecision::Tombstone
        );
        let model = MobileVoltageSagModelDto {
            schema_version: 1,
            effective_resistance_milliohms: 125,
            observations: 7,
            hardware_verified: true,
        };
        let bytes = encode_voltage_sag_legacy_record("wheel-a".to_owned(), model, 1_234).unwrap();
        assert_eq!(
            inspect_voltage_sag_legacy_record("wheel-a".to_owned(), bytes),
            MobileVoltageSagLegacyDecision::Migrate {
                model,
                learned_at_milliseconds: 1_234,
            }
        );
        assert!(
            encode_voltage_sag_legacy_record(
                "wheel-a".to_owned(),
                MobileVoltageSagModelDto {
                    observations: 0,
                    ..model
                },
                1_234,
            )
            .is_none()
        );
    }

    struct TempDatabase {
        path: std::path::PathBuf,
        handle: Option<std::sync::Arc<RideDatabaseHandle>>,
    }

    impl TempDatabase {
        fn open(path: std::path::PathBuf) -> Self {
            let handle = crate::open_ride_database(path.to_string_lossy().into_owned())
                .expect("open temp ride database");
            Self {
                path,
                handle: Some(handle),
            }
        }

        fn handle(&self) -> &RideDatabaseHandle {
            self.handle.as_deref().expect("database open")
        }

        fn close(&mut self) {
            if let Some(handle) = self.handle.take() {
                let _ = handle.inner.clone().shutdown();
            }
        }
    }

    impl Drop for TempDatabase {
        fn drop(&mut self) {
            self.close();
            let _ = std::fs::remove_file(&self.path);
            let _ = std::fs::remove_file(self.path.with_extension("sqlite-wal"));
            let _ = std::fs::remove_file(self.path.with_extension("sqlite-shm"));
        }
    }

    #[test]
    fn reconcile_enforces_precedence_tombstones_validation_and_retry() {
        use uuid::Uuid;

        let path = std::env::temp_dir().join(format!(
            "cutout-mobile-ffi-voltage-sag-{}.sqlite",
            Uuid::new_v4()
        ));
        let mut db = TempDatabase::open(path.clone());
        let id = "wheel-a".to_owned();
        let older = MobileVoltageSagModelDto {
            schema_version: 1,
            effective_resistance_milliohms: 110,
            observations: 4,
            hardware_verified: false,
        };
        let db_row = MobileVoltageSagModelDto {
            schema_version: 1,
            effective_resistance_milliohms: 140,
            observations: 8,
            hardware_verified: true,
        };
        let newer = MobileVoltageSagModelDto {
            schema_version: 1,
            effective_resistance_milliohms: 175,
            observations: 12,
            hardware_verified: true,
        };

        // Invalid models are rejected without writing to SQLite.
        assert!(
            !db.handle()
                .save_validated_voltage_sag_model(
                    id.clone(),
                    MobileVoltageSagModelDto {
                        observations: 0,
                        ..db_row
                    },
                    2_000,
                )
                .unwrap()
        );
        assert_eq!(db.handle().voltage_sag_model(id.clone()).unwrap(), None);

        // Save newer DB row, then reconcile older and tied legacy records -> DB row wins.
        assert!(
            db.handle()
                .save_validated_voltage_sag_model(id.clone(), db_row, 2_000)
                .unwrap()
        );
        let older_bytes = encode_voltage_sag_legacy_record(id.clone(), older, 1_000).unwrap();
        assert_eq!(
            db.handle()
                .reconcile_voltage_sag_model(id.clone(), Some(older_bytes), 2_500)
                .unwrap(),
            MobileVoltageSagReconcileResultDto {
                model: Some(db_row),
                clear_legacy: true,
            }
        );
        let tied_bytes = encode_voltage_sag_legacy_record(id.clone(), newer, 2_000).unwrap();
        assert_eq!(
            db.handle()
                .reconcile_voltage_sag_model(id.clone(), Some(tied_bytes), 2_500)
                .unwrap(),
            MobileVoltageSagReconcileResultDto {
                model: Some(db_row),
                clear_legacy: true,
            }
        );

        // Corrupt legacy bytes must not hide or delete the valid DB row.
        assert_eq!(
            db.handle()
                .reconcile_voltage_sag_model(id.clone(), Some(vec![0xff]), 2_500)
                .unwrap(),
            MobileVoltageSagReconcileResultDto {
                model: Some(db_row),
                clear_legacy: true,
            }
        );

        // Strictly newer legacy record migrates cleanly.
        let newer_bytes = encode_voltage_sag_legacy_record(id.clone(), newer, 3_000).unwrap();
        assert_eq!(
            db.handle()
                .reconcile_voltage_sag_model(id.clone(), Some(newer_bytes), 3_500)
                .unwrap(),
            MobileVoltageSagReconcileResultDto {
                model: Some(newer),
                clear_legacy: true,
            }
        );

        // Deletion tombstone blocks older and tied records, allows strictly newer ones.
        assert_voltage_sag_tombstone_and_retry(&mut db, path, &id, older, newer);
    }

    fn assert_voltage_sag_tombstone_and_retry(
        db: &mut TempDatabase,
        path: std::path::PathBuf,
        id: &str,
        older: MobileVoltageSagModelDto,
        newer: MobileVoltageSagModelDto,
    ) {
        let id = id.to_owned();
        db.handle()
            .remove_voltage_sag_model_at(id.clone(), 4_000)
            .unwrap();
        let stale_after_delete =
            encode_voltage_sag_legacy_record(id.clone(), older, 3_500).unwrap();
        assert_eq!(
            db.handle()
                .reconcile_voltage_sag_model(id.clone(), Some(stale_after_delete), 4_500)
                .unwrap(),
            MobileVoltageSagReconcileResultDto {
                model: None,
                clear_legacy: true,
            }
        );
        let tied_after_delete = encode_voltage_sag_legacy_record(id.clone(), newer, 4_000).unwrap();
        assert_eq!(
            db.handle()
                .reconcile_voltage_sag_model(id.clone(), Some(tied_after_delete), 4_500)
                .unwrap(),
            MobileVoltageSagReconcileResultDto {
                model: None,
                clear_legacy: true,
            }
        );
        let post_delete = MobileVoltageSagModelDto {
            schema_version: 1,
            effective_resistance_milliohms: 190,
            observations: 15,
            hardware_verified: true,
        };
        let post_delete_bytes =
            encode_voltage_sag_legacy_record(id.clone(), post_delete, 4_001).unwrap();
        assert_eq!(
            db.handle()
                .reconcile_voltage_sag_model(id.clone(), Some(post_delete_bytes), 4_500)
                .unwrap(),
            MobileVoltageSagReconcileResultDto {
                model: Some(post_delete),
                clear_legacy: true,
            }
        );

        // Legacy empty tombstone deletes the DB row and creates a durable tombstone.
        assert_eq!(
            db.handle()
                .reconcile_voltage_sag_model(id.clone(), Some(Vec::new()), 5_000)
                .unwrap(),
            MobileVoltageSagReconcileResultDto {
                model: None,
                clear_legacy: true,
            }
        );
        assert!(
            db.handle()
                .save_validated_voltage_sag_model(id.clone(), post_delete, 4_999)
                .unwrap()
        );
        assert_eq!(db.handle().voltage_sag_model(id.clone()).unwrap(), None);

        // Interrupted migration against a stopped database returns an error so the caller keeps
        // the legacy payload; retrying after reopening migrates cleanly.
        let retry_id = "wheel-retry".to_owned();
        let retry_bytes = encode_voltage_sag_legacy_record(retry_id.clone(), newer, 6_000).unwrap();
        let stopped = db.handle.as_ref().unwrap().clone();
        db.close();
        assert!(
            stopped
                .reconcile_voltage_sag_model(retry_id.clone(), Some(retry_bytes.clone()), 6_500)
                .is_err()
        );
        drop(stopped);

        let mut reopened = TempDatabase::open(path);
        assert_eq!(
            reopened
                .handle()
                .reconcile_voltage_sag_model(retry_id.clone(), Some(retry_bytes), 6_500)
                .unwrap(),
            MobileVoltageSagReconcileResultDto {
                model: Some(newer),
                clear_legacy: true,
            }
        );
        assert_eq!(
            reopened.handle().voltage_sag_model(retry_id).unwrap(),
            Some(newer)
        );
        reopened.close();
    }
}
