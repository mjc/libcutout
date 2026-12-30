//! Compact SQLite persistence and pre-thinning reconstruction for synchronized ride telemetry.

use super::{Reply, RideId, StorageError, state_from_db};
use cutout_core::{
    BatteryCurrent, Measured, RideMeasurementSample, RideOperatingState, ValueQuality, ValueSource,
    VerificationStatus, Voltage,
};
use cutout_ride_maps::RideLifecycleState;
use rusqlite::{Connection, OptionalExtension, params};

/// Maximum number of raw synchronized telemetry samples stored per ride.
pub const MAX_RIDE_TELEMETRY_SAMPLES_PER_RIDE: u64 = 250_000;

const MAX_BATCH_ATTEMPTS: usize = 2;

#[cfg(any(test, feature = "test-support"))]
static INJECTED_BEGIN_FAILURES: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

#[cfg(any(test, feature = "test-support"))]
static INJECTED_COMMIT_FAILURES: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

#[cfg(any(test, feature = "test-support"))]
pub(super) fn inject_begin_failures(count: usize) {
    INJECTED_BEGIN_FAILURES.store(count, std::sync::atomic::Ordering::Release);
}

#[cfg(any(test, feature = "test-support"))]
pub(super) fn inject_commit_failures(count: usize) {
    INJECTED_COMMIT_FAILURES.store(count, std::sync::atomic::Ordering::Release);
}

#[cfg(any(test, feature = "test-support"))]
pub(super) fn clear_injected_failures() {
    INJECTED_BEGIN_FAILURES.store(0, std::sync::atomic::Ordering::Release);
    INJECTED_COMMIT_FAILURES.store(0, std::sync::atomic::Ordering::Release);
}

#[cfg(any(test, feature = "test-support"))]
fn take_injected_failure(
    counter: &std::sync::atomic::AtomicUsize,
    label: &str,
) -> Option<StorageError> {
    let mut current = counter.load(std::sync::atomic::Ordering::Acquire);
    while current > 0 {
        match counter.compare_exchange_weak(
            current,
            current - 1,
            std::sync::atomic::Ordering::AcqRel,
            std::sync::atomic::Ordering::Acquire,
        ) {
            Ok(_) => {
                return Some(StorageError::Sqlite(rusqlite::Error::SqliteFailure(
                    rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_BUSY),
                    Some(label.to_owned()),
                )));
            }
            Err(actual) => current = actual,
        }
    }
    None
}

/// Schema definition for synchronized ride electrical and speed observations.
pub(super) const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS ride_telemetry_samples (
        ride_id TEXT NOT NULL REFERENCES rides(id) ON DELETE CASCADE,
        sequence INTEGER NOT NULL CHECK (sequence >= 0),
        segment_id INTEGER NOT NULL CHECK (segment_id >= 0),
        pack_id INTEGER CHECK (pack_id IS NULL OR pack_id >= 0),
        monotonic_ms INTEGER NOT NULL CHECK (monotonic_ms >= 0),
        wall_clock_ms INTEGER NOT NULL CHECK (wall_clock_ms >= 0),
        voltage_mv INTEGER,
        voltage_meta INTEGER CHECK (voltage_meta IS NULL OR voltage_meta BETWEEN 0 AND 255),
        battery_current_kind INTEGER CHECK (battery_current_kind IS NULL OR battery_current_kind BETWEEN 0 AND 3),
        battery_current_ma INTEGER CHECK (battery_current_ma IS NULL OR battery_current_ma >= 0),
        battery_current_meta INTEGER CHECK (battery_current_meta IS NULL OR battery_current_meta BETWEEN 0 AND 255),
        operating_state INTEGER NOT NULL CHECK (operating_state BETWEEN 0 AND 4),
        charger_connected INTEGER CHECK (charger_connected IS NULL OR charger_connected IN (0, 1)),
        phase_current_ma INTEGER,
        pwm_permille INTEGER CHECK (pwm_permille IS NULL OR pwm_permille BETWEEN 0 AND 1000),
        wheel_speed_mm_per_s INTEGER,
        gps_speed_mm_per_s INTEGER,
        battery_percent INTEGER CHECK (battery_percent IS NULL OR battery_percent BETWEEN 0 AND 100),
        PRIMARY KEY (ride_id, sequence)
    ) WITHOUT ROWID;
";

/// Synchronized ride telemetry observation staged for persistence.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RideTelemetrySampleWrite {
    /// Identifier of the ride receiving this observation.
    pub ride_id: RideId,
    /// Explicit segment identifier when known; defaults to the ride's active segment.
    pub segment_id: Option<u32>,
    /// Ride-local pack continuity key, bumped when changing vehicle or pack configuration.
    pub pack_id: Option<u32>,
    /// Monotonic observation timestamp in milliseconds.
    pub monotonic_ms: u64,
    /// Wall-clock Unix observation timestamp in milliseconds.
    pub wall_clock_ms: u64,
    /// Pack voltage measurement when fresh and present.
    pub voltage: Option<Measured<Voltage>>,
    /// Directed battery current measurement when fresh and present.
    pub battery_current: Option<Measured<BatteryCurrent>>,
    /// Resolved vehicle operating context at the observation timestamp.
    pub operating_state: RideOperatingState,
    /// Explicit charger connection evidence (`None` preserves unknown).
    pub charger_connected: Option<bool>,
    /// Signed motor phase current in milliamps.
    pub phase_current_ma: Option<i32>,
    /// Instantaneous PWM duty in permille (`0..=1_000`).
    pub pwm_permille: Option<u16>,
    /// Wheel speed magnitude/signed velocity in millimetres per second.
    pub wheel_speed_mm_per_s: Option<i32>,
    /// Contemporaneous GPS speed in millimetres per second when available.
    pub gps_speed_mm_per_s: Option<i32>,
    /// Battery state-of-charge percentage (`0..=100`) when fresh and present.
    pub battery_percent: Option<u8>,
}

/// Stored raw sample reconstructed for ride history analytics before display thinning.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct StoredRideTelemetrySample {
    pub(super) segment_id: u32,
    pub(super) pack_id: Option<u32>,
    pub(super) monotonic_ms: u64,
    pub(super) wall_clock_ms: u64,
    pub(super) voltage: Option<Measured<Voltage>>,
    pub(super) battery_current: Option<Measured<BatteryCurrent>>,
    pub(super) operating_state: RideOperatingState,
    pub(super) charger_connected: Option<bool>,
    pub(super) phase_current_ma: Option<i32>,
    pub(super) pwm_permille: Option<u16>,
    pub(super) wheel_speed_mm_per_s: Option<i32>,
    pub(super) gps_speed_mm_per_s: Option<i32>,
    pub(super) battery_percent: Option<u8>,
}

impl StoredRideTelemetrySample {
    pub(super) const fn to_core_sample(self, elapsed_ms: u64) -> RideMeasurementSample {
        RideMeasurementSample {
            elapsed_ms,
            segment_id: self.segment_id,
            pack_id: self.pack_id,
            voltage: self.voltage,
            battery_current: self.battery_current,
            operating_state: self.operating_state,
            charger_connected: self.charger_connected,
            phase_current_ma: self.phase_current_ma,
            pwm_permille: self.pwm_permille,
            wheel_speed_mm_per_s: self.wheel_speed_mm_per_s,
            gps_speed_mm_per_s: self.gps_speed_mm_per_s,
        }
    }
}

pub(super) fn ensure_schema(connection: &Connection) -> Result<(), StorageError> {
    connection.execute_batch(SCHEMA)?;
    Ok(())
}

pub(super) fn delete_for_ride(
    connection: &Connection,
    ride_id: RideId,
) -> Result<(), StorageError> {
    connection.execute(
        "DELETE FROM ride_telemetry_samples WHERE ride_id = ?1",
        [ride_id.uuid().to_string()],
    )?;
    Ok(())
}

pub(super) fn record_sample(
    connection: &mut Connection,
    sample: &RideTelemetrySampleWrite,
) -> Result<(), StorageError> {
    let transaction =
        connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    record_sample_in_transaction(&transaction, sample)?;
    transaction.commit()?;
    Ok(())
}

enum BatchFailure {
    Begin(StorageError),
    Commit {
        outcomes: Vec<Result<(), StorageError>>,
        error: StorageError,
    },
}

fn begin_measurement_transaction(
    connection: &mut Connection,
) -> Result<rusqlite::Transaction<'_>, StorageError> {
    #[cfg(any(test, feature = "test-support"))]
    if let Some(error) = take_injected_failure(&INJECTED_BEGIN_FAILURES, "injected begin failure") {
        return Err(error);
    }
    Ok(connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?)
}

fn commit_measurement_transaction(
    transaction: rusqlite::Transaction<'_>,
) -> Result<(), StorageError> {
    #[cfg(any(test, feature = "test-support"))]
    if let Some(error) = take_injected_failure(&INJECTED_COMMIT_FAILURES, "injected commit failure")
    {
        return Err(error);
    }
    transaction.commit()?;
    Ok(())
}

fn record_sample_in_savepoint(
    transaction: &mut rusqlite::Transaction<'_>,
    sample: &RideTelemetrySampleWrite,
) -> Result<(), StorageError> {
    let savepoint = transaction.savepoint()?;
    match record_sample_in_transaction(&savepoint, sample) {
        Ok(()) => {
            savepoint.commit()?;
            Ok(())
        }
        Err(error) => {
            drop(savepoint);
            Err(error)
        }
    }
}

fn clone_batch_error(error: &StorageError) -> StorageError {
    match error {
        StorageError::Sqlite(rusqlite::Error::SqliteFailure(code, message)) => {
            StorageError::Sqlite(rusqlite::Error::SqliteFailure(*code, message.clone()))
        }
        other => StorageError::Sqlite(rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_ERROR),
            Some(other.to_string()),
        )),
    }
}

/// Commits a batch of queued measurement writes using one savepoint per row.
///
/// Replies are sent only after the outer transaction commits. If `BEGIN IMMEDIATE` or `COMMIT`
/// fails, the entire batch is retried once immediately in the same order. If the retry also
/// fails, every waiting reply receives an error. Dropped receivers are ignored.
pub(super) fn record_sample_batch(
    connection: &mut Connection,
    batch: Vec<(RideTelemetrySampleWrite, Reply<()>)>,
) {
    if batch.is_empty() {
        return;
    }
    let mut last_failure = None;
    for _attempt in 0..MAX_BATCH_ATTEMPTS {
        let mut transaction = match begin_measurement_transaction(connection) {
            Ok(transaction) => transaction,
            Err(error) => {
                last_failure = Some(BatchFailure::Begin(error));
                continue;
            }
        };
        let mut outcomes = Vec::with_capacity(batch.len());
        for (sample, _) in &batch {
            outcomes.push(record_sample_in_savepoint(&mut transaction, sample));
        }
        match commit_measurement_transaction(transaction) {
            Ok(()) => {
                for ((_, reply), result) in batch.into_iter().zip(outcomes) {
                    let _ = reply.send(result);
                }
                return;
            }
            Err(error) => {
                last_failure = Some(BatchFailure::Commit { outcomes, error });
            }
        }
    }
    match last_failure {
        Some(BatchFailure::Begin(error)) => {
            for (_, reply) in batch {
                let _ = reply.send(Err(clone_batch_error(&error)));
            }
        }
        Some(BatchFailure::Commit { outcomes, error }) => {
            for ((_, reply), result) in batch.into_iter().zip(outcomes) {
                let failure = match result {
                    Err(row_error) => row_error,
                    Ok(()) => clone_batch_error(&error),
                };
                let _ = reply.send(Err(failure));
            }
        }
        None => {
            for (_, reply) in batch {
                let _ = reply.send(Err(StorageError::Sqlite(rusqlite::Error::InvalidQuery)));
            }
        }
    }
}

fn resolve_next_sequence_and_segment(
    connection: &Connection,
    ride_key: &str,
    explicit_segment_id: Option<u32>,
) -> Result<(i64, i64), StorageError> {
    let next_sequence: i64 = connection.query_row(
        "SELECT COALESCE(MAX(sequence) + 1, 0) FROM ride_telemetry_samples WHERE ride_id = ?1",
        [ride_key],
        |row| row.get(0),
    )?;
    let next_seq_u64 =
        u64::try_from(next_sequence).map_err(|_| StorageError::InvalidStoredValue {
            field: "ride_telemetry_samples.sequence",
            value: next_sequence.to_string(),
        })?;
    if next_seq_u64 >= MAX_RIDE_TELEMETRY_SAMPLES_PER_RIDE {
        return Err(StorageError::InvalidStoredValue {
            field: "ride_telemetry_samples.sequence",
            value: "max telemetry samples reached".to_owned(),
        });
    }
    let resolved_segment_id: i64 = match explicit_segment_id {
        Some(segment_id) => i64::from(segment_id),
        None => connection
            .query_row(
                "SELECT COALESCE(MAX(segment_id), 0) FROM ride_segments WHERE ride_id = ?1",
                [ride_key],
                |row| row.get(0),
            )
            .unwrap_or(0),
    };
    Ok((next_sequence, resolved_segment_id))
}

pub(super) fn record_sample_in_transaction(
    connection: &Connection,
    sample: &RideTelemetrySampleWrite,
) -> Result<(), StorageError> {
    let ride_key = sample.ride_id.uuid().to_string();
    let ride_state: Option<String> = connection
        .query_row(
            "SELECT state FROM rides WHERE id = ?1",
            [&ride_key],
            |row| row.get(0),
        )
        .optional()?;
    let Some(ride_state_raw) = ride_state else {
        return Err(StorageError::NotFound);
    };
    let ride_state = state_from_db(&ride_state_raw)?;
    if !sample_allowed_in_ride_state(ride_state, sample) {
        return Err(StorageError::InvalidRideState(ride_state));
    }

    let (next_sequence, resolved_segment_id) =
        resolve_next_sequence_and_segment(connection, &ride_key, sample.segment_id)?;

    let (voltage_mv, voltage_meta) = match sample.voltage {
        Some(measured) => (
            Some(i64::from(measured.value.as_millivolts())),
            Some(i64::from(encode_measured_meta(
                measured.source,
                measured.quality,
                measured.verification,
            ))),
        ),
        None => (None, None),
    };
    let (battery_current_kind, battery_current_ma, battery_current_meta) =
        match sample.battery_current {
            Some(measured) => (
                Some(i64::from(encode_battery_current_kind(measured.value))),
                Some(i64::from(measured.value.magnitude_milliamps())),
                Some(i64::from(encode_measured_meta(
                    measured.source,
                    measured.quality,
                    measured.verification,
                ))),
            ),
            None => (None, None, None),
        };
    let operating_state = i64::from(encode_operating_state(sample.operating_state));
    let charger_connected = sample.charger_connected.map(i64::from);
    let pwm_permille = sample
        .pwm_permille
        .filter(|pwm| *pwm <= 1_000)
        .map(i64::from);
    let battery_percent = sample
        .battery_percent
        .filter(|percent| *percent <= 100)
        .map(i64::from);
    let monotonic_ms = i64::try_from(sample.monotonic_ms).unwrap_or(i64::MAX);
    let wall_clock_ms = i64::try_from(sample.wall_clock_ms).unwrap_or(i64::MAX);

    connection.execute(
        "INSERT INTO ride_telemetry_samples (
             ride_id, sequence, segment_id, pack_id, monotonic_ms, wall_clock_ms,
             voltage_mv, voltage_meta,
             battery_current_kind, battery_current_ma, battery_current_meta,
             operating_state, charger_connected,
             phase_current_ma, pwm_permille,
             wheel_speed_mm_per_s, gps_speed_mm_per_s, battery_percent
         ) VALUES (
             ?1, ?2, ?3, ?4, ?5, ?6,
             ?7, ?8,
             ?9, ?10, ?11,
             ?12, ?13,
             ?14, ?15,
             ?16, ?17, ?18
         )",
        params![
            ride_key,
            next_sequence,
            resolved_segment_id,
            sample.pack_id.map(i64::from),
            monotonic_ms,
            wall_clock_ms,
            voltage_mv,
            voltage_meta,
            battery_current_kind,
            battery_current_ma,
            battery_current_meta,
            operating_state,
            charger_connected,
            sample.phase_current_ma.map(i64::from),
            pwm_permille,
            sample.wheel_speed_mm_per_s.map(i64::from),
            sample.gps_speed_mm_per_s.map(i64::from),
            battery_percent,
        ],
    )?;
    Ok(())
}

fn decode_required_u64(raw: i64, field: &'static str) -> Result<u64, StorageError> {
    u64::try_from(raw).map_err(|_| StorageError::InvalidStoredValue {
        field,
        value: raw.to_string(),
    })
}

fn decode_optional_bound<T: TryFrom<i64>>(
    raw: Option<i64>,
    field: &'static str,
) -> Result<Option<T>, StorageError> {
    raw.map(T::try_from)
        .transpose()
        .map_err(|_| StorageError::InvalidStoredValue {
            field,
            value: "out of range".to_owned(),
        })
}

fn decode_stored_sample(
    row: &rusqlite::Row<'_>,
) -> Result<StoredRideTelemetrySample, StorageError> {
    let segment_raw = row.get::<_, i64>(0)?;
    let segment_id = u32::try_from(segment_raw).map_err(|_| StorageError::InvalidStoredValue {
        field: "ride_telemetry_samples.segment_id",
        value: segment_raw.to_string(),
    })?;
    let charger_connected = match row.get::<_, Option<i64>>(10)? {
        None => None,
        Some(0) => Some(false),
        Some(1) => Some(true),
        Some(other) => {
            return Err(StorageError::InvalidStoredValue {
                field: "ride_telemetry_samples.charger_connected",
                value: other.to_string(),
            });
        }
    };
    Ok(StoredRideTelemetrySample {
        segment_id,
        pack_id: decode_optional_bound(row.get(1)?, "ride_telemetry_samples.pack_id")?,
        monotonic_ms: decode_required_u64(row.get(2)?, "ride_telemetry_samples.monotonic_ms")?,
        wall_clock_ms: decode_required_u64(row.get(3)?, "ride_telemetry_samples.wall_clock_ms")?,
        voltage: decode_voltage(row.get(4)?, row.get(5)?)?,
        battery_current: decode_battery_current(row.get(6)?, row.get(7)?, row.get(8)?)?,
        operating_state: decode_operating_state(row.get(9)?)?,
        charger_connected,
        phase_current_ma: decode_optional_bound(
            row.get(11)?,
            "ride_telemetry_samples.phase_current_ma",
        )?,
        pwm_permille: decode_optional_bound(row.get(12)?, "ride_telemetry_samples.pwm_permille")?,
        wheel_speed_mm_per_s: decode_optional_bound(
            row.get(13)?,
            "ride_telemetry_samples.wheel_speed_mm_per_s",
        )?,
        gps_speed_mm_per_s: decode_optional_bound(
            row.get(14)?,
            "ride_telemetry_samples.gps_speed_mm_per_s",
        )?,
        battery_percent: decode_optional_bound(
            row.get(15)?,
            "ride_telemetry_samples.battery_percent",
        )?,
    })
}

pub(super) fn load_samples(
    connection: &Connection,
    ride_key: &str,
) -> Result<Vec<StoredRideTelemetrySample>, StorageError> {
    let mut statement = connection.prepare(
        "SELECT segment_id, pack_id, monotonic_ms, wall_clock_ms,
                voltage_mv, voltage_meta,
                battery_current_kind, battery_current_ma, battery_current_meta,
                operating_state, charger_connected,
                phase_current_ma, pwm_permille,
                wheel_speed_mm_per_s, gps_speed_mm_per_s, battery_percent
           FROM ride_telemetry_samples
          WHERE ride_id = ?1
       ORDER BY sequence ASC",
    )?;
    let mut rows = statement.query([ride_key])?;
    let mut samples = Vec::new();
    while let Some(row) = rows.next()? {
        samples.push(decode_stored_sample(row)?);
    }
    Ok(samples)
}

fn sample_allowed_in_ride_state(
    ride_state: RideLifecycleState,
    sample: &RideTelemetrySampleWrite,
) -> bool {
    match ride_state {
        RideLifecycleState::Active => true,
        RideLifecycleState::Paused => is_qualified_charging_pause_sample(sample),
        RideLifecycleState::Draft
        | RideLifecycleState::Stopped
        | RideLifecycleState::Interrupted
        | RideLifecycleState::Discarded
        | RideLifecycleState::Saved
        | RideLifecycleState::Imported => false,
    }
}

fn is_qualified_charging_pause_sample(sample: &RideTelemetrySampleWrite) -> bool {
    if sample.operating_state == RideOperatingState::Riding {
        return false;
    }
    if sample.charger_connected == Some(false) {
        return false;
    }
    sample.charger_connected == Some(true) || sample.operating_state == RideOperatingState::Charging
}

const fn encode_measured_meta(
    source: ValueSource,
    quality: ValueQuality,
    verification: VerificationStatus,
) -> u8 {
    let source_bits = match source {
        ValueSource::Reported => 0,
        ValueSource::Calculated => 1,
        ValueSource::Estimated => 2,
    };
    let quality_bit = match quality {
        ValueQuality::Known => 0,
        ValueQuality::Inferred => 1,
    };
    let verification_bits = match verification {
        VerificationStatus::Unverified => 0,
        VerificationStatus::Inferred => 1,
        VerificationStatus::SourceVerified => 2,
        VerificationStatus::HardwareVerified => 3,
        VerificationStatus::SourceAndHardwareVerified => 4,
    };
    source_bits | (quality_bit << 2) | (verification_bits << 3)
}

fn decode_measured_meta(
    raw: i64,
    field: &'static str,
) -> Result<(ValueSource, ValueQuality, VerificationStatus), StorageError> {
    let byte = u8::try_from(raw).map_err(|_| StorageError::InvalidStoredValue {
        field,
        value: raw.to_string(),
    })?;
    let source = match byte & 0b11 {
        0 => ValueSource::Reported,
        1 => ValueSource::Calculated,
        2 => ValueSource::Estimated,
        other => {
            return Err(StorageError::InvalidStoredValue {
                field,
                value: other.to_string(),
            });
        }
    };
    let quality = if (byte >> 2) & 1 == 0 {
        ValueQuality::Known
    } else {
        ValueQuality::Inferred
    };
    let verification = match (byte >> 3) & 0b111 {
        0 => VerificationStatus::Unverified,
        1 => VerificationStatus::Inferred,
        2 => VerificationStatus::SourceVerified,
        3 => VerificationStatus::HardwareVerified,
        4 => VerificationStatus::SourceAndHardwareVerified,
        other => {
            return Err(StorageError::InvalidStoredValue {
                field,
                value: other.to_string(),
            });
        }
    };
    Ok((source, quality, verification))
}

fn decode_voltage(
    mv_opt: Option<i64>,
    meta_opt: Option<i64>,
) -> Result<Option<Measured<Voltage>>, StorageError> {
    match (mv_opt, meta_opt) {
        (None, None) => Ok(None),
        (Some(mv_raw), Some(meta_raw)) => {
            let mv = i32::try_from(mv_raw).map_err(|_| StorageError::InvalidStoredValue {
                field: "ride_telemetry_samples.voltage_mv",
                value: mv_raw.to_string(),
            })?;
            let (source, quality, verification) =
                decode_measured_meta(meta_raw, "ride_telemetry_samples.voltage_meta")?;
            Ok(Some(Measured {
                value: Voltage::from_millivolts(mv),
                source,
                quality,
                verification,
            }))
        }
        _ => Err(StorageError::InvalidStoredValue {
            field: "ride_telemetry_samples.voltage",
            value: "incomplete voltage columns".to_owned(),
        }),
    }
}

const fn encode_battery_current_kind(current: BatteryCurrent) -> u8 {
    match current {
        BatteryCurrent::Zero => 0,
        BatteryCurrent::Out(_) => 1,
        BatteryCurrent::In(_) => 2,
        BatteryCurrent::Unknown(_) => 3,
    }
}

fn decode_battery_current(
    kind_opt: Option<i64>,
    ma_opt: Option<i64>,
    meta_opt: Option<i64>,
) -> Result<Option<Measured<BatteryCurrent>>, StorageError> {
    match (kind_opt, ma_opt, meta_opt) {
        (None, None, None) => Ok(None),
        (Some(kind_raw), Some(ma_raw), Some(meta_raw)) => {
            let ma = u32::try_from(ma_raw).map_err(|_| StorageError::InvalidStoredValue {
                field: "ride_telemetry_samples.battery_current_ma",
                value: ma_raw.to_string(),
            })?;
            let value = match kind_raw {
                0 => BatteryCurrent::Zero,
                1 => BatteryCurrent::current_out(ma),
                2 => BatteryCurrent::current_in(ma),
                3 => BatteryCurrent::unknown(ma),
                other => {
                    return Err(StorageError::InvalidStoredValue {
                        field: "ride_telemetry_samples.battery_current_kind",
                        value: other.to_string(),
                    });
                }
            };
            let (source, quality, verification) =
                decode_measured_meta(meta_raw, "ride_telemetry_samples.battery_current_meta")?;
            Ok(Some(Measured {
                value,
                source,
                quality,
                verification,
            }))
        }
        _ => Err(StorageError::InvalidStoredValue {
            field: "ride_telemetry_samples.battery_current",
            value: "incomplete battery_current columns".to_owned(),
        }),
    }
}

const fn encode_operating_state(state: RideOperatingState) -> u8 {
    match state {
        RideOperatingState::Unknown => 0,
        RideOperatingState::Parked => 1,
        RideOperatingState::Standing => 2,
        RideOperatingState::Riding => 3,
        RideOperatingState::Charging => 4,
    }
}

fn decode_operating_state(raw: i64) -> Result<RideOperatingState, StorageError> {
    match raw {
        0 => Ok(RideOperatingState::Unknown),
        1 => Ok(RideOperatingState::Parked),
        2 => Ok(RideOperatingState::Standing),
        3 => Ok(RideOperatingState::Riding),
        4 => Ok(RideOperatingState::Charging),
        other => Err(StorageError::InvalidStoredValue {
            field: "ride_telemetry_samples.operating_state",
            value: other.to_string(),
        }),
    }
}
