//! `SQLite` persistence for per-device battery estimator preferences and learned state.

use super::{Reply, StorageError};
use cutout_core::{
    BATTERY_OCV_BINS, BatteryEsrSnapshot, BatteryEstimatorChemistry, BatteryOcvSnapshot,
    BatterySocAnchorSource, BatterySocSnapshot,
};
use rusqlite::{Connection, OptionalExtension, params};

/// Maximum supported manual or learned `ESR` resistance value in milliohms.
pub(super) const MAX_STORED_ESR_MILLIOHMS: u32 = 50_000;
const OCV_Q_BINS_BYTES: usize = BATTERY_OCV_BINS * 4;
const OCV_P_BINS_BYTES: usize = BATTERY_OCV_BINS * 2;

/// Declarative schema for per-device battery estimator preferences and pack-scoped state.
pub(super) const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS battery_estimator_preferences (
        device_identity TEXT PRIMARY KEY NOT NULL CHECK (length(device_identity) BETWEEN 1 AND 512),
        enabled INTEGER NOT NULL DEFAULT 0 CHECK (enabled IN (0, 1)),
        mode TEXT NOT NULL DEFAULT 'esr' CHECK (mode IN ('voltage', 'esr', 'coulomb')),
        chemistry_override TEXT NULL CHECK (chemistry_override IS NULL OR chemistry_override IN ('li_ion', 'li_po', 'lifepo4', 'lead_acid')),
        esr_override_milliohms INTEGER NULL CHECK (esr_override_milliohms IS NULL OR esr_override_milliohms BETWEEN 1 AND 50000),
        ocv_learning_enabled INTEGER NOT NULL DEFAULT 1 CHECK (ocv_learning_enabled IN (0, 1)),
        updated_at_ms INTEGER NOT NULL CHECK (updated_at_ms >= 0)
    );
    CREATE TABLE IF NOT EXISTS battery_estimator_state (
        device_identity TEXT PRIMARY KEY NOT NULL CHECK (length(device_identity) BETWEEN 1 AND 512),
        pack_fingerprint INTEGER NOT NULL,
        updated_at_ms INTEGER NOT NULL CHECK (updated_at_ms >= 0),
        esr_r_milliohms INTEGER NULL CHECK (esr_r_milliohms IS NULL OR esr_r_milliohms BETWEEN 0 AND 50000),
        esr_r_std_milliohms INTEGER NULL CHECK (esr_r_std_milliohms IS NULL OR esr_r_std_milliohms >= 0),
        esr_r_sq_permille INTEGER NULL CHECK (esr_r_sq_permille IS NULL OR esr_r_sq_permille BETWEEN 0 AND 1000),
        esr_update_count INTEGER NULL CHECK (esr_update_count IS NULL OR esr_update_count >= 0),
        esr_fit_age_ms INTEGER NULL CHECK (esr_fit_age_ms IS NULL OR esr_fit_age_ms >= 0),
        esr_valid INTEGER NOT NULL DEFAULT 0 CHECK (esr_valid IN (0, 1)),
        ocv_chemistry TEXT NULL CHECK (ocv_chemistry IS NULL OR ocv_chemistry IN ('li_ion', 'li_po')),
        ocv_cells INTEGER NULL CHECK (ocv_cells IS NULL OR ocv_cells BETWEEN 1 AND 255),
        ocv_rated_mah INTEGER NULL CHECK (ocv_rated_mah IS NULL OR ocv_rated_mah > 0),
        ocv_update_count INTEGER NULL CHECK (ocv_update_count IS NULL OR ocv_update_count BETWEEN 0 AND 65535),
        ocv_q_bins_le BLOB NULL CHECK (ocv_q_bins_le IS NULL OR length(ocv_q_bins_le) = 80),
        ocv_p_bins_le BLOB NULL CHECK (ocv_p_bins_le IS NULL OR length(ocv_p_bins_le) = 40),
        soc_chemistry TEXT NULL CHECK (soc_chemistry IS NULL OR soc_chemistry IN ('li_ion', 'li_po', 'lifepo4', 'lead_acid')),
        soc_cells INTEGER NULL CHECK (soc_cells IS NULL OR soc_cells BETWEEN 1 AND 255),
        soc_rated_mah INTEGER NULL CHECK (soc_rated_mah IS NULL OR soc_rated_mah > 0),
        soc_permille INTEGER NULL CHECK (soc_permille IS NULL OR soc_permille BETWEEN 0 AND 1000),
        soc_ah_remaining_uah INTEGER NULL CHECK (soc_ah_remaining_uah IS NULL OR soc_ah_remaining_uah >= 0),
        soc_anchor_source TEXT NULL CHECK (soc_anchor_source IS NULL OR soc_anchor_source IN ('unanchored', 'boot_ocv', 'rested_ocv', 'external_charge', 'full_charge', 'persisted')),
        soc_observation_duration_ms INTEGER NULL CHECK (soc_observation_duration_ms IS NULL OR soc_observation_duration_ms >= 0)
    );";

/// Selected battery estimator mode persisted per device.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum PersistedBatteryEstimatorMode {
    /// Instantaneous voltage lookup without `ESR` compensation or Coulomb integration.
    Voltage,
    /// Matched band-pass `ESR`-compensated voltage estimation.
    #[default]
    Esr,
    /// Hybrid Coulomb `SoC` integration with `OCV` anchoring and optional learned curve.
    Coulomb,
}

impl PersistedBatteryEstimatorMode {
    /// Returns the stable `SQLite` storage identifier for this mode.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Voltage => "voltage",
            Self::Esr => "esr",
            Self::Coulomb => "coulomb",
        }
    }

    /// Parses a storage identifier previously written by [`Self::as_str`].
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "voltage" => Some(Self::Voltage),
            "esr" => Some(Self::Esr),
            "coulomb" => Some(Self::Coulomb),
            _ => None,
        }
    }
}

/// Per-device preferences controlling battery estimator opt-in, mode, and overrides.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PersistedBatteryEstimatorPreferences {
    /// Whether the battery estimator is enabled for this device (defaults to `false`).
    pub enabled: bool,
    /// Active estimator mode (defaults to [`PersistedBatteryEstimatorMode::Esr`]).
    pub mode: PersistedBatteryEstimatorMode,
    /// Optional explicit chemistry override (`None` uses detected or Garage pack chemistry).
    pub chemistry_override: Option<BatteryEstimatorChemistry>,
    /// Optional manual pack `ESR` override in milliohms (`1..=50_000`).
    pub esr_override_milliohms: Option<u32>,
    /// Whether online 20-bin `OCV` curve learning is enabled (defaults to `true`).
    pub ocv_learning_enabled: bool,
    /// Host wall-clock timestamp when these preferences were last updated in milliseconds.
    pub updated_at_ms: u64,
}

impl Default for PersistedBatteryEstimatorPreferences {
    fn default() -> Self {
        Self {
            enabled: false,
            mode: PersistedBatteryEstimatorMode::Esr,
            chemistry_override: None,
            esr_override_milliohms: None,
            ocv_learning_enabled: true,
            updated_at_ms: 0,
        }
    }
}

/// Persisted per-device learned battery estimator state scoped to one pack fingerprint.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PersistedBatteryEstimatorState {
    /// Pack configuration fingerprint stored in `SQLite` as a signed `i64` two's-complement bitcast.
    ///
    /// Loads return `Ok(None)` when the stored fingerprint differs from the caller's expected value.
    pub pack_fingerprint: u64,
    /// Host wall-clock timestamp when this state row was captured in milliseconds.
    ///
    /// Also populates [`BatterySocSnapshot::updated_at_ms`] when decoding `soc` because both share
    /// the row's `updated_at_ms` column.
    pub updated_at_ms: u64,
    /// Optional learned pack `ESR` snapshot.
    pub esr: Option<BatteryEsrSnapshot>,
    /// Optional 20-bin learned `OCV` curve snapshot.
    pub ocv: Option<BatteryOcvSnapshot>,
    /// Optional hybrid Coulomb `SoC` anchor snapshot.
    pub soc: Option<BatterySocSnapshot>,
}

pub(super) enum Command {
    LoadPreferences {
        device_identity: String,
        reply: Reply<PersistedBatteryEstimatorPreferences>,
    },
    SavePreferences {
        device_identity: String,
        preferences: PersistedBatteryEstimatorPreferences,
        reply: Reply<()>,
    },
    DeletePreferences {
        device_identity: String,
        reply: Reply<bool>,
    },
    LoadState {
        device_identity: String,
        expected_pack_fingerprint: u64,
        reply: Reply<Option<PersistedBatteryEstimatorState>>,
    },
    SaveState {
        device_identity: String,
        state: PersistedBatteryEstimatorState,
        reply: Reply<()>,
    },
    ClearState {
        device_identity: String,
        reply: Reply<bool>,
    },
}

pub(super) fn ensure_schema(connection: &Connection) -> Result<(), StorageError> {
    connection.execute_batch(SCHEMA)?;
    Ok(())
}

pub(super) fn verify_schema(connection: &Connection) -> Result<(), StorageError> {
    verify_table_columns(
        connection,
        "battery_estimator_preferences",
        &[
            ("device_identity", "TEXT", 1, 1),
            ("enabled", "INTEGER", 1, 0),
            ("mode", "TEXT", 1, 0),
            ("chemistry_override", "TEXT", 0, 0),
            ("esr_override_milliohms", "INTEGER", 0, 0),
            ("ocv_learning_enabled", "INTEGER", 1, 0),
            ("updated_at_ms", "INTEGER", 1, 0),
        ],
    )?;
    verify_table_sql_contains(
        connection,
        "battery_estimator_preferences",
        &[
            "mode IN ('voltage', 'esr', 'coulomb')",
            "chemistry_override IN ('li_ion', 'li_po', 'lifepo4', 'lead_acid')",
            "esr_override_milliohms BETWEEN 1 AND 50000",
        ],
    )?;
    verify_table_columns(
        connection,
        "battery_estimator_state",
        &[
            ("device_identity", "TEXT", 1, 1),
            ("pack_fingerprint", "INTEGER", 1, 0),
            ("updated_at_ms", "INTEGER", 1, 0),
            ("esr_r_milliohms", "INTEGER", 0, 0),
            ("esr_r_std_milliohms", "INTEGER", 0, 0),
            ("esr_r_sq_permille", "INTEGER", 0, 0),
            ("esr_update_count", "INTEGER", 0, 0),
            ("esr_fit_age_ms", "INTEGER", 0, 0),
            ("esr_valid", "INTEGER", 1, 0),
            ("ocv_chemistry", "TEXT", 0, 0),
            ("ocv_cells", "INTEGER", 0, 0),
            ("ocv_rated_mah", "INTEGER", 0, 0),
            ("ocv_update_count", "INTEGER", 0, 0),
            ("ocv_q_bins_le", "BLOB", 0, 0),
            ("ocv_p_bins_le", "BLOB", 0, 0),
            ("soc_chemistry", "TEXT", 0, 0),
            ("soc_cells", "INTEGER", 0, 0),
            ("soc_rated_mah", "INTEGER", 0, 0),
            ("soc_permille", "INTEGER", 0, 0),
            ("soc_ah_remaining_uah", "INTEGER", 0, 0),
            ("soc_anchor_source", "TEXT", 0, 0),
            ("soc_observation_duration_ms", "INTEGER", 0, 0),
        ],
    )?;
    verify_table_sql_contains(
        connection,
        "battery_estimator_state",
        &[
            "ocv_chemistry IN ('li_ion', 'li_po')",
            "length(ocv_q_bins_le) = 80",
            "length(ocv_p_bins_le) = 40",
            "soc_chemistry IN ('li_ion', 'li_po', 'lifepo4', 'lead_acid')",
            "soc_permille BETWEEN 0 AND 1000",
        ],
    )?;
    Ok(())
}

pub(super) fn dispatch(connection: &Connection, command: Command) {
    match command {
        Command::LoadPreferences {
            device_identity,
            reply,
        } => {
            let _ = reply.send(load_preferences(connection, &device_identity));
        }
        Command::SavePreferences {
            device_identity,
            preferences,
            reply,
        } => {
            let _ = reply.send(save_preferences(connection, &device_identity, &preferences));
        }
        Command::DeletePreferences {
            device_identity,
            reply,
        } => {
            let _ = reply.send(delete_preferences(connection, &device_identity));
        }
        Command::LoadState {
            device_identity,
            expected_pack_fingerprint,
            reply,
        } => {
            let _ = reply.send(load_state(
                connection,
                &device_identity,
                expected_pack_fingerprint,
            ));
        }
        Command::SaveState {
            device_identity,
            state,
            reply,
        } => {
            let _ = reply.send(save_state(connection, &device_identity, &state));
        }
        Command::ClearState {
            device_identity,
            reply,
        } => {
            let _ = reply.send(clear_state(connection, &device_identity));
        }
    }
}

fn verify_table_columns(
    connection: &Connection,
    table: &str,
    expected: &[(&str, &str, i64, i64)],
) -> Result<(), StorageError> {
    let mut statement = connection.prepare(&format!("PRAGMA table_info({table})"))?;
    let columns = statement
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, i64>(5)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    if columns.len() != expected.len() {
        return Err(StorageError::InvalidDatabaseIdentity);
    }
    for (actual, &(name, ty, notnull, pk)) in columns.iter().zip(expected.iter()) {
        if actual.0 != name || actual.1 != ty || actual.2 != notnull || actual.3 != pk {
            return Err(StorageError::InvalidDatabaseIdentity);
        }
    }
    Ok(())
}

fn verify_table_sql_contains(
    connection: &Connection,
    table: &str,
    needles: &[&str],
) -> Result<(), StorageError> {
    let sql: Option<String> = connection
        .query_row(
            "SELECT sql FROM sqlite_schema WHERE type = 'table' AND name = ?1",
            [table],
            |row| row.get(0),
        )
        .optional()?;
    let Some(sql) = sql else {
        return Err(StorageError::InvalidDatabaseIdentity);
    };
    if needles.iter().all(|needle| sql.contains(needle)) {
        Ok(())
    } else {
        Err(StorageError::InvalidDatabaseIdentity)
    }
}

struct StoredPreferencesRow {
    enabled: i64,
    mode: String,
    chemistry_override: Option<String>,
    esr_override_milliohms: Option<i64>,
    ocv_learning_enabled: i64,
    updated_at_ms: i64,
}

fn load_preferences(
    connection: &Connection,
    device_identity: &str,
) -> Result<PersistedBatteryEstimatorPreferences, StorageError> {
    let stored = connection
        .query_row(
            "SELECT enabled, mode, chemistry_override, esr_override_milliohms,
                    ocv_learning_enabled, updated_at_ms
               FROM battery_estimator_preferences
              WHERE device_identity = ?1",
            [device_identity],
            |row| {
                Ok(StoredPreferencesRow {
                    enabled: row.get(0)?,
                    mode: row.get(1)?,
                    chemistry_override: row.get(2)?,
                    esr_override_milliohms: row.get(3)?,
                    ocv_learning_enabled: row.get(4)?,
                    updated_at_ms: row.get(5)?,
                })
            },
        )
        .optional()?;
    let Some(row) = stored else {
        return Ok(PersistedBatteryEstimatorPreferences::default());
    };
    decode_preferences(row)
}

fn decode_preferences(
    row: StoredPreferencesRow,
) -> Result<PersistedBatteryEstimatorPreferences, StorageError> {
    let enabled = decode_flag("battery estimator enabled", row.enabled)?;
    let mode = PersistedBatteryEstimatorMode::parse(&row.mode)
        .ok_or_else(|| invalid_stored("battery estimator mode", row.mode))?;
    let chemistry_override = row
        .chemistry_override
        .as_deref()
        .map(|value| parse_supported_chemistry("battery estimator chemistry_override", value))
        .transpose()?;
    let esr_override_milliohms = row
        .esr_override_milliohms
        .map(|raw| {
            u32::try_from(raw)
                .ok()
                .filter(|value| (1..=MAX_STORED_ESR_MILLIOHMS).contains(value))
                .ok_or_else(|| {
                    invalid_stored("battery estimator esr_override_milliohms", raw.to_string())
                })
        })
        .transpose()?;
    let ocv_learning_enabled = decode_flag(
        "battery estimator ocv_learning_enabled",
        row.ocv_learning_enabled,
    )?;
    let updated_at_ms = u64::try_from(row.updated_at_ms).map_err(|_| {
        invalid_stored(
            "battery estimator updated_at_ms",
            row.updated_at_ms.to_string(),
        )
    })?;
    Ok(PersistedBatteryEstimatorPreferences {
        enabled,
        mode,
        chemistry_override,
        esr_override_milliohms,
        ocv_learning_enabled,
        updated_at_ms,
    })
}

fn save_preferences(
    connection: &Connection,
    device_identity: &str,
    preferences: &PersistedBatteryEstimatorPreferences,
) -> Result<(), StorageError> {
    let chemistry_override = preferences
        .chemistry_override
        .map(|chemistry| {
            chemistry_to_storage_key(chemistry).ok_or_else(|| {
                invalid_stored(
                    "battery estimator chemistry_override",
                    chemistry.as_str().to_owned(),
                )
            })
        })
        .transpose()?;
    let esr_override_milliohms = preferences
        .esr_override_milliohms
        .map(|value| {
            if (1..=MAX_STORED_ESR_MILLIOHMS).contains(&value) {
                Ok(i64::from(value))
            } else {
                Err(invalid_stored(
                    "battery estimator esr_override_milliohms",
                    value.to_string(),
                ))
            }
        })
        .transpose()?;
    let updated_at_ms =
        encode_nonnegative_i64("battery estimator updated_at_ms", preferences.updated_at_ms)?;
    let affected = connection.execute(
        "INSERT INTO battery_estimator_preferences
             (device_identity, enabled, mode, chemistry_override,
              esr_override_milliohms, ocv_learning_enabled, updated_at_ms)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(device_identity) DO UPDATE SET
             enabled = excluded.enabled,
             mode = excluded.mode,
             chemistry_override = excluded.chemistry_override,
             esr_override_milliohms = excluded.esr_override_milliohms,
             ocv_learning_enabled = excluded.ocv_learning_enabled,
             updated_at_ms = excluded.updated_at_ms",
        params![
            device_identity,
            i64::from(preferences.enabled),
            preferences.mode.as_str(),
            chemistry_override,
            esr_override_milliohms,
            i64::from(preferences.ocv_learning_enabled),
            updated_at_ms,
        ],
    )?;
    if affected == 1 {
        Ok(())
    } else {
        Err(StorageError::InvalidDatabaseIdentity)
    }
}

fn delete_preferences(
    connection: &Connection,
    device_identity: &str,
) -> Result<bool, StorageError> {
    let affected = connection.execute(
        "DELETE FROM battery_estimator_preferences WHERE device_identity = ?1",
        [device_identity],
    )?;
    Ok(affected > 0)
}

#[derive(Clone, Copy)]
struct StoredEsrColumns {
    r_milliohms: Option<i64>,
    r_std_milliohms: Option<i64>,
    r_sq_permille: Option<i64>,
    update_count: Option<i64>,
    fit_age_ms: Option<i64>,
    valid: i64,
}

struct StoredOcvColumns {
    chemistry: Option<String>,
    cells: Option<i64>,
    rated_mah: Option<i64>,
    update_count: Option<i64>,
    q_bins_le: Option<Vec<u8>>,
    p_bins_le: Option<Vec<u8>>,
}

struct StoredSocColumns {
    chemistry: Option<String>,
    cells: Option<i64>,
    rated_mah: Option<i64>,
    permille: Option<i64>,
    ah_remaining_uah: Option<i64>,
    anchor_source: Option<String>,
    observation_duration_ms: Option<i64>,
}

struct StoredStateRow {
    pack_fingerprint: i64,
    updated_at_ms: i64,
    esr: StoredEsrColumns,
    ocv: StoredOcvColumns,
    soc: StoredSocColumns,
}

fn load_state(
    connection: &Connection,
    device_identity: &str,
    expected_pack_fingerprint: u64,
) -> Result<Option<PersistedBatteryEstimatorState>, StorageError> {
    let stored = connection
        .query_row(
            "SELECT pack_fingerprint, updated_at_ms,
                    esr_r_milliohms, esr_r_std_milliohms, esr_r_sq_permille,
                    esr_update_count, esr_fit_age_ms, esr_valid,
                    ocv_chemistry, ocv_cells, ocv_rated_mah,
                    ocv_update_count, ocv_q_bins_le, ocv_p_bins_le,
                    soc_chemistry, soc_cells, soc_rated_mah, soc_permille,
                    soc_ah_remaining_uah, soc_anchor_source, soc_observation_duration_ms
               FROM battery_estimator_state
              WHERE device_identity = ?1",
            [device_identity],
            |row| {
                Ok(StoredStateRow {
                    pack_fingerprint: row.get(0)?,
                    updated_at_ms: row.get(1)?,
                    esr: StoredEsrColumns {
                        r_milliohms: row.get(2)?,
                        r_std_milliohms: row.get(3)?,
                        r_sq_permille: row.get(4)?,
                        update_count: row.get(5)?,
                        fit_age_ms: row.get(6)?,
                        valid: row.get(7)?,
                    },
                    ocv: StoredOcvColumns {
                        chemistry: row.get(8)?,
                        cells: row.get(9)?,
                        rated_mah: row.get(10)?,
                        update_count: row.get(11)?,
                        q_bins_le: row.get(12)?,
                        p_bins_le: row.get(13)?,
                    },
                    soc: StoredSocColumns {
                        chemistry: row.get(14)?,
                        cells: row.get(15)?,
                        rated_mah: row.get(16)?,
                        permille: row.get(17)?,
                        ah_remaining_uah: row.get(18)?,
                        anchor_source: row.get(19)?,
                        observation_duration_ms: row.get(20)?,
                    },
                })
            },
        )
        .optional()?;
    let Some(row) = stored else {
        return Ok(None);
    };
    let stored_fingerprint = decode_pack_fingerprint(row.pack_fingerprint);
    if stored_fingerprint != expected_pack_fingerprint {
        return Ok(None);
    }
    let updated_at_ms = u64::try_from(row.updated_at_ms).map_err(|_| {
        invalid_stored(
            "battery estimator state updated_at_ms",
            row.updated_at_ms.to_string(),
        )
    })?;
    Ok(Some(PersistedBatteryEstimatorState {
        pack_fingerprint: stored_fingerprint,
        updated_at_ms,
        esr: decode_esr_columns(row.esr)?,
        ocv: decode_ocv_columns(row.ocv)?,
        soc: decode_soc_columns(row.soc, updated_at_ms)?,
    }))
}

struct EncodedEsrColumns {
    r_milliohms: Option<i64>,
    r_std_milliohms: Option<i64>,
    r_sq_permille: Option<i64>,
    update_count: Option<i64>,
    fit_age_ms: Option<i64>,
    valid: i64,
}

struct EncodedOcvColumns {
    chemistry: Option<&'static str>,
    cells: Option<i64>,
    rated_mah: Option<i64>,
    update_count: Option<i64>,
    q_bins_le: Option<[u8; OCV_Q_BINS_BYTES]>,
    p_bins_le: Option<[u8; OCV_P_BINS_BYTES]>,
}

struct EncodedSocColumns {
    chemistry: Option<&'static str>,
    cells: Option<i64>,
    rated_mah: Option<i64>,
    permille: Option<i64>,
    ah_remaining_uah: Option<i64>,
    anchor_source: Option<&'static str>,
    observation_duration_ms: Option<i64>,
}

const UPSERT_STATE_SQL: &str = "
    INSERT INTO battery_estimator_state
         (device_identity, pack_fingerprint, updated_at_ms,
          esr_r_milliohms, esr_r_std_milliohms, esr_r_sq_permille,
          esr_update_count, esr_fit_age_ms, esr_valid,
          ocv_chemistry, ocv_cells, ocv_rated_mah,
          ocv_update_count, ocv_q_bins_le, ocv_p_bins_le,
          soc_chemistry, soc_cells, soc_rated_mah, soc_permille,
          soc_ah_remaining_uah, soc_anchor_source, soc_observation_duration_ms)
    VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22)
    ON CONFLICT(device_identity) DO UPDATE SET
        pack_fingerprint = excluded.pack_fingerprint,
        updated_at_ms = CASE
            WHEN excluded.pack_fingerprint != battery_estimator_state.pack_fingerprint
              OR excluded.esr_valid = 1
              OR excluded.soc_chemistry IS NOT NULL
              OR (excluded.ocv_chemistry IS NOT NULL
                  AND (battery_estimator_state.ocv_chemistry IS NULL
                       OR excluded.ocv_update_count >= COALESCE(battery_estimator_state.ocv_update_count, 0)))
            THEN excluded.updated_at_ms
            ELSE battery_estimator_state.updated_at_ms
        END,
        esr_r_milliohms = CASE
            WHEN excluded.pack_fingerprint != battery_estimator_state.pack_fingerprint OR excluded.esr_valid = 1
            THEN excluded.esr_r_milliohms ELSE battery_estimator_state.esr_r_milliohms
        END,
        esr_r_std_milliohms = CASE
            WHEN excluded.pack_fingerprint != battery_estimator_state.pack_fingerprint OR excluded.esr_valid = 1
            THEN excluded.esr_r_std_milliohms ELSE battery_estimator_state.esr_r_std_milliohms
        END,
        esr_r_sq_permille = CASE
            WHEN excluded.pack_fingerprint != battery_estimator_state.pack_fingerprint OR excluded.esr_valid = 1
            THEN excluded.esr_r_sq_permille ELSE battery_estimator_state.esr_r_sq_permille
        END,
        esr_update_count = CASE
            WHEN excluded.pack_fingerprint != battery_estimator_state.pack_fingerprint OR excluded.esr_valid = 1
            THEN excluded.esr_update_count ELSE battery_estimator_state.esr_update_count
        END,
        esr_fit_age_ms = CASE
            WHEN excluded.pack_fingerprint != battery_estimator_state.pack_fingerprint OR excluded.esr_valid = 1
            THEN excluded.esr_fit_age_ms ELSE battery_estimator_state.esr_fit_age_ms
        END,
        esr_valid = CASE
            WHEN excluded.pack_fingerprint != battery_estimator_state.pack_fingerprint OR excluded.esr_valid = 1
            THEN excluded.esr_valid ELSE battery_estimator_state.esr_valid
        END,
        ocv_chemistry = CASE
            WHEN excluded.pack_fingerprint != battery_estimator_state.pack_fingerprint
              OR (excluded.ocv_chemistry IS NOT NULL
                  AND (battery_estimator_state.ocv_chemistry IS NULL
                       OR excluded.ocv_update_count >= COALESCE(battery_estimator_state.ocv_update_count, 0)))
            THEN excluded.ocv_chemistry ELSE battery_estimator_state.ocv_chemistry
        END,
        ocv_cells = CASE
            WHEN excluded.pack_fingerprint != battery_estimator_state.pack_fingerprint
              OR (excluded.ocv_chemistry IS NOT NULL
                  AND (battery_estimator_state.ocv_chemistry IS NULL
                       OR excluded.ocv_update_count >= COALESCE(battery_estimator_state.ocv_update_count, 0)))
            THEN excluded.ocv_cells ELSE battery_estimator_state.ocv_cells
        END,
        ocv_rated_mah = CASE
            WHEN excluded.pack_fingerprint != battery_estimator_state.pack_fingerprint
              OR (excluded.ocv_chemistry IS NOT NULL
                  AND (battery_estimator_state.ocv_chemistry IS NULL
                       OR excluded.ocv_update_count >= COALESCE(battery_estimator_state.ocv_update_count, 0)))
            THEN excluded.ocv_rated_mah ELSE battery_estimator_state.ocv_rated_mah
        END,
        ocv_update_count = CASE
            WHEN excluded.pack_fingerprint != battery_estimator_state.pack_fingerprint
              OR (excluded.ocv_chemistry IS NOT NULL
                  AND (battery_estimator_state.ocv_chemistry IS NULL
                       OR excluded.ocv_update_count >= COALESCE(battery_estimator_state.ocv_update_count, 0)))
            THEN excluded.ocv_update_count ELSE battery_estimator_state.ocv_update_count
        END,
        ocv_q_bins_le = CASE
            WHEN excluded.pack_fingerprint != battery_estimator_state.pack_fingerprint
              OR (excluded.ocv_chemistry IS NOT NULL
                  AND (battery_estimator_state.ocv_chemistry IS NULL
                       OR excluded.ocv_update_count >= COALESCE(battery_estimator_state.ocv_update_count, 0)))
            THEN excluded.ocv_q_bins_le ELSE battery_estimator_state.ocv_q_bins_le
        END,
        ocv_p_bins_le = CASE
            WHEN excluded.pack_fingerprint != battery_estimator_state.pack_fingerprint
              OR (excluded.ocv_chemistry IS NOT NULL
                  AND (battery_estimator_state.ocv_chemistry IS NULL
                       OR excluded.ocv_update_count >= COALESCE(battery_estimator_state.ocv_update_count, 0)))
            THEN excluded.ocv_p_bins_le ELSE battery_estimator_state.ocv_p_bins_le
        END,
        soc_chemistry = CASE
            WHEN excluded.pack_fingerprint != battery_estimator_state.pack_fingerprint OR excluded.soc_chemistry IS NOT NULL
            THEN excluded.soc_chemistry ELSE battery_estimator_state.soc_chemistry
        END,
        soc_cells = CASE
            WHEN excluded.pack_fingerprint != battery_estimator_state.pack_fingerprint OR excluded.soc_chemistry IS NOT NULL
            THEN excluded.soc_cells ELSE battery_estimator_state.soc_cells
        END,
        soc_rated_mah = CASE
            WHEN excluded.pack_fingerprint != battery_estimator_state.pack_fingerprint OR excluded.soc_chemistry IS NOT NULL
            THEN excluded.soc_rated_mah ELSE battery_estimator_state.soc_rated_mah
        END,
        soc_permille = CASE
            WHEN excluded.pack_fingerprint != battery_estimator_state.pack_fingerprint OR excluded.soc_chemistry IS NOT NULL
            THEN excluded.soc_permille ELSE battery_estimator_state.soc_permille
        END,
        soc_ah_remaining_uah = CASE
            WHEN excluded.pack_fingerprint != battery_estimator_state.pack_fingerprint OR excluded.soc_chemistry IS NOT NULL
            THEN excluded.soc_ah_remaining_uah ELSE battery_estimator_state.soc_ah_remaining_uah
        END,
        soc_anchor_source = CASE
            WHEN excluded.pack_fingerprint != battery_estimator_state.pack_fingerprint OR excluded.soc_chemistry IS NOT NULL
            THEN excluded.soc_anchor_source ELSE battery_estimator_state.soc_anchor_source
        END,
        soc_observation_duration_ms = CASE
            WHEN excluded.pack_fingerprint != battery_estimator_state.pack_fingerprint OR excluded.soc_chemistry IS NOT NULL
            THEN excluded.soc_observation_duration_ms ELSE battery_estimator_state.soc_observation_duration_ms
        END";

fn save_state(
    connection: &Connection,
    device_identity: &str,
    state: &PersistedBatteryEstimatorState,
) -> Result<(), StorageError> {
    let updated_at_ms =
        encode_nonnegative_i64("battery estimator state updated_at_ms", state.updated_at_ms)?;
    let esr = encode_esr_snapshot(state.esr)?;
    let ocv = encode_ocv_snapshot(state.ocv)?;
    let soc = encode_soc_snapshot(state.soc)?;
    let affected = connection.execute(
        UPSERT_STATE_SQL,
        params![
            device_identity,
            encode_pack_fingerprint(state.pack_fingerprint),
            updated_at_ms,
            esr.r_milliohms,
            esr.r_std_milliohms,
            esr.r_sq_permille,
            esr.update_count,
            esr.fit_age_ms,
            esr.valid,
            ocv.chemistry,
            ocv.cells,
            ocv.rated_mah,
            ocv.update_count,
            ocv.q_bins_le
                .as_ref()
                .map(<[u8; OCV_Q_BINS_BYTES]>::as_slice),
            ocv.p_bins_le
                .as_ref()
                .map(<[u8; OCV_P_BINS_BYTES]>::as_slice),
            soc.chemistry,
            soc.cells,
            soc.rated_mah,
            soc.permille,
            soc.ah_remaining_uah,
            soc.anchor_source,
            soc.observation_duration_ms,
        ],
    )?;
    if affected == 1 {
        Ok(())
    } else {
        Err(StorageError::InvalidDatabaseIdentity)
    }
}

fn clear_state(connection: &Connection, device_identity: &str) -> Result<bool, StorageError> {
    let affected = connection.execute(
        "DELETE FROM battery_estimator_state WHERE device_identity = ?1",
        [device_identity],
    )?;
    Ok(affected > 0)
}

fn encode_esr_snapshot(esr: Option<BatteryEsrSnapshot>) -> Result<EncodedEsrColumns, StorageError> {
    let Some(esr) = esr else {
        return Ok(EncodedEsrColumns {
            r_milliohms: None,
            r_std_milliohms: None,
            r_sq_permille: None,
            update_count: None,
            fit_age_ms: None,
            valid: 0,
        });
    };
    if esr.r_ohm_milliohms > MAX_STORED_ESR_MILLIOHMS || (esr.valid && esr.r_ohm_milliohms == 0) {
        return Err(invalid_stored(
            "battery estimator esr_r_milliohms",
            esr.r_ohm_milliohms.to_string(),
        ));
    }
    if esr.r_sq_permille > 1_000 {
        return Err(invalid_stored(
            "battery estimator esr_r_sq_permille",
            esr.r_sq_permille.to_string(),
        ));
    }
    let fit_age_ms = encode_nonnegative_i64("battery estimator esr_fit_age_ms", esr.fit_age_ms)?;
    Ok(EncodedEsrColumns {
        r_milliohms: Some(i64::from(esr.r_ohm_milliohms)),
        r_std_milliohms: Some(i64::from(esr.r_std_milliohms)),
        r_sq_permille: Some(i64::from(esr.r_sq_permille)),
        update_count: Some(i64::from(esr.update_count)),
        fit_age_ms: Some(fit_age_ms),
        valid: i64::from(esr.valid),
    })
}

fn decode_esr_columns(cols: StoredEsrColumns) -> Result<Option<BatteryEsrSnapshot>, StorageError> {
    let valid = decode_flag("battery estimator esr_valid", cols.valid)?;
    match (
        cols.r_milliohms,
        cols.r_std_milliohms,
        cols.r_sq_permille,
        cols.update_count,
        cols.fit_age_ms,
    ) {
        (None, None, None, None, None) if !valid => Ok(None),
        (Some(r), Some(r_std), Some(r_sq), Some(update_count), Some(fit_age_ms)) => {
            let r_ohm_milliohms = u32::try_from(r)
                .ok()
                .filter(|value| *value <= MAX_STORED_ESR_MILLIOHMS && (!valid || *value > 0))
                .ok_or_else(|| {
                    invalid_stored("battery estimator esr_r_milliohms", r.to_string())
                })?;
            let r_std_milliohms = u32::try_from(r_std).map_err(|_| {
                invalid_stored("battery estimator esr_r_std_milliohms", r_std.to_string())
            })?;
            let r_sq_permille = u16::try_from(r_sq)
                .ok()
                .filter(|value| *value <= 1_000)
                .ok_or_else(|| {
                    invalid_stored("battery estimator esr_r_sq_permille", r_sq.to_string())
                })?;
            let update_count = u32::try_from(update_count).map_err(|_| {
                invalid_stored(
                    "battery estimator esr_update_count",
                    update_count.to_string(),
                )
            })?;
            let fit_age_ms = u64::try_from(fit_age_ms).map_err(|_| {
                invalid_stored("battery estimator esr_fit_age_ms", fit_age_ms.to_string())
            })?;
            Ok(Some(BatteryEsrSnapshot {
                r_ohm_milliohms,
                r_std_milliohms,
                r_sq_permille,
                update_count,
                fit_age_ms,
                valid,
            }))
        }
        _ => Err(invalid_stored(
            "battery estimator esr state",
            "partial or inconsistent columns".to_owned(),
        )),
    }
}

fn encode_ocv_snapshot(ocv: Option<BatteryOcvSnapshot>) -> Result<EncodedOcvColumns, StorageError> {
    let Some(ocv) = ocv else {
        return Ok(EncodedOcvColumns {
            chemistry: None,
            cells: None,
            rated_mah: None,
            update_count: None,
            q_bins_le: None,
            p_bins_le: None,
        });
    };
    let chemistry = match ocv.chemistry {
        BatteryEstimatorChemistry::LiIon => "li_ion",
        BatteryEstimatorChemistry::LiPo => "li_po",
        other => {
            return Err(invalid_stored(
                "battery estimator ocv_chemistry",
                other.as_str().to_owned(),
            ));
        }
    };
    if ocv.cells == 0 {
        return Err(invalid_stored(
            "battery estimator ocv_cells",
            ocv.cells.to_string(),
        ));
    }
    if ocv.rated_ah_milliamp_hours == 0 {
        return Err(invalid_stored(
            "battery estimator ocv_rated_mah",
            ocv.rated_ah_milliamp_hours.to_string(),
        ));
    }
    Ok(EncodedOcvColumns {
        chemistry: Some(chemistry),
        cells: Some(i64::from(ocv.cells)),
        rated_mah: Some(i64::from(ocv.rated_ah_milliamp_hours)),
        update_count: Some(i64::from(ocv.update_count)),
        q_bins_le: Some(encode_q_bins_le(&ocv.q_bins_microamp_hours)),
        p_bins_le: Some(encode_p_bins_le(&ocv.p_bins)),
    })
}

fn decode_ocv_columns(cols: StoredOcvColumns) -> Result<Option<BatteryOcvSnapshot>, StorageError> {
    match (
        cols.chemistry,
        cols.cells,
        cols.rated_mah,
        cols.update_count,
        cols.q_bins_le,
        cols.p_bins_le,
    ) {
        (None, None, None, None, None, None) => Ok(None),
        (
            Some(chemistry),
            Some(cells),
            Some(rated_mah),
            Some(update_count),
            Some(q_bins_le),
            Some(p_bins_le),
        ) => {
            let chemistry = parse_ocv_chemistry(&chemistry)?;
            let cells = decode_cells("battery estimator ocv_cells", cells)?;
            let rated_ah_milliamp_hours =
                decode_rated_mah("battery estimator ocv_rated_mah", rated_mah)?;
            let update_count = u16::try_from(update_count).map_err(|_| {
                invalid_stored(
                    "battery estimator ocv_update_count",
                    update_count.to_string(),
                )
            })?;
            Ok(Some(BatteryOcvSnapshot {
                chemistry,
                cells,
                rated_ah_milliamp_hours,
                update_count,
                q_bins_microamp_hours: decode_q_bins_le(&q_bins_le)?,
                p_bins: decode_p_bins_le(&p_bins_le)?,
            }))
        }
        _ => Err(invalid_stored(
            "battery estimator ocv state",
            "partial or inconsistent columns".to_owned(),
        )),
    }
}

fn encode_soc_snapshot(soc: Option<BatterySocSnapshot>) -> Result<EncodedSocColumns, StorageError> {
    let Some(soc) = soc else {
        return Ok(EncodedSocColumns {
            chemistry: None,
            cells: None,
            rated_mah: None,
            permille: None,
            ah_remaining_uah: None,
            anchor_source: None,
            observation_duration_ms: None,
        });
    };
    let chemistry = chemistry_to_storage_key(soc.chemistry).ok_or_else(|| {
        invalid_stored(
            "battery estimator soc_chemistry",
            soc.chemistry.as_str().to_owned(),
        )
    })?;
    if soc.cells == 0 {
        return Err(invalid_stored(
            "battery estimator soc_cells",
            soc.cells.to_string(),
        ));
    }
    if soc.rated_ah_milliamp_hours == 0 {
        return Err(invalid_stored(
            "battery estimator soc_rated_mah",
            soc.rated_ah_milliamp_hours.to_string(),
        ));
    }
    if soc.soc_permille > 1_000 {
        return Err(invalid_stored(
            "battery estimator soc_permille",
            soc.soc_permille.to_string(),
        ));
    }
    let ah_remaining_uah = encode_nonnegative_i64(
        "battery estimator soc_ah_remaining_uah",
        soc.ah_remaining_microamp_hours,
    )?;
    let observation_duration_ms = encode_nonnegative_i64(
        "battery estimator soc_observation_duration_ms",
        soc.observation_duration_ms,
    )?;
    Ok(EncodedSocColumns {
        chemistry: Some(chemistry),
        cells: Some(i64::from(soc.cells)),
        rated_mah: Some(i64::from(soc.rated_ah_milliamp_hours)),
        permille: Some(i64::from(soc.soc_permille)),
        ah_remaining_uah: Some(ah_remaining_uah),
        anchor_source: Some(soc.anchor_source.as_str()),
        observation_duration_ms: Some(observation_duration_ms),
    })
}

fn decode_soc_columns(
    cols: StoredSocColumns,
    updated_at_ms: u64,
) -> Result<Option<BatterySocSnapshot>, StorageError> {
    match (
        cols.chemistry,
        cols.cells,
        cols.rated_mah,
        cols.permille,
        cols.ah_remaining_uah,
        cols.anchor_source,
        cols.observation_duration_ms,
    ) {
        (None, None, None, None, None, None, None) => Ok(None),
        (
            Some(chemistry),
            Some(cells),
            Some(rated_mah),
            Some(permille),
            Some(ah_remaining_uah),
            Some(anchor_source),
            Some(observation_duration_ms),
        ) => {
            let chemistry =
                parse_supported_chemistry("battery estimator soc_chemistry", &chemistry)?;
            let cells = decode_cells("battery estimator soc_cells", cells)?;
            let rated_ah_milliamp_hours =
                decode_rated_mah("battery estimator soc_rated_mah", rated_mah)?;
            let soc_permille = u16::try_from(permille)
                .ok()
                .filter(|value| *value <= 1_000)
                .ok_or_else(|| {
                    invalid_stored("battery estimator soc_permille", permille.to_string())
                })?;
            let ah_remaining_microamp_hours = u64::try_from(ah_remaining_uah).map_err(|_| {
                invalid_stored(
                    "battery estimator soc_ah_remaining_uah",
                    ah_remaining_uah.to_string(),
                )
            })?;
            let anchor_source = BatterySocAnchorSource::parse(&anchor_source).ok_or_else(|| {
                invalid_stored("battery estimator soc_anchor_source", anchor_source)
            })?;
            let observation_duration_ms = u64::try_from(observation_duration_ms).map_err(|_| {
                invalid_stored(
                    "battery estimator soc_observation_duration_ms",
                    observation_duration_ms.to_string(),
                )
            })?;
            Ok(Some(BatterySocSnapshot {
                chemistry,
                cells,
                rated_ah_milliamp_hours,
                soc_permille,
                ah_remaining_microamp_hours,
                anchor_source,
                observation_duration_ms,
                updated_at_ms,
            }))
        }
        _ => Err(invalid_stored(
            "battery estimator soc state",
            "partial or inconsistent columns".to_owned(),
        )),
    }
}

fn encode_q_bins_le(bins: &[u32; BATTERY_OCV_BINS]) -> [u8; OCV_Q_BINS_BYTES] {
    let mut out = [0_u8; OCV_Q_BINS_BYTES];
    let (chunks, _) = out.as_chunks_mut::<4>();
    for (slot, value) in chunks.iter_mut().zip(bins.iter()) {
        *slot = value.to_le_bytes();
    }
    out
}

fn encode_p_bins_le(bins: &[u16; BATTERY_OCV_BINS]) -> [u8; OCV_P_BINS_BYTES] {
    let mut out = [0_u8; OCV_P_BINS_BYTES];
    let (chunks, _) = out.as_chunks_mut::<2>();
    for (slot, value) in chunks.iter_mut().zip(bins.iter()) {
        *slot = value.to_le_bytes();
    }
    out
}

fn decode_q_bins_le(bytes: &[u8]) -> Result<[u32; BATTERY_OCV_BINS], StorageError> {
    if bytes.len() != OCV_Q_BINS_BYTES {
        return Err(invalid_stored(
            "battery estimator ocv_q_bins_le",
            format!("len={}", bytes.len()),
        ));
    }
    let (chunks, _) = bytes.as_chunks::<4>();
    let mut out = [0_u32; BATTERY_OCV_BINS];
    for (dst, chunk) in out.iter_mut().zip(chunks.iter()) {
        *dst = u32::from_le_bytes(*chunk);
    }
    Ok(out)
}

fn decode_p_bins_le(bytes: &[u8]) -> Result<[u16; BATTERY_OCV_BINS], StorageError> {
    if bytes.len() != OCV_P_BINS_BYTES {
        return Err(invalid_stored(
            "battery estimator ocv_p_bins_le",
            format!("len={}", bytes.len()),
        ));
    }
    let (chunks, _) = bytes.as_chunks::<2>();
    let mut out = [0_u16; BATTERY_OCV_BINS];
    for (dst, chunk) in out.iter_mut().zip(chunks.iter()) {
        *dst = u16::from_le_bytes(*chunk);
    }
    Ok(out)
}

const fn encode_pack_fingerprint(fingerprint: u64) -> i64 {
    i64::from_le_bytes(fingerprint.to_le_bytes())
}

const fn decode_pack_fingerprint(raw: i64) -> u64 {
    u64::from_le_bytes(raw.to_le_bytes())
}

fn encode_nonnegative_i64(field: &'static str, value: u64) -> Result<i64, StorageError> {
    i64::try_from(value).map_err(|_| invalid_stored(field, value.to_string()))
}

fn decode_flag(field: &'static str, value: i64) -> Result<bool, StorageError> {
    match value {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(invalid_stored(field, value.to_string())),
    }
}

fn decode_cells(field: &'static str, raw: i64) -> Result<u8, StorageError> {
    u8::try_from(raw)
        .ok()
        .filter(|value| *value >= 1)
        .ok_or_else(|| invalid_stored(field, raw.to_string()))
}

fn decode_rated_mah(field: &'static str, raw: i64) -> Result<u32, StorageError> {
    u32::try_from(raw)
        .ok()
        .filter(|value| *value > 0)
        .ok_or_else(|| invalid_stored(field, raw.to_string()))
}

const fn chemistry_to_storage_key(chemistry: BatteryEstimatorChemistry) -> Option<&'static str> {
    match chemistry {
        BatteryEstimatorChemistry::LiIon => Some("li_ion"),
        BatteryEstimatorChemistry::LiPo => Some("li_po"),
        BatteryEstimatorChemistry::LiFePO4 => Some("lifepo4"),
        BatteryEstimatorChemistry::LeadAcid => Some("lead_acid"),
        BatteryEstimatorChemistry::Unknown => None,
    }
}

fn parse_supported_chemistry(
    field: &'static str,
    value: &str,
) -> Result<BatteryEstimatorChemistry, StorageError> {
    match value {
        "li_ion" => Ok(BatteryEstimatorChemistry::LiIon),
        "li_po" => Ok(BatteryEstimatorChemistry::LiPo),
        "lifepo4" => Ok(BatteryEstimatorChemistry::LiFePO4),
        "lead_acid" => Ok(BatteryEstimatorChemistry::LeadAcid),
        _ => Err(invalid_stored(field, value.to_owned())),
    }
}

fn parse_ocv_chemistry(value: &str) -> Result<BatteryEstimatorChemistry, StorageError> {
    match value {
        "li_ion" => Ok(BatteryEstimatorChemistry::LiIon),
        "li_po" => Ok(BatteryEstimatorChemistry::LiPo),
        _ => Err(invalid_stored(
            "battery estimator ocv_chemistry",
            value.to_owned(),
        )),
    }
}

fn invalid_stored(field: &'static str, value: String) -> StorageError {
    StorageError::InvalidStoredValue { field, value }
}
