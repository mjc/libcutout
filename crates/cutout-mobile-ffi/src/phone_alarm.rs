use cutout_core::{
    InvalidPwmDutyAlarmThreshold, PhoneAlarmDeliveryRequest, PhoneAlarmEvent,
    PhoneAlarmManagerError, PhoneAlarmPreferences, RideStopReason, RideWarning,
};

use crate::{
    MobileConnectionReadinessDto, MobileConnectionTransportStateDto, MobileVescRideStopReasonDto,
    MobileVescRideWarningDto,
};
use std::sync::{Arc, Mutex, MutexGuard};

/// Rust's target-selection result for one Android phone alarm observation.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobilePhoneAlarmTargetDecisionDto {
    /// Identity selected by Rust using connected, selected, then saved precedence.
    pub device_identity: Option<String>,
    /// Whether the selected identity is a verified live connection.
    pub connected: bool,
    /// Whether native code must deactivate the previously active alarm device.
    pub deactivate: bool,
    /// Generation token for loading this target's preferences, if needed.
    pub load_generation: Option<u64>,
}

#[derive(Debug, Default)]
struct PhoneAlarmTargetState {
    connected_identity: Option<String>,
    selected_identity: Option<String>,
    saved_identity: Option<String>,
    target_identity: Option<String>,
    generation: u64,
    loaded_generation: Option<u64>,
    pending_enable_identity: Option<String>,
}

/// Rust owner for phone alarm device target selection and preference-load receipts.
#[derive(Debug, Default, uniffi::Object)]
pub struct MobilePhoneAlarmTargetOwner {
    state: Mutex<PhoneAlarmTargetState>,
}

#[uniffi::export]
impl MobilePhoneAlarmTargetOwner {
    /// Creates an owner with no selected alarm device.
    #[uniffi::constructor]
    #[must_use]
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Applies connected, selected, and saved identities and returns native effects.
    pub fn observe(
        &self,
        candidate_connected_identity: Option<String>,
        readiness: Option<MobileConnectionReadinessDto>,
        transport: Option<MobileConnectionTransportStateDto>,
        selected_identity: Option<String>,
    ) -> MobilePhoneAlarmTargetDecisionDto {
        let mut state = self.lock();
        state.connected_identity = match (readiness, transport) {
            (
                Some(MobileConnectionReadinessDto::Verified),
                Some(MobileConnectionTransportStateDto::Connected),
            ) => clean_identity(candidate_connected_identity),
            _ => None,
        };
        state.selected_identity = clean_identity(selected_identity);
        resolve_target(&mut state)
    }

    /// Updates the saved target without replacing the latest connection observation.
    pub fn select_saved_device(
        &self,
        saved_identity: Option<String>,
    ) -> MobilePhoneAlarmTargetDecisionDto {
        let mut state = self.lock();
        state.saved_identity = clean_identity(saved_identity);
        resolve_target(&mut state)
    }

    /// Retains the current target for an enable action awaiting native authorization.
    pub fn remember_pending_enable(&self) {
        let mut state = self.lock();
        let state = &mut *state;
        state
            .pending_enable_identity
            .clone_from(&state.target_identity);
    }

    /// Consumes the pending authorization action only if its target is still current.
    pub fn take_pending_enable(&self) -> Option<String> {
        let mut state = self.lock();
        let pending = state.pending_enable_identity.take()?;
        (state.target_identity.as_deref() == Some(pending.as_str())).then_some(pending)
    }

    /// Records a preference-load result only for the currently selected target.
    pub fn complete_preference_load(&self, generation: u64, succeeded: bool) -> bool {
        let mut state = self.lock();
        if state.target_identity.is_none() || state.generation != generation {
            return false;
        }
        if succeeded {
            state.loaded_generation = Some(generation);
        }
        true
    }
}

impl MobilePhoneAlarmTargetOwner {
    fn lock(&self) -> MutexGuard<'_, PhoneAlarmTargetState> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

fn clean_identity(identity: Option<String>) -> Option<String> {
    identity.filter(|value| !value.trim().is_empty())
}

fn resolve_target(state: &mut PhoneAlarmTargetState) -> MobilePhoneAlarmTargetDecisionDto {
    let connected = state.connected_identity.is_some();
    let target = state
        .connected_identity
        .clone()
        .or_else(|| state.selected_identity.clone())
        .or_else(|| state.saved_identity.clone());
    let changed = state.target_identity != target;
    let deactivate = changed && state.target_identity.is_some();
    if changed {
        state.target_identity.clone_from(&target);
        state.generation = state.generation.wrapping_add(1);
        state.loaded_generation = None;
        state.pending_enable_identity = None;
    }
    let load_generation = target.and_then(|_| {
        (state.loaded_generation != Some(state.generation)).then_some(state.generation)
    });
    MobilePhoneAlarmTargetDecisionDto {
        device_identity: state.target_identity.clone(),
        connected,
        deactivate,
        load_generation,
    }
}

/// Per-device Rust-owned phone alarm preferences.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobilePhoneAlarmPreferencesDto {
    /// Platform-scoped identity these preferences belong to.
    pub device_identity: String,
    /// Whether phone-generated ride alarms are enabled.
    pub enabled: bool,
    /// Consumed PWM duty threshold, from 1 through 100 percent.
    pub pwm_duty_percent: u8,
    /// Complementary unused PWM headroom, from 0 through 99 percent.
    pub pwm_headroom_percent: u8,
}

/// Native delivery capabilities supplied to the Rust session owner.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, uniffi::Record)]
pub struct MobilePhoneAlarmDeliveryCapabilityDto {
    /// Whether native notification settings currently permit scheduling.
    pub can_schedule: bool,
    /// Whether scheduled alarms should request a sound.
    pub plays_sound: bool,
}

/// Normalized alarm payload returned for native delivery.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobilePhoneAlarmEventDto {
    /// PWM duty reached the configured threshold.
    PwmDuty {
        /// Consumed duty in percent.
        duty_percent: u8,
        /// Complementary unused headroom in percent.
        headroom_percent: u8,
    },
    /// A typed VESC controller warning is active.
    ControllerWarning {
        /// Active warning.
        warning: MobileVescRideWarningDto,
    },
    /// A typed VESC stop reason is active.
    ControllerStop {
        /// Active stop reason.
        reason: MobileVescRideStopReasonDto,
    },
}

/// One Rust-reserved native delivery request.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobilePhoneAlarmDeliveryRequestDto {
    /// Monotonic Rust-owned request identity used for completion and cancellation.
    pub id: u64,
    /// Normalized event to deliver.
    pub event: MobilePhoneAlarmEventDto,
    /// Whether current native capability permits sound for this delivery.
    pub plays_sound: bool,
}

/// Native effects from one Rust-owned phone alarm transition.
#[derive(Clone, Debug, Default, Eq, PartialEq, uniffi::Record)]
pub struct MobilePhoneAlarmActionsDto {
    /// Deliveries native code should schedule.
    pub schedule: Vec<MobilePhoneAlarmDeliveryRequestDto>,
    /// Previously scheduled request identities native code should cancel.
    pub cancel_request_ids: Vec<u64>,
}

/// Stable errors from phone alarm settings owned by the session state.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error, uniffi::Error)]
pub enum MobilePhoneAlarmError {
    /// No device is selected.
    #[error("no active device")]
    NoActiveDevice,
    /// The selected platform identity is invalid.
    #[error("invalid device identity")]
    InvalidDeviceIdentity,
    /// Consumed duty must be from 1 through 100 percent.
    #[error("invalid PWM duty threshold")]
    InvalidPwmDutyThreshold,
    /// Remaining headroom must be from 0 through 99 percent.
    #[error("invalid PWM headroom threshold")]
    InvalidPwmHeadroomThreshold,
    /// The bounded in-memory preference store is full.
    #[error("too many phone alarm preference devices")]
    TooManyDevices,
    /// The active device changed before a settings write completed.
    #[error("active phone alarm device changed")]
    DeviceIdentityChanged,
    /// Durable preference storage failed.
    #[error("phone alarm preference storage failed")]
    StorageFailure,
}

impl MobilePhoneAlarmPreferencesDto {
    pub(crate) fn from_core(device_identity: String, preferences: PhoneAlarmPreferences) -> Self {
        Self {
            device_identity,
            enabled: preferences.enabled(),
            pwm_duty_percent: preferences.duty_percent(),
            pwm_headroom_percent: preferences.headroom_percent(),
        }
    }
}

impl From<PhoneAlarmManagerError> for MobilePhoneAlarmError {
    fn from(error: PhoneAlarmManagerError) -> Self {
        match error {
            PhoneAlarmManagerError::NoActiveDevice => Self::NoActiveDevice,
            PhoneAlarmManagerError::InvalidDeviceIdentity => Self::InvalidDeviceIdentity,
            PhoneAlarmManagerError::InvalidPwmDutyThreshold(_) => Self::InvalidPwmDutyThreshold,
            PhoneAlarmManagerError::InvalidPwmHeadroomThreshold(_) => {
                Self::InvalidPwmHeadroomThreshold
            }
            PhoneAlarmManagerError::TooManyDevices => Self::TooManyDevices,
            PhoneAlarmManagerError::DeviceIdentityChanged => Self::DeviceIdentityChanged,
        }
    }
}

impl From<InvalidPwmDutyAlarmThreshold> for MobilePhoneAlarmError {
    fn from(_: InvalidPwmDutyAlarmThreshold) -> Self {
        Self::InvalidPwmDutyThreshold
    }
}

impl MobilePhoneAlarmActionsDto {
    pub(crate) fn cancellations(cancel_request_ids: Vec<u64>) -> Self {
        Self {
            schedule: Vec::new(),
            cancel_request_ids,
        }
    }
}

impl MobilePhoneAlarmDeliveryRequestDto {
    pub(crate) fn from_core(request: PhoneAlarmDeliveryRequest, plays_sound: bool) -> Self {
        Self {
            id: request.id(),
            event: request.event().into(),
            plays_sound,
        }
    }
}

impl From<PhoneAlarmEvent> for MobilePhoneAlarmEventDto {
    fn from(event: PhoneAlarmEvent) -> Self {
        match event {
            PhoneAlarmEvent::PwmDuty {
                duty_percent,
                headroom_percent,
            } => Self::PwmDuty {
                duty_percent,
                headroom_percent,
            },
            PhoneAlarmEvent::ControllerWarning(warning) => Self::ControllerWarning {
                warning: warning.into(),
            },
            PhoneAlarmEvent::ControllerStop(reason) => Self::ControllerStop {
                reason: reason.into(),
            },
        }
    }
}

impl From<MobileVescRideWarningDto> for RideWarning {
    fn from(warning: MobileVescRideWarningDto) -> Self {
        match warning {
            MobileVescRideWarningDto::None => Self::None,
            MobileVescRideWarningDto::LowVoltage => Self::LowVoltage,
            MobileVescRideWarningDto::HighVoltage => Self::HighVoltage,
            MobileVescRideWarningDto::MosfetTemperature => Self::MosfetTemperature,
            MobileVescRideWarningDto::MotorTemperature => Self::MotorTemperature,
            MobileVescRideWarningDto::Current => Self::Current,
            MobileVescRideWarningDto::DutyPushback => Self::DutyPushback,
            MobileVescRideWarningDto::SpeedPushback => Self::SpeedPushback,
            MobileVescRideWarningDto::TemperaturePushback => Self::TemperaturePushback,
            MobileVescRideWarningDto::Wheelslip => Self::Wheelslip,
            MobileVescRideWarningDto::Sensors => Self::Sensors,
            MobileVescRideWarningDto::LowBattery => Self::LowBattery,
            MobileVescRideWarningDto::Error => Self::Error,
            MobileVescRideWarningDto::BmsConnection => Self::BmsConnection,
            MobileVescRideWarningDto::Unknown => Self::Unknown,
        }
    }
}

impl From<RideWarning> for MobileVescRideWarningDto {
    fn from(warning: RideWarning) -> Self {
        match warning {
            RideWarning::None => Self::None,
            RideWarning::LowVoltage => Self::LowVoltage,
            RideWarning::HighVoltage => Self::HighVoltage,
            RideWarning::MosfetTemperature => Self::MosfetTemperature,
            RideWarning::MotorTemperature => Self::MotorTemperature,
            RideWarning::Current => Self::Current,
            RideWarning::DutyPushback => Self::DutyPushback,
            RideWarning::SpeedPushback => Self::SpeedPushback,
            RideWarning::TemperaturePushback => Self::TemperaturePushback,
            RideWarning::Wheelslip => Self::Wheelslip,
            RideWarning::Sensors => Self::Sensors,
            RideWarning::LowBattery => Self::LowBattery,
            RideWarning::Error => Self::Error,
            RideWarning::BmsConnection => Self::BmsConnection,
            RideWarning::Unknown => Self::Unknown,
        }
    }
}

impl From<MobileVescRideStopReasonDto> for RideStopReason {
    fn from(reason: MobileVescRideStopReasonDto) -> Self {
        match reason {
            MobileVescRideStopReasonDto::None => Self::None,
            MobileVescRideStopReasonDto::Pitch => Self::Pitch,
            MobileVescRideStopReasonDto::Roll => Self::Roll,
            MobileVescRideStopReasonDto::SwitchHalf => Self::SwitchHalf,
            MobileVescRideStopReasonDto::SwitchFull => Self::SwitchFull,
            MobileVescRideStopReasonDto::Reverse => Self::Reverse,
            MobileVescRideStopReasonDto::QuickStop => Self::QuickStop,
        }
    }
}

impl From<RideStopReason> for MobileVescRideStopReasonDto {
    fn from(reason: RideStopReason) -> Self {
        match reason {
            RideStopReason::None => Self::None,
            RideStopReason::Pitch => Self::Pitch,
            RideStopReason::Roll => Self::Roll,
            RideStopReason::SwitchHalf => Self::SwitchHalf,
            RideStopReason::SwitchFull => Self::SwitchFull,
            RideStopReason::Reverse => Self::Reverse,
            RideStopReason::QuickStop => Self::QuickStop,
        }
    }
}

#[cfg(test)]
mod target_tests {
    use super::*;

    fn id(value: &str) -> String {
        value.to_owned()
    }

    #[test]
    fn connected_identity_precedes_selected_and_saved() {
        let owner = MobilePhoneAlarmTargetOwner::default();
        let selected = owner.select_saved_device(Some(id("saved")));
        assert_eq!(selected.device_identity.as_deref(), Some("saved"));
        assert_eq!(selected.load_generation, Some(1));
        let decision = owner.observe(
            Some(id("connected")),
            Some(MobileConnectionReadinessDto::Verified),
            Some(MobileConnectionTransportStateDto::Connected),
            Some(id("selected")),
        );
        assert_eq!(decision.device_identity.as_deref(), Some("connected"));
        assert!(decision.deactivate);
        assert_eq!(decision.load_generation, Some(2));
    }

    #[test]
    fn selected_identity_precedes_saved_when_disconnected() {
        let owner = MobilePhoneAlarmTargetOwner::default();
        owner.select_saved_device(Some(id("saved")));
        let decision = owner.observe(None, None, None, Some(id("selected")));
        assert_eq!(decision.device_identity.as_deref(), Some("selected"));
        assert!(!decision.connected);
    }

    #[test]
    fn unverified_candidate_does_not_override_selected_identity() {
        let owner = MobilePhoneAlarmTargetOwner::default();
        owner.select_saved_device(Some(id("saved")));
        let decision = owner.observe(
            Some(id("candidate")),
            Some(MobileConnectionReadinessDto::Pending),
            Some(MobileConnectionTransportStateDto::Connected),
            Some(id("selected")),
        );
        assert_eq!(decision.device_identity.as_deref(), Some("selected"));
        assert!(!decision.connected);
    }

    #[test]
    fn saved_target_updates_preserve_latest_connection_and_selection() {
        let owner = MobilePhoneAlarmTargetOwner::default();
        owner.observe(None, None, None, None);
        let saved = owner.select_saved_device(Some(id("saved-a")));
        assert_eq!(saved.device_identity.as_deref(), Some("saved-a"));
        let switched = owner.select_saved_device(Some(id("saved-b")));
        assert_eq!(switched.device_identity.as_deref(), Some("saved-b"));
        assert!(switched.deactivate);
        let selected = owner.observe(None, None, None, Some(id("selected")));
        let ignored_saved_change = owner.select_saved_device(Some(id("saved-c")));
        assert_eq!(
            ignored_saved_change.device_identity.as_deref(),
            Some("selected")
        );
        assert!(!ignored_saved_change.deactivate);
        assert_eq!(selected.device_identity.as_deref(), Some("selected"));
    }

    #[test]
    fn preference_load_receipt_is_bound_to_the_current_generation() {
        let owner = MobilePhoneAlarmTargetOwner::default();
        let first = owner.select_saved_device(Some(id("wheel-a")));
        let first_generation = first.load_generation.unwrap();
        let switched = owner.observe(None, None, None, Some(id("wheel-b")));
        let second_generation = switched.load_generation.unwrap();
        assert_ne!(first_generation, second_generation);
        assert!(!owner.complete_preference_load(first_generation, true));
        assert!(owner.complete_preference_load(second_generation, true));
        assert_eq!(
            owner
                .observe(None, None, None, Some(id("wheel-b")))
                .load_generation,
            None
        );
    }

    #[test]
    fn failed_load_can_retry_but_stale_completion_cannot_mark_new_target_loaded() {
        let owner = MobilePhoneAlarmTargetOwner::default();
        let first_generation = owner
            .select_saved_device(Some(id("wheel-a")))
            .load_generation
            .unwrap();
        assert!(owner.complete_preference_load(first_generation, false));
        assert_eq!(
            owner
                .select_saved_device(Some(id("wheel-a")))
                .load_generation,
            Some(first_generation)
        );
        let second_generation = owner
            .select_saved_device(Some(id("wheel-b")))
            .load_generation
            .unwrap();
        assert!(!owner.complete_preference_load(first_generation, true));
        assert!(owner.complete_preference_load(second_generation, true));
    }

    #[test]
    fn pending_enable_is_cleared_on_target_switch_and_consumed_once() {
        let owner = MobilePhoneAlarmTargetOwner::default();
        owner.select_saved_device(Some(id("wheel-a")));
        owner.remember_pending_enable();
        assert_eq!(owner.take_pending_enable().as_deref(), Some("wheel-a"));
        assert_eq!(owner.take_pending_enable(), None);

        owner.remember_pending_enable();
        owner.observe(None, None, None, Some(id("wheel-b")));
        assert_eq!(owner.take_pending_enable(), None);
    }

    #[test]
    fn empty_identities_are_ignored_and_clearing_target_deactivates() {
        let owner = MobilePhoneAlarmTargetOwner::default();
        let first = owner.observe(Some("  ".to_owned()), None, None, Some("\n".to_owned()));
        assert_eq!(first.device_identity, None);
        owner.select_saved_device(Some(id("wheel")));
        let cleared = owner.select_saved_device(None);
        assert_eq!(cleared.device_identity, None);
        assert!(cleared.deactivate);
        assert_eq!(cleared.load_generation, None);
    }
}
