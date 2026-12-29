//! Rust-owned interpretation of legacy UserDefaults voltage-sag records.

use cutout_core::{EffectiveResistance, VoltageSagEstimator, VoltageSagModel};
use serde::{Deserialize, Serialize};

use crate::MobileVoltageSagModelDto;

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

/// Parses, identifies and validates a legacy record using the Rust model rules.
#[uniffi::export]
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
}
