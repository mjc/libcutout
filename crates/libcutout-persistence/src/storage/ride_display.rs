use super::{Reply, StorageError};
use cutout_core::{
    MAX_ALARM_HEADROOM_PERMILLE, MIN_ALARM_HEADROOM_PERMILLE, RideDisplayPreferences,
    RideFaceStyle, RidePalette, VehicleKind,
};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior};

pub(super) const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS ride_display_preferences (
        device_identity TEXT PRIMARY KEY NOT NULL CHECK (length(device_identity) BETWEEN 1 AND 512),
        face_style TEXT NOT NULL CHECK (face_style IN ('fused', 'trail_map', 'envelope_ribbon', 'road_sign', 'mechanical_counter', 'swept_arc')),
        palette TEXT NOT NULL CHECK (palette IN ('trail_pine', 'graphite_signal', 'system_adaptive')),
        tiles_csv TEXT NOT NULL CHECK (length(tiles_csv) <= 512),
        show_session_strip INTEGER NOT NULL CHECK (show_session_strip IN (0, 1)),
        show_envelope_ribbon INTEGER NOT NULL CHECK (show_envelope_ribbon IN (0, 1)),
        alarm_headroom_permille INTEGER NOT NULL CHECK (alarm_headroom_permille BETWEEN 50 AND 500)
    );";

pub(super) fn upgrade_schema_in_transaction(connection: &Connection) -> Result<(), StorageError> {
    connection.execute_batch(SCHEMA)?;
    let table_sql: Option<String> = connection
        .query_row(
            "SELECT sql FROM sqlite_schema WHERE type = 'table' AND name = 'ride_display_preferences'",
            [],
            |row| row.get(0),
        )
        .optional()?;
    if table_sql.is_some_and(|sql| !sql.contains("'swept_arc'")) {
        connection.execute_batch(
            "DROP TABLE IF EXISTS ride_display_preferences_migrated;
             CREATE TABLE ride_display_preferences_migrated (
                 device_identity TEXT PRIMARY KEY NOT NULL CHECK (length(device_identity) BETWEEN 1 AND 512),
                 face_style TEXT NOT NULL CHECK (face_style IN ('fused', 'trail_map', 'envelope_ribbon', 'road_sign', 'mechanical_counter', 'swept_arc')),
                 palette TEXT NOT NULL CHECK (palette IN ('trail_pine', 'graphite_signal', 'system_adaptive')),
                 tiles_csv TEXT NOT NULL CHECK (length(tiles_csv) <= 512),
                 show_session_strip INTEGER NOT NULL CHECK (show_session_strip IN (0, 1)),
                 show_envelope_ribbon INTEGER NOT NULL CHECK (show_envelope_ribbon IN (0, 1)),
                 alarm_headroom_permille INTEGER NOT NULL CHECK (alarm_headroom_permille BETWEEN 50 AND 500)
             );
             INSERT INTO ride_display_preferences_migrated
                 (device_identity, face_style, palette, tiles_csv, show_session_strip, show_envelope_ribbon, alarm_headroom_permille)
             SELECT device_identity, face_style, palette, tiles_csv, show_session_strip, show_envelope_ribbon, alarm_headroom_permille
               FROM ride_display_preferences;
             DROP TABLE ride_display_preferences;
             ALTER TABLE ride_display_preferences_migrated RENAME TO ride_display_preferences;",
        )?;
    }
    Ok(())
}

pub(super) fn ensure_schema(connection: &mut Connection) -> Result<(), StorageError> {
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    upgrade_schema_in_transaction(&transaction)?;
    transaction.commit()?;
    Ok(())
}

pub(super) fn verify_schema(connection: &Connection) -> Result<(), StorageError> {
    let mut statement = connection.prepare("PRAGMA table_info(ride_display_preferences)")?;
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
        ("device_identity".to_owned(), "TEXT".to_owned(), 1, 1),
        ("face_style".to_owned(), "TEXT".to_owned(), 1, 0),
        ("palette".to_owned(), "TEXT".to_owned(), 1, 0),
        ("tiles_csv".to_owned(), "TEXT".to_owned(), 1, 0),
        ("show_session_strip".to_owned(), "INTEGER".to_owned(), 1, 0),
        (
            "show_envelope_ribbon".to_owned(),
            "INTEGER".to_owned(),
            1,
            0,
        ),
        (
            "alarm_headroom_permille".to_owned(),
            "INTEGER".to_owned(),
            1,
            0,
        ),
    ];
    if columns != expected {
        return Err(StorageError::InvalidDatabaseIdentity);
    }
    let table_sql: Option<String> = connection
        .query_row(
            "SELECT sql FROM sqlite_schema WHERE type = 'table' AND name = 'ride_display_preferences'",
            [],
            |row| row.get(0),
        )
        .optional()?;
    if !table_sql.is_some_and(|sql| sql.contains("'swept_arc'")) {
        return Err(StorageError::InvalidDatabaseIdentity);
    }
    Ok(())
}

pub(super) enum Command {
    LoadForDevice {
        device_identity: String,
        vehicle_kind: VehicleKind,
        reply: Reply<RideDisplayPreferences>,
    },
    SaveForDevice {
        device_identity: String,
        preferences: RideDisplayPreferences,
        reply: Reply<RideDisplayPreferences>,
    },
}

pub(super) fn dispatch(connection: &mut Connection, command: Command) {
    match command {
        Command::LoadForDevice {
            device_identity,
            vehicle_kind,
            reply,
        } => {
            let _ = reply.send(load_for_device(connection, &device_identity, vehicle_kind));
        }
        Command::SaveForDevice {
            device_identity,
            preferences,
            reply,
        } => {
            let _ = reply.send(save_for_device(connection, &device_identity, preferences));
        }
    }
}

/// Shared fallback device key used for pre-connection Setup display edits.
const DEFAULT_RIDE_DISPLAY_DEVICE_IDENTITY: &str = "default";

struct StoredRideDisplayRow {
    face_style: String,
    palette: String,
    tiles_csv: String,
    show_session_strip: i64,
    show_envelope_ribbon: i64,
    alarm_headroom_permille: i64,
}

fn query_device_row(
    connection: &Connection,
    device_identity: &str,
) -> Result<Option<StoredRideDisplayRow>, StorageError> {
    connection
        .query_row(
            "SELECT face_style, palette, tiles_csv, show_session_strip,
                    show_envelope_ribbon, alarm_headroom_permille
               FROM ride_display_preferences
              WHERE device_identity = ?1",
            [device_identity],
            |row| {
                Ok(StoredRideDisplayRow {
                    face_style: row.get(0)?,
                    palette: row.get(1)?,
                    tiles_csv: row.get(2)?,
                    show_session_strip: row.get(3)?,
                    show_envelope_ribbon: row.get(4)?,
                    alarm_headroom_permille: row.get(5)?,
                })
            },
        )
        .optional()
        .map_err(StorageError::from)
}

fn load_for_device(
    connection: &Connection,
    device_identity: &str,
    vehicle_kind: VehicleKind,
) -> Result<RideDisplayPreferences, StorageError> {
    let mut stored = query_device_row(connection, device_identity)?;
    if stored.is_none() && device_identity != DEFAULT_RIDE_DISPLAY_DEVICE_IDENTITY {
        stored = query_device_row(connection, DEFAULT_RIDE_DISPLAY_DEVICE_IDENTITY)?;
    }

    let Some(row) = stored else {
        return Ok(RideDisplayPreferences::default_for_vehicle(vehicle_kind));
    };

    let face_style = RideFaceStyle::from_storage_key(&row.face_style).ok_or_else(|| {
        StorageError::InvalidStoredValue {
            field: "ride display face style",
            value: row.face_style,
        }
    })?;
    let palette = RidePalette::from_storage_key(&row.palette).ok_or_else(|| {
        StorageError::InvalidStoredValue {
            field: "ride display palette",
            value: row.palette,
        }
    })?;
    let tiles = RideDisplayPreferences::decode_tiles_csv(&row.tiles_csv).ok_or_else(|| {
        StorageError::InvalidStoredValue {
            field: "ride display tiles",
            value: row.tiles_csv,
        }
    })?;
    let show_session_strip =
        decode_flag("ride display show_session_strip", row.show_session_strip)?;
    let show_envelope_ribbon = decode_flag(
        "ride display show_envelope_ribbon",
        row.show_envelope_ribbon,
    )?;
    let alarm_headroom_permille = u16::try_from(row.alarm_headroom_permille).map_err(|_| {
        StorageError::InvalidStoredValue {
            field: "ride display alarm headroom",
            value: row.alarm_headroom_permille.to_string(),
        }
    })?;
    if !(MIN_ALARM_HEADROOM_PERMILLE..=MAX_ALARM_HEADROOM_PERMILLE)
        .contains(&alarm_headroom_permille)
    {
        return Err(StorageError::InvalidStoredValue {
            field: "ride display alarm headroom",
            value: row.alarm_headroom_permille.to_string(),
        });
    }

    Ok(RideDisplayPreferences {
        face_style,
        palette,
        tiles,
        show_session_strip,
        show_envelope_ribbon,
        alarm_headroom_permille,
    })
}

fn save_for_device(
    connection: &Connection,
    device_identity: &str,
    preferences: RideDisplayPreferences,
) -> Result<RideDisplayPreferences, StorageError> {
    let normalized = preferences.normalized();
    let tiles_csv = normalized.encode_tiles_csv();
    let affected_rows = connection.execute(
        "INSERT INTO ride_display_preferences
             (device_identity, face_style, palette, tiles_csv,
              show_session_strip, show_envelope_ribbon, alarm_headroom_permille)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(device_identity) DO UPDATE SET
             face_style = excluded.face_style,
             palette = excluded.palette,
             tiles_csv = excluded.tiles_csv,
             show_session_strip = excluded.show_session_strip,
             show_envelope_ribbon = excluded.show_envelope_ribbon,
             alarm_headroom_permille = excluded.alarm_headroom_permille",
        rusqlite::params![
            device_identity,
            normalized.face_style.storage_key(),
            normalized.palette.storage_key(),
            tiles_csv,
            i64::from(normalized.show_session_strip),
            i64::from(normalized.show_envelope_ribbon),
            i64::from(normalized.alarm_headroom_permille),
        ],
    )?;
    if affected_rows == 1 {
        Ok(normalized)
    } else {
        Err(StorageError::InvalidDatabaseIdentity)
    }
}

fn decode_flag(field: &'static str, value: i64) -> Result<bool, StorageError> {
    match value {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(StorageError::InvalidStoredValue {
            field,
            value: value.to_string(),
        }),
    }
}
