//! Durable multi-vehicle garage snapshots with preserved user nicknames and observation ages.

use super::{Reply, RideDatabase, StorageError, normalize_stored_text};
use cutout_core::{BatteryPackDraft, BatteryPackSelection, SeriesCount, VehicleKind};
use rusqlite::{Connection, OptionalExtension, params};

pub(super) const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS garage_vehicles (
        platform_identifier TEXT PRIMARY KEY NOT NULL CHECK (length(platform_identifier) BETWEEN 1 AND 512),
        display_name TEXT NOT NULL CHECK (length(display_name) BETWEEN 1 AND 512),
        nickname TEXT CHECK (nickname IS NULL OR length(nickname) BETWEEN 1 AND 512),
        vehicle_kind TEXT NOT NULL CHECK (vehicle_kind IN ('electric_unicycle', 'onewheel', 'scooter', 'eskate', 'ebike', 'emoto', 'unknown')),
        last_connected_at_ms INTEGER NOT NULL CHECK (last_connected_at_ms >= 0),
        last_battery_percent INTEGER CHECK (last_battery_percent IS NULL OR last_battery_percent BETWEEN 0 AND 100),
        last_voltage_mv INTEGER CHECK (last_voltage_mv IS NULL OR last_voltage_mv >= 0),
        last_odometer_mm INTEGER CHECK (last_odometer_mm IS NULL OR last_odometer_mm >= 0),
        battery_observed_at_ms INTEGER CHECK (battery_observed_at_ms IS NULL OR battery_observed_at_ms >= 0)
    );
    CREATE INDEX IF NOT EXISTS garage_vehicles_recent
        ON garage_vehicles(last_connected_at_ms DESC, platform_identifier ASC);";

pub(super) const BATTERY_PACK_SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS garage_battery_packs (
        platform_identifier TEXT PRIMARY KEY NOT NULL CHECK (length(platform_identifier) BETWEEN 1 AND 512),
        revision INTEGER NOT NULL CHECK (revision > 0),
        selection_kind TEXT CHECK (selection_kind IS NULL OR selection_kind IN ('stock_variant', 'direct_wh', 'ah_nominal_voltage')),
        variant_key TEXT,
        advertised_wh INTEGER CHECK (advertised_wh IS NULL OR advertised_wh > 0),
        milli_watt_hours INTEGER CHECK (milli_watt_hours IS NULL OR milli_watt_hours > 0),
        milli_amp_hours INTEGER CHECK (milli_amp_hours IS NULL OR milli_amp_hours > 0),
        nominal_voltage_mv INTEGER CHECK (nominal_voltage_mv IS NULL OR nominal_voltage_mv > 0),
        confirmed_series_cells INTEGER CHECK (confirmed_series_cells IS NULL OR confirmed_series_cells BETWEEN 1 AND 255),
        configuration_key TEXT CHECK (configuration_key IS NULL OR length(configuration_key) BETWEEN 1 AND 256),
        CHECK (
            (selection_kind IS NULL AND variant_key IS NULL AND advertised_wh IS NULL
                AND milli_watt_hours IS NULL AND milli_amp_hours IS NULL AND nominal_voltage_mv IS NULL)
            OR (selection_kind = 'stock_variant' AND variant_key IS NOT NULL AND advertised_wh IS NOT NULL
                AND milli_watt_hours IS NULL AND milli_amp_hours IS NULL AND nominal_voltage_mv IS NULL)
            OR (selection_kind = 'direct_wh' AND variant_key IS NULL AND advertised_wh IS NULL
                AND milli_watt_hours IS NOT NULL AND milli_amp_hours IS NULL AND nominal_voltage_mv IS NULL)
            OR (selection_kind = 'ah_nominal_voltage' AND variant_key IS NULL AND advertised_wh IS NULL
                AND milli_watt_hours IS NULL AND milli_amp_hours IS NOT NULL AND nominal_voltage_mv IS NOT NULL)
        )
    );";

pub(super) fn ensure_schema(connection: &Connection) -> Result<(), StorageError> {
    connection.execute_batch(SCHEMA)?;
    connection.execute_batch(BATTERY_PACK_SCHEMA)?;
    Ok(())
}

pub(super) fn verify_schema(connection: &Connection) -> Result<(), StorageError> {
    let mut statement = connection.prepare("PRAGMA table_info(garage_vehicles)")?;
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
    let expected = [
        ("platform_identifier".to_owned(), "TEXT".to_owned(), 1, 1),
        ("display_name".to_owned(), "TEXT".to_owned(), 1, 0),
        ("nickname".to_owned(), "TEXT".to_owned(), 0, 0),
        ("vehicle_kind".to_owned(), "TEXT".to_owned(), 1, 0),
        (
            "last_connected_at_ms".to_owned(),
            "INTEGER".to_owned(),
            1,
            0,
        ),
        (
            "last_battery_percent".to_owned(),
            "INTEGER".to_owned(),
            0,
            0,
        ),
        ("last_voltage_mv".to_owned(), "INTEGER".to_owned(), 0, 0),
        ("last_odometer_mm".to_owned(), "INTEGER".to_owned(), 0, 0),
        (
            "battery_observed_at_ms".to_owned(),
            "INTEGER".to_owned(),
            0,
            0,
        ),
    ];
    if columns != expected {
        return Err(StorageError::InvalidDatabaseIdentity);
    }
    let battery_columns = table_columns(connection, "garage_battery_packs")?;
    let expected_battery_columns = [
        ("platform_identifier", "TEXT", 1, 1),
        ("revision", "INTEGER", 1, 0),
        ("selection_kind", "TEXT", 0, 0),
        ("variant_key", "TEXT", 0, 0),
        ("advertised_wh", "INTEGER", 0, 0),
        ("milli_watt_hours", "INTEGER", 0, 0),
        ("milli_amp_hours", "INTEGER", 0, 0),
        ("nominal_voltage_mv", "INTEGER", 0, 0),
        ("confirmed_series_cells", "INTEGER", 0, 0),
        ("configuration_key", "TEXT", 0, 0),
    ];
    if battery_columns
        != expected_battery_columns.map(|(a, b, c, d)| (a.to_owned(), b.to_owned(), c, d))
    {
        return Err(StorageError::InvalidDatabaseIdentity);
    }
    Ok(())
}

fn table_columns(
    connection: &Connection,
    table: &str,
) -> Result<Vec<(String, String, i64, i64)>, StorageError> {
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
    Ok(columns)
}

/// Persisted snapshot for one previously connected vehicle in the user's garage.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GarageVehicleRecord {
    /// Stable platform-local device identifier.
    pub platform_identifier: String,
    /// Display name advertised by the device or resolved at last connection.
    pub display_name: String,
    /// Optional user-assigned short label.
    pub nickname: Option<String>,
    /// Physical vehicle category.
    pub vehicle_kind: VehicleKind,
    /// Wall-clock Unix epoch timestamp in milliseconds of the latest connection.
    pub last_connected_at_ms: u64,
    /// Last saved battery percentage (`0..=100`), if observed.
    pub last_battery_percent: Option<u8>,
    /// Last saved pack voltage in millivolts, if observed.
    pub last_voltage_mv: Option<u32>,
    /// Last saved cumulative odometer reading in millimetres, if observed.
    pub last_odometer_mm: Option<u64>,
    /// Wall-clock Unix epoch timestamp in milliseconds when `last_battery_percent` was observed.
    pub battery_observed_at_ms: Option<u64>,
}

/// Persisted rider-confirmed battery choice for one stable Garage vehicle identity.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GarageBatteryPackSnapshot {
    /// Stable platform-local Garage identifier.
    pub platform_identifier: String,
    /// Monotonically increasing revision, including clear operations.
    pub revision: u64,
    /// Rider-confirmed installed pack; None means use automatic lookup.
    pub draft: Option<BatteryPackDraft>,
}

pub(super) enum Command {
    Upsert {
        record: GarageVehicleRecord,
        reply: Reply<()>,
    },
    Get {
        platform_identifier: String,
        reply: Reply<Option<GarageVehicleRecord>>,
    },
    Rename {
        platform_identifier: String,
        nickname: Option<String>,
        reply: Reply<()>,
    },
    List {
        reply: Reply<Vec<GarageVehicleRecord>>,
    },
    Remove {
        platform_identifier: String,
        reply: Reply<()>,
    },
    GetBatteryPack {
        platform_identifier: String,
        reply: Reply<Option<GarageBatteryPackSnapshot>>,
    },
    SetBatteryPack {
        platform_identifier: String,
        expected_revision: u64,
        draft: Option<BatteryPackDraft>,
        reply: Reply<GarageBatteryPackSnapshot>,
    },
}

impl RideDatabase {
    /// Inserts or updates one garage vehicle snapshot while preserving existing `nickname` and
    /// `last_odometer_mm` when incoming fields are `None` or older than `last_connected_at_ms`.
    /// When a newer `battery_observed_at_ms` is supplied, `(last_battery_percent, last_voltage_mv,
    /// battery_observed_at_ms)` replace atomically so older partial readings cannot pair with a
    /// newer timestamp.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError`] when text or numeric bounds fail validation or SQLite fails.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "matches the public storage record signature"
    )]
    pub fn upsert_garage_vehicle(&self, record: GarageVehicleRecord) -> Result<(), StorageError> {
        let normalized = normalize_record(&record)?;
        self.request(move |reply| {
            super::Command::Garage(Command::Upsert {
                record: normalized,
                reply,
            })
        })
    }

    /// Assigns or clears the user-defined nickname for an existing garage vehicle.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError::NotFound`] when `platform_identifier` is absent from `garage_vehicles`,
    /// or [`StorageError`] when input validation or SQLite fails.
    pub fn rename_garage_vehicle(
        &self,
        platform_identifier: &str,
        nickname: Option<&str>,
    ) -> Result<(), StorageError> {
        let platform_identifier =
            normalize_stored_text(platform_identifier, "platform identifier")?;
        let nickname = normalize_optional_nickname(nickname)?;
        self.request(move |reply| {
            super::Command::Garage(Command::Rename {
                platform_identifier,
                nickname,
                reply,
            })
        })
    }

    /// Lists all garage vehicles ordered by `last_connected_at_ms DESC, platform_identifier ASC`.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError`] when a stored row is corrupt or SQLite fails.
    pub fn list_garage_vehicles(&self) -> Result<Vec<GarageVehicleRecord>, StorageError> {
        self.request(|reply| super::Command::Garage(Command::List { reply }))
    }

    /// Loads one garage vehicle by `platform_identifier`, if present.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError`] when `platform_identifier` is invalid, a stored row is corrupt,
    /// or `SQLite` fails.
    pub fn get_garage_vehicle(
        &self,
        platform_identifier: &str,
    ) -> Result<Option<GarageVehicleRecord>, StorageError> {
        let platform_identifier =
            normalize_stored_text(platform_identifier, "platform identifier")?;
        self.request(move |reply| {
            super::Command::Garage(Command::Get {
                platform_identifier,
                reply,
            })
        })
    }

    /// Removes a vehicle from the garage by `platform_identifier`.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError`] when `platform_identifier` is invalid or SQLite fails.
    pub fn remove_garage_vehicle(&self, platform_identifier: &str) -> Result<(), StorageError> {
        let platform_identifier =
            normalize_stored_text(platform_identifier, "platform identifier")?;
        self.request(move |reply| {
            super::Command::Garage(Command::Remove {
                platform_identifier,
                reply,
            })
        })
    }

    /// Loads a rider-confirmed pack snapshot for a Garage vehicle.
    ///
    /// A never-edited vehicle returns None; its initial revision is zero.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError::NotFound`] for an unknown Garage identity or a typed SQLite error.
    pub fn get_garage_battery_pack(
        &self,
        platform_identifier: &str,
    ) -> Result<Option<GarageBatteryPackSnapshot>, StorageError> {
        let platform_identifier =
            normalize_stored_text(platform_identifier, "platform identifier")?;
        self.request(move |reply| {
            super::Command::Garage(Command::GetBatteryPack {
                platform_identifier,
                reply,
            })
        })
    }

    /// Saves a rider-confirmed pack or clears to automatic lookup using compare-and-set.
    ///
    /// Pass revision zero for a vehicle without a stored choice. Clear retains a tombstone
    /// revision so stale asynchronous saves cannot restore an older pack selection.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError::NotFound`] when the Garage identity is absent,
    /// [`StorageError::BatteryPackRevisionConflict`] when the expected revision is stale,
    /// or a typed validation/SQLite error.
    pub fn compare_and_set_garage_battery_pack(
        &self,
        platform_identifier: &str,
        expected_revision: u64,
        draft: Option<BatteryPackDraft>,
    ) -> Result<GarageBatteryPackSnapshot, StorageError> {
        let platform_identifier =
            normalize_stored_text(platform_identifier, "platform identifier")?;
        let draft = normalize_draft(draft)?;
        i64::try_from(expected_revision).map_err(|_| StorageError::BatteryPackInvalidInput)?;
        self.request(move |reply| {
            super::Command::Garage(Command::SetBatteryPack {
                platform_identifier,
                expected_revision,
                draft,
                reply,
            })
        })
    }

    /// Clears a rider-confirmed pack selection and advances the Garage revision.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError::NotFound`] when the Garage identity is absent,
    /// [`StorageError::BatteryPackRevisionConflict`] when the expected revision is stale,
    /// or a typed validation/SQLite error.
    pub fn clear_garage_battery_pack(
        &self,
        platform_identifier: &str,
        expected_revision: u64,
    ) -> Result<GarageBatteryPackSnapshot, StorageError> {
        self.compare_and_set_garage_battery_pack(platform_identifier, expected_revision, None)
    }
}

pub(super) fn dispatch(connection: &Connection, command: Command) {
    match command {
        Command::Upsert { record, reply } => {
            let _ = reply.send(upsert(connection, &record));
        }
        Command::Get {
            platform_identifier,
            reply,
        } => {
            let _ = reply.send(get(connection, &platform_identifier));
        }
        Command::Rename {
            platform_identifier,
            nickname,
            reply,
        } => {
            let _ = reply.send(rename(
                connection,
                &platform_identifier,
                nickname.as_deref(),
            ));
        }
        Command::List { reply } => {
            let _ = reply.send(list(connection));
        }
        Command::Remove {
            platform_identifier,
            reply,
        } => {
            let result = (|| {
                let transaction = connection.unchecked_transaction()?;
                transaction.execute(
                    "DELETE FROM garage_battery_packs WHERE platform_identifier = ?1",
                    [&platform_identifier],
                )?;
                transaction.execute(
                    "DELETE FROM garage_vehicles WHERE platform_identifier = ?1",
                    [&platform_identifier],
                )?;
                transaction.execute(
                    "DELETE FROM selected_device WHERE platform_identifier = ?1",
                    [&platform_identifier],
                )?;
                transaction.execute(
                    "DELETE FROM last_connected_device WHERE platform_identifier = ?1",
                    [&platform_identifier],
                )?;
                transaction.commit()?;
                Ok(())
            })();
            let _ = reply.send(result);
        }
        Command::GetBatteryPack {
            platform_identifier,
            reply,
        } => {
            let _ = reply.send(get_battery_pack(connection, &platform_identifier));
        }
        Command::SetBatteryPack {
            platform_identifier,
            expected_revision,
            draft,
            reply,
        } => {
            let _ = reply.send(set_battery_pack(
                connection,
                &platform_identifier,
                expected_revision,
                draft.as_ref(),
            ));
        }
    }
}

fn normalize_draft(
    draft: Option<BatteryPackDraft>,
) -> Result<Option<BatteryPackDraft>, StorageError> {
    let Some(draft) = draft else {
        return Ok(None);
    };
    let selection = match draft.selection() {
        BatteryPackSelection::StockVariant {
            variant_key,
            advertised_wh,
        } => BatteryPackSelection::StockVariant {
            variant_key: normalize_stored_text(variant_key, "battery variant key")?,
            advertised_wh: *advertised_wh,
        },
        BatteryPackSelection::DirectWattHours { milli_watt_hours } => {
            BatteryPackSelection::DirectWattHours {
                milli_watt_hours: *milli_watt_hours,
            }
        }
        BatteryPackSelection::AmpHoursAtNominalVoltage {
            milli_amp_hours,
            nominal_voltage_millivolts,
        } => BatteryPackSelection::AmpHoursAtNominalVoltage {
            milli_amp_hours: *milli_amp_hours,
            nominal_voltage_millivolts: *nominal_voltage_millivolts,
        },
    };
    let configuration_key = draft
        .configuration_key()
        .map(|key| normalize_stored_text(key, "battery configuration key"))
        .transpose()?;
    BatteryPackDraft::new(selection, draft.confirmed_series_cells(), configuration_key)
        .map(Some)
        .map_err(|_| StorageError::BatteryPackInvalidInput)
}

fn get_battery_pack(
    connection: &Connection,
    platform_identifier: &str,
) -> Result<Option<GarageBatteryPackSnapshot>, StorageError> {
    let exists: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM garage_vehicles WHERE platform_identifier = ?1)",
        [platform_identifier],
        |row| row.get(0),
    )?;
    if !exists {
        return Err(StorageError::NotFound);
    }
    let row = connection
        .query_row(
            "SELECT revision, selection_kind, variant_key, advertised_wh, milli_watt_hours,
                    milli_amp_hours, nominal_voltage_mv, confirmed_series_cells, configuration_key
             FROM garage_battery_packs WHERE platform_identifier = ?1",
            [platform_identifier],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, Option<String>>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, Option<i64>>(3)?,
                    row.get::<_, Option<i64>>(4)?,
                    row.get::<_, Option<i64>>(5)?,
                    row.get::<_, Option<i64>>(6)?,
                    row.get::<_, Option<i64>>(7)?,
                    row.get::<_, Option<String>>(8)?,
                ))
            },
        )
        .optional()?;
    row.map(|row| snapshot_from_row(platform_identifier, row))
        .transpose()
}

type BatteryPackRow = (
    i64,
    Option<String>,
    Option<String>,
    Option<i64>,
    Option<i64>,
    Option<i64>,
    Option<i64>,
    Option<i64>,
    Option<String>,
);

fn snapshot_from_row(
    platform_identifier: &str,
    row: BatteryPackRow,
) -> Result<GarageBatteryPackSnapshot, StorageError> {
    let (
        revision,
        kind,
        variant_key,
        advertised_wh,
        milli_watt_hours,
        milli_amp_hours,
        nominal_voltage_mv,
        series_cells,
        configuration_key,
    ) = row;
    let revision = u64::try_from(revision).map_err(|_| StorageError::InvalidDatabaseIdentity)?;
    let draft = match kind.as_deref() {
        None => {
            if variant_key.is_some()
                || advertised_wh.is_some()
                || milli_watt_hours.is_some()
                || milli_amp_hours.is_some()
                || nominal_voltage_mv.is_some()
            {
                return Err(StorageError::InvalidDatabaseIdentity);
            }
            None
        }
        Some("stock_variant") => Some(
            BatteryPackDraft::new(
                BatteryPackSelection::StockVariant {
                    variant_key: variant_key.ok_or(StorageError::InvalidDatabaseIdentity)?,
                    advertised_wh: stored_u32(advertised_wh)?,
                },
                stored_series(series_cells)?,
                configuration_key,
            )
            .map_err(|_| StorageError::InvalidDatabaseIdentity)?,
        ),
        Some("direct_wh") => Some(
            BatteryPackDraft::new(
                BatteryPackSelection::DirectWattHours {
                    milli_watt_hours: stored_u64(milli_watt_hours)?,
                },
                stored_series(series_cells)?,
                configuration_key,
            )
            .map_err(|_| StorageError::InvalidDatabaseIdentity)?,
        ),
        Some("ah_nominal_voltage") => Some(
            BatteryPackDraft::new(
                BatteryPackSelection::AmpHoursAtNominalVoltage {
                    milli_amp_hours: stored_u32(milli_amp_hours)?,
                    nominal_voltage_millivolts: stored_u32(nominal_voltage_mv)?,
                },
                stored_series(series_cells)?,
                configuration_key,
            )
            .map_err(|_| StorageError::InvalidDatabaseIdentity)?,
        ),
        Some(_) => return Err(StorageError::InvalidDatabaseIdentity),
    };
    Ok(GarageBatteryPackSnapshot {
        platform_identifier: platform_identifier.to_owned(),
        revision,
        draft,
    })
}

fn stored_u32(value: Option<i64>) -> Result<u32, StorageError> {
    value
        .and_then(|value| u32::try_from(value).ok())
        .filter(|value| *value > 0)
        .ok_or(StorageError::InvalidDatabaseIdentity)
}

fn stored_u64(value: Option<i64>) -> Result<u64, StorageError> {
    value
        .and_then(|value| u64::try_from(value).ok())
        .filter(|value| *value > 0)
        .ok_or(StorageError::InvalidDatabaseIdentity)
}

fn stored_series(value: Option<i64>) -> Result<Option<SeriesCount>, StorageError> {
    value
        .map(|value| {
            u8::try_from(value)
                .ok()
                .filter(|value| *value > 0)
                .map(SeriesCount::new)
                .ok_or(StorageError::InvalidDatabaseIdentity)
        })
        .transpose()
}

struct BatteryPackSqlFields<'a> {
    kind: Option<&'static str>,
    variant_key: Option<&'a str>,
    advertised_wh: Option<i64>,
    milli_watt_hours: Option<i64>,
    milli_amp_hours: Option<i64>,
    nominal_voltage_mv: Option<i64>,
    confirmed_series_cells: Option<i64>,
    configuration_key: Option<&'a str>,
}

fn battery_pack_sql_fields(
    draft: Option<&BatteryPackDraft>,
) -> Result<BatteryPackSqlFields<'_>, StorageError> {
    let Some(draft) = draft else {
        return Ok(BatteryPackSqlFields {
            kind: None,
            variant_key: None,
            advertised_wh: None,
            milli_watt_hours: None,
            milli_amp_hours: None,
            nominal_voltage_mv: None,
            confirmed_series_cells: None,
            configuration_key: None,
        });
    };
    let shared_series = draft
        .confirmed_series_cells()
        .map(|value| i64::from(value.get()));
    let configuration_key = draft.configuration_key();
    let fields = match draft.selection() {
        BatteryPackSelection::StockVariant {
            variant_key,
            advertised_wh,
        } => BatteryPackSqlFields {
            kind: Some("stock_variant"),
            variant_key: Some(variant_key),
            advertised_wh: Some(i64::from(*advertised_wh)),
            milli_watt_hours: None,
            milli_amp_hours: None,
            nominal_voltage_mv: None,
            confirmed_series_cells: shared_series,
            configuration_key,
        },
        BatteryPackSelection::DirectWattHours { milli_watt_hours } => BatteryPackSqlFields {
            kind: Some("direct_wh"),
            variant_key: None,
            advertised_wh: None,
            milli_watt_hours: Some(
                i64::try_from(*milli_watt_hours)
                    .map_err(|_| StorageError::BatteryPackInvalidInput)?,
            ),
            milli_amp_hours: None,
            nominal_voltage_mv: None,
            confirmed_series_cells: shared_series,
            configuration_key,
        },
        BatteryPackSelection::AmpHoursAtNominalVoltage {
            milli_amp_hours,
            nominal_voltage_millivolts,
        } => BatteryPackSqlFields {
            kind: Some("ah_nominal_voltage"),
            variant_key: None,
            advertised_wh: None,
            milli_watt_hours: None,
            milli_amp_hours: Some(i64::from(*milli_amp_hours)),
            nominal_voltage_mv: Some(i64::from(*nominal_voltage_millivolts)),
            confirmed_series_cells: shared_series,
            configuration_key,
        },
    };
    Ok(fields)
}

fn set_battery_pack(
    connection: &Connection,
    platform_identifier: &str,
    expected_revision: u64,
    draft: Option<&BatteryPackDraft>,
) -> Result<GarageBatteryPackSnapshot, StorageError> {
    let transaction = connection.unchecked_transaction()?;
    let exists: bool = transaction.query_row(
        "SELECT EXISTS(SELECT 1 FROM garage_vehicles WHERE platform_identifier = ?1)",
        [platform_identifier],
        |row| row.get(0),
    )?;
    if !exists {
        return Err(StorageError::NotFound);
    }
    let actual_revision = transaction
        .query_row(
            "SELECT revision FROM garage_battery_packs WHERE platform_identifier = ?1",
            [platform_identifier],
            |row| row.get::<_, i64>(0),
        )
        .optional()?
        .map(u64::try_from)
        .transpose()
        .map_err(|_| StorageError::InvalidDatabaseIdentity)?
        .unwrap_or(0);
    if actual_revision != expected_revision {
        return Err(StorageError::BatteryPackRevisionConflict {
            expected: expected_revision,
            actual: actual_revision,
        });
    }
    let next_revision = actual_revision
        .checked_add(1)
        .ok_or(StorageError::BatteryPackInvalidInput)?;
    let next_revision_sql =
        i64::try_from(next_revision).map_err(|_| StorageError::BatteryPackInvalidInput)?;
    let fields = battery_pack_sql_fields(draft)?;
    transaction.execute(
        "INSERT INTO garage_battery_packs (
             platform_identifier, revision, selection_kind, variant_key, advertised_wh,
             milli_watt_hours, milli_amp_hours, nominal_voltage_mv, confirmed_series_cells,
             configuration_key
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
         ON CONFLICT(platform_identifier) DO UPDATE SET
             revision = excluded.revision,
             selection_kind = excluded.selection_kind,
             variant_key = excluded.variant_key,
             advertised_wh = excluded.advertised_wh,
             milli_watt_hours = excluded.milli_watt_hours,
             milli_amp_hours = excluded.milli_amp_hours,
             nominal_voltage_mv = excluded.nominal_voltage_mv,
             confirmed_series_cells = excluded.confirmed_series_cells,
             configuration_key = excluded.configuration_key",
        params![
            platform_identifier,
            next_revision_sql,
            fields.kind,
            fields.variant_key,
            fields.advertised_wh,
            fields.milli_watt_hours,
            fields.milli_amp_hours,
            fields.nominal_voltage_mv,
            fields.confirmed_series_cells,
            fields.configuration_key,
        ],
    )?;
    transaction.commit()?;
    Ok(GarageBatteryPackSnapshot {
        platform_identifier: platform_identifier.to_owned(),
        revision: next_revision,
        draft: draft.cloned(),
    })
}

fn normalize_optional_nickname(nickname: Option<&str>) -> Result<Option<String>, StorageError> {
    let Some(value) = nickname else {
        return Ok(None);
    };
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    normalize_stored_text(trimmed, "garage vehicle nickname").map(Some)
}

fn normalize_record(record: &GarageVehicleRecord) -> Result<GarageVehicleRecord, StorageError> {
    let platform_identifier =
        normalize_stored_text(&record.platform_identifier, "platform identifier")?;
    let display_name = normalize_stored_text(&record.display_name, "display name")?;
    let nickname = normalize_optional_nickname(record.nickname.as_deref())?;
    validate_sqlite_u64(
        record.last_connected_at_ms,
        "garage vehicle last_connected_at_ms",
    )?;
    if let Some(odometer_mm) = record.last_odometer_mm {
        validate_sqlite_u64(odometer_mm, "garage vehicle last_odometer_mm")?;
    }
    if let Some(observed_at_ms) = record.battery_observed_at_ms {
        validate_sqlite_u64(observed_at_ms, "garage vehicle battery_observed_at_ms")?;
    }
    if let Some(percent) = record.last_battery_percent
        && percent > 100
    {
        return Err(StorageError::InvalidStoredValue {
            field: "garage vehicle battery percent",
            value: percent.to_string(),
        });
    }
    let has_battery_reading =
        record.last_battery_percent.is_some() || record.last_voltage_mv.is_some();
    let (last_battery_percent, last_voltage_mv, battery_observed_at_ms) =
        match record.battery_observed_at_ms {
            Some(0) => (None, None, None),
            Some(ts) if has_battery_reading => (
                record.last_battery_percent,
                record.last_voltage_mv,
                Some(ts),
            ),
            Some(_) => (None, None, None),
            None => (record.last_battery_percent, record.last_voltage_mv, None),
        };
    Ok(GarageVehicleRecord {
        platform_identifier,
        display_name,
        nickname,
        vehicle_kind: record.vehicle_kind,
        last_connected_at_ms: record.last_connected_at_ms,
        last_battery_percent,
        last_voltage_mv,
        last_odometer_mm: record.last_odometer_mm,
        battery_observed_at_ms,
    })
}

fn validate_sqlite_u64(value: u64, field: &'static str) -> Result<(), StorageError> {
    i64::try_from(value).map_err(|_| StorageError::InvalidStoredValue {
        field,
        value: value.to_string(),
    })?;
    Ok(())
}

fn upsert(connection: &Connection, record: &GarageVehicleRecord) -> Result<(), StorageError> {
    let affected_rows = connection.execute(
        "INSERT INTO garage_vehicles (
             platform_identifier,
             display_name,
             nickname,
             vehicle_kind,
             last_connected_at_ms,
             last_battery_percent,
             last_voltage_mv,
             last_odometer_mm,
             battery_observed_at_ms
         )
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
         ON CONFLICT(platform_identifier) DO UPDATE SET
             display_name = CASE
                 WHEN excluded.last_connected_at_ms >= garage_vehicles.last_connected_at_ms
                     THEN excluded.display_name
                 ELSE garage_vehicles.display_name
             END,
             nickname = CASE
                 WHEN excluded.nickname IS NOT NULL
                      AND (garage_vehicles.nickname IS NULL
                           OR excluded.last_connected_at_ms >= garage_vehicles.last_connected_at_ms)
                     THEN excluded.nickname
                 ELSE garage_vehicles.nickname
             END,
             vehicle_kind = CASE
                 WHEN excluded.vehicle_kind = 'unknown' THEN garage_vehicles.vehicle_kind
                 WHEN garage_vehicles.vehicle_kind = 'unknown'
                      OR excluded.last_connected_at_ms >= garage_vehicles.last_connected_at_ms
                     THEN excluded.vehicle_kind
                 ELSE garage_vehicles.vehicle_kind
             END,
             last_connected_at_ms = MAX(garage_vehicles.last_connected_at_ms, excluded.last_connected_at_ms),
             last_battery_percent = CASE
                 WHEN excluded.battery_observed_at_ms IS NOT NULL
                      AND excluded.battery_observed_at_ms > COALESCE(garage_vehicles.battery_observed_at_ms, 0)
                     THEN excluded.last_battery_percent
                 WHEN excluded.battery_observed_at_ms IS NOT NULL
                      AND excluded.battery_observed_at_ms = garage_vehicles.battery_observed_at_ms
                     THEN COALESCE(excluded.last_battery_percent, garage_vehicles.last_battery_percent)
                 WHEN excluded.battery_observed_at_ms IS NULL
                      AND garage_vehicles.battery_observed_at_ms IS NULL
                      AND excluded.last_connected_at_ms >= garage_vehicles.last_connected_at_ms
                      AND (excluded.last_battery_percent IS NOT NULL OR excluded.last_voltage_mv IS NOT NULL)
                     THEN excluded.last_battery_percent
                 ELSE garage_vehicles.last_battery_percent
             END,
             last_voltage_mv = CASE
                 WHEN excluded.battery_observed_at_ms IS NOT NULL
                      AND excluded.battery_observed_at_ms > COALESCE(garage_vehicles.battery_observed_at_ms, 0)
                     THEN excluded.last_voltage_mv
                 WHEN excluded.battery_observed_at_ms IS NOT NULL
                      AND excluded.battery_observed_at_ms = garage_vehicles.battery_observed_at_ms
                     THEN COALESCE(excluded.last_voltage_mv, garage_vehicles.last_voltage_mv)
                 WHEN excluded.battery_observed_at_ms IS NULL
                      AND garage_vehicles.battery_observed_at_ms IS NULL
                      AND excluded.last_connected_at_ms >= garage_vehicles.last_connected_at_ms
                      AND (excluded.last_battery_percent IS NOT NULL OR excluded.last_voltage_mv IS NOT NULL)
                     THEN excluded.last_voltage_mv
                 ELSE garage_vehicles.last_voltage_mv
             END,
             last_odometer_mm = CASE
                 WHEN excluded.last_odometer_mm IS NOT NULL
                      AND (garage_vehicles.last_odometer_mm IS NULL
                           OR excluded.last_connected_at_ms >= garage_vehicles.last_connected_at_ms)
                     THEN excluded.last_odometer_mm
                 ELSE garage_vehicles.last_odometer_mm
             END,
             battery_observed_at_ms = CASE
                 WHEN excluded.battery_observed_at_ms IS NOT NULL
                      AND excluded.battery_observed_at_ms >= COALESCE(garage_vehicles.battery_observed_at_ms, 0)
                     THEN excluded.battery_observed_at_ms
                 ELSE garage_vehicles.battery_observed_at_ms
             END",
        params![
            record.platform_identifier,
            record.display_name,
            record.nickname,
            kind_key(record.vehicle_kind),
            record.last_connected_at_ms,
            record.last_battery_percent,
            record.last_voltage_mv,
            record.last_odometer_mm,
            record.battery_observed_at_ms,
        ],
    )?;
    if affected_rows == 1 {
        Ok(())
    } else {
        Err(StorageError::InvalidDatabaseIdentity)
    }
}

fn rename(
    connection: &Connection,
    platform_identifier: &str,
    nickname: Option<&str>,
) -> Result<(), StorageError> {
    let affected_rows = connection.execute(
        "UPDATE garage_vehicles SET nickname = ?2 WHERE platform_identifier = ?1",
        params![platform_identifier, nickname],
    )?;
    match affected_rows {
        0 => Err(StorageError::NotFound),
        1 => Ok(()),
        _ => Err(StorageError::InvalidDatabaseIdentity),
    }
}

type GarageVehicleRow = (
    String,
    String,
    Option<String>,
    String,
    u64,
    Option<u8>,
    Option<u32>,
    Option<u64>,
    Option<u64>,
);

fn map_garage_vehicle_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<GarageVehicleRow> {
    Ok((
        row.get(0)?,
        row.get(1)?,
        row.get(2)?,
        row.get(3)?,
        row.get(4)?,
        row.get(5)?,
        row.get(6)?,
        row.get(7)?,
        row.get(8)?,
    ))
}

fn parse_garage_vehicle_row(row: GarageVehicleRow) -> Result<GarageVehicleRecord, StorageError> {
    let (
        platform_identifier,
        display_name,
        nickname,
        vehicle_kind_raw,
        last_connected_at_ms,
        last_battery_percent,
        last_voltage_mv,
        last_odometer_mm,
        battery_observed_at_ms,
    ) = row;
    let vehicle_kind = parse_kind_key(&vehicle_kind_raw)?;
    if let Some(percent) = last_battery_percent
        && percent > 100
    {
        return Err(StorageError::InvalidStoredValue {
            field: "garage vehicle battery percent",
            value: percent.to_string(),
        });
    }
    Ok(GarageVehicleRecord {
        platform_identifier,
        display_name,
        nickname,
        vehicle_kind,
        last_connected_at_ms,
        last_battery_percent,
        last_voltage_mv,
        last_odometer_mm,
        battery_observed_at_ms,
    })
}

fn get(
    connection: &Connection,
    platform_identifier: &str,
) -> Result<Option<GarageVehicleRecord>, StorageError> {
    connection
        .query_row(
            "SELECT platform_identifier, display_name, nickname, vehicle_kind,
                    last_connected_at_ms, last_battery_percent, last_voltage_mv,
                    last_odometer_mm, battery_observed_at_ms
               FROM garage_vehicles
              WHERE platform_identifier = ?1",
            [platform_identifier],
            map_garage_vehicle_row,
        )
        .optional()?
        .map(parse_garage_vehicle_row)
        .transpose()
}

fn list(connection: &Connection) -> Result<Vec<GarageVehicleRecord>, StorageError> {
    let mut statement = connection.prepare(
        "SELECT platform_identifier, display_name, nickname, vehicle_kind,
                last_connected_at_ms, last_battery_percent, last_voltage_mv,
                last_odometer_mm, battery_observed_at_ms
           FROM garage_vehicles
          ORDER BY last_connected_at_ms DESC, platform_identifier ASC",
    )?;
    let rows = statement.query_map([], map_garage_vehicle_row)?;
    rows.map(|row| parse_garage_vehicle_row(row?)).collect()
}

const fn kind_key(kind: VehicleKind) -> &'static str {
    super::device_vehicle::kind_key(kind)
}

fn parse_kind_key(key: &str) -> Result<VehicleKind, StorageError> {
    super::device_vehicle::parse_kind_key(key).ok_or_else(|| StorageError::InvalidStoredValue {
        field: "garage vehicle kind",
        value: key.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn get_garage_vehicle_returns_saved_record_and_rejects_blank_identifier() {
        let dir = tempdir().unwrap();
        let db = RideDatabase::open(&dir.path().join("garage-get.sqlite")).unwrap();

        assert_eq!(db.get_garage_vehicle("missing").unwrap(), None);
        assert!(matches!(
            db.get_garage_vehicle("   "),
            Err(StorageError::InvalidStoredValue { .. })
        ));

        let record = GarageVehicleRecord {
            platform_identifier: "wheel-get".to_owned(),
            display_name: "Veteran Lynx".to_owned(),
            nickname: Some("Commuter".to_owned()),
            vehicle_kind: VehicleKind::ElectricUnicycle,
            last_connected_at_ms: 42_000,
            last_battery_percent: Some(88),
            last_voltage_mv: Some(138_200),
            last_odometer_mm: Some(12_345_000),
            battery_observed_at_ms: Some(41_500),
        };
        db.upsert_garage_vehicle(record.clone()).unwrap();

        assert_eq!(db.get_garage_vehicle("wheel-get").unwrap(), Some(record));
        db.shutdown().unwrap();
    }
}
