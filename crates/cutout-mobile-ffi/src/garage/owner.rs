//! Admission is synchronous. Only a database worker may execute a ticket, and
//! whichever worker arrives first must finish all earlier accepted work first.
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};

use cutout_core::GarageObservationGate;

use super::{
    MobileGarageRecordOutcomeDto, MobileGarageSnapshotObservationDto, MobileGarageSnapshotRecorder,
    MobileGarageVehicleDto, MobileRideDatabaseError, RideDatabaseHandle, map_ride_database_error,
};

/// Operations on the same saved vehicles and live recorder.
#[derive(Debug, uniffi::Enum)]
pub enum MobileGarageCommand {
    Refresh,
    Rename {
        platform_identifier: String,
        nickname: Option<String>,
    },
    Remove {
        platform_identifier: String,
    },
    Observe {
        observation: MobileGarageSnapshotObservationDto,
    },
    Disconnect {
        wall_now_ms: u64,
        monotonic_now_ms: u64,
    },
}

/// Last committed rows plus the most recent operation error, if any.
#[derive(Clone, Debug, Default, uniffi::Record)]
pub struct MobileGarageViewDto {
    pub vehicles: Vec<MobileGarageVehicleDto>,
    pub error: Option<String>,
}

type Completion = OnceLock<Result<bool, MobileRideDatabaseError>>;

#[derive(Debug, Default)]
struct Inbox {
    gate: GarageObservationGate,
    pending: VecDeque<(Arc<MobileGarageCommand>, Weak<Completion>)>,
}

/// One owner per application. Neither submission nor snapshot reads wait on SQLite.
#[derive(Debug, Default, uniffi::Object)]
pub struct MobileGarageOwner {
    inbox: Mutex<Inbox>,
    writer: Mutex<Option<Arc<MobileGarageSnapshotRecorder>>>,
    view: Mutex<MobileGarageViewDto>,
}

/// A ticket for off-main execution. Dropping an unstarted ticket cancels it.
#[derive(Debug, uniffi::Object)]
pub struct MobileGarageWork {
    owner: Arc<MobileGarageOwner>,
    completion: Arc<Completion>,
}

#[uniffi::export]
impl MobileGarageOwner {
    #[uniffi::constructor]
    #[must_use]
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Reserve an ordered position before dispatching to any native executor.
    #[must_use]
    pub fn submit(self: Arc<Self>, command: MobileGarageCommand) -> Option<Arc<MobileGarageWork>> {
        let mut inbox = self.inbox.lock().unwrap_or_else(PoisonError::into_inner);
        inbox
            .pending
            .retain(|(_, ticket)| ticket.strong_count() != 0);
        // Pending observations influence throttling only while their workers
        // are alive. A rejected native dispatch cannot consume a disconnect.
        let mut gate = inbox.gate.clone();
        for (pending, _) in &inbox.pending {
            pending.admit(&mut gate);
        }
        if !command.admit(&mut gate) {
            return None;
        }
        let completion = Arc::new(OnceLock::new());
        inbox
            .pending
            .push_back((Arc::new(command), Arc::downgrade(&completion)));
        drop(inbox);
        Some(Arc::new(MobileGarageWork {
            owner: self,
            completion,
        }))
    }

    /// Read at delivery time so delayed callbacks cannot restore a previous list.
    #[must_use]
    pub fn snapshot(&self) -> MobileGarageViewDto {
        self.view
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

#[uniffi::export]
impl MobileGarageWork {
    /// Execute through this ticket exactly once. Returns whether its command published rows.
    ///
    /// # Errors
    /// Returns this command's own database error, even if a later ticket ran first.
    #[allow(clippy::needless_pass_by_value, reason = "UniFFI owns handles")]
    pub fn execute(
        &self,
        database: Arc<RideDatabaseHandle>,
    ) -> Result<bool, MobileRideDatabaseError> {
        let mut writer = self
            .owner
            .writer
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let recorder = writer.get_or_insert_with(|| database.garage_snapshot_recorder());
        while self.completion.get().is_none() {
            let (command, ticket) = {
                let mut inbox = self
                    .owner
                    .inbox
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                loop {
                    let Some((command, ticket)) = inbox.pending.front() else {
                        return Err(MobileRideDatabaseError::StorageFailure);
                    };
                    if let Some(ticket) = ticket.upgrade() {
                        break (Arc::clone(command), ticket);
                    }
                    inbox.pending.pop_front();
                }
            };
            let applied = command.apply(&database, recorder);
            {
                let mut inbox = self
                    .owner
                    .inbox
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                inbox.pending.pop_front();
                if applied.is_ok() {
                    command.admit(&mut inbox.gate);
                }
            }
            let result = applied.and_then(|changed| {
                if !changed {
                    return Ok(false);
                }
                let vehicles = database.list_garage_vehicles()?;
                *self
                    .owner
                    .view
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner) = MobileGarageViewDto {
                    vehicles,
                    error: None,
                };
                Ok(true)
            });
            if let Err(error) = &result {
                self.owner
                    .view
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .error = Some(error.to_string());
            }
            let _ = ticket.set(result);
        }
        self.completion
            .get()
            .cloned()
            .ok_or(MobileRideDatabaseError::StorageFailure)?
    }
}

impl MobileGarageCommand {
    fn admit(&self, gate: &mut GarageObservationGate) -> bool {
        match self {
            Self::Observe { observation } => gate.admit(
                observation.platform_identifier.clone(),
                observation.battery_percent,
                observation.voltage_mv,
                observation.connected,
                observation.monotonic_now_ms,
            ),
            Self::Disconnect { .. } => gate.disconnect(),
            _ => true,
        }
    }

    fn apply(
        &self,
        database: &RideDatabaseHandle,
        recorder: &MobileGarageSnapshotRecorder,
    ) -> Result<bool, MobileRideDatabaseError> {
        let outcome = match self {
            Self::Refresh => return Ok(true),
            Self::Rename {
                platform_identifier,
                nickname,
            } => {
                let nickname = nickname
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned);
                database.rename_garage_vehicle(platform_identifier.clone(), nickname)?;
                return Ok(true);
            }
            Self::Remove {
                platform_identifier,
            } => {
                database.remove_garage_vehicle(platform_identifier.clone())?;
                // Disconnect must not reinsert a vehicle the rider just removed.
                let mut state = recorder
                    .state
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                if state
                    .active
                    .as_ref()
                    .is_some_and(|a| a.platform_identifier == platform_identifier.trim())
                {
                    *state = super::GarageRecorderState::default();
                }
                return Ok(true);
            }
            Self::Observe { observation } => {
                let mut observation = observation.clone();
                if observation.display_name.trim().is_empty()
                    && let Some(saved) = database
                        .inner
                        .get_garage_vehicle(&observation.platform_identifier)
                        .map_err(map_ride_database_error)?
                {
                    observation.display_name = saved.display_name;
                }
                recorder.record_observation(observation)?
            }
            Self::Disconnect {
                wall_now_ms,
                monotonic_now_ms,
            } => recorder.disconnect(*wall_now_ms, *monotonic_now_ms)?,
        };
        Ok(outcome != MobileGarageRecordOutcomeDto::Unchanged)
    }
}
