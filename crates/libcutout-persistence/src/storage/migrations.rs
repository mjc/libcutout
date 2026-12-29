use super::{MapPointId, SpatialRowId, StorageError};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};

pub(crate) const CURRENT_SCHEMA_VERSION: i64 = 72;
const ARCHIVE_REPAIR_SCHEMA_VERSION: i64 = 61;
const APPLICATION_ID: i64 = 0x4355_544f;

fn schema_pragmas(version: i64) -> String {
    format!("PRAGMA application_id = {APPLICATION_ID}; PRAGMA user_version = {version};")
}

pub(super) fn migrate(connection: &mut Connection) -> Result<(), StorageError> {
    let version: i64 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if version > CURRENT_SCHEMA_VERSION {
        return Err(StorageError::UnsupportedSchemaVersion(version));
    }
    let application_id: i64 =
        connection.pragma_query_value(None, "application_id", |row| row.get(0))?;
    if application_id != APPLICATION_ID && (application_id != 0 || version >= 45) {
        return Err(StorageError::InvalidDatabaseIdentity);
    }
    match version {
        0 => initialize_current_schema(connection)?,
        1 => migrate_v1_to_current(connection)?,
        2 => migrate_v2_to_current(connection)?,
        3 => migrate_v3_to_current(connection)?,
        4 => migrate_v4_to_current(connection)?,
        5 => migrate_v5_to_current(connection)?,
        6 => migrate_v6_to_current(connection)?,
        7 => migrate_v7_to_current(connection)?,
        8 => migrate_v8_to_current(connection)?,
        9 => migrate_v9_to_current(connection)?,
        10 => migrate_v10_to_current(connection)?,
        11 => migrate_v11_to_current(connection)?,
        12 => migrate_v12_to_current(connection)?,
        13 => migrate_v13_to_current(connection)?,
        14 => migrate_v14_to_current(connection)?,
        15 => migrate_v15_to_current(connection)?,
        16 => migrate_v16_to_current(connection)?,
        17 => migrate_v17_to_current(connection)?,
        18 => migrate_v18_to_current(connection)?,
        19 => migrate_v19_to_current(connection)?,
        20 => migrate_v20_to_current(connection)?,
        21 => migrate_v21_to_current(connection)?,
        22 => migrate_v22_to_current(connection)?,
        23 => migrate_v23_to_current(connection)?,
        24 => migrate_v24_to_current(connection)?,
        25 => migrate_v25_to_current(connection)?,
        26 => migrate_v26_to_current(connection)?,
        27 => migrate_v27_to_current(connection)?,
        28 => migrate_v28_to_current(connection)?,
        29 => migrate_v29_to_current(connection)?,
        30 => migrate_v30_to_current(connection)?,
        31 => migrate_v31_to_current(connection)?,
        32 => migrate_v32_to_current(connection)?,
        33 => migrate_v33_to_current(connection)?,
        34 => migrate_v34_to_current(connection)?,
        35 => migrate_v35_to_current(connection)?,
        36 => migrate_v36_to_current(connection)?,
        37 => migrate_v37_to_current(connection)?,
        38 => migrate_v38_to_current(connection)?,
        39 => migrate_v39_to_current(connection)?,
        40 => migrate_v40_to_current(connection)?,
        41 => migrate_v41_to_v42(connection)?,
        42 => migrate_v42_to_current(connection)?,
        43 => migrate_v43_to_v44(connection)?,
        44 => migrate_v44_to_v45(connection)?,
        45 => migrate_v45_to_v46(connection)?,
        46 => migrate_v46_to_v47(connection)?,
        47 => migrate_v47_to_v48(connection)?,
        48 => migrate_v48_to_v49(connection)?,
        49 => migrate_v49_to_v50(connection)?,
        50 => migrate_v50_to_v51(connection)?,
        51 => migrate_v51_to_v52(connection)?,
        52 => migrate_v52_to_v53(connection)?,
        53 => migrate_v53_to_v54(connection)?,
        54 => migrate_v54_to_v55(connection)?,
        55 => migrate_v55_to_v56(connection)?,
        56 => migrate_v56_to_current(connection)?,
        57 => migrate_v57_to_current(connection)?,
        58 => migrate_v58_to_current(connection)?,
        59 => migrate_v59_to_current(connection)?,
        60 => migrate_v60_to_current(connection)?,
        61 => migrate_v61_to_current(connection)?,
        62 => migrate_v62_to_current(connection)?,
        63 => migrate_v63_to_current(connection)?,
        64 => {
            raise_capture_byte_ceiling(connection)?;
            migrate_v65_to_current(connection)?;
        }
        65 => migrate_v65_to_current(connection)?,
        66 => migrate_v66_to_current(connection)?,
        67 => migrate_v67_to_current(connection)?,
        68 => migrate_v68_to_current(connection)?,
        69 => migrate_v69_to_current(connection)?,
        70 => migrate_v70_to_current(connection)?,
        71 => migrate_v71_to_current(connection)?,
        CURRENT_SCHEMA_VERSION => {}
        _ => return Err(StorageError::InvalidDatabaseIdentity),
    }
    migrate_remaining_versions(connection)?;
    if version < CURRENT_SCHEMA_VERSION {
        backfill_capture_submission_source_aliases(connection)?;
    }
    raise_capture_byte_ceiling(connection)?;
    ensure_auxiliary_schemas(connection)?;
    Ok(())
}

fn ensure_auxiliary_schemas(connection: &mut Connection) -> Result<(), StorageError> {
    super::phone_control::ensure_evidence_schema(connection)?;
    super::ride_display::ensure_schema(connection)?;
    super::garage::ensure_schema(connection)?;
    super::ride_photos::ensure_schema(connection)?;
    super::ride_measurements::ensure_schema(connection)?;
    super::battery_estimator::ensure_schema(connection)?;
    super::ensure_app_preferences_schema(connection)?;
    super::ensure_lighting_accessory_store_schema(connection)?;
    super::ensure_voltage_sag_tombstones_schema(connection)?;
    Ok(())
}

fn migrate_remaining_versions(connection: &mut Connection) -> Result<(), StorageError> {
    if connection.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))?
        < CURRENT_SCHEMA_VERSION
    {
        let version =
            connection.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))?;
        if version == 39 {
            migrate_v39_to_current(connection)?;
        }
        if connection.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))? == 40 {
            migrate_v40_to_current(connection)?;
        }
        if connection.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))? == 41 {
            migrate_v41_to_v42(connection)?;
        }
        if connection.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))? == 42 {
            migrate_v42_to_current(connection)?;
        }
        if connection.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))? == 43 {
            migrate_v43_to_v44(connection)?;
        }
        if connection.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))? == 44 {
            migrate_v44_to_v45(connection)?;
        }
        if connection.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))? == 45 {
            migrate_v45_to_v46(connection)?;
        }
        if connection.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))? == 46 {
            migrate_v46_to_v47(connection)?;
        }
        if connection.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))? == 47 {
            migrate_v47_to_v48(connection)?;
        }
        if connection.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))? == 48 {
            migrate_v48_to_v49(connection)?;
        }
        if connection.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))? == 49 {
            migrate_v49_to_v50(connection)?;
        }
        if connection.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))? == 50 {
            migrate_v50_to_v51(connection)?;
        }
        if connection.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))? == 51 {
            migrate_v51_to_v52(connection)?;
        }
        if connection.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))? == 52 {
            migrate_v52_to_v53(connection)?;
        }
        if connection.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))? == 53 {
            migrate_v53_to_v54(connection)?;
        }
        if connection.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))? == 54 {
            migrate_v54_to_v55(connection)?;
        }
        if connection.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))? == 55 {
            migrate_v55_to_v56(connection)?;
        }
        if connection.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))? == 56 {
            migrate_v56_to_current(connection)?;
        }
        if connection.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))? == 57 {
            migrate_v57_to_current(connection)?;
        }
        if connection.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))? == 58 {
            migrate_v58_to_current(connection)?;
        }
        if connection.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))? == 61 {
            migrate_v61_to_current(connection)?;
        }
        if connection.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))? == 62 {
            migrate_v62_to_current(connection)?;
        }
    }
    Ok(())
}

fn initialize_current_schema(connection: &Connection) -> Result<(), StorageError> {
    let user_table_count: u64 = connection.query_row(
        "SELECT COUNT(*) FROM sqlite_schema
         WHERE type = 'table' AND name NOT LIKE 'sqlite_%'",
        [],
        |row| row.get(0),
    )?;
    if user_table_count != 0 {
        return Err(StorageError::InvalidDatabaseIdentity);
    }
    connection.execute_batch("BEGIN IMMEDIATE;")?;
    if let Err(error) = create_current_schema(connection)
        .and_then(|()| {
            connection
                .execute_batch(super::live_capture::SCHEMA)
                .map_err(Into::into)
        })
        .and_then(|()| {
            connection
                .execute_batch(super::live_capture::LOCATION_SCHEMA)
                .map_err(Into::into)
        })
        .and_then(|()| {
            connection
                .execute_batch(super::live_capture::BLE_SCHEMA)
                .map_err(Into::into)
        })
        .and_then(|()| {
            connection
                .execute_batch(super::live_capture::BLE_RAW_TELEMETRY_SCHEMA)
                .map_err(Into::into)
        })
        .and_then(|()| {
            connection
                .execute_batch(super::live_capture::BLE_SEMANTIC_TELEMETRY_SCHEMA)
                .map_err(Into::into)
        })
        .and_then(|()| {
            connection
                .execute_batch(RIDE_RECORDING_PREFERENCES_SCHEMA)
                .map_err(Into::into)
        })
        .and_then(|()| ensure_capture_payload_encoding(connection))
        .and_then(|()| super::ride_inactivity::verify_schema(connection))
        .and_then(|()| super::ride_measurements::ensure_schema(connection))
        .and_then(|()| create_compact_bms_schema(connection))
    {
        let _ = connection.execute_batch("ROLLBACK;");
        return Err(error);
    }
    connection.execute_batch(&format!(
        "{} COMMIT;",
        schema_pragmas(CURRENT_SCHEMA_VERSION)
    ))?;
    Ok(())
}

fn migrate_v1_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    verify_legacy_schema(connection)?;
    connection.execute_batch(
        "BEGIN IMMEDIATE;
         CREATE TABLE selected_device (
             id INTEGER PRIMARY KEY CHECK (id = 1),
             platform_identifier TEXT NOT NULL,
             updated_at_ms INTEGER NOT NULL
         );
         CREATE TABLE voltage_sag_models (
             device_identity TEXT PRIMARY KEY NOT NULL,
             schema_version INTEGER NOT NULL,
             effective_resistance_milliohms INTEGER NOT NULL,
             observations INTEGER NOT NULL,
             hardware_verified INTEGER NOT NULL CHECK (hardware_verified IN (0, 1)),
             last_learned_wall_clock_ms INTEGER NOT NULL
         );
         CREATE TABLE ride_session_marker (
             id INTEGER PRIMARY KEY CHECK (id = 1),
             marker BLOB NOT NULL
         );
         PRAGMA user_version = 2;
         COMMIT;",
    )?;
    migrate(connection)
}

fn migrate_v2_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    verify_legacy_schema(connection)?;
    connection.execute_batch(
        "BEGIN IMMEDIATE;
         CREATE TABLE pevcap_imports (
             artifact_digest TEXT PRIMARY KEY NOT NULL,
             artifact_path TEXT NOT NULL,
             ride_id TEXT NOT NULL REFERENCES rides(id),
             record_count INTEGER NOT NULL,
             location_count INTEGER NOT NULL,
             imported_at_ms INTEGER NOT NULL
         );
         PRAGMA user_version = 3;
         COMMIT;",
    )?;
    migrate(connection)
}

#[allow(
    clippy::too_many_lines,
    reason = "the declarative schema stays in one transaction"
)]
pub(crate) fn create_current_schema(connection: &Connection) -> Result<(), StorageError> {
    super::phone_control::create_schema(connection)?;
    super::ride_display::upgrade_schema_in_transaction(connection)?;
    super::garage::ensure_schema(connection)?;
    super::ride_measurements::ensure_schema(connection)?;
    super::battery_estimator::ensure_schema(connection)?;
    connection.execute_batch(super::device_vehicle::SCHEMA)?;
    connection.execute_batch(super::device_drivetrain::SCHEMA)?;
    connection.execute_batch(RIDE_RECORDING_PREFERENCES_SCHEMA)?;
    connection.execute_batch(DIAGNOSTIC_RECORDING_PREFERENCES_SCHEMA)?;
    connection.execute_batch(
        "
        CREATE TABLE rides (
            id TEXT PRIMARY KEY NOT NULL,
            source TEXT NOT NULL CHECK (source IN ('live', 'pevcap_import')),
            state TEXT NOT NULL CHECK (state IN ('draft', 'active', 'paused', 'stopped', 'interrupted', 'discarded', 'saved', 'imported')),
            created_at_ms INTEGER NOT NULL CHECK (created_at_ms >= 0),
            monotonic_created_at_ms INTEGER CHECK (monotonic_created_at_ms IS NULL OR monotonic_created_at_ms >= 0),
            monotonic_last_event_ms INTEGER CHECK (monotonic_last_event_ms IS NULL OR monotonic_last_event_ms >= 0),
            paused_at_ms INTEGER CHECK (paused_at_ms IS NULL OR paused_at_ms >= 0),
            paused_duration_ms INTEGER NOT NULL DEFAULT 0 CHECK (paused_duration_ms >= 0),
            completed_duration_ms INTEGER NOT NULL DEFAULT 0 CHECK (completed_duration_ms >= 0),
            updated_at_ms INTEGER NOT NULL CHECK (updated_at_ms >= created_at_ms),
            point_count INTEGER NOT NULL CHECK (point_count >= 0),
            distance_mm INTEGER NOT NULL CHECK (distance_mm >= 0),
            candidate_vehicle TEXT CHECK (candidate_vehicle IS NULL OR length(candidate_vehicle) BETWEEN 1 AND 512),
            associated_vehicle TEXT CHECK (associated_vehicle IS NULL OR length(associated_vehicle) BETWEEN 1 AND 512),
            associated_at_ms INTEGER CHECK (associated_at_ms IS NULL OR associated_at_ms >= 0),
            last_telemetry_at_ms INTEGER CHECK (last_telemetry_at_ms IS NULL OR last_telemetry_at_ms >= 0),
            last_location_observed_monotonic_ms INTEGER,
            last_location_observed_wall_clock_ms INTEGER,
            motion_parked INTEGER CHECK (motion_parked IS NULL OR motion_parked IN (0, 1)),
            motion_observed_monotonic_ms INTEGER CHECK (motion_observed_monotonic_ms IS NULL OR motion_observed_monotonic_ms >= 0),
            last_stationary_motion_monotonic_ms INTEGER CHECK (last_stationary_motion_monotonic_ms IS NULL OR last_stationary_motion_monotonic_ms >= 0),
            last_recorded_point_duration_ms INTEGER CHECK (last_recorded_point_duration_ms IS NULL OR last_recorded_point_duration_ms >= 0),
            stationary_latitude_e7 INTEGER CHECK (stationary_latitude_e7 IS NULL OR stationary_latitude_e7 BETWEEN -900000000 AND 900000000),
            stationary_longitude_e7 INTEGER CHECK (stationary_longitude_e7 IS NULL OR stationary_longitude_e7 BETWEEN -1800000000 AND 1800000000),
            stationary_horizontal_accuracy_mm INTEGER CHECK (stationary_horizontal_accuracy_mm IS NULL OR stationary_horizontal_accuracy_mm >= 0),
            moving_time_revision INTEGER NOT NULL DEFAULT 0 CHECK (moving_time_revision >= 0),
            moving_time_ms INTEGER NOT NULL DEFAULT 0 CHECK (moving_time_ms >= 0),
            moving_time_observed_ms INTEGER NOT NULL DEFAULT 0 CHECK (moving_time_observed_ms >= 0),
            moving_time_unknown_ms INTEGER NOT NULL DEFAULT 0 CHECK (moving_time_unknown_ms >= 0),
            moving_time_cursor_ms INTEGER CHECK (moving_time_cursor_ms IS NULL OR moving_time_cursor_ms >= 0),
            moving_time_phone_speed_mm_s INTEGER,
            moving_time_phone_source_ms INTEGER CHECK (moving_time_phone_source_ms IS NULL OR moving_time_phone_source_ms >= 0),
            moving_time_vehicle_speed_mm_s INTEGER,
            moving_time_vehicle_source_ms INTEGER CHECK (moving_time_vehicle_source_ms IS NULL OR moving_time_vehicle_source_ms >= 0),
            moving_time_phone_watermark_ms INTEGER CHECK (moving_time_phone_watermark_ms IS NULL OR moving_time_phone_watermark_ms >= 0),
            moving_time_vehicle_watermark_ms INTEGER CHECK (moving_time_vehicle_watermark_ms IS NULL OR moving_time_vehicle_watermark_ms >= 0),
            moving_time_incomplete_history INTEGER NOT NULL DEFAULT 0 CHECK (moving_time_incomplete_history IN (0, 1)),
            moving_time_availability TEXT NOT NULL DEFAULT 'unavailable'
                CHECK (moving_time_availability IN ('unavailable', 'partial', 'complete')),
            last_recorded_point_moving_time_ms INTEGER NOT NULL DEFAULT 0 CHECK (last_recorded_point_moving_time_ms >= 0),
            last_recorded_point_moving_observed_ms INTEGER NOT NULL DEFAULT 0 CHECK (last_recorded_point_moving_observed_ms >= 0),
            last_recorded_point_moving_unknown_ms INTEGER NOT NULL DEFAULT 0 CHECK (last_recorded_point_moving_unknown_ms >= 0),
            last_recorded_point_moving_availability TEXT NOT NULL DEFAULT 'unavailable'
                CHECK (last_recorded_point_moving_availability IN ('unavailable', 'partial', 'complete'))
            ,elapsed_time_ms INTEGER CHECK (elapsed_time_ms IS NULL OR elapsed_time_ms >= 0)
            ,elapsed_time_anchor_ms INTEGER CHECK (elapsed_time_anchor_ms IS NULL OR elapsed_time_anchor_ms >= 0)
            ,elapsed_time_running INTEGER NOT NULL DEFAULT 0 CHECK (elapsed_time_running IN (0, 1))
            ,elapsed_time_partial INTEGER NOT NULL DEFAULT 0 CHECK (elapsed_time_partial IN (0, 1))
            ,last_recorded_point_elapsed_time_ms INTEGER CHECK (last_recorded_point_elapsed_time_ms IS NULL OR last_recorded_point_elapsed_time_ms >= 0)
            ,last_recorded_point_elapsed_partial INTEGER NOT NULL DEFAULT 0 CHECK (last_recorded_point_elapsed_partial IN (0, 1))
        );
        CREATE INDEX rides_history_order ON rides(created_at_ms DESC, id DESC);
        CREATE TABLE ride_segments (
            ride_id TEXT NOT NULL REFERENCES rides(id) ON DELETE CASCADE,
            segment_id INTEGER NOT NULL CHECK (segment_id >= 0),
            point_count INTEGER NOT NULL DEFAULT 0 CHECK (point_count >= 0),
            sequence INTEGER NOT NULL CHECK (sequence >= 0),
            start_reason TEXT NOT NULL CHECK (start_reason IN ('initial', 'resume', 'background_gap', 'import_boundary', 'stationary')),
            source TEXT NOT NULL CHECK (source IN ('live', 'pevcap_import')),
            started_monotonic_ms INTEGER NOT NULL CHECK (started_monotonic_ms >= 0),
            ended_monotonic_ms INTEGER CHECK (ended_monotonic_ms IS NULL OR ended_monotonic_ms >= started_monotonic_ms),
            started_wall_clock_ms INTEGER NOT NULL CHECK (started_wall_clock_ms >= 0),
            ended_wall_clock_ms INTEGER CHECK (ended_wall_clock_ms IS NULL OR ended_wall_clock_ms >= started_wall_clock_ms),
            PRIMARY KEY (ride_id, segment_id),
            UNIQUE (ride_id, sequence)
        );
        CREATE TABLE ride_points (
            ride_id TEXT NOT NULL REFERENCES rides(id) ON DELETE CASCADE,
            sequence INTEGER NOT NULL CHECK (sequence >= 0),
            segment_id INTEGER NOT NULL CHECK (segment_id >= 0),
            telemetry_state INTEGER NOT NULL DEFAULT 0 CHECK (telemetry_state BETWEEN 0 AND 3),
            monotonic_ms INTEGER NOT NULL CHECK (monotonic_ms >= 0),
            wall_clock_ms INTEGER NOT NULL CHECK (wall_clock_ms >= 0),
            latitude_e7 INTEGER NOT NULL CHECK (latitude_e7 BETWEEN -900000000 AND 900000000),
            longitude_e7 INTEGER NOT NULL CHECK (longitude_e7 BETWEEN -1800000000 AND 1800000000),
            horizontal_accuracy_mm INTEGER CHECK (horizontal_accuracy_mm IS NULL OR horizontal_accuracy_mm >= 0),
            source TEXT NOT NULL CHECK (source IN ('live', 'pevcap_import')),
            PRIMARY KEY (ride_id, sequence),
            UNIQUE (ride_id, monotonic_ms, wall_clock_ms, latitude_e7, longitude_e7),
            FOREIGN KEY (ride_id, segment_id) REFERENCES ride_segments(ride_id, segment_id)
        );
        CREATE TABLE ride_music_history (
            ride_id TEXT PRIMARY KEY NOT NULL REFERENCES rides(id) ON DELETE CASCADE,
            policy TEXT NOT NULL CHECK (policy IN ('disabled', 'opaque_item', 'human_readable')),
            state TEXT NOT NULL DEFAULT 'disabled'
                CHECK (state IN ('disabled', 'opaque_item', 'human_readable', 'deleted')),
            deleted INTEGER NOT NULL DEFAULT 0 CHECK (deleted IN (0, 1)),
            last_observed_at_ms INTEGER CHECK (last_observed_at_ms IS NULL OR last_observed_at_ms >= 0)
        );
        CREATE TABLE ride_music_event (
            ride_id TEXT NOT NULL REFERENCES rides(id) ON DELETE CASCADE,
            sequence INTEGER NOT NULL CHECK (sequence >= 0),
            provider TEXT NOT NULL CHECK (provider IN ('apple_music', 'spotify')),
            item_identifier TEXT CHECK (item_identifier IS NULL OR length(CAST(item_identifier AS BLOB)) BETWEEN 1 AND 256),
            title TEXT CONSTRAINT ride_music_event_title_bytes
                CHECK (title IS NULL OR length(CAST(title AS BLOB)) BETWEEN 1 AND 512),
            artist TEXT CHECK (artist IS NULL OR length(CAST(artist AS BLOB)) BETWEEN 1 AND 512),
            kind TEXT NOT NULL CHECK (kind IN ('play', 'pause', 'skip', 'item_changed', 'stopped', 'provider_disconnected')),
            monotonic_at_ms INTEGER NOT NULL CHECK (monotonic_at_ms >= 0),
            wall_clock_at_ms INTEGER NOT NULL CHECK (wall_clock_at_ms >= 0),
            clock_uncertainty_milliseconds INTEGER NOT NULL CHECK (clock_uncertainty_milliseconds >= 0),
            observed_at_ms INTEGER CHECK (observed_at_ms IS NULL OR observed_at_ms BETWEEN 0 AND monotonic_at_ms),
            PRIMARY KEY (ride_id, sequence)
        );
        CREATE TABLE bms_voltage_samples (
            device_identity TEXT NOT NULL CHECK (length(device_identity) BETWEEN 1 AND 512),
            session_identifier TEXT NOT NULL CHECK (length(session_identifier) BETWEEN 1 AND 512),
            event_sequence INTEGER NOT NULL CHECK (event_sequence >= 0),
            monotonic_ms INTEGER NOT NULL CHECK (monotonic_ms >= 0),
            wall_clock_ms INTEGER NOT NULL CHECK (wall_clock_ms >= 0),
            observation_index INTEGER NOT NULL CHECK (observation_index BETWEEN 0 AND 65535),
            pack_index INTEGER CHECK (pack_index IS NULL OR pack_index BETWEEN 0 AND 65535),
            pack_observation_index INTEGER
                CHECK (pack_observation_index IS NULL OR pack_observation_index BETWEEN 0 AND 65535),
            millivolts INTEGER NOT NULL,
            PRIMARY KEY (device_identity, session_identifier, event_sequence, observation_index)
        );
        CREATE INDEX bms_voltage_samples_history
            ON bms_voltage_samples(device_identity, observation_index, wall_clock_ms DESC);
        CREATE TABLE selected_device (
            singleton_key BLOB PRIMARY KEY NOT NULL CHECK (length(singleton_key) = 16),
            platform_identifier TEXT NOT NULL CHECK (length(platform_identifier) BETWEEN 1 AND 512),
            updated_at_ms INTEGER NOT NULL CHECK (updated_at_ms >= 0)
        );
        CREATE TABLE devices (
            platform_identifier TEXT PRIMARY KEY NOT NULL CHECK (length(platform_identifier) BETWEEN 1 AND 512),
            display_name TEXT NOT NULL CHECK (length(display_name) BETWEEN 1 AND 512),
            updated_at_ms INTEGER NOT NULL CHECK (updated_at_ms >= 0)
        );
        CREATE TABLE last_connected_device (
            singleton_key BLOB PRIMARY KEY NOT NULL CHECK (length(singleton_key) = 16),
            platform_identifier TEXT NOT NULL CHECK (length(platform_identifier) BETWEEN 1 AND 512),
            updated_at_ms INTEGER NOT NULL CHECK (updated_at_ms >= 0)
        );
        CREATE TABLE phone_alarm_preferences (
            device_identity TEXT PRIMARY KEY NOT NULL CHECK (length(device_identity) BETWEEN 1 AND 512),
            enabled INTEGER NOT NULL CHECK (enabled IN (0, 1)),
            pwm_duty_percent INTEGER NOT NULL CHECK (pwm_duty_percent BETWEEN 1 AND 100)
        );
        CREATE TABLE voltage_sag_models (
            device_identity TEXT PRIMARY KEY NOT NULL CHECK (length(device_identity) BETWEEN 1 AND 512),
            schema_version INTEGER NOT NULL CHECK (schema_version = 1),
            effective_resistance_milliohms INTEGER NOT NULL CHECK (effective_resistance_milliohms <= 10000),
            observations INTEGER NOT NULL CHECK (observations <= 65535),
            hardware_verified INTEGER NOT NULL CHECK (hardware_verified IN (0, 1)),
            last_learned_wall_clock_ms INTEGER NOT NULL CHECK (last_learned_wall_clock_ms >= 0)
        );
        CREATE TABLE ride_session_marker (
            singleton_key BLOB PRIMARY KEY NOT NULL CHECK (length(singleton_key) = 16),
            marker BLOB NOT NULL CHECK (length(marker) BETWEEN 1 AND 4096)
        );
        CREATE TABLE pevcap_imports (
            artifact_digest TEXT PRIMARY KEY NOT NULL CHECK (length(artifact_digest) = 64),
            artifact_path TEXT CHECK (artifact_path IS NULL OR length(artifact_path) BETWEEN 1 AND 4096),
            ride_id TEXT REFERENCES rides(id),
            outcome TEXT NOT NULL CHECK (outcome IN ('ride_and_capture', 'capture_only')),
            artifact_size INTEGER NOT NULL CHECK (artifact_size >= 0),
            record_count INTEGER NOT NULL CHECK (record_count >= 0),
            location_count INTEGER NOT NULL CHECK (location_count >= 0),
            imported_at_ms INTEGER NOT NULL CHECK (imported_at_ms >= 0)
        );
        CREATE TABLE pevcap_import_work (
            artifact_digest TEXT PRIMARY KEY NOT NULL CHECK (length(artifact_digest) = 64),
            artifact_path TEXT NOT NULL CHECK (length(artifact_path) BETWEEN 1 AND 4096),
            ride_id TEXT REFERENCES rides(id) ON DELETE CASCADE
        );
        CREATE TABLE storage_normalization_progress (
            singleton INTEGER PRIMARY KEY NOT NULL CHECK (singleton = 1),
            semantic_capture_id TEXT,
            semantic_sequence INTEGER CHECK (semantic_sequence IS NULL OR semantic_sequence >= 0),
            semantic_complete INTEGER NOT NULL DEFAULT 0 CHECK (semantic_complete IN (0, 1)),
            artifact_digest TEXT,
            artifact_complete INTEGER NOT NULL DEFAULT 0 CHECK (artifact_complete IN (0, 1)),
            compaction_pending INTEGER NOT NULL DEFAULT 0 CHECK (compaction_pending IN (0, 1)),
            compaction_complete INTEGER NOT NULL DEFAULT 0 CHECK (compaction_complete IN (0, 1)),
            CHECK ((semantic_capture_id IS NULL) = (semantic_sequence IS NULL))
        );
        INSERT INTO storage_normalization_progress (singleton) VALUES (1);
        CREATE TABLE trails (
            id TEXT PRIMARY KEY NOT NULL,
            name TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 512)
        );
        CREATE TABLE trail_segments (
            trail_id TEXT NOT NULL REFERENCES trails(id) ON DELETE CASCADE,
            sequence INTEGER NOT NULL CHECK (sequence >= 0),
            start_lat_e7 INTEGER NOT NULL CHECK (start_lat_e7 BETWEEN -900000000 AND 900000000),
            start_lon_e7 INTEGER NOT NULL CHECK (start_lon_e7 BETWEEN -1800000000 AND 1800000000),
            end_lat_e7 INTEGER NOT NULL CHECK (end_lat_e7 BETWEEN -900000000 AND 900000000),
            end_lon_e7 INTEGER NOT NULL CHECK (end_lon_e7 BETWEEN -1800000000 AND 1800000000),
            PRIMARY KEY (trail_id, sequence)
        );
        CREATE TABLE trail_segment_spatial_keys (
            rtree_id INTEGER PRIMARY KEY CHECK (rtree_id BETWEEN 1 AND 2147483647),
            trail_id TEXT NOT NULL,
            sequence INTEGER NOT NULL CHECK (sequence >= 0),
            FOREIGN KEY (trail_id, sequence)
                REFERENCES trail_segments(trail_id, sequence) ON DELETE CASCADE,
            UNIQUE (trail_id, sequence)
        );
        CREATE VIRTUAL TABLE trail_segments_rtree
            USING rtree_i32(id, min_lat_e7, max_lat_e7, min_lon_e7, max_lon_e7);
        CREATE TABLE map_points (
            id BLOB PRIMARY KEY NOT NULL CHECK (length(id) = 16),
            name TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 512),
            latitude_e7 INTEGER NOT NULL CHECK (latitude_e7 BETWEEN -900000000 AND 900000000),
            longitude_e7 INTEGER NOT NULL CHECK (longitude_e7 BETWEEN -1800000000 AND 1800000000)
        );
        CREATE TABLE map_point_spatial_keys (
            rtree_id INTEGER PRIMARY KEY CHECK (rtree_id BETWEEN 1 AND 2147483647),
            point_id BLOB NOT NULL UNIQUE CHECK (length(point_id) = 16),
            FOREIGN KEY (point_id) REFERENCES map_points(id) ON DELETE CASCADE
        );
        CREATE VIRTUAL TABLE map_points_rtree
            USING rtree_i32(id, min_lat_e7, max_lat_e7, min_lon_e7, max_lon_e7);
        ",
    )?;
    connection.execute_batch(super::capture_data::SCHEMA)?;
    connection.execute_batch(super::capture_history::HISTORY_INDEX)?;
    connection.execute_batch(super::recorded_capture::SCHEMA)?;
    connection.execute_batch(super::charging::SCHEMA)?;
    connection.execute_batch(super::capture_submission::SCHEMA)?;
    ensure_charging_sync_schema(connection)?;
    ensure_community_account_columns(connection)?;
    connection.execute_batch(super::ride_inactivity::SCHEMA)?;
    super::ride_photos::ensure_schema(connection)?;
    super::ride_measurements::ensure_schema(connection)?;
    super::battery_estimator::ensure_schema(connection)?;
    super::ensure_app_preferences_schema(connection)?;
    super::ensure_lighting_accessory_store_schema(connection)?;
    super::ensure_voltage_sag_tombstones_schema(connection)?;
    Ok(())
}

fn verify_legacy_schema(connection: &Connection) -> Result<(), StorageError> {
    for table in ["rides", "ride_points"] {
        let exists: bool = connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type = 'table' AND name = ?1)",
            [table],
            |row| row.get(0),
        )?;
        if !exists {
            return Err(StorageError::InvalidDatabaseIdentity);
        }
    }
    Ok(())
}

pub(super) fn table_exists(connection: &Connection, table: &str) -> Result<bool, StorageError> {
    connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type IN ('table', 'view') AND name = ?1)",
            [table],
            |row| row.get(0),
        )
        .map_err(StorageError::from)
}

fn copy_legacy_spatial_rows(transaction: &rusqlite::Transaction<'_>) -> Result<(), StorageError> {
    let segments = {
        let mut statement = transaction.prepare(
            "SELECT id, trail_id, sequence, start_lat_e7, start_lon_e7,
                    end_lat_e7, end_lon_e7
             FROM trail_segments_legacy
             ORDER BY id",
        )?;
        statement
            .query_map([], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, u32>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, i64>(4)?,
                    row.get::<_, i64>(5)?,
                    row.get::<_, i64>(6)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?
    };
    for (rtree_id, trail_id, sequence, start_lat_e7, start_lon_e7, end_lat_e7, end_lon_e7) in
        segments
    {
        let rtree_id = SpatialRowId::from_sqlite(rtree_id)?;
        transaction.execute(
            "INSERT INTO trail_segments
                (trail_id, sequence, start_lat_e7, start_lon_e7, end_lat_e7, end_lon_e7)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                trail_id,
                sequence,
                start_lat_e7,
                start_lon_e7,
                end_lat_e7,
                end_lon_e7,
            ],
        )?;
        transaction.execute(
            "INSERT INTO trail_segment_spatial_keys (rtree_id, trail_id, sequence)
             VALUES (?1, ?2, ?3)",
            params![rtree_id.get(), trail_id, sequence],
        )?;
        transaction.execute(
            "INSERT INTO trail_segments_rtree
                (id, min_lat_e7, max_lat_e7, min_lon_e7, max_lon_e7)
             VALUES (?1, min(?2, ?3), max(?2, ?3), min(?4, ?5), max(?4, ?5))",
            params![
                rtree_id.get(),
                start_lat_e7,
                end_lat_e7,
                start_lon_e7,
                end_lon_e7,
            ],
        )?;
    }

    let points = {
        let mut statement = transaction.prepare(
            "SELECT id, name, latitude_e7, longitude_e7
             FROM map_points_legacy
             ORDER BY id",
        )?;
        statement
            .query_map([], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, i64>(3)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?
    };
    for (rtree_id, name, latitude_e7, longitude_e7) in points {
        let rtree_id = SpatialRowId::from_sqlite(rtree_id)?;
        let point_id = MapPointId::new();
        transaction.execute(
            "INSERT INTO map_points (id, name, latitude_e7, longitude_e7)
             VALUES (?1, ?2, ?3, ?4)",
            params![point_id.uuid().as_bytes(), name, latitude_e7, longitude_e7],
        )?;
        transaction.execute(
            "INSERT INTO map_point_spatial_keys (rtree_id, point_id)
             VALUES (?1, ?2)",
            params![rtree_id.get(), point_id.uuid().as_bytes()],
        )?;
        transaction.execute(
            "INSERT INTO map_points_rtree
                (id, min_lat_e7, max_lat_e7, min_lon_e7, max_lon_e7)
             VALUES (?1, ?2, ?2, ?3, ?3)",
            params![rtree_id.get(), latitude_e7, longitude_e7],
        )?;
    }
    Ok(())
}

fn migrate_v3_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    verify_legacy_schema(connection)?;
    let has_spatial = table_exists(connection, "trails")?
        && table_exists(connection, "trail_segments")?
        && table_exists(connection, "map_points")?;
    let transaction = connection.transaction()?;
    if has_spatial {
        transaction.execute_batch(
            "
            DROP TABLE IF EXISTS trail_segments_rtree;
            DROP TABLE IF EXISTS map_points_rtree;
            ALTER TABLE trail_segments RENAME TO trail_segments_legacy;
            ALTER TABLE trails RENAME TO trails_legacy;
            ALTER TABLE map_points RENAME TO map_points_legacy;
            ",
        )?;
    }
    transaction.execute_batch(
        "
        ALTER TABLE pevcap_imports RENAME TO pevcap_imports_legacy;
        ALTER TABLE ride_points RENAME TO ride_points_legacy;
        ALTER TABLE rides RENAME TO rides_legacy;
        ALTER TABLE selected_device RENAME TO selected_device_legacy;
        ALTER TABLE voltage_sag_models RENAME TO voltage_sag_models_legacy;
        ALTER TABLE ride_session_marker RENAME TO ride_session_marker_legacy;
        ",
    )?;
    create_current_schema(&transaction)?;
    if has_spatial {
        transaction.execute_batch("INSERT INTO trails SELECT * FROM trails_legacy;")?;
        copy_legacy_spatial_rows(&transaction)?;
        transaction.execute_batch(
            "DROP TABLE trail_segments_legacy;
             DROP TABLE trails_legacy;
             DROP TABLE map_points_legacy;",
        )?;
    }
    transaction.execute_batch(
        "
        INSERT INTO rides
            (id, source, state, created_at_ms, updated_at_ms, point_count, distance_mm)
        SELECT id, source, state, created_at_ms, updated_at_ms, point_count, distance_mm
        FROM rides_legacy;
        INSERT INTO ride_segments
            (ride_id, segment_id, sequence, start_reason, source,
             started_monotonic_ms, started_wall_clock_ms)
        SELECT id, 0, 0, 'initial', source, 0, created_at_ms
        FROM rides_legacy;
        INSERT INTO ride_points
            (ride_id, sequence, segment_id, telemetry_state, monotonic_ms, wall_clock_ms, latitude_e7,
             longitude_e7, horizontal_accuracy_mm, source)
        SELECT ride_id, sequence, 0, 0, monotonic_ms, wall_clock_ms, latitude_e7,
               longitude_e7, horizontal_accuracy_mm, source
        FROM ride_points_legacy;
        INSERT INTO selected_device (singleton_key, platform_identifier, updated_at_ms)
        SELECT X'00000000000000000000000000000001', platform_identifier, updated_at_ms
        FROM selected_device_legacy
        WHERE id = 1;
        INSERT INTO voltage_sag_models SELECT * FROM voltage_sag_models_legacy;
        INSERT INTO ride_session_marker (singleton_key, marker)
        SELECT X'00000000000000000000000000000002', marker
        FROM ride_session_marker_legacy
        WHERE id = 1;
        INSERT INTO pevcap_imports
            (artifact_digest, artifact_path, ride_id, outcome, artifact_size,
             record_count, location_count, imported_at_ms)
        SELECT artifact_digest, artifact_path, ride_id, 'ride_and_capture', 0,
               record_count, location_count, imported_at_ms
        FROM pevcap_imports_legacy;
        DROP TABLE pevcap_imports_legacy;
        DROP TABLE ride_points_legacy;
        DROP TABLE rides_legacy;
        DROP TABLE selected_device_legacy;
        DROP TABLE voltage_sag_models_legacy;
        DROP TABLE ride_session_marker_legacy;
        ",
    )?;
    transaction.execute_batch(super::live_capture::SCHEMA)?;
    transaction.execute_batch(super::live_capture::LOCATION_SCHEMA)?;
    transaction.execute_batch(super::live_capture::BLE_SCHEMA)?;
    transaction.execute_batch(super::live_capture::BLE_RAW_TELEMETRY_SCHEMA)?;
    transaction.execute_batch(super::live_capture::BLE_SEMANTIC_TELEMETRY_SCHEMA)?;
    super::ride_inactivity::verify_schema(&transaction)?;
    transaction.execute_batch(&schema_pragmas(ARCHIVE_REPAIR_SCHEMA_VERSION))?;
    transaction.commit()?;
    Ok(())
}

fn migrate_v4_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    verify_legacy_schema(connection)?;
    let has_spatial = table_exists(connection, "trails")?
        && table_exists(connection, "trail_segments")?
        && table_exists(connection, "map_points")?;
    let transaction = connection.transaction()?;
    if has_spatial {
        transaction.execute_batch(
            "
            DROP TABLE IF EXISTS trail_segments_rtree;
            DROP TABLE IF EXISTS map_points_rtree;
            CREATE VIRTUAL TABLE trail_segments_rtree
                USING rtree_i32(id, min_lat_e7, max_lat_e7, min_lon_e7, max_lon_e7);
            CREATE VIRTUAL TABLE map_points_rtree
                USING rtree_i32(id, min_lat_e7, max_lat_e7, min_lon_e7, max_lon_e7);
            ",
        )?;
    } else {
        transaction.execute_batch(
            "
            CREATE TABLE trails (
                id TEXT PRIMARY KEY NOT NULL,
                name TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 512)
            );
            CREATE TABLE trail_segments (
                id INTEGER PRIMARY KEY,
                trail_id TEXT NOT NULL REFERENCES trails(id) ON DELETE CASCADE,
                sequence INTEGER NOT NULL CHECK (sequence >= 0),
                start_lat_e7 INTEGER NOT NULL CHECK (start_lat_e7 BETWEEN -900000000 AND 900000000),
                start_lon_e7 INTEGER NOT NULL CHECK (start_lon_e7 BETWEEN -1800000000 AND 1800000000),
                end_lat_e7 INTEGER NOT NULL CHECK (end_lat_e7 BETWEEN -900000000 AND 900000000),
                end_lon_e7 INTEGER NOT NULL CHECK (end_lon_e7 BETWEEN -1800000000 AND 1800000000),
                UNIQUE (trail_id, sequence)
            );
            CREATE VIRTUAL TABLE trail_segments_rtree
                USING rtree_i32(id, min_lat_e7, max_lat_e7, min_lon_e7, max_lon_e7);
            CREATE TABLE map_points (
                id INTEGER PRIMARY KEY,
                name TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 512),
                latitude_e7 INTEGER NOT NULL CHECK (latitude_e7 BETWEEN -900000000 AND 900000000),
                longitude_e7 INTEGER NOT NULL CHECK (longitude_e7 BETWEEN -1800000000 AND 1800000000)
            );
            CREATE VIRTUAL TABLE map_points_rtree
                USING rtree_i32(id, min_lat_e7, max_lat_e7, min_lon_e7, max_lon_e7);
            ",
        )?;
    }
    if has_spatial {
        transaction.execute_batch(
            "
            INSERT INTO trail_segments_rtree
            SELECT id,
                   min(start_lat_e7, end_lat_e7), max(start_lat_e7, end_lat_e7),
                   min(start_lon_e7, end_lon_e7), max(start_lon_e7, end_lon_e7)
            FROM trail_segments;
            INSERT INTO map_points_rtree
            SELECT id, latitude_e7, latitude_e7, longitude_e7, longitude_e7 FROM map_points;
            PRAGMA user_version = 5;
            ",
        )?;
    } else {
        transaction.execute_batch("PRAGMA user_version = 5;")?;
    }
    transaction.commit()?;
    migrate_v5_to_current(connection)
}

fn migrate_v5_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    verify_legacy_schema(connection)?;
    connection.execute_batch(
        "
        BEGIN IMMEDIATE;
        ALTER TABLE ride_points ADD COLUMN segment_id INTEGER NOT NULL DEFAULT 0 CHECK (segment_id >= 0);
        PRAGMA user_version = 6;
        COMMIT;
        ",
    )?;
    migrate_v6_to_current(connection)
}

fn migrate_v6_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    verify_legacy_schema(connection)?;
    connection.execute_batch(
        "
        BEGIN IMMEDIATE;
        ALTER TABLE rides ADD COLUMN candidate_vehicle TEXT
            CHECK (candidate_vehicle IS NULL OR length(candidate_vehicle) BETWEEN 1 AND 512);
        ALTER TABLE rides ADD COLUMN associated_vehicle TEXT
            CHECK (associated_vehicle IS NULL OR length(associated_vehicle) BETWEEN 1 AND 512);
        ALTER TABLE rides ADD COLUMN associated_at_ms INTEGER
            CHECK (associated_at_ms IS NULL OR associated_at_ms >= 0);
        ALTER TABLE rides ADD COLUMN last_telemetry_at_ms INTEGER
            CHECK (last_telemetry_at_ms IS NULL OR last_telemetry_at_ms >= 0);
        PRAGMA user_version = 7;
        COMMIT;
        ",
    )?;
    migrate_v7_to_current(connection)
}

fn migrate_v7_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    verify_legacy_schema(connection)?;
    connection.execute_batch(
        "
        BEGIN IMMEDIATE;
        ALTER TABLE ride_points ADD COLUMN telemetry_state INTEGER NOT NULL DEFAULT 0
            CHECK (telemetry_state BETWEEN 0 AND 3);
        PRAGMA user_version = 8;
        COMMIT;
        ",
    )?;
    migrate_v8_to_current(connection)
}

fn migrate_v8_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    connection.execute_batch(
        "
        BEGIN IMMEDIATE;
        CREATE TABLE devices (
            platform_identifier TEXT PRIMARY KEY NOT NULL CHECK (length(platform_identifier) BETWEEN 1 AND 512),
            display_name TEXT NOT NULL CHECK (length(display_name) BETWEEN 1 AND 512),
            updated_at_ms INTEGER NOT NULL CHECK (updated_at_ms >= 0)
        );
        PRAGMA user_version = 9;
        COMMIT;
        ",
    )?;
    migrate_v9_to_current(connection)
}

fn migrate_v9_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    verify_legacy_schema(connection)?;
    connection.execute_batch(
        "
        BEGIN IMMEDIATE;
        ALTER TABLE rides ADD COLUMN monotonic_created_at_ms INTEGER
            CHECK (monotonic_created_at_ms IS NULL OR monotonic_created_at_ms >= 0);
        PRAGMA user_version = 10;
        COMMIT;
        ",
    )?;
    migrate_v10_to_current(connection)
}

fn migrate_v10_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    verify_legacy_schema(connection)?;
    connection.execute_batch(
        "
        BEGIN IMMEDIATE;
        ALTER TABLE rides ADD COLUMN monotonic_last_event_ms INTEGER
            CHECK (monotonic_last_event_ms IS NULL OR monotonic_last_event_ms >= 0);
        ALTER TABLE rides ADD COLUMN paused_at_ms INTEGER
            CHECK (paused_at_ms IS NULL OR paused_at_ms >= 0);
        ALTER TABLE rides ADD COLUMN paused_duration_ms INTEGER NOT NULL DEFAULT 0
            CHECK (paused_duration_ms >= 0);
        ALTER TABLE rides ADD COLUMN completed_duration_ms INTEGER NOT NULL DEFAULT 0
            CHECK (completed_duration_ms >= 0);
        PRAGMA user_version = 11;
        COMMIT;
        ",
    )?;
    migrate_v11_to_current(connection)
}

fn migrate_v11_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    verify_legacy_schema(connection)?;
    if table_exists(connection, "ride_segments")? {
        connection
            .execute_batch("PRAGMA application_id = 1129665615; PRAGMA user_version = 12;")?;
        return migrate_v12_to_current(connection);
    }
    let transaction = connection.transaction()?;
    transaction.execute_batch(
        "CREATE TABLE ride_segments (
             ride_id TEXT NOT NULL REFERENCES rides(id) ON DELETE CASCADE,
             segment_id INTEGER NOT NULL CHECK (segment_id >= 0),
             sequence INTEGER NOT NULL CHECK (sequence >= 0),
             start_reason TEXT NOT NULL CHECK (start_reason IN ('initial', 'resume', 'background_gap', 'import_boundary')),
             source TEXT NOT NULL CHECK (source IN ('live', 'pevcap_import')),
             started_monotonic_ms INTEGER NOT NULL CHECK (started_monotonic_ms >= 0),
             ended_monotonic_ms INTEGER CHECK (ended_monotonic_ms IS NULL OR ended_monotonic_ms >= started_monotonic_ms),
             started_wall_clock_ms INTEGER NOT NULL CHECK (started_wall_clock_ms >= 0),
             ended_wall_clock_ms INTEGER CHECK (ended_wall_clock_ms IS NULL OR ended_wall_clock_ms >= started_wall_clock_ms),
             PRIMARY KEY (ride_id, segment_id), UNIQUE (ride_id, sequence)
         );
         INSERT INTO ride_segments
             (ride_id, segment_id, sequence, start_reason, source,
              started_monotonic_ms, ended_monotonic_ms, started_wall_clock_ms, ended_wall_clock_ms)
         SELECT ride_id, segment_id, segment_id,
                CASE WHEN segment_id = 0 THEN 'initial' ELSE 'background_gap' END,
                MIN(source), MIN(monotonic_ms), MAX(monotonic_ms), MIN(wall_clock_ms), MAX(wall_clock_ms)
         FROM ride_points GROUP BY ride_id, segment_id;
         ALTER TABLE ride_points RENAME TO ride_points_legacy;
         CREATE TABLE ride_points (
             ride_id TEXT NOT NULL REFERENCES rides(id) ON DELETE CASCADE,
             sequence INTEGER NOT NULL CHECK (sequence >= 0),
             segment_id INTEGER NOT NULL CHECK (segment_id >= 0),
             telemetry_state INTEGER NOT NULL DEFAULT 0 CHECK (telemetry_state BETWEEN 0 AND 3),
             monotonic_ms INTEGER NOT NULL CHECK (monotonic_ms >= 0),
             wall_clock_ms INTEGER NOT NULL CHECK (wall_clock_ms >= 0),
             latitude_e7 INTEGER NOT NULL CHECK (latitude_e7 BETWEEN -900000000 AND 900000000),
             longitude_e7 INTEGER NOT NULL CHECK (longitude_e7 BETWEEN -1800000000 AND 1800000000),
             horizontal_accuracy_mm INTEGER CHECK (horizontal_accuracy_mm IS NULL OR horizontal_accuracy_mm >= 0),
             source TEXT NOT NULL CHECK (source IN ('live', 'pevcap_import')),
             PRIMARY KEY (ride_id, sequence),
             UNIQUE (ride_id, monotonic_ms, wall_clock_ms, latitude_e7, longitude_e7),
             FOREIGN KEY (ride_id, segment_id) REFERENCES ride_segments(ride_id, segment_id)
         );
         INSERT INTO ride_points
             (ride_id, sequence, segment_id, telemetry_state, monotonic_ms, wall_clock_ms,
              latitude_e7, longitude_e7, horizontal_accuracy_mm, source)
         SELECT ride_id, sequence, segment_id, telemetry_state, monotonic_ms, wall_clock_ms,
                latitude_e7, longitude_e7, horizontal_accuracy_mm, source
         FROM ride_points_legacy;
         DROP TABLE ride_points_legacy;
         PRAGMA application_id = 1129665615; PRAGMA user_version = 12;",
    )?;
    transaction.commit()?;
    migrate_v12_to_current(connection)
}

fn migrate_v12_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    let selected_device_has_uuid_key =
        table_has_column(connection, "selected_device", "singleton_key")?;
    let ride_session_marker_has_uuid_key =
        table_has_column(connection, "ride_session_marker", "singleton_key")?;
    if !selected_device_has_uuid_key {
        let transaction = connection.transaction()?;
        transaction.execute_batch(
            "ALTER TABLE selected_device RENAME TO selected_device_legacy;
             CREATE TABLE selected_device (
                 singleton_key BLOB PRIMARY KEY NOT NULL CHECK (length(singleton_key) = 16),
                 platform_identifier TEXT NOT NULL CHECK (length(platform_identifier) BETWEEN 1 AND 512),
                 updated_at_ms INTEGER NOT NULL CHECK (updated_at_ms >= 0)
             );
             INSERT INTO selected_device (singleton_key, platform_identifier, updated_at_ms)
             SELECT X'00000000000000000000000000000001', platform_identifier, updated_at_ms
             FROM selected_device_legacy WHERE id = 1;
             DROP TABLE selected_device_legacy;",
        )?;
        if !ride_session_marker_has_uuid_key {
            transaction.execute_batch(
                "ALTER TABLE ride_session_marker RENAME TO ride_session_marker_legacy;
                 CREATE TABLE ride_session_marker (
                     singleton_key BLOB PRIMARY KEY NOT NULL CHECK (length(singleton_key) = 16),
                     marker BLOB NOT NULL CHECK (length(marker) BETWEEN 1 AND 4096)
                 );
                 INSERT INTO ride_session_marker (singleton_key, marker)
                 SELECT X'00000000000000000000000000000002', marker
                 FROM ride_session_marker_legacy WHERE id = 1;
                 DROP TABLE ride_session_marker_legacy;",
            )?;
        }
        transaction.commit()?;
    } else if !ride_session_marker_has_uuid_key {
        let transaction = connection.transaction()?;
        transaction.execute_batch(
            "ALTER TABLE ride_session_marker RENAME TO ride_session_marker_legacy;
             CREATE TABLE ride_session_marker (
                 singleton_key BLOB PRIMARY KEY NOT NULL CHECK (length(singleton_key) = 16),
                 marker BLOB NOT NULL CHECK (length(marker) BETWEEN 1 AND 4096)
             );
             INSERT INTO ride_session_marker (singleton_key, marker)
             SELECT X'00000000000000000000000000000002', marker
             FROM ride_session_marker_legacy WHERE id = 1;
             DROP TABLE ride_session_marker_legacy;",
        )?;
        transaction.commit()?;
    }
    connection.execute_batch("PRAGMA application_id = 1129665615; PRAGMA user_version = 13;")?;
    migrate_v13_to_current(connection)
}

fn migrate_v13_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    let map_points_are_uuid_backed: bool = connection.query_row(
        "SELECT COALESCE((SELECT type = 'BLOB' FROM pragma_table_info('map_points') WHERE name = 'id'), 0)",
        [], |row| row.get(0),
    )?;
    let trail_segments_are_composite = !table_has_column(connection, "trail_segments", "id")?
        && table_exists(connection, "trail_segment_spatial_keys")?
        && table_exists(connection, "map_point_spatial_keys")?;
    if map_points_are_uuid_backed && trail_segments_are_composite {
        connection
            .execute_batch("PRAGMA application_id = 1129665615; PRAGMA user_version = 14;")?;
        return migrate_v14_to_current(connection);
    }
    let transaction = connection.transaction()?;
    transaction.execute_batch(
        "DROP TABLE IF EXISTS trail_segments_rtree;
         DROP TABLE IF EXISTS map_points_rtree;
         ALTER TABLE trail_segments RENAME TO trail_segments_legacy;
         ALTER TABLE map_points RENAME TO map_points_legacy;
         CREATE TABLE trail_segments (
             trail_id TEXT NOT NULL REFERENCES trails(id) ON DELETE CASCADE,
             sequence INTEGER NOT NULL CHECK (sequence >= 0),
             start_lat_e7 INTEGER NOT NULL CHECK (start_lat_e7 BETWEEN -900000000 AND 900000000),
             start_lon_e7 INTEGER NOT NULL CHECK (start_lon_e7 BETWEEN -1800000000 AND 1800000000),
             end_lat_e7 INTEGER NOT NULL CHECK (end_lat_e7 BETWEEN -900000000 AND 900000000),
             end_lon_e7 INTEGER NOT NULL CHECK (end_lon_e7 BETWEEN -1800000000 AND 1800000000),
             PRIMARY KEY (trail_id, sequence)
         );
         CREATE TABLE trail_segment_spatial_keys (
             rtree_id INTEGER PRIMARY KEY CHECK (rtree_id BETWEEN 1 AND 2147483647),
             trail_id TEXT NOT NULL,
             sequence INTEGER NOT NULL CHECK (sequence >= 0),
             FOREIGN KEY (trail_id, sequence) REFERENCES trail_segments(trail_id, sequence) ON DELETE CASCADE,
             UNIQUE (trail_id, sequence)
         );
         CREATE VIRTUAL TABLE trail_segments_rtree USING rtree_i32(id, min_lat_e7, max_lat_e7, min_lon_e7, max_lon_e7);
         CREATE TABLE map_points (
             id BLOB PRIMARY KEY NOT NULL CHECK (length(id) = 16),
             name TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 512),
             latitude_e7 INTEGER NOT NULL CHECK (latitude_e7 BETWEEN -900000000 AND 900000000),
             longitude_e7 INTEGER NOT NULL CHECK (longitude_e7 BETWEEN -1800000000 AND 1800000000)
         );
         CREATE TABLE map_point_spatial_keys (
             rtree_id INTEGER PRIMARY KEY CHECK (rtree_id BETWEEN 1 AND 2147483647),
             point_id BLOB NOT NULL UNIQUE CHECK (length(point_id) = 16),
             FOREIGN KEY (point_id) REFERENCES map_points(id) ON DELETE CASCADE
         );
         CREATE VIRTUAL TABLE map_points_rtree USING rtree_i32(id, min_lat_e7, max_lat_e7, min_lon_e7, max_lon_e7);",
    )?;
    copy_legacy_spatial_rows(&transaction)?;
    transaction.execute_batch("DROP TABLE trail_segments_legacy; DROP TABLE map_points_legacy; PRAGMA application_id = 1129665615; PRAGMA user_version = 14;")?;
    transaction.commit()?;
    migrate_v14_to_current(connection)
}

fn migrate_v14_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    verify_legacy_schema(connection)?;
    if table_has_column(connection, "ride_segments", "point_count")? {
        connection.execute_batch("PRAGMA user_version = 15;")?;
        return migrate_v15_to_current(connection);
    }
    let transaction = connection.transaction()?;
    transaction.execute_batch(
        "ALTER TABLE ride_segments
             ADD COLUMN point_count INTEGER NOT NULL DEFAULT 0 CHECK (point_count >= 0);
         UPDATE ride_segments
         SET point_count = counts.point_count
         FROM (
             SELECT ride_id, segment_id, COUNT(*) AS point_count
             FROM ride_points
             GROUP BY ride_id, segment_id
         ) AS counts
         WHERE ride_segments.ride_id = counts.ride_id
           AND ride_segments.segment_id = counts.segment_id;
         ",
    )?;
    transaction.execute_batch("PRAGMA user_version = 15;")?;
    transaction.commit()?;
    migrate_v15_to_current(connection)
}

fn migrate_v15_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    verify_legacy_schema(connection)?;
    let transaction = connection.transaction()?;
    transaction.execute_batch(
        "CREATE TABLE IF NOT EXISTS ride_music_history (
             ride_id TEXT PRIMARY KEY NOT NULL REFERENCES rides(id) ON DELETE CASCADE,
             policy TEXT NOT NULL CHECK (policy IN ('disabled', 'opaque_item', 'human_readable'))
         );
         CREATE TABLE IF NOT EXISTS ride_music_event (
             ride_id TEXT NOT NULL REFERENCES rides(id) ON DELETE CASCADE,
             sequence INTEGER NOT NULL CHECK (sequence >= 0),
             provider TEXT NOT NULL CHECK (provider IN ('apple_music', 'spotify')),
             item_identifier TEXT CHECK (item_identifier IS NULL OR length(CAST(item_identifier AS BLOB)) BETWEEN 1 AND 256),
             title TEXT CHECK (title IS NULL OR length(CAST(title AS BLOB)) BETWEEN 1 AND 512),
             artist TEXT CHECK (artist IS NULL OR length(CAST(artist AS BLOB)) BETWEEN 1 AND 512),
             kind TEXT NOT NULL CHECK (kind IN ('play', 'pause', 'skip', 'item_changed', 'stopped', 'provider_disconnected')),
             monotonic_at_ms INTEGER NOT NULL CHECK (monotonic_at_ms >= 0),
             wall_clock_at_ms INTEGER NOT NULL CHECK (wall_clock_at_ms >= 0),
             clock_uncertainty_milliseconds INTEGER NOT NULL CHECK (clock_uncertainty_milliseconds >= 0),
             PRIMARY KEY (ride_id, sequence)
         );
         ",
    )?;
    transaction.execute_batch("PRAGMA user_version = 16;")?;
    transaction.commit()?;
    migrate_v16_to_current(connection)
}

fn migrate_v16_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    verify_legacy_schema(connection)?;
    if !table_exists(connection, "ride_music_event")? {
        return migrate_pre_music_v16_to_current(connection);
    }
    let transaction = connection.transaction()?;
    transaction.execute_batch(
        "ALTER TABLE ride_music_event RENAME TO ride_music_event_v16;
         CREATE TABLE ride_music_event (
             ride_id TEXT NOT NULL REFERENCES rides(id) ON DELETE CASCADE,
             sequence INTEGER NOT NULL CHECK (sequence >= 0),
             provider TEXT NOT NULL CHECK (provider IN ('apple_music', 'spotify')),
             item_identifier TEXT CHECK (item_identifier IS NULL OR length(CAST(item_identifier AS BLOB)) BETWEEN 1 AND 256),
             title TEXT CHECK (title IS NULL OR length(CAST(title AS BLOB)) BETWEEN 1 AND 512),
             artist TEXT CHECK (artist IS NULL OR length(CAST(artist AS BLOB)) BETWEEN 1 AND 512),
             kind TEXT NOT NULL CHECK (kind IN ('play', 'pause', 'skip', 'item_changed', 'stopped', 'provider_disconnected')),
             monotonic_at_ms INTEGER NOT NULL CHECK (monotonic_at_ms >= 0),
             wall_clock_at_ms INTEGER NOT NULL CHECK (wall_clock_at_ms >= 0),
             clock_uncertainty_milliseconds INTEGER NOT NULL CHECK (clock_uncertainty_milliseconds >= 0),
             observed_at_ms INTEGER CHECK (observed_at_ms IS NULL OR observed_at_ms BETWEEN 0 AND monotonic_at_ms),
             PRIMARY KEY (ride_id, sequence)
         );
         INSERT INTO ride_music_event
             (ride_id, sequence, provider, item_identifier, title, artist, kind,
              monotonic_at_ms, wall_clock_at_ms, clock_uncertainty_milliseconds)
         SELECT ride_id, sequence, provider,
                CASE WHEN item_identifier IS NULL
                          OR length(CAST(item_identifier AS BLOB)) BETWEEN 1 AND 256
                     THEN item_identifier END,
                CASE WHEN title IS NULL OR length(CAST(title AS BLOB)) BETWEEN 1 AND 512
                     THEN title END,
                CASE WHEN artist IS NULL OR length(CAST(artist AS BLOB)) BETWEEN 1 AND 512
                     THEN artist END,
                kind,
                monotonic_at_ms, wall_clock_at_ms, clock_uncertainty_milliseconds
           FROM ride_music_event_v16;
         DROP TABLE ride_music_event_v16;",
    )?;
    for (table, column, definition) in [
        (
            "ride_music_history",
            "deleted",
            "INTEGER NOT NULL DEFAULT 0 CHECK (deleted IN (0, 1))",
        ),
        (
            "ride_music_history",
            "last_observed_at_ms",
            "INTEGER CHECK (last_observed_at_ms IS NULL OR last_observed_at_ms >= 0)",
        ),
        (
            "ride_music_history",
            "state",
            "TEXT NOT NULL DEFAULT 'disabled' CHECK (state IN ('disabled', 'opaque_item', 'human_readable', 'deleted'))",
        ),
        (
            "ride_music_event",
            "observed_at_ms",
            "INTEGER CHECK (observed_at_ms IS NULL OR observed_at_ms BETWEEN 0 AND monotonic_at_ms)",
        ),
    ] {
        if !table_has_column(&transaction, table, column)? {
            transaction.execute_batch(&format!(
                "ALTER TABLE {table} ADD COLUMN {column} {definition};"
            ))?;
        }
    }
    transaction.execute_batch(
        "UPDATE ride_music_history
         SET state = CASE
             WHEN deleted = 1 THEN 'deleted'
             WHEN policy = 'opaque_item' THEN 'opaque_item'
             WHEN policy = 'human_readable' THEN 'human_readable'
             ELSE 'disabled'
         END;",
    )?;
    transaction.execute_batch("PRAGMA application_id = 1129665615; PRAGMA user_version = 18;")?;
    transaction.commit()?;
    migrate_v18_to_current(connection)
}

fn migrate_pre_music_v16_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    if table_exists(connection, "ride_music_history")? {
        return Err(StorageError::InvalidDatabaseIdentity);
    }
    let transaction = connection.transaction()?;
    transaction.execute_batch(
        "CREATE TABLE ride_music_history (
             ride_id TEXT PRIMARY KEY NOT NULL REFERENCES rides(id) ON DELETE CASCADE,
             policy TEXT NOT NULL CHECK (policy IN ('disabled', 'opaque_item', 'human_readable')),
             deleted INTEGER NOT NULL DEFAULT 0 CHECK (deleted IN (0, 1)),
             last_observed_at_ms INTEGER CHECK (last_observed_at_ms IS NULL OR last_observed_at_ms >= 0)
         );
         CREATE TABLE ride_music_event (
             ride_id TEXT NOT NULL REFERENCES rides(id) ON DELETE CASCADE,
             sequence INTEGER NOT NULL CHECK (sequence >= 0),
             provider TEXT NOT NULL CHECK (provider IN ('apple_music', 'spotify')),
             item_identifier TEXT CHECK (item_identifier IS NULL OR length(CAST(item_identifier AS BLOB)) BETWEEN 1 AND 256),
             title TEXT CHECK (title IS NULL OR length(CAST(title AS BLOB)) BETWEEN 1 AND 512),
             artist TEXT CHECK (artist IS NULL OR length(CAST(artist AS BLOB)) BETWEEN 1 AND 512),
             kind TEXT NOT NULL CHECK (kind IN ('play', 'pause', 'skip', 'item_changed', 'stopped', 'provider_disconnected')),
             monotonic_at_ms INTEGER NOT NULL CHECK (monotonic_at_ms >= 0),
             wall_clock_at_ms INTEGER NOT NULL CHECK (wall_clock_at_ms >= 0),
             clock_uncertainty_milliseconds INTEGER NOT NULL CHECK (clock_uncertainty_milliseconds >= 0),
             observed_at_ms INTEGER CHECK (observed_at_ms IS NULL OR observed_at_ms BETWEEN 0 AND monotonic_at_ms),
             PRIMARY KEY (ride_id, sequence)
         );
         PRAGMA user_version = 18;",
    )?;
    transaction.commit()?;
    migrate_v18_to_current(connection)
}

fn migrate_v17_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    verify_legacy_schema(connection)?;
    let transaction = connection.transaction()?;
    transaction.execute_batch(
        "ALTER TABLE ride_music_event RENAME TO ride_music_event_v17;
         CREATE TABLE ride_music_event (
             ride_id TEXT NOT NULL REFERENCES rides(id) ON DELETE CASCADE,
             sequence INTEGER NOT NULL CHECK (sequence >= 0),
             provider TEXT NOT NULL CHECK (provider IN ('apple_music', 'spotify')),
             item_identifier TEXT CHECK (item_identifier IS NULL OR length(CAST(item_identifier AS BLOB)) BETWEEN 1 AND 256),
             title TEXT CHECK (title IS NULL OR length(CAST(title AS BLOB)) BETWEEN 1 AND 512),
             artist TEXT CHECK (artist IS NULL OR length(CAST(artist AS BLOB)) BETWEEN 1 AND 512),
             kind TEXT NOT NULL CHECK (kind IN ('play', 'pause', 'skip', 'item_changed', 'stopped', 'provider_disconnected')),
             monotonic_at_ms INTEGER NOT NULL CHECK (monotonic_at_ms >= 0),
             wall_clock_at_ms INTEGER NOT NULL CHECK (wall_clock_at_ms >= 0),
             clock_uncertainty_milliseconds INTEGER NOT NULL CHECK (clock_uncertainty_milliseconds >= 0),
             observed_at_ms INTEGER CHECK (observed_at_ms IS NULL OR observed_at_ms BETWEEN 0 AND monotonic_at_ms),
             PRIMARY KEY (ride_id, sequence)
         );
         INSERT INTO ride_music_event
             (ride_id, sequence, provider, item_identifier, title, artist, kind,
              monotonic_at_ms, wall_clock_at_ms, clock_uncertainty_milliseconds, observed_at_ms)
         SELECT ride_id, sequence, provider, item_identifier, title, artist, kind,
                monotonic_at_ms, wall_clock_at_ms, clock_uncertainty_milliseconds, observed_at_ms
           FROM ride_music_event_v17;
         DROP TABLE ride_music_event_v17;",
    )?;
    transaction.execute_batch("PRAGMA application_id = 1129665615; PRAGMA user_version = 18;")?;
    transaction.commit()?;
    migrate_v18_to_current(connection)
}

fn migrate_v18_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    let captures_exists = table_exists(connection, "pevcap_captures")?;
    let chunks_exists = table_exists(connection, "pevcap_capture_chunks")?;
    if captures_exists != chunks_exists {
        return Err(StorageError::InvalidDatabaseIdentity);
    }
    let transaction = connection.transaction()?;
    if !captures_exists {
        transaction.execute_batch(super::capture_data::SCHEMA)?;
    }
    if table_exists(&transaction, "ride_music_history")?
        && !table_has_column(&transaction, "ride_music_history", "state")?
    {
        transaction.execute_batch(
            "ALTER TABLE ride_music_history
                 ADD COLUMN state TEXT NOT NULL DEFAULT 'disabled'
                 CHECK (state IN ('disabled', 'opaque_item', 'human_readable', 'deleted'));
             UPDATE ride_music_history
             SET state = CASE
                 WHEN deleted = 1 THEN 'deleted'
                 WHEN policy = 'opaque_item' THEN 'opaque_item'
                 WHEN policy = 'human_readable' THEN 'human_readable'
                 ELSE 'disabled'
             END;",
        )?;
    }
    transaction.execute_batch(&format!(
        "PRAGMA application_id = {APPLICATION_ID}; PRAGMA user_version = 20;"
    ))?;
    transaction.commit()?;
    migrate_v20_to_current(connection)
}

fn migrate_v19_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    migrate_v18_to_current(connection)
}

fn migrate_v20_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    if table_exists(connection, "bms_voltage_samples")? {
        if table_has_column(connection, "bms_voltage_samples", "session_identifier")? {
            connection.execute_batch(&format!(
                "PRAGMA application_id = {APPLICATION_ID}; PRAGMA user_version = 22;"
            ))?;
            return migrate_v22_to_current(connection);
        }
        return migrate_v21_to_current(connection);
    }
    let transaction = connection.transaction()?;
    transaction.execute_batch(
        "CREATE TABLE IF NOT EXISTS bms_voltage_samples (
             device_identity TEXT NOT NULL CHECK (length(device_identity) BETWEEN 1 AND 512),
             monotonic_ms INTEGER NOT NULL CHECK (monotonic_ms >= 0),
             wall_clock_ms INTEGER NOT NULL CHECK (wall_clock_ms >= 0),
             observation_index INTEGER NOT NULL CHECK (observation_index BETWEEN 0 AND 65535),
             pack_index INTEGER CHECK (pack_index IS NULL OR pack_index BETWEEN 0 AND 65535),
             pack_observation_index INTEGER
                 CHECK (pack_observation_index IS NULL OR pack_observation_index BETWEEN 0 AND 65535),
             millivolts INTEGER NOT NULL,
             PRIMARY KEY (device_identity, monotonic_ms, wall_clock_ms, observation_index)
         );
         CREATE INDEX IF NOT EXISTS bms_voltage_samples_history
             ON bms_voltage_samples(device_identity, observation_index, wall_clock_ms DESC);",
    )?;
    transaction.execute_batch(&format!(
        "PRAGMA application_id = {APPLICATION_ID}; PRAGMA user_version = 21;"
    ))?;
    transaction.commit()?;
    migrate_v21_to_current(connection)
}

fn migrate_v21_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    let transaction = connection.transaction()?;
    transaction.execute_batch(
        "ALTER TABLE bms_voltage_samples RENAME TO bms_voltage_samples_legacy;
         CREATE TABLE bms_voltage_samples (
             device_identity TEXT NOT NULL CHECK (length(device_identity) BETWEEN 1 AND 512),
             session_identifier TEXT NOT NULL CHECK (length(session_identifier) BETWEEN 1 AND 512),
             event_sequence INTEGER NOT NULL CHECK (event_sequence >= 0),
             monotonic_ms INTEGER NOT NULL CHECK (monotonic_ms >= 0),
             wall_clock_ms INTEGER NOT NULL CHECK (wall_clock_ms >= 0),
             observation_index INTEGER NOT NULL CHECK (observation_index BETWEEN 0 AND 65535),
             pack_index INTEGER CHECK (pack_index IS NULL OR pack_index BETWEEN 0 AND 65535),
             pack_observation_index INTEGER CHECK (pack_observation_index IS NULL OR pack_observation_index BETWEEN 0 AND 65535),
             millivolts INTEGER NOT NULL,
             PRIMARY KEY (device_identity, session_identifier, event_sequence, observation_index)
         );
         INSERT INTO bms_voltage_samples
             (device_identity, session_identifier, event_sequence, monotonic_ms, wall_clock_ms,
              observation_index, pack_index, pack_observation_index, millivolts)
         SELECT device_identity, 'legacy', rowid, monotonic_ms, wall_clock_ms,
                observation_index, pack_index, pack_observation_index, millivolts
         FROM bms_voltage_samples_legacy;
         DROP TABLE bms_voltage_samples_legacy;
         CREATE INDEX bms_voltage_samples_history
             ON bms_voltage_samples(device_identity, observation_index, wall_clock_ms DESC);",
    )?;
    transaction.execute_batch(&format!(
        "PRAGMA application_id = {APPLICATION_ID}; PRAGMA user_version = 22;"
    ))?;
    transaction.commit()?;
    migrate_v22_to_current(connection)
}

fn migrate_v22_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    let transaction = connection.transaction()?;
    transaction.execute_batch(
        "CREATE TABLE IF NOT EXISTS last_connected_device (
             singleton_key BLOB PRIMARY KEY NOT NULL CHECK (length(singleton_key) = 16),
             platform_identifier TEXT NOT NULL CHECK (length(platform_identifier) BETWEEN 1 AND 512),
             updated_at_ms INTEGER NOT NULL CHECK (updated_at_ms >= 0)
         );",
    )?;
    transaction.execute_batch(
        "CREATE TABLE IF NOT EXISTS phone_alarm_preferences (
             device_identity TEXT PRIMARY KEY NOT NULL CHECK (length(device_identity) BETWEEN 1 AND 512),
             enabled INTEGER NOT NULL CHECK (enabled IN (0, 1)),
             pwm_duty_percent INTEGER NOT NULL CHECK (pwm_duty_percent BETWEEN 1 AND 100)
         );",
    )?;
    transaction.execute_batch("PRAGMA user_version = 24;")?;
    transaction.commit()?;
    migrate_v24_to_current(connection)
}

fn migrate_v23_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    let transaction = connection.transaction()?;
    transaction.execute_batch(
        "CREATE TABLE IF NOT EXISTS phone_alarm_preferences (
             device_identity TEXT PRIMARY KEY NOT NULL CHECK (length(device_identity) BETWEEN 1 AND 512),
             enabled INTEGER NOT NULL CHECK (enabled IN (0, 1)),
             pwm_duty_percent INTEGER NOT NULL CHECK (pwm_duty_percent BETWEEN 1 AND 100)
         );",
    )?;
    transaction.execute_batch("PRAGMA user_version = 24;")?;
    transaction.commit()?;
    migrate_v24_to_current(connection)
}

fn migrate_v24_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    let transaction = connection.transaction()?;
    transaction.execute_batch(super::capture_history::HISTORY_INDEX)?;
    transaction.execute_batch("PRAGMA user_version = 25;")?;
    transaction.commit()?;
    migrate_v25_to_current(connection)
}

fn migrate_v25_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    let transaction = connection.transaction()?;
    transaction.execute_batch(super::recorded_capture::SCHEMA)?;
    transaction.execute_batch("PRAGMA user_version = 26;")?;
    transaction.commit()?;
    migrate_v26_to_current(connection)
}

const RIDE_RECORDING_PREFERENCES_SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS ride_recording_preferences (
        id INTEGER PRIMARY KEY CHECK (id = 1),
        autostart_enabled INTEGER NOT NULL CHECK (autostart_enabled IN (0, 1))
    );";

const DIAGNOSTIC_RECORDING_PREFERENCES_SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS diagnostic_recording_preferences (
        id INTEGER PRIMARY KEY CHECK (id = 1),
        automatic_enabled INTEGER NOT NULL CHECK (automatic_enabled IN (0, 1))
    );";

fn migrate_v47_to_v48(connection: &mut Connection) -> Result<(), StorageError> {
    let transaction = connection.transaction()?;
    transaction.execute_batch(DIAGNOSTIC_RECORDING_PREFERENCES_SCHEMA)?;
    transaction.execute_batch(&schema_pragmas(48))?;
    transaction.commit()?;
    Ok(())
}

fn migrate_v48_to_v49(connection: &mut Connection) -> Result<(), StorageError> {
    let transaction = connection.transaction()?;
    transaction.execute_batch(super::capture_submission::SCHEMA)?;
    transaction.execute_batch(&schema_pragmas(49))?;
    transaction.commit()?;
    Ok(())
}

fn migrate_v49_to_v50(connection: &mut Connection) -> Result<(), StorageError> {
    let transaction = connection.transaction()?;
    transaction
        .execute_batch("ALTER TABLE capture_submissions RENAME TO capture_submissions_v49;")?;
    transaction.execute_batch(super::capture_submission::SCHEMA)?;
    transaction.execute_batch("INSERT INTO capture_submissions(source_artifact_id,operation_id,snapshot_digest,status_json) SELECT source_artifact_id,operation_id,snapshot_digest,status_json FROM capture_submissions_v49; DROP TABLE capture_submissions_v49;")?;
    transaction.execute_batch(&schema_pragmas(50))?;
    transaction.commit()?;
    Ok(())
}

fn migrate_v26_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    let transaction = connection.transaction()?;
    transaction.execute_batch(RIDE_RECORDING_PREFERENCES_SCHEMA)?;
    ensure_live_capture_sessions_schema(&transaction)?;
    transaction.execute_batch(&schema_pragmas(28))?;
    transaction.commit()?;
    migrate_v28_to_current(connection)
}

fn migrate_v27_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    let transaction = connection.transaction()?;
    ensure_live_capture_sessions_schema(&transaction)?;
    transaction.execute_batch(RIDE_RECORDING_PREFERENCES_SCHEMA)?;
    transaction.execute_batch(&schema_pragmas(28))?;
    transaction.commit()?;
    migrate_v28_to_current(connection)
}

fn migrate_v28_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    let transaction = connection.transaction()?;
    transaction.execute_batch(super::live_capture::LOCATION_SCHEMA)?;
    transaction.execute_batch(super::live_capture::BLE_SCHEMA)?;
    transaction.execute_batch(super::live_capture::BLE_RAW_TELEMETRY_SCHEMA)?;
    transaction.execute_batch(super::live_capture::BLE_SEMANTIC_TELEMETRY_SCHEMA)?;
    finish_migration(&transaction)?;
    transaction.commit()?;
    Ok(())
}

fn ensure_live_capture_sessions_schema(connection: &Connection) -> Result<(), StorageError> {
    if table_exists(connection, "live_capture_sessions")? {
        if !table_has_column(connection, "live_capture_sessions", "integrity")? {
            connection.execute_batch(
                "ALTER TABLE live_capture_sessions
                     ADD COLUMN integrity TEXT NOT NULL DEFAULT 'unknown'
                         CHECK (integrity IN ('complete', 'incomplete', 'unknown'));",
            )?;
        }
        if !table_has_column(connection, "live_capture_sessions", "dropped_messages")? {
            connection.execute_batch(
                "ALTER TABLE live_capture_sessions
                     ADD COLUMN dropped_messages INTEGER NOT NULL DEFAULT 0
                         CHECK (dropped_messages >= 0);",
            )?;
        }
    }
    connection.execute_batch(super::live_capture::SCHEMA)?;
    Ok(())
}

fn migrate_v29_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    let transaction = connection.transaction()?;
    transaction.execute_batch(
        "ALTER TABLE live_capture_location_observations
             RENAME TO live_capture_location_observations_v29;",
    )?;
    transaction.execute_batch(super::live_capture::LOCATION_SCHEMA)?;
    transaction.execute_batch(
        "INSERT INTO live_capture_location_observations
         (capture_id, sequence, latitude_degrees, longitude_degrees, altitude_meters,
          horizontal_accuracy_meters, vertical_accuracy_meters, speed_meters_per_second,
          speed_accuracy_meters_per_second, course_degrees, course_accuracy_degrees,
          simulated, produced_by_accessory, validation_state, validation_reason, route_admission)
         SELECT capture_id, sequence, latitude_degrees, longitude_degrees, altitude_meters,
                horizontal_accuracy_meters, vertical_accuracy_meters, speed_meters_per_second,
                speed_accuracy_meters_per_second, course_degrees, course_accuracy_degrees,
                simulated, produced_by_accessory, validation_state, validation_reason,
                route_admission
         FROM live_capture_location_observations_v29;
         DROP TABLE live_capture_location_observations_v29;",
    )?;
    transaction.execute_batch(super::live_capture::BLE_SCHEMA)?;
    transaction.execute_batch(super::live_capture::BLE_RAW_TELEMETRY_SCHEMA)?;
    transaction.execute_batch(super::live_capture::BLE_SEMANTIC_TELEMETRY_SCHEMA)?;
    finish_migration(&transaction)?;
    transaction.commit()?;
    Ok(())
}

fn migrate_v30_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    let transaction = connection.transaction()?;
    transaction.execute_batch(
        "ALTER TABLE live_capture_location_observations
             ADD COLUMN raw_source_timestamp_bits BLOB
                 CHECK (raw_source_timestamp_bits IS NULL OR length(raw_source_timestamp_bits) = 8);",
    )?;
    transaction.execute_batch(super::live_capture::BLE_SCHEMA)?;
    transaction.execute_batch(super::live_capture::BLE_RAW_TELEMETRY_SCHEMA)?;
    transaction.execute_batch(super::live_capture::BLE_SEMANTIC_TELEMETRY_SCHEMA)?;
    finish_migration(&transaction)?;
    transaction.commit()?;
    Ok(())
}

fn migrate_v32_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    let transaction = connection.transaction()?;
    transaction.execute_batch(super::live_capture::BLE_RAW_TELEMETRY_SCHEMA)?;
    transaction.execute_batch(super::live_capture::BLE_SEMANTIC_TELEMETRY_SCHEMA)?;
    finish_migration(&transaction)?;
    transaction.commit()?;
    Ok(())
}

fn migrate_v33_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    let transaction = connection.transaction()?;
    transaction.execute_batch(super::live_capture::BLE_SEMANTIC_TELEMETRY_SCHEMA)?;
    finish_migration(&transaction)?;
    transaction.commit()?;
    Ok(())
}

fn migrate_v31_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    let transaction = connection.transaction()?;
    transaction.execute_batch(super::live_capture::BLE_SCHEMA)?;
    transaction.execute_batch(super::live_capture::BLE_RAW_TELEMETRY_SCHEMA)?;
    transaction.execute_batch(super::live_capture::BLE_SEMANTIC_TELEMETRY_SCHEMA)?;
    finish_migration(&transaction)?;
    transaction.commit()?;
    Ok(())
}

fn migrate_v34_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    let transaction = connection.transaction()?;
    finish_migration(&transaction)?;
    transaction.commit()?;
    Ok(())
}

fn migrate_v35_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    let transaction = connection.transaction()?;
    finish_migration(&transaction)?;
    transaction.commit()?;
    Ok(())
}

fn migrate_v36_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    let transaction = connection.transaction()?;
    finish_migration(&transaction)?;
    transaction.commit()?;
    Ok(())
}

fn migrate_v37_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    let transaction = connection.transaction()?;
    finish_migration(&transaction)?;
    transaction.commit()?;
    Ok(())
}

fn ensure_location_observation_clocks(connection: &Connection) -> Result<(), StorageError> {
    if !table_exists(connection, "rides")? {
        return Ok(());
    }
    for column in [
        "last_location_observed_monotonic_ms",
        "last_location_observed_wall_clock_ms",
    ] {
        if !table_has_column(connection, "rides", column)? {
            // Nullable metadata adds no row rewrites or CHECK validation scan.
            connection.execute_batch(&format!("ALTER TABLE rides ADD COLUMN {column} INTEGER;"))?;
        }
    }
    Ok(())
}

const CAPTURE_PAYLOAD_ENCODING_TRIGGERS: &str = "
    CREATE TRIGGER IF NOT EXISTS live_capture_payload_encoding_insert
    BEFORE INSERT ON live_capture_events
    WHEN NEW.payload_encoding NOT IN (0, 1)
        OR (NEW.payload_encoding = 0 AND NEW.payload_original_bytes IS NOT NULL)
        OR (NEW.payload_encoding = 1 AND (
            NEW.payload_original_bytes IS NULL
            OR typeof(NEW.payload_original_bytes) != 'integer'
            OR NEW.payload_original_bytes NOT BETWEEN 1 AND 65536
            OR length(NEW.payload) >= NEW.payload_original_bytes))
    BEGIN
        SELECT RAISE(ABORT, 'invalid live capture payload encoding');
    END;
    CREATE TRIGGER IF NOT EXISTS live_capture_payload_encoding_update
    BEFORE UPDATE OF payload, payload_encoding, payload_original_bytes ON live_capture_events
    WHEN NEW.payload_encoding NOT IN (0, 1)
        OR (NEW.payload_encoding = 0 AND NEW.payload_original_bytes IS NOT NULL)
        OR (NEW.payload_encoding = 1 AND (
            NEW.payload_original_bytes IS NULL
            OR typeof(NEW.payload_original_bytes) != 'integer'
            OR NEW.payload_original_bytes NOT BETWEEN 1 AND 65536
            OR length(NEW.payload) >= NEW.payload_original_bytes))
    BEGIN
        SELECT RAISE(ABORT, 'invalid live capture payload encoding');
    END;
";

fn ensure_capture_payload_encoding(connection: &Connection) -> Result<(), StorageError> {
    if !table_exists(connection, "live_capture_events")? {
        return Ok(());
    }
    // ADD COLUMN with CHECK makes SQLite scan every existing event. Add only
    // metadata here and enforce the shared invariant with write triggers instead.
    // Both ALTERs remain transactional; old payloads stay raw with default zero.
    if !table_has_column(connection, "live_capture_events", "payload_encoding")? {
        connection.execute_batch(
            "ALTER TABLE live_capture_events ADD COLUMN payload_encoding INTEGER NOT NULL DEFAULT 0;",
        )?;
    }
    if !table_has_column(connection, "live_capture_events", "payload_original_bytes")? {
        connection.execute_batch(
            "ALTER TABLE live_capture_events ADD COLUMN payload_original_bytes INTEGER;",
        )?;
    }
    connection.execute_batch(CAPTURE_PAYLOAD_ENCODING_TRIGGERS)?;
    Ok(())
}

fn migrate_v38_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    let transaction = connection.transaction()?;
    finish_migration(&transaction)?;
    transaction.commit()?;
    Ok(())
}

fn migrate_v39_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    // SQLite cannot disable foreign keys within a transaction. Only the small segment
    // parent is rebuilt; route points and capture payload tables are never copied/scanned.
    let foreign_keys: bool =
        connection.pragma_query_value(None, "foreign_keys", |row| row.get(0))?;
    connection.pragma_update(None, "foreign_keys", false)?;
    let result = (|| {
        let transaction = connection.transaction()?;
        for (column, definition) in [
            (
                "motion_parked",
                "INTEGER CHECK (motion_parked IS NULL OR motion_parked IN (0, 1))",
            ),
            (
                "motion_observed_monotonic_ms",
                "INTEGER CHECK (motion_observed_monotonic_ms IS NULL OR motion_observed_monotonic_ms >= 0)",
            ),
            (
                "last_stationary_motion_monotonic_ms",
                "INTEGER CHECK (last_stationary_motion_monotonic_ms IS NULL OR last_stationary_motion_monotonic_ms >= 0)",
            ),
            (
                "stationary_latitude_e7",
                "INTEGER CHECK (stationary_latitude_e7 IS NULL OR stationary_latitude_e7 BETWEEN -900000000 AND 900000000)",
            ),
            (
                "stationary_longitude_e7",
                "INTEGER CHECK (stationary_longitude_e7 IS NULL OR stationary_longitude_e7 BETWEEN -1800000000 AND 1800000000)",
            ),
            (
                "stationary_horizontal_accuracy_mm",
                "INTEGER CHECK (stationary_horizontal_accuracy_mm IS NULL OR stationary_horizontal_accuracy_mm >= 0)",
            ),
        ] {
            if !table_has_column(&transaction, "rides", column)? {
                transaction.execute_batch(&format!(
                    "ALTER TABLE rides ADD COLUMN {column} {definition};"
                ))?;
            }
        }
        transaction.execute_batch(
            "             CREATE TABLE ride_segments_v40 (
                ride_id TEXT NOT NULL REFERENCES rides(id) ON DELETE CASCADE,
                segment_id INTEGER NOT NULL CHECK (segment_id >= 0),
                point_count INTEGER NOT NULL DEFAULT 0 CHECK (point_count >= 0),
                sequence INTEGER NOT NULL CHECK (sequence >= 0),
                start_reason TEXT NOT NULL CHECK (start_reason IN ('initial', 'resume', 'background_gap', 'import_boundary', 'stationary')),
                source TEXT NOT NULL CHECK (source IN ('live', 'pevcap_import')),
                started_monotonic_ms INTEGER NOT NULL CHECK (started_monotonic_ms >= 0),
                ended_monotonic_ms INTEGER CHECK (ended_monotonic_ms IS NULL OR ended_monotonic_ms >= started_monotonic_ms),
                started_wall_clock_ms INTEGER NOT NULL CHECK (started_wall_clock_ms >= 0),
                ended_wall_clock_ms INTEGER CHECK (ended_wall_clock_ms IS NULL OR ended_wall_clock_ms >= started_wall_clock_ms),
                PRIMARY KEY (ride_id, segment_id), UNIQUE (ride_id, sequence));
             INSERT INTO ride_segments_v40 SELECT * FROM ride_segments;
             DROP TABLE ride_segments;
             ALTER TABLE ride_segments_v40 RENAME TO ride_segments;",
        )?;
        transaction.execute_batch(&schema_pragmas(40))?;
        transaction.commit()?;
        Ok(())
    })();
    let restore = connection.pragma_update(None, "foreign_keys", foreign_keys);
    match (result, restore) {
        (Err(error), _) => Err(error),
        (Ok(()), Err(error)) => Err(error.into()),
        (Ok(()), Ok(())) => Ok(()),
    }
}

fn migrate_v40_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    let transaction = connection.transaction()?;
    if !table_has_column(&transaction, "rides", "last_recorded_point_duration_ms")? {
        transaction.execute_batch(
            "ALTER TABLE rides ADD COLUMN last_recorded_point_duration_ms
             INTEGER CHECK (last_recorded_point_duration_ms IS NULL OR last_recorded_point_duration_ms >= 0);",
        )?;
    }
    transaction.execute_batch(&schema_pragmas(41))?;
    transaction.commit()?;
    Ok(())
}

fn migrate_v41_to_v42(connection: &mut Connection) -> Result<(), StorageError> {
    let transaction = connection.transaction()?;
    ensure_moving_time_columns(&transaction)?;
    transaction.execute_batch(&schema_pragmas(42))?;
    transaction.commit()?;
    Ok(())
}

fn migrate_v42_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    let transaction = connection.transaction()?;
    // Earlier charging builds also used version 42, before moving time shipped.
    ensure_moving_time_columns(&transaction)?;
    if !table_exists(&transaction, "charging_spots")? {
        transaction.execute_batch(super::charging::SCHEMA)?;
    }
    transaction.execute_batch(&schema_pragmas(43))?;
    transaction.commit()?;
    Ok(())
}

fn migrate_v43_to_v44(connection: &mut Connection) -> Result<(), StorageError> {
    let transaction = connection.transaction()?;
    ensure_elapsed_time_columns(&transaction)?;
    transaction.execute_batch(&schema_pragmas(44))?;
    transaction.commit()?;
    Ok(())
}

fn ensure_elapsed_time_columns(connection: &Connection) -> Result<(), StorageError> {
    for (column, declaration) in [
        (
            "elapsed_time_ms",
            "INTEGER CHECK (elapsed_time_ms IS NULL OR elapsed_time_ms >= 0)",
        ),
        (
            "elapsed_time_anchor_ms",
            "INTEGER CHECK (elapsed_time_anchor_ms IS NULL OR elapsed_time_anchor_ms >= 0)",
        ),
        (
            "elapsed_time_running",
            "INTEGER NOT NULL DEFAULT 0 CHECK (elapsed_time_running IN (0, 1))",
        ),
        (
            "elapsed_time_partial",
            "INTEGER NOT NULL DEFAULT 0 CHECK (elapsed_time_partial IN (0, 1))",
        ),
        (
            "last_recorded_point_elapsed_time_ms",
            "INTEGER CHECK (last_recorded_point_elapsed_time_ms IS NULL OR last_recorded_point_elapsed_time_ms >= 0)",
        ),
        (
            "last_recorded_point_elapsed_partial",
            "INTEGER NOT NULL DEFAULT 0 CHECK (last_recorded_point_elapsed_partial IN (0, 1))",
        ),
    ] {
        if !table_has_column(connection, "rides", column)? {
            connection.execute_batch(&format!(
                "ALTER TABLE rides ADD COLUMN {column} {declaration};"
            ))?;
        }
    }
    Ok(())
}

fn migrate_v44_to_v45(connection: &mut Connection) -> Result<(), StorageError> {
    let transaction = connection.transaction()?;
    ensure_charging_sync_schema(&transaction)?;
    transaction.execute_batch(&schema_pragmas(45))?;
    transaction.commit()?;
    Ok(())
}

fn migrate_v45_to_v46(connection: &mut Connection) -> Result<(), StorageError> {
    let transaction = connection.transaction()?;
    ensure_community_account_columns(&transaction)?;
    transaction.execute_batch(&schema_pragmas(46))?;
    transaction.commit()?;
    Ok(())
}

fn migrate_v46_to_v47(connection: &mut Connection) -> Result<(), StorageError> {
    let transaction = connection.transaction()?;
    ensure_elapsed_time_columns(&transaction)?;
    ensure_community_account_columns(&transaction)?;
    transaction.execute_batch(&schema_pragmas(47))?;
    transaction.commit()?;
    Ok(())
}

fn ensure_community_account_columns(connection: &Connection) -> Result<(), StorageError> {
    for (name, declaration) in [
        (
            "account_state",
            "TEXT NOT NULL DEFAULT 'active' CHECK(account_state IN ('active','deleting','deleted'))",
        ),
        (
            "account_deleted_at_ms",
            "INTEGER CHECK(account_deleted_at_ms IS NULL OR account_deleted_at_ms>=0)",
        ),
    ] {
        if !table_has_column(connection, "charging_sync_state", name)? {
            connection.execute_batch(&format!(
                "ALTER TABLE charging_sync_state ADD COLUMN {name} {declaration};"
            ))?;
        }
    }
    Ok(())
}

fn ensure_charging_sync_schema(connection: &Connection) -> Result<(), StorageError> {
    if !table_has_column(connection, "charging_outbox", "blocked_kind")? {
        connection.execute_batch(
            "ALTER TABLE charging_outbox ADD COLUMN blocked_kind TEXT
             CHECK(blocked_kind IS NULL OR blocked_kind IN ('conflict','invalid'));",
        )?;
    }
    connection.execute_batch(
        "CREATE TABLE IF NOT EXISTS charging_sync_state (
            singleton INTEGER PRIMARY KEY CHECK(singleton=1),
            cursor INTEGER NOT NULL CHECK(cursor>=0),
            last_refreshed_at_ms INTEGER CHECK(last_refreshed_at_ms IS NULL OR last_refreshed_at_ms>=0)
         );
         CREATE TABLE IF NOT EXISTS charging_sync_conflicts (
            operation_id TEXT PRIMARY KEY NOT NULL REFERENCES charging_outbox(operation_id) ON DELETE CASCADE,
            local_draft TEXT CHECK(local_draft IS NULL OR (json_valid(local_draft) AND length(CAST(local_draft AS BLOB)) <= 65536)),
            remote_entry TEXT CHECK(remote_entry IS NULL OR (json_valid(remote_entry) AND length(CAST(remote_entry AS BLOB)) <= 65536))
         );",
    )?;
    if !table_has_column(connection, "charging_sync_state", "last_refreshed_at_ms")? {
        connection.execute_batch(
            "ALTER TABLE charging_sync_state ADD COLUMN last_refreshed_at_ms
             INTEGER CHECK(last_refreshed_at_ms IS NULL OR last_refreshed_at_ms>=0);",
        )?;
    }
    connection.execute(
        "INSERT OR IGNORE INTO charging_sync_state(singleton,cursor,last_refreshed_at_ms) VALUES (1,0,NULL)",
        [],
    )?;
    Ok(())
}

fn ensure_moving_time_columns(connection: &Connection) -> Result<(), StorageError> {
    for (column, declaration) in [
        (
            "moving_time_revision",
            "INTEGER NOT NULL DEFAULT 0 CHECK (moving_time_revision >= 0)",
        ),
        (
            "moving_time_ms",
            "INTEGER NOT NULL DEFAULT 0 CHECK (moving_time_ms >= 0)",
        ),
        (
            "moving_time_observed_ms",
            "INTEGER NOT NULL DEFAULT 0 CHECK (moving_time_observed_ms >= 0)",
        ),
        (
            "moving_time_unknown_ms",
            "INTEGER NOT NULL DEFAULT 0 CHECK (moving_time_unknown_ms >= 0)",
        ),
        (
            "moving_time_cursor_ms",
            "INTEGER CHECK (moving_time_cursor_ms IS NULL OR moving_time_cursor_ms >= 0)",
        ),
        ("moving_time_phone_speed_mm_s", "INTEGER"),
        (
            "moving_time_phone_source_ms",
            "INTEGER CHECK (moving_time_phone_source_ms IS NULL OR moving_time_phone_source_ms >= 0)",
        ),
        ("moving_time_vehicle_speed_mm_s", "INTEGER"),
        (
            "moving_time_vehicle_source_ms",
            "INTEGER CHECK (moving_time_vehicle_source_ms IS NULL OR moving_time_vehicle_source_ms >= 0)",
        ),
        (
            "moving_time_phone_watermark_ms",
            "INTEGER CHECK (moving_time_phone_watermark_ms IS NULL OR moving_time_phone_watermark_ms >= 0)",
        ),
        (
            "moving_time_vehicle_watermark_ms",
            "INTEGER CHECK (moving_time_vehicle_watermark_ms IS NULL OR moving_time_vehicle_watermark_ms >= 0)",
        ),
        (
            "moving_time_incomplete_history",
            "INTEGER NOT NULL DEFAULT 0 CHECK (moving_time_incomplete_history IN (0, 1))",
        ),
        (
            "moving_time_availability",
            "TEXT NOT NULL DEFAULT 'unavailable' CHECK (moving_time_availability IN ('unavailable', 'partial', 'complete'))",
        ),
        (
            "last_recorded_point_moving_time_ms",
            "INTEGER NOT NULL DEFAULT 0 CHECK (last_recorded_point_moving_time_ms >= 0)",
        ),
        (
            "last_recorded_point_moving_observed_ms",
            "INTEGER NOT NULL DEFAULT 0 CHECK (last_recorded_point_moving_observed_ms >= 0)",
        ),
        (
            "last_recorded_point_moving_unknown_ms",
            "INTEGER NOT NULL DEFAULT 0 CHECK (last_recorded_point_moving_unknown_ms >= 0)",
        ),
        (
            "last_recorded_point_moving_availability",
            "TEXT NOT NULL DEFAULT 'unavailable' CHECK (last_recorded_point_moving_availability IN ('unavailable', 'partial', 'complete'))",
        ),
    ] {
        if !table_has_column(connection, "rides", column)? {
            connection.execute_batch(&format!(
                "ALTER TABLE rides ADD COLUMN {column} {declaration};"
            ))?;
        }
    }
    Ok(())
}

fn ensure_live_capture_recording_context(connection: &Connection) -> Result<(), StorageError> {
    if table_exists(connection, "live_capture_sessions")?
        && !table_has_column(
            connection,
            "live_capture_sessions",
            "recording_context_json",
        )?
    {
        // Nullable addition: no event scan, data copy or retroactive provenance claim.
        connection.execute_batch(
            "ALTER TABLE live_capture_sessions ADD COLUMN recording_context_json TEXT;",
        )?;
    }
    Ok(())
}

fn finish_migration(transaction: &rusqlite::Transaction<'_>) -> Result<(), StorageError> {
    // Capture reads page by the existing (capture_id, sequence) primary keys.
    // These unused secondary indexes add writes to every admitted observation.
    transaction.execute_batch(
        "DROP INDEX IF EXISTS live_capture_events_receipt_order;
         DROP INDEX IF EXISTS live_capture_events_source_wall_clock;
         DROP INDEX IF EXISTS live_capture_ble_characteristic;
         DROP INDEX IF EXISTS live_capture_ble_raw_telemetry_field_id;
         DROP INDEX IF EXISTS live_capture_ble_semantic_telemetry_time;",
    )?;
    ensure_capture_payload_encoding(transaction)?;
    ensure_live_capture_recording_context(transaction)?;
    ensure_location_observation_clocks(transaction)?;
    transaction.execute_batch(RIDE_RECORDING_PREFERENCES_SCHEMA)?;
    transaction.execute_batch(DIAGNOSTIC_RECORDING_PREFERENCES_SCHEMA)?;
    transaction.execute_batch(&schema_pragmas(39))?;
    Ok(())
}

pub(super) fn table_has_column(
    connection: &Connection,
    table: &str,
    column: &str,
) -> Result<bool, StorageError> {
    let mut statement = connection.prepare(&format!("PRAGMA table_info({table})"))?;
    let columns = statement.query_map([], |row| row.get::<_, String>(1))?;
    Ok(columns
        .collect::<Result<Vec<_>, _>>()?
        .iter()
        .any(|name| name == column))
}

pub(super) fn verify_current_schema(connection: &Connection) -> Result<(), StorageError> {
    let application_id: i64 =
        connection.pragma_query_value(None, "application_id", |row| row.get(0))?;
    if application_id != APPLICATION_ID {
        return Err(StorageError::InvalidDatabaseIdentity);
    }
    verify_required_tables(connection)?;
    if !table_has_column(
        connection,
        "live_capture_sessions",
        "recording_context_json",
    )? || !table_has_column(connection, "live_capture_sessions", "integrity")?
        || !table_has_column(connection, "live_capture_sessions", "dropped_messages")?
        || !table_has_column(connection, "live_capture_events", "payload_encoding")?
        || !table_has_column(connection, "live_capture_events", "payload_original_bytes")?
    {
        return Err(StorageError::InvalidDatabaseIdentity);
    }
    let normalization_progress: u64 = connection.query_row(
        "SELECT COUNT(*) FROM storage_normalization_progress WHERE singleton = 1",
        [],
        |row| row.get(0),
    )?;
    if normalization_progress != 1 {
        return Err(StorageError::InvalidDatabaseIdentity);
    }
    for column in [
        "source_artifact_id",
        "operation_id",
        "snapshot_digest",
        "status_json",
    ] {
        if !table_has_column(connection, "capture_submissions", column)? {
            return Err(StorageError::InvalidDatabaseIdentity);
        }
    }
    for column in [
        "source_artifact_id",
        "operation_id",
        "source_sha256",
        "source_size",
    ] {
        if !table_has_column(connection, "capture_submission_reservations", column)? {
            return Err(StorageError::InvalidDatabaseIdentity);
        }
    }
    if !table_has_column(connection, "charging_outbox", "blocked_kind")?
        || !table_has_column(connection, "charging_sync_state", "last_refreshed_at_ms")?
    {
        return Err(StorageError::InvalidDatabaseIdentity);
    }
    verify_elapsed_time_schema(connection)?;
    verify_singleton_schema(connection, "selected_device", "platform_identifier")?;
    verify_singleton_schema(connection, "last_connected_device", "platform_identifier")?;
    verify_singleton_schema(connection, "ride_session_marker", "marker")?;
    verify_device_schema(connection)?;
    super::device_vehicle::verify_schema(connection)?;
    super::device_drivetrain::verify_schema(connection)?;
    super::phone_control::verify_schema(connection)?;
    super::phone_control::verify_evidence_schema(connection)?;
    super::ride_display::verify_schema(connection)?;
    super::battery_estimator::verify_schema(connection)?;
    super::garage::verify_schema(connection)?;
    verify_last_recorded_point_duration_schema(connection)?;
    verify_ride_segment_schema(connection)?;
    verify_spatial_identity_schema(connection)?;
    for column in [
        "music_selected_provider",
        "music_selected_provider_initialized",
        "music_monitoring_enabled",
        "spotify_monitoring_opt_out",
    ] {
        if !table_has_column(connection, "app_preferences", column)? {
            return Err(StorageError::InvalidDatabaseIdentity);
        }
    }
    if !table_has_column(connection, "lighting_accessory_store", "store_bytes")? {
        return Err(StorageError::InvalidDatabaseIdentity);
    }
    super::ride_inactivity::verify_schema(connection)?;
    Ok(())
}

fn verify_required_tables(connection: &Connection) -> Result<(), StorageError> {
    for table in [
        "rides",
        "ride_points",
        "ride_segments",
        "devices",
        "device_vehicle_classifications",
        "device_vesc_drivetrains",
        "phone_alarm_preferences",
        "phone_control_preferences",
        "phone_drive_preferences",
        "phone_drive_evidence",
        "ride_display_preferences",
        "horizon_scene_preferences",
        "battery_estimator_preferences",
        "battery_estimator_state",
        "garage_vehicles",
        "ride_recording_preferences",
        "diagnostic_recording_preferences",
        "capture_submissions",
        "capture_evidence",
        "selected_device",
        "voltage_sag_models",
        "voltage_sag_tombstones",
        "app_preferences",
        "lighting_accessory_store",
        "ride_session_marker",
        "pevcap_imports",
        "pevcap_import_work",
        "storage_normalization_progress",
        "pevcap_captures",
        "pevcap_capture_chunks",
        "pevcap_recordings",
        "live_capture_sessions",
        "live_capture_events",
        "live_capture_location_observations",
        "live_capture_ble_observations",
        "live_capture_ble_raw_telemetry_fields",
        "live_capture_ble_semantic_telemetry",
        "trails",
        "trail_segments",
        "trail_segment_spatial_keys",
        "trail_segments_rtree",
        "map_points",
        "charging_spots",
        "charging_outbox",
        "charging_sync_state",
        "charging_sync_conflicts",
        "map_point_spatial_keys",
        "map_points_rtree",
        "ride_music_history",
        "ride_music_event",
        "ride_inactivity_evidence",
        "bms_voltage_samples_legacy",
        "bms_devices",
        "bms_sessions",
        "bms_cell_samples",
        "bms_voltage_backfill_progress",
        "last_connected_device",
    ] {
        let exists: bool = connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type = 'table' AND name = ?1)",
            [table],
            |row| row.get(0),
        )?;
        if !exists {
            return Err(StorageError::InvalidDatabaseIdentity);
        }
    }
    let bms_view: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type = 'view' AND name = 'bms_voltage_samples')",
        [],
        |row| row.get(0),
    )?;
    if !bms_view {
        return Err(StorageError::InvalidDatabaseIdentity);
    }
    Ok(())
}

fn verify_elapsed_time_schema(connection: &Connection) -> Result<(), StorageError> {
    for (column, nullable) in [
        ("elapsed_time_ms", true),
        ("elapsed_time_anchor_ms", true),
        ("elapsed_time_running", false),
        ("elapsed_time_partial", false),
        ("last_recorded_point_elapsed_time_ms", true),
        ("last_recorded_point_elapsed_partial", false),
    ] {
        let shape: Option<(String, i64)> = connection
            .query_row(
                "SELECT type, \"notnull\" FROM pragma_table_info('rides') WHERE name = ?1",
                [column],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let expected_not_null = i64::from(!nullable);
        if shape != Some(("INTEGER".to_owned(), expected_not_null)) {
            return Err(StorageError::InvalidDatabaseIdentity);
        }
    }
    Ok(())
}

fn verify_last_recorded_point_duration_schema(connection: &Connection) -> Result<(), StorageError> {
    let column: Option<(String, i64)> = connection
        .query_row(
            "SELECT type, \"notnull\"
             FROM pragma_table_info('rides')
             WHERE name = 'last_recorded_point_duration_ms'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    if column != Some(("INTEGER".to_owned(), 0)) {
        return Err(StorageError::InvalidDatabaseIdentity);
    }
    Ok(())
}

fn verify_ride_segment_schema(connection: &Connection) -> Result<(), StorageError> {
    let point_count: Option<(String, i64)> = connection
        .query_row(
            "SELECT type, \"notnull\"
             FROM pragma_table_info('ride_segments')
             WHERE name = 'point_count'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    if point_count != Some(("INTEGER".to_owned(), 1)) {
        return Err(StorageError::InvalidDatabaseIdentity);
    }
    Ok(())
}

fn verify_spatial_identity_schema(connection: &Connection) -> Result<(), StorageError> {
    let map_point_id_type: Option<String> = connection
        .query_row(
            "SELECT type FROM pragma_table_info('map_points') WHERE name = 'id'",
            [],
            |row| row.get(0),
        )
        .optional()?;
    if map_point_id_type.as_deref() != Some("BLOB")
        || table_has_column(connection, "trail_segments", "id")?
    {
        return Err(StorageError::InvalidDatabaseIdentity);
    }
    for table in ["map_point_spatial_keys", "trail_segment_spatial_keys"] {
        let columns: Vec<String> = connection
            .prepare(&format!("PRAGMA table_info({table})"))?
            .query_map([], |row| row.get(1))?
            .collect::<Result<_, _>>()?;
        if !columns.iter().any(|column| column == "rtree_id") {
            return Err(StorageError::InvalidDatabaseIdentity);
        }
    }
    Ok(())
}

fn verify_singleton_schema(
    connection: &Connection,
    table: &str,
    value_column: &str,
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
    let valid = if value_column == "marker" {
        columns.len() == 2
            && columns[0] == ("singleton_key".to_owned(), "BLOB".to_owned(), 1, 1)
            && columns[1] == ("marker".to_owned(), "BLOB".to_owned(), 1, 0)
    } else {
        columns.len() == 3
            && columns[0] == ("singleton_key".to_owned(), "BLOB".to_owned(), 1, 1)
            && columns[1] == (value_column.to_owned(), "TEXT".to_owned(), 1, 0)
            && columns[2] == ("updated_at_ms".to_owned(), "INTEGER".to_owned(), 1, 0)
    };
    if !valid {
        return Err(StorageError::InvalidDatabaseIdentity);
    }
    Ok(())
}

fn verify_device_schema(connection: &Connection) -> Result<(), StorageError> {
    let mut statement = connection.prepare("PRAGMA table_info(devices)")?;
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
    if columns.len() != 3
        || columns[0] != ("platform_identifier".to_owned(), "TEXT".to_owned(), 1, 1)
        || columns[1] != ("display_name".to_owned(), "TEXT".to_owned(), 1, 0)
        || columns[2] != ("updated_at_ms".to_owned(), "INTEGER".to_owned(), 1, 0)
    {
        return Err(StorageError::InvalidDatabaseIdentity);
    }
    Ok(())
}

fn migrate_v50_to_v51(connection: &mut Connection) -> Result<(), StorageError> {
    let transaction = connection.transaction()?;
    transaction.execute_batch(super::device_vehicle::SCHEMA)?;
    super::device_vehicle::verify_schema(&transaction)?;
    transaction.execute_batch(&schema_pragmas(51))?;
    transaction.commit()?;
    Ok(())
}

fn migrate_v51_to_v52(connection: &mut Connection) -> Result<(), StorageError> {
    let transaction = connection.transaction()?;
    transaction.execute_batch(super::device_drivetrain::SCHEMA_V51)?;
    super::device_drivetrain::verify_migration_schema(&transaction)?;
    transaction.execute_batch(&schema_pragmas(52))?;
    transaction.commit()?;
    Ok(())
}

fn migrate_v52_to_v53(connection: &mut Connection) -> Result<(), StorageError> {
    let transaction = connection.transaction()?;
    if !table_has_column(&transaction, "device_vesc_drivetrains", "revision")? {
        transaction.execute_batch("ALTER TABLE device_vesc_drivetrains ADD COLUMN revision INTEGER NOT NULL DEFAULT 1 CHECK(revision > 0);")?;
    }
    if table_has_column(&transaction, "device_vesc_drivetrains", "target_key")? {
        super::device_drivetrain::verify_schema(&transaction)?;
    } else {
        super::device_drivetrain::verify_v52_schema(&transaction)?;
    }
    transaction.execute_batch(&schema_pragmas(53))?;
    transaction.commit()?;
    Ok(())
}

fn migrate_v53_to_v54(connection: &mut Connection) -> Result<(), StorageError> {
    let transaction = connection.transaction()?;
    if !table_has_column(&transaction, "device_vesc_drivetrains", "target_key")? {
        super::device_drivetrain::verify_v52_schema(&transaction)?;
        transaction.execute_batch(
            "ALTER TABLE device_vesc_drivetrains RENAME TO device_vesc_drivetrains_v52;",
        )?;
        transaction.execute_batch(super::device_drivetrain::SCHEMA)?;
        transaction.execute_batch("INSERT INTO device_vesc_drivetrains (platform_identifier,diameter_micrometres,pole_pairs,ratio_milli,updated_at_ms,revision,target_key)
            SELECT platform_identifier,diameter_micrometres,pole_pairs,ratio_milli,updated_at_ms,revision,'local' FROM device_vesc_drivetrains_v52;
            DROP TABLE device_vesc_drivetrains_v52;")?;
    }
    super::device_drivetrain::verify_schema(&transaction)?;
    transaction.execute_batch(&schema_pragmas(54))?;
    transaction.commit()?;
    Ok(())
}

fn migrate_v54_to_v55(connection: &mut Connection) -> Result<(), StorageError> {
    let transaction = connection.transaction()?;
    transaction.execute_batch(super::phone_control::SCHEMA_V55)?;
    transaction.execute_batch(&schema_pragmas(55))?;
    transaction.commit()?;
    Ok(())
}

fn migrate_v55_to_v56(connection: &mut Connection) -> Result<(), StorageError> {
    let transaction = connection.transaction()?;
    match (
        table_has_column(
            &transaction,
            "phone_control_preferences",
            "throttle_milliamps",
        )?,
        table_has_column(&transaction, "phone_control_preferences", "brake_milliamps")?,
    ) {
        (false, false) => transaction.execute_batch(super::phone_control::BUDGET_MIGRATION)?,
        (true, true) => {}
        _ => return Err(StorageError::InvalidDatabaseIdentity),
    }
    super::phone_control::verify_legacy_schema(&transaction)?;
    transaction.execute_batch(&schema_pragmas(56))?;
    transaction.commit()?;
    Ok(())
}

fn migrate_v56_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    connection.execute_batch("PRAGMA foreign_keys = OFF;")?;
    let result = (|| {
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let migration = format!(
            "
             CREATE TABLE pevcap_imports_new (
                 artifact_digest TEXT PRIMARY KEY NOT NULL CHECK (length(artifact_digest) = 64),
                 artifact_path TEXT CHECK (artifact_path IS NULL OR length(artifact_path) BETWEEN 1 AND 4096),
                 ride_id TEXT REFERENCES rides(id),
                 outcome TEXT NOT NULL CHECK (outcome IN ('ride_and_capture', 'capture_only')),
                 artifact_size INTEGER NOT NULL CHECK (artifact_size >= 0),
                 record_count INTEGER NOT NULL CHECK (record_count >= 0),
                 location_count INTEGER NOT NULL CHECK (location_count >= 0),
                 imported_at_ms INTEGER NOT NULL CHECK (imported_at_ms >= 0)
             );
             INSERT INTO pevcap_imports_new
                 (artifact_digest, artifact_path, ride_id, outcome, artifact_size,
                  record_count, location_count, imported_at_ms)
             SELECT artifact_digest, artifact_path, ride_id, outcome, artifact_size,
                    record_count, location_count, imported_at_ms
             FROM pevcap_imports;
             DROP TABLE pevcap_imports;
             ALTER TABLE pevcap_imports_new RENAME TO pevcap_imports;
             CREATE INDEX pevcap_imports_history
     ON pevcap_imports(imported_at_ms DESC, artifact_digest DESC);
             {}",
            schema_pragmas(57),
        );
        transaction.execute_batch(&migration)?;
        let violations: u64 =
            transaction.query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |row| {
                row.get(0)
            })?;
        if violations != 0 {
            return Err(StorageError::InvalidDatabaseIdentity);
        }
        transaction.commit()?;
        Ok::<_, StorageError>(())
    })();
    let restore_result = (|| {
        connection.execute_batch("PRAGMA foreign_keys = ON;")?;
        let foreign_keys_enabled: bool =
            connection.pragma_query_value(None, "foreign_keys", |row| row.get(0))?;
        if !foreign_keys_enabled {
            return Err(StorageError::InvalidDatabaseIdentity);
        }
        Ok(())
    })();
    result?;
    restore_result
}

fn migrate_v57_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    transaction.execute_batch(
        "CREATE TABLE IF NOT EXISTS storage_normalization_progress (
            singleton INTEGER PRIMARY KEY NOT NULL CHECK (singleton = 1),
            semantic_capture_id TEXT,
            semantic_sequence INTEGER CHECK (semantic_sequence IS NULL OR semantic_sequence >= 0),
            semantic_complete INTEGER NOT NULL DEFAULT 0 CHECK (semantic_complete IN (0, 1)),
            artifact_digest TEXT,
            artifact_complete INTEGER NOT NULL DEFAULT 0 CHECK (artifact_complete IN (0, 1)),
            compaction_pending INTEGER NOT NULL DEFAULT 0 CHECK (compaction_pending IN (0, 1)),
            compaction_complete INTEGER NOT NULL DEFAULT 0 CHECK (compaction_complete IN (0, 1)),
            CHECK ((semantic_capture_id IS NULL) = (semantic_sequence IS NULL))
        );
        INSERT OR IGNORE INTO storage_normalization_progress (singleton) VALUES (1);",
    )?;
    transaction.execute_batch(super::phone_control::DEVICE_SCHEMA)?;
    transaction.execute_batch(super::ride_inactivity::SCHEMA)?;
    super::ride_inactivity::verify_schema(&transaction)?;
    transaction.execute_batch(&schema_pragmas(ARCHIVE_REPAIR_SCHEMA_VERSION))?;
    transaction.commit()?;
    Ok(())
}

fn migrate_v58_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    transaction.execute_batch(super::phone_control::DEVICE_SCHEMA)?;
    super::phone_control::verify_schema(&transaction)?;
    transaction.execute_batch(super::ride_inactivity::SCHEMA)?;
    super::ride_inactivity::verify_schema(&transaction)?;
    requeue_legacy_archives(&transaction)?;
    transaction.execute_batch(&schema_pragmas(ARCHIVE_REPAIR_SCHEMA_VERSION))?;
    transaction.commit()?;
    Ok(())
}

fn migrate_v59_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    transaction.execute_batch(super::ride_inactivity::SCHEMA)?;
    super::ride_inactivity::verify_schema(&transaction)?;
    requeue_legacy_archives(&transaction)?;
    transaction.execute_batch(&schema_pragmas(ARCHIVE_REPAIR_SCHEMA_VERSION))?;
    transaction.commit()?;
    Ok(())
}

fn migrate_v60_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    requeue_legacy_archives(&transaction)?;
    transaction.execute_batch(&schema_pragmas(ARCHIVE_REPAIR_SCHEMA_VERSION))?;
    transaction.commit()?;
    Ok(())
}

fn migrate_v61_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    create_compact_bms_schema(&transaction)?;
    transaction.execute_batch(super::capture_submission::SCHEMA)?;
    transaction.execute_batch(&schema_pragmas(CURRENT_SCHEMA_VERSION))?;
    transaction.commit()?;
    Ok(())
}

fn migrate_v62_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    transaction.execute_batch(super::capture_submission::SCHEMA)?;
    backfill_capture_submission_source_aliases(&transaction)?;
    transaction.execute_batch(&schema_pragmas(CURRENT_SCHEMA_VERSION))?;
    transaction.commit()?;
    Ok(())
}

fn migrate_v63_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    transaction.execute_batch(super::capture_submission::SCHEMA)?;
    backfill_capture_submission_source_aliases(&transaction)?;
    super::ride_display::upgrade_schema_in_transaction(&transaction)?;
    transaction.execute_batch(&schema_pragmas(CURRENT_SCHEMA_VERSION))?;
    transaction.commit()?;
    Ok(())
}

fn migrate_v65_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    super::ride_display::upgrade_schema_in_transaction(&transaction)?;
    transaction.execute_batch(&schema_pragmas(CURRENT_SCHEMA_VERSION))?;
    transaction.commit()?;
    Ok(())
}

fn migrate_v66_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    transaction.execute_batch(super::garage::BATTERY_PACK_SCHEMA)?;
    super::garage::verify_schema(&transaction)?;
    transaction.execute_batch(&schema_pragmas(CURRENT_SCHEMA_VERSION))?;
    transaction.commit()?;
    Ok(())
}

fn migrate_v67_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    super::ride_photos::ensure_schema(&transaction)?;
    super::ride_measurements::ensure_schema(&transaction)?;
    transaction.execute_batch(&schema_pragmas(CURRENT_SCHEMA_VERSION))?;
    transaction.commit()?;
    Ok(())
}

fn migrate_v68_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    super::ride_measurements::ensure_schema(&transaction)?;
    transaction.execute_batch(&schema_pragmas(CURRENT_SCHEMA_VERSION))?;
    transaction.commit()?;
    Ok(())
}

fn migrate_v69_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    super::battery_estimator::ensure_schema(&transaction)?;
    super::battery_estimator::verify_schema(&transaction)?;
    transaction.execute_batch(&schema_pragmas(CURRENT_SCHEMA_VERSION))?;
    transaction.commit()?;
    Ok(())
}

fn migrate_v70_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    super::ensure_app_preferences_schema(&transaction)?;
    super::ensure_lighting_accessory_store_schema(&transaction)?;
    super::ensure_voltage_sag_tombstones_schema(&transaction)?;
    transaction.execute_batch(&schema_pragmas(CURRENT_SCHEMA_VERSION))?;
    transaction.commit()?;
    Ok(())
}

fn migrate_v71_to_current(connection: &mut Connection) -> Result<(), StorageError> {
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    super::ensure_app_preferences_schema(&transaction)?;
    super::ensure_lighting_accessory_store_schema(&transaction)?;
    transaction.execute_batch(&schema_pragmas(CURRENT_SCHEMA_VERSION))?;
    transaction.commit()?;
    Ok(())
}

/// Replaces the 512 MiB capture checks with the submission ceiling.
///
/// Only the small session and capture-header tables are rebuilt. Event and chunk
/// rows stay in place.
fn raise_capture_byte_ceiling(connection: &mut Connection) -> Result<(), StorageError> {
    let needs_sessions = table_sql_contains(connection, "live_capture_sessions", "536870912")?;
    let needs_captures = table_sql_contains(connection, "pevcap_captures", "536870912")?;
    if !needs_sessions && !needs_captures {
        return Ok(());
    }
    let foreign_keys: bool =
        connection.pragma_query_value(None, "foreign_keys", |row| row.get(0))?;
    connection.pragma_update(None, "foreign_keys", false)?;
    let result = (|| {
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if needs_sessions {
            widen_live_capture_sessions(&transaction)?;
        }
        if needs_captures {
            widen_pevcap_captures(&transaction)?;
        }
        transaction.commit()?;
        Ok(())
    })();
    let restore = connection.pragma_update(None, "foreign_keys", foreign_keys);
    match (result, restore) {
        (Err(error), _) => Err(error),
        (Ok(()), Err(error)) => Err(error.into()),
        (Ok(()), Ok(())) => Ok(()),
    }
}

fn table_sql_contains(
    connection: &Connection,
    table: &str,
    needle: &str,
) -> Result<bool, StorageError> {
    let sql: Option<String> = connection
        .query_row(
            "SELECT sql FROM sqlite_schema WHERE type = 'table' AND name = ?1",
            [table],
            |row| row.get(0),
        )
        .optional()?;
    Ok(sql.is_some_and(|sql| sql.contains(needle)))
}

fn widen_live_capture_sessions(connection: &Connection) -> Result<(), StorageError> {
    let limit = cutout_core::MAX_CAPTURE_SUBMISSION_BYTES;
    connection.execute_batch(&format!(
        "CREATE TABLE live_capture_sessions_v65 (
            capture_id TEXT PRIMARY KEY NOT NULL CHECK (length(capture_id) = 36),
            state TEXT NOT NULL CHECK (state IN ('active', 'finished', 'interrupted')),
            integrity TEXT NOT NULL CHECK (integrity IN ('complete', 'incomplete', 'unknown')),
            dropped_messages INTEGER NOT NULL DEFAULT 0 CHECK (dropped_messages >= 0),
            header_json BLOB NOT NULL CHECK (length(header_json) BETWEEN 1 AND 65536),
            started_at_ms INTEGER NOT NULL CHECK (started_at_ms >= 0),
            finished_at_ms INTEGER CHECK (finished_at_ms IS NULL OR finished_at_ms >= started_at_ms),
            next_sequence INTEGER NOT NULL DEFAULT 0 CHECK (next_sequence >= 0),
            stored_bytes INTEGER NOT NULL CHECK (stored_bytes BETWEEN 1 AND {limit}),
            recording_context_json TEXT,
            CHECK ((state = 'finished') = (finished_at_ms IS NOT NULL)),
            CHECK ((integrity = 'complete' AND dropped_messages = 0)
                OR (integrity = 'incomplete' AND dropped_messages > 0)
                OR integrity = 'unknown')
        );
        INSERT INTO live_capture_sessions_v65 (
            capture_id, state, integrity, dropped_messages, header_json,
            started_at_ms, finished_at_ms, next_sequence, stored_bytes,
            recording_context_json
        )
        SELECT capture_id, state, integrity, dropped_messages, header_json,
            started_at_ms, finished_at_ms, next_sequence, stored_bytes,
            recording_context_json
        FROM live_capture_sessions;
        DROP TABLE live_capture_sessions;
        ALTER TABLE live_capture_sessions_v65 RENAME TO live_capture_sessions;"
    ))?;
    Ok(())
}

fn widen_pevcap_captures(connection: &Connection) -> Result<(), StorageError> {
    let limit = cutout_core::MAX_CAPTURE_SUBMISSION_BYTES;
    connection.execute_batch(&format!(
        "CREATE TABLE pevcap_captures_v65 (
            artifact_digest TEXT PRIMARY KEY NOT NULL CHECK (length(artifact_digest) = 64),
            receipt_digest TEXT UNIQUE REFERENCES pevcap_imports(artifact_digest) ON DELETE CASCADE,
            encoding TEXT NOT NULL CHECK (encoding IN ('jsonl', 'binary')),
            artifact_size INTEGER NOT NULL CHECK (artifact_size BETWEEN 1 AND {limit}),
            written_bytes INTEGER NOT NULL DEFAULT 0 CHECK (written_bytes BETWEEN 0 AND artifact_size),
            next_sequence INTEGER NOT NULL DEFAULT 0 CHECK (next_sequence >= 0),
            CHECK (receipt_digest IS NULL OR (receipt_digest = artifact_digest AND written_bytes = artifact_size))
        );
        INSERT INTO pevcap_captures_v65 (
            artifact_digest, receipt_digest, encoding, artifact_size, written_bytes, next_sequence
        )
        SELECT artifact_digest, receipt_digest, encoding, artifact_size, written_bytes, next_sequence
        FROM pevcap_captures;
        DROP TABLE pevcap_captures;
        ALTER TABLE pevcap_captures_v65 RENAME TO pevcap_captures;"
    ))?;
    Ok(())
}

fn backfill_capture_submission_source_aliases(connection: &Connection) -> Result<(), StorageError> {
    connection.execute(
        "INSERT OR IGNORE INTO capture_submission_source_aliases
            (artifact_digest, source_artifact_id)
         SELECT coalesce(
             json_extract(status_json, '$.metadata.evidence.capture_sha256'),
             json_extract(status_json, '$.metadata.sha256')
         ), source_artifact_id FROM capture_submissions
         WHERE length(coalesce(
             json_extract(status_json, '$.metadata.evidence.capture_sha256'),
             json_extract(status_json, '$.metadata.sha256')
         )) = 64
           AND coalesce(
             json_extract(status_json, '$.metadata.evidence.capture_sha256'),
             json_extract(status_json, '$.metadata.sha256')
         ) NOT GLOB '*[^0-9a-f]*'
         UNION
         SELECT json_extract(status_json, '$.metadata.provenance.source_sha256'), source_artifact_id
         FROM capture_submissions
         WHERE json_extract(status_json, '$.metadata.provenance.source_sha256') IS NOT NULL
           AND length(json_extract(status_json, '$.metadata.provenance.source_sha256')) = 64
           AND json_extract(status_json, '$.metadata.provenance.source_sha256') NOT GLOB '*[^0-9a-f]*'",
        [],
    )?;
    Ok(())
}

fn create_compact_bms_schema(connection: &Connection) -> Result<(), StorageError> {
    let kind: Option<String> = connection
        .query_row(
            "SELECT type FROM sqlite_schema WHERE name = 'bms_voltage_samples'",
            [],
            |row| row.get(0),
        )
        .optional()?;
    match kind.as_deref() {
        Some("table") => {
            connection.execute_batch(
                "ALTER TABLE bms_voltage_samples RENAME TO bms_voltage_samples_legacy;",
            )?;
            super::bms_voltage::create_compact_schema(connection)
        }
        Some("view") => Ok(()),
        _ => Err(StorageError::InvalidDatabaseIdentity),
    }
}

fn requeue_legacy_archives(connection: &Connection) -> Result<(), StorageError> {
    connection.execute(
        "UPDATE storage_normalization_progress
         SET artifact_digest = NULL, artifact_complete = 0,
             compaction_pending = 0, compaction_complete = 0
         WHERE EXISTS (SELECT 1 FROM pevcap_imports WHERE artifact_path IS NOT NULL)",
        [],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schema_66_migrates_rider_battery_preferences_without_losing_garage_rows() {
        let mut connection = Connection::open_in_memory().unwrap();
        initialize_current_schema(&connection).unwrap();
        super::super::garage::ensure_schema(&connection).unwrap();
        connection
            .execute(
                "INSERT INTO garage_vehicles (
                 platform_identifier, display_name, vehicle_kind, last_connected_at_ms
             ) VALUES ('wheel-a', 'Wheel', 'electric_unicycle', 1)",
                [],
            )
            .unwrap();
        connection
            .execute_batch("DROP TABLE garage_battery_packs;")
            .unwrap();
        connection
            .pragma_update(None, "application_id", APPLICATION_ID)
            .unwrap();
        connection.pragma_update(None, "user_version", 66).unwrap();

        migrate(&mut connection).unwrap();

        assert_eq!(
            connection
                .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
                .unwrap(),
            CURRENT_SCHEMA_VERSION
        );
        assert_eq!(
            connection.query_row(
                "SELECT display_name FROM garage_vehicles WHERE platform_identifier = 'wheel-a'",
                [],
                |row| row.get::<_, String>(0),
            ).unwrap(),
            "Wheel"
        );
        assert!(super::super::garage::verify_schema(&connection).is_ok());
    }

    #[test]
    fn schema_v64_reopens_at_the_current_capture_limit() {
        let mut connection = Connection::open_in_memory().unwrap();
        initialize_current_schema(&connection).unwrap();
        connection
            .execute(
                "INSERT INTO live_capture_sessions (
                    capture_id, state, integrity, dropped_messages, header_json,
                    started_at_ms, finished_at_ms, next_sequence, stored_bytes
                ) VALUES (?1, 'finished', 'complete', 0, X'7B7D', 1, 2, 0, 100)",
                ["00000000-0000-4000-8000-000000000001"],
            )
            .unwrap();
        connection
            .execute_batch("PRAGMA user_version = 64;")
            .unwrap();
        migrate(&mut connection).unwrap();
        assert_eq!(
            connection
                .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
                .unwrap(),
            CURRENT_SCHEMA_VERSION
        );
        let stored: i64 = connection
            .query_row(
                "SELECT stored_bytes FROM live_capture_sessions",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(stored, 100);
        connection
            .execute(
                "UPDATE live_capture_sessions SET stored_bytes = ?1",
                [cutout_core::MAX_CAPTURE_SUBMISSION_BYTES],
            )
            .unwrap();
    }

    #[test]
    fn schema_v65_migrates_ride_display_preferences_to_horizon() {
        let mut connection = Connection::open_in_memory().unwrap();
        initialize_current_schema(&connection).unwrap();
        connection
            .execute_batch(
                "DROP TABLE ride_display_preferences;
                 CREATE TABLE ride_display_preferences (
                     device_identity TEXT PRIMARY KEY NOT NULL CHECK (length(device_identity) BETWEEN 1 AND 512),
                     face_style TEXT NOT NULL CHECK (face_style IN ('fused', 'trail_map', 'envelope_ribbon', 'road_sign', 'mechanical_counter')),
                     palette TEXT NOT NULL CHECK (palette IN ('trail_pine', 'graphite_signal', 'system_adaptive')),
                     tiles_csv TEXT NOT NULL CHECK (length(tiles_csv) <= 512),
                     show_session_strip INTEGER NOT NULL CHECK (show_session_strip IN (0, 1)),
                     show_envelope_ribbon INTEGER NOT NULL CHECK (show_envelope_ribbon IN (0, 1)),
                     alarm_headroom_permille INTEGER NOT NULL CHECK (alarm_headroom_permille BETWEEN 50 AND 500)
                 );
                 INSERT INTO ride_display_preferences VALUES (
                     'wheel-1', 'fused', 'trail_pine', 'pack_voltage', 1, 1, 200
                 );
                 PRAGMA user_version = 65;",
            )
            .unwrap();

        migrate(&mut connection).unwrap();
        assert_eq!(
            connection
                .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
                .unwrap(),
            CURRENT_SCHEMA_VERSION
        );
        let kept: String = connection
            .query_row(
                "SELECT face_style FROM ride_display_preferences WHERE device_identity = 'wheel-1'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(kept, "horizon");

        connection
            .execute(
                "UPDATE ride_display_preferences SET face_style = 'horizon' WHERE device_identity = 'wheel-1'",
                [],
            )
            .unwrap();
    }

    #[test]
    #[allow(
        clippy::too_many_lines,
        reason = "migration test verifies full legacy schema and row preservation"
    )]
    fn capture_byte_ceiling_migration_keeps_event_and_chunk_rows() {
        let mut connection = Connection::open_in_memory().unwrap();
        connection
            .pragma_update(None, "foreign_keys", true)
            .unwrap();
        connection
            .execute_batch(
                "CREATE TABLE pevcap_imports (
                    artifact_digest TEXT PRIMARY KEY
                );
                CREATE TABLE live_capture_sessions (
                    capture_id TEXT PRIMARY KEY NOT NULL CHECK (length(capture_id) = 36),
                    state TEXT NOT NULL CHECK (state IN ('active', 'finished', 'interrupted')),
                    integrity TEXT NOT NULL CHECK (integrity IN ('complete', 'incomplete', 'unknown')),
                    dropped_messages INTEGER NOT NULL DEFAULT 0 CHECK (dropped_messages >= 0),
                    header_json BLOB NOT NULL CHECK (length(header_json) BETWEEN 1 AND 65536),
                    started_at_ms INTEGER NOT NULL CHECK (started_at_ms >= 0),
                    finished_at_ms INTEGER CHECK (finished_at_ms IS NULL OR finished_at_ms >= started_at_ms),
                    next_sequence INTEGER NOT NULL DEFAULT 0 CHECK (next_sequence >= 0),
                    stored_bytes INTEGER NOT NULL CHECK (stored_bytes BETWEEN 1 AND 536870912),
                    recording_context_json TEXT,
                    CHECK ((state = 'finished') = (finished_at_ms IS NOT NULL)),
                    CHECK ((integrity = 'complete' AND dropped_messages = 0)
                        OR (integrity = 'incomplete' AND dropped_messages > 0)
                        OR integrity = 'unknown')
                );
                INSERT INTO live_capture_sessions (
                    capture_id, state, integrity, dropped_messages, header_json,
                    started_at_ms, finished_at_ms, next_sequence, stored_bytes
                ) VALUES (
                    '00000000-0000-4000-8000-000000000001', 'finished', 'complete', 0, X'7B7D',
                    1, 2, 1, 100
                );
                CREATE TABLE live_capture_events (
                    capture_id TEXT NOT NULL REFERENCES live_capture_sessions(capture_id) ON DELETE CASCADE,
                    sequence INTEGER NOT NULL CHECK (sequence >= 0),
                    event_kind TEXT NOT NULL,
                    receipt_monotonic_ms INTEGER NOT NULL,
                    payload BLOB NOT NULL,
                    PRIMARY KEY (capture_id, sequence)
                ) WITHOUT ROWID;
                INSERT INTO live_capture_events (
                    capture_id, sequence, event_kind, receipt_monotonic_ms, payload
                ) VALUES (
                    '00000000-0000-4000-8000-000000000001', 0, 'metadata', 1, X'01'
                );
                CREATE TABLE pevcap_captures (
                    artifact_digest TEXT PRIMARY KEY NOT NULL CHECK (length(artifact_digest) = 64),
                    receipt_digest TEXT UNIQUE REFERENCES pevcap_imports(artifact_digest) ON DELETE CASCADE,
                    encoding TEXT NOT NULL CHECK (encoding IN ('jsonl', 'binary')),
                    artifact_size INTEGER NOT NULL CHECK (artifact_size BETWEEN 1 AND 536870912),
                    written_bytes INTEGER NOT NULL DEFAULT 0 CHECK (written_bytes BETWEEN 0 AND artifact_size),
                    next_sequence INTEGER NOT NULL DEFAULT 0 CHECK (next_sequence >= 0),
                    CHECK (receipt_digest IS NULL OR (receipt_digest = artifact_digest AND written_bytes = artifact_size))
                );
                INSERT INTO pevcap_captures (
                    artifact_digest, receipt_digest, encoding, artifact_size, written_bytes, next_sequence
                ) VALUES (
                    'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',
                    NULL, 'jsonl', 100, 100, 1
                );
                CREATE TABLE pevcap_capture_chunks (
                    artifact_digest TEXT NOT NULL REFERENCES pevcap_captures(artifact_digest) ON DELETE CASCADE,
                    sequence INTEGER NOT NULL,
                    payload BLOB NOT NULL,
                    PRIMARY KEY (artifact_digest, sequence)
                ) WITHOUT ROWID;
                INSERT INTO pevcap_capture_chunks (artifact_digest, sequence, payload) VALUES (
                    'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',
                    0, X'02'
                );",
            )
            .unwrap();
        raise_capture_byte_ceiling(&mut connection).unwrap();
        let events: i64 = connection
            .query_row("SELECT COUNT(*) FROM live_capture_events", [], |row| {
                row.get(0)
            })
            .unwrap();
        let chunks: i64 = connection
            .query_row("SELECT COUNT(*) FROM pevcap_capture_chunks", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!((events, chunks), (1, 1));
        let limit = cutout_core::MAX_CAPTURE_SUBMISSION_BYTES;
        connection
            .execute(
                "UPDATE live_capture_sessions SET stored_bytes = ?1",
                [limit],
            )
            .unwrap();
        assert!(
            connection
                .execute(
                    "UPDATE live_capture_sessions SET stored_bytes = ?1",
                    [limit + 1],
                )
                .is_err()
        );
        connection
            .execute(
                "UPDATE pevcap_captures SET artifact_size = ?1, written_bytes = ?1",
                [limit],
            )
            .unwrap();
        assert!(
            connection
                .execute("UPDATE pevcap_captures SET artifact_size = ?1", [limit + 1],)
                .is_err()
        );
        raise_capture_byte_ceiling(&mut connection).unwrap();
        let events_after: i64 = connection
            .query_row("SELECT COUNT(*) FROM live_capture_events", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(events_after, 1);
    }

    #[test]
    fn capture_schemas_advertise_the_submission_byte_limit() {
        let limit = cutout_core::MAX_CAPTURE_SUBMISSION_BYTES.to_string();
        assert!(super::super::live_capture::SCHEMA.contains(&limit));
        assert!(super::super::capture_data::SCHEMA.contains(&limit));
        assert!(!super::super::live_capture::SCHEMA.contains("536870912"));
        assert!(!super::super::capture_data::SCHEMA.contains("536870912"));
    }

    fn create_v61_bms_table(connection: &Connection) {
        initialize_current_schema(connection).unwrap();
        connection
            .execute_batch(
                "DROP VIEW bms_voltage_samples;
                 DROP TABLE bms_voltage_backfill_progress;
                 DROP TABLE bms_cell_samples;
                 DROP TABLE bms_sessions;
                 DROP TABLE bms_devices;
                 DROP TABLE bms_voltage_samples_legacy;
                 CREATE TABLE bms_voltage_samples (
                    device_identity TEXT NOT NULL CHECK (length(device_identity) BETWEEN 1 AND 512),
                    session_identifier TEXT NOT NULL CHECK (length(session_identifier) BETWEEN 1 AND 512),
                    event_sequence INTEGER NOT NULL CHECK (event_sequence >= 0),
                    monotonic_ms INTEGER NOT NULL CHECK (monotonic_ms >= 0),
                    wall_clock_ms INTEGER NOT NULL CHECK (wall_clock_ms >= 0),
                    observation_index INTEGER NOT NULL CHECK (observation_index BETWEEN 0 AND 65535),
                    pack_index INTEGER CHECK (pack_index IS NULL OR pack_index BETWEEN 0 AND 65535),
                    pack_observation_index INTEGER CHECK (pack_observation_index IS NULL OR pack_observation_index BETWEEN 0 AND 65535),
                    millivolts INTEGER NOT NULL,
                    PRIMARY KEY (device_identity, session_identifier, event_sequence, observation_index)
                 );
                 CREATE INDEX bms_voltage_samples_history
                    ON bms_voltage_samples(device_identity, observation_index, wall_clock_ms DESC);
                 PRAGMA user_version = 61;",
            )
            .unwrap();
    }

    fn seed_schema_62_submission_alias_fixture(
        connection: &Connection,
    ) -> (String, String, String) {
        let digest = "a".repeat(64);
        let source_artifact_id = "00000000-0000-4000-8000-000000000001";
        let operation_id = "00000000-0000-4000-8000-000000000002";
        connection
            .execute(
                "INSERT INTO rides
                    (id, source, state, created_at_ms, updated_at_ms, point_count, distance_mm)
                 VALUES ('ride-v62', 'pevcap_import', 'imported', 50, 55, 1, 10)",
                [],
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO pevcap_imports
                    (artifact_digest, artifact_path, ride_id, outcome, artifact_size,
                     record_count, location_count, imported_at_ms)
                 VALUES (?1, '/old/managed.jsonl', 'ride-v62', 'ride_and_capture', 4, 1, 1, 55)",
                [&digest],
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO pevcap_captures
                    (artifact_digest, receipt_digest, encoding, artifact_size, written_bytes, next_sequence)
                 VALUES (?1, ?1, 'binary', 4, 4, 1)",
                [&digest],
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO pevcap_capture_chunks (artifact_digest, sequence, payload)
                 VALUES (?1, 0, X'01020304')",
                [&digest],
            )
            .unwrap();
        let status = serde_json::json!({
            "operation_id": operation_id,
            "metadata": {
                "sha256": digest,
                "provenance": {"source_artifact_id": source_artifact_id}
            }
        });
        connection
            .execute(
                "INSERT INTO capture_submissions
                    (source_artifact_id, operation_id, snapshot_digest, status_json)
                 VALUES (?1, ?2, ?3, ?4)",
                params![source_artifact_id, operation_id, digest, status.to_string()],
            )
            .unwrap();
        connection
            .execute_batch("PRAGMA user_version = 62;")
            .unwrap();

        (
            digest,
            source_artifact_id.to_owned(),
            operation_id.to_owned(),
        )
    }

    #[test]
    fn schema_62_upgrade_adds_submission_aliases_and_preserves_existing_data() {
        let mut connection = Connection::open_in_memory().unwrap();
        initialize_current_schema(&connection).unwrap();
        connection
            .execute_batch(
                "DROP TABLE capture_submission_source_aliases;
                 DROP TABLE capture_submission_reservations;",
            )
            .unwrap();
        let (digest, source_artifact_id, operation_id) =
            seed_schema_62_submission_alias_fixture(&connection);

        migrate(&mut connection).unwrap();
        verify_current_schema(&connection).unwrap();

        let (
            version,
            ride_count,
            import_count,
            chunk,
            status_count,
            reservation_count,
            alias_count,
        ): (i64, u64, u64, Vec<u8>, u64, u64, u64) = connection
            .query_row(
                "SELECT
                    (SELECT user_version FROM pragma_user_version),
                    (SELECT COUNT(*) FROM rides WHERE id = 'ride-v62'),
                    (SELECT COUNT(*) FROM pevcap_imports WHERE artifact_digest = ?1),
                    (SELECT payload FROM pevcap_capture_chunks WHERE artifact_digest = ?1),
                    (SELECT COUNT(*) FROM capture_submissions WHERE operation_id = ?2),
                    (SELECT COUNT(*) FROM capture_submission_reservations),
                    (SELECT COUNT(*) FROM capture_submission_source_aliases
                     WHERE artifact_digest = ?1 AND source_artifact_id = ?3)",
                params![digest, operation_id, source_artifact_id],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                        row.get(6)?,
                    ))
                },
            )
            .unwrap();
        assert_eq!(version, CURRENT_SCHEMA_VERSION);
        assert_eq!(ride_count, 1);
        assert_eq!(import_count, 1);
        assert_eq!(chunk, [1, 2, 3, 4]);
        assert_eq!(status_count, 1);
        assert_eq!(reservation_count, 0);
        assert_eq!(alias_count, 1);
    }

    #[test]
    fn schema_63_upgrade_backfills_digest_aliases_without_changing_status_rows() {
        let mut connection = Connection::open_in_memory().unwrap();
        initialize_current_schema(&connection).unwrap();
        connection
            .execute_batch("DROP TABLE capture_submission_source_aliases;")
            .unwrap();
        let source_digest = "a".repeat(64);
        let snapshot_digest = "b".repeat(64);
        let source_artifact_id = "00000000-0000-4000-8000-000000000031";
        let operation_id = "00000000-0000-4000-8000-000000000032";
        connection
            .execute(
                "INSERT INTO pevcap_imports
                    (artifact_digest, artifact_path, ride_id, outcome, artifact_size,
                     record_count, location_count, imported_at_ms)
                 VALUES (?1, NULL, NULL, 'capture_only', 4, 1, 0, 55)",
                [&snapshot_digest],
            )
            .unwrap();
        let status = serde_json::json!({
            "operation_id": operation_id,
            "metadata": {
                "sha256": snapshot_digest,
                "provenance": {
                    "source_artifact_id": source_artifact_id,
                    "source_sha256": source_digest
                }
            }
        });
        connection
            .execute(
                "INSERT INTO capture_submissions
                    (source_artifact_id, operation_id, snapshot_digest, status_json)
                 VALUES (?1, ?2, ?3, ?4)",
                params![
                    source_artifact_id,
                    operation_id,
                    snapshot_digest,
                    status.to_string()
                ],
            )
            .unwrap();
        connection
            .execute_batch("PRAGMA user_version = 63;")
            .unwrap();

        migrate(&mut connection).unwrap();
        verify_current_schema(&connection).unwrap();

        let (version, status_count, snapshot_alias_count, source_alias_count): (
            i64,
            u64,
            u64,
            u64,
        ) = connection
            .query_row(
                "SELECT
                        (SELECT user_version FROM pragma_user_version),
                        (SELECT COUNT(*) FROM capture_submissions WHERE operation_id = ?1),
                        (SELECT COUNT(*) FROM capture_submission_source_aliases
                         WHERE artifact_digest = ?2 AND source_artifact_id = ?3),
                        (SELECT COUNT(*) FROM capture_submission_source_aliases
                         WHERE artifact_digest = ?4 AND source_artifact_id = ?3)",
                params![
                    operation_id,
                    snapshot_digest,
                    source_artifact_id,
                    source_digest
                ],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .unwrap();
        assert_eq!(version, CURRENT_SCHEMA_VERSION);
        assert_eq!(status_count, 1);
        assert_eq!(snapshot_alias_count, 1);
        assert_eq!(source_alias_count, 1);
    }

    #[test]
    fn schema_60_upgrade_waits_for_submission_schema_before_alias_backfill() {
        let mut connection = Connection::open_in_memory().unwrap();
        initialize_current_schema(&connection).unwrap();
        let digest = "c".repeat(64);
        connection
            .execute(
                "INSERT INTO rides
                    (id, source, state, created_at_ms, updated_at_ms, point_count, distance_mm)
                 VALUES ('ride-v60', 'pevcap_import', 'imported', 60, 65, 1, 10)",
                [],
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO pevcap_imports
                    (artifact_digest, artifact_path, ride_id, outcome, artifact_size,
                     record_count, location_count, imported_at_ms)
                 VALUES (?1, '/old/v60.jsonl', 'ride-v60', 'capture_only', 4, 1, 0, 65)",
                [&digest],
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO pevcap_captures
                    (artifact_digest, receipt_digest, encoding, artifact_size, written_bytes, next_sequence)
                 VALUES (?1, ?1, 'binary', 4, 4, 1)",
                [&digest],
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO pevcap_capture_chunks (artifact_digest, sequence, payload)
                 VALUES (?1, 0, X'01020304')",
                [&digest],
            )
            .unwrap();
        connection
            .execute_batch(
                "DROP TABLE capture_submission_source_aliases;
                 DROP TABLE capture_submission_reservations;
                 DROP TABLE capture_submissions;
                 PRAGMA user_version = 60;",
            )
            .unwrap();
        assert!(!table_exists(&connection, "capture_submission_source_aliases").unwrap());
        assert!(!table_exists(&connection, "capture_submissions").unwrap());

        migrate(&mut connection).unwrap();
        verify_current_schema(&connection).unwrap();

        let (version, ride_count, import_count, capture_bytes): (i64, u64, u64, Vec<u8>) =
            connection
                .query_row(
                    "SELECT
                        (SELECT user_version FROM pragma_user_version),
                        (SELECT COUNT(*) FROM rides WHERE id = 'ride-v60'),
                        (SELECT COUNT(*) FROM pevcap_imports WHERE artifact_digest = ?1),
                        (SELECT payload FROM pevcap_capture_chunks WHERE artifact_digest = ?1)",
                    [&digest],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
                )
                .unwrap();
        assert_eq!(version, CURRENT_SCHEMA_VERSION);
        assert_eq!(ride_count, 1);
        assert_eq!(import_count, 1);
        assert_eq!(capture_bytes, [1, 2, 3, 4]);
    }

    type BmsMigrationRow = (
        String,
        String,
        i64,
        i64,
        i64,
        i64,
        Option<i64>,
        Option<i64>,
        i64,
    );

    fn bms_rows(connection: &Connection) -> Vec<BmsMigrationRow> {
        let mut statement = connection
            .prepare(
                "SELECT device_identity, session_identifier, event_sequence, monotonic_ms,
                        wall_clock_ms, observation_index, pack_index, pack_observation_index,
                        millivolts
                 FROM bms_voltage_samples
                 ORDER BY device_identity, session_identifier, event_sequence, observation_index",
            )
            .unwrap();
        statement
            .query_map([], |row| {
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
            })
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    #[test]
    fn v61_bms_table_migrates_losslessly_through_compaction_and_reopen() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("v61-bms.sqlite");
        let expected = vec![
            (
                "device-a".to_owned(),
                "session-a".to_owned(),
                12,
                345,
                678,
                4,
                Some(2),
                Some(9),
                4_123,
            ),
            (
                "device-b".to_owned(),
                "session-b".to_owned(),
                13,
                346,
                679,
                5,
                None,
                None,
                3_987,
            ),
        ];
        {
            let mut connection = Connection::open(&path).unwrap();
            create_v61_bms_table(&connection);
            for row in &expected {
                connection
                    .execute(
                        "INSERT INTO bms_voltage_samples VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                        params![row.0, row.1, row.2, row.3, row.4, row.5, row.6, row.7, row.8],
                    )
                    .unwrap();
            }
            assert_eq!(
                connection
                    .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
                    .unwrap(),
                61
            );

            migrate(&mut connection).unwrap();
            verify_current_schema(&connection).unwrap();
            assert_eq!(bms_rows(&connection), expected);
            assert_eq!(
                connection
                    .query_row(
                        "SELECT COUNT(*) FROM bms_voltage_samples_legacy",
                        [],
                        |row| row.get::<_, i64>(0)
                    )
                    .unwrap(),
                2
            );

            assert_eq!(
                super::super::bms_voltage::normalize_legacy_batch(&mut connection, None).unwrap(),
                super::super::normalization::BatchState::Finished
            );
            assert_eq!(bms_rows(&connection), expected);
            assert_eq!(
                connection
                    .query_row(
                        "SELECT COUNT(*) FROM bms_voltage_samples_legacy",
                        [],
                        |row| row.get::<_, i64>(0)
                    )
                    .unwrap(),
                0
            );
            assert_eq!(
                connection
                    .query_row("SELECT COUNT(*) FROM bms_cell_samples", [], |row| row
                        .get::<_, i64>(0))
                    .unwrap(),
                2
            );
        }

        let mut reopened = Connection::open(path).unwrap();
        migrate(&mut reopened).unwrap();
        verify_current_schema(&reopened).unwrap();
        assert_eq!(bms_rows(&reopened), expected);
    }

    #[test]
    fn v61_bms_migration_rolls_back_rename_when_compact_schema_creation_fails() {
        let mut connection = Connection::open_in_memory().unwrap();
        create_v61_bms_table(&connection);
        connection
            .execute(
                "INSERT INTO bms_voltage_samples VALUES ('device', 'session', 1, 2, 3, 4, 5, 6, 4100)",
                [],
            )
            .unwrap();
        connection
            .execute_batch("CREATE TABLE bms_devices (collision INTEGER);")
            .unwrap();

        assert!(migrate(&mut connection).is_err());
        assert_eq!(
            connection
                .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
                .unwrap(),
            61
        );
        let kind: String = connection
            .query_row(
                "SELECT type FROM sqlite_schema WHERE name = 'bms_voltage_samples'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(kind, "table");
        assert_eq!(
            connection
                .query_row("SELECT COUNT(*) FROM bms_voltage_samples", [], |row| row
                    .get::<_, i64>(0))
                .unwrap(),
            1
        );
        assert!(!table_exists(&connection, "bms_voltage_samples_legacy").unwrap());
    }

    #[test]
    fn legacy_archive_path_repair_requeues_remaining_archives_once() {
        for remaining in [false, true] {
            let mut connection = Connection::open_in_memory().unwrap();
            initialize_current_schema(&connection).unwrap();
            let digest = "a".repeat(64);
            if remaining {
                connection.execute(
                    "INSERT INTO pevcap_imports VALUES (?1, '/old/container/ride.sqlite.pevcap-imports/archive.jsonl', NULL, 'capture_only', 4, 1, 0, 1)",
                    [&digest],
                ).unwrap();
            }
            connection.execute(
                "UPDATE storage_normalization_progress SET semantic_complete = 1, artifact_digest = ?1, artifact_complete = 1, compaction_complete = 1",
                [&digest],
            ).unwrap();
            connection.pragma_update(None, "user_version", 60).unwrap();
            migrate(&mut connection).unwrap();
            let state: (bool, Option<String>, bool, bool) = connection.query_row(
                "SELECT semantic_complete, artifact_digest, artifact_complete, compaction_complete FROM storage_normalization_progress", [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            ).unwrap();
            assert!(state.0, "completed semantic reconciliation is retained");
            assert_eq!(state.1, (!remaining).then_some(digest));
            assert_eq!(state.2, !remaining);
            assert_eq!(state.3, !remaining);
            connection
                .execute(
                    "UPDATE storage_normalization_progress SET artifact_complete = 1",
                    [],
                )
                .unwrap();
            migrate(&mut connection).unwrap();
            let complete: bool = connection
                .query_row(
                    "SELECT artifact_complete FROM storage_normalization_progress",
                    [],
                    |row| row.get(0),
                )
                .unwrap();
            assert!(
                complete,
                "opening the current schema does not keep restarting reconciliation"
            );
        }
    }

    #[test]
    fn current_schema_persists_per_ride_inactivity_evidence() {
        let connection = Connection::open_in_memory().unwrap();
        initialize_current_schema(&connection).unwrap();

        let table_exists: bool = connection
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type = 'table' AND name = 'ride_inactivity_evidence')",
                [],
                |row| row.get(0),
            )
            .unwrap();

        assert!(table_exists);
    }

    fn create_unconstrained_ride_inactivity_table(connection: &Connection) {
        connection
            .execute_batch(
                "CREATE TABLE ride_inactivity_evidence (
                    ride_id TEXT PRIMARY KEY NOT NULL REFERENCES rides(id) ON DELETE CASCADE,
                    presence_order INTEGER,
                    presence_observed_at_ms INTEGER,
                    app_inactive_since_ms INTEGER,
                    last_verified_device_seen_ms INTEGER
                );",
            )
            .unwrap();
    }

    #[test]
    fn current_schema_verification_rejects_missing_or_malformed_ride_inactivity_table() {
        let missing = Connection::open_in_memory().unwrap();
        initialize_current_schema(&missing).unwrap();
        missing
            .execute_batch("DROP TABLE ride_inactivity_evidence;")
            .unwrap();
        assert!(matches!(
            verify_current_schema(&missing),
            Err(StorageError::InvalidDatabaseIdentity)
        ));

        let wrong_columns = "CREATE TABLE ride_inactivity_evidence (
            ride_id TEXT PRIMARY KEY NOT NULL REFERENCES rides(id) ON DELETE CASCADE,
            other INTEGER
        );";
        let wrong_foreign_key = super::super::ride_inactivity::SCHEMA
            .replace("CREATE TABLE IF NOT EXISTS", "CREATE TABLE")
            .replace("ON DELETE CASCADE", "ON DELETE RESTRICT");
        for malformed_schema in [
            "CREATE TABLE ride_inactivity_evidence (
                ride_id TEXT PRIMARY KEY NOT NULL REFERENCES rides(id) ON DELETE CASCADE,
                presence_order INTEGER,
                presence_observed_at_ms INTEGER,
                app_inactive_since_ms INTEGER,
                last_verified_device_seen_ms INTEGER
            );"
            .to_owned(),
            wrong_columns.to_owned(),
            wrong_foreign_key,
        ] {
            let malformed = Connection::open_in_memory().unwrap();
            initialize_current_schema(&malformed).unwrap();
            malformed
                .execute_batch("DROP TABLE ride_inactivity_evidence;")
                .unwrap();
            malformed.execute_batch(&malformed_schema).unwrap();
            assert!(matches!(
                verify_current_schema(&malformed),
                Err(StorageError::InvalidDatabaseIdentity)
            ));
        }
    }

    #[test]
    fn v59_migration_adds_empty_inactivity_evidence_without_guessing_from_updated_at() {
        let mut connection = Connection::open_in_memory().unwrap();
        initialize_current_schema(&connection).unwrap();
        connection
            .execute(
                "INSERT INTO rides
                    (id, source, state, created_at_ms, updated_at_ms, point_count, distance_mm)
                 VALUES ('ride-v59', 'live', 'interrupted', 100, 900, 0, 0)",
                [],
            )
            .unwrap();
        connection
            .execute_batch("DROP TABLE ride_inactivity_evidence; PRAGMA user_version = 59;")
            .unwrap();

        migrate(&mut connection).unwrap();

        let (version, updated_at, evidence_count): (i64, i64, u64) = connection
            .query_row(
                "SELECT
                    (SELECT user_version FROM pragma_user_version),
                    updated_at_ms,
                    (SELECT COUNT(*) FROM ride_inactivity_evidence WHERE ride_id = rides.id)
                 FROM rides WHERE id = 'ride-v59'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();
        assert_eq!(version, CURRENT_SCHEMA_VERSION);
        assert_eq!(updated_at, 900);
        assert_eq!(evidence_count, 0);
    }

    #[test]
    fn inactivity_schema_migrations_reject_malformed_table_without_advancing_or_leaking_ddl() {
        for version in [57, 58, 59] {
            let mut connection = Connection::open_in_memory().unwrap();
            initialize_current_schema(&connection).unwrap();
            connection
                .execute(
                    "INSERT INTO rides
                        (id, source, state, created_at_ms, updated_at_ms, point_count, distance_mm)
                     VALUES ('ride-before-inactivity-migration', 'live', 'interrupted', 100, 900, 0, 0)",
                    [],
                )
                .unwrap();
            connection
                .execute_batch("DROP TABLE ride_inactivity_evidence;")
                .unwrap();
            create_unconstrained_ride_inactivity_table(&connection);
            if version == 57 {
                connection
                    .execute_batch("DROP TABLE storage_normalization_progress;")
                    .unwrap();
            }
            if version == 58 {
                connection
                    .execute_batch("DROP TABLE phone_drive_preferences;")
                    .unwrap();
            }
            connection.execute_batch(&schema_pragmas(version)).unwrap();

            assert!(matches!(
                migrate(&mut connection),
                Err(StorageError::InvalidDatabaseIdentity)
            ));
            assert_eq!(
                connection
                    .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
                    .unwrap(),
                version
            );
            if version == 57 {
                assert!(!table_exists(&connection, "storage_normalization_progress").unwrap());
            }
            if version == 58 {
                assert!(!table_exists(&connection, "phone_drive_preferences").unwrap());
            }
            assert_eq!(
                connection
                    .query_row(
                        "SELECT updated_at_ms FROM rides
                         WHERE id = 'ride-before-inactivity-migration'",
                        [],
                        |row| row.get::<_, i64>(0),
                    )
                    .unwrap(),
                900
            );
        }
    }

    fn v56_migration_fixture(with_conflicting_table: bool) -> Connection {
        let connection = Connection::open_in_memory().unwrap();
        initialize_current_schema(&connection).unwrap();
        connection
            .execute_batch(
                "DROP TABLE storage_normalization_progress;
                 DROP INDEX pevcap_imports_history;
                 DROP TABLE pevcap_imports;
                 CREATE TABLE pevcap_imports (
                     artifact_digest TEXT PRIMARY KEY NOT NULL CHECK (length(artifact_digest) = 64),
                     artifact_path TEXT NOT NULL CHECK (length(artifact_path) BETWEEN 1 AND 4096),
                     ride_id TEXT REFERENCES rides(id),
                     outcome TEXT NOT NULL CHECK (outcome IN ('ride_and_capture', 'capture_only')),
                     artifact_size INTEGER NOT NULL CHECK (artifact_size >= 0),
                     record_count INTEGER NOT NULL CHECK (record_count >= 0),
                     location_count INTEGER NOT NULL CHECK (location_count >= 0),
                     imported_at_ms INTEGER NOT NULL CHECK (imported_at_ms >= 0)
                 );
                 CREATE INDEX pevcap_imports_history
                     ON pevcap_imports(imported_at_ms DESC, artifact_digest DESC);",
            )
            .unwrap();
        if with_conflicting_table {
            connection
                .execute_batch("CREATE TABLE pevcap_imports_new (artifact_digest TEXT);")
                .unwrap();
        }
        connection.execute_batch(&schema_pragmas(56)).unwrap();
        connection
    }

    #[test]
    fn v55_upgrade_uses_the_historical_phone_schema_and_preserves_legacy_values() {
        let mut connection = v56_migration_fixture(false);
        connection
            .execute_batch(
                "ALTER TABLE phone_control_preferences RENAME TO phone_control_preferences_v56;
                 CREATE TABLE phone_control_preferences (
                     id INTEGER PRIMARY KEY NOT NULL CHECK (id = 1),
                     mode TEXT NOT NULL CHECK (mode IN ('disabled', 'buttons', 'area'))
                 );
                 INSERT INTO phone_control_preferences (id, mode)
                     SELECT id, 'area' FROM phone_control_preferences_v56 WHERE id = 1;
                 DROP TABLE phone_control_preferences_v56;
                 DROP TABLE phone_drive_preferences;
                 PRAGMA application_id = 1129665615;
                 PRAGMA user_version = 55;",
            )
            .unwrap();

        migrate(&mut connection).unwrap();
        verify_current_schema(&connection).unwrap();
        assert_eq!(
            connection
                .query_row(
                    "SELECT mode, throttle_milliamps, brake_milliamps
                       FROM phone_control_preferences WHERE id = 1",
                    [],
                    |row| Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, i64>(2)?
                    )),
                )
                .unwrap(),
            ("area".to_owned(), 3_000, 3_000)
        );
        assert_eq!(
            connection
                .query_row("SELECT COUNT(*) FROM phone_drive_preferences", [], |row| {
                    row.get::<_, u64>(0)
                },)
                .unwrap(),
            0,
            "legacy global mode must remain unassigned to every device"
        );
    }

    fn insert_v56_import_fixture(connection: &Connection, digest: &str) {
        connection
            .execute(
                "INSERT INTO rides (id, source, state, created_at_ms, updated_at_ms, point_count, distance_mm)
                 VALUES ('ride-one', 'pevcap_import', 'imported', 50, 55, 1, 10)",
                [],
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO pevcap_imports
                    (artifact_digest, artifact_path, ride_id, outcome, artifact_size,
                     record_count, location_count, imported_at_ms)
                 VALUES (?1, '/old/managed.jsonl', 'ride-one', 'ride_and_capture', 123, 4, 1, 55)",
                [digest],
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO pevcap_captures
                    (artifact_digest, receipt_digest, encoding, artifact_size, written_bytes, next_sequence)
                 VALUES (?1, ?1, 'binary', 4, 4, 1)",
                [digest],
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO pevcap_capture_chunks (artifact_digest, sequence, payload)
                 VALUES (?1, 0, X'01020304')",
                [digest],
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO pevcap_recordings
                    (artifact_id, artifact_digest, origin, platform_identifier, started_at_ms)
                 VALUES ('recording-one', ?1, 'manual', 'platform-one', 55)",
                [digest],
            )
            .unwrap();
        let source_id = "a".repeat(36);
        let operation_id = "b".repeat(36);
        let status = format!(
            "{{\"operation_id\":\"{operation_id}\",\"metadata\":{{\"sha256\":\"{digest}\",\"provenance\":{{\"source_artifact_id\":\"{source_id}\"}}}}}}"
        );
        connection
            .execute(
                "INSERT INTO capture_submissions
                    (source_artifact_id, operation_id, snapshot_digest, status_json)
                 VALUES (?1, ?2, ?3, ?4)",
                (&source_id, &operation_id, digest, &status),
            )
            .unwrap();
    }

    #[test]
    fn schema_v58_makes_legacy_artifact_path_nullable_and_preserves_receipts() {
        let mut connection = Connection::open_in_memory().unwrap();
        initialize_current_schema(&connection).unwrap();
        connection
            .execute_batch(
                "DROP TABLE storage_normalization_progress;
                 DROP INDEX pevcap_imports_history;
                 DROP TABLE pevcap_imports;
                 CREATE TABLE pevcap_imports (
                     artifact_digest TEXT PRIMARY KEY NOT NULL CHECK (length(artifact_digest) = 64),
                     artifact_path TEXT NOT NULL CHECK (length(artifact_path) BETWEEN 1 AND 4096),
                     ride_id TEXT REFERENCES rides(id),
                     outcome TEXT NOT NULL CHECK (outcome IN ('ride_and_capture', 'capture_only')),
                     artifact_size INTEGER NOT NULL CHECK (artifact_size >= 0),
                     record_count INTEGER NOT NULL CHECK (record_count >= 0),
                     location_count INTEGER NOT NULL CHECK (location_count >= 0),
                     imported_at_ms INTEGER NOT NULL CHECK (imported_at_ms >= 0)
                 );
                 CREATE INDEX pevcap_imports_history
                     ON pevcap_imports(imported_at_ms DESC, artifact_digest DESC);",
            )
            .unwrap();
        assert!(
            connection
                .query_row("SELECT \"notnull\" FROM pragma_table_info('pevcap_imports') WHERE name = 'artifact_path'", [], |row| row.get::<_, bool>(0))
                .unwrap()
        );
        let digest = "a".repeat(64);
        insert_v56_import_fixture(&connection, &digest);
        connection.execute_batch(&schema_pragmas(56)).unwrap();

        migrate(&mut connection).unwrap();

        let (path, ride_id, imported_at, version): (Option<String>, Option<String>, u64, i64) =
            connection
                .query_row(
                    "SELECT artifact_path, ride_id, imported_at_ms,
                        (SELECT user_version FROM pragma_user_version)
                 FROM pevcap_imports WHERE artifact_digest = ?1",
                    [&digest],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
                )
                .unwrap();
        assert_eq!(path.as_deref(), Some("/old/managed.jsonl"));
        assert_eq!(ride_id.as_deref(), Some("ride-one"));
        assert_eq!(imported_at, 55);
        assert_eq!(version, CURRENT_SCHEMA_VERSION);
        let progress_rows: u64 = connection
            .query_row(
                "SELECT COUNT(*) FROM storage_normalization_progress WHERE singleton = 1",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(progress_rows, 1);
        let (chunk, recording_count, submission_count): (Vec<u8>, u64, u64) = connection
            .query_row(
                "SELECT
                    (SELECT payload FROM pevcap_capture_chunks WHERE artifact_digest = ?1),
                    (SELECT COUNT(*) FROM pevcap_recordings WHERE artifact_digest = ?1),
                    (SELECT COUNT(*) FROM capture_submissions WHERE snapshot_digest = ?1)",
                [&digest],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();
        assert_eq!(chunk, [1, 2, 3, 4]);
        assert_eq!(recording_count, 1);
        assert_eq!(submission_count, 1);
        assert_eq!(
            connection
                .query_row("PRAGMA index_list(pevcap_imports)", [], |row| row
                    .get::<_, String>(1))
                .unwrap(),
            "pevcap_imports_history"
        );
        connection
            .execute(
                "INSERT INTO pevcap_imports
                    (artifact_digest, artifact_path, ride_id, outcome, artifact_size,
                     record_count, location_count, imported_at_ms)
                 VALUES (?1, NULL, NULL, 'capture_only', 0, 0, 0, 56)",
                ["b".repeat(64)],
            )
            .unwrap();
        let violations: u64 = connection
            .query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(violations, 0);
        verify_current_schema(&connection).unwrap();
    }

    #[test]
    fn failed_v56_migration_rolls_back_and_restores_foreign_keys() {
        let mut connection = Connection::open_in_memory().unwrap();
        initialize_current_schema(&connection).unwrap();
        connection
            .execute_batch(
                "ALTER TABLE pevcap_imports RENAME TO pevcap_imports_v57;
                 DROP INDEX pevcap_imports_history;
                 CREATE TABLE pevcap_imports (
                     artifact_digest TEXT PRIMARY KEY NOT NULL CHECK (length(artifact_digest) = 64),
                     artifact_path TEXT NOT NULL,
                     ride_id TEXT REFERENCES rides(id),
                     outcome TEXT NOT NULL,
                     artifact_size INTEGER NOT NULL,
                     record_count INTEGER NOT NULL,
                     location_count INTEGER NOT NULL,
                     imported_at_ms INTEGER NOT NULL
                 );
                 INSERT INTO pevcap_imports SELECT * FROM pevcap_imports_v57;
                 DROP TABLE pevcap_imports_v57;
                 CREATE INDEX pevcap_imports_history
                     ON pevcap_imports(imported_at_ms DESC, artifact_digest DESC);
                 CREATE TABLE pevcap_imports_new (artifact_digest TEXT);",
            )
            .unwrap();
        connection.execute_batch(&schema_pragmas(56)).unwrap();

        assert!(migrate_v56_to_current(&mut connection).is_err());

        let version: i64 = connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        let foreign_keys: bool = connection
            .pragma_query_value(None, "foreign_keys", |row| row.get(0))
            .unwrap();
        let table_exists: bool = connection
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'pevcap_imports')",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(version, 56);
        assert!(foreign_keys);
        assert!(table_exists);
    }

    #[test]
    fn v56_migration_error_is_not_masked_by_foreign_key_restore_failure() {
        use rusqlite::hooks::{AuthAction, AuthContext, Authorization};
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        };

        let mut connection = v56_migration_fixture(true);
        let restore_attempts = Arc::new(AtomicUsize::new(0));
        let observed = Arc::clone(&restore_attempts);
        connection
            .authorizer(Some(move |context: AuthContext<'_>| match context.action {
                AuthAction::Pragma {
                    pragma_name: "foreign_keys",
                    pragma_value: Some("ON"),
                } => {
                    observed.fetch_add(1, Ordering::SeqCst);
                    Authorization::Deny
                }
                _ => Authorization::Allow,
            }))
            .unwrap();

        let error = migrate_v56_to_current(&mut connection).unwrap_err();
        assert_eq!(restore_attempts.load(Ordering::SeqCst), 1);
        assert!(
            error
                .to_string()
                .contains("pevcap_imports_new already exists"),
            "the migration failure should remain primary, got {error:?}"
        );
    }

    #[test]
    fn successful_v56_migration_reports_foreign_key_restore_failure() {
        use rusqlite::hooks::{AuthAction, AuthContext, Authorization};
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        };

        let mut connection = v56_migration_fixture(false);
        let restore_attempts = Arc::new(AtomicUsize::new(0));
        let observed = Arc::clone(&restore_attempts);
        connection
            .authorizer(Some(move |context: AuthContext<'_>| match context.action {
                AuthAction::Pragma {
                    pragma_name: "foreign_keys",
                    pragma_value: Some("ON"),
                } => {
                    observed.fetch_add(1, Ordering::SeqCst);
                    Authorization::Deny
                }
                _ => Authorization::Allow,
            }))
            .unwrap();

        let error = migrate_v56_to_current(&mut connection).unwrap_err();
        assert_eq!(restore_attempts.load(Ordering::SeqCst), 1);
        assert!(error.to_string().contains("not authorized"), "{error:?}");
        assert_eq!(
            connection
                .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
                .unwrap(),
            57
        );
    }

    #[test]
    fn classification_migration_rejects_incompatible_existing_table_without_advancing() {
        let mut connection = Connection::open_in_memory().unwrap();
        initialize_current_schema(&connection).unwrap();
        connection.execute_batch(
            "DROP TABLE device_vesc_drivetrains;
             DROP TABLE device_vehicle_classifications;
             CREATE TABLE device_vehicle_classifications (
                platform_identifier TEXT PRIMARY KEY NOT NULL,
                kind INTEGER NOT NULL, provenance TEXT NOT NULL, updated_at_ms INTEGER NOT NULL
             );
             INSERT INTO device_vehicle_classifications VALUES ('controller-a',7,'user_provided',17);
             PRAGMA user_version = 50;",
        ).unwrap();
        let schema: String = connection
            .query_row(
                "SELECT sql FROM sqlite_master WHERE name='device_vehicle_classifications'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(matches!(
            migrate_v50_to_v51(&mut connection),
            Err(StorageError::InvalidDatabaseIdentity)
        ));
        assert_eq!(
            connection
                .pragma_query_value(None, "user_version", |row| row.get::<_, u32>(0))
                .unwrap(),
            50
        );
        assert_eq!(
            connection
                .query_row(
                    "SELECT sql FROM sqlite_master WHERE name='device_vehicle_classifications'",
                    [],
                    |row| row.get::<_, String>(0),
                )
                .unwrap(),
            schema
        );
        assert_eq!(connection.query_row(
            "SELECT kind,provenance,updated_at_ms FROM device_vehicle_classifications WHERE platform_identifier='controller-a'",
            [], |row| Ok((row.get::<_, i64>(0)?,row.get::<_, String>(1)?,row.get::<_, i64>(2)?)),
        ).unwrap(), (7, "user_provided".to_owned(), 17));
    }

    #[test]
    fn drivetrain_migration_rejects_incompatible_existing_table_without_advancing() {
        let mut connection = Connection::open_in_memory().unwrap();
        initialize_current_schema(&connection).unwrap();
        connection
            .execute_batch(
                "DROP TABLE device_vesc_drivetrains;
             CREATE TABLE device_vesc_drivetrains (
                platform_identifier TEXT PRIMARY KEY NOT NULL,
                diameter_micrometres TEXT NOT NULL, pole_pairs INTEGER NOT NULL,
                ratio_milli INTEGER NOT NULL, updated_at_ms INTEGER NOT NULL
             );
             INSERT INTO device_vesc_drivetrains VALUES ('controller-a','90000',7,2500,17);
             PRAGMA user_version = 51;",
            )
            .unwrap();
        let schema: String = connection
            .query_row(
                "SELECT sql FROM sqlite_master WHERE name='device_vesc_drivetrains'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(matches!(
            migrate_v51_to_v52(&mut connection),
            Err(StorageError::InvalidDatabaseIdentity)
        ));
        assert_eq!(
            connection
                .pragma_query_value(None, "user_version", |row| row.get::<_, u32>(0))
                .unwrap(),
            51
        );
        assert_eq!(
            connection
                .query_row(
                    "SELECT sql FROM sqlite_master WHERE name='device_vesc_drivetrains'",
                    [],
                    |row| row.get::<_, String>(0),
                )
                .unwrap(),
            schema
        );
        assert_eq!(connection.query_row(
            "SELECT diameter_micrometres,pole_pairs,ratio_milli,updated_at_ms FROM device_vesc_drivetrains WHERE platform_identifier='controller-a'",
            [], |row| Ok((row.get::<_, String>(0)?,row.get::<_, u8>(1)?,row.get::<_, u32>(2)?,row.get::<_, i64>(3)?)),
        ).unwrap(), ("90000".to_owned(), 7, 2500, 17));
    }

    #[test]
    fn drivetrain_revision_upgrade_preserves_existing_receipts_from_older_version_paths() {
        for version in [48, 49, 50, 51, 52, 53] {
            let mut connection = Connection::open_in_memory().unwrap();
            initialize_current_schema(&connection).unwrap();
            connection
                .execute(
                    "INSERT INTO device_vesc_drivetrains
                     (platform_identifier,diameter_micrometres,pole_pairs,ratio_milli,updated_at_ms,revision)
                     VALUES ('controller-a',90000,7,2500,17,7)",
                    [],
                )
                .unwrap();
            // Migration fixtures and compatible newer table shapes may retain a valid
            // revision column while their overall database version is still older.
            connection
                .pragma_update(None, "user_version", version)
                .unwrap();

            migrate(&mut connection).unwrap();

            verify_current_schema(&connection).unwrap();
            assert_eq!(
                connection
                    .query_row(
                        "SELECT diameter_micrometres,pole_pairs,ratio_milli,updated_at_ms,revision
                         FROM device_vesc_drivetrains WHERE platform_identifier='controller-a'",
                        [],
                        |row| {
                            Ok((
                                row.get::<_, u32>(0)?,
                                row.get::<_, u8>(1)?,
                                row.get::<_, u32>(2)?,
                                row.get::<_, u64>(3)?,
                                row.get::<_, u64>(4)?,
                            ))
                        },
                    )
                    .unwrap(),
                (90_000, 7, 2_500, 17, 7)
            );
            assert_eq!(
                connection
                    .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
                    .unwrap(),
                CURRENT_SCHEMA_VERSION
            );
        }
    }

    #[test]
    fn drivetrain_revision_upgrade_rejects_malformed_existing_column_without_advancing() {
        let mut connection = Connection::open_in_memory().unwrap();
        initialize_current_schema(&connection).unwrap();
        connection
            .execute_batch("DROP TABLE device_vesc_drivetrains;")
            .unwrap();
        connection
            .execute_batch(super::super::device_drivetrain::SCHEMA_V51)
            .unwrap();
        connection
            .execute_batch(
                "ALTER TABLE device_vesc_drivetrains ADD COLUMN revision TEXT NOT NULL DEFAULT '7';
                 INSERT INTO device_vesc_drivetrains
                 (platform_identifier,diameter_micrometres,pole_pairs,ratio_milli,updated_at_ms)
                 VALUES ('controller-a',90000,7,2500,17);
                 PRAGMA user_version=52;",
            )
            .unwrap();

        assert!(matches!(
            migrate(&mut connection),
            Err(StorageError::InvalidDatabaseIdentity)
        ));

        assert_eq!(
            connection
                .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
                .unwrap(),
            52
        );
        assert_eq!(
            connection
                .query_row(
                    "SELECT revision FROM device_vesc_drivetrains WHERE platform_identifier='controller-a'",
                    [],
                    |row| row.get::<_, String>(0),
                )
                .unwrap(),
            "7"
        );
    }

    #[test]
    fn diagnostic_consent_migration_rejects_unowned_database_without_mutation() {
        for version in [45, 46, 47] {
            for identity in [0, 0x1234] {
                let mut connection = Connection::open_in_memory().unwrap();
                connection.execute_batch("CREATE TABLE unrelated(value TEXT); INSERT INTO unrelated VALUES ('preserve');").unwrap();
                connection
                    .pragma_update(None, "user_version", version)
                    .unwrap();
                connection
                    .pragma_update(None, "application_id", identity)
                    .unwrap();
                assert!(matches!(
                    migrate(&mut connection),
                    Err(StorageError::InvalidDatabaseIdentity)
                ));
                assert_eq!(
                    connection
                        .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
                        .unwrap(),
                    version
                );
                assert_eq!(
                    connection
                        .pragma_query_value(None, "application_id", |row| row.get::<_, i64>(0))
                        .unwrap(),
                    identity
                );
                assert!(!table_exists(&connection, "diagnostic_recording_preferences").unwrap());
                assert!(!table_exists(&connection, "charging_sync_state").unwrap());
                assert_eq!(
                    connection
                        .query_row("SELECT value FROM unrelated", [], |row| row
                            .get::<_, String>(0))
                        .unwrap(),
                    "preserve"
                );
            }
        }
    }

    fn diagnostic_migration_fixture(version: i64) -> Connection {
        let connection = Connection::open_in_memory().unwrap();
        initialize_current_schema(&connection).unwrap();
        connection
            .execute_batch(
                "DROP TABLE diagnostic_recording_preferences;
            INSERT INTO ride_recording_preferences(id,autostart_enabled) VALUES(1,0);
            UPDATE charging_sync_state SET cursor=314,last_refreshed_at_ms=123;",
            )
            .unwrap();
        if version == 45 {
            connection
                .execute_batch(
                    "ALTER TABLE charging_sync_state DROP COLUMN account_state;
                ALTER TABLE charging_sync_state DROP COLUMN account_deleted_at_ms;",
                )
                .unwrap();
        } else {
            connection.execute_batch("UPDATE charging_sync_state SET account_state='deleted',account_deleted_at_ms=77;").unwrap();
        }
        if version <= 46 {
            // Published v45/v46 databases can lack these columns. The existing v47
            // repair must still run before the new consent-only migration advances.
            for column in [
                "elapsed_time_ms",
                "elapsed_time_anchor_ms",
                "elapsed_time_running",
                "elapsed_time_partial",
                "last_recorded_point_elapsed_time_ms",
                "last_recorded_point_elapsed_partial",
            ] {
                connection
                    .execute_batch(&format!("ALTER TABLE rides DROP COLUMN {column};"))
                    .unwrap();
            }
        }
        connection
            .pragma_update(None, "user_version", version)
            .unwrap();
        connection
    }
    #[test]
    fn diagnostic_consent_migration_defaults_off_without_changing_existing_preferences() {
        for version in [45, 46, 47] {
            let mut connection = diagnostic_migration_fixture(version);
            migrate(&mut connection).unwrap();
            verify_current_schema(&connection).unwrap();
            assert_eq!(
                connection
                    .query_row(
                        "SELECT COUNT(*) FROM diagnostic_recording_preferences",
                        [],
                        |row| row.get::<_, u64>(0)
                    )
                    .unwrap(),
                0
            );
            assert!(
                !connection
                    .query_row(
                        "SELECT autostart_enabled FROM ride_recording_preferences WHERE id=1",
                        [],
                        |row| row.get::<_, bool>(0)
                    )
                    .unwrap()
            );
            let state=connection.query_row("SELECT cursor,last_refreshed_at_ms,account_state,account_deleted_at_ms FROM charging_sync_state WHERE singleton=1",[],|row|Ok((row.get::<_,i64>(0)?,row.get::<_,Option<i64>>(1)?,row.get::<_,String>(2)?,row.get::<_,Option<i64>>(3)?))).unwrap();
            assert_eq!(
                state,
                (
                    314,
                    Some(123),
                    if version == 45 {
                        "active".to_owned()
                    } else {
                        "deleted".to_owned()
                    },
                    if version == 45 { None } else { Some(77) }
                )
            );
            for column in [
                "elapsed_time_ms",
                "elapsed_time_anchor_ms",
                "elapsed_time_running",
                "elapsed_time_partial",
                "last_recorded_point_elapsed_time_ms",
                "last_recorded_point_elapsed_partial",
            ] {
                assert!(table_has_column(&connection, "rides", column).unwrap());
            }
            assert_eq!(
                connection
                    .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
                    .unwrap(),
                CURRENT_SCHEMA_VERSION
            );
        }
    }

    const CAPTURE_SCHEMA_V36: &str = "
        CREATE TABLE IF NOT EXISTS live_capture_sessions (
            capture_id TEXT PRIMARY KEY NOT NULL CHECK (length(capture_id) = 36),
            state TEXT NOT NULL CHECK (state IN ('active', 'finished', 'interrupted')),
            integrity TEXT NOT NULL CHECK (integrity IN ('complete', 'incomplete', 'unknown')),
            dropped_messages INTEGER NOT NULL DEFAULT 0 CHECK (dropped_messages >= 0),
            header_json BLOB NOT NULL CHECK (length(header_json) BETWEEN 1 AND 65536),
            started_at_ms INTEGER NOT NULL CHECK (started_at_ms >= 0),
            finished_at_ms INTEGER CHECK (finished_at_ms IS NULL OR finished_at_ms >= started_at_ms),
            next_sequence INTEGER NOT NULL DEFAULT 0 CHECK (next_sequence >= 0),
            stored_bytes INTEGER NOT NULL CHECK (stored_bytes BETWEEN 1 AND 536870912),
            CHECK ((state = 'finished') = (finished_at_ms IS NOT NULL)),
            CHECK ((integrity = 'complete' AND dropped_messages = 0)
                OR (integrity = 'incomplete' AND dropped_messages > 0)
                OR integrity = 'unknown')
        );
        CREATE TABLE IF NOT EXISTS live_capture_events (
            capture_id TEXT NOT NULL REFERENCES live_capture_sessions(capture_id) ON DELETE CASCADE,
            sequence INTEGER NOT NULL CHECK (sequence >= 0),
            event_kind TEXT NOT NULL CHECK (event_kind IN
                ('link_up', 'link_down', 'write', 'notification', 'location', 'music', 'metadata')),
            receipt_monotonic_ms INTEGER NOT NULL CHECK (receipt_monotonic_ms >= 0),
            source_monotonic_offset_ms INTEGER,
            source_wall_clock_unix_ms INTEGER CHECK
                (source_wall_clock_unix_ms IS NULL OR source_wall_clock_unix_ms >= 0),
            payload BLOB NOT NULL CHECK (length(payload) BETWEEN 1 AND 65536),
            PRIMARY KEY (capture_id, sequence)
        ) WITHOUT ROWID;
    ";

    fn initialize_capture_schema_v36(connection: &Connection) {
        create_current_schema(connection).unwrap();
        for schema in [
            CAPTURE_SCHEMA_V36,
            super::super::live_capture::LOCATION_SCHEMA,
            super::super::live_capture::BLE_SCHEMA,
            super::super::live_capture::BLE_RAW_TELEMETRY_SCHEMA,
            super::super::live_capture::BLE_SEMANTIC_TELEMETRY_SCHEMA,
        ] {
            connection.execute_batch(schema).unwrap();
        }
        connection.execute_batch(&schema_pragmas(36)).unwrap();
    }

    fn capture_rows_without_encoding(
        connection: &Connection,
    ) -> Vec<Vec<Vec<rusqlite::types::Value>>> {
        let mut rows = capture_rows(connection);
        // Compare the original schema fields; provenance is a nullable metadata addition.
        for session in &mut rows[0] {
            session.truncate(9);
        }
        if table_has_column(connection, "live_capture_events", "payload_encoding").unwrap() {
            for event in &mut rows[1] {
                event.truncate(7);
            }
        }
        rows
    }

    fn assert_payload_encoding_constraints(connection: &Connection) {
        for (encoding, original_bytes) in [
            ("2", "NULL"),
            ("NULL", "NULL"),
            ("1", "NULL"),
            ("0", "1"),
            ("1", "0"),
            ("1", "65537"),
            ("1", "4"),
            ("1", "3"),
            ("1", "5.5"),
        ] {
            for statement in [
                format!(
                    "UPDATE live_capture_events SET payload_encoding = {encoding},
                         payload_original_bytes = {original_bytes} WHERE sequence = 0"
                ),
                format!(
                    "INSERT INTO live_capture_events
                         (capture_id, sequence, event_kind, receipt_monotonic_ms, payload,
                          payload_encoding, payload_original_bytes)
                     SELECT capture_id, 99, event_kind, receipt_monotonic_ms, payload,
                            {encoding}, {original_bytes}
                     FROM live_capture_events WHERE sequence = 0"
                ),
            ] {
                assert_eq!(
                    connection
                        .execute_batch(&statement)
                        .unwrap_err()
                        .sqlite_error_code(),
                    Some(rusqlite::ErrorCode::ConstraintViolation),
                    "must reject {statement}"
                );
            }
        }
        connection.execute_batch(
            "UPDATE live_capture_events SET payload_encoding = 1, payload_original_bytes = 5 WHERE sequence = 0;"
        ).unwrap();
        assert_eq!(
            connection
                .execute_batch(
                    "UPDATE live_capture_events SET payload = X'0001020304' WHERE sequence = 0;"
                )
                .unwrap_err()
                .sqlite_error_code(),
            Some(rusqlite::ErrorCode::ConstraintViolation)
        );
        connection.execute_batch(
            "UPDATE live_capture_events SET payload_encoding = 0, payload_original_bytes = NULL WHERE sequence = 0;"
        ).unwrap();
    }

    #[test]
    fn payload_encoding_metadata_migration_preserves_existing_capture_values() {
        // Older direct-to-current routes share the same metadata ensure boundary.
        for version in [31, 32, 33, 34, 35, 36] {
            let directory = tempfile::tempdir().unwrap();
            let path = directory.path().join("capture.sqlite");
            let mut connection = Connection::open(&path).unwrap();
            connection
                .pragma_update(None, "foreign_keys", "ON")
                .unwrap();
            initialize_capture_schema_v36(&connection);
            populate_indexed_capture(&connection);
            connection
                .pragma_update(None, "user_version", version)
                .unwrap();
            let before = capture_rows_without_encoding(&connection);

            migrate(&mut connection).unwrap();

            assert!(
                table_has_column(&connection, "live_capture_events", "payload_encoding").unwrap()
            );
            assert!(
                table_has_column(&connection, "live_capture_events", "payload_original_bytes")
                    .unwrap()
            );
            assert_eq!(capture_rows_without_encoding(&connection), before);
            let metadata: Vec<(i64, Option<i64>)> = connection.prepare(
                "SELECT payload_encoding, payload_original_bytes FROM live_capture_events ORDER BY sequence"
            ).unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().collect::<Result<_, _>>().unwrap();
            assert_eq!(metadata, [(0, None), (0, None)]);
            assert_payload_encoding_constraints(&connection);
            assert_capture_constraints(&mut connection);
            assert_eq!(capture_rows_without_encoding(&connection), before);
            assert_eq!(
                connection
                    .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
                    .unwrap(),
                CURRENT_SCHEMA_VERSION
            );
            drop(connection);
            let mut reopened = Connection::open(&path).unwrap();
            reopened.pragma_update(None, "foreign_keys", "ON").unwrap();
            migrate(&mut reopened).unwrap();
            verify_current_schema(&reopened).unwrap();
            assert_eq!(capture_rows_without_encoding(&reopened), before);
            assert_payload_encoding_constraints(&reopened);
        }
    }

    #[test]
    fn location_observation_clock_migration_preserves_rows_without_a_scan() {
        use rusqlite::hooks::{AuthAction, AuthContext, Authorization};
        let mut connection = old_location_clock_fixture();
        let before: Vec<rusqlite::types::Value> = connection
            .query_row("SELECT * FROM rides", [], |row| {
                (0..row.as_ref().column_count())
                    .map(|i| row.get(i))
                    .collect()
            })
            .unwrap();
        let changes = connection.total_changes();
        connection
            .authorizer(Some(|context: AuthContext<'_>| match context.action {
                AuthAction::Read {
                    table_name: "rides" | "pragma_quick_check",
                    ..
                }
                | AuthAction::Pragma {
                    pragma_name: "quick_check",
                    ..
                } => Authorization::Deny,
                _ => Authorization::Allow,
            }))
            .expect("SQLite authorizer hook installs");
        migrate(&mut connection).unwrap();
        connection
            .authorizer(None::<fn(AuthContext<'_>) -> Authorization>)
            .expect("SQLite authorizer hook installs");
        let after: Vec<rusqlite::types::Value> = connection
            .query_row("SELECT * FROM rides", [], |row| {
                (0..row.as_ref().column_count())
                    .map(|i| row.get(i))
                    .collect()
            })
            .unwrap();
        assert_eq!(&after[..before.len()], before.as_slice());
        assert_eq!(
            &after[before.len()..],
            [rusqlite::types::Value::Null, rusqlite::types::Value::Null]
        );
        assert_eq!(connection.total_changes(), changes);
        assert_eq!(
            connection
                .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
                .unwrap(),
            CURRENT_SCHEMA_VERSION
        );
    }

    #[test]
    fn location_observation_clock_migration_rolls_back_both_columns() {
        use rusqlite::hooks::{AuthAction, AuthContext, Authorization};
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        };
        let mut connection = old_location_clock_fixture();
        let attempts = Arc::new(AtomicUsize::new(0));
        let observed = Arc::clone(&attempts);
        connection
            .authorizer(Some(move |context: AuthContext<'_>| match context.action {
                AuthAction::AlterTable {
                    table_name: "rides",
                    ..
                } if observed.fetch_add(1, Ordering::SeqCst) == 1 => Authorization::Deny,
                _ => Authorization::Allow,
            }))
            .expect("SQLite authorizer hook installs");
        assert!(migrate(&mut connection).is_err());
        connection
            .authorizer(None::<fn(AuthContext<'_>) -> Authorization>)
            .expect("SQLite authorizer hook installs");
        assert_eq!(attempts.load(Ordering::SeqCst), 2);
        assert!(
            !table_has_column(&connection, "rides", "last_location_observed_monotonic_ms").unwrap()
        );
        assert!(
            !table_has_column(&connection, "rides", "last_location_observed_wall_clock_ms")
                .unwrap()
        );
        assert_eq!(
            connection
                .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
                .unwrap(),
            37
        );
        migrate(&mut connection).unwrap();
        assert!(
            table_has_column(&connection, "rides", "last_location_observed_monotonic_ms").unwrap()
        );
        assert!(
            table_has_column(&connection, "rides", "last_location_observed_wall_clock_ms").unwrap()
        );
    }

    fn old_location_clock_fixture() -> Connection {
        let connection = Connection::open_in_memory().unwrap();
        initialize_current_schema(&connection).unwrap();
        for column in [
            "last_location_observed_monotonic_ms",
            "last_location_observed_wall_clock_ms",
        ] {
            if table_has_column(&connection, "rides", column).unwrap() {
                connection
                    .execute_batch(&format!("ALTER TABLE rides DROP COLUMN {column};"))
                    .unwrap();
            }
        }
        connection.execute_batch("INSERT INTO rides (id, source, state, created_at_ms, updated_at_ms, monotonic_created_at_ms, monotonic_last_event_ms, point_count, distance_mm) VALUES ('00000000-0000-0000-0000-000000000001', 'live', 'active', 100, 200, 10, 100, 0, 0); PRAGMA user_version = 37;").unwrap();
        connection
    }

    #[test]
    fn v40_checkpoint_migration_is_nullable_and_survives_reopen() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("ride-checkpoint-v40.sqlite");
        let connection = Connection::open(&path).unwrap();
        initialize_current_schema(&connection).unwrap();
        connection
            .execute(
                "INSERT INTO rides
                    (id, source, state, created_at_ms, updated_at_ms, point_count, distance_mm)
                 VALUES ('00000000-0000-0000-0000-000000000001', 'live', 'saved', 1, 1, 0, 0)",
                [],
            )
            .unwrap();
        connection
            .execute_batch(
                "ALTER TABLE rides DROP COLUMN last_recorded_point_duration_ms;
                 PRAGMA user_version = 40;",
            )
            .unwrap();
        drop(connection);

        let mut connection = Connection::open(&path).unwrap();
        migrate(&mut connection).unwrap();
        verify_current_schema(&connection).unwrap();
        let checkpoint: Option<i64> = connection
            .query_row(
                "SELECT last_recorded_point_duration_ms FROM rides LIMIT 1",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(checkpoint, None);
        assert_eq!(
            connection
                .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
                .unwrap(),
            CURRENT_SCHEMA_VERSION
        );
        drop(connection);

        let mut reopened = Connection::open(path).unwrap();
        migrate(&mut reopened).unwrap();
        verify_current_schema(&reopened).unwrap();
        assert_eq!(
            reopened
                .query_row(
                    "SELECT last_recorded_point_duration_ms FROM rides LIMIT 1",
                    [],
                    |row| row.get::<_, Option<i64>>(0),
                )
                .unwrap(),
            None
        );
    }

    #[test]
    fn current_schema_verification_rejects_missing_or_malformed_checkpoint_column() {
        let missing = Connection::open_in_memory().unwrap();
        missing
            .execute_batch("CREATE TABLE rides (id TEXT);")
            .unwrap();
        assert!(matches!(
            verify_last_recorded_point_duration_schema(&missing),
            Err(StorageError::InvalidDatabaseIdentity)
        ));

        for column_definition in ["TEXT", "INTEGER NOT NULL"] {
            let connection = Connection::open_in_memory().unwrap();
            connection
                .execute_batch(&format!(
                    "CREATE TABLE rides (last_recorded_point_duration_ms {column_definition});"
                ))
                .unwrap();
            assert!(matches!(
                verify_last_recorded_point_duration_schema(&connection),
                Err(StorageError::InvalidDatabaseIdentity)
            ));
        }

        let connection = Connection::open_in_memory().unwrap();
        initialize_current_schema(&connection).unwrap();
        connection
            .execute_batch("ALTER TABLE rides DROP COLUMN last_recorded_point_duration_ms;")
            .unwrap();
        assert!(matches!(
            verify_current_schema(&connection),
            Err(StorageError::InvalidDatabaseIdentity)
        ));
    }

    #[test]
    fn payload_encoding_metadata_migration_does_not_scan_existing_events() {
        use rusqlite::hooks::{AuthAction, AuthContext, Authorization};
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        };
        let mut connection = Connection::open_in_memory().unwrap();
        initialize_capture_schema_v36(&connection);
        populate_indexed_capture(&connection);
        let before = capture_rows(&connection);
        let reads = Arc::new(AtomicUsize::new(0));
        let observed = Arc::clone(&reads);
        connection
            .authorizer(Some(move |context: AuthContext<'_>| match context.action {
                AuthAction::Read {
                    table_name: "live_capture_events" | "pragma_quick_check",
                    ..
                }
                | AuthAction::Pragma {
                    pragma_name: "quick_check",
                    ..
                } => {
                    observed.fetch_add(1, Ordering::SeqCst);
                    Authorization::Deny
                }
                _ => Authorization::Allow,
            }))
            .expect("SQLite authorizer hook installs");
        migrate(&mut connection).unwrap();
        connection
            .authorizer(None::<fn(AuthContext<'_>) -> Authorization>)
            .expect("SQLite authorizer hook installs");
        assert_eq!(reads.load(Ordering::SeqCst), 0);
        assert_eq!(capture_rows_without_encoding(&connection), before);
    }

    #[test]
    fn payload_encoding_metadata_fresh_schema_constraints() {
        let mut connection = Connection::open_in_memory().unwrap();
        connection
            .pragma_update(None, "foreign_keys", "ON")
            .unwrap();
        migrate(&mut connection).unwrap();
        populate_indexed_capture(&connection);
        assert_payload_encoding_constraints(&connection);
    }

    #[test]
    fn payload_encoding_metadata_migration_rolls_back_partial_alter() {
        use rusqlite::hooks::{AuthAction, AuthContext, Authorization};
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        };
        let mut connection = Connection::open_in_memory().unwrap();
        connection
            .pragma_update(None, "foreign_keys", "ON")
            .unwrap();
        initialize_capture_schema_v36(&connection);
        populate_indexed_capture(&connection);
        let before = capture_rows(&connection);
        let indexes_before = capture_secondary_indexes(&connection);
        let alters = Arc::new(AtomicUsize::new(0));
        let observed = Arc::clone(&alters);
        connection
            .authorizer(Some(move |context: AuthContext<'_>| match context.action {
                AuthAction::AlterTable {
                    table_name: "live_capture_events",
                    ..
                } if observed.fetch_add(1, Ordering::SeqCst) == 1 => Authorization::Deny,
                _ => Authorization::Allow,
            }))
            .expect("SQLite authorizer hook installs");
        assert!(migrate(&mut connection).is_err());
        connection
            .authorizer(None::<fn(AuthContext<'_>) -> Authorization>)
            .expect("SQLite authorizer hook installs");
        assert_eq!(alters.load(Ordering::SeqCst), 2);
        assert!(!table_has_column(&connection, "live_capture_events", "payload_encoding").unwrap());
        assert!(
            !table_has_column(&connection, "live_capture_events", "payload_original_bytes")
                .unwrap()
        );
        assert_eq!(capture_rows(&connection), before);
        assert_eq!(capture_secondary_indexes(&connection), indexes_before);
        assert_eq!(
            connection
                .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
                .unwrap(),
            36
        );
        migrate(&mut connection).unwrap();
        assert_eq!(capture_rows_without_encoding(&connection), before);
    }

    const LEGACY_CAPTURE_INDEXES: &str = "
        CREATE INDEX IF NOT EXISTS live_capture_events_receipt_order
            ON live_capture_events(capture_id, receipt_monotonic_ms, sequence);
        CREATE INDEX IF NOT EXISTS live_capture_events_source_wall_clock
            ON live_capture_events(capture_id, source_wall_clock_unix_ms, sequence);
        CREATE INDEX IF NOT EXISTS live_capture_ble_characteristic
            ON live_capture_ble_observations(characteristic_uuid, capture_id, sequence);
        CREATE INDEX IF NOT EXISTS live_capture_ble_raw_telemetry_field_id
            ON live_capture_ble_raw_telemetry_fields(field_kind, field_id, capture_id, sequence);
        CREATE INDEX IF NOT EXISTS live_capture_ble_semantic_telemetry_time
            ON live_capture_ble_semantic_telemetry(provenance, observed_at_ms, capture_id, sequence);
    ";

    const CAPTURE_TABLES: [&str; 6] = [
        "live_capture_sessions",
        "live_capture_events",
        "live_capture_location_observations",
        "live_capture_ble_observations",
        "live_capture_ble_raw_telemetry_fields",
        "live_capture_ble_semantic_telemetry",
    ];

    fn capture_rows(connection: &Connection) -> Vec<Vec<Vec<rusqlite::types::Value>>> {
        CAPTURE_TABLES
            .iter()
            .map(|table| {
                let ordering = if *table == "live_capture_sessions" {
                    "capture_id"
                } else if *table == "live_capture_ble_raw_telemetry_fields" {
                    "capture_id, sequence, field_kind, field_index"
                } else {
                    "capture_id, sequence"
                };
                let mut statement = connection
                    .prepare(&format!("SELECT * FROM {table} ORDER BY {ordering}"))
                    .unwrap();
                let columns = statement.column_count();
                statement
                    .query_map([], |row| {
                        (0..columns).map(|column| row.get(column)).collect()
                    })
                    .unwrap()
                    .collect::<Result<Vec<_>, _>>()
                    .unwrap()
            })
            .collect()
    }

    fn capture_secondary_indexes(connection: &Connection) -> Vec<String> {
        connection
            .prepare(
                "SELECT name FROM sqlite_schema
                 WHERE type = 'index' AND name NOT LIKE 'sqlite_%'
                   AND tbl_name LIKE 'live_capture_%' ORDER BY name",
            )
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    fn populate_indexed_capture(connection: &Connection) {
        connection
            .execute_batch(
                r#"INSERT INTO live_capture_sessions
                     (capture_id, state, integrity, header_json, started_at_ms,
                      next_sequence, stored_bytes)
                 VALUES ('00000000-0000-0000-0000-000000000001', 'active', 'complete',
                         X'7B7D', 100, 2, 8);
                 INSERT INTO live_capture_events
                     (capture_id, sequence, event_kind, receipt_monotonic_ms,
                      source_monotonic_offset_ms, source_wall_clock_unix_ms, payload)
                 VALUES ('00000000-0000-0000-0000-000000000001', 0, 'notification',
                         101, -9, 9001, X'0001FEFF'),
                        ('00000000-0000-0000-0000-000000000001', 1, 'location',
                         102, NULL, NULL, X'7B7D');
                 INSERT INTO live_capture_location_observations
                     (capture_id, sequence, latitude_degrees, longitude_degrees,
                      validation_state, route_admission, raw_float_bits, raw_source_timestamp_bits)
                 VALUES ('00000000-0000-0000-0000-000000000001', 1, 40.125, -105.25,
                         'valid', 'accepted', zeroblob(73), X'FFFFFFFFFFFFFFFF');
                 INSERT INTO live_capture_ble_observations
                     (capture_id, sequence, direction, characteristic_uuid, service_uuid,
                      transport_payload, raw_telemetry_json)
                 VALUES ('00000000-0000-0000-0000-000000000001', 0, 'inbound',
                         X'00112233445566778899AABBCCDDEEFF',
                         X'FFEEDDCCBBAA99887766554433221100', X'0001FEFF', X'7B7D');
                 INSERT INTO live_capture_ble_raw_telemetry_fields
                     (capture_id, sequence, field_kind, field_index, field_id,
                      integer_value, float_value_bits)
                 VALUES ('00000000-0000-0000-0000-000000000001', 0, 'integer', 0,
                         65535, -9223372036854775808, NULL),
                        ('00000000-0000-0000-0000-000000000001', 0, 'float', 0,
                         42, NULL, X'0100C07F');
                 INSERT INTO live_capture_ble_semantic_telemetry
                     (capture_id, sequence, observed_at_ms, provenance, snapshot_schema_version,
                      library_version, snapshot_json)
                 VALUES ('00000000-0000-0000-0000-000000000001', 0, 99, 'live_session',
                         1, 'test-version', '{"unknown":[1,null,{"bits":"7fc00001"}]}');"#,
            )
            .unwrap();
        connection.execute_batch(LEGACY_CAPTURE_INDEXES).unwrap();
        assert_eq!(capture_secondary_indexes(connection).len(), 5);
    }

    fn assert_capture_constraints(connection: &mut Connection) {
        for invalid in [
            "INSERT INTO live_capture_events SELECT * FROM live_capture_events WHERE sequence = 0",
            "INSERT INTO live_capture_ble_observations
             (capture_id, sequence, direction, characteristic_uuid, transport_payload)
             VALUES ('00000000-0000-0000-0000-000000000001', 99, 'inbound', zeroblob(16), X'01')",
            "UPDATE live_capture_ble_raw_telemetry_fields SET float_value_bits = X'00'
             WHERE field_kind = 'float'",
            "UPDATE live_capture_sessions SET next_sequence = -1",
        ] {
            assert_eq!(
                connection
                    .execute_batch(invalid)
                    .unwrap_err()
                    .sqlite_error_code(),
                Some(rusqlite::ErrorCode::ConstraintViolation),
                "constraint must reject {invalid}"
            );
        }
        assert_eq!(
            connection
                .query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |row| {
                    row.get::<_, i64>(0)
                })
                .unwrap(),
            0
        );
        let integrity: String = connection
            .pragma_query_value(None, "integrity_check", |row| row.get(0))
            .unwrap();
        assert_eq!(integrity, "ok");
        let transaction = connection.transaction().unwrap();
        transaction
            .execute("DELETE FROM live_capture_sessions", [])
            .unwrap();
        assert!(capture_rows(&transaction).iter().all(Vec::is_empty));
        transaction.rollback().unwrap();
    }

    fn assert_capture_page_uses_primary_keys(connection: &Connection) {
        let mut statement = connection
            .prepare(
                "EXPLAIN QUERY PLAN SELECT event.sequence, event.payload, location.raw_float_bits
                 FROM live_capture_events AS event
                 LEFT JOIN live_capture_location_observations AS location
                   ON location.capture_id = event.capture_id AND location.sequence = event.sequence
                 WHERE event.capture_id = ?1 AND event.sequence > COALESCE(?2, -1)
                 ORDER BY event.sequence LIMIT ?3",
            )
            .unwrap();
        let plan = statement
            .query_map(
                params!["00000000-0000-0000-0000-000000000001", 0, 10],
                |row| row.get::<_, String>(3),
            )
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert!(
            plan.iter()
                .any(|step| step.contains("SEARCH event USING PRIMARY KEY"))
        );
        assert!(
            plan.iter()
                .any(|step| step.contains("SEARCH location USING PRIMARY KEY"))
        );
        assert!(plan.iter().all(|step| !step.contains("TEMP B-TREE")));
    }

    #[test]
    fn fresh_schema_omits_unused_capture_indexes() {
        let mut connection = Connection::open_in_memory().unwrap();
        migrate(&mut connection).unwrap();
        assert_eq!(capture_secondary_indexes(&connection), Vec::<String>::new());
        assert_capture_page_uses_primary_keys(&connection);
    }

    #[test]
    fn capture_indexes_migration_preserves_every_value_and_constraint() {
        // v34 exercises a prior direct-to-current entry as well as the v35 upgrade.
        for version in [34, 35] {
            let directory = tempfile::tempdir().unwrap();
            let path = directory.path().join("capture.sqlite3");
            let mut connection = Connection::open(&path).unwrap();
            connection
                .pragma_update(None, "foreign_keys", "ON")
                .unwrap();
            initialize_current_schema(&connection).unwrap();
            populate_indexed_capture(&connection);
            let before = capture_rows(&connection);
            connection
                .pragma_update(None, "user_version", version)
                .unwrap();

            migrate(&mut connection).unwrap();

            assert_eq!(capture_secondary_indexes(&connection), Vec::<String>::new());
            assert_eq!(capture_rows(&connection), before);
            assert_capture_constraints(&mut connection);
            assert_eq!(capture_rows(&connection), before);
            assert_capture_page_uses_primary_keys(&connection);
            assert_eq!(
                connection
                    .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
                    .unwrap(),
                CURRENT_SCHEMA_VERSION
            );
            drop(connection);
            let mut reopened = Connection::open(&path).unwrap();
            reopened.pragma_update(None, "foreign_keys", "ON").unwrap();
            migrate(&mut reopened).unwrap();
            assert_eq!(capture_secondary_indexes(&reopened), Vec::<String>::new());
            assert_eq!(capture_rows(&reopened), before);
            assert_capture_constraints(&mut reopened);
            assert_eq!(capture_rows(&reopened), before);
        }
    }

    #[test]
    fn capture_indexes_migration_rolls_back_partial_index_removal() {
        use rusqlite::hooks::{AuthAction, AuthContext, Authorization};
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        };

        let mut connection = Connection::open_in_memory().unwrap();
        connection
            .pragma_update(None, "foreign_keys", "ON")
            .unwrap();
        initialize_current_schema(&connection).unwrap();
        populate_indexed_capture(&connection);
        connection.pragma_update(None, "user_version", 35).unwrap();
        let before = capture_rows(&connection);
        let indexes_before = capture_secondary_indexes(&connection);
        let drops = Arc::new(AtomicUsize::new(0));
        let observed_drops = Arc::clone(&drops);
        connection
            .authorizer(Some(move |context: AuthContext<'_>| match context.action {
                AuthAction::DropIndex { .. }
                    if observed_drops.fetch_add(1, Ordering::SeqCst) == 1 =>
                {
                    Authorization::Deny
                }
                _ => Authorization::Allow,
            }))
            .expect("SQLite authorizer hook installs");

        assert!(migrate(&mut connection).is_err());

        connection
            .authorizer(None::<fn(AuthContext<'_>) -> Authorization>)
            .expect("SQLite authorizer hook installs");
        assert_eq!(drops.load(Ordering::SeqCst), 2);
        assert_eq!(capture_secondary_indexes(&connection), indexes_before);
        assert_eq!(capture_rows(&connection), before);
        assert_eq!(
            connection
                .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
                .unwrap(),
            35
        );
        migrate(&mut connection).unwrap();
        assert_eq!(capture_secondary_indexes(&connection), Vec::<String>::new());
        assert_eq!(capture_rows(&connection), before);
    }

    #[test]
    fn schema_v30_migration_adds_raw_location_source_timestamp_bits() {
        let mut connection = Connection::open_in_memory().unwrap();
        // Include the ride schema that exists in an actual historical app database.
        create_current_schema(&connection).unwrap();
        connection
            .execute_batch(&format!(
                "CREATE TABLE live_capture_location_observations (raw_float_bits BLOB);
                 PRAGMA application_id = {APPLICATION_ID};
                 PRAGMA user_version = 30;"
            ))
            .unwrap();

        migrate(&mut connection).unwrap();

        let version: i64 = connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, CURRENT_SCHEMA_VERSION);
        assert!(
            table_has_column(
                &connection,
                "live_capture_location_observations",
                "raw_source_timestamp_bits"
            )
            .unwrap()
        );
        assert!(table_exists(&connection, "live_capture_ble_observations").unwrap());
    }

    #[test]
    fn schema_v31_migration_adds_structured_live_ble_rows() {
        let mut connection = Connection::open_in_memory().unwrap();
        // Include the ride schema that exists in an actual historical app database.
        create_current_schema(&connection).unwrap();
        connection
            .execute_batch(&format!(
                "PRAGMA application_id = {APPLICATION_ID};
                 PRAGMA user_version = 31;"
            ))
            .unwrap();

        migrate(&mut connection).unwrap();

        assert!(table_exists(&connection, "live_capture_ble_observations").unwrap());
        assert_eq!(
            connection
                .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
                .unwrap(),
            CURRENT_SCHEMA_VERSION
        );
    }

    #[test]
    fn schema_v32_migration_adds_queryable_raw_telemetry_fields() {
        let mut connection = Connection::open_in_memory().unwrap();
        initialize_current_schema(&connection).unwrap();
        connection
            .execute_batch(
                "DROP TABLE live_capture_ble_raw_telemetry_fields;
                 DROP TABLE live_capture_ble_semantic_telemetry;
                 PRAGMA user_version = 32;",
            )
            .unwrap();

        migrate(&mut connection).unwrap();

        assert!(table_exists(&connection, "live_capture_ble_raw_telemetry_fields").unwrap());
        assert!(table_exists(&connection, "live_capture_ble_semantic_telemetry").unwrap());
        assert_eq!(
            connection
                .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
                .unwrap(),
            CURRENT_SCHEMA_VERSION
        );
    }

    #[test]
    fn schema_v33_migration_adds_semantic_capture_telemetry() {
        let mut connection = Connection::open_in_memory().unwrap();
        initialize_current_schema(&connection).unwrap();
        connection
            .execute_batch(
                "DROP TABLE live_capture_ble_semantic_telemetry;
                 PRAGMA user_version = 33;",
            )
            .unwrap();

        migrate(&mut connection).unwrap();

        assert!(table_exists(&connection, "live_capture_ble_semantic_telemetry").unwrap());
        assert_eq!(
            connection
                .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
                .unwrap(),
            CURRENT_SCHEMA_VERSION
        );
    }

    #[test]
    fn schema_v27_migration_preserves_rows_with_unknown_integrity() {
        let mut connection = Connection::open_in_memory().unwrap();
        // Include the ride schema that exists in an actual historical app database.
        create_current_schema(&connection).unwrap();
        connection
            .execute_batch(
                "CREATE TABLE live_capture_sessions (
                     capture_id TEXT PRIMARY KEY NOT NULL,
                     state TEXT NOT NULL,
                     header_json BLOB NOT NULL,
                     started_at_ms INTEGER NOT NULL,
                     finished_at_ms INTEGER,
                     next_sequence INTEGER NOT NULL,
                     stored_bytes INTEGER NOT NULL
                 );
                 INSERT INTO live_capture_sessions
                     (capture_id, state, header_json, started_at_ms, finished_at_ms,
                      next_sequence, stored_bytes)
                 VALUES ('00000000-0000-0000-0000-000000000001', 'finished', X'7B7D',
                         100, 120, 0, 2);
                 PRAGMA application_id = 1129665615;
                 PRAGMA user_version = 27;",
            )
            .unwrap();

        migrate(&mut connection).unwrap();

        let migrated: (String, i64, String, i64) = connection
            .query_row(
                "SELECT capture_id, started_at_ms, integrity, dropped_messages
                 FROM live_capture_sessions",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .unwrap();
        assert_eq!(
            migrated,
            (
                "00000000-0000-0000-0000-000000000001".to_owned(),
                100,
                "unknown".to_owned(),
                0
            )
        );
        assert_eq!(
            connection
                .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
                .unwrap(),
            CURRENT_SCHEMA_VERSION
        );
    }

    #[test]
    fn main_v27_schema_preserves_ride_recording_preference_when_capture_tables_are_added() {
        let mut connection = Connection::open_in_memory().unwrap();
        initialize_current_schema(&connection).unwrap();
        connection
            .execute_batch(
                "INSERT INTO ride_recording_preferences (id, autostart_enabled) VALUES (1, 0);
                 DROP TABLE live_capture_ble_semantic_telemetry;
                 DROP TABLE live_capture_ble_raw_telemetry_fields;
                 DROP TABLE live_capture_ble_observations;
                 DROP TABLE live_capture_location_observations;
                 DROP TABLE live_capture_events;
                 DROP TABLE live_capture_sessions;
                 PRAGMA user_version = 27;",
            )
            .unwrap();

        migrate(&mut connection).unwrap();

        assert_eq!(
            connection
                .query_row(
                    "SELECT autostart_enabled FROM ride_recording_preferences WHERE id = 1",
                    [],
                    |row| row.get::<_, i64>(0),
                )
                .unwrap(),
            0
        );
        assert!(table_exists(&connection, "live_capture_sessions").unwrap());
        assert_eq!(
            connection
                .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
                .unwrap(),
            CURRENT_SCHEMA_VERSION
        );
    }

    #[test]
    fn v26_live_capture_schema_repairs_missing_session_columns_and_tables() {
        let connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(
                "CREATE TABLE live_capture_sessions (
                     capture_id TEXT PRIMARY KEY NOT NULL,
                     state TEXT NOT NULL,
                     header_json BLOB NOT NULL,
                     started_at_ms INTEGER NOT NULL,
                     finished_at_ms INTEGER,
                     next_sequence INTEGER NOT NULL,
                     stored_bytes INTEGER NOT NULL
                 );",
            )
            .unwrap();

        ensure_live_capture_sessions_schema(&connection).unwrap();

        assert!(table_has_column(&connection, "live_capture_sessions", "integrity").unwrap());
        assert!(
            table_has_column(&connection, "live_capture_sessions", "dropped_messages").unwrap()
        );
        assert!(table_exists(&connection, "live_capture_events").unwrap());
    }

    #[test]
    fn schema_v34_migration_adds_ride_recording_preferences() {
        let mut connection = Connection::open_in_memory().unwrap();
        initialize_current_schema(&connection).unwrap();
        connection
            .execute_batch(
                "DROP TABLE ride_recording_preferences;
                 PRAGMA user_version = 34;",
            )
            .unwrap();

        migrate(&mut connection).unwrap();

        assert!(table_exists(&connection, "ride_recording_preferences").unwrap());
        assert_eq!(
            connection
                .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
                .unwrap(),
            CURRENT_SCHEMA_VERSION
        );
    }

    #[test]
    fn schema_v28_migration_adds_structured_live_location_rows() {
        let mut connection = Connection::open_in_memory().unwrap();
        // Include the ride schema that exists in an actual historical app database.
        create_current_schema(&connection).unwrap();
        connection
            .execute_batch(&format!(
                "{CAPTURE_SCHEMA_V36}
                     PRAGMA application_id = 1129665615;
                     PRAGMA user_version = 28;"
            ))
            .unwrap();

        migrate(&mut connection).unwrap();

        assert!(table_exists(&connection, "live_capture_location_observations").unwrap());
        assert!(table_exists(&connection, "live_capture_ble_observations").unwrap());
        assert_eq!(
            connection
                .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
                .unwrap(),
            CURRENT_SCHEMA_VERSION
        );
    }

    fn moving_time_v41_fixture() -> Connection {
        let connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(
                "CREATE TABLE rides (
                    id TEXT PRIMARY KEY NOT NULL,
                    state TEXT NOT NULL,
                    preserved_value TEXT NOT NULL
                 );
                 INSERT INTO rides VALUES ('ride-v41', 'active', 'keep');
                 PRAGMA application_id = 1129665615;
                 PRAGMA user_version = 41;",
            )
            .unwrap();
        connection
    }

    #[test]
    fn moving_time_v41_migration_preserves_rows_and_does_not_scan_them() {
        use rusqlite::hooks::{AuthAction, AuthContext, Authorization};

        let mut connection = moving_time_v41_fixture();
        let changes_before = connection.total_changes();
        connection
            .authorizer(Some(|context: AuthContext<'_>| match context.action {
                AuthAction::Read {
                    table_name: "rides" | "ride_points",
                    ..
                } => Authorization::Deny,
                _ => Authorization::Allow,
            }))
            .expect("SQLite authorizer hook installs");

        migrate_v41_to_v42(&mut connection).unwrap();

        connection
            .authorizer(None::<fn(AuthContext<'_>) -> Authorization>)
            .expect("SQLite authorizer hook installs");
        assert_eq!(connection.total_changes(), changes_before);
        assert_eq!(
            connection
                .query_row("SELECT id, state, preserved_value FROM rides", [], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                    ))
                })
                .unwrap(),
            (
                "ride-v41".to_owned(),
                "active".to_owned(),
                "keep".to_owned()
            )
        );
        assert!(table_has_column(&connection, "rides", "moving_time_revision").unwrap());
        assert_eq!(
            connection
                .query_row(
                    "SELECT moving_time_ms, moving_time_availability,
                            moving_time_cursor_ms, moving_time_incomplete_history
                     FROM rides WHERE id = 'ride-v41'",
                    [],
                    |row| {
                        Ok((
                            row.get::<_, u64>(0)?,
                            row.get::<_, String>(1)?,
                            row.get::<_, Option<u64>>(2)?,
                            row.get::<_, bool>(3)?,
                        ))
                    },
                )
                .unwrap(),
            (0, "unavailable".to_owned(), None, false)
        );
        assert_eq!(
            connection
                .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
                .unwrap(),
            42
        );
    }

    #[test]
    fn moving_time_v41_migration_rolls_back_partial_column_additions() {
        use rusqlite::hooks::{AuthAction, AuthContext, Authorization};
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        };

        let mut connection = moving_time_v41_fixture();
        let alterations = Arc::new(AtomicUsize::new(0));
        let observed = Arc::clone(&alterations);
        connection
            .authorizer(Some(move |context: AuthContext<'_>| match context.action {
                AuthAction::AlterTable {
                    table_name: "rides",
                    ..
                } if observed.fetch_add(1, Ordering::SeqCst) == 1 => Authorization::Deny,
                _ => Authorization::Allow,
            }))
            .expect("SQLite authorizer hook installs");

        assert!(migrate_v41_to_v42(&mut connection).is_err());

        connection
            .authorizer(None::<fn(AuthContext<'_>) -> Authorization>)
            .expect("SQLite authorizer hook installs");
        assert_eq!(alterations.load(Ordering::SeqCst), 2);
        assert!(!table_has_column(&connection, "rides", "moving_time_revision").unwrap());
        assert!(!table_has_column(&connection, "rides", "moving_time_ms").unwrap());
        assert_eq!(
            connection
                .query_row("SELECT id, state, preserved_value FROM rides", [], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                    ))
                })
                .unwrap(),
            (
                "ride-v41".to_owned(),
                "active".to_owned(),
                "keep".to_owned()
            )
        );
        assert_eq!(
            connection
                .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
                .unwrap(),
            41
        );
    }

    #[test]
    fn moving_time_fresh_schema_defers_source_pair_validation_to_hydration() {
        let connection = Connection::open_in_memory().unwrap();
        initialize_current_schema(&connection).unwrap();
        connection
            .execute(
                "INSERT INTO rides
                    (id, source, state, created_at_ms, updated_at_ms, point_count, distance_mm,
                     moving_time_phone_speed_mm_s)
                 VALUES ('phone-pair', 'live', 'saved', 1, 1, 0, 0, 500)",
                [],
            )
            .expect("nullable speed/source pairs should reach the Rust hydration validator");
        connection
            .execute(
                "INSERT INTO rides
                    (id, source, state, created_at_ms, updated_at_ms, point_count, distance_mm,
                     moving_time_vehicle_speed_mm_s)
                 VALUES ('vehicle-pair', 'live', 'saved', 1, 1, 0, 0, 500)",
                [],
            )
            .expect("nullable speed/source pairs should reach the Rust hydration validator");
    }

    #[test]
    fn elapsed_time_v43_migration_preserves_rows_as_unavailable() {
        let mut connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(
                "CREATE TABLE rides (
                    id TEXT PRIMARY KEY,
                    state TEXT NOT NULL,
                    source TEXT NOT NULL,
                    created_at_ms INTEGER NOT NULL,
                    updated_at_ms INTEGER NOT NULL,
                    point_count INTEGER NOT NULL,
                    distance_mm INTEGER NOT NULL
                 );
                 INSERT INTO rides VALUES ('old', 'saved', 'live', 1, 2, 3, 4);
                 PRAGMA user_version = 43;",
            )
            .unwrap();

        migrate_v43_to_v44(&mut connection).unwrap();

        assert_eq!(
            connection
                .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
                .unwrap(),
            44
        );
        assert_eq!(
            connection
                .query_row(
                    "SELECT elapsed_time_ms, elapsed_time_anchor_ms,
                            elapsed_time_running, elapsed_time_partial,
                            last_recorded_point_elapsed_time_ms,
                            last_recorded_point_elapsed_partial
                     FROM rides WHERE id = 'old'",
                    [],
                    |row| {
                        Ok((
                            row.get::<_, Option<u64>>(0)?,
                            row.get::<_, Option<u64>>(1)?,
                            row.get::<_, bool>(2)?,
                            row.get::<_, bool>(3)?,
                            row.get::<_, Option<u64>>(4)?,
                            row.get::<_, bool>(5)?,
                        ))
                    },
                )
                .unwrap(),
            (None, None, false, false, None, false)
        );
    }

    #[test]
    fn elapsed_time_v43_migration_rolls_back_partial_column_additions() {
        let mut connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(
                "CREATE TABLE rides (id TEXT, ELAPSED_TIME_ANCHOR_MS INTEGER);
                 PRAGMA user_version = 43;",
            )
            .unwrap();

        assert!(migrate_v43_to_v44(&mut connection).is_err());

        assert!(!table_has_column(&connection, "rides", "elapsed_time_ms").unwrap());
        assert_eq!(
            connection
                .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
                .unwrap(),
            43
        );
    }

    #[test]
    fn fresh_schema_includes_app_preferences_and_voltage_sag_tombstones() {
        let connection = Connection::open_in_memory().unwrap();
        initialize_current_schema(&connection).unwrap();

        assert_eq!(
            connection
                .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
                .unwrap(),
            CURRENT_SCHEMA_VERSION
        );
        assert!(table_exists(&connection, "app_preferences").unwrap());
        assert!(table_exists(&connection, "voltage_sag_tombstones").unwrap());
        verify_required_tables(&connection).unwrap();
        verify_current_schema(&connection).unwrap();

        connection
            .execute_batch("DROP TABLE app_preferences;")
            .unwrap();
        assert!(matches!(
            verify_required_tables(&connection),
            Err(StorageError::InvalidDatabaseIdentity)
        ));

        super::super::ensure_app_preferences_schema(&connection).unwrap();
        connection
            .execute_batch("DROP TABLE voltage_sag_tombstones;")
            .unwrap();
        assert!(matches!(
            verify_required_tables(&connection),
            Err(StorageError::InvalidDatabaseIdentity)
        ));
    }

    #[test]
    fn schema_v70_upgrade_without_lazy_tables_creates_both_and_passes_verification() {
        let mut connection = Connection::open_in_memory().unwrap();
        initialize_current_schema(&connection).unwrap();
        connection
            .execute_batch(
                "DROP TABLE app_preferences;
                 DROP TABLE voltage_sag_tombstones;
                 PRAGMA user_version = 70;",
            )
            .unwrap();

        migrate(&mut connection).unwrap();

        assert_eq!(
            connection
                .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
                .unwrap(),
            CURRENT_SCHEMA_VERSION
        );
        assert!(table_exists(&connection, "app_preferences").unwrap());
        assert!(table_exists(&connection, "voltage_sag_tombstones").unwrap());
        verify_required_tables(&connection).unwrap();
        verify_current_schema(&connection).unwrap();
    }

    #[test]
    fn schema_v70_upgrade_preserves_lazily_created_app_preferences_and_voltage_sag_tombstones() {
        let mut connection = Connection::open_in_memory().unwrap();
        initialize_current_schema(&connection).unwrap();
        connection
            .execute_batch(
                "INSERT INTO app_preferences (
                     id,
                     default_music_history_policy,
                     default_music_history_policy_revision,
                     auto_connect_enabled,
                     share_route_privacy_radius_m
                 ) VALUES (1, 'opaque_item', 3, 0, 500);
                 INSERT INTO voltage_sag_tombstones (device_identity, deleted_at_ms)
                 VALUES ('wheel-a', 1700000000123), ('wheel-b', 1700000000456);
                 PRAGMA user_version = 70;",
            )
            .unwrap();

        migrate(&mut connection).unwrap();

        assert_eq!(
            connection
                .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
                .unwrap(),
            CURRENT_SCHEMA_VERSION
        );
        verify_required_tables(&connection).unwrap();
        verify_current_schema(&connection).unwrap();

        let prefs: (String, i64, i64, i64) = connection
            .query_row(
                "SELECT default_music_history_policy,
                        default_music_history_policy_revision,
                        auto_connect_enabled,
                        share_route_privacy_radius_m
                 FROM app_preferences WHERE id = 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .unwrap();
        assert_eq!(prefs, ("opaque_item".to_owned(), 3, 0, 500));

        let mut stmt = connection
            .prepare(
                "SELECT device_identity, deleted_at_ms
                 FROM voltage_sag_tombstones
                 ORDER BY device_identity",
            )
            .unwrap();
        let tombstones: Vec<(String, i64)> = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(
            tombstones,
            vec![
                ("wheel-a".to_owned(), 1_700_000_000_123),
                ("wheel-b".to_owned(), 1_700_000_000_456),
            ]
        );
    }

    #[test]
    fn schema_v70_upgrade_handles_single_lazy_table_and_preserves_its_rows() {
        // Only app_preferences existed lazily.
        let mut prefs_only = Connection::open_in_memory().unwrap();
        initialize_current_schema(&prefs_only).unwrap();
        prefs_only
            .execute_batch(
                "INSERT INTO app_preferences (id, auto_connect_enabled, share_route_privacy_radius_m)
                 VALUES (1, 0, 1000);
                 DROP TABLE voltage_sag_tombstones;
                 PRAGMA user_version = 70;",
            )
            .unwrap();
        migrate(&mut prefs_only).unwrap();
        verify_required_tables(&prefs_only).unwrap();
        verify_current_schema(&prefs_only).unwrap();
        assert_eq!(
            prefs_only
                .query_row(
                    "SELECT auto_connect_enabled, share_route_privacy_radius_m
                     FROM app_preferences WHERE id = 1",
                    [],
                    |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
                )
                .unwrap(),
            (0, 1000)
        );

        // Only voltage_sag_tombstones existed lazily.
        let mut tombstones_only = Connection::open_in_memory().unwrap();
        initialize_current_schema(&tombstones_only).unwrap();
        tombstones_only
            .execute_batch(
                "DROP TABLE app_preferences;
                 INSERT INTO voltage_sag_tombstones (device_identity, deleted_at_ms)
                 VALUES ('wheel-only', 1700000000999);
                 PRAGMA user_version = 70;",
            )
            .unwrap();
        migrate(&mut tombstones_only).unwrap();
        verify_required_tables(&tombstones_only).unwrap();
        verify_current_schema(&tombstones_only).unwrap();
        assert_eq!(
            tombstones_only
                .query_row(
                    "SELECT deleted_at_ms FROM voltage_sag_tombstones WHERE device_identity = 'wheel-only'",
                    [],
                    |row| row.get::<_, i64>(0),
                )
                .unwrap(),
            1_700_000_000_999
        );
    }

    #[test]
    fn schema_v71_upgrade_preserves_app_preferences_and_adds_wave5a_schema() {
        #[derive(Debug, Eq, PartialEq)]
        struct UpgradedPrefs {
            policy: String,
            revision: i64,
            auto_connect: i64,
            radius_m: i64,
            provider: Option<String>,
            provider_initialized: i64,
            monitoring_enabled: Option<i64>,
            spotify_opt_out: Option<i64>,
        }
        let mut connection = Connection::open_in_memory().unwrap();
        initialize_current_schema(&connection).unwrap();
        connection
            .execute_batch(
                "DROP TABLE lighting_accessory_store;
                 DROP TABLE app_preferences;
                 CREATE TABLE app_preferences (
                     id INTEGER PRIMARY KEY NOT NULL CHECK (id = 1),
                     default_music_history_policy TEXT CHECK (
                         default_music_history_policy IN ('disabled', 'opaque_item', 'human_readable')
                     ),
                     default_music_history_policy_revision INTEGER NOT NULL DEFAULT 0 CHECK (
                         default_music_history_policy_revision >= 0
                     ),
                     auto_connect_enabled INTEGER CHECK (auto_connect_enabled IN (0, 1)),
                     share_route_privacy_radius_m INTEGER CHECK (
                         share_route_privacy_radius_m IS NULL OR share_route_privacy_radius_m > 0
                     ),
                     CHECK (
                         (default_music_history_policy IS NULL AND default_music_history_policy_revision = 0)
                         OR (default_music_history_policy IS NOT NULL AND default_music_history_policy_revision >= 1)
                     )
                 );
                 INSERT INTO app_preferences (
                     id,
                     default_music_history_policy,
                     default_music_history_policy_revision,
                     auto_connect_enabled,
                     share_route_privacy_radius_m
                 ) VALUES (1, 'human_readable', 4, 0, 100);
                 PRAGMA user_version = 71;",
            )
            .unwrap();

        migrate(&mut connection).unwrap();

        assert_eq!(
            connection
                .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
                .unwrap(),
            CURRENT_SCHEMA_VERSION
        );
        verify_required_tables(&connection).unwrap();
        verify_current_schema(&connection).unwrap();

        let prefs = connection
            .query_row(
                "SELECT default_music_history_policy,
                            default_music_history_policy_revision,
                            auto_connect_enabled,
                            share_route_privacy_radius_m,
                            music_selected_provider,
                            music_selected_provider_initialized,
                            music_monitoring_enabled,
                            spotify_monitoring_opt_out
                     FROM app_preferences WHERE id = 1",
                [],
                |row| {
                    Ok(UpgradedPrefs {
                        policy: row.get(0)?,
                        revision: row.get(1)?,
                        auto_connect: row.get(2)?,
                        radius_m: row.get(3)?,
                        provider: row.get(4)?,
                        provider_initialized: row.get(5)?,
                        monitoring_enabled: row.get(6)?,
                        spotify_opt_out: row.get(7)?,
                    })
                },
            )
            .unwrap();
        assert_eq!(
            prefs,
            UpgradedPrefs {
                policy: "human_readable".to_owned(),
                revision: 4,
                auto_connect: 0,
                radius_m: 100,
                provider: None,
                provider_initialized: 0,
                monitoring_enabled: None,
                spotify_opt_out: None,
            }
        );
        let lighting_rows: i64 = connection
            .query_row("SELECT COUNT(*) FROM lighting_accessory_store", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(lighting_rows, 0);

        // Re-running migrate is idempotent and preserves rows.
        migrate(&mut connection).unwrap();
        verify_current_schema(&connection).unwrap();
    }

    #[test]
    fn schema_v71_upgrade_handles_absent_app_preferences_and_existing_lighting_store() {
        let mut connection = Connection::open_in_memory().unwrap();
        initialize_current_schema(&connection).unwrap();
        connection
            .execute_batch(
                "DROP TABLE app_preferences;
                 INSERT INTO lighting_accessory_store (id, store_bytes)
                 VALUES (1, X'0102AABB');
                 PRAGMA user_version = 71;",
            )
            .unwrap();

        migrate(&mut connection).unwrap();
        verify_required_tables(&connection).unwrap();
        verify_current_schema(&connection).unwrap();

        let stored: Vec<u8> = connection
            .query_row(
                "SELECT store_bytes FROM lighting_accessory_store WHERE id = 1",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(stored, vec![0x01, 0x02, 0xAA, 0xBB]);
    }

    #[test]
    fn verify_current_schema_rejects_missing_wave5a_columns_or_lighting_table() {
        let missing_lighting = Connection::open_in_memory().unwrap();
        initialize_current_schema(&missing_lighting).unwrap();
        missing_lighting
            .execute_batch("DROP TABLE lighting_accessory_store;")
            .unwrap();
        assert!(matches!(
            verify_current_schema(&missing_lighting),
            Err(StorageError::InvalidDatabaseIdentity)
        ));

        let legacy_prefs = Connection::open_in_memory().unwrap();
        initialize_current_schema(&legacy_prefs).unwrap();
        legacy_prefs
            .execute_batch(
                "DROP TABLE app_preferences;
                 CREATE TABLE app_preferences (
                     id INTEGER PRIMARY KEY NOT NULL CHECK (id = 1),
                     default_music_history_policy TEXT,
                     default_music_history_policy_revision INTEGER NOT NULL DEFAULT 0,
                     auto_connect_enabled INTEGER,
                     share_route_privacy_radius_m INTEGER
                 );",
            )
            .unwrap();
        assert!(matches!(
            verify_current_schema(&legacy_prefs),
            Err(StorageError::InvalidDatabaseIdentity)
        ));
    }
}
