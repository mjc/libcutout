//! Incremental, bounded live-capture event persistence in the canonical database worker.

use super::{Command, QueryLimit, RideDatabase, StorageError};
use cutout_core::{
    PevcapDirection, PevcapPhoneLocation, PevcapPhoneLocationError, PevcapRecord,
    PevcapSemanticTelemetry, PevcapWriteDisposition, RequestTarget, TransportWriteLimit, WriteMode,
};
use cutout_ride_maps::LocationAdmission;
use rusqlite::{Connection, OptionalExtension, params};
use sha2::{Digest, Sha256};
use std::io::Write;
use std::path::Path;
use uuid::Uuid;

pub(super) mod payload;
pub(in crate::storage) mod semantic_telemetry;

/// Maximum header size retained for a live capture.
pub const LIVE_CAPTURE_HEADER_LIMIT_BYTES: usize = 65_536;
/// Maximum event payload size accepted by one live-capture write.
pub const LIVE_CAPTURE_EVENT_LIMIT_BYTES: usize = 65_536;
/// Maximum total header and event bytes retained for one live capture.
pub const LIVE_CAPTURE_TOTAL_LIMIT_BYTES: u64 = cutout_core::MAX_CAPTURE_SUBMISSION_BYTES;

/// Stored header and event lines written for one submission, without a PEVCAP decode.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct LiveSubmissionExport {
    pub digest: String,
    pub bytes: u64,
    pub events: u64,
}

/// Rust-issued identity for one live capture, independent of ride and artifact identity.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct LiveCaptureId(Uuid);

impl LiveCaptureId {
    /// Parses an existing database identity; this does not confer writer completion authority.
    ///
    /// # Errors
    /// Returns an invalid identity error for non-UUID input.
    pub fn parse(value: &str) -> Result<Self, StorageError> {
        Uuid::parse_str(value)
            .map(Self)
            .map_err(|_| StorageError::InvalidStoredValue {
                field: "live capture identity",
                value: value.to_owned(),
            })
    }

    pub(crate) fn new() -> Self {
        Self(Uuid::new_v4())
    }

    pub(super) fn as_string(self) -> String {
        self.0.to_string()
    }
}

impl std::fmt::Display for LiveCaptureId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

/// Persisted event kind; event payload bytes retain the complete PEVCAP observation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LiveCaptureEventKind {
    /// Link became available.
    LinkUp,
    /// Link was lost.
    LinkDown,
    /// Outbound GATT write.
    Write,
    /// Inbound GATT notification.
    Notification,
    /// Core Location observation.
    Location,
    /// Capture metadata update.
    Metadata,
}

impl LiveCaptureEventKind {
    const fn as_str(self) -> &'static str {
        match self {
            Self::LinkUp => "link_up",
            Self::LinkDown => "link_down",
            Self::Write => "write",
            Self::Notification => "notification",
            Self::Location => "location",
            Self::Metadata => "metadata",
        }
    }

    fn parse(value: &str) -> Result<Self, StorageError> {
        match value {
            "link_up" => Ok(Self::LinkUp),
            "link_down" => Ok(Self::LinkDown),
            "write" => Ok(Self::Write),
            "notification" => Ok(Self::Notification),
            "location" => Ok(Self::Location),
            "metadata" => Ok(Self::Metadata),
            _ => Err(StorageError::InvalidStoredValue {
                field: "live capture event kind",
                value: value.to_owned(),
            }),
        }
    }
}

/// Lifecycle state of an incrementally persisted live capture.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LiveCaptureState {
    /// Accepting ordered events.
    Active,
    /// Finished normally.
    Finished,
    /// Was active when its database worker stopped.
    Interrupted,
}

impl LiveCaptureState {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Finished => "finished",
            Self::Interrupted => "interrupted",
        }
    }

    pub(super) fn parse(value: &str) -> Result<Self, StorageError> {
        match value {
            "active" => Ok(Self::Active),
            "finished" => Ok(Self::Finished),
            "interrupted" => Ok(Self::Interrupted),
            _ => Err(StorageError::InvalidStoredValue {
                field: "live capture state",
                value: value.to_owned(),
            }),
        }
    }
}

/// Durable knowledge about whether a finished capture retained every admitted message.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LiveCaptureIntegrity {
    /// Every message admitted by the capture writer was retained.
    Complete,
    /// The capture finished after one or more writer messages were rejected.
    Incomplete {
        /// Number of writer messages rejected before finalization.
        dropped_messages: u64,
    },
    /// Completeness cannot be proven, for example after process interruption.
    Unknown,
}

impl LiveCaptureIntegrity {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Complete => "complete",
            Self::Incomplete { .. } => "incomplete",
            Self::Unknown => "unknown",
        }
    }

    const fn dropped_messages(self) -> u64 {
        match self {
            Self::Incomplete { dropped_messages } => dropped_messages,
            Self::Complete | Self::Unknown => 0,
        }
    }

    pub(super) fn parse(value: &str, dropped_messages: u64) -> Result<Self, StorageError> {
        match (value, dropped_messages) {
            ("complete", 0) => Ok(Self::Complete),
            ("incomplete", dropped_messages @ 1..) => Ok(Self::Incomplete { dropped_messages }),
            ("unknown", 0) => Ok(Self::Unknown),
            ("complete" | "incomplete" | "unknown", _) => Err(StorageError::InvalidStoredValue {
                field: "live capture integrity loss count",
                value: format!("{value}:{dropped_messages}"),
            }),
            _ => Err(StorageError::InvalidStoredValue {
                field: "live capture integrity",
                value: value.to_owned(),
            }),
        }
    }
}

/// One ordered event and its original serialized payload.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LiveCaptureEvent {
    /// Capture-local sequence assigned by the Rust database worker.
    pub sequence: u64,
    /// Typed event category.
    pub kind: LiveCaptureEventKind,
    /// Capture-relative callback receipt time.
    pub receipt_monotonic_ms: u64,
    /// Calibrated capture-relative source time, when available.
    pub source_monotonic_offset_ms: Option<i64>,
    /// Original source wall-clock time, when the event has one.
    pub source_wall_clock_unix_ms: Option<u64>,
    /// Original event payload bytes.
    pub payload: Vec<u8>,
    /// Structured Core Location facts when this event is a decoded location observation.
    pub location: Option<LiveCaptureLocationObservation>,
}

/// Whether the source location fields were validated before route admission.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LiveCaptureLocationValidation {
    /// The source observation was retained without attempting semantic validation.
    NotEvaluated,
    /// Required location fields passed Rust validation.
    Valid,
    /// Required location fields failed Rust validation; the raw payload remains authoritative.
    Rejected(PevcapPhoneLocationError),
}

impl LiveCaptureLocationValidation {
    const fn as_db(self) -> (&'static str, Option<&'static str>) {
        match self {
            Self::NotEvaluated => ("not_evaluated", None),
            Self::Valid => ("valid", None),
            Self::Rejected(reason) => ("rejected", Some(validation_reason_as_db(reason))),
        }
    }

    fn from_db(state: &str, reason: Option<&str>) -> Result<Self, StorageError> {
        match (state, reason) {
            ("not_evaluated", None) => Ok(Self::NotEvaluated),
            ("valid", None) => Ok(Self::Valid),
            ("rejected", Some(reason)) => validation_reason_from_db(reason).map(Self::Rejected),
            _ => Err(StorageError::InvalidStoredValue {
                field: "live capture location validation",
                value: format!("{state}:{reason:?}"),
            }),
        }
    }
}

const fn validation_reason_as_db(reason: PevcapPhoneLocationError) -> &'static str {
    match reason {
        PevcapPhoneLocationError::MissingWallClockTimestamp => "missing_wall_clock_timestamp",
        PevcapPhoneLocationError::InvalidLatitude => "invalid_latitude",
        PevcapPhoneLocationError::InvalidLongitude => "invalid_longitude",
        PevcapPhoneLocationError::InvalidAltitude => "invalid_altitude",
    }
}

fn validation_reason_from_db(value: &str) -> Result<PevcapPhoneLocationError, StorageError> {
    match value {
        "missing_wall_clock_timestamp" => Ok(PevcapPhoneLocationError::MissingWallClockTimestamp),
        "invalid_latitude" => Ok(PevcapPhoneLocationError::InvalidLatitude),
        "invalid_longitude" => Ok(PevcapPhoneLocationError::InvalidLongitude),
        "invalid_altitude" => Ok(PevcapPhoneLocationError::InvalidAltitude),
        _ => Err(StorageError::InvalidStoredValue {
            field: "live capture location validation reason",
            value: value.to_owned(),
        }),
    }
}

/// Whether and how a validated location was admitted to the canonical route.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LiveCaptureLocationAdmission {
    /// Route policy has not evaluated this observation.
    NotEvaluated,
    /// Route policy returned a decision.
    Evaluated(LocationAdmission),
}

impl LiveCaptureLocationAdmission {
    const fn as_db(self) -> &'static str {
        match self {
            Self::NotEvaluated => "not_evaluated",
            Self::Evaluated(LocationAdmission::Accepted) => "accepted",
            Self::Evaluated(LocationAdmission::Duplicate) => "duplicate",
            Self::Evaluated(LocationAdmission::OutOfOrder) => "out_of_order",
            Self::Evaluated(LocationAdmission::AccuracyTooLow) => "accuracy_too_low",
            Self::Evaluated(LocationAdmission::UnrealisticJump) => "unrealistic_jump",
        }
    }

    fn from_db(value: &str) -> Result<Self, StorageError> {
        match value {
            "not_evaluated" => Ok(Self::NotEvaluated),
            "accepted" => Ok(Self::Evaluated(LocationAdmission::Accepted)),
            "duplicate" => Ok(Self::Evaluated(LocationAdmission::Duplicate)),
            "out_of_order" => Ok(Self::Evaluated(LocationAdmission::OutOfOrder)),
            "accuracy_too_low" => Ok(Self::Evaluated(LocationAdmission::AccuracyTooLow)),
            "unrealistic_jump" => Ok(Self::Evaluated(LocationAdmission::UnrealisticJump)),
            _ => Err(StorageError::InvalidStoredValue {
                field: "live capture location admission",
                value: value.to_owned(),
            }),
        }
    }
}

/// Full-precision typed location facts linked to one ordered raw capture event.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LiveCaptureLocationObservation {
    /// Source-reported coordinates, altitude, and optional measurement values.
    pub location: PevcapPhoneLocation,
    /// Exact IEEE-754 bits of the original source timestamp in Unix seconds.
    pub raw_source_timestamp_bits: Option<u64>,
    /// Whether the platform marked the sample as simulated, when available.
    pub simulated: Option<bool>,
    /// Whether the platform marked the sample as accessory-produced, when available.
    pub produced_by_accessory: Option<bool>,
    /// Rust validation result, kept separate from route admission.
    pub validation: LiveCaptureLocationValidation,
    /// Rust route decision, or an explicit not-yet-evaluated state.
    pub admission: LiveCaptureLocationAdmission,
}

impl LiveCaptureLocationObservation {
    fn source_wall_clock_unix_ms(&self) -> Option<u64> {
        (self.location.wall_clock_unix_ms != 0).then_some(self.location.wall_clock_unix_ms)
    }
}

pub(super) struct LiveCaptureEventAppend<'a> {
    pub(super) id: LiveCaptureId,
    pub(super) kind: LiveCaptureEventKind,
    pub(super) receipt_monotonic_ms: u64,
    pub(super) source_monotonic_offset_ms: Option<i64>,
    pub(super) source_wall_clock_unix_ms: Option<u64>,
    pub(super) payload: &'a [u8],
    pub(super) location: Option<&'a LiveCaptureLocationObservation>,
    pub(super) ble_record: Option<&'a PevcapRecord>,
}

/// Bounded snapshot of a live capture and its earliest events.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LiveCaptureSnapshot {
    /// Rust-issued capture identity.
    pub id: LiveCaptureId,
    /// Current durable lifecycle state.
    pub state: LiveCaptureState,
    /// Durable completeness information, distinct from lifecycle state.
    pub integrity: LiveCaptureIntegrity,
    /// Exact header JSON supplied when capture began.
    pub header_json: Vec<u8>,
    /// Capture start wall-clock timestamp.
    pub started_at_ms: u64,
    /// Finalization timestamp, absent until normal completion.
    pub finished_at_ms: Option<u64>,
    /// Next event sequence to be assigned.
    pub next_sequence: u64,
    /// Bounded ordered event page beginning at sequence zero.
    pub events: Vec<LiveCaptureEvent>,
}

/// Schema for durable live sessions and independently queryable event payloads.
pub(super) const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS live_capture_sessions (
        capture_id TEXT PRIMARY KEY NOT NULL CHECK (length(capture_id) = 36),
        state TEXT NOT NULL CHECK (state IN ('active', 'finished', 'interrupted')),
        integrity TEXT NOT NULL CHECK (integrity IN ('complete', 'incomplete', 'unknown')),
        dropped_messages INTEGER NOT NULL DEFAULT 0 CHECK (dropped_messages >= 0),
        header_json BLOB NOT NULL CHECK (length(header_json) BETWEEN 1 AND 65536),
        started_at_ms INTEGER NOT NULL CHECK (started_at_ms >= 0),
        finished_at_ms INTEGER CHECK (finished_at_ms IS NULL OR finished_at_ms >= started_at_ms),
        next_sequence INTEGER NOT NULL DEFAULT 0 CHECK (next_sequence >= 0),
        stored_bytes INTEGER NOT NULL CHECK (stored_bytes BETWEEN 1 AND 20000000000),
        recording_context_json TEXT,
        CHECK ((state = 'finished') = (finished_at_ms IS NOT NULL)),
        CHECK ((integrity = 'complete' AND dropped_messages = 0)
            OR (integrity = 'incomplete' AND dropped_messages > 0)
            OR integrity = 'unknown')
    );
    CREATE TABLE IF NOT EXISTS live_capture_events (
        capture_id TEXT NOT NULL REFERENCES live_capture_sessions(capture_id) ON DELETE CASCADE,
        sequence INTEGER NOT NULL CHECK (sequence >= 0),
        event_kind TEXT NOT NULL CHECK (event_kind IN
            ('link_up', 'link_down', 'write', 'notification', 'location', 'metadata')),
        receipt_monotonic_ms INTEGER NOT NULL CHECK (receipt_monotonic_ms >= 0),
        source_monotonic_offset_ms INTEGER,
        source_wall_clock_unix_ms INTEGER CHECK
            (source_wall_clock_unix_ms IS NULL OR source_wall_clock_unix_ms >= 0),
        payload BLOB NOT NULL CHECK (length(payload) BETWEEN 1 AND 65536),
        payload_encoding INTEGER NOT NULL DEFAULT 0,
        payload_original_bytes INTEGER,
        PRIMARY KEY (capture_id, sequence)
    ) WITHOUT ROWID;
";

/// Structured location values remain separate from, and foreign-keyed to, raw event bytes.
pub(super) const LOCATION_SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS live_capture_location_observations (
        capture_id TEXT NOT NULL,
        sequence INTEGER NOT NULL CHECK (sequence >= 0),
        latitude_degrees REAL,
        longitude_degrees REAL,
        altitude_meters REAL,
        horizontal_accuracy_meters REAL,
        vertical_accuracy_meters REAL,
        speed_meters_per_second REAL,
        speed_accuracy_meters_per_second REAL,
        course_degrees REAL,
        course_accuracy_degrees REAL,
        simulated INTEGER CHECK (simulated IS NULL OR simulated IN (0, 1)),
        produced_by_accessory INTEGER
            CHECK (produced_by_accessory IS NULL OR produced_by_accessory IN (0, 1)),
        validation_state TEXT NOT NULL
            CHECK (validation_state IN ('not_evaluated', 'valid', 'rejected')),
        validation_reason TEXT CHECK (validation_reason IS NULL OR validation_reason IN
            ('missing_wall_clock_timestamp', 'invalid_latitude', 'invalid_longitude', 'invalid_altitude')),
        route_admission TEXT NOT NULL CHECK (route_admission IN
            ('not_evaluated', 'accepted', 'duplicate', 'out_of_order',
             'accuracy_too_low', 'unrealistic_jump')),
        raw_float_bits BLOB CHECK (raw_float_bits IS NULL OR length(raw_float_bits) = 73),
        raw_source_timestamp_bits BLOB CHECK
            (raw_source_timestamp_bits IS NULL OR length(raw_source_timestamp_bits) = 8),
        CHECK ((validation_state = 'rejected') = (validation_reason IS NOT NULL)),
        PRIMARY KEY (capture_id, sequence),
        FOREIGN KEY (capture_id, sequence)
            REFERENCES live_capture_events(capture_id, sequence) ON DELETE CASCADE
    ) WITHOUT ROWID;
";

/// Structured transport facts linked to the exact event row, with original payload kept intact.
pub(super) const BLE_SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS live_capture_ble_observations (
        capture_id TEXT NOT NULL,
        sequence INTEGER NOT NULL CHECK (sequence >= 0),
        direction TEXT NOT NULL CHECK (direction IN ('link_up', 'link_down', 'inbound', 'outbound')),
        characteristic_uuid BLOB NOT NULL CHECK (length(characteristic_uuid) = 16),
        service_uuid BLOB CHECK (service_uuid IS NULL OR length(service_uuid) = 16),
        write_mode TEXT CHECK (write_mode IS NULL OR write_mode IN ('with_response', 'without_response')),
        link_max_write_len INTEGER CHECK (link_max_write_len IS NULL OR link_max_write_len BETWEEN 0 AND 65535),
        request_target_kind TEXT CHECK (request_target_kind IS NULL OR request_target_kind IN ('local', 'vesc_can_controller')),
        request_target_controller_id INTEGER CHECK
            (request_target_controller_id IS NULL OR request_target_controller_id BETWEEN 0 AND 255),
        write_id_bits BLOB CHECK (write_id_bits IS NULL OR length(write_id_bits) = 8),
        write_disposition TEXT CHECK (write_disposition IS NULL OR write_disposition IN
            ('queued', 'submitted', 'rejected', 'cancelled')),
        transport_payload BLOB NOT NULL CHECK (length(transport_payload) <= 65536),
        raw_telemetry_json BLOB CHECK
            (raw_telemetry_json IS NULL OR length(raw_telemetry_json) <= 65536),
        CHECK (
            (request_target_kind IS NULL AND request_target_controller_id IS NULL)
            OR (request_target_kind = 'local' AND request_target_controller_id IS NULL)
            OR (request_target_kind = 'vesc_can_controller'
                AND request_target_controller_id IS NOT NULL)
        ),
        CHECK ((write_id_bits IS NULL) = (write_disposition IS NULL)),
        PRIMARY KEY (capture_id, sequence),
        FOREIGN KEY (capture_id, sequence)
            REFERENCES live_capture_events(capture_id, sequence) ON DELETE CASCADE
    ) WITHOUT ROWID;
";

/// Protocol-native decoded field slots remain independently queryable while the original
/// telemetry JSON and PEVCAP event payload preserve the exact capture representation.
pub(super) const BLE_RAW_TELEMETRY_SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS live_capture_ble_raw_telemetry_fields (
        capture_id TEXT NOT NULL,
        sequence INTEGER NOT NULL CHECK (sequence >= 0),
        field_kind TEXT NOT NULL CHECK (field_kind IN ('integer', 'float')),
        field_index INTEGER NOT NULL CHECK (field_index BETWEEN 0 AND 18),
        field_id INTEGER NOT NULL CHECK (field_id BETWEEN 0 AND 65535),
        integer_value INTEGER,
        float_value_bits BLOB CHECK (float_value_bits IS NULL OR length(float_value_bits) = 4),
        CHECK (
            (field_kind = 'integer' AND integer_value IS NOT NULL AND float_value_bits IS NULL)
            OR (field_kind = 'float' AND integer_value IS NULL AND float_value_bits IS NOT NULL)
        ),
        PRIMARY KEY (capture_id, sequence, field_kind, field_index),
        FOREIGN KEY (capture_id, sequence)
            REFERENCES live_capture_ble_observations(capture_id, sequence) ON DELETE CASCADE
    ) WITHOUT ROWID;
";

/// Rust-produced semantic snapshots stay linked to the exact BLE event and preserve provenance.
pub(super) const BLE_SEMANTIC_TELEMETRY_SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS live_capture_ble_semantic_telemetry (
        capture_id TEXT NOT NULL,
        sequence INTEGER NOT NULL CHECK (sequence >= 0),
        observed_at_ms INTEGER CHECK (observed_at_ms IS NULL OR observed_at_ms >= 0),
        provenance TEXT NOT NULL CHECK (provenance IN ('live_session', 'replay')),
        snapshot_schema_version INTEGER NOT NULL CHECK (snapshot_schema_version BETWEEN 1 AND 65535),
        library_version TEXT NOT NULL CHECK (length(CAST(library_version AS BLOB)) BETWEEN 1 AND 64),
        snapshot_json TEXT NOT NULL CHECK (json_valid(snapshot_json)),
        PRIMARY KEY (capture_id, sequence),
        FOREIGN KEY (capture_id, sequence)
            REFERENCES live_capture_ble_observations(capture_id, sequence) ON DELETE CASCADE
    ) WITHOUT ROWID;
";

fn live_capture_record_write(
    id: LiveCaptureId,
    record: PevcapRecord,
    payload: Vec<u8>,
) -> Result<super::LiveCaptureEventWrite, StorageError> {
    let kind = match record.direction {
        PevcapDirection::LinkUp => LiveCaptureEventKind::LinkUp,
        PevcapDirection::LinkDown => LiveCaptureEventKind::LinkDown,
        PevcapDirection::Inbound => LiveCaptureEventKind::Notification,
        PevcapDirection::Outbound => LiveCaptureEventKind::Write,
    };
    let receipt_monotonic_ms = record.monotonic_ms.as_milliseconds();
    let source_wall_clock_unix_ms = record
        .phone_location
        .map(|location| location.wall_clock_unix_ms)
        .filter(|timestamp| *timestamp != 0);
    validate_timestamp(receipt_monotonic_ms)?;
    if let Some(timestamp) = source_wall_clock_unix_ms {
        validate_timestamp(timestamp)?;
    }
    if payload.is_empty() || payload.len() > LIVE_CAPTURE_EVENT_LIMIT_BYTES {
        return Err(StorageError::LiveCaptureInputInvalid("event payload size"));
    }
    if record.bytes.len() > LIVE_CAPTURE_EVENT_LIMIT_BYTES {
        return Err(StorageError::LiveCaptureInputInvalid(
            "transport payload size",
        ));
    }
    Ok(super::LiveCaptureEventWrite {
        id,
        kind,
        receipt_monotonic_ms,
        source_monotonic_offset_ms: None,
        source_wall_clock_unix_ms,
        payload,
        location: None,
        ble_record: Some(Box::new(record)),
    })
}

impl RideDatabase {
    /// Starts a live capture in the existing Rust-owned database worker.
    ///
    /// The header is stored before the new identity is returned. Call this on a writer task,
    /// not an Apple callback or UI executor.
    ///
    /// # Errors
    /// Returns a queue, worker, input-bound, or SQLite error.
    pub fn begin_live_capture(
        &self,
        header_json: Vec<u8>,
        started_at_ms: u64,
    ) -> Result<LiveCaptureId, StorageError> {
        validate_timestamp(started_at_ms)?;
        if header_json.is_empty() || header_json.len() > LIVE_CAPTURE_HEADER_LIMIT_BYTES {
            return Err(StorageError::LiveCaptureInputInvalid("header size"));
        }
        let id = LiveCaptureId::new();
        self.begin_live_capture_with_id(id, header_json, started_at_ms)?;
        Ok(id)
    }

    pub(crate) fn begin_live_capture_with_id(
        &self,
        id: LiveCaptureId,
        header_json: Vec<u8>,
        started_at_ms: u64,
    ) -> Result<(), StorageError> {
        validate_timestamp(started_at_ms)?;
        if header_json.is_empty() || header_json.len() > LIVE_CAPTURE_HEADER_LIMIT_BYTES {
            return Err(StorageError::LiveCaptureInputInvalid("header size"));
        }
        self.request(|reply| Command::BeginLiveCapture {
            id,
            header_json,
            started_at_ms,
            reply,
        })
    }

    /// Appends an event; the database worker assigns its capture-local sequence transactionally.
    ///
    /// # Errors
    /// Returns a queue, worker, input-bound, inactive-session, or SQLite error.
    pub fn append_live_capture_event(
        &self,
        id: LiveCaptureId,
        kind: LiveCaptureEventKind,
        receipt_monotonic_ms: u64,
        source_monotonic_offset_ms: Option<i64>,
        source_wall_clock_unix_ms: Option<u64>,
        payload: Vec<u8>,
    ) -> Result<u64, StorageError> {
        validate_timestamp(receipt_monotonic_ms)?;
        if let Some(source_wall_clock_unix_ms) = source_wall_clock_unix_ms {
            validate_timestamp(source_wall_clock_unix_ms)?;
        }
        if payload.is_empty() || payload.len() > LIVE_CAPTURE_EVENT_LIMIT_BYTES {
            return Err(StorageError::LiveCaptureInputInvalid("event payload size"));
        }
        self.request(|reply| Command::AppendLiveCaptureEvent {
            id,
            kind,
            receipt_monotonic_ms,
            source_monotonic_offset_ms,
            source_wall_clock_unix_ms,
            payload,
            location: None,
            ble_record: None,
            reply,
        })
    }

    /// Appends a PEVCAP transport record and its queryable BLE facts atomically.
    ///
    /// # Errors
    /// Returns a queue, worker, input-bound, inactive-session, or SQLite error.
    pub fn append_live_capture_record(
        &self,
        id: LiveCaptureId,
        record: PevcapRecord,
        payload: Vec<u8>,
    ) -> Result<u64, StorageError> {
        let write = live_capture_record_write(id, record, payload)?;
        self.request(|reply| Command::AppendLiveCaptureEvent {
            id: write.id,
            kind: write.kind,
            receipt_monotonic_ms: write.receipt_monotonic_ms,
            source_monotonic_offset_ms: write.source_monotonic_offset_ms,
            source_wall_clock_unix_ms: write.source_wall_clock_unix_ms,
            payload: write.payload,
            location: write.location,
            ble_record: write.ble_record,
            reply,
        })
    }

    /// Appends queued transport records in one synced commit.
    ///
    /// # Errors
    /// Returns a queue, worker, input-bound, inactive-session, or SQLite error.
    /// A later record can fail after earlier records in the group are committed.
    pub(crate) fn append_live_capture_record_group(
        &self,
        id: LiveCaptureId,
        records: Vec<(PevcapRecord, Vec<u8>)>,
    ) -> Result<(), StorageError> {
        if records.is_empty() {
            return Ok(());
        }
        let mut events = Vec::with_capacity(records.len());
        for (record, payload) in records {
            events.push(live_capture_record_write(id, record, payload)?);
        }
        self.request(|reply| Command::AppendLiveCaptureEvents { events, reply })
    }

    /// Appends one raw location event and its typed facts in the same ordered transaction.
    ///
    /// A rejected observation is retained with its validation reason; route admission is stored
    /// independently so raw evidence is never erased by projection policy.
    ///
    /// # Errors
    /// Returns a queue, worker, input-bound, inactive-session, validation, or SQLite error.
    pub fn append_live_capture_location(
        &self,
        id: LiveCaptureId,
        receipt_monotonic_ms: u64,
        source_monotonic_offset_ms: Option<i64>,
        observation: LiveCaptureLocationObservation,
        payload: Vec<u8>,
    ) -> Result<u64, StorageError> {
        validate_timestamp(receipt_monotonic_ms)?;
        let validation_result = observation.location.canonical();
        match (observation.validation, validation_result) {
            (LiveCaptureLocationValidation::Valid, Ok(_))
            | (LiveCaptureLocationValidation::NotEvaluated, _) => {}
            (LiveCaptureLocationValidation::Rejected(expected), Err(actual))
                if expected == actual => {}
            _ => {
                return Err(StorageError::LiveCaptureInputInvalid(
                    "location validation state",
                ));
            }
        }
        let validation_is_incomplete = match observation.validation {
            LiveCaptureLocationValidation::Valid => false,
            LiveCaptureLocationValidation::NotEvaluated
            | LiveCaptureLocationValidation::Rejected(_) => true,
        };
        let admission_was_evaluated = match observation.admission {
            LiveCaptureLocationAdmission::NotEvaluated => false,
            LiveCaptureLocationAdmission::Evaluated(_) => true,
        };
        if validation_is_incomplete && admission_was_evaluated {
            return Err(StorageError::LiveCaptureInputInvalid(
                "location admission before validation",
            ));
        }
        if let Some(source_wall_clock_unix_ms) = observation.source_wall_clock_unix_ms() {
            validate_timestamp(source_wall_clock_unix_ms)?;
        }
        if payload.is_empty() || payload.len() > LIVE_CAPTURE_EVENT_LIMIT_BYTES {
            return Err(StorageError::LiveCaptureInputInvalid("event payload size"));
        }
        self.request(|reply| Command::AppendLiveCaptureEvent {
            id,
            kind: LiveCaptureEventKind::Location,
            receipt_monotonic_ms,
            source_monotonic_offset_ms,
            source_wall_clock_unix_ms: observation.source_wall_clock_unix_ms(),
            payload,
            location: Some(observation),
            ble_record: None,
            reply,
        })
    }

    /// Marks a live capture finished; retrying with the same finish time is idempotent.
    ///
    /// # Errors
    /// Returns a queue, worker, inactive-session, timestamp, or SQLite error.
    pub fn finish_live_capture(
        &self,
        id: LiveCaptureId,
        finished_at_ms: u64,
    ) -> Result<(), StorageError> {
        self.finish_live_capture_with_integrity(id, finished_at_ms, LiveCaptureIntegrity::Complete)
    }

    /// Finishes a live capture while durably preserving known writer-message loss.
    ///
    /// `Unknown` is reserved for old or interrupted captures and cannot be used to claim a
    /// successful finish.
    ///
    /// # Errors
    /// Returns a queue, worker, inactive-session, integrity, timestamp, or SQLite error.
    pub fn finish_live_capture_with_integrity(
        &self,
        id: LiveCaptureId,
        finished_at_ms: u64,
        integrity: LiveCaptureIntegrity,
    ) -> Result<(), StorageError> {
        validate_timestamp(finished_at_ms)?;
        match integrity {
            LiveCaptureIntegrity::Unknown
            | LiveCaptureIntegrity::Incomplete {
                dropped_messages: 0,
            } => return Err(StorageError::LiveCaptureInputInvalid("finish integrity")),
            LiveCaptureIntegrity::Complete | LiveCaptureIntegrity::Incomplete { .. } => {}
        }
        self.request(|reply| Command::FinishLiveCapture {
            id,
            finished_at_ms,
            integrity,
            reply,
        })
    }

    /// Commits the closed header and terminal state together, at the writer's existing durable
    /// completion acknowledgement boundary. Raw event transactions are unchanged.
    pub(crate) fn finalize_live_capture(
        &self,
        id: LiveCaptureId,
        header_json: Vec<u8>,
        finished_at_ms: u64,
        integrity: LiveCaptureIntegrity,
    ) -> Result<(), StorageError> {
        validate_timestamp(finished_at_ms)?;
        if header_json.is_empty() || header_json.len() > LIVE_CAPTURE_HEADER_LIMIT_BYTES {
            return Err(StorageError::LiveCaptureInputInvalid("header size"));
        }
        match integrity {
            LiveCaptureIntegrity::Unknown
            | LiveCaptureIntegrity::Incomplete {
                dropped_messages: 0,
            } => {
                return Err(StorageError::LiveCaptureInputInvalid("finish integrity"));
            }
            LiveCaptureIntegrity::Complete | LiveCaptureIntegrity::Incomplete { .. } => {}
        }
        self.request(|reply| Command::FinalizeLiveCapture {
            id,
            header_json,
            finished_at_ms,
            integrity,
            reply,
        })
    }

    /// Replaces the staged header after Rust applies capture metadata changes.
    ///
    /// # Errors
    /// Returns a queue, worker, size-bound, inactive-session, or SQLite error.
    pub(crate) fn update_live_capture_header(
        &self,
        id: LiveCaptureId,
        header_json: Vec<u8>,
    ) -> Result<(), StorageError> {
        if header_json.is_empty() || header_json.len() > LIVE_CAPTURE_HEADER_LIMIT_BYTES {
            return Err(StorageError::LiveCaptureInputInvalid("header size"));
        }
        self.request(|reply| Command::UpdateLiveCaptureHeader {
            id,
            header_json,
            reply,
        })
    }

    /// Reads a bounded event page together with durable capture lifecycle metadata.
    ///
    /// # Errors
    /// Returns a queue, worker, missing-capture, or SQLite error.
    pub fn live_capture(
        &self,
        id: LiveCaptureId,
        limit: QueryLimit,
    ) -> Result<LiveCaptureSnapshot, StorageError> {
        self.live_capture_page(id, None, limit)
    }

    /// Reads one bounded live-capture event page after an optional sequence cursor.
    ///
    /// The snapshot's `next_sequence` is the total number of admitted events, so a caller can
    /// determine whether another page exists without loading the entire capture.
    ///
    /// # Errors
    /// Returns a queue, worker, missing-capture, or SQLite error.
    pub fn live_capture_page(
        &self,
        id: LiveCaptureId,
        after_sequence: Option<u64>,
        limit: QueryLimit,
    ) -> Result<LiveCaptureSnapshot, StorageError> {
        let after_sequence = after_sequence
            .map(i64::try_from)
            .transpose()
            .map_err(|_| StorageError::LiveCaptureInputInvalid("sequence range"))?;
        self.request(|reply| Command::ReadLiveCapture {
            id,
            after_sequence,
            limit,
            reply,
        })
    }

    /// Writes the stored capture lines to `path` in one pass and returns their digest.
    ///
    /// # Errors
    /// Returns a queue, worker, missing-capture, active-capture, or size error.
    pub(super) fn write_live_submission_export(
        &self,
        id: LiveCaptureId,
        path: &Path,
    ) -> Result<LiveSubmissionExport, StorageError> {
        self.request(|reply| Command::WriteLiveSubmissionExport {
            id,
            path: path.to_path_buf(),
            reply,
        })
    }

    /// Returns the semantic snapshot for one event, preferring any independent retained value.
    ///
    /// If no projection row exists, the bounded original event is decoded while retaining the
    /// exact snapshot JSON string supplied by the capture producer.
    ///
    /// # Errors
    /// Returns a queue, worker, database, sequence, or bounded-materialization error.
    pub fn live_capture_semantic_telemetry(
        &self,
        id: LiveCaptureId,
        sequence: u64,
    ) -> Result<Option<PevcapSemanticTelemetry>, StorageError> {
        let sequence = i64::try_from(sequence)
            .map_err(|_| StorageError::LiveCaptureInputInvalid("sequence range"))?;
        self.request(|reply| Command::ReadLiveCaptureSemanticTelemetry {
            id,
            sequence,
            reply,
        })
    }
}

fn validate_timestamp(value: u64) -> Result<(), StorageError> {
    if i64::try_from(value).is_ok() {
        Ok(())
    } else {
        Err(StorageError::LiveCaptureInputInvalid("timestamp range"))
    }
}

pub(super) fn begin(
    connection: &Connection,
    id: LiveCaptureId,
    header_json: &[u8],
    started_at_ms: u64,
) -> Result<(), StorageError> {
    connection.execute(
        "INSERT INTO live_capture_sessions
         (capture_id, state, integrity, header_json, started_at_ms, stored_bytes)
         VALUES (?1, 'active', 'complete', ?2, ?3, ?4)",
        params![
            id.as_string(),
            header_json,
            started_at_ms,
            header_json.len()
        ],
    )?;
    Ok(())
}

pub(super) fn append(
    connection: &mut Connection,
    event: &LiveCaptureEventAppend<'_>,
) -> Result<u64, StorageError> {
    let transaction =
        connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let sequence = append_in_transaction(&transaction, event)?;
    transaction.commit()?;
    Ok(sequence)
}

/// Inserts already-queued events and syncs them once.
///
/// A failed event keeps the prefix that was saved before it. The caller sees that failure
/// after the prefix commit. An empty group, or a failure of the first event, leaves no rows.
pub(super) fn append_events(
    connection: &mut Connection,
    events: &[super::LiveCaptureEventWrite],
) -> Result<(), StorageError> {
    if events.is_empty() {
        return Ok(());
    }
    let mut transaction =
        connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    for (committed, event) in events.iter().enumerate() {
        let savepoint = transaction.savepoint()?;
        let appended = append_in_transaction(
            &savepoint,
            &LiveCaptureEventAppend {
                id: event.id,
                kind: event.kind,
                receipt_monotonic_ms: event.receipt_monotonic_ms,
                source_monotonic_offset_ms: event.source_monotonic_offset_ms,
                source_wall_clock_unix_ms: event.source_wall_clock_unix_ms,
                payload: &event.payload,
                location: event.location.as_ref(),
                ble_record: event.ble_record.as_deref(),
            },
        );
        match appended {
            Ok(_) => savepoint.commit()?,
            Err(error) => {
                drop(savepoint);
                if committed == 0 {
                    return Err(error);
                }
                transaction.commit()?;
                return Err(error);
            }
        }
    }
    transaction.commit()?;
    Ok(())
}

fn append_in_transaction(
    transaction: &Connection,
    event: &LiveCaptureEventAppend<'_>,
) -> Result<u64, StorageError> {
    let LiveCaptureEventAppend {
        id,
        kind,
        receipt_monotonic_ms,
        source_monotonic_offset_ms,
        source_wall_clock_unix_ms,
        payload,
        location,
        ble_record,
    } = event;
    let session: Option<(String, i64, i64)> = transaction
        .query_row(
            "SELECT state, next_sequence, stored_bytes FROM live_capture_sessions WHERE capture_id = ?1",
            [id.as_string()],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    let Some((state, sequence, stored_bytes)) = session else {
        return Err(StorageError::NotFound);
    };
    if state != LiveCaptureState::Active.as_str() {
        return Err(StorageError::LiveCaptureNotActive);
    }
    let sequence = u64::try_from(sequence)
        .map_err(|_| StorageError::LiveCaptureInputInvalid("sequence range"))?;
    let stored_bytes = u64::try_from(stored_bytes)
        .map_err(|_| StorageError::LiveCaptureInputInvalid("stored byte count"))?;
    let updated_bytes = stored_bytes
        .checked_add(payload.len() as u64)
        .ok_or(StorageError::LiveCaptureLimitExceeded)?;
    if updated_bytes > LIVE_CAPTURE_TOTAL_LIMIT_BYTES {
        return Err(StorageError::LiveCaptureLimitExceeded);
    }
    let next_sequence = sequence
        .checked_add(1)
        .ok_or(StorageError::LiveCaptureLimitExceeded)?;
    let stored_payload = payload::encode(payload)?;
    let changed = transaction.execute(
        "UPDATE live_capture_sessions SET next_sequence = ?1, stored_bytes = ?2
         WHERE capture_id = ?3 AND state = 'active' AND next_sequence = ?4",
        params![next_sequence, updated_bytes, id.as_string(), sequence],
    )?;
    if changed != 1 {
        return Err(StorageError::LiveCaptureNotActive);
    }
    transaction.execute(
        "INSERT INTO live_capture_events
         (capture_id, sequence, event_kind, receipt_monotonic_ms,
          source_monotonic_offset_ms, source_wall_clock_unix_ms, payload,
          payload_encoding, payload_original_bytes)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            id.as_string(),
            sequence,
            kind.as_str(),
            receipt_monotonic_ms,
            source_monotonic_offset_ms,
            source_wall_clock_unix_ms,
            stored_payload.bytes.as_ref(),
            stored_payload.encoding,
            stored_payload.original_bytes,
        ],
    )?;
    if let Some(location) = location {
        insert_location(transaction, *id, sequence, location)?;
    }
    if let Some(record) = ble_record {
        insert_ble_observation(transaction, *id, sequence, record, payload)?;
    }
    Ok(sequence)
}

fn insert_ble_observation(
    transaction: &Connection,
    id: LiveCaptureId,
    sequence: u64,
    record: &PevcapRecord,
    canonical_event_payload: &[u8],
) -> Result<(), StorageError> {
    let direction = match record.direction {
        PevcapDirection::LinkUp => "link_up",
        PevcapDirection::LinkDown => "link_down",
        PevcapDirection::Inbound => "inbound",
        PevcapDirection::Outbound => "outbound",
    };
    let write_mode = record.write_mode.map(|mode| match mode {
        WriteMode::WithResponse => "with_response",
        WriteMode::WithoutResponse => "without_response",
    });
    let (request_target_kind, request_target_controller_id) = match record.target {
        None => (None, None),
        Some(RequestTarget::Local) => (Some("local"), None),
        Some(RequestTarget::VescCanController { controller_id }) => {
            (Some("vesc_can_controller"), Some(controller_id.get()))
        }
    };
    let (write_id_bits, write_disposition) = record.write_receipt.map_or((None, None), |receipt| {
        let disposition = match receipt.disposition {
            PevcapWriteDisposition::Queued => "queued",
            PevcapWriteDisposition::Submitted => "submitted",
            PevcapWriteDisposition::Rejected => "rejected",
            PevcapWriteDisposition::Cancelled => "cancelled",
        };
        (
            Some(receipt.write_id.get().to_le_bytes().to_vec()),
            Some(disposition),
        )
    });
    let raw_telemetry_json = record
        .telemetry
        .as_ref()
        .map(serde_json::to_vec)
        .transpose()
        .map_err(|_| StorageError::LiveCaptureInputInvalid("raw telemetry encoding"))?;
    transaction.execute(
        "INSERT INTO live_capture_ble_observations
         (capture_id, sequence, direction, characteristic_uuid, service_uuid, write_mode,
          link_max_write_len, request_target_kind, request_target_controller_id, write_id_bits,
          write_disposition, transport_payload, raw_telemetry_json)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
        params![
            id.as_string(),
            sequence,
            direction,
            record.characteristic.as_bytes().as_slice(),
            record.service.map(|service| service.as_bytes().to_vec()),
            write_mode,
            record.link_max_write_len.map(TransportWriteLimit::as_bytes),
            request_target_kind,
            request_target_controller_id,
            write_id_bits,
            write_disposition,
            record.bytes.as_ref(),
            raw_telemetry_json,
        ],
    )?;
    insert_ble_telemetry(transaction, id, sequence, record, canonical_event_payload)?;
    Ok(())
}

fn insert_ble_telemetry(
    transaction: &Connection,
    id: LiveCaptureId,
    sequence: u64,
    record: &PevcapRecord,
    canonical_event_payload: &[u8],
) -> Result<(), StorageError> {
    if let Some(telemetry) = &record.semantic_telemetry {
        let snapshot_size = i64::try_from(telemetry.snapshot_json.len()).map_err(|_| {
            StorageError::InvalidStoredValue {
                field: "semantic telemetry byte length",
                value: telemetry.snapshot_json.len().to_string(),
            }
        })?;
        ensure_semantic_snapshot_size(snapshot_size)?;
    }
    if let Some(telemetry) = &record.telemetry {
        for (field_index, field) in telemetry.fields.iter().enumerate() {
            transaction.execute(
                "INSERT INTO live_capture_ble_raw_telemetry_fields
                 (capture_id, sequence, field_kind, field_index, field_id, integer_value, float_value_bits)
                 VALUES (?1, ?2, 'integer', ?3, ?4, ?5, NULL)",
                params![id.as_string(), sequence, field_index, field.id, field.value],
            )?;
        }
        for (field_index, field) in telemetry.float_fields.iter().enumerate() {
            transaction.execute(
                "INSERT INTO live_capture_ble_raw_telemetry_fields
                 (capture_id, sequence, field_kind, field_index, field_id, integer_value, float_value_bits)
                 VALUES (?1, ?2, 'float', ?3, ?4, NULL, ?5)",
                params![
                    id.as_string(),
                    sequence,
                    field_index,
                    field.id,
                    field.value_bits.to_le_bytes().as_slice(),
                ],
            )?;
        }
    }
    if let Some(telemetry) = &record.semantic_telemetry {
        if semantic_telemetry::invalid_projection(telemetry).is_some() {
            return Err(StorageError::LiveCaptureInputInvalid(
                "semantic telemetry value",
            ));
        }
        if semantic_telemetry::event_matches_projection(canonical_event_payload, telemetry) {
            return Ok(());
        }
        let provenance = match telemetry.provenance {
            cutout_core::PevcapTelemetryProvenance::LiveSession => "live_session",
            cutout_core::PevcapTelemetryProvenance::Replay => "replay",
        };
        transaction.execute(
            "INSERT INTO live_capture_ble_semantic_telemetry
             (capture_id, sequence, observed_at_ms, provenance, snapshot_schema_version,
              library_version, snapshot_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                id.as_string(),
                sequence,
                telemetry
                    .observed_at_ms
                    .map(cutout_core::MonotonicTimestamp::get),
                provenance,
                telemetry.snapshot_schema_version,
                telemetry.library_version,
                telemetry.snapshot_json,
            ],
        )?;
    }
    Ok(())
}

fn insert_location(
    transaction: &Connection,
    id: LiveCaptureId,
    sequence: u64,
    observation: &LiveCaptureLocationObservation,
) -> Result<(), StorageError> {
    let (validation_state, validation_reason) = observation.validation.as_db();
    transaction.execute(
        "INSERT INTO live_capture_location_observations
         (capture_id, sequence, latitude_degrees, longitude_degrees, altitude_meters,
          horizontal_accuracy_meters, vertical_accuracy_meters, speed_meters_per_second,
          speed_accuracy_meters_per_second, course_degrees, course_accuracy_degrees,
          simulated, produced_by_accessory, validation_state, validation_reason, route_admission,
          raw_float_bits, raw_source_timestamp_bits)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)",
        params![
            id.as_string(),
            sequence,
            finite_sql_value(observation.location.latitude_degrees),
            finite_sql_value(observation.location.longitude_degrees),
            finite_sql_value(observation.location.altitude_meters),
            finite_sql_value(
                observation
                    .location
                    .horizontal_accuracy_meters
                    .unwrap_or(f64::NAN)
            ),
            finite_sql_value(
                observation
                    .location
                    .vertical_accuracy_meters
                    .unwrap_or(f64::NAN)
            ),
            finite_sql_value(
                observation
                    .location
                    .speed_meters_per_second
                    .unwrap_or(f64::NAN)
            ),
            finite_sql_value(
                observation
                    .location
                    .speed_accuracy_meters_per_second
                    .unwrap_or(f64::NAN),
            ),
            finite_sql_value(observation.location.course_degrees.unwrap_or(f64::NAN)),
            finite_sql_value(
                observation
                    .location
                    .course_accuracy_degrees
                    .unwrap_or(f64::NAN),
            ),
            observation.simulated.map(i64::from),
            observation.produced_by_accessory.map(i64::from),
            validation_state,
            validation_reason,
            observation.admission.as_db(),
            encode_location_float_bits(&observation.location),
            observation
                .raw_source_timestamp_bits
                .map(u64::to_le_bytes)
                .map(|bytes| bytes.to_vec()),
        ],
    )?;
    Ok(())
}

fn finite_sql_value(value: f64) -> Option<f64> {
    value.is_finite().then_some(value)
}

fn encode_location_float_bits(location: &PevcapPhoneLocation) -> Vec<u8> {
    let optional_values = [
        location.horizontal_accuracy_meters,
        location.vertical_accuracy_meters,
        location.speed_meters_per_second,
        location.speed_accuracy_meters_per_second,
        location.course_degrees,
        location.course_accuracy_degrees,
    ];
    let presence = optional_values
        .iter()
        .enumerate()
        .fold(0_u8, |mask, (index, value)| {
            mask | (u8::from(value.is_some()) << index)
        });
    let values = [
        location.latitude_degrees,
        location.longitude_degrees,
        location.altitude_meters,
        optional_values[0].unwrap_or_default(),
        optional_values[1].unwrap_or_default(),
        optional_values[2].unwrap_or_default(),
        optional_values[3].unwrap_or_default(),
        optional_values[4].unwrap_or_default(),
        optional_values[5].unwrap_or_default(),
    ];
    let mut encoded = Vec::with_capacity(73);
    encoded.push(presence);
    for value in values {
        encoded.extend_from_slice(&value.to_bits().to_le_bytes());
    }
    encoded
}

fn decode_location_float_bits(
    wall_clock_unix_ms: u64,
    encoded: &[u8],
) -> Result<PevcapPhoneLocation, StorageError> {
    if encoded.len() != 73 {
        return Err(StorageError::InvalidStoredValue {
            field: "live capture location raw float bits",
            value: format!("expected 73 bytes, got {}", encoded.len()),
        });
    }
    let Some(&presence) = encoded.first() else {
        return Err(StorageError::InvalidStoredValue {
            field: "live capture location raw float bits",
            value: "missing presence mask".to_owned(),
        });
    };
    if presence & !0b0011_1111 != 0 {
        return Err(StorageError::InvalidStoredValue {
            field: "live capture location raw float presence",
            value: presence.to_string(),
        });
    }
    let float_at = |index: usize| -> Result<f64, StorageError> {
        let offset = 1 + index * 8;
        let bytes = encoded
            .get(offset..offset + 8)
            .ok_or_else(|| StorageError::InvalidStoredValue {
                field: "live capture location raw float bits",
                value: format!("missing float at index {index}"),
            })?
            .try_into()
            .map_err(|_| StorageError::InvalidStoredValue {
                field: "live capture location raw float bits",
                value: format!("invalid float at index {index}"),
            })?;
        Ok(f64::from_bits(u64::from_le_bytes(bytes)))
    };
    let optional = |index: usize| {
        ((presence & (1 << index)) != 0)
            .then(|| float_at(index + 3))
            .transpose()
    };
    Ok(PevcapPhoneLocation {
        wall_clock_unix_ms,
        latitude_degrees: float_at(0)?,
        longitude_degrees: float_at(1)?,
        altitude_meters: float_at(2)?,
        horizontal_accuracy_meters: optional(0)?,
        vertical_accuracy_meters: optional(1)?,
        speed_meters_per_second: optional(2)?,
        speed_accuracy_meters_per_second: optional(3)?,
        course_degrees: optional(4)?,
        course_accuracy_degrees: optional(5)?,
    })
}

pub(super) fn finish(
    connection: &Connection,
    id: LiveCaptureId,
    finished_at_ms: u64,
    integrity: LiveCaptureIntegrity,
) -> Result<(), StorageError> {
    let current: Option<(String, Option<u64>, String, u64)> = connection
        .query_row(
            "SELECT state, finished_at_ms, integrity, dropped_messages
             FROM live_capture_sessions WHERE capture_id = ?1",
            [id.as_string()],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()?;
    let Some((state, existing_finished_at_ms, existing_integrity, existing_dropped_messages)) =
        current
    else {
        return Err(StorageError::NotFound);
    };
    if state == LiveCaptureState::Finished.as_str()
        && existing_finished_at_ms == Some(finished_at_ms)
        && existing_integrity == integrity.as_str()
        && existing_dropped_messages == integrity.dropped_messages()
    {
        return Ok(());
    }
    if state != LiveCaptureState::Active.as_str() {
        return Err(StorageError::LiveCaptureNotActive);
    }
    let transaction = connection.unchecked_transaction()?;
    let changed = transaction.execute(
        "UPDATE live_capture_sessions
         SET state = 'finished', finished_at_ms = ?1, integrity = ?2, dropped_messages = ?3
         WHERE capture_id = ?4 AND state = 'active' AND started_at_ms <= ?1",
        params![
            finished_at_ms,
            integrity.as_str(),
            integrity.dropped_messages(),
            id.as_string()
        ],
    )?;
    if changed != 1 {
        return Err(StorageError::LiveCaptureInputInvalid(
            "finish precedes capture start",
        ));
    }
    transaction.commit()?;
    Ok(())
}

pub(super) fn update_header(
    connection: &mut Connection,
    id: LiveCaptureId,
    header_json: &[u8],
) -> Result<(), StorageError> {
    let transaction =
        connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let next_size = updated_header_size(&transaction, id, header_json)?;
    transaction.execute("UPDATE live_capture_sessions SET header_json = ?1, stored_bytes = ?2 WHERE capture_id = ?3 AND state = 'active'",
        params![header_json, next_size, id.as_string()])?;
    transaction.commit()?;
    Ok(())
}

pub(super) fn finalize(
    connection: &mut Connection,
    id: LiveCaptureId,
    header_json: &[u8],
    finished_at_ms: u64,
    integrity: LiveCaptureIntegrity,
) -> Result<(), StorageError> {
    let transaction =
        connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let next_size = updated_header_size(&transaction, id, header_json)?;
    let changed = transaction.execute(
        "UPDATE live_capture_sessions SET header_json = ?1, stored_bytes = ?2,
            state = 'finished', finished_at_ms = ?3, integrity = ?4, dropped_messages = ?5
         WHERE capture_id = ?6 AND state = 'active' AND started_at_ms <= ?3",
        params![
            header_json,
            next_size,
            finished_at_ms,
            integrity.as_str(),
            integrity.dropped_messages(),
            id.as_string()
        ],
    )?;
    if changed != 1 {
        return Err(StorageError::LiveCaptureInputInvalid(
            "finish precedes capture start",
        ));
    }
    transaction.commit()?;
    Ok(())
}

fn updated_header_size(
    connection: &Connection,
    id: LiveCaptureId,
    header_json: &[u8],
) -> Result<u64, StorageError> {
    let session: Option<(u64, u64)> = connection.query_row(
        "SELECT length(header_json), stored_bytes FROM live_capture_sessions WHERE capture_id = ?1 AND state = 'active'",
        [id.as_string()], |row| Ok((row.get(0)?, row.get(1)?))).optional()?;
    let (previous_size, stored_bytes) = session.ok_or(StorageError::LiveCaptureNotActive)?;
    let next_size = stored_bytes
        .checked_sub(previous_size)
        .and_then(|without_header| without_header.checked_add(header_json.len() as u64))
        .ok_or(StorageError::LiveCaptureLimitExceeded)?;
    if next_size > LIVE_CAPTURE_TOTAL_LIMIT_BYTES {
        return Err(StorageError::LiveCaptureLimitExceeded);
    }
    Ok(next_size)
}

struct LiveCaptureEventRow {
    sequence: u64,
    kind: String,
    receipt_monotonic_ms: u64,
    source_monotonic_offset_ms: Option<i64>,
    source_wall_clock_unix_ms: Option<u64>,
    payload: Vec<u8>,
    payload_encoding: i64,
    payload_original_bytes: Option<i64>,
    latitude_degrees: Option<f64>,
    longitude_degrees: Option<f64>,
    altitude_meters: Option<f64>,
    horizontal_accuracy_meters: Option<f64>,
    vertical_accuracy_meters: Option<f64>,
    speed_meters_per_second: Option<f64>,
    speed_accuracy_meters_per_second: Option<f64>,
    course_degrees: Option<f64>,
    course_accuracy_degrees: Option<f64>,
    simulated: Option<i64>,
    produced_by_accessory: Option<i64>,
    validation_state: Option<String>,
    validation_reason: Option<String>,
    route_admission: Option<String>,
    raw_float_bits: Option<Vec<u8>>,
    raw_source_timestamp_bits: Option<Vec<u8>>,
}

impl LiveCaptureEventRow {
    fn from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            sequence: row.get(0)?,
            kind: row.get(1)?,
            receipt_monotonic_ms: row.get(2)?,
            source_monotonic_offset_ms: row.get(3)?,
            source_wall_clock_unix_ms: row.get(4)?,
            payload: row.get(5)?,
            latitude_degrees: row.get(6)?,
            longitude_degrees: row.get(7)?,
            altitude_meters: row.get(8)?,
            horizontal_accuracy_meters: row.get(9)?,
            vertical_accuracy_meters: row.get(10)?,
            speed_meters_per_second: row.get(11)?,
            speed_accuracy_meters_per_second: row.get(12)?,
            course_degrees: row.get(13)?,
            course_accuracy_degrees: row.get(14)?,
            simulated: row.get(15)?,
            produced_by_accessory: row.get(16)?,
            validation_state: row.get(17)?,
            validation_reason: row.get(18)?,
            route_admission: row.get(19)?,
            raw_float_bits: row.get(20)?,
            raw_source_timestamp_bits: row.get(21)?,
            payload_encoding: row.get(22)?,
            payload_original_bytes: row.get(23)?,
        })
    }

    fn into_event(self) -> Result<LiveCaptureEvent, StorageError> {
        let Self {
            sequence,
            kind,
            receipt_monotonic_ms,
            source_monotonic_offset_ms,
            source_wall_clock_unix_ms,
            payload,
            payload_encoding,
            payload_original_bytes,
            latitude_degrees,
            longitude_degrees,
            altitude_meters,
            horizontal_accuracy_meters,
            vertical_accuracy_meters,
            speed_meters_per_second,
            speed_accuracy_meters_per_second,
            course_degrees,
            course_accuracy_degrees,
            simulated,
            produced_by_accessory,
            validation_state,
            validation_reason,
            route_admission,
            raw_float_bits,
            raw_source_timestamp_bits,
        } = self;
        let location = read_location_observation(
            sequence,
            source_wall_clock_unix_ms,
            LiveCaptureLocationRow {
                latitude_degrees,
                longitude_degrees,
                altitude_meters,
                horizontal_accuracy_meters,
                vertical_accuracy_meters,
                speed_meters_per_second,
                speed_accuracy_meters_per_second,
                course_degrees,
                course_accuracy_degrees,
                simulated,
                produced_by_accessory,
                validation_state,
                validation_reason,
                route_admission,
                raw_float_bits,
                raw_source_timestamp_bits,
            },
        )?;
        Ok(LiveCaptureEvent {
            sequence,
            kind: LiveCaptureEventKind::parse(&kind)?,
            receipt_monotonic_ms,
            source_monotonic_offset_ms,
            source_wall_clock_unix_ms,
            payload: payload::decode(payload, payload_encoding, payload_original_bytes)?,
            location,
        })
    }
}

struct LiveCaptureLocationRow {
    latitude_degrees: Option<f64>,
    longitude_degrees: Option<f64>,
    altitude_meters: Option<f64>,
    horizontal_accuracy_meters: Option<f64>,
    vertical_accuracy_meters: Option<f64>,
    speed_meters_per_second: Option<f64>,
    speed_accuracy_meters_per_second: Option<f64>,
    course_degrees: Option<f64>,
    course_accuracy_degrees: Option<f64>,
    simulated: Option<i64>,
    produced_by_accessory: Option<i64>,
    validation_state: Option<String>,
    validation_reason: Option<String>,
    route_admission: Option<String>,
    raw_float_bits: Option<Vec<u8>>,
    raw_source_timestamp_bits: Option<Vec<u8>>,
}

fn read_location_observation(
    sequence: u64,
    source_wall_clock_unix_ms: Option<u64>,
    mut row: LiveCaptureLocationRow,
) -> Result<Option<LiveCaptureLocationObservation>, StorageError> {
    match row.raw_float_bits.take() {
        Some(raw_float_bits) => {
            read_raw_location_observation(source_wall_clock_unix_ms, row, &raw_float_bits).map(Some)
        }
        None => read_legacy_location_observation(sequence, source_wall_clock_unix_ms, row),
    }
}

fn read_raw_location_observation(
    source_wall_clock_unix_ms: Option<u64>,
    row: LiveCaptureLocationRow,
    raw_float_bits: &[u8],
) -> Result<LiveCaptureLocationObservation, StorageError> {
    let raw_source_timestamp_bits = decode_source_timestamp_bits(row.raw_source_timestamp_bits)?;
    let simulated = parse_optional_bool(row.simulated, "location simulated flag")?;
    let produced_by_accessory =
        parse_optional_bool(row.produced_by_accessory, "location accessory flag")?;
    let validation_state = required_location_value(
        row.validation_state,
        "live capture location validation",
        "missing state",
    )?;
    let route_admission = required_location_value(
        row.route_admission,
        "live capture location admission",
        "missing state",
    )?;
    Ok(LiveCaptureLocationObservation {
        location: decode_location_float_bits(
            source_wall_clock_unix_ms.unwrap_or_default(),
            raw_float_bits,
        )?,
        raw_source_timestamp_bits,
        simulated,
        produced_by_accessory,
        validation: LiveCaptureLocationValidation::from_db(
            &validation_state,
            row.validation_reason.as_deref(),
        )?,
        admission: LiveCaptureLocationAdmission::from_db(&route_admission)?,
    })
}

fn read_legacy_location_observation(
    sequence: u64,
    source_wall_clock_unix_ms: Option<u64>,
    row: LiveCaptureLocationRow,
) -> Result<Option<LiveCaptureLocationObservation>, StorageError> {
    let LiveCaptureLocationRow {
        latitude_degrees,
        longitude_degrees,
        altitude_meters,
        horizontal_accuracy_meters,
        vertical_accuracy_meters,
        speed_meters_per_second,
        speed_accuracy_meters_per_second,
        course_degrees,
        course_accuracy_degrees,
        simulated,
        produced_by_accessory,
        validation_state,
        validation_reason,
        route_admission,
        raw_float_bits: _,
        raw_source_timestamp_bits,
    } = row;
    let location = match (latitude_degrees, longitude_degrees, altitude_meters) {
        (None, None, None) => {
            if horizontal_accuracy_meters.is_some()
                || vertical_accuracy_meters.is_some()
                || speed_meters_per_second.is_some()
                || speed_accuracy_meters_per_second.is_some()
                || course_degrees.is_some()
                || course_accuracy_degrees.is_some()
                || simulated.is_some()
                || produced_by_accessory.is_some()
                || validation_state.is_some()
                || validation_reason.is_some()
                || route_admission.is_some()
                || raw_source_timestamp_bits.is_some()
            {
                return Err(StorageError::InvalidStoredValue {
                    field: "live capture location row",
                    value: format!("partial observation at sequence {sequence}"),
                });
            }
            None
        }
        (Some(latitude_degrees), Some(longitude_degrees), Some(altitude_meters)) => {
            let simulated = parse_optional_bool(simulated, "location simulated flag")?;
            let produced_by_accessory =
                parse_optional_bool(produced_by_accessory, "location accessory flag")?;
            let validation_state =
                validation_state.ok_or_else(|| StorageError::InvalidStoredValue {
                    field: "live capture location validation",
                    value: "missing state".to_owned(),
                })?;
            let route_admission =
                route_admission.ok_or_else(|| StorageError::InvalidStoredValue {
                    field: "live capture location admission",
                    value: "missing state".to_owned(),
                })?;
            Some(LiveCaptureLocationObservation {
                location: PevcapPhoneLocation {
                    wall_clock_unix_ms: source_wall_clock_unix_ms.unwrap_or_default(),
                    latitude_degrees,
                    longitude_degrees,
                    altitude_meters,
                    horizontal_accuracy_meters,
                    vertical_accuracy_meters,
                    speed_meters_per_second,
                    speed_accuracy_meters_per_second,
                    course_degrees,
                    course_accuracy_degrees,
                },
                raw_source_timestamp_bits: decode_source_timestamp_bits(raw_source_timestamp_bits)?,
                simulated,
                produced_by_accessory,
                validation: LiveCaptureLocationValidation::from_db(
                    &validation_state,
                    validation_reason.as_deref(),
                )?,
                admission: LiveCaptureLocationAdmission::from_db(&route_admission)?,
            })
        }
        _ => {
            return Err(StorageError::InvalidStoredValue {
                field: "live capture location row",
                value: format!("partial coordinates at sequence {sequence}"),
            });
        }
    };
    Ok(location)
}

fn decode_source_timestamp_bits(encoded: Option<Vec<u8>>) -> Result<Option<u64>, StorageError> {
    encoded
        .map(|encoded| {
            let bytes: [u8; 8] = encoded.try_into().map_err(|encoded: Vec<u8>| {
                StorageError::InvalidStoredValue {
                    field: "live capture location source timestamp bits",
                    value: format!("expected 8 bytes, got {}", encoded.len()),
                }
            })?;
            Ok(u64::from_le_bytes(bytes))
        })
        .transpose()
}

fn required_location_value(
    value: Option<String>,
    field: &'static str,
    missing: &'static str,
) -> Result<String, StorageError> {
    value.ok_or_else(|| StorageError::InvalidStoredValue {
        field,
        value: missing.to_owned(),
    })
}

pub(super) fn write_submission_export(
    connection: &Connection,
    id: LiveCaptureId,
    path: &Path,
) -> Result<LiveSubmissionExport, StorageError> {
    fn push(
        file: &mut impl Write,
        digest: &mut Sha256,
        bytes: &mut u64,
        data: &[u8],
    ) -> Result<(), StorageError> {
        let next = bytes
            .checked_add(u64::try_from(data.len()).unwrap_or(u64::MAX))
            .ok_or(StorageError::LiveCaptureLimitExceeded)?;
        if next > LIVE_CAPTURE_TOTAL_LIMIT_BYTES {
            return Err(StorageError::LiveCaptureLimitExceeded);
        }
        file.write_all(data)?;
        digest.update(data);
        *bytes = next;
        Ok(())
    }

    let header: Option<(String, Vec<u8>, u64)> = connection
        .query_row(
            "SELECT state, header_json, next_sequence
             FROM live_capture_sessions WHERE capture_id = ?1",
            [id.as_string()],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    let Some((state, header_json, next_sequence)) = header else {
        return Err(StorageError::NotFound);
    };
    if state == "active" || next_sequence == 0 {
        return Err(StorageError::LiveCaptureNotActive);
    }

    let header =
        std::str::from_utf8(&header_json).map_err(|_| StorageError::InvalidStoredValue {
            field: "live capture header",
            value: "not utf-8".to_owned(),
        })?;
    let mut file = std::io::BufWriter::new(std::fs::File::create(path)?);
    let mut digest = Sha256::new();
    let mut bytes = 0_u64;
    push(&mut file, &mut digest, &mut bytes, header.as_bytes())?;
    push(&mut file, &mut digest, &mut bytes, b"\n")?;
    let mut statement = connection.prepare(
        "SELECT sequence, payload, payload_encoding, payload_original_bytes
         FROM live_capture_events
         WHERE capture_id = ?1
         ORDER BY sequence",
    )?;
    let mut rows = statement.query([id.as_string()])?;
    let mut expected = 0_u64;
    while let Some(row) = rows.next()? {
        let sequence: u64 = row.get(0)?;
        if sequence != expected {
            return Err(StorageError::PevcapCaptureIntegrity(
                "live capture payload is incomplete".to_owned(),
            ));
        }
        expected = expected
            .checked_add(1)
            .ok_or(StorageError::LiveCaptureLimitExceeded)?;
        let payload = payload::decode(row.get(1)?, row.get(2)?, row.get(3)?)?;
        push(&mut file, &mut digest, &mut bytes, &payload)?;
        push(&mut file, &mut digest, &mut bytes, b"\n")?;
    }
    if expected != next_sequence {
        return Err(StorageError::PevcapCaptureIntegrity(
            "live capture payload is incomplete".to_owned(),
        ));
    }
    file.flush()?;
    Ok(LiveSubmissionExport {
        digest: hex::encode(digest.finalize()),
        bytes,
        events: expected,
    })
}

pub(super) fn read(
    connection: &Connection,
    id: LiveCaptureId,
    after_sequence: Option<i64>,
    limit: QueryLimit,
) -> Result<LiveCaptureSnapshot, StorageError> {
    let header: Option<LiveCaptureHeaderRow> = connection
        .query_row(
            "SELECT state, integrity, dropped_messages, header_json, started_at_ms,
                    finished_at_ms, next_sequence
             FROM live_capture_sessions WHERE capture_id = ?1",
            [id.as_string()],
            |row| {
                Ok(LiveCaptureHeaderRow {
                    state: row.get(0)?,
                    integrity: row.get(1)?,
                    dropped_messages: row.get(2)?,
                    header_json: row.get(3)?,
                    started_at_ms: row.get(4)?,
                    finished_at_ms: row.get(5)?,
                    next_sequence: row.get(6)?,
                })
            },
        )
        .optional()?;
    let Some(header) = header else {
        return Err(StorageError::NotFound);
    };
    let mut statement = connection.prepare(
        "SELECT event.sequence, event.event_kind, event.receipt_monotonic_ms,
                event.source_monotonic_offset_ms, event.source_wall_clock_unix_ms, event.payload,
                location.latitude_degrees, location.longitude_degrees, location.altitude_meters,
                location.horizontal_accuracy_meters, location.vertical_accuracy_meters,
                location.speed_meters_per_second, location.speed_accuracy_meters_per_second,
                location.course_degrees, location.course_accuracy_degrees,
                location.simulated, location.produced_by_accessory,
                location.validation_state, location.validation_reason, location.route_admission,
                location.raw_float_bits, location.raw_source_timestamp_bits,
                event.payload_encoding, event.payload_original_bytes
         FROM live_capture_events AS event
         LEFT JOIN live_capture_location_observations AS location
           ON location.capture_id = event.capture_id AND location.sequence = event.sequence
         WHERE event.capture_id = ?1 AND event.sequence > COALESCE(?2, -1)
         ORDER BY event.sequence LIMIT ?3",
    )?;
    let rows = statement.query_map(
        params![id.as_string(), after_sequence, limit.get()],
        LiveCaptureEventRow::from_row,
    )?;
    let events = rows
        .map(|row| row?.into_event())
        .collect::<Result<Vec<_>, StorageError>>()?;
    Ok(LiveCaptureSnapshot {
        id,
        state: LiveCaptureState::parse(&header.state)?,
        integrity: LiveCaptureIntegrity::parse(&header.integrity, header.dropped_messages)?,
        header_json: header.header_json,
        started_at_ms: header.started_at_ms,
        finished_at_ms: header.finished_at_ms,
        next_sequence: header.next_sequence,
        events,
    })
}

/// Reads a semantic projection without materializing legacy unbounded snapshot text.
pub(super) fn read_semantic_telemetry(
    connection: &Connection,
    id: LiveCaptureId,
    sequence: i64,
) -> Result<Option<PevcapSemanticTelemetry>, StorageError> {
    let transaction = connection.unchecked_transaction()?;
    let projection_size: Option<i64> = transaction
        .query_row(
            "SELECT length(CAST(snapshot_json AS BLOB))
             FROM live_capture_ble_semantic_telemetry
             WHERE capture_id = ?1 AND sequence = ?2",
            params![id.as_string(), sequence],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(snapshot_size) = projection_size {
        ensure_semantic_snapshot_size(snapshot_size)?;
        let projection = transaction.query_row(
            "SELECT observed_at_ms, provenance, snapshot_schema_version, library_version, snapshot_json
             FROM live_capture_ble_semantic_telemetry
             WHERE capture_id = ?1 AND sequence = ?2",
            params![id.as_string(), sequence],
            |row| {
                Ok((
                    row.get::<_, Option<u64>>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, u16>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                ))
            },
        )?;
        let provenance = match projection.1.as_str() {
            "live_session" => cutout_core::PevcapTelemetryProvenance::LiveSession,
            "replay" => cutout_core::PevcapTelemetryProvenance::Replay,
            value => {
                return Err(StorageError::InvalidStoredValue {
                    field: "semantic telemetry provenance",
                    value: value.to_owned(),
                });
            }
        };
        let telemetry = PevcapSemanticTelemetry {
            observed_at_ms: projection.0.map(cutout_core::MonotonicTimestamp::new),
            provenance,
            snapshot_schema_version: projection.2,
            library_version: projection.3,
            snapshot_json: projection.4,
        };
        if let Some(field) = semantic_telemetry::invalid_projection(&telemetry) {
            return Err(StorageError::InvalidStoredValue {
                field,
                value: "projection violates its storage contract".to_owned(),
            });
        }
        return Ok(Some(telemetry));
    }

    let event_metadata: Option<(i64, i64, Option<i64>)> = transaction
        .query_row(
            "SELECT length(payload), payload_encoding, payload_original_bytes
             FROM live_capture_events WHERE capture_id = ?1 AND sequence = ?2",
            params![id.as_string(), sequence],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    let Some((physical_size, encoding, original_size)) = event_metadata else {
        return Ok(None);
    };
    ensure_semantic_snapshot_size(physical_size)?;
    if let Some(original_size) = original_size {
        ensure_semantic_snapshot_size(original_size)?;
    }
    let stored_payload: Vec<u8> = transaction.query_row(
        "SELECT payload FROM live_capture_events WHERE capture_id = ?1 AND sequence = ?2",
        params![id.as_string(), sequence],
        |row| row.get(0),
    )?;
    let payload = payload::decode(stored_payload, encoding, original_size)?;
    Ok(semantic_telemetry_from_event(&payload))
}

fn ensure_semantic_snapshot_size(actual: i64) -> Result<(), StorageError> {
    let actual = u64::try_from(actual).map_err(|_| StorageError::InvalidStoredValue {
        field: "semantic telemetry byte length",
        value: actual.to_string(),
    })?;
    let limit = u64::try_from(LIVE_CAPTURE_EVENT_LIMIT_BYTES)
        .map_err(|_| StorageError::InvalidDatabaseIdentity)?;
    if actual > limit {
        return Err(StorageError::PevcapLimitExceeded {
            resource: "semantic telemetry bytes",
            limit,
            actual,
        });
    }
    Ok(())
}

/// Returns the bounded semantic telemetry encoded in one canonical record event.
pub(super) fn semantic_telemetry_from_event(payload: &[u8]) -> Option<PevcapSemanticTelemetry> {
    semantic_telemetry::event_telemetry(payload)
}

/// Confirms that an event carries the exact valid value represented by a legacy projection row.
pub(super) fn semantic_telemetry_matches_event(
    payload: &[u8],
    projection: &PevcapSemanticTelemetry,
) -> bool {
    semantic_telemetry::event_matches_projection(payload, projection)
}

fn parse_optional_bool(
    value: Option<i64>,
    field: &'static str,
) -> Result<Option<bool>, StorageError> {
    value
        .map(|value| match value {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(StorageError::InvalidStoredValue {
                field,
                value: value.to_string(),
            }),
        })
        .transpose()
}

struct LiveCaptureHeaderRow {
    state: String,
    integrity: String,
    dropped_messages: u64,
    header_json: Vec<u8>,
    started_at_ms: u64,
    finished_at_ms: Option<u64>,
    next_sequence: u64,
}

pub(super) fn interrupt_active(connection: &Connection) -> Result<(), StorageError> {
    connection.execute(
        "UPDATE live_capture_sessions SET state = 'interrupted', integrity = 'unknown'
         WHERE state = 'active'",
        [],
    )?;
    Ok(())
}
#[cfg(test)]
mod semantic_telemetry_storage_tests {
    use super::*;
    use cutout_core::{GattChannel, MonotonicTimestamp, PevcapSemanticTelemetry};
    use rusqlite::Connection;

    #[test]
    fn repeated_semantic_snapshots_are_not_duplicated_when_event_is_canonical() {
        let mut connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(&format!(
                "{SCHEMA}{LOCATION_SCHEMA}{BLE_SCHEMA}{BLE_RAW_TELEMETRY_SCHEMA}{BLE_SEMANTIC_TELEMETRY_SCHEMA}"
            ))
            .unwrap();
        let id = LiveCaptureId::new();
        begin(&connection, id, b"{}", 100).unwrap();
        let characteristic = GattChannel::from_bytes([0x11; 16]);
        let service = GattChannel::from_bytes([0x22; 16]);
        let snapshot_json = format!(
            "{{\"sensors\":[{}]}}",
            (0..24)
                .map(|index| format!(
                    "{{\"controller\":{index},\"rpm\":{},\"temperature_c\":23.125,\"source\":\"reported\"}}",
                    index * 137
                ))
                .collect::<Vec<_>>()
                .join(",")
        );

        let mut payloads = Vec::new();
        for sequence in 0..8_u64 {
            let telemetry = PevcapSemanticTelemetry {
                observed_at_ms: Some(MonotonicTimestamp::new(500 + sequence)),
                provenance: cutout_core::PevcapTelemetryProvenance::LiveSession,
                snapshot_schema_version: 2,
                library_version: "test-build".to_owned(),
                snapshot_json: snapshot_json.clone(),
            };
            let record = PevcapRecord::inbound_notification(
                MonotonicTimestamp::new(500 + sequence),
                characteristic,
                service,
                vec![1, 2, 3, 4],
            )
            .with_semantic_telemetry(telemetry);
            let payload = record.to_jsonl_line().unwrap().into_bytes();
            payloads.push(payload.clone());
            append(
                &mut connection,
                &LiveCaptureEventAppend {
                    id,
                    kind: LiveCaptureEventKind::Notification,
                    receipt_monotonic_ms: 500 + sequence,
                    source_monotonic_offset_ms: None,
                    source_wall_clock_unix_ms: None,
                    payload: &payload,
                    location: None,
                    ble_record: Some(&record),
                },
            )
            .unwrap();
        }

        let semantic_rows: u64 = connection
            .query_row(
                "SELECT COUNT(*) FROM live_capture_ble_semantic_telemetry WHERE capture_id = ?1",
                [id.as_string()],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(semantic_rows, 0);

        let events = read(&connection, id, None, QueryLimit::new(8).unwrap()).unwrap();
        assert_eq!(events.events.len(), 8);
        assert_eq!(
            events
                .events
                .into_iter()
                .map(|event| event.payload)
                .collect::<Vec<_>>(),
            payloads
        );
        for sequence in 0..8_i64 {
            let recovered = read_semantic_telemetry(&connection, id, sequence)
                .unwrap()
                .expect("semantic telemetry is recovered from the canonical event");
            assert_eq!(
                recovered.provenance,
                cutout_core::PevcapTelemetryProvenance::LiveSession
            );
            assert_eq!(recovered.snapshot_schema_version, 2);
            assert_eq!(recovered.library_version, "test-build");
            assert_eq!(recovered.snapshot_json, snapshot_json);
            assert_eq!(
                recovered.observed_at_ms,
                Some(MonotonicTimestamp::new(500 + sequence.cast_unsigned()))
            );
        }
    }

    #[test]
    fn independent_projection_wins_when_event_payload_does_not_match_or_decode() {
        let mut connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(&format!(
                "{SCHEMA}{LOCATION_SCHEMA}{BLE_SCHEMA}{BLE_RAW_TELEMETRY_SCHEMA}{BLE_SEMANTIC_TELEMETRY_SCHEMA}"
            ))
            .unwrap();
        let id = LiveCaptureId::new();
        begin(&connection, id, b"{}", 100).unwrap();
        let telemetry = PevcapSemanticTelemetry {
            observed_at_ms: Some(MonotonicTimestamp::new(42)),
            provenance: cutout_core::PevcapTelemetryProvenance::Replay,
            snapshot_schema_version: 4,
            library_version: "independent-projection".to_owned(),
            snapshot_json: "{ \"speed\": 1.00 }".to_owned(),
        };
        let record = PevcapRecord::inbound_notification(
            MonotonicTimestamp::new(42),
            GattChannel::from_bytes([0x11; 16]),
            GattChannel::from_bytes([0x22; 16]),
            vec![1],
        )
        .with_semantic_telemetry(telemetry.clone());
        append(
            &mut connection,
            &LiveCaptureEventAppend {
                id,
                kind: LiveCaptureEventKind::Notification,
                receipt_monotonic_ms: 42,
                source_monotonic_offset_ms: None,
                source_wall_clock_unix_ms: None,
                payload: b"X'0001FEFF'",
                location: None,
                ble_record: Some(&record),
            },
        )
        .unwrap();
        assert_eq!(
            read_semantic_telemetry(&connection, id, 0).unwrap(),
            Some(telemetry.clone())
        );
        let oversized_snapshot = format!(
            "{{\"retained\":\"{}\"}}",
            "x".repeat(LIVE_CAPTURE_EVENT_LIMIT_BYTES)
        );
        connection
            .execute(
                "UPDATE live_capture_ble_semantic_telemetry SET snapshot_json = ?1
                 WHERE capture_id = ?2 AND sequence = 0",
                params![oversized_snapshot, id.as_string()],
            )
            .unwrap();
        assert!(matches!(
            read_semantic_telemetry(&connection, id, 0),
            Err(StorageError::PevcapLimitExceeded {
                resource: "semantic telemetry bytes",
                ..
            })
        ));
        let retained_rows: u64 = connection
            .query_row(
                "SELECT COUNT(*) FROM live_capture_ble_semantic_telemetry WHERE capture_id = ?1",
                [id.as_string()],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(retained_rows, 1);
    }

    #[test]
    fn canonical_omission_does_not_bypass_projection_metadata_constraints() {
        let mut connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(&format!(
                "{SCHEMA}{LOCATION_SCHEMA}{BLE_SCHEMA}{BLE_RAW_TELEMETRY_SCHEMA}{BLE_SEMANTIC_TELEMETRY_SCHEMA}"
            ))
            .unwrap();
        let id = LiveCaptureId::new();
        begin(&connection, id, b"{}", 100).unwrap();
        let characteristic = GattChannel::from_bytes([0x11; 16]);
        let service = GattChannel::from_bytes([0x22; 16]);
        let mut invalid_values = Vec::new();
        let mut invalid = PevcapSemanticTelemetry {
            observed_at_ms: Some(MonotonicTimestamp::new(42)),
            provenance: cutout_core::PevcapTelemetryProvenance::LiveSession,
            snapshot_schema_version: 1,
            library_version: "test-build".to_owned(),
            snapshot_json: "{}".to_owned(),
        };
        invalid.snapshot_schema_version = 0;
        invalid_values.push(invalid.clone());
        invalid.snapshot_schema_version = 1;
        invalid.library_version.clear();
        invalid_values.push(invalid.clone());
        invalid.library_version = "x".repeat(65);
        invalid_values.push(invalid.clone());
        invalid.library_version = "test-build".to_owned();
        invalid.observed_at_ms = Some(MonotonicTimestamp::new(i64::MAX as u64 + 1));
        invalid_values.push(invalid);

        for telemetry in invalid_values {
            let record = PevcapRecord::inbound_notification(
                MonotonicTimestamp::new(42),
                characteristic,
                service,
                vec![1, 2, 3],
            )
            .with_semantic_telemetry(telemetry);
            let payload = record.to_jsonl_line().unwrap().into_bytes();
            assert!(matches!(
                append(
                    &mut connection,
                    &LiveCaptureEventAppend {
                        id,
                        kind: LiveCaptureEventKind::Notification,
                        receipt_monotonic_ms: 42,
                        source_monotonic_offset_ms: None,
                        source_wall_clock_unix_ms: None,
                        payload: &payload,
                        location: None,
                        ble_record: Some(&record),
                    }
                ),
                Err(StorageError::LiveCaptureInputInvalid(
                    "semantic telemetry value"
                ))
            ));
        }
        let (next_sequence, event_rows, semantic_rows): (u64, u64, u64) = connection
            .query_row(
                "SELECT next_sequence,
                        (SELECT COUNT(*) FROM live_capture_events WHERE capture_id = ?1),
                        (SELECT COUNT(*) FROM live_capture_ble_semantic_telemetry WHERE capture_id = ?1)
                 FROM live_capture_sessions WHERE capture_id = ?1",
                [id.as_string()],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();
        assert_eq!((next_sequence, event_rows, semantic_rows), (0, 0, 0));
    }

    #[test]
    fn corrupt_compressed_canonical_event_is_not_reported_as_missing_semantics() {
        let mut connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(&format!(
                "{SCHEMA}{LOCATION_SCHEMA}{BLE_SCHEMA}{BLE_RAW_TELEMETRY_SCHEMA}{BLE_SEMANTIC_TELEMETRY_SCHEMA}"
            ))
            .unwrap();
        let id = LiveCaptureId::new();
        begin(&connection, id, b"{}", 100).unwrap();
        let telemetry = PevcapSemanticTelemetry {
            observed_at_ms: Some(MonotonicTimestamp::new(42)),
            provenance: cutout_core::PevcapTelemetryProvenance::LiveSession,
            snapshot_schema_version: 1,
            library_version: "test-build".to_owned(),
            snapshot_json: format!("{{\"state\":\"{}\"}}", "active".repeat(500)),
        };
        let record = PevcapRecord::inbound_notification(
            MonotonicTimestamp::new(42),
            GattChannel::from_bytes([0x11; 16]),
            GattChannel::from_bytes([0x22; 16]),
            vec![1, 2, 3],
        )
        .with_semantic_telemetry(telemetry);
        let payload = record.to_jsonl_line().unwrap().into_bytes();
        append(
            &mut connection,
            &LiveCaptureEventAppend {
                id,
                kind: LiveCaptureEventKind::Notification,
                receipt_monotonic_ms: 42,
                source_monotonic_offset_ms: None,
                source_wall_clock_unix_ms: None,
                payload: &payload,
                location: None,
                ble_record: Some(&record),
            },
        )
        .unwrap();

        let (mut stored, encoding, original_size): (Vec<u8>, i64, Option<i64>) = connection
            .query_row(
                "SELECT payload, payload_encoding, payload_original_bytes
                 FROM live_capture_events WHERE capture_id = ?1 AND sequence = 0",
                [id.as_string()],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();
        assert_eq!(encoding, 1, "fixture event uses the bounded codec");
        let original_size = original_size.unwrap();
        *stored.last_mut().unwrap() ^= 1;
        connection
            .execute(
                "UPDATE live_capture_events SET payload = ?1
                 WHERE capture_id = ?2 AND sequence = 0",
                params![stored, id.as_string()],
            )
            .unwrap();

        assert!(matches!(
            read_semantic_telemetry(&connection, id, 0),
            Err(StorageError::InvalidStoredValue {
                field: "live capture payload encoding",
                ..
            })
        ));
        assert_eq!(original_size, i64::try_from(payload.len()).unwrap());
    }
}
