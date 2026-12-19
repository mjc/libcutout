//! Typed phone control facade; the shared Rust session owns admission and effects.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::Builder;
use std::time::{Duration, Instant};

use crate::{CutoutSessionStateHandle, MobileConnectionAttemptTokenDto, MobileRideDatabaseError};
use cutout_core as core;
use libcutout_persistence as persistence;

#[cfg(test)]
mod tests;

/// Persisted input layout, independent of controller qualification.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobilePhoneControlModeDto {
    /// No phone control surfaces.
    Disabled,
    /// Bottom Brake and Throttle regions.
    Buttons,
    /// Left/right Ride halves above navigation.
    Area,
}

impl From<MobilePhoneControlModeDto> for core::PhoneControlMode {
    fn from(value: MobilePhoneControlModeDto) -> Self {
        match value {
            MobilePhoneControlModeDto::Disabled => Self::Disabled,
            MobilePhoneControlModeDto::Buttons => Self::Buttons,
            MobilePhoneControlModeDto::Area => Self::Area,
        }
    }
}
impl From<core::PhoneControlMode> for MobilePhoneControlModeDto {
    fn from(value: core::PhoneControlMode) -> Self {
        match value {
            core::PhoneControlMode::Disabled => Self::Disabled,
            core::PhoneControlMode::Buttons => Self::Buttons,
            core::PhoneControlMode::Area => Self::Area,
        }
    }
}

/// Semantic region intent, never a motor command or a current sign.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobilePhoneDriveActionDto {
    /// Brake region.
    Brake,
    /// Throttle region.
    Throttle,
}
impl From<MobilePhoneDriveActionDto> for core::PhoneDriveAction {
    fn from(value: MobilePhoneDriveActionDto) -> Self {
        match value {
            MobilePhoneDriveActionDto::Brake => Self::Brake,
            MobilePhoneDriveActionDto::Throttle => Self::Throttle,
        }
    }
}
impl From<core::PhoneDriveAction> for MobilePhoneDriveActionDto {
    fn from(value: core::PhoneDriveAction) -> Self {
        match value {
            core::PhoneDriveAction::Brake => Self::Brake,
            core::PhoneDriveAction::Throttle => Self::Throttle,
        }
    }
}

/// Input cancellation reason, independent of any controller response.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobilePhoneDriveCancelReasonDto {
    /// Same-connection vehicle or drivetrain configuration changed.
    ConfigurationChanged,
    /// Explicit activation/deactivation changed the input identity.
    ActivationChanged,
    /// Held-contact heartbeat expired.
    InputExpired,
    /// Native submission failed or its outcome is unknown.
    TransportUnavailable,
    /// The controller reported a fault.
    ControllerFault,
    /// Native touch delivery was cancelled by the platform.
    TouchCancelled,
    /// Native contact identity was malformed.
    InvalidContact,
    /// Layout preference changed.
    ModeChanged,
    /// Input-region geometry changed.
    LayoutChanged,
    /// Navigation, sheet presentation or disappearance.
    Navigation,
    /// Foreground focus was lost.
    SceneInactive,
    /// Connection or identity changed.
    ConnectionChanged,
    /// Contact left its starting region.
    RegionLeft,
    /// Multiple contacts were observed.
    MultipleContacts,
    /// Contact changed without complete release.
    ContactReplaced,
    /// No further input generation can be allocated.
    GenerationExhausted,
}
impl From<MobilePhoneDriveCancelReasonDto> for core::PhoneDriveCancelReason {
    fn from(value: MobilePhoneDriveCancelReasonDto) -> Self {
        match value {
            MobilePhoneDriveCancelReasonDto::ConfigurationChanged => Self::ConfigurationChanged,
            MobilePhoneDriveCancelReasonDto::ActivationChanged => Self::ActivationChanged,
            MobilePhoneDriveCancelReasonDto::InputExpired => Self::InputExpired,
            MobilePhoneDriveCancelReasonDto::TransportUnavailable => Self::TransportUnavailable,
            MobilePhoneDriveCancelReasonDto::ControllerFault => Self::ControllerFault,
            MobilePhoneDriveCancelReasonDto::TouchCancelled => Self::TouchCancelled,
            MobilePhoneDriveCancelReasonDto::InvalidContact => Self::InvalidContact,
            MobilePhoneDriveCancelReasonDto::ModeChanged => Self::ModeChanged,
            MobilePhoneDriveCancelReasonDto::LayoutChanged => Self::LayoutChanged,
            MobilePhoneDriveCancelReasonDto::Navigation => Self::Navigation,
            MobilePhoneDriveCancelReasonDto::SceneInactive => Self::SceneInactive,
            MobilePhoneDriveCancelReasonDto::ConnectionChanged => Self::ConnectionChanged,
            MobilePhoneDriveCancelReasonDto::RegionLeft => Self::RegionLeft,
            MobilePhoneDriveCancelReasonDto::MultipleContacts => Self::MultipleContacts,
            MobilePhoneDriveCancelReasonDto::ContactReplaced => Self::ContactReplaced,
            MobilePhoneDriveCancelReasonDto::GenerationExhausted => Self::GenerationExhausted,
        }
    }
}
impl From<core::PhoneDriveCancelReason> for MobilePhoneDriveCancelReasonDto {
    fn from(value: core::PhoneDriveCancelReason) -> Self {
        match value {
            core::PhoneDriveCancelReason::ConfigurationChanged => Self::ConfigurationChanged,
            core::PhoneDriveCancelReason::ActivationChanged => Self::ActivationChanged,
            core::PhoneDriveCancelReason::InputExpired => Self::InputExpired,
            core::PhoneDriveCancelReason::TransportUnavailable => Self::TransportUnavailable,
            core::PhoneDriveCancelReason::ControllerFault => Self::ControllerFault,
            core::PhoneDriveCancelReason::TouchCancelled => Self::TouchCancelled,
            core::PhoneDriveCancelReason::InvalidContact => Self::InvalidContact,
            core::PhoneDriveCancelReason::ModeChanged => Self::ModeChanged,
            core::PhoneDriveCancelReason::LayoutChanged => Self::LayoutChanged,
            core::PhoneDriveCancelReason::Navigation => Self::Navigation,
            core::PhoneDriveCancelReason::SceneInactive => Self::SceneInactive,
            core::PhoneDriveCancelReason::ConnectionChanged => Self::ConnectionChanged,
            core::PhoneDriveCancelReason::RegionLeft => Self::RegionLeft,
            core::PhoneDriveCancelReason::MultipleContacts => Self::MultipleContacts,
            core::PhoneDriveCancelReason::ContactReplaced => Self::ContactReplaced,
            core::PhoneDriveCancelReason::GenerationExhausted => Self::GenerationExhausted,
        }
    }
}

/// Complete native contact observation in the caller's retained input generation.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobilePhoneDriveContactsDto {
    /// No contacts remain.
    Released,
    /// One native contact and its hit-tested region.
    Single {
        /// Nonzero native contact identity.
        contact_id: u64,
        /// Hit-tested region; absent outside both regions.
        region: Option<MobilePhoneDriveActionDto>,
    },
    /// At least two contacts remain.
    Multiple,
}
impl From<MobilePhoneDriveContactsDto> for core::PhoneDriveContacts {
    fn from(value: MobilePhoneDriveContactsDto) -> Self {
        match value {
            MobilePhoneDriveContactsDto::Released => Self::Released,
            MobilePhoneDriveContactsDto::Multiple => Self::Multiple,
            MobilePhoneDriveContactsDto::Single { contact_id, region } => {
                match core::PhoneDriveContactId::new(contact_id) {
                    Some(contact) => Self::Single {
                        contact,
                        region: region.map(Into::into),
                    },
                    None => Self::Invalid,
                }
            }
        }
    }
}

/// Semantic feedback, never an armed state, write receipt, or motor outcome.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobilePhoneDriveInputPhaseDto {
    /// No held contact.
    Idle,
    /// Contact remains inside its original region.
    Pressed {
        /// Region originally held by this contact.
        action: MobilePhoneDriveActionDto,
    },
    /// All contacts must lift before another gesture.
    Cancelled {
        /// Why this contact generation cannot continue.
        reason: MobilePhoneDriveCancelReasonDto,
    },
}

/// Missing prerequisites for live phone control.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobilePhoneDriveUnavailableReasonDto {
    /// No verified live connection.
    Disconnected,
    /// Current physical vehicle/route is not an e-skate candidate.
    VehicleUnsupported,
}

/// Availability never implies activation from a saved preference.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobilePhoneDriveAvailabilityDto {
    /// Connection or vehicle does not support this control path.
    Unavailable {
        /// Why this path is unavailable.
        reason: MobilePhoneDriveUnavailableReasonDto,
    },
    /// Rider may explicitly activate the standard VESC path.
    Ready,
    /// Current connection was explicitly activated.
    Active {
        /// Ephemeral activation identity.
        activation_id: u64,
    },
}

/// Saved rider-selected current requests, independent of activation.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobilePhoneDriveLimitsDto {
    /// Positive throttle-current budget.
    pub throttle_milliamps: u32,
    /// Positive braking-current magnitude.
    pub brake_milliamps: u32,
}
impl From<core::PhoneDriveLimits> for MobilePhoneDriveLimitsDto {
    fn from(value: core::PhoneDriveLimits) -> Self {
        Self {
            throttle_milliamps: value.throttle_milliamps(),
            brake_milliamps: value.brake_milliamps(),
        }
    }
}

/// Admission kind for the existing Bluetooth writer.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobilePhoneDriveWriteKindDto {
    /// Fresh held-current request.
    Setpoint,
    /// Bounded zero motor-current request.
    Release,
}

/// Exact live-control intent revalidated immediately before native submission.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobilePhoneDriveWriteDto {
    /// Ephemeral activation identity.
    pub activation_id: u64,
    /// Supersession sequence.
    pub sequence: u64,
    /// Original contact generation.
    pub generation: u64,
    /// Exclusive monotonic submission deadline.
    pub submit_before_ms: u64,
    /// Setpoint or release intent.
    pub kind: MobilePhoneDriveWriteKindDto,
}
impl From<core::PhoneDriveWrite> for MobilePhoneDriveWriteDto {
    fn from(value: core::PhoneDriveWrite) -> Self {
        Self {
            activation_id: value.activation_id.get(),
            sequence: value.sequence,
            generation: value.generation,
            submit_before_ms: value.submit_before_ms,
            kind: match value.kind {
                core::PhoneDriveWriteKind::Setpoint => MobilePhoneDriveWriteKindDto::Setpoint,
                core::PhoneDriveWriteKind::Release => MobilePhoneDriveWriteKindDto::Release,
            },
        }
    }
}
impl MobilePhoneDriveWriteDto {
    fn checked(self) -> Option<core::PhoneDriveWrite> {
        Some(core::PhoneDriveWrite {
            activation_id: core::PhoneDriveActivationId::new(self.activation_id)?,
            sequence: self.sequence,
            generation: self.generation,
            submit_before_ms: self.submit_before_ms,
            kind: match self.kind {
                MobilePhoneDriveWriteKindDto::Setpoint => core::PhoneDriveWriteKind::Setpoint,
                MobilePhoneDriveWriteKindDto::Release => core::PhoneDriveWriteKind::Release,
            },
        })
    }
}

/// Native evidence for a drive write; never proof of motor application.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobilePhoneDriveTransportStatusDto {
    /// Native queue retained the write without submitting it.
    Queued,
    /// Submitted to the host peripheral API.
    Submitted,
    /// Rejected before submission.
    Rejected,
    /// Cancelled before submission.
    Cancelled,
    /// Submission outcome cannot be established.
    SubmissionUnknown,
}
impl From<MobilePhoneDriveTransportStatusDto> for core::ApplicationQueryTransportStatus {
    fn from(value: MobilePhoneDriveTransportStatusDto) -> Self {
        match value {
            MobilePhoneDriveTransportStatusDto::Queued => Self::Queued,
            MobilePhoneDriveTransportStatusDto::Submitted => Self::Submitted,
            MobilePhoneDriveTransportStatusDto::Rejected => Self::Rejected,
            MobilePhoneDriveTransportStatusDto::Cancelled => Self::Cancelled,
            MobilePhoneDriveTransportStatusDto::SubmissionUnknown => Self::SubmissionUnknown,
        }
    }
}

/// One canonical input and eligibility projection from the existing Rust owner.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobilePhoneDriveSnapshotDto {
    /// Stable platform identifier only when settings were loaded for the current attempt.
    pub device_identity: Option<String>,
    /// Saved layout only.
    pub mode: MobilePhoneControlModeDto,
    /// Ephemeral input identity; never persisted.
    pub generation: Option<u64>,
    /// Contact feedback only.
    pub phase: MobilePhoneDriveInputPhaseDto,
    /// Supported path and explicit per-attempt activation.
    pub availability: MobilePhoneDriveAvailabilityDto,
    /// Saved current budgets; never an arming state.
    pub limits: MobilePhoneDriveLimitsDto,
}

fn snapshot(
    owner: &cutout_application::session::ApplicationDeviceSession,
) -> MobilePhoneDriveSnapshotDto {
    let input = owner.phone_drive_input_snapshot();
    let current_token = owner.snapshot().connection.token;
    MobilePhoneDriveSnapshotDto {
        device_identity: current_token
            .as_ref()
            .filter(|token| owner.phone_drive_preferences_are_current(token))
            .map(|token| token.platform_identifier().to_owned()),
        mode: input.mode.into(),
        generation: input.generation,
        phase: match input.phase {
            core::PhoneDriveInputPhase::Idle => MobilePhoneDriveInputPhaseDto::Idle,
            core::PhoneDriveInputPhase::Pressed(action) => MobilePhoneDriveInputPhaseDto::Pressed {
                action: action.into(),
            },
            core::PhoneDriveInputPhase::Cancelled(reason) => {
                MobilePhoneDriveInputPhaseDto::Cancelled {
                    reason: reason.into(),
                }
            }
        },
        availability: match owner.phone_drive_availability() {
            core::PhoneDriveAvailability::Unavailable(reason) => {
                MobilePhoneDriveAvailabilityDto::Unavailable {
                    reason: match reason {
                        core::PhoneDriveUnavailableReason::Disconnected => {
                            MobilePhoneDriveUnavailableReasonDto::Disconnected
                        }
                        core::PhoneDriveUnavailableReason::VehicleUnsupported => {
                            MobilePhoneDriveUnavailableReasonDto::VehicleUnsupported
                        }
                    },
                }
            }
            core::PhoneDriveAvailability::Ready => MobilePhoneDriveAvailabilityDto::Ready,
            core::PhoneDriveAvailability::Active(id) => MobilePhoneDriveAvailabilityDto::Active {
                activation_id: id.get(),
            },
        },
        limits: owner.session_state().phone_drive_limits.into(),
    }
}

/// Durable preference failure; no native fallback value is substituted.
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum MobilePhoneControlError {
    /// Current fields failed checked Rust parsing or range validation.
    #[error("enter a current from 0.001 to 500 A for each control")]
    InvalidLimits,
    /// The caller's exact connection attempt is no longer current.
    #[error("phone settings belong to a replaced device connection")]
    DeviceChanged,
    /// Input was cancelled while a preference write was in progress.
    #[error("phone input changed while saving settings")]
    InputGenerationChanged,
    /// The active device is not an eligible VESC e-skate ride.
    #[error("phone settings require an eligible e-skate ride")]
    VehicleUnsupported,
    /// Saving is permitted only from this attempt's Ride settings sheet.
    #[error("phone settings sheet is not open for this device")]
    SettingsNotPresented,
    /// Activation refused on the current connection.
    #[error("phone activation refused: {reason:?}")]
    Activation {
        /// Typed refusal from the existing session owner.
        reason: MobilePhoneDriveActivationRefusalDto,
    },
    /// Session was created without the existing database service.
    #[error("phone input preferences require the ride database")]
    PersistenceUnavailable,
    /// Existing database service rejected the operation.
    #[error("phone input preference storage failed: {error}")]
    Persistence { error: MobileRideDatabaseError },
}

/// Explicit activation refusal, independent of storage errors.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobilePhoneDriveActivationRefusalDto {
    /// The current VESC telemetry reports a controller fault.
    ControllerFault,
    /// No current verified connection.
    ConnectionUnavailable,
    /// Wrong vehicle/protocol/application route.
    VehicleUnsupported,
    /// Saved mode is disabled.
    ModeDisabled,
    /// A contact is already held.
    InputHeld,
    /// A conflicting operation is active.
    Busy,
    /// The saved device preferences were not loaded for this exact attempt.
    SettingsNotLoaded,
    /// Clock moved backwards.
    ClockRegression,
    /// The requested activation belongs to a retired input generation.
    InputGenerationChanged,
    /// Activation identity exhausted.
    IdentifierExhausted,
}
impl From<cutout_protocols::PhoneDriveActivationError> for MobilePhoneDriveActivationRefusalDto {
    fn from(value: cutout_protocols::PhoneDriveActivationError) -> Self {
        use cutout_protocols::PhoneDriveActivationError as E;
        match value {
            E::ControllerFault => Self::ControllerFault,
            E::ConnectionUnavailable => Self::ConnectionUnavailable,
            E::VehicleUnsupported => Self::VehicleUnsupported,
            E::ModeDisabled => Self::ModeDisabled,
            E::InputHeld => Self::InputHeld,
            E::Busy => Self::Busy,
            E::SettingsNotLoaded => Self::SettingsNotLoaded,
            E::ClockRegression => Self::ClockRegression,
            E::InputGenerationChanged => Self::InputGenerationChanged,
            E::IdentifierExhausted => Self::IdentifierExhausted,
        }
    }
}

fn validate_phone_drive_target(
    owner: &cutout_application::session::ApplicationDeviceSession,
    token: &MobileConnectionAttemptTokenDto,
    attempt: &core::ConnectionAttemptToken,
) -> Result<(), MobilePhoneControlError> {
    if owner.snapshot().connection.token.as_ref() != Some(attempt) {
        return Err(MobilePhoneControlError::DeviceChanged);
    }
    if !owner.phone_drive_target_is_current(attempt) {
        return Err(MobilePhoneControlError::VehicleUnsupported);
    }
    if attempt.platform_identifier() != token.platform_identifier {
        return Err(MobilePhoneControlError::DeviceChanged);
    }
    Ok(())
}

fn load_phone_drive_preferences_with(
    handle: &CutoutSessionStateHandle,
    token: &MobileConnectionAttemptTokenDto,
    load: impl FnOnce(&str) -> Result<persistence::PhoneDriveSettingsRecord, MobilePhoneControlError>,
) -> Result<MobilePhoneDriveSnapshotDto, MobilePhoneControlError> {
    let _ordering = handle
        .configuration_updates
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let attempt: core::ConnectionAttemptToken = token.clone().into();
    {
        let owner = handle.lock_inner();
        validate_phone_drive_target(&owner, token, &attempt)?;
    }
    let preferences = load(&token.platform_identifier)?;
    let mut owner = handle.lock_inner();
    validate_phone_drive_target(&owner, token, &attempt)?;
    if !owner.apply_phone_drive_preferences(&attempt, preferences.mode(), preferences.limits()) {
        return Err(MobilePhoneControlError::DeviceChanged);
    }
    Ok(snapshot(&owner))
}

fn save_phone_drive_preferences_with(
    handle: &CutoutSessionStateHandle,
    token: &MobileConnectionAttemptTokenDto,
    mode: MobilePhoneControlModeDto,
    throttle_amps_text: &str,
    brake_amps_text: &str,
    save: impl FnOnce(
        &str,
        persistence::PhoneDriveSettingsRecord,
    ) -> Result<(), MobilePhoneControlError>,
) -> Result<MobilePhoneDriveSnapshotDto, MobilePhoneControlError> {
    let _ordering = handle
        .configuration_updates
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let attempt: core::ConnectionAttemptToken = token.clone().into();
    let expected_input_generation = {
        let mut owner = handle.lock_inner();
        validate_phone_drive_target(&owner, token, &attempt)?;
        if !owner.phone_drive_settings_are_presented(&attempt) {
            return Err(MobilePhoneControlError::SettingsNotPresented);
        }
        if !owner.phone_drive_preferences_are_current(&attempt) {
            return Err(MobilePhoneControlError::DeviceChanged);
        }
        owner.cancel_phone_drive(core::PhoneDriveCancelReason::ActivationChanged);
        owner
            .phone_drive_input_snapshot()
            .generation
            .ok_or(MobilePhoneControlError::DeviceChanged)?
    };
    let limits = core::PhoneDriveLimits::from_amp_text(throttle_amps_text, brake_amps_text)
        .map_err(|_| MobilePhoneControlError::InvalidLimits)?;
    let mode = mode.into();
    save(
        &token.platform_identifier,
        persistence::PhoneDriveSettingsRecord::new(mode, limits),
    )?;
    let mut owner = handle.lock_inner();
    validate_phone_drive_target(&owner, token, &attempt)?;
    if !owner.phone_drive_settings_are_presented(&attempt) {
        return Err(MobilePhoneControlError::SettingsNotPresented);
    }
    if owner.phone_drive_input_snapshot().generation != Some(expected_input_generation) {
        return Err(MobilePhoneControlError::InputGenerationChanged);
    }
    if !owner.apply_phone_drive_preferences(&attempt, mode, limits) {
        return Err(MobilePhoneControlError::DeviceChanged);
    }
    Ok(snapshot(&owner))
}

/// Newest facts retained while the ride database is behind one drive call.
///
/// A press records at most an intent, an admission, and a receipt.
const PHONE_DRIVE_EVIDENCE_OUTBOX_LIMIT: usize = 32;

fn current_phone_drive_identity(
    owner: &cutout_application::session::ApplicationDeviceSession,
) -> Option<String> {
    owner
        .snapshot()
        .connection
        .token
        .as_ref()
        .filter(|token| owner.phone_drive_preferences_are_current(token))
        .map(|token| token.platform_identifier().to_owned())
}

struct PhoneDriveEvidenceHandoff {
    database: persistence::RideDatabase,
    device_identity: String,
    evidence: Vec<core::PhoneDriveEvidence>,
}

/// Takes facts under the session lock and pairs them with the device that owns them now.
///
/// A session without a ride database keeps its facts. Facts with no current device are discarded
/// so a later connection cannot store them under a different device.
fn phone_drive_evidence_handoff(
    handle: &CutoutSessionStateHandle,
    owner: &mut cutout_application::session::ApplicationDeviceSession,
) -> Option<PhoneDriveEvidenceHandoff> {
    let database = handle.diagnostic_database.clone()?;
    let Some(device_identity) = current_phone_drive_identity(owner) else {
        let _unused = owner.take_phone_drive_evidence();
        return None;
    };
    let evidence = owner.take_phone_drive_evidence();
    if evidence.is_empty() {
        return None;
    }
    Some(PhoneDriveEvidenceHandoff {
        database,
        device_identity,
        evidence,
    })
}

fn with_phone_drive_evidence_handoff<T>(
    handle: &CutoutSessionStateHandle,
    call: impl FnOnce(&mut cutout_application::session::ApplicationDeviceSession) -> T,
) -> T {
    let (value, handoff) = {
        let mut owner = handle.lock_inner();
        let value = call(&mut owner);
        let handoff = phone_drive_evidence_handoff(handle, &mut owner);
        (value, handoff)
    };
    if let Some(handoff) = handoff {
        handle.phone_drive_evidence.store(
            handoff.database,
            &handoff.device_identity,
            handoff.evidence,
        );
    } else if let Some(database) = handle.diagnostic_database.clone() {
        handle.phone_drive_evidence.kick_pending(database);
    }
    value
}

#[derive(Clone, Debug)]
struct PhoneDriveEvidenceWrite {
    device_identity: String,
    evidence: core::PhoneDriveEvidence,
}

const PHONE_DRIVE_EVIDENCE_RETRY_INITIAL: Duration = Duration::from_secs(1);
const PHONE_DRIVE_EVIDENCE_RETRY_MAX: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PhoneDriveEvidenceStoreOutcome {
    Stored,
    Retryable,
    Stopped,
}

#[derive(Debug, Default)]
struct PhoneDriveEvidenceRetryState {
    stopped: bool,
    retry_delay: Option<Duration>,
    next_retry_at: Option<Instant>,
}

impl PhoneDriveEvidenceRetryState {
    fn can_attempt(&self, now: Instant) -> bool {
        if self.stopped {
            return false;
        }
        self.next_retry_at.is_none_or(|next| now >= next)
    }

    fn record_success(&mut self) {
        self.retry_delay = None;
        self.next_retry_at = None;
    }

    fn record_retryable_failure(&mut self, now: Instant) {
        let delay = self
            .retry_delay
            .map_or(PHONE_DRIVE_EVIDENCE_RETRY_INITIAL, |previous| {
                previous
                    .saturating_mul(2)
                    .min(PHONE_DRIVE_EVIDENCE_RETRY_MAX)
            });
        self.retry_delay = Some(delay);
        self.next_retry_at = Some(now + delay);
    }

    fn record_stopped(&mut self) {
        self.stopped = true;
        self.retry_delay = None;
        self.next_retry_at = None;
    }
}

/// Bounded handoff from a phone-drive call to the ride database.
///
/// The call returns after the facts are queued. A background store uses the device identity
/// captured with each fact. When the queue is full, the oldest fact is dropped. A later
/// observe, tick, or mark starts a waiting store even when that call records nothing.
#[derive(Debug)]
pub(crate) struct PhoneDriveEvidenceOutbox {
    queue: Mutex<VecDeque<PhoneDriveEvidenceWrite>>,
    retry: Mutex<PhoneDriveEvidenceRetryState>,
    flushing: AtomicBool,
    idle: Condvar,
}

impl PhoneDriveEvidenceOutbox {
    pub(crate) fn new() -> Self {
        Self {
            queue: Mutex::new(VecDeque::new()),
            retry: Mutex::new(PhoneDriveEvidenceRetryState::default()),
            flushing: AtomicBool::new(false),
            idle: Condvar::new(),
        }
    }

    fn lock_queue(&self) -> MutexGuard<'_, VecDeque<PhoneDriveEvidenceWrite>> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn lock_retry(&self) -> MutexGuard<'_, PhoneDriveEvidenceRetryState> {
        self.retry.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn can_kick(&self, now: Instant) -> bool {
        self.lock_retry().can_attempt(now)
    }

    fn push(&self, device_identity: &str, evidence: Vec<core::PhoneDriveEvidence>) {
        let mut queue = self.lock_queue();
        for fact in evidence {
            if queue.len() == PHONE_DRIVE_EVIDENCE_OUTBOX_LIMIT {
                queue.pop_front();
            }
            queue.push_back(PhoneDriveEvidenceWrite {
                device_identity: device_identity.to_owned(),
                evidence: fact,
            });
        }
    }

    fn store(
        self: &Arc<Self>,
        database: persistence::RideDatabase,
        device_identity: &str,
        evidence: Vec<core::PhoneDriveEvidence>,
    ) {
        if self.lock_retry().stopped {
            return;
        }
        self.push(device_identity, evidence);
        self.kick_store(database);
    }

    fn kick_pending(self: &Arc<Self>, database: persistence::RideDatabase) {
        if !self.can_kick(Instant::now()) {
            return;
        }
        if self.lock_queue().is_empty() {
            return;
        }
        self.kick_store(database);
    }

    fn kick_store(self: &Arc<Self>, database: persistence::RideDatabase) {
        if !self.can_kick(Instant::now()) {
            return;
        }
        self.kick_outcome_with(true, move |identity, fact| {
            match database.record_phone_drive_evidence(identity, fact) {
                Ok(()) => PhoneDriveEvidenceStoreOutcome::Stored,
                Err(persistence::StorageError::WorkerStopped) => {
                    PhoneDriveEvidenceStoreOutcome::Stopped
                }
                Err(_) => PhoneDriveEvidenceStoreOutcome::Retryable,
            }
        });
    }

    #[cfg(test)]
    fn kick_with<F>(self: &Arc<Self>, store: F)
    where
        F: Fn(&str, core::PhoneDriveEvidence) -> bool + Send + 'static,
    {
        self.kick_outcome_with(false, move |identity, fact| {
            if store(identity, fact) {
                PhoneDriveEvidenceStoreOutcome::Stored
            } else {
                PhoneDriveEvidenceStoreOutcome::Retryable
            }
        });
    }

    fn kick_outcome_with<F>(self: &Arc<Self>, respect_backoff: bool, store: F)
    where
        F: Fn(&str, core::PhoneDriveEvidence) -> PhoneDriveEvidenceStoreOutcome + Send + 'static,
    {
        if self
            .flushing
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return;
        }
        if respect_backoff && !self.can_kick(Instant::now()) {
            let _queue = self.lock_queue();
            self.flushing.store(false, Ordering::Release);
            self.idle.notify_all();
            return;
        }
        let outbox = Arc::clone(self);
        if Builder::new()
            .name("phone-drive-evidence".into())
            .spawn(move || outbox.flush_outcome_with(store))
            .is_err()
        {
            if respect_backoff {
                self.lock_retry().record_retryable_failure(Instant::now());
            }
            let _queue = self.lock_queue();
            self.flushing.store(false, Ordering::Release);
            self.idle.notify_all();
        }
    }

    fn flush_outcome_with<F>(&self, store: F)
    where
        F: Fn(&str, core::PhoneDriveEvidence) -> PhoneDriveEvidenceStoreOutcome,
    {
        loop {
            let next = {
                let mut queue = self.lock_queue();
                if let Some(next) = queue.pop_front() {
                    next
                } else {
                    self.flushing.store(false, Ordering::Release);
                    self.idle.notify_all();
                    return;
                }
            };
            let outcome = store(&next.device_identity, next.evidence);
            match outcome {
                PhoneDriveEvidenceStoreOutcome::Stored => {
                    self.lock_retry().record_success();
                    continue;
                }
                PhoneDriveEvidenceStoreOutcome::Retryable => {
                    self.lock_retry().record_retryable_failure(Instant::now());
                }
                PhoneDriveEvidenceStoreOutcome::Stopped => {
                    self.lock_retry().record_stopped();
                }
            }
            let mut queue = self.lock_queue();
            if queue.len() < PHONE_DRIVE_EVIDENCE_OUTBOX_LIMIT {
                queue.push_front(next);
            }
            self.flushing.store(false, Ordering::Release);
            self.idle.notify_all();
            return;
        }
    }

    #[cfg(test)]
    fn wait_until(&self, idle_queue: bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut queue = self.lock_queue();
        loop {
            let busy = self.flushing.load(Ordering::Acquire) || (idle_queue && !queue.is_empty());
            if !busy {
                return;
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            assert!(
                !remaining.is_zero(),
                "phone-drive evidence was still queued"
            );
            let (guard, wait) = self
                .idle
                .wait_timeout(queue, remaining)
                .unwrap_or_else(PoisonError::into_inner);
            queue = guard;
            if wait.timed_out()
                && (self.flushing.load(Ordering::Acquire) || (idle_queue && !queue.is_empty()))
            {
                panic!("phone-drive evidence was still queued");
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn wait_until_idle(&self) {
        self.wait_until(true);
    }

    #[cfg(test)]
    fn queued(&self) -> Vec<PhoneDriveEvidenceWrite> {
        self.lock_queue().iter().cloned().collect()
    }
}

#[uniffi::export]
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI owns boundary records."
)]
impl CutoutSessionStateHandle {
    /// Reads canonical semantic feedback without emitting transport work.
    #[must_use]
    pub fn phone_drive_snapshot(&self) -> MobilePhoneDriveSnapshotDto {
        snapshot(&self.lock_inner())
    }

    /// Loads mode and current limits for the exact eligible connection attempt.
    ///
    /// # Errors
    /// Returns target, availability, database, or stored-value errors.
    pub fn load_phone_drive_preferences(
        &self,
        token: MobileConnectionAttemptTokenDto,
    ) -> Result<MobilePhoneDriveSnapshotDto, MobilePhoneControlError> {
        if let Some(database) = self.diagnostic_database.as_ref() {
            load_phone_drive_preferences_with(self, &token, |identity| {
                database.phone_drive_preferences(identity).map_err(|error| {
                    MobilePhoneControlError::Persistence {
                        error: crate::map_ride_database_error(error),
                    }
                })
            })
        } else if let Some(demo_store) = self.demo_in_memory.as_ref() {
            load_phone_drive_preferences_with(self, &token, |identity| {
                let store = demo_store.lock().unwrap_or_else(PoisonError::into_inner);
                Ok(store
                    .phone_drive_preferences
                    .get(identity)
                    .copied()
                    .unwrap_or_else(|| {
                        persistence::PhoneDriveSettingsRecord::new(
                            core::PhoneControlMode::Disabled,
                            core::PhoneDriveLimits::default(),
                        )
                    }))
            })
        } else {
            Err(MobilePhoneControlError::PersistenceUnavailable)
        }
    }

    /// Saves mode and both limits atomically for this open Ride settings sheet.
    ///
    /// # Errors
    /// Returns target, validation, database, or sheet-ownership errors.
    pub fn save_phone_drive_preferences(
        &self,
        token: MobileConnectionAttemptTokenDto,
        mode: MobilePhoneControlModeDto,
        throttle_amps_text: String,
        brake_amps_text: String,
    ) -> Result<MobilePhoneDriveSnapshotDto, MobilePhoneControlError> {
        if let Some(database) = self.diagnostic_database.as_ref() {
            save_phone_drive_preferences_with(
                self,
                &token,
                mode,
                &throttle_amps_text,
                &brake_amps_text,
                |identity, record| {
                    database
                        .save_phone_drive_preferences(identity, record)
                        .map_err(|error| MobilePhoneControlError::Persistence {
                            error: crate::map_ride_database_error(error),
                        })
                },
            )
        } else if let Some(demo_store) = self.demo_in_memory.as_ref() {
            save_phone_drive_preferences_with(
                self,
                &token,
                mode,
                &throttle_amps_text,
                &brake_amps_text,
                |identity, record| {
                    demo_store
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .phone_drive_preferences
                        .insert(identity.to_owned(), record);
                    Ok(())
                },
            )
        } else {
            Err(MobilePhoneControlError::PersistenceUnavailable)
        }
    }

    /// Reports presentation of the existing Ride settings sheet to the Rust input owner.
    ///
    /// # Errors
    /// Returns when the token no longer identifies the eligible Ride.
    pub fn set_phone_drive_settings_presented(
        &self,
        token: MobileConnectionAttemptTokenDto,
        presented: bool,
    ) -> Result<MobilePhoneDriveSnapshotDto, MobilePhoneControlError> {
        let mut owner = self.lock_inner();
        let attempt: core::ConnectionAttemptToken = token.clone().into();
        validate_phone_drive_target(&owner, &token, &attempt)?;
        if !owner.set_phone_drive_settings_presented(&attempt, presented) {
            return Err(MobilePhoneControlError::DeviceChanged);
        }
        Ok(snapshot(&owner))
    }

    /// Explicitly activates the current supported connection with saved current budgets.
    ///
    /// # Errors
    /// Returns the session owner's typed refusal.
    pub fn activate_phone_drive(
        &self,
        token: MobileConnectionAttemptTokenDto,
        expected_input_generation: u64,
        monotonic_ms: u64,
    ) -> Result<MobilePhoneDriveSnapshotDto, MobilePhoneControlError> {
        let _ordering = self
            .configuration_updates
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let mut owner = self.lock_inner();
        let limits = owner.session_state().phone_drive_limits;
        owner
            .activate_phone_drive(
                &token.into(),
                expected_input_generation,
                limits,
                core::MonotonicTimestamp::new(monotonic_ms),
            )
            .map_err(|reason| MobilePhoneControlError::Activation {
                reason: reason.into(),
            })?;
        Ok(snapshot(&owner))
    }

    /// Delivers actual contact-observation time separately from queue receipt time.
    #[must_use]
    pub fn observe_phone_drive_contacts_at(
        &self,
        token: MobileConnectionAttemptTokenDto,
        generation: u64,
        contacts: MobilePhoneDriveContactsDto,
        observed_at_ms: u64,
        monotonic_ms: u64,
    ) -> Option<crate::MobileDeviceSessionStepDto> {
        with_phone_drive_evidence_handoff(self, |owner| {
            owner
                .observe_phone_drive_contacts_at(
                    &token.into(),
                    generation,
                    contacts.into(),
                    core::MonotonicTimestamp::new(observed_at_ms),
                    core::MonotonicTimestamp::new(monotonic_ms),
                )
                .map(Into::into)
        })
    }

    /// Advances the shared drive deadline/cadence without renewing a contact heartbeat.
    #[must_use]
    pub fn tick_phone_drive(
        &self,
        token: MobileConnectionAttemptTokenDto,
        monotonic_ms: u64,
        can_submit: bool,
    ) -> Option<crate::MobileDeviceSessionStepDto> {
        with_phone_drive_evidence_handoff(self, |owner| {
            owner
                .tick_phone_drive(
                    &token.into(),
                    core::MonotonicTimestamp::new(monotonic_ms),
                    can_submit,
                )
                .map(Into::into)
        })
    }

    /// Rechecks exact intent identity immediately before the sole native writer submits.
    #[must_use]
    pub fn phone_drive_transport_is_current(
        &self,
        token: MobileConnectionAttemptTokenDto,
        write: MobilePhoneDriveWriteDto,
        monotonic_ms: u64,
    ) -> bool {
        let Some(write) = write.checked() else {
            return false;
        };
        self.lock_inner().phone_drive_transport_is_current(
            &token.into(),
            write,
            core::MonotonicTimestamp::new(monotonic_ms),
        )
    }

    /// Records native submission evidence without claiming motor application.
    #[must_use]
    pub fn mark_phone_drive_transport(
        &self,
        token: MobileConnectionAttemptTokenDto,
        write: MobilePhoneDriveWriteDto,
        status: MobilePhoneDriveTransportStatusDto,
        monotonic_ms: u64,
    ) -> bool {
        let Some(write) = write.checked() else {
            return with_phone_drive_evidence_handoff(self, |_| false);
        };
        with_phone_drive_evidence_handoff(self, |owner| {
            owner.mark_phone_drive_transport(
                &token.into(),
                write,
                status.into(),
                core::MonotonicTimestamp::new(monotonic_ms),
            )
        })
    }

    /// Retires semantic input without claiming a controller stopped or applied braking.
    #[must_use]
    pub fn cancel_phone_drive(
        &self,
        reason: MobilePhoneDriveCancelReasonDto,
    ) -> MobilePhoneDriveSnapshotDto {
        let mut owner = self.lock_inner();
        owner.cancel_phone_drive(reason.into());
        snapshot(&owner)
    }

    /// Cancels at the current host time so the pending neutral has a fresh bounded deadline.
    #[must_use]
    pub fn cancel_phone_drive_at(
        &self,
        reason: MobilePhoneDriveCancelReasonDto,
        monotonic_ms: u64,
    ) -> MobilePhoneDriveSnapshotDto {
        let mut owner = self.lock_inner();
        owner.cancel_phone_drive_at(reason.into(), core::MonotonicTimestamp::new(monotonic_ms));
        snapshot(&owner)
    }
}
