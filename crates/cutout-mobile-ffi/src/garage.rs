//! `UniFFI` bindings for durable multi-vehicle garage snapshots and session snapshot recording.

mod owner;
pub use owner::*;

use std::sync::{Arc, Mutex, PoisonError};

use cutout_application::ride_activity::telemetry_sample_is_fresh;
use cutout_core::VehicleKind;
use libcutout_persistence::{self as persistence, GarageVehicleRecord};

use crate::{
    MobileRideDatabaseError, MobileVehicleKindDto, RideDatabaseHandle, map_ride_database_error,
};

const GARAGE_PERSIST_THROTTLE_MS: u64 = 30_000;
const MAX_GARAGE_TEXT_CHARS: usize = 512;

/// Persisted snapshot for one previously connected vehicle in the user's garage.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileGarageVehicleDto {
    /// Stable platform-local Bluetooth or device identifier.
    pub platform_identifier: String,
    /// Display name advertised by the device or resolved at last connection.
    pub display_name: String,
    /// Optional user-assigned short label.
    pub nickname: Option<String>,
    /// Physical vehicle category.
    pub vehicle_kind: MobileVehicleKindDto,
    /// Wall-clock Unix epoch timestamp in milliseconds of the latest connection.
    pub last_connected_at_ms: u64,
    /// Last observed battery percentage (`0..=100`), if known.
    pub last_battery_percent: Option<u8>,
    /// Last observed pack voltage in millivolts, if known.
    pub last_voltage_mv: Option<u32>,
    /// Last observed cumulative odometer in millimetres, if known.
    pub last_odometer_mm: Option<u64>,
    /// Wall-clock Unix epoch timestamp in milliseconds when `last_battery_percent` was observed.
    pub battery_observed_at_ms: Option<u64>,
}

impl From<GarageVehicleRecord> for MobileGarageVehicleDto {
    fn from(value: GarageVehicleRecord) -> Self {
        Self {
            platform_identifier: value.platform_identifier,
            display_name: value.display_name,
            nickname: value.nickname,
            vehicle_kind: value.vehicle_kind.into(),
            last_connected_at_ms: value.last_connected_at_ms,
            last_battery_percent: value.last_battery_percent,
            last_voltage_mv: value.last_voltage_mv,
            last_odometer_mm: value.last_odometer_mm,
            battery_observed_at_ms: value.battery_observed_at_ms,
        }
    }
}

/// Upsert payload for recording or refreshing a vehicle in the garage.
///
/// Leaving `nickname` or `last_odometer_mm` as `None` preserves previously saved values, and
/// older `last_connected_at_ms` upserts do not regress newer names, vehicle kinds, or odometer
/// readings. When a newer `battery_observed_at_ms` is provided, `(last_battery_percent,
/// last_voltage_mv, battery_observed_at_ms)` replace atomically.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileGarageVehicleUpsertDto {
    /// Stable platform-local Bluetooth or device identifier.
    pub platform_identifier: String,
    /// Display name advertised by the device or resolved at last connection.
    pub display_name: String,
    /// Optional user-assigned short label.
    pub nickname: Option<String>,
    /// Physical vehicle category.
    pub vehicle_kind: MobileVehicleKindDto,
    /// Wall-clock Unix epoch timestamp in milliseconds of the latest connection.
    pub last_connected_at_ms: u64,
    /// Last observed battery percentage (`0..=100`), if known.
    pub last_battery_percent: Option<u8>,
    /// Last observed pack voltage in millivolts, if known.
    pub last_voltage_mv: Option<u32>,
    /// Last observed cumulative odometer in millimetres, if known.
    pub last_odometer_mm: Option<u64>,
    /// Wall-clock Unix epoch timestamp in milliseconds when `last_battery_percent` was observed.
    pub battery_observed_at_ms: Option<u64>,
}

impl From<MobileGarageVehicleUpsertDto> for GarageVehicleRecord {
    fn from(value: MobileGarageVehicleUpsertDto) -> Self {
        Self {
            platform_identifier: value.platform_identifier,
            display_name: value.display_name,
            nickname: value.nickname,
            vehicle_kind: VehicleKind::from(value.vehicle_kind),
            last_connected_at_ms: value.last_connected_at_ms,
            last_battery_percent: value.last_battery_percent,
            last_voltage_mv: value.last_voltage_mv,
            last_odometer_mm: value.last_odometer_mm,
            battery_observed_at_ms: value.battery_observed_at_ms,
        }
    }
}

/// Connection and telemetry input fed into [`MobileGarageSnapshotRecorder`].
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileGarageSnapshotObservationDto {
    /// Stable platform-local Bluetooth or device identifier (ignored when `connected` is `false`).
    pub platform_identifier: String,
    /// Resolved display name advertised by or cached for the connected vehicle.
    pub display_name: String,
    /// Resolved physical vehicle category.
    pub vehicle_kind: MobileVehicleKindDto,
    /// Whether the vehicle currently holds a verified live connection.
    pub connected: bool,
    /// Current wall-clock Unix epoch timestamp in milliseconds.
    pub wall_now_ms: u64,
    /// Current monotonic device timestamp in milliseconds.
    pub monotonic_now_ms: u64,
    /// Observed battery percentage (`0..=100`), if available.
    pub battery_percent: Option<u8>,
    /// Observed pack voltage in millivolts, if available.
    pub voltage_mv: Option<u32>,
    /// Observed cumulative odometer reading in millimetres, if available.
    pub odometer_mm: Option<u64>,
    /// Whether `battery_percent` was fresh at `monotonic_now_ms`.
    pub battery_fresh: bool,
    /// Whether `voltage_mv` was fresh at `monotonic_now_ms`.
    pub voltage_fresh: bool,
    /// Monotonic timestamp of the overall telemetry snapshot, when available.
    #[uniffi(default = None)]
    pub telemetry_observed_at_ms: Option<u64>,
    /// Monotonic timestamp of the latest voltage delta, when tracked separately.
    #[uniffi(default = None)]
    pub voltage_observed_at_ms: Option<u64>,
    /// Monotonic time of the selected percentage, independent of other samples.
    #[uniffi(default = None)]
    pub battery_observed_at_ms: Option<u64>,
}

/// Typed persistence outcome returned by [`MobileGarageSnapshotRecorder`].
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileGarageRecordOutcomeDto {
    /// The observation was throttled or contained no persistable change.
    Unchanged,
    /// One vehicle snapshot was persisted to the garage database.
    Recorded {
        /// Durable garage vehicle record after `SQLite` merge.
        record: MobileGarageVehicleDto,
    },
    /// Switching vehicles flushed the previous vehicle and persisted the new vehicle.
    Switched {
        /// Final flushed snapshot of the previously active vehicle.
        flushed_previous: MobileGarageVehicleDto,
        /// Initial snapshot of the newly connected vehicle.
        recorded: MobileGarageVehicleDto,
    },
}

/// Rust-owned live session garage snapshot state machine.
///
/// Tracks the active connection's telemetry observation timestamps, retains still-fresh sibling
/// battery percentage or voltage across partial deltas, throttles voltage/odometer-only updates
/// to once every 30 seconds on the monotonic clock, and flushes pending changes immediately on
/// disconnect or vehicle switch.
#[derive(Debug, uniffi::Object)]
pub struct MobileGarageSnapshotRecorder {
    db: persistence::RideDatabase,
    state: Mutex<GarageRecorderState>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct GarageRecorderState {
    active: Option<GarageSnapshotState>,
    last_persisted: Option<GarageSnapshotState>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct GarageSnapshotState {
    platform_identifier: String,
    display_name: String,
    vehicle_kind: VehicleKind,
    battery_percent: Option<u8>,
    voltage_mv: Option<u32>,
    odometer_mm: Option<u64>,
    battery_observed_at_ms: Option<u64>,
    persisted_at_ms: u64,
    persisted_at_monotonic_ms: u64,
    telemetry_observed_at_monotonic_ms: Option<u64>,
    voltage_observed_at_monotonic_ms: Option<u64>,
    battery_fresh_monotonic_ms: Option<u64>,
    voltage_fresh_monotonic_ms: Option<u64>,
}

struct ConnectedPlan {
    flush_previous: Option<GarageVehicleRecord>,
    next_active: GarageSnapshotState,
    persist_record: Option<GarageVehicleRecord>,
    next_persisted: Option<GarageSnapshotState>,
}

struct ResolvedTelemetry {
    battery_percent: Option<u8>,
    voltage_mv: Option<u32>,
    odometer_mm: Option<u64>,
    battery_observed_at_ms: Option<u64>,
    telemetry_observed_at_monotonic_ms: Option<u64>,
    voltage_observed_at_monotonic_ms: Option<u64>,
    battery_fresh_monotonic_ms: Option<u64>,
    voltage_fresh_monotonic_ms: Option<u64>,
}

#[uniffi::export]
impl MobileGarageSnapshotRecorder {
    /// Creates a session garage snapshot recorder backed by `database`.
    #[uniffi::constructor]
    #[must_use]
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI constructors own Arc handle arguments"
    )]
    pub fn new(database: Arc<RideDatabaseHandle>) -> Arc<Self> {
        Arc::new(Self {
            db: database.inner.clone(),
            state: Mutex::new(GarageRecorderState::default()),
        })
    }

    /// Evaluates one connection or telemetry observation and persists any unthrottled snapshot,
    /// disconnect flush, or vehicle-switch flush to `SQLite`.
    ///
    /// # Errors
    ///
    /// Returns [`MobileRideDatabaseError`] when input bounds fail validation or `SQLite` write
    /// fails. On write error, pending session throttle state is preserved for retry.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI owns boundary records"
    )]
    pub fn record_observation(
        &self,
        observation: MobileGarageSnapshotObservationDto,
    ) -> Result<MobileGarageRecordOutcomeDto, MobileRideDatabaseError> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if !observation.connected {
            return flush_disconnect(
                &self.db,
                &mut state,
                observation.wall_now_ms,
                observation.monotonic_now_ms,
            );
        }

        let plan = plan_connected_transition(&state, &observation)?;
        let flushed_previous = if let Some(prev_record) = plan.flush_previous {
            let dto = persist_record(&self.db, prev_record)?;
            state.active = None;
            state.last_persisted = None;
            Some(dto)
        } else {
            if state.active.as_ref().is_some_and(|prev| {
                prev.platform_identifier != plan.next_active.platform_identifier
            }) {
                state.active = None;
                state.last_persisted = None;
            }
            None
        };

        let recorded = match plan.persist_record {
            Some(record) => Some(persist_record(&self.db, record)?),
            None => None,
        };
        state.active = Some(plan.next_active);
        if let Some(persisted) = plan.next_persisted {
            state.last_persisted = Some(persisted);
        }

        Ok(match (flushed_previous, recorded) {
            (Some(flushed_previous), Some(recorded)) => MobileGarageRecordOutcomeDto::Switched {
                flushed_previous,
                recorded,
            },
            (None, Some(recorded)) => MobileGarageRecordOutcomeDto::Recorded { record: recorded },
            (Some(flushed_previous), None) => MobileGarageRecordOutcomeDto::Recorded {
                record: flushed_previous,
            },
            (None, None) => MobileGarageRecordOutcomeDto::Unchanged,
        })
    }

    /// Flushes any pending or active garage snapshot on disconnect and clears session state.
    ///
    /// # Errors
    ///
    /// Returns [`MobileRideDatabaseError`] when `wall_now_ms` fails bounds validation or `SQLite`
    /// write fails. On write error, active state remains retained for retry.
    pub fn disconnect(
        &self,
        wall_now_ms: u64,
        monotonic_now_ms: u64,
    ) -> Result<MobileGarageRecordOutcomeDto, MobileRideDatabaseError> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        flush_disconnect(&self.db, &mut state, wall_now_ms, monotonic_now_ms)
    }

    /// Clears in-memory session tracking without writing to `SQLite`.
    pub fn reset(&self) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        *state = GarageRecorderState::default();
    }
}

fn flush_disconnect(
    db: &persistence::RideDatabase,
    state: &mut GarageRecorderState,
    wall_now_ms: u64,
    _monotonic_now_ms: u64,
) -> Result<MobileGarageRecordOutcomeDto, MobileRideDatabaseError> {
    if i64::try_from(wall_now_ms).is_err() {
        return Err(MobileRideDatabaseError::StorageFailure);
    }
    let Some(active) = state.active.as_ref() else {
        state.last_persisted = None;
        return Ok(MobileGarageRecordOutcomeDto::Unchanged);
    };
    let needs_flush = state.last_persisted.as_ref().is_none_or(|persisted| {
        has_unpersisted_changes(active, persisted) || wall_now_ms != active.persisted_at_ms
    });
    if !needs_flush {
        state.active = None;
        state.last_persisted = None;
        return Ok(MobileGarageRecordOutcomeDto::Unchanged);
    }
    let dto = persist_record(db, record_from_state(active, wall_now_ms))?;
    state.active = None;
    state.last_persisted = None;
    Ok(MobileGarageRecordOutcomeDto::Recorded { record: dto })
}

fn validate_connected_observation(
    observation: &MobileGarageSnapshotObservationDto,
) -> Result<&str, MobileRideDatabaseError> {
    let platform_identifier = observation.platform_identifier.trim();
    if platform_identifier.is_empty()
        || platform_identifier.chars().count() > MAX_GARAGE_TEXT_CHARS
        || observation.display_name.trim().chars().count() > MAX_GARAGE_TEXT_CHARS
        || i64::try_from(observation.wall_now_ms).is_err()
        || observation
            .odometer_mm
            .is_some_and(|odometer| i64::try_from(odometer).is_err())
        || observation
            .battery_percent
            .is_some_and(|percent| percent > 100)
    {
        return Err(MobileRideDatabaseError::StorageFailure);
    }
    Ok(platform_identifier)
}

fn should_persist_connected(
    current: &GarageSnapshotState,
    same_vehicle_persisted: Option<&GarageSnapshotState>,
    monotonic_now_ms: u64,
) -> bool {
    let Some(persisted) = same_vehicle_persisted else {
        return true;
    };
    let monotonic_elapsed = monotonic_now_ms
        .checked_sub(persisted.persisted_at_monotonic_ms)
        .is_some_and(|elapsed| elapsed >= GARAGE_PERSIST_THROTTLE_MS);
    persisted.display_name != current.display_name
        || persisted.vehicle_kind != current.vehicle_kind
        || (persisted.battery_observed_at_ms.is_none() && current.battery_observed_at_ms.is_some())
        || (current.battery_percent.is_some()
            && current.battery_percent != persisted.battery_percent)
        || ((current.voltage_mv != persisted.voltage_mv
            || current.odometer_mm != persisted.odometer_mm)
            && monotonic_elapsed)
}

fn plan_connected_transition(
    state: &GarageRecorderState,
    observation: &MobileGarageSnapshotObservationDto,
) -> Result<ConnectedPlan, MobileRideDatabaseError> {
    let platform_identifier = validate_connected_observation(observation)?;
    let previous_active = state.active.as_ref();
    let flush_previous = previous_active
        .filter(|active| active.platform_identifier != platform_identifier)
        .and_then(|prev| {
            let needs_flush = state.last_persisted.as_ref().is_none_or(|persisted| {
                has_unpersisted_changes(prev, persisted)
                    || observation.wall_now_ms != prev.persisted_at_ms
            });
            needs_flush.then(|| record_from_state(prev, observation.wall_now_ms))
        });

    let same_vehicle_active =
        previous_active.filter(|a| a.platform_identifier == platform_identifier);
    let same_vehicle_persisted = state
        .last_persisted
        .as_ref()
        .filter(|p| p.platform_identifier == platform_identifier);

    let trimmed_display_name = observation.display_name.trim();
    let display_name = if trimmed_display_name.is_empty() {
        same_vehicle_active.map_or_else(
            || platform_identifier.to_owned(),
            |active| active.display_name.clone(),
        )
    } else {
        trimmed_display_name.to_owned()
    };

    let incoming_kind = VehicleKind::from(observation.vehicle_kind);
    let vehicle_kind = match (incoming_kind, same_vehicle_active) {
        (VehicleKind::Unknown, Some(active)) => active.vehicle_kind,
        _ => incoming_kind,
    };

    let telemetry = resolve_telemetry(same_vehicle_active, observation);
    let current = GarageSnapshotState {
        platform_identifier: platform_identifier.to_owned(),
        display_name,
        vehicle_kind,
        battery_percent: telemetry.battery_percent,
        voltage_mv: telemetry.voltage_mv,
        odometer_mm: telemetry.odometer_mm,
        battery_observed_at_ms: telemetry.battery_observed_at_ms,
        persisted_at_ms: same_vehicle_persisted
            .map_or(observation.wall_now_ms, |p| p.persisted_at_ms),
        persisted_at_monotonic_ms: same_vehicle_persisted
            .map_or(observation.monotonic_now_ms, |p| {
                p.persisted_at_monotonic_ms
            }),
        telemetry_observed_at_monotonic_ms: telemetry.telemetry_observed_at_monotonic_ms,
        voltage_observed_at_monotonic_ms: telemetry.voltage_observed_at_monotonic_ms,
        battery_fresh_monotonic_ms: telemetry.battery_fresh_monotonic_ms,
        voltage_fresh_monotonic_ms: telemetry.voltage_fresh_monotonic_ms,
    };

    if should_persist_connected(
        &current,
        same_vehicle_persisted,
        observation.monotonic_now_ms,
    ) {
        let mut persisted = current;
        persisted.persisted_at_ms = observation.wall_now_ms;
        persisted.persisted_at_monotonic_ms = observation.monotonic_now_ms;
        let persist_record = record_from_state(&persisted, observation.wall_now_ms);
        Ok(ConnectedPlan {
            flush_previous,
            next_active: persisted.clone(),
            persist_record: Some(persist_record),
            next_persisted: Some(persisted),
        })
    } else {
        Ok(ConnectedPlan {
            flush_previous,
            next_active: current,
            persist_record: None,
            next_persisted: None,
        })
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum ReadingFreshness {
    ObservedFreshly,
    CarriedFresh,
    Stale,
}

impl ReadingFreshness {
    fn is_fresh(self) -> bool {
        match self {
            Self::ObservedFreshly | Self::CarriedFresh => true,
            Self::Stale => false,
        }
    }

    fn is_observed_freshly(self) -> bool {
        match self {
            Self::ObservedFreshly => true,
            Self::CarriedFresh | Self::Stale => false,
        }
    }
}

fn resolve_voltage_freshness(
    same_vehicle_active: Option<&GarageSnapshotState>,
    observation: &MobileGarageSnapshotObservationDto,
    telemetry_window_fresh: bool,
    is_newer_sample: bool,
) -> ReadingFreshness {
    let (v_still, v_freshly) = match observation.voltage_observed_at_ms {
        Some(v_ts) => {
            let v_window = telemetry_sample_is_fresh(Some(v_ts), observation.monotonic_now_ms);
            let v_still = observation.voltage_mv.is_some() && observation.voltage_fresh && v_window;
            let v_freshly = v_still
                && same_vehicle_active.is_none_or(|active| {
                    active
                        .voltage_observed_at_monotonic_ms
                        .is_none_or(|prev| v_ts > prev)
                });
            (v_still, v_freshly)
        }
        None if observation.telemetry_observed_at_ms.is_some() => {
            let v_still = observation.voltage_mv.is_some()
                && observation.voltage_fresh
                && telemetry_window_fresh;
            (v_still, is_newer_sample && v_still)
        }
        None => {
            let v_still = observation.voltage_mv.is_some() && observation.voltage_fresh;
            let v_freshly = v_still
                && same_vehicle_active.is_none_or(|active| {
                    active.voltage_observed_at_monotonic_ms.is_none()
                        && active.voltage_mv != observation.voltage_mv
                });
            (v_still, v_freshly)
        }
    };
    if v_freshly {
        ReadingFreshness::ObservedFreshly
    } else if v_still {
        ReadingFreshness::CarriedFresh
    } else {
        ReadingFreshness::Stale
    }
}

fn resolve_battery_freshness(
    same_vehicle_active: Option<&GarageSnapshotState>,
    observation: &MobileGarageSnapshotObservationDto,
    is_newer_sample: bool,
    telemetry_window_fresh: bool,
) -> ReadingFreshness {
    if observation.battery_percent.is_none() || !observation.battery_fresh {
        return ReadingFreshness::Stale;
    }
    if let Some(at) = observation.battery_observed_at_ms {
        if !telemetry_sample_is_fresh(Some(at), observation.monotonic_now_ms) {
            return ReadingFreshness::Stale;
        }
        return match same_vehicle_active.and_then(|active| active.battery_fresh_monotonic_ms) {
            Some(previous) if previous > at => ReadingFreshness::Stale,
            Some(previous) if previous == at => ReadingFreshness::CarriedFresh,
            _ => ReadingFreshness::ObservedFreshly,
        };
    }
    // Legacy observations have only a packet timestamp.
    if !telemetry_window_fresh {
        return ReadingFreshness::Stale;
    }
    let observed_freshly = match observation.telemetry_observed_at_ms {
        Some(t_ts) => {
            if !is_newer_sample {
                false
            } else if observation
                .voltage_observed_at_ms
                .is_some_and(|v_ts| v_ts != t_ts)
            {
                observation.battery_percent
                    != same_vehicle_active.and_then(|active| active.battery_percent)
            } else {
                true
            }
        }
        None => same_vehicle_active.is_none_or(|active| {
            active.telemetry_observed_at_monotonic_ms.is_none()
                && active.battery_percent != observation.battery_percent
        }),
    };
    if observed_freshly {
        ReadingFreshness::ObservedFreshly
    } else {
        ReadingFreshness::CarriedFresh
    }
}

fn resolve_battery_and_voltage_values(
    same_vehicle_active: Option<&GarageSnapshotState>,
    observation: &MobileGarageSnapshotObservationDto,
    battery: ReadingFreshness,
    voltage: ReadingFreshness,
) -> (Option<u8>, Option<u32>) {
    let has_fresh_battery_or_voltage =
        battery.is_observed_freshly() || voltage.is_observed_freshly();
    let retained_fresh_battery = same_vehicle_active.and_then(|active| {
        active.battery_percent.filter(|_| {
            telemetry_sample_is_fresh(
                active.battery_fresh_monotonic_ms,
                observation.monotonic_now_ms,
            )
        })
    });
    let retained_fresh_voltage = same_vehicle_active.and_then(|active| {
        active.voltage_mv.filter(|_| {
            telemetry_sample_is_fresh(
                active.voltage_fresh_monotonic_ms,
                observation.monotonic_now_ms,
            )
        })
    });

    let battery_percent = if !has_fresh_battery_or_voltage {
        same_vehicle_active.and_then(|active| active.battery_percent)
    } else if battery.is_observed_freshly() || (voltage.is_observed_freshly() && battery.is_fresh())
    {
        observation.battery_percent
    } else {
        retained_fresh_battery
    };
    let voltage_mv = if !has_fresh_battery_or_voltage {
        same_vehicle_active.and_then(|active| active.voltage_mv)
    } else if voltage.is_observed_freshly() || voltage.is_fresh() {
        observation.voltage_mv
    } else if observation.voltage_observed_at_ms.is_none() {
        retained_fresh_voltage
    } else {
        None
    };
    (battery_percent, voltage_mv)
}

fn resolve_telemetry(
    same_vehicle_active: Option<&GarageSnapshotState>,
    observation: &MobileGarageSnapshotObservationDto,
) -> ResolvedTelemetry {
    let telemetry_window_fresh = match observation.telemetry_observed_at_ms {
        Some(ts) => telemetry_sample_is_fresh(Some(ts), observation.monotonic_now_ms),
        None => observation.battery_fresh || observation.voltage_fresh,
    };
    let is_newer_sample = observation.telemetry_observed_at_ms.is_some_and(|ts| {
        telemetry_window_fresh
            && same_vehicle_active.is_none_or(|active| {
                active
                    .telemetry_observed_at_monotonic_ms
                    .is_none_or(|prev| ts > prev)
            })
    });
    let voltage = resolve_voltage_freshness(
        same_vehicle_active,
        observation,
        telemetry_window_fresh,
        is_newer_sample,
    );
    let battery = resolve_battery_freshness(
        same_vehicle_active,
        observation,
        is_newer_sample,
        telemetry_window_fresh,
    );
    let (battery_percent, voltage_mv) =
        resolve_battery_and_voltage_values(same_vehicle_active, observation, battery, voltage);
    let incoming_odometer = if observation.telemetry_observed_at_ms.is_some() {
        if is_newer_sample {
            observation.odometer_mm
        } else {
            None
        }
    } else {
        observation.odometer_mm
    };
    let odometer_mm = incoming_odometer.or_else(|| same_vehicle_active.and_then(|a| a.odometer_mm));
    let has_fresh_battery_pair = (battery.is_observed_freshly() || voltage.is_observed_freshly())
        && (battery_percent.is_some() || voltage_mv.is_some());

    ResolvedTelemetry {
        battery_percent,
        voltage_mv,
        odometer_mm,
        battery_observed_at_ms: if has_fresh_battery_pair {
            Some(observation.wall_now_ms)
        } else {
            same_vehicle_active.and_then(|active| active.battery_observed_at_ms)
        },
        telemetry_observed_at_monotonic_ms: if is_newer_sample {
            observation.telemetry_observed_at_ms
        } else {
            same_vehicle_active.and_then(|active| active.telemetry_observed_at_monotonic_ms)
        },
        voltage_observed_at_monotonic_ms: if voltage.is_observed_freshly()
            && observation.voltage_observed_at_ms.is_some()
        {
            observation.voltage_observed_at_ms
        } else {
            same_vehicle_active.and_then(|active| active.voltage_observed_at_monotonic_ms)
        },
        battery_fresh_monotonic_ms: if battery.is_observed_freshly() {
            Some(
                observation
                    .battery_observed_at_ms
                    .or(observation.telemetry_observed_at_ms)
                    .unwrap_or(observation.monotonic_now_ms),
            )
        } else {
            same_vehicle_active.and_then(|active| active.battery_fresh_monotonic_ms)
        },
        voltage_fresh_monotonic_ms: if voltage.is_observed_freshly() {
            Some(
                observation
                    .voltage_observed_at_ms
                    .or(observation.telemetry_observed_at_ms)
                    .unwrap_or(observation.monotonic_now_ms),
            )
        } else {
            same_vehicle_active.and_then(|active| active.voltage_fresh_monotonic_ms)
        },
    }
}

fn has_unpersisted_changes(active: &GarageSnapshotState, persisted: &GarageSnapshotState) -> bool {
    active.platform_identifier != persisted.platform_identifier
        || active.display_name != persisted.display_name
        || active.vehicle_kind != persisted.vehicle_kind
        || active.battery_percent != persisted.battery_percent
        || active.voltage_mv != persisted.voltage_mv
        || active.odometer_mm != persisted.odometer_mm
        || active.battery_observed_at_ms != persisted.battery_observed_at_ms
}

fn record_from_state(state: &GarageSnapshotState, wall_now_ms: u64) -> GarageVehicleRecord {
    GarageVehicleRecord {
        platform_identifier: state.platform_identifier.clone(),
        display_name: state.display_name.clone(),
        nickname: None,
        vehicle_kind: state.vehicle_kind,
        last_connected_at_ms: wall_now_ms,
        last_battery_percent: state.battery_percent,
        last_voltage_mv: state.voltage_mv,
        last_odometer_mm: state.odometer_mm,
        battery_observed_at_ms: state.battery_observed_at_ms,
    }
}

fn persist_record(
    db: &persistence::RideDatabase,
    record: GarageVehicleRecord,
) -> Result<MobileGarageVehicleDto, MobileRideDatabaseError> {
    let platform_identifier = record.platform_identifier.clone();
    db.upsert_garage_vehicle(record.clone())
        .map_err(map_ride_database_error)?;
    let stored = db
        .get_garage_vehicle(&platform_identifier)
        .map_err(map_ride_database_error)?
        .unwrap_or(record);
    Ok(stored.into())
}

#[uniffi::export]
impl RideDatabaseHandle {
    /// Creates a session-scoped garage snapshot recorder backed by this database handle.
    #[must_use]
    pub fn garage_snapshot_recorder(&self) -> Arc<MobileGarageSnapshotRecorder> {
        Arc::new(MobileGarageSnapshotRecorder {
            db: self.inner.clone(),
            state: Mutex::new(GarageRecorderState::default()),
        })
    }

    /// Lists all saved garage vehicles ordered by `last_connected_at_ms DESC, platform_identifier ASC`.
    ///
    /// # Errors
    ///
    /// Returns a typed database error when `SQLite` read fails or stored data is corrupt.
    pub fn list_garage_vehicles(
        &self,
    ) -> Result<Vec<MobileGarageVehicleDto>, MobileRideDatabaseError> {
        self.inner
            .list_garage_vehicles()
            .map(|vehicles| vehicles.into_iter().map(Into::into).collect())
            .map_err(map_ride_database_error)
    }

    /// Inserts or updates a garage vehicle snapshot. Older `last_connected_at_ms` upserts do not
    /// regress newer metadata or odometer values, and newer `battery_observed_at_ms` snapshots
    /// replace `(last_battery_percent, last_voltage_mv, battery_observed_at_ms)` atomically.
    ///
    /// # Errors
    ///
    /// Returns a typed database error when text/battery validation or `SQLite` write fails.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI owns boundary records"
    )]
    pub fn upsert_garage_vehicle(
        &self,
        record: MobileGarageVehicleUpsertDto,
    ) -> Result<(), MobileRideDatabaseError> {
        self.inner
            .upsert_garage_vehicle(record.into())
            .map_err(map_ride_database_error)
    }

    /// Assigns or clears the user-defined nickname for an existing garage vehicle.
    ///
    /// # Errors
    ///
    /// Returns [`MobileRideDatabaseError::NotFound`] if the vehicle is absent, or a typed
    /// database error when validation or `SQLite` write fails.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI owns boundary strings"
    )]
    pub fn rename_garage_vehicle(
        &self,
        platform_identifier: String,
        nickname: Option<String>,
    ) -> Result<(), MobileRideDatabaseError> {
        self.inner
            .rename_garage_vehicle(&platform_identifier, nickname.as_deref())
            .map_err(map_ride_database_error)
    }

    /// Removes a vehicle from the garage by `platform_identifier`.
    ///
    /// # Errors
    ///
    /// Returns a typed database error when the identifier is empty or `SQLite` write fails.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI owns boundary strings"
    )]
    pub fn remove_garage_vehicle(
        &self,
        platform_identifier: String,
    ) -> Result<(), MobileRideDatabaseError> {
        self.inner
            .remove_garage_vehicle(&platform_identifier)
            .map_err(map_ride_database_error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open_test_database() -> (std::path::PathBuf, Arc<RideDatabaseHandle>) {
        let db_path =
            std::env::temp_dir().join(format!("cutout-ffi-garage-{}.sqlite", uuid::Uuid::new_v4()));
        let handle = crate::open_ride_database(db_path.to_string_lossy().into_owned()).unwrap();
        (db_path, handle)
    }

    #[test]
    fn garage_owner_orders_writes_even_when_the_last_worker_runs_first() {
        let _guard = crate::tests::RIDE_DATABASE_TEST_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let (_path, db) = open_test_database();
        let owner = MobileGarageOwner::new();
        let observation = MobileGarageSnapshotObservationDto {
            platform_identifier: "garage-owner".to_owned(),
            display_name: "Original".to_owned(),
            vehicle_kind: MobileVehicleKindDto::Onewheel,
            connected: true,
            wall_now_ms: 10_000,
            monotonic_now_ms: 100,
            battery_percent: Some(0),
            voltage_mv: None,
            odometer_mm: None,
            battery_fresh: true,
            voltage_fresh: false,
            telemetry_observed_at_ms: Some(100),
            battery_observed_at_ms: Some(100),
            voltage_observed_at_ms: None,
        };
        let observe = || MobileGarageCommand::Observe {
            observation: observation.clone(),
        };
        // A cancelled native dispatch must leave the same sample admissible.
        drop(Arc::clone(&owner).submit(observe()).unwrap());
        let first = Arc::clone(&owner).submit(observe()).unwrap();
        assert!(Arc::clone(&owner).submit(observe()).is_none());
        let rename = Arc::clone(&owner)
            .submit(MobileGarageCommand::Rename {
                platform_identifier: "garage-owner".into(),
                nickname: Some("  My wheel  ".into()),
            })
            .unwrap();
        let disconnect = || MobileGarageCommand::Disconnect {
            wall_now_ms: 10_010,
            monotonic_now_ms: 110,
        };
        drop(Arc::clone(&owner).submit(disconnect()).unwrap());
        let flush = Arc::clone(&owner).submit(disconnect()).unwrap();
        assert!(Arc::clone(&owner).submit(disconnect()).is_none());
        assert!(flush.execute(Arc::clone(&db)).unwrap());
        let row = &owner.snapshot().vehicles[0];
        assert_eq!(row.nickname.as_deref(), Some("My wheel"));
        assert_eq!(row.last_battery_percent, Some(0));
        assert_eq!(row.last_connected_at_ms, 10_010);
        let reconnect = Arc::clone(&owner).submit(observe()).unwrap();
        let remove = Arc::clone(&owner)
            .submit(MobileGarageCommand::Remove {
                platform_identifier: "garage-owner".into(),
            })
            .unwrap();
        remove.execute(Arc::clone(&db)).unwrap();
        // A late worker must never replay the insert or publish an obsolete row.
        first.execute(Arc::clone(&db)).unwrap();
        rename.execute(Arc::clone(&db)).unwrap();
        reconnect.execute(Arc::clone(&db)).unwrap();
        assert_eq!(owner.snapshot().vehicles, [] as [MobileGarageVehicleDto; 0]);
        if let Some(work) = Arc::clone(&owner).submit(disconnect()) {
            work.execute(Arc::clone(&db)).unwrap();
        }
        assert_eq!(
            db.list_garage_vehicles().unwrap(),
            [] as [MobileGarageVehicleDto; 0]
        );
    }

    #[test]
    fn garage_owner_keeps_errors_on_their_request_and_publishes_the_latest_projection() {
        let _guard = crate::tests::RIDE_DATABASE_TEST_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let (_path, db) = open_test_database();
        let owner = MobileGarageOwner::new();
        let bad = Arc::clone(&owner)
            .submit(MobileGarageCommand::Rename {
                platform_identifier: "missing".into(),
                nickname: None,
            })
            .unwrap();
        let refresh = Arc::clone(&owner)
            .submit(MobileGarageCommand::Refresh)
            .unwrap();
        assert!(refresh.execute(Arc::clone(&db)).unwrap());
        assert_eq!(bad.execute(db), Err(MobileRideDatabaseError::NotFound));
        assert_eq!(owner.snapshot().error, None);
    }

    #[test]
    fn garage_ffi_round_trip_upsert_rename_list_and_remove() {
        let _guard = crate::tests::RIDE_DATABASE_TEST_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let (db_path, handle) = open_test_database();

        handle
            .upsert_garage_vehicle(MobileGarageVehicleUpsertDto {
                platform_identifier: "euc-1".to_owned(),
                display_name: "InMotion V14".to_owned(),
                nickname: None,
                vehicle_kind: MobileVehicleKindDto::ElectricUnicycle,
                last_connected_at_ms: 10_000,
                last_battery_percent: Some(77),
                last_voltage_mv: Some(118_400),
                last_odometer_mm: Some(920_000_000),
                battery_observed_at_ms: Some(9_500),
            })
            .unwrap();

        handle
            .rename_garage_vehicle("euc-1".to_owned(), Some("Trail Rig".to_owned()))
            .unwrap();

        // Reconnect without battery reading -> preserves previous nickname, battery, and timestamp.
        handle
            .upsert_garage_vehicle(MobileGarageVehicleUpsertDto {
                platform_identifier: "euc-1".to_owned(),
                display_name: "InMotion V14".to_owned(),
                nickname: None,
                vehicle_kind: MobileVehicleKindDto::ElectricUnicycle,
                last_connected_at_ms: 20_000,
                last_battery_percent: None,
                last_voltage_mv: None,
                last_odometer_mm: None,
                battery_observed_at_ms: None,
            })
            .unwrap();

        let listed = handle.list_garage_vehicles().unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].nickname.as_deref(), Some("Trail Rig"));
        assert_eq!(listed[0].last_connected_at_ms, 20_000);
        assert_eq!(listed[0].last_battery_percent, Some(77));
        assert_eq!(listed[0].battery_observed_at_ms, Some(9_500));

        assert!(matches!(
            handle.rename_garage_vehicle("missing".to_owned(), Some("X".to_owned())),
            Err(MobileRideDatabaseError::NotFound)
        ));

        handle.remove_garage_vehicle("euc-1".to_owned()).unwrap();
        assert_eq!(handle.list_garage_vehicles().unwrap(), Vec::new());

        handle.shutdown().unwrap();
        let _ = std::fs::remove_file(db_path);
    }

    #[test]
    fn garage_uses_the_battery_clock_across_speed_updates_and_disconnect() {
        let _guard = crate::tests::RIDE_DATABASE_TEST_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let (db_path, handle) = open_test_database();
        let recorder = handle.garage_snapshot_recorder();
        let mut observation = MobileGarageSnapshotObservationDto {
            platform_identifier: "board".to_owned(),
            display_name: "Board".to_owned(),
            vehicle_kind: MobileVehicleKindDto::Onewheel,
            connected: true,
            wall_now_ms: 10_000,
            monotonic_now_ms: 1_000,
            battery_percent: Some(0),
            voltage_mv: None,
            odometer_mm: None,
            battery_fresh: true,
            voltage_fresh: false,
            telemetry_observed_at_ms: Some(1_000),
            voltage_observed_at_ms: None,
            battery_observed_at_ms: Some(1_000),
        };
        recorder.record_observation(observation.clone()).unwrap();
        observation.wall_now_ms = 11_000;
        observation.monotonic_now_ms = 2_000;
        observation.telemetry_observed_at_ms = Some(2_000);
        recorder.record_observation(observation).unwrap();
        recorder.disconnect(12_000, 3_000).unwrap();
        let saved = handle.list_garage_vehicles().unwrap().remove(0);
        assert_eq!(saved.last_battery_percent, Some(0));
        assert_eq!(saved.battery_observed_at_ms, Some(10_000));
        handle.shutdown().unwrap();
        let _ = std::fs::remove_file(db_path);
    }

    #[test]
    fn recorder_initial_connection_and_re_render_do_not_restamp_battery() {
        let _guard = crate::tests::RIDE_DATABASE_TEST_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let (db_path, handle) = open_test_database();
        let recorder = handle.garage_snapshot_recorder();

        let voltage_only = MobileGarageSnapshotObservationDto {
            platform_identifier: "vesc-1".to_owned(),
            display_name: "VESC Board".to_owned(),
            vehicle_kind: MobileVehicleKindDto::Eskate,
            connected: true,
            wall_now_ms: 10_000,
            monotonic_now_ms: 1_500,
            battery_percent: None,
            voltage_mv: Some(50_400),
            odometer_mm: None,
            battery_fresh: false,
            voltage_fresh: true,
            telemetry_observed_at_ms: Some(1_000),
            voltage_observed_at_ms: None,
            battery_observed_at_ms: None,
        };
        let initial = recorder.record_observation(voltage_only.clone()).unwrap();
        let MobileGarageRecordOutcomeDto::Recorded { record: rec1 } = initial else {
            panic!("expected initial connection record");
        };
        assert_eq!(rec1.platform_identifier, "vesc-1");
        assert_eq!(rec1.last_battery_percent, None);
        assert_eq!(rec1.last_voltage_mv, Some(50_400));
        assert_eq!(rec1.battery_observed_at_ms, Some(10_000));
        assert_eq!(rec1.last_connected_at_ms, 10_000);

        // Re-render with the same telemetry monotonic timestamp must not restamp battery_observed_at_ms.
        let rerender = recorder
            .record_observation(MobileGarageSnapshotObservationDto {
                wall_now_ms: 45_000,
                monotonic_now_ms: 2_000,
                ..voltage_only
            })
            .unwrap();
        assert_eq!(rerender, MobileGarageRecordOutcomeDto::Unchanged);

        // Disconnect later updates last_connected_at_ms without restamping battery_observed_at_ms.
        let disconnected = recorder
            .record_observation(MobileGarageSnapshotObservationDto {
                platform_identifier: String::new(),
                display_name: String::new(),
                vehicle_kind: MobileVehicleKindDto::Unknown,
                connected: false,
                wall_now_ms: 90_000,
                monotonic_now_ms: 5_000,
                battery_percent: None,
                voltage_mv: None,
                odometer_mm: None,
                battery_fresh: false,
                voltage_fresh: false,
                telemetry_observed_at_ms: None,
                voltage_observed_at_ms: None,
                battery_observed_at_ms: None,
            })
            .unwrap();
        let MobileGarageRecordOutcomeDto::Recorded { record: rec3 } = disconnected else {
            panic!("expected disconnect flush");
        };
        assert_eq!(rec3.last_connected_at_ms, 90_000);
        assert_eq!(rec3.battery_observed_at_ms, Some(10_000));
        assert_eq!(rec3.last_voltage_mv, Some(50_400));

        let stored = handle.list_garage_vehicles().unwrap();
        assert_eq!(stored, vec![rec3]);

        handle.shutdown().unwrap();
        let _ = std::fs::remove_file(db_path);
    }

    #[test]
    fn recorder_retains_fresh_sibling_battery_and_voltage_and_ignores_stale_sibling() {
        let _guard = crate::tests::RIDE_DATABASE_TEST_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let (db_path, handle) = open_test_database();
        let recorder = MobileGarageSnapshotRecorder::new(Arc::clone(&handle));

        // 1. Fresh sibling voltage retained when battery-only update arrives within freshness window.
        let initial = recorder
            .record_observation(MobileGarageSnapshotObservationDto {
                platform_identifier: "lynx-1".to_owned(),
                display_name: "Veteran Lynx".to_owned(),
                vehicle_kind: MobileVehicleKindDto::ElectricUnicycle,
                connected: true,
                wall_now_ms: 10_000,
                monotonic_now_ms: 2_000,
                battery_percent: Some(82),
                voltage_mv: Some(126_000),
                odometer_mm: None,
                battery_fresh: true,
                voltage_fresh: true,
                telemetry_observed_at_ms: Some(2_000),
                voltage_observed_at_ms: Some(2_000),
                battery_observed_at_ms: None,
            })
            .unwrap();
        assert!(matches!(
            initial,
            MobileGarageRecordOutcomeDto::Recorded { .. }
        ));

        let battery_only = recorder
            .record_observation(MobileGarageSnapshotObservationDto {
                platform_identifier: "lynx-1".to_owned(),
                display_name: "Veteran Lynx".to_owned(),
                vehicle_kind: MobileVehicleKindDto::ElectricUnicycle,
                connected: true,
                wall_now_ms: 10_500,
                monotonic_now_ms: 2_500,
                battery_percent: Some(81),
                voltage_mv: Some(126_000),
                odometer_mm: None,
                battery_fresh: true,
                voltage_fresh: true,
                telemetry_observed_at_ms: Some(2_500),
                voltage_observed_at_ms: Some(2_000),
                battery_observed_at_ms: None,
            })
            .unwrap();
        let MobileGarageRecordOutcomeDto::Recorded { record: rec_bat } = battery_only else {
            panic!("expected immediate persist on battery percent change");
        };
        assert_eq!(rec_bat.last_battery_percent, Some(81));
        assert_eq!(rec_bat.last_voltage_mv, Some(126_000));
        assert_eq!(rec_bat.battery_observed_at_ms, Some(10_500));

        // 2. Coalesced voltage + speed delta retains unchanged battery %, then speed-only delta
        //    neither advances battery_observed_at_ms nor wipes voltage.
        let throttled_voltage = recorder
            .record_observation(MobileGarageSnapshotObservationDto {
                platform_identifier: "lynx-1".to_owned(),
                display_name: "Veteran Lynx".to_owned(),
                vehicle_kind: MobileVehicleKindDto::ElectricUnicycle,
                connected: true,
                wall_now_ms: 11_000,
                monotonic_now_ms: 2_900,
                battery_percent: Some(81),
                voltage_mv: Some(125_400),
                odometer_mm: None,
                battery_fresh: true,
                voltage_fresh: true,
                telemetry_observed_at_ms: Some(2_800),
                voltage_observed_at_ms: Some(2_600),
                battery_observed_at_ms: None,
            })
            .unwrap();
        assert_eq!(throttled_voltage, MobileGarageRecordOutcomeDto::Unchanged);

        let speed_only = recorder
            .record_observation(MobileGarageSnapshotObservationDto {
                platform_identifier: "lynx-1".to_owned(),
                display_name: "Veteran Lynx".to_owned(),
                vehicle_kind: MobileVehicleKindDto::ElectricUnicycle,
                connected: true,
                wall_now_ms: 12_000,
                monotonic_now_ms: 3_100,
                battery_percent: Some(81),
                voltage_mv: Some(125_400),
                odometer_mm: None,
                battery_fresh: true,
                voltage_fresh: true,
                telemetry_observed_at_ms: Some(3_000),
                voltage_observed_at_ms: Some(2_600),
                battery_observed_at_ms: None,
            })
            .unwrap();
        assert_eq!(speed_only, MobileGarageRecordOutcomeDto::Unchanged);

        let MobileGarageRecordOutcomeDto::Recorded { record: flushed } =
            recorder.disconnect(15_000, 3_500).unwrap()
        else {
            panic!("expected disconnect flush");
        };
        assert_eq!(flushed.last_battery_percent, Some(81));
        assert_eq!(flushed.last_voltage_mv, Some(125_400));
        assert_eq!(flushed.battery_observed_at_ms, Some(11_000));
        assert_eq!(flushed.last_connected_at_ms, 15_000);

        // 3. Stale sibling battery (>2_000ms old) must NOT be paired with a later voltage-only timestamp.
        handle.shutdown().unwrap();
        let _ = std::fs::remove_file(db_path);
    }

    #[test]
    fn recorder_ignores_stale_sibling_and_retains_without_telemetry_timestamps() {
        let _guard = crate::tests::RIDE_DATABASE_TEST_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let (db_path, handle) = open_test_database();
        let recorder = MobileGarageSnapshotRecorder::new(Arc::clone(&handle));

        // 3. Stale sibling battery (>2_000ms old) must NOT be paired with a later voltage-only timestamp.
        let _ = recorder
            .record_observation(MobileGarageSnapshotObservationDto {
                platform_identifier: "lynx-2".to_owned(),
                display_name: "Lynx Two".to_owned(),
                vehicle_kind: MobileVehicleKindDto::ElectricUnicycle,
                connected: true,
                wall_now_ms: 20_000,
                monotonic_now_ms: 1_000,
                battery_percent: Some(80),
                voltage_mv: Some(124_000),
                odometer_mm: None,
                battery_fresh: true,
                voltage_fresh: true,
                telemetry_observed_at_ms: Some(1_000),
                voltage_observed_at_ms: Some(1_000),
                battery_observed_at_ms: None,
            })
            .unwrap();
        let voltage_later = recorder
            .record_observation(MobileGarageSnapshotObservationDto {
                platform_identifier: "lynx-2".to_owned(),
                display_name: "Lynx Two".to_owned(),
                vehicle_kind: MobileVehicleKindDto::ElectricUnicycle,
                connected: true,
                wall_now_ms: 30_000,
                monotonic_now_ms: 10_000,
                battery_percent: None,
                voltage_mv: Some(123_000),
                odometer_mm: None,
                battery_fresh: false,
                voltage_fresh: true,
                telemetry_observed_at_ms: Some(10_000),
                voltage_observed_at_ms: Some(10_000),
                battery_observed_at_ms: None,
            })
            .unwrap();
        assert_eq!(voltage_later, MobileGarageRecordOutcomeDto::Unchanged);
        let MobileGarageRecordOutcomeDto::Recorded {
            record: stale_sibling_flush,
        } = recorder.disconnect(35_000, 12_000).unwrap()
        else {
            panic!("expected disconnect flush for lynx-2");
        };
        assert_eq!(stale_sibling_flush.last_battery_percent, None);
        assert_eq!(stale_sibling_flush.last_voltage_mv, Some(123_000));
        assert_eq!(stale_sibling_flush.battery_observed_at_ms, Some(30_000));

        // 4. Caller without telemetry_observed_at_ms still retains fresh sibling across packets.
        let _ = recorder
            .record_observation(MobileGarageSnapshotObservationDto {
                platform_identifier: "lynx-3".to_owned(),
                display_name: "Lynx Three".to_owned(),
                vehicle_kind: MobileVehicleKindDto::ElectricUnicycle,
                connected: true,
                wall_now_ms: 40_000,
                monotonic_now_ms: 1_000,
                battery_percent: Some(74),
                voltage_mv: None,
                odometer_mm: None,
                battery_fresh: true,
                voltage_fresh: false,
                telemetry_observed_at_ms: None,
                voltage_observed_at_ms: None,
                battery_observed_at_ms: None,
            })
            .unwrap();
        let sibling_voltage = recorder
            .record_observation(MobileGarageSnapshotObservationDto {
                platform_identifier: "lynx-3".to_owned(),
                display_name: "Lynx Three".to_owned(),
                vehicle_kind: MobileVehicleKindDto::ElectricUnicycle,
                connected: true,
                wall_now_ms: 40_500,
                monotonic_now_ms: 1_500,
                battery_percent: None,
                voltage_mv: Some(120_000),
                odometer_mm: None,
                battery_fresh: false,
                voltage_fresh: true,
                telemetry_observed_at_ms: None,
                voltage_observed_at_ms: None,
                battery_observed_at_ms: None,
            })
            .unwrap();
        assert_eq!(sibling_voltage, MobileGarageRecordOutcomeDto::Unchanged);
        let MobileGarageRecordOutcomeDto::Recorded {
            record: sibling_flush,
        } = recorder.disconnect(41_000, 2_000).unwrap()
        else {
            panic!("expected disconnect flush for lynx-3");
        };
        assert_eq!(sibling_flush.last_battery_percent, Some(74));
        assert_eq!(sibling_flush.last_voltage_mv, Some(120_000));
        assert_eq!(sibling_flush.battery_observed_at_ms, Some(40_500));

        handle.shutdown().unwrap();
        let _ = std::fs::remove_file(db_path);
    }

    #[test]
    fn recorder_applies_30s_monotonic_throttle_and_emits_after_window() {
        let _guard = crate::tests::RIDE_DATABASE_TEST_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let (db_path, handle) = open_test_database();
        let recorder = handle.garage_snapshot_recorder();

        let gt_obs = |wall_now_ms, monotonic_now_ms, battery_percent, voltage_mv, odometer_mm| {
            MobileGarageSnapshotObservationDto {
                platform_identifier: "gt-1".to_owned(),
                display_name: "Onewheel GT".to_owned(),
                vehicle_kind: MobileVehicleKindDto::Onewheel,
                connected: true,
                wall_now_ms,
                monotonic_now_ms,
                battery_percent: Some(battery_percent),
                voltage_mv: Some(voltage_mv),
                odometer_mm: Some(odometer_mm),
                battery_fresh: true,
                voltage_fresh: true,
                telemetry_observed_at_ms: Some(monotonic_now_ms),
                voltage_observed_at_ms: Some(monotonic_now_ms),
                battery_observed_at_ms: None,
            }
        };

        let initial = recorder
            .record_observation(gt_obs(100_000, 1_000, 80, 72_000, 1_000_000))
            .unwrap();
        assert!(matches!(
            initial,
            MobileGarageRecordOutcomeDto::Recorded { .. }
        ));

        // 29_999 ms later: voltage + odometer changed, battery unchanged -> suppressed.
        let suppressed = recorder
            .record_observation(gt_obs(129_999, 30_999, 80, 71_500, 1_005_000))
            .unwrap();
        assert_eq!(suppressed, MobileGarageRecordOutcomeDto::Unchanged);

        // Exactly 30_000 ms later (1_000 + 30_000 = 31_000): emits throttled voltage + odometer.
        let emitted = recorder
            .record_observation(gt_obs(130_000, 31_000, 80, 71_500, 1_005_000))
            .unwrap();
        let MobileGarageRecordOutcomeDto::Recorded { record: rec_30s } = emitted else {
            panic!("expected post-30s emission");
        };
        assert_eq!(rec_30s.last_voltage_mv, Some(71_500));
        assert_eq!(rec_30s.last_odometer_mm, Some(1_005_000));
        assert_eq!(rec_30s.last_connected_at_ms, 130_000);

        // Another 30_000 ms later with no changes -> Unchanged (no redundant write).
        let idle = recorder
            .record_observation(gt_obs(160_000, 61_000, 80, 71_500, 1_005_000))
            .unwrap();
        assert_eq!(idle, MobileGarageRecordOutcomeDto::Unchanged);

        // Battery % drop bypasses the 30s throttle immediately.
        let battery_drop = recorder
            .record_observation(gt_obs(162_000, 63_000, 79, 71_200, 1_006_000))
            .unwrap();
        assert_battery_drop_bypassed(battery_drop);

        handle.shutdown().unwrap();
        let _ = std::fs::remove_file(db_path);
    }

    #[test]
    fn recorder_disconnect_flushes_throttled_change_and_resets_session() {
        let _guard = crate::tests::RIDE_DATABASE_TEST_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let (db_path, handle) = open_test_database();
        let recorder = handle.garage_snapshot_recorder();

        let _ = recorder
            .record_observation(MobileGarageSnapshotObservationDto {
                platform_identifier: "s22-1".to_owned(),
                display_name: "KingSong S22".to_owned(),
                vehicle_kind: MobileVehicleKindDto::ElectricUnicycle,
                connected: true,
                wall_now_ms: 10_000,
                monotonic_now_ms: 1_000,
                battery_percent: Some(65),
                voltage_mv: Some(112_000),
                odometer_mm: Some(3_000_000),
                battery_fresh: true,
                voltage_fresh: true,
                telemetry_observed_at_ms: Some(1_000),
                voltage_observed_at_ms: Some(1_000),
                battery_observed_at_ms: None,
            })
            .unwrap();

        let throttled = recorder
            .record_observation(MobileGarageSnapshotObservationDto {
                platform_identifier: "s22-1".to_owned(),
                display_name: "KingSong S22".to_owned(),
                vehicle_kind: MobileVehicleKindDto::ElectricUnicycle,
                connected: true,
                wall_now_ms: 14_000,
                monotonic_now_ms: 5_000,
                battery_percent: Some(65),
                voltage_mv: Some(111_400),
                odometer_mm: Some(3_002_000),
                battery_fresh: true,
                voltage_fresh: true,
                telemetry_observed_at_ms: Some(5_000),
                voltage_observed_at_ms: Some(5_000),
                battery_observed_at_ms: None,
            })
            .unwrap();
        assert_eq!(throttled, MobileGarageRecordOutcomeDto::Unchanged);

        let MobileGarageRecordOutcomeDto::Recorded { record: flushed } =
            recorder.disconnect(18_000, 9_000).unwrap()
        else {
            panic!("expected disconnect flush");
        };
        assert_eq!(flushed.last_voltage_mv, Some(111_400));
        assert_eq!(flushed.last_odometer_mm, Some(3_002_000));
        assert_eq!(flushed.battery_observed_at_ms, Some(14_000));
        assert_eq!(flushed.last_connected_at_ms, 18_000);

        // Second disconnect with no active session is a no-op.
        assert_eq!(
            recorder.disconnect(19_000, 10_000).unwrap(),
            MobileGarageRecordOutcomeDto::Unchanged
        );

        // Reconnecting immediately records a fresh initial session timestamp.
        let reconnect = recorder
            .record_observation(MobileGarageSnapshotObservationDto {
                platform_identifier: "s22-1".to_owned(),
                display_name: "KingSong S22".to_owned(),
                vehicle_kind: MobileVehicleKindDto::ElectricUnicycle,
                connected: true,
                wall_now_ms: 22_000,
                monotonic_now_ms: 12_000,
                battery_percent: None,
                voltage_mv: None,
                odometer_mm: None,
                battery_fresh: false,
                voltage_fresh: false,
                telemetry_observed_at_ms: Some(12_000),
                voltage_observed_at_ms: None,
                battery_observed_at_ms: None,
            })
            .unwrap();
        let MobileGarageRecordOutcomeDto::Recorded {
            record: reconnected,
        } = reconnect
        else {
            panic!("expected reconnect initial record");
        };
        // Preserves prior SQLite battery/voltage/odometer/timestamp while updating last_connected_at_ms.
        assert_eq!(reconnected.last_connected_at_ms, 22_000);
        assert_eq!(reconnected.last_battery_percent, Some(65));
        assert_eq!(reconnected.last_voltage_mv, Some(111_400));
        assert_eq!(reconnected.last_odometer_mm, Some(3_002_000));
        assert_eq!(reconnected.battery_observed_at_ms, Some(14_000));

        handle.shutdown().unwrap();
        let _ = std::fs::remove_file(db_path);
    }

    #[test]
    fn recorder_switching_platform_identifiers_flushes_previous_and_preserves_nickname() {
        let _guard = crate::tests::RIDE_DATABASE_TEST_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let (db_path, handle) = open_test_database();
        let recorder = handle.garage_snapshot_recorder();

        let _ = recorder
            .record_observation(MobileGarageSnapshotObservationDto {
                platform_identifier: "wheel-a".to_owned(),
                display_name: "Begode Falcon".to_owned(),
                vehicle_kind: MobileVehicleKindDto::ElectricUnicycle,
                connected: true,
                wall_now_ms: 10_000,
                monotonic_now_ms: 1_000,
                battery_percent: Some(90),
                voltage_mv: Some(100_000),
                odometer_mm: Some(500_000),
                battery_fresh: true,
                voltage_fresh: true,
                telemetry_observed_at_ms: Some(1_000),
                voltage_observed_at_ms: Some(1_000),
                battery_observed_at_ms: None,
            })
            .unwrap();
        handle
            .rename_garage_vehicle("wheel-a".to_owned(), Some("Trail Rig".to_owned()))
            .unwrap();

        let throttled = recorder
            .record_observation(MobileGarageSnapshotObservationDto {
                platform_identifier: "wheel-a".to_owned(),
                display_name: "Begode Falcon".to_owned(),
                vehicle_kind: MobileVehicleKindDto::ElectricUnicycle,
                connected: true,
                wall_now_ms: 14_000,
                monotonic_now_ms: 5_000,
                battery_percent: Some(90),
                voltage_mv: Some(99_200),
                odometer_mm: Some(501_000),
                battery_fresh: true,
                voltage_fresh: true,
                telemetry_observed_at_ms: Some(5_000),
                voltage_observed_at_ms: Some(5_000),
                battery_observed_at_ms: None,
            })
            .unwrap();
        assert_eq!(throttled, MobileGarageRecordOutcomeDto::Unchanged);

        // Switching directly to wheel-b flushes wheel-a's throttled state and records wheel-b.
        let switched = recorder
            .record_observation(MobileGarageSnapshotObservationDto {
                platform_identifier: "wheel-b".to_owned(),
                display_name: "Ninebot Max".to_owned(),
                vehicle_kind: MobileVehicleKindDto::Scooter,
                connected: true,
                wall_now_ms: 15_000,
                monotonic_now_ms: 6_000,
                battery_percent: Some(75),
                voltage_mv: Some(41_000),
                odometer_mm: Some(250_000),
                battery_fresh: true,
                voltage_fresh: true,
                telemetry_observed_at_ms: Some(6_000),
                voltage_observed_at_ms: Some(6_000),
                battery_observed_at_ms: None,
            })
            .unwrap();
        let MobileGarageRecordOutcomeDto::Switched {
            flushed_previous,
            recorded,
        } = switched
        else {
            panic!("expected Switched outcome");
        };

        assert_eq!(flushed_previous.platform_identifier, "wheel-a");
        assert_eq!(flushed_previous.nickname.as_deref(), Some("Trail Rig"));
        assert_eq!(flushed_previous.last_voltage_mv, Some(99_200));
        assert_eq!(flushed_previous.last_odometer_mm, Some(501_000));
        assert_eq!(flushed_previous.battery_observed_at_ms, Some(14_000));
        assert_eq!(flushed_previous.last_connected_at_ms, 15_000);

        assert_eq!(recorded.platform_identifier, "wheel-b");
        assert_eq!(recorded.vehicle_kind, MobileVehicleKindDto::Scooter);
        assert_eq!(recorded.last_battery_percent, Some(75));
        assert_eq!(recorded.last_voltage_mv, Some(41_000));
        assert_eq!(recorded.last_connected_at_ms, 15_000);

        let listed = handle.list_garage_vehicles().unwrap();
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0], flushed_previous);
        assert_eq!(listed[1], recorded);

        handle.shutdown().unwrap();
        let _ = std::fs::remove_file(db_path);
    }

    #[test]
    fn recorder_preserves_db_battery_on_stale_disconnect_and_battery_free_reconnect() {
        let _guard = crate::tests::RIDE_DATABASE_TEST_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let (db_path, handle) = open_test_database();
        let recorder = handle.garage_snapshot_recorder();

        let initial = recorder
            .record_observation(MobileGarageSnapshotObservationDto {
                platform_identifier: "lynx-stale".to_owned(),
                display_name: "Lynx".to_owned(),
                vehicle_kind: MobileVehicleKindDto::ElectricUnicycle,
                connected: true,
                wall_now_ms: 20_000,
                monotonic_now_ms: 2_700,
                battery_percent: Some(81),
                voltage_mv: Some(126_000),
                odometer_mm: Some(500_000),
                battery_fresh: true,
                voltage_fresh: true,
                telemetry_observed_at_ms: Some(2_700),
                voltage_observed_at_ms: Some(2_700),
                battery_observed_at_ms: None,
            })
            .unwrap();
        assert!(matches!(
            initial,
            MobileGarageRecordOutcomeDto::Recorded { .. }
        ));

        // Disconnect well past telemetry freshness window: updates last_connected_at_ms only.
        let MobileGarageRecordOutcomeDto::Recorded {
            record: after_stale_disconnect,
        } = recorder.disconnect(50_000, 30_000).unwrap()
        else {
            panic!("expected disconnect flush");
        };
        assert_eq!(after_stale_disconnect.last_connected_at_ms, 50_000);
        assert_eq!(after_stale_disconnect.battery_observed_at_ms, Some(20_000));
        assert_eq!(after_stale_disconnect.last_battery_percent, Some(81));
        assert_eq!(after_stale_disconnect.last_voltage_mv, Some(126_000));

        // Reconnect with fresh speed-only telemetry (no battery/voltage): preserves DB battery.
        let MobileGarageRecordOutcomeDto::Recorded {
            record: after_speed_only,
        } = recorder
            .record_observation(MobileGarageSnapshotObservationDto {
                platform_identifier: "lynx-stale".to_owned(),
                display_name: "Lynx".to_owned(),
                vehicle_kind: MobileVehicleKindDto::ElectricUnicycle,
                connected: true,
                wall_now_ms: 60_000,
                monotonic_now_ms: 40_000,
                battery_percent: None,
                voltage_mv: None,
                odometer_mm: None,
                battery_fresh: false,
                voltage_fresh: false,
                telemetry_observed_at_ms: Some(40_000),
                voltage_observed_at_ms: None,
                battery_observed_at_ms: None,
            })
            .unwrap()
        else {
            panic!("expected initial reconnect record");
        };
        assert_eq!(after_speed_only.last_connected_at_ms, 60_000);
        assert_eq!(after_speed_only.last_battery_percent, Some(81));
        assert_eq!(after_speed_only.last_voltage_mv, Some(126_000));
        assert_eq!(after_speed_only.last_odometer_mm, Some(500_000));
        assert_eq!(after_speed_only.battery_observed_at_ms, Some(20_000));

        // Invalid connected observation (blank identifier / battery > 100) fails cleanly without
        // flushing or corrupting the active session.
        assert_invalid_observation_rejected(&recorder);

        handle.shutdown().unwrap();
        let _ = std::fs::remove_file(db_path);
    }

    fn assert_battery_drop_bypassed(outcome: MobileGarageRecordOutcomeDto) {
        let MobileGarageRecordOutcomeDto::Recorded { record: rec_drop } = outcome else {
            panic!("expected immediate persist on battery drop");
        };
        assert_eq!(rec_drop.last_battery_percent, Some(79));
        assert_eq!(rec_drop.last_voltage_mv, Some(71_200));
        assert_eq!(rec_drop.last_odometer_mm, Some(1_006_000));
    }

    fn assert_invalid_observation_rejected(recorder: &MobileGarageSnapshotRecorder) {
        assert!(matches!(
            recorder.record_observation(MobileGarageSnapshotObservationDto {
                platform_identifier: "   ".to_owned(),
                display_name: "Invalid".to_owned(),
                vehicle_kind: MobileVehicleKindDto::ElectricUnicycle,
                connected: true,
                wall_now_ms: 61_000,
                monotonic_now_ms: 41_000,
                battery_percent: None,
                voltage_mv: None,
                odometer_mm: None,
                battery_fresh: false,
                voltage_fresh: false,
                telemetry_observed_at_ms: None,
                voltage_observed_at_ms: None,
                battery_observed_at_ms: None,
            }),
            Err(MobileRideDatabaseError::StorageFailure)
        ));
        assert!(matches!(
            recorder.record_observation(MobileGarageSnapshotObservationDto {
                platform_identifier: "lynx-stale".to_owned(),
                display_name: "Lynx".to_owned(),
                vehicle_kind: MobileVehicleKindDto::ElectricUnicycle,
                connected: true,
                wall_now_ms: 62_000,
                monotonic_now_ms: 42_000,
                battery_percent: Some(101),
                voltage_mv: None,
                odometer_mm: None,
                battery_fresh: true,
                voltage_fresh: false,
                telemetry_observed_at_ms: Some(42_000),
                voltage_observed_at_ms: None,
                battery_observed_at_ms: None,
            }),
            Err(MobileRideDatabaseError::StorageFailure)
        ));
    }
}
