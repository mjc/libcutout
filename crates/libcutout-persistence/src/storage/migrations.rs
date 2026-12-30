use super::StorageError;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior};

pub(crate) const CURRENT_SCHEMA_VERSION: i64 = 72;
const MIN_SUPPORTED_UPGRADE_VERSION: i64 = 65;
const APPLICATION_ID: i64 = 0x4355_544f;

fn schema_pragmas(version: i64) -> String {
    format!("PRAGMA application_id = {APPLICATION_ID}; PRAGMA user_version = {version};")
}

pub(super) fn migrate(connection: &mut Connection) -> Result<(), StorageError> {
    let version: i64 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if version != 0 && !(MIN_SUPPORTED_UPGRADE_VERSION..=CURRENT_SCHEMA_VERSION).contains(&version)
    {
        return Err(StorageError::UnsupportedSchemaVersion(version));
    }
    let application_id: i64 =
        connection.pragma_query_value(None, "application_id", |row| row.get(0))?;
    if application_id != APPLICATION_ID && (application_id != 0 || version != 0) {
        return Err(StorageError::InvalidDatabaseIdentity);
    }
    match version {
        0 => {
            initialize_current_schema(connection)?;
            ensure_auxiliary_schemas(connection)?;
        }
        MIN_SUPPORTED_UPGRADE_VERSION..CURRENT_SCHEMA_VERSION => {
            let transaction =
                connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            ensure_auxiliary_schemas_in_tx(&transaction)?;
            verify_required_tables(&transaction)?;
            verify_current_schema(&transaction)?;
            transaction.execute_batch(&schema_pragmas(CURRENT_SCHEMA_VERSION))?;
            transaction.commit()?;
        }
        CURRENT_SCHEMA_VERSION => {
            ensure_auxiliary_schemas(connection)?;
            verify_required_tables(connection)?;
        }
        _ => return Err(StorageError::UnsupportedSchemaVersion(version)),
    }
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

fn ensure_auxiliary_schemas_in_tx(connection: &Connection) -> Result<(), StorageError> {
    super::phone_control::ensure_evidence_schema(connection)?;
    super::ride_display::upgrade_schema_in_transaction(connection)?;
    super::garage::ensure_schema(connection)?;
    super::ride_photos::ensure_schema(connection)?;
    super::ride_measurements::ensure_schema(connection)?;
    super::battery_estimator::ensure_schema(connection)?;
    super::ensure_app_preferences_schema(connection)?;
    super::ensure_lighting_accessory_store_schema(connection)?;
    super::ensure_voltage_sag_tombstones_schema(connection)?;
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

pub(super) fn table_exists(connection: &Connection, table: &str) -> Result<bool, StorageError> {
    let exists: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type = 'table' AND name = ?1)",
        [table],
        |row| row.get(0),
    )?;
    Ok(exists)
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

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::params;

    #[test]
    fn fresh_schema_initializes_and_reopens_idempotently() {
        let mut connection = Connection::open_in_memory().unwrap();
        migrate(&mut connection).unwrap();
        let version: i64 = connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, CURRENT_SCHEMA_VERSION);
        verify_current_schema(&connection).unwrap();

        migrate(&mut connection).unwrap();
        verify_current_schema(&connection).unwrap();
    }

    #[test]
    fn unsupported_schema_versions_are_rejected_without_mutation() {
        for version in [
            -1_i64,
            1,
            42,
            MIN_SUPPORTED_UPGRADE_VERSION - 1,
            CURRENT_SCHEMA_VERSION + 1,
            99,
        ] {
            let mut connection = Connection::open_in_memory().unwrap();
            connection
                .pragma_update(None, "user_version", version)
                .unwrap();
            assert!(matches!(
                migrate(&mut connection),
                Err(StorageError::UnsupportedSchemaVersion(found)) if found == version
            ));
            let after: i64 = connection
                .pragma_query_value(None, "user_version", |row| row.get(0))
                .unwrap();
            assert_eq!(after, version);
        }
    }

    #[test]
    fn schema_v70_upgrades_to_current_with_new_auxiliary_tables_and_columns() {
        let mut connection = Connection::open_in_memory().unwrap();
        migrate(&mut connection).unwrap();
        connection
            .execute_batch(
                "DROP TABLE app_preferences;
                 DROP TABLE lighting_accessory_store;
                 DROP TABLE voltage_sag_tombstones;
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
                     )
                 );
                 INSERT INTO app_preferences (id, auto_connect_enabled) VALUES (1, 1);
                 PRAGMA user_version = 70;",
            )
            .unwrap();

        migrate(&mut connection).unwrap();

        let version: i64 = connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, CURRENT_SCHEMA_VERSION);
        verify_required_tables(&connection).unwrap();
        verify_current_schema(&connection).unwrap();
        let auto_connect: Option<i64> = connection
            .query_row(
                "SELECT auto_connect_enabled FROM app_preferences WHERE id = 1",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(auto_connect, Some(1));
    }

    #[test]
    fn corrupt_v70_upgrade_rolls_back_without_bumping_schema_version() {
        let mut connection = Connection::open_in_memory().unwrap();
        migrate(&mut connection).unwrap();
        connection
            .execute_batch(
                "DROP TABLE rides;
                 DROP TABLE lighting_accessory_store;
                 PRAGMA user_version = 70;",
            )
            .unwrap();

        assert!(matches!(
            migrate(&mut connection),
            Err(StorageError::InvalidDatabaseIdentity)
        ));
        let version: i64 = connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, 70);
        let recreated: bool = connection
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type = 'table' AND name = 'lighting_accessory_store')",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(!recreated);
    }

    #[test]
    fn migrate_at_current_version_rejects_missing_required_table() {
        let mut connection = Connection::open_in_memory().unwrap();
        migrate(&mut connection).unwrap();
        connection.execute_batch("DROP TABLE rides;").unwrap();
        assert!(matches!(
            migrate(&mut connection),
            Err(StorageError::InvalidDatabaseIdentity)
        ));
    }

    #[test]
    fn capture_schemas_advertise_the_submission_byte_limit() {
        let limit = cutout_core::MAX_CAPTURE_SUBMISSION_BYTES.to_string();
        assert!(super::super::live_capture::SCHEMA.contains(&limit));
        assert!(super::super::capture_data::SCHEMA.contains(&limit));
        assert!(!super::super::live_capture::SCHEMA.contains("536870912"));
        assert!(!super::super::capture_data::SCHEMA.contains("536870912"));
    }

    #[test]
    fn current_schema_persists_per_ride_inactivity_evidence() {
        let connection = Connection::open_in_memory().unwrap();
        initialize_current_schema(&connection).unwrap();
        assert!(table_exists(&connection, "ride_inactivity_evidence").unwrap());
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
        connection
            .execute_batch(
                "UPDATE live_capture_events SET payload_encoding = 1, payload_original_bytes = 5 WHERE sequence = 0;",
            )
            .unwrap();
        assert_eq!(
            connection
                .execute_batch(
                    "UPDATE live_capture_events SET payload = X'0001020304' WHERE sequence = 0;",
                )
                .unwrap_err()
                .sqlite_error_code(),
            Some(rusqlite::ErrorCode::ConstraintViolation)
        );
        connection
            .execute_batch(
                "UPDATE live_capture_events SET payload_encoding = 0, payload_original_bytes = NULL WHERE sequence = 0;",
            )
            .unwrap();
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
    fn payload_encoding_metadata_fresh_schema_constraints() {
        let mut connection = Connection::open_in_memory().unwrap();
        connection
            .pragma_update(None, "foreign_keys", "ON")
            .unwrap();
        migrate(&mut connection).unwrap();
        populate_capture_fixture(&connection);
        assert_payload_encoding_constraints(&connection);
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

    fn populate_capture_fixture(connection: &Connection) {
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
