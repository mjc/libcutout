//! Durable multi-vehicle garage snapshots with preserved user nicknames and observation ages.

use super::{Reply, RideDatabase, StorageError, normalize_stored_text};
use cutout_core::VehicleKind;
use rusqlite::{Connection, params};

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

pub(super) fn ensure_schema(connection: &Connection) -> Result<(), StorageError> {
    connection.execute_batch(SCHEMA)?;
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
    Ok(())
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

pub(super) enum Command {
    Upsert {
        record: GarageVehicleRecord,
        reply: Reply<()>,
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
}

pub(super) fn dispatch(connection: &Connection, command: Command) {
    match command {
        Command::Upsert { record, reply } => {
            let _ = reply.send(upsert(connection, &record));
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
            let result = connection
                .execute(
                    "DELETE FROM garage_vehicles WHERE platform_identifier = ?1",
                    [platform_identifier],
                )
                .map(|_| ())
                .map_err(Into::into);
            let _ = reply.send(result);
        }
    }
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

fn list(connection: &Connection) -> Result<Vec<GarageVehicleRecord>, StorageError> {
    let mut statement = connection.prepare(
        "SELECT platform_identifier, display_name, nickname, vehicle_kind,
                last_connected_at_ms, last_battery_percent, last_voltage_mv,
                last_odometer_mm, battery_observed_at_ms
           FROM garage_vehicles
          ORDER BY last_connected_at_ms DESC, platform_identifier ASC",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, Option<String>>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, u64>(4)?,
            row.get::<_, Option<u8>>(5)?,
            row.get::<_, Option<u32>>(6)?,
            row.get::<_, Option<u64>>(7)?,
            row.get::<_, Option<u64>>(8)?,
        ))
    })?;

    let mut vehicles = Vec::new();
    for row in rows {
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
        ) = row?;
        let vehicle_kind = parse_kind_key(&vehicle_kind_raw)?;
        if let Some(percent) = last_battery_percent
            && percent > 100
        {
            return Err(StorageError::InvalidStoredValue {
                field: "garage vehicle battery percent",
                value: percent.to_string(),
            });
        }
        vehicles.push(GarageVehicleRecord {
            platform_identifier,
            display_name,
            nickname,
            vehicle_kind,
            last_connected_at_ms,
            last_battery_percent,
            last_voltage_mv,
            last_odometer_mm,
            battery_observed_at_ms,
        });
    }
    Ok(vehicles)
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
