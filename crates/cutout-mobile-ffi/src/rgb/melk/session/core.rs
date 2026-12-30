//! Thread-safe `UniFFI` handle for the MELK session reducer.

use std::sync::{Arc, Mutex, PoisonError};

use cutout_core::{
    LightingBrightness, LightingPowerState, MelkControl, RgbColor, RgbLightingCommand,
};
use cutout_protocols::MelkLightingProfile;

use super::super::commands::plan_schedule;
use super::{
    contract::{
        MobileMelkLightingCharacteristicEvidenceDto, MobileMelkLightingSessionActionDto,
        MobileMelkLightingSessionCandidateDto, MobileMelkLightingSessionEventDto,
        MobileMelkLightingSessionSnapshotDto, MobileMelkLightingSessionStateDto,
        MobileMelkLightingTimerDto,
    },
    reducer::SessionReducer,
};
use crate::{
    MobileMelkClockDto, MobileMelkLightingError, MobileMelkLightingRestoreStateDto,
    MobileMelkLightingWriteDto, MobileMelkLightingWriteModeDto, MobileMelkScheduleDto,
    mobile_melk_control, mobile_melk_transport_action,
};
use cutout_application::lighting::melk::{self as application_melk, session as application};

/// Rust-owned MELK session exposed to the thin `CoreBluetooth` wrapper.
#[derive(Debug, uniffi::Object)]
pub struct MobileMelkLightingSessionCore {
    inner: Mutex<SessionReducer>,
}

#[uniffi::export]
impl MobileMelkLightingSessionCore {
    /// Creates an idle session core.
    #[uniffi::constructor]
    #[must_use]
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::new(SessionReducer::default()),
        })
    }

    /// Starts the session with an optional remembered platform identifier.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI owns optional String values at the FFI boundary."
    )]
    pub fn start(&self, preferred_platform_identifier: Option<String>) {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .start(preferred_platform_identifier.as_deref());
    }

    /// Stops the session and prevents future reconnects.
    pub fn stop(&self) {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .stop();
    }

    /// Submits one `CoreBluetooth` event.
    pub fn handle(&self, event: MobileMelkLightingSessionEventDto) {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .handle(event.into());
    }

    /// Selects a first-pairing candidate.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI owns String values at the FFI boundary."
    )]
    pub fn select_candidate(&self, platform_identifier: String) {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .select(&platform_identifier);
    }

    /// Enqueues a power command if the verified profile is ready.
    pub fn set_power(&self, on: bool) -> bool {
        self.command(mobile_melk_transport_action(
            MelkLightingProfile::write_action(RgbLightingCommand::SetPower(if on {
                LightingPowerState::On
            } else {
                LightingPowerState::Off
            })),
        ))
    }

    /// Enqueues a solid-color command if the verified profile is ready.
    pub fn set_solid_color(&self, red: u8, green: u8, blue: u8) -> bool {
        self.command(mobile_melk_transport_action(
            MelkLightingProfile::write_action(RgbLightingCommand::SetSolidColor(RgbColor::new(
                red, green, blue,
            ))),
        ))
    }

    /// Enqueues a brightness command if the value is valid and the profile is ready.
    ///
    /// # Errors
    ///
    /// Returns [`MobileMelkLightingError::InvalidBrightness`] when `percentage` exceeds 100.
    pub fn set_brightness(&self, percentage: u8) -> Result<bool, MobileMelkLightingError> {
        let brightness = LightingBrightness::try_from_percent(percentage)
            .map_err(|_| MobileMelkLightingError::InvalidBrightness)?;
        let write = mobile_melk_transport_action(MelkLightingProfile::write_action(
            RgbLightingCommand::SetBrightness(brightness),
        ));
        Ok(self.command(write))
    }

    /// Enqueues an effect-speed command.
    pub fn set_effect_speed(&self, speed: u8) -> bool {
        self.command(mobile_melk_control(MelkControl::Speed(speed)))
    }

    /// Enqueues a complete restore state.
    ///
    /// # Errors
    ///
    /// Returns a validation error when the restore state is invalid.
    pub fn apply_state(
        &self,
        state: MobileMelkLightingRestoreStateDto,
    ) -> Result<bool, MobileMelkLightingError> {
        LightingBrightness::try_from_percent(state.brightness)
            .map_err(|_| MobileMelkLightingError::InvalidBrightness)?;
        let state = state
            .try_into()
            .map_err(|_| MobileMelkLightingError::InvalidPlayback)?;
        let writes = MelkLightingProfile::plan_state(state)
            .into_iter()
            .map(mobile_melk_transport_action)
            .collect::<Vec<_>>();
        let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        if !inner.is_ready()
            || writes
                .iter()
                .any(|write| write.mode != MobileMelkLightingWriteModeDto::WithoutResponse)
        {
            return Ok(false);
        }
        Ok(inner.queue_writes(writes.into_iter().map(Into::into)))
    }

    /// Enqueues a controller-local schedule after synchronizing its local clock.
    ///
    /// # Errors
    ///
    /// Returns a validation error when the schedule or clock is invalid.
    pub fn set_schedule(
        &self,
        schedule: MobileMelkScheduleDto,
        clock: MobileMelkClockDto,
    ) -> Result<bool, MobileMelkLightingError> {
        let writes = plan_schedule(schedule, clock)?;
        let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        if !inner.is_ready() {
            return Ok(false);
        }
        Ok(inner.queue_writes(writes.into_iter().map(Into::into)))
    }

    /// Marks the latest requested command as physically confirmed.
    pub fn mark_last_command_confirmed(&self) -> bool {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .mark_last_command_confirmed()
    }

    /// Marks the latest requested command as explicitly unconfirmed.
    pub fn mark_last_command_unconfirmed(&self) {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .mark_last_command_unconfirmed();
    }

    /// Returns the current Rust-owned snapshot.
    #[must_use]
    pub fn snapshot(&self) -> MobileMelkLightingSessionSnapshotDto {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .snapshot()
            .into()
    }

    /// Drains requested platform operations.
    pub fn drain_actions(&self) -> Vec<MobileMelkLightingSessionActionDto> {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .drain_actions()
            .into_iter()
            .map(Into::into)
            .collect()
    }

    /// Drains bounded diagnostic records.
    pub fn drain_records(&self) -> Vec<String> {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .drain_records()
    }

    /// Drains first-pairing candidates.
    pub fn drain_candidates(&self) -> Vec<MobileMelkLightingSessionCandidateDto> {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .drain_candidates()
            .into_iter()
            .map(Into::into)
            .collect()
    }

    /// Drains candidate identities removed by Rust's bounded scan policy.
    pub fn drain_candidate_removals(&self) -> Vec<String> {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .drain_candidate_removals()
    }

    /// Drains raw FFF4 notifications for the app-level observer.
    pub fn drain_notifications(&self) -> Vec<Vec<u8>> {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .drain_notifications()
    }

    /// Drains one pending user write when `CoreBluetooth` reports available capacity.
    pub fn flush_writes(&self, can_send: bool) {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .drain_writes(can_send);
    }
}

impl MobileMelkLightingSessionCore {
    fn command(&self, write: MobileMelkLightingWriteDto) -> bool {
        let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        if !inner.is_ready() {
            return false;
        }
        inner.queue_write(write.into())
    }
}

mirror_enum!(MobileMelkLightingSessionEventDto => application::LightingSessionEvent {
    Resume,
    BluetoothState { powered_on, state_code },
    Discovered { name, platform_identifier, rssi },
    Restored { name, platform_identifier, connected, pending },
    RestoreUnavailable,
    Connected { name, platform_identifier },
    ConnectFailed { reason },
    ConnectTimeout,
    ServicesDiscovered { service_uuids: vec_into, error },
    CharacteristicsDiscovered { name, service_uuid: into, characteristics: vec_into, error },
    NotificationState { characteristic: into, ready, can_send, error },
    Notification { characteristic: into, bytes },
    WriteReady { can_send },
    TimerFired { timer: into, can_send },
    Disconnected { reason, powered_on },
});

mirror_enum_bi!(MobileMelkLightingSessionStateDto, application::LightingSessionState {
    Idle,
    Scanning,
    Connecting,
    Retrying { attempt, delay_milliseconds },
    Discovering,
    Ready,
    Disconnected,
    Failed { reason },
});

mirror_unit_enum_bi!(
    MobileMelkLightingTimerDto,
    application::LightingTimer {
        ConnectionAttempt,
        Discovery,
        Reconnect,
        Initialization,
        WriteDrain
    }
);

mirror_struct_from!(MobileMelkLightingCharacteristicEvidenceDto => application::LightingCharacteristicEvidence {
    uuid: into, write_without_response, notify_or_indicate,
});

impl From<MobileMelkLightingWriteDto> for application_melk::LightingWrite {
    fn from(value: MobileMelkLightingWriteDto) -> Self {
        Self {
            characteristic: value.characteristic.into(),
            payload: value.payload,
            mode: match value.mode {
                MobileMelkLightingWriteModeDto::WithoutResponse => {
                    application_melk::LightingWriteMode::WithoutResponse
                }
            },
            confirmation_characteristic: value.confirmation_characteristic.into(),
            minimum_interval_ms: value.minimum_interval_ms,
        }
    }
}

impl From<application_melk::LightingWrite> for MobileMelkLightingWriteDto {
    fn from(value: application_melk::LightingWrite) -> Self {
        Self {
            characteristic: value.characteristic.into(),
            payload: value.payload,
            mode: MobileMelkLightingWriteModeDto::WithoutResponse,
            confirmation_characteristic: value.confirmation_characteristic.into(),
            minimum_interval_ms: value.minimum_interval_ms,
        }
    }
}

mirror_struct_from!(application::LightingSessionSnapshot => MobileMelkLightingSessionSnapshotDto {
    state: into, platform_identifier, name, command_status, notification_ready,
});

mirror_struct_from!(application::LightingSessionCandidate => MobileMelkLightingSessionCandidateDto {
    platform_identifier, name, rssi,
});

mirror_enum!(application::LightingSessionAction => MobileMelkLightingSessionActionDto {
    RestartTransport,
    Scan,
    StopScan,
    RestorePeripheral { platform_identifier },
    Connect { platform_identifier },
    CancelConnect { platform_identifier },
    DiscoverServices { platform_identifier, service: into },
    DiscoverCharacteristics { platform_identifier, service: into },
    Subscribe { platform_identifier, characteristic: into },
    Write { platform_identifier, write: into },
    ArmTimer { timer: into, delay_milliseconds },
});
