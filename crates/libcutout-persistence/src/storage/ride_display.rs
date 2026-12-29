use super::{Reply, StorageError};
use cutout_core::{
    HeadroomPermille, HorizonScenePreferences, HorizonSeason, HorizonSkyTime,
    RideDisplayPreferences, RideDisplayTarget, RideFaceStyle, RidePalette, VehicleKind,
};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior};

pub(super) const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS ride_display_preferences (
        device_identity TEXT PRIMARY KEY NOT NULL CHECK (length(device_identity) BETWEEN 1 AND 512),
        face_style TEXT NOT NULL CHECK (face_style IN ('horizon')),
        palette TEXT NOT NULL CHECK (palette IN ('trail_pine', 'graphite_signal', 'system_adaptive')),
        tiles_csv TEXT NOT NULL CHECK (length(tiles_csv) <= 512),
        show_session_strip INTEGER NOT NULL CHECK (show_session_strip IN (0, 1)),
        alarm_headroom_permille INTEGER NOT NULL CHECK (alarm_headroom_permille BETWEEN 50 AND 500),
        show_estimated_range INTEGER NOT NULL DEFAULT 1 CHECK (show_estimated_range IN (0, 1)),
        use_metric_units INTEGER NOT NULL DEFAULT 0 CHECK (use_metric_units IN (0, 1))
    );
    CREATE TABLE IF NOT EXISTS horizon_scene_preferences (
        device_identity TEXT PRIMARY KEY NOT NULL CHECK (length(device_identity) BETWEEN 1 AND 512),
        season TEXT NOT NULL CHECK (season IN ('spring', 'summer', 'autumn', 'winter')),
        sky_time TEXT NOT NULL CHECK (sky_time IN ('dawn', 'sunrise', 'morning', 'noon', 'afternoon', 'sunset', 'dusk', 'night'))
    );
    CREATE TABLE IF NOT EXISTS charging_stop_prompt_history (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        ride_id TEXT NOT NULL CHECK (length(ride_id) = 36),
        latitude_fixed INTEGER NOT NULL CHECK (latitude_fixed BETWEEN -900000000 AND 900000000),
        longitude_fixed INTEGER NOT NULL CHECK (longitude_fixed BETWEEN -1800000000 AND 1800000000),
        UNIQUE (ride_id, latitude_fixed, longitude_fixed)
    );";

pub(super) fn upgrade_schema_in_transaction(connection: &Connection) -> Result<(), StorageError> {
    connection.execute_batch(SCHEMA)?;
    let has_range_visibility: bool = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('ride_display_preferences') WHERE name = 'show_estimated_range')",
        [],
        |row| row.get(0),
    )?;
    if !has_range_visibility {
        connection.execute_batch(
            "ALTER TABLE ride_display_preferences
             ADD COLUMN show_estimated_range INTEGER NOT NULL DEFAULT 1 CHECK (show_estimated_range IN (0, 1));",
        )?;
    }
    let has_metric_units: bool = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('ride_display_preferences') WHERE name = 'use_metric_units')",
        [],
        |row| row.get(0),
    )?;
    if !has_metric_units {
        connection.execute_batch(
            "ALTER TABLE ride_display_preferences
             ADD COLUMN use_metric_units INTEGER NOT NULL DEFAULT 0 CHECK (use_metric_units IN (0, 1));",
        )?;
    }
    let table_sql: Option<String> = connection
        .query_row(
            "SELECT sql FROM sqlite_schema WHERE type = 'table' AND name = 'ride_display_preferences'",
            [],
            |row| row.get(0),
        )
        .optional()?;
    if table_sql.is_some_and(|sql| {
        !sql.contains("'horizon'")
            || sql.contains("'fused'")
            || sql.contains("show_envelope_ribbon")
    }) {
        connection.execute_batch(
            "DROP TABLE IF EXISTS ride_display_preferences_migrated;
             CREATE TABLE ride_display_preferences_migrated (
                 device_identity TEXT PRIMARY KEY NOT NULL CHECK (length(device_identity) BETWEEN 1 AND 512),
                 face_style TEXT NOT NULL CHECK (face_style IN ('horizon')),
                 palette TEXT NOT NULL CHECK (palette IN ('trail_pine', 'graphite_signal', 'system_adaptive')),
                 tiles_csv TEXT NOT NULL CHECK (length(tiles_csv) <= 512),
                 show_session_strip INTEGER NOT NULL CHECK (show_session_strip IN (0, 1)),
                 alarm_headroom_permille INTEGER NOT NULL CHECK (alarm_headroom_permille BETWEEN 50 AND 500),
                 show_estimated_range INTEGER NOT NULL DEFAULT 1 CHECK (show_estimated_range IN (0, 1)),
                 use_metric_units INTEGER NOT NULL DEFAULT 0 CHECK (use_metric_units IN (0, 1))
             );
             INSERT INTO ride_display_preferences_migrated
                 (device_identity, face_style, palette, tiles_csv, show_session_strip, alarm_headroom_permille, show_estimated_range, use_metric_units)
             SELECT device_identity, 'horizon', palette, tiles_csv, show_session_strip, alarm_headroom_permille, show_estimated_range, use_metric_units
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
            "alarm_headroom_permille".to_owned(),
            "INTEGER".to_owned(),
            1,
            0,
        ),
        (
            "show_estimated_range".to_owned(),
            "INTEGER".to_owned(),
            1,
            0,
        ),
        ("use_metric_units".to_owned(), "INTEGER".to_owned(), 1, 0),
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
    if !table_sql.is_some_and(|sql| {
        sql.contains("'horizon'")
            && !sql.contains("'fused'")
            && !sql.contains("show_envelope_ribbon")
            && sql.contains("CHECK (use_metric_units IN (0, 1))")
    }) {
        return Err(StorageError::InvalidDatabaseIdentity);
    }
    let scene_sql: Option<String> = connection
        .query_row(
            "SELECT sql FROM sqlite_schema WHERE type = 'table' AND name = 'horizon_scene_preferences'",
            [],
            |row| row.get(0),
        )
        .optional()?;
    if !scene_sql.is_some_and(|sql| {
        sql.contains("'spring'")
            && sql.contains("'winter'")
            && sql.contains("'sunrise'")
            && sql.contains("'night'")
    }) {
        return Err(StorageError::InvalidDatabaseIdentity);
    }
    Ok(())
}

pub(super) enum Command {
    LoadChargingStopHistory {
        ride_id: String,
        reply: Reply<Vec<(i32, i32)>>,
    },
    SaveChargingStopLocation {
        ride_id: String,
        latitude_fixed: i32,
        longitude_fixed: i32,
        reply: Reply<()>,
    },
    LoadSettings {
        target: RideDisplayTarget,
        vehicle_kind: VehicleKind,
        reply: Reply<(RideDisplayPreferences, HorizonScenePreferences)>,
    },
    LoadForDevice {
        target: RideDisplayTarget,
        vehicle_kind: VehicleKind,
        reply: Reply<RideDisplayPreferences>,
    },
    SaveForDevice {
        target: RideDisplayTarget,
        preferences: RideDisplayPreferences,
        scene: Option<HorizonScenePreferences>,
        reply: Reply<RideDisplayPreferences>,
    },
    LoadScene {
        target: RideDisplayTarget,
        reply: Reply<HorizonScenePreferences>,
    },
    SaveScene {
        target: RideDisplayTarget,
        preferences: HorizonScenePreferences,
        reply: Reply<HorizonScenePreferences>,
    },
}

pub(super) fn dispatch(connection: &mut Connection, command: Command) {
    match command {
        Command::LoadChargingStopHistory { ride_id, reply } => {
            let _ = reply.send(load_charging_stop_history(connection, &ride_id));
        }
        Command::SaveChargingStopLocation {
            ride_id,
            latitude_fixed,
            longitude_fixed,
            reply,
        } => {
            let _ = reply.send(save_charging_stop_location(
                connection,
                &ride_id,
                latitude_fixed,
                longitude_fixed,
            ));
        }
        Command::LoadSettings {
            target,
            vehicle_kind,
            reply,
        } => {
            let _ = reply.send(load_settings(connection, &target, vehicle_kind));
        }
        Command::LoadForDevice {
            target,
            vehicle_kind,
            reply,
        } => {
            let _ = reply.send(load_for_device(connection, &target, vehicle_kind));
        }
        Command::SaveForDevice {
            target,
            preferences,
            scene,
            reply,
        } => {
            let _ = reply.send(save_display_settings(
                connection,
                &target,
                preferences,
                scene,
            ));
        }
        Command::LoadScene { target, reply } => {
            let _ = reply.send(load_scene_for_device(connection, &target));
        }
        Command::SaveScene {
            target,
            preferences,
            reply,
        } => {
            let _ = reply.send(save_scene_for_device(connection, &target, preferences));
        }
    }
}

fn load_charging_stop_history(
    connection: &Connection,
    ride_id: &str,
) -> Result<Vec<(i32, i32)>, StorageError> {
    let mut statement = connection.prepare(
        "SELECT latitude_fixed, longitude_fixed
         FROM charging_stop_prompt_history WHERE ride_id = ?1
         ORDER BY id DESC LIMIT 1024",
    )?;
    let rows = statement.query_map([ride_id], |row| Ok((row.get(0)?, row.get(1)?)))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(StorageError::from)
}

fn save_charging_stop_location(
    connection: &mut Connection,
    ride_id: &str,
    latitude_fixed: i32,
    longitude_fixed: i32,
) -> Result<(), StorageError> {
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    transaction.execute(
        "INSERT OR IGNORE INTO charging_stop_prompt_history
         (ride_id, latitude_fixed, longitude_fixed) VALUES (?1, ?2, ?3)",
        rusqlite::params![ride_id, latitude_fixed, longitude_fixed],
    )?;
    transaction.execute(
        "DELETE FROM charging_stop_prompt_history
         WHERE ride_id = ?1 AND id NOT IN (
             SELECT id FROM charging_stop_prompt_history
             WHERE ride_id = ?1 ORDER BY id DESC LIMIT 1024
         )",
        [ride_id],
    )?;
    transaction.commit()?;
    Ok(())
}

fn load_settings(
    connection: &mut Connection,
    target: &RideDisplayTarget,
    kind: VehicleKind,
) -> Result<(RideDisplayPreferences, HorizonScenePreferences), StorageError> {
    let transaction = connection.transaction()?;
    let display = load_for_device(&transaction, target, kind)?;
    let scene = load_scene_for_device(&transaction, target)?;
    transaction.commit()?;
    Ok((display, scene))
}

fn load_scene_for_device(
    connection: &Connection,
    target: &RideDisplayTarget,
) -> Result<HorizonScenePreferences, StorageError> {
    let stored: Option<(String, String)> = connection
        .query_row(
            "SELECT season, sky_time FROM horizon_scene_preferences WHERE device_identity = ?1",
            [target.as_storage_key()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let Some((season, sky_time)) = stored else {
        return Ok(HorizonScenePreferences::default());
    };
    Ok(HorizonScenePreferences {
        season: HorizonSeason::from_storage_key(&season).ok_or_else(|| {
            StorageError::InvalidStoredValue {
                field: "horizon season",
                value: season,
            }
        })?,
        sky_time: HorizonSkyTime::from_storage_key(&sky_time).ok_or_else(|| {
            StorageError::InvalidStoredValue {
                field: "horizon sky time",
                value: sky_time,
            }
        })?,
    })
}

fn save_display_settings(
    connection: &mut Connection,
    target: &RideDisplayTarget,
    preferences: RideDisplayPreferences,
    scene: Option<HorizonScenePreferences>,
) -> Result<RideDisplayPreferences, StorageError> {
    let Some(scene) = scene else {
        return save_for_device(connection, target, preferences);
    };
    let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let saved = save_for_device(&tx, target, preferences)?;
    save_scene_for_device(&tx, target, scene)?;
    tx.commit()?;
    Ok(saved)
}

fn save_scene_for_device(
    connection: &Connection,
    target: &RideDisplayTarget,
    preferences: HorizonScenePreferences,
) -> Result<HorizonScenePreferences, StorageError> {
    let affected = connection.execute(
        "INSERT INTO horizon_scene_preferences (device_identity, season, sky_time) VALUES (?1, ?2, ?3)
         ON CONFLICT(device_identity) DO UPDATE SET season = excluded.season, sky_time = excluded.sky_time",
        rusqlite::params![
            target.as_storage_key(),
            preferences.season.storage_key(),
            preferences.sky_time.storage_key()
        ],
    )?;
    if affected == 1 {
        Ok(preferences)
    } else {
        Err(StorageError::InvalidDatabaseIdentity)
    }
}

struct StoredRideDisplayRow {
    face_style: String,
    palette: String,
    tiles_csv: String,
    show_session_strip: i64,
    show_estimated_range: i64,
    use_metric_units: i64,
    alarm_headroom_permille: i64,
}

fn query_device_row(
    connection: &Connection,
    target: &RideDisplayTarget,
) -> Result<Option<StoredRideDisplayRow>, StorageError> {
    connection
        .query_row(
            "SELECT face_style, palette, tiles_csv, show_session_strip, show_estimated_range, use_metric_units, alarm_headroom_permille
               FROM ride_display_preferences
              WHERE device_identity = ?1",
            [target.as_storage_key()],
            |row| {
                Ok(StoredRideDisplayRow {
                    face_style: row.get(0)?,
                    palette: row.get(1)?,
                    tiles_csv: row.get(2)?,
                    show_session_strip: row.get(3)?,
                    show_estimated_range: row.get(4)?,
                    use_metric_units: row.get(5)?,
                    alarm_headroom_permille: row.get(6)?,
                })
            },
        )
        .optional()
        .map_err(StorageError::from)
}

fn load_for_device(
    connection: &Connection,
    target: &RideDisplayTarget,
    vehicle_kind: VehicleKind,
) -> Result<RideDisplayPreferences, StorageError> {
    let mut stored = query_device_row(connection, target)?;
    if stored.is_none() && !target.is_default() {
        stored = query_device_row(connection, &RideDisplayTarget::Default)?;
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
    let show_estimated_range = decode_flag(
        "ride display show_estimated_range",
        row.show_estimated_range,
    )?;
    let use_metric_units = decode_flag("ride display use_metric_units", row.use_metric_units)?;
    let alarm_headroom = u16::try_from(row.alarm_headroom_permille)
        .ok()
        .and_then(HeadroomPermille::checked_alarm)
        .ok_or_else(|| StorageError::InvalidStoredValue {
            field: "ride display alarm headroom",
            value: row.alarm_headroom_permille.to_string(),
        })?;

    Ok(RideDisplayPreferences {
        face_style,
        palette,
        tiles,
        show_session_strip,
        show_estimated_range,
        use_metric_units,
        alarm_headroom_permille: alarm_headroom.as_permille(),
    })
}

fn save_for_device(
    connection: &Connection,
    target: &RideDisplayTarget,
    preferences: RideDisplayPreferences,
) -> Result<RideDisplayPreferences, StorageError> {
    let normalized = preferences.normalized();
    let tiles_csv = normalized.encode_tiles_csv();
    let affected_rows = connection.execute(
        "INSERT INTO ride_display_preferences
             (device_identity, face_style, palette, tiles_csv,
              show_session_strip, show_estimated_range, use_metric_units, alarm_headroom_permille)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT(device_identity) DO UPDATE SET
             face_style = excluded.face_style,
             palette = excluded.palette,
             tiles_csv = excluded.tiles_csv,
             show_session_strip = excluded.show_session_strip,
             show_estimated_range = excluded.show_estimated_range,
             use_metric_units = excluded.use_metric_units,
             alarm_headroom_permille = excluded.alarm_headroom_permille",
        rusqlite::params![
            target.as_storage_key(),
            normalized.face_style.storage_key(),
            normalized.palette.storage_key(),
            tiles_csv,
            i64::from(normalized.show_session_strip),
            i64::from(normalized.show_estimated_range),
            i64::from(normalized.use_metric_units),
            i64::from(normalized.alarm_headroom().as_permille()),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_scene_write_rolls_back_display_settings_for_the_same_vehicle() {
        let mut connection = Connection::open_in_memory().unwrap();
        ensure_schema(&mut connection).unwrap();
        let target = RideDisplayTarget::parse("test-wheel").unwrap();
        let initial = RideDisplayPreferences::default_for_vehicle(VehicleKind::Onewheel);
        let scene = HorizonScenePreferences {
            season: HorizonSeason::Autumn,
            sky_time: HorizonSkyTime::Dusk,
        };
        save_display_settings(&mut connection, &target, initial.clone(), Some(scene)).unwrap();
        connection
            .execute_batch(
                "CREATE TRIGGER reject_scene BEFORE UPDATE ON horizon_scene_preferences
             BEGIN SELECT RAISE(ABORT, 'reject scene update'); END;",
            )
            .unwrap();
        let mut changed = initial.clone();
        changed.use_metric_units = !initial.use_metric_units;
        assert!(
            save_display_settings(
                &mut connection,
                &target,
                changed.clone(),
                Some(HorizonScenePreferences::default()),
            )
            .is_err()
        );
        assert_eq!(
            load_for_device(&connection, &target, VehicleKind::Onewheel).unwrap(),
            initial
        );
        assert_eq!(
            save_display_settings(&mut connection, &target, changed.clone(), None).unwrap(),
            changed
        );
        assert_eq!(load_scene_for_device(&connection, &target).unwrap(), scene);
    }

    #[test]
    fn ride_display_target_round_trips_and_validates_headroom_bounds_in_sqlite() {
        let mut connection = Connection::open_in_memory().unwrap();
        ensure_schema(&mut connection).unwrap();

        let default_prefs =
            RideDisplayPreferences::default_for_vehicle(VehicleKind::ElectricUnicycle)
                .with_alarm_headroom(HeadroomPermille::clamped(900));
        let saved_default =
            save_for_device(&connection, &RideDisplayTarget::Default, default_prefs).unwrap();
        assert_eq!(saved_default.alarm_headroom(), HeadroomPermille::MAX_ALARM);

        let wheel_target = RideDisplayTarget::parse("  wheel-typed  ").unwrap();
        assert_eq!(
            load_for_device(&connection, &wheel_target, VehicleKind::ElectricUnicycle).unwrap(),
            saved_default
        );

        let custom_prefs = RideDisplayPreferences {
            palette: RidePalette::GraphiteSignal,
            use_metric_units: true,
            ..RideDisplayPreferences::default_for_vehicle(VehicleKind::Onewheel)
        }
        .with_alarm_headroom(HeadroomPermille::clamped(150));
        let saved_wheel =
            save_for_device(&connection, &wheel_target, custom_prefs.clone()).unwrap();
        assert_eq!(saved_wheel, custom_prefs);
        assert_eq!(
            load_for_device(&connection, &wheel_target, VehicleKind::Onewheel).unwrap(),
            saved_wheel
        );

        let scene = HorizonScenePreferences {
            season: HorizonSeason::Autumn,
            sky_time: HorizonSkyTime::Dusk,
        };
        assert_eq!(
            save_scene_for_device(&connection, &wheel_target, scene).unwrap(),
            scene
        );
        assert_eq!(
            load_scene_for_device(&connection, &wheel_target).unwrap(),
            scene
        );

        connection
            .execute_batch(
                "PRAGMA ignore_check_constraints = ON;
                 UPDATE ride_display_preferences SET alarm_headroom_permille = 49 WHERE device_identity = 'wheel-typed';",
            )
            .unwrap();
        assert!(matches!(
            load_for_device(&connection, &wheel_target, VehicleKind::Onewheel),
            Err(StorageError::InvalidStoredValue {
                field: "ride display alarm headroom",
                value,
            }) if value == "49"
        ));
    }
}
