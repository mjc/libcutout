//! Rust-owned lighting route command, restore, vehicle-selection, and preview-throttle policy.
//!
//! Native route models execute BLE/storage/UI effects and mirror the latest
//! [`MobileRgbLightingRouteSnapshotDto`] for framework observation.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::{
    MobileLightingPlaybackDto, MobileMelkLightingCommandStatusDto,
    MobileMelkLightingRestoreStateDto, MobileRgbLightingConnectionStateDto,
    MobileRgbLightingRestoreCandidate,
};

const COLOR_PREVIEW_RATE_HZ: u64 = 30;
const MS_PER_SECOND: u64 = 1_000;

const DEFAULT_REQUESTED_STATE: MobileMelkLightingRestoreStateDto =
    MobileMelkLightingRestoreStateDto {
        power_on: false,
        red: 255,
        green: 0,
        blue: 0,
        brightness: 100,
        playback: None,
    };

/// Scope of the single in-flight lighting command awaiting confirmation.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, uniffi::Enum)]
pub enum MobileRgbLightingPendingCommandScopeDto {
    /// No command is awaiting confirmation.
    #[default]
    None,
    /// Power toggle command.
    Power,
    /// Solid RGB color command.
    Color,
    /// Brightness command.
    Brightness,
    /// Effect speed command.
    EffectSpeed,
    /// Controller schedule command.
    Schedule,
    /// Full lighting state batch command.
    CompleteState,
}

/// Transport link state supplied by platform session callbacks.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileRgbLightingLinkStateDto {
    /// Session is idle.
    Idle,
    /// Session is scanning for candidates.
    Scanning,
    /// Session is attempting initial connection.
    Connecting,
    /// Session is retrying after a disconnect or failure.
    Retrying,
    /// Session is discovering GATT services and characteristics.
    Discovering,
    /// Session verified the lighting profile and is ready for commands.
    Ready,
    /// Session disconnected.
    Disconnected,
    /// Session failed.
    Failed,
}

/// Observable projection of Rust-owned lighting route state.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileRgbLightingRouteSnapshotDto {
    /// Vehicle identifier currently scoped by the route.
    pub current_vehicle_identifier: Option<String>,
    /// Last accepted requested lighting state.
    pub requested_state: MobileMelkLightingRestoreStateDto,
    /// Effective playback mode derived from `requested_state`.
    pub requested_playback: MobileLightingPlaybackDto,
    /// Confirmation status for the latest accepted command.
    pub command_status: MobileMelkLightingCommandStatusDto,
    /// Scope of the command currently awaiting confirmation, if any.
    pub pending_command_scope: MobileRgbLightingPendingCommandScopeDto,
    /// Whether restore has already been attempted or finalized for this connection cycle.
    pub restore_attempted: bool,
}

/// Planned solid-color or preview write produced without mutating route state.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileRgbLightingColorCommandPlanDto {
    /// State to record after the native send succeeds (`playback` cleared to `None`).
    pub state: MobileMelkLightingRestoreStateDto,
    /// State to pass to `apply_state` when `requires_full_state` is true.
    pub transport_state: MobileMelkLightingRestoreStateDto,
    /// True when leaving a non-solid playback mode requires a full-state write.
    pub requires_full_state: bool,
    /// Pending confirmation scope to record once sent.
    pub scope: MobileRgbLightingPendingCommandScopeDto,
}

/// Effects the native layer must apply after a link-state transition.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileRgbLightingLinkStateOutcomeDto {
    /// Persisted connection status to write, when the transition maps to one.
    pub persisted_connection_state: Option<MobileRgbLightingConnectionStateDto>,
    /// Scope of an in-flight command invalidated by this transition, if any.
    pub invalidated_command_scope: Option<MobileRgbLightingPendingCommandScopeDto>,
    /// True when this transition reset one-shot restore eligibility.
    pub resets_restore_eligibility: bool,
    /// True when the platform should clear cached peripheral name and identifier.
    pub clears_peripheral_identity: bool,
    /// True when the platform should ensure the paired record and check restore.
    pub checks_restore: bool,
}

/// Rust decision for an automatic restore check.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileRgbLightingRestoreDecisionDto {
    /// Do not restore on this event.
    Skip,
    /// Restore was skipped because the stored profile is incompatible; already marked attempted.
    SkipIncompatibleProfile,
    /// Attempt to apply `requested_state`; caller must report outcome via `finish_restore_attempt`.
    Attempt {
        /// Saved state to replay to the controller.
        requested_state: MobileMelkLightingRestoreStateDto,
    },
}

#[derive(Debug)]
struct RouteState {
    current_vehicle_identifier: Option<String>,
    requested_state: MobileMelkLightingRestoreStateDto,
    restore_attempted: bool,
    last_color_preview_at_ms: Option<u64>,
    command_status: MobileMelkLightingCommandStatusDto,
    pending_command_scope: MobileRgbLightingPendingCommandScopeDto,
}

impl RouteState {
    fn new(initial_requested: Option<MobileMelkLightingRestoreStateDto>) -> Self {
        Self {
            current_vehicle_identifier: None,
            requested_state: initial_requested.unwrap_or(DEFAULT_REQUESTED_STATE),
            restore_attempted: false,
            last_color_preview_at_ms: None,
            command_status: MobileMelkLightingCommandStatusDto::Idle,
            pending_command_scope: MobileRgbLightingPendingCommandScopeDto::None,
        }
    }

    fn snapshot(&self) -> MobileRgbLightingRouteSnapshotDto {
        let requested_playback = self
            .requested_state
            .playback
            .unwrap_or(MobileLightingPlaybackDto::Solid);
        MobileRgbLightingRouteSnapshotDto {
            current_vehicle_identifier: self.current_vehicle_identifier.clone(),
            requested_state: self.requested_state,
            requested_playback,
            command_status: self.command_status,
            pending_command_scope: self.pending_command_scope,
            restore_attempted: self.restore_attempted,
        }
    }
}

/// Rust owner for lighting route command, confirmation, restore, and preview-throttle state.
#[derive(Debug, uniffi::Object)]
pub struct MobileRgbLightingRouteOwner {
    state: Mutex<RouteState>,
}

impl MobileRgbLightingRouteOwner {
    fn lock_state(&self) -> MutexGuard<'_, RouteState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn playback_is_solid(playback: Option<MobileLightingPlaybackDto>) -> bool {
    match playback {
        None | Some(MobileLightingPlaybackDto::Solid) => true,
        Some(
            MobileLightingPlaybackDto::Effect { .. } | MobileLightingPlaybackDto::Music { .. },
        ) => false,
    }
}

fn preview_allowed(last_preview_at_ms: Option<u64>, now_ms: u64) -> bool {
    match last_preview_at_ms {
        None => true,
        Some(previous_ms) => {
            now_ms
                .saturating_sub(previous_ms)
                .saturating_mul(COLOR_PREVIEW_RATE_HZ)
                >= MS_PER_SECOND
        }
    }
}

fn build_color_plan(
    current: MobileMelkLightingRestoreStateDto,
    red: u8,
    green: u8,
    blue: u8,
) -> MobileRgbLightingColorCommandPlanDto {
    let was_solid = playback_is_solid(current.playback);
    let state = MobileMelkLightingRestoreStateDto {
        red,
        green,
        blue,
        playback: None,
        ..current
    };
    let transport_state = if was_solid {
        state
    } else {
        MobileMelkLightingRestoreStateDto {
            playback: Some(MobileLightingPlaybackDto::Solid),
            ..state
        }
    };
    let scope = if was_solid {
        MobileRgbLightingPendingCommandScopeDto::Color
    } else {
        MobileRgbLightingPendingCommandScopeDto::CompleteState
    };
    MobileRgbLightingColorCommandPlanDto {
        state,
        transport_state,
        requires_full_state: !was_solid,
        scope,
    }
}

fn persisted_connection_for(
    link_state: MobileRgbLightingLinkStateDto,
) -> Option<MobileRgbLightingConnectionStateDto> {
    match link_state {
        MobileRgbLightingLinkStateDto::Idle => None,
        MobileRgbLightingLinkStateDto::Disconnected => {
            Some(MobileRgbLightingConnectionStateDto::Disconnected)
        }
        MobileRgbLightingLinkStateDto::Ready => Some(MobileRgbLightingConnectionStateDto::Ready),
        MobileRgbLightingLinkStateDto::Scanning
        | MobileRgbLightingLinkStateDto::Connecting
        | MobileRgbLightingLinkStateDto::Discovering
        | MobileRgbLightingLinkStateDto::Retrying
        | MobileRgbLightingLinkStateDto::Failed => {
            Some(MobileRgbLightingConnectionStateDto::Unknown)
        }
    }
}

fn resets_restore_for(link_state: MobileRgbLightingLinkStateDto) -> bool {
    match link_state {
        MobileRgbLightingLinkStateDto::Scanning
        | MobileRgbLightingLinkStateDto::Connecting
        | MobileRgbLightingLinkStateDto::Retrying
        | MobileRgbLightingLinkStateDto::Disconnected
        | MobileRgbLightingLinkStateDto::Failed => true,
        MobileRgbLightingLinkStateDto::Idle
        | MobileRgbLightingLinkStateDto::Discovering
        | MobileRgbLightingLinkStateDto::Ready => false,
    }
}

fn invalidates_command_for(link_state: MobileRgbLightingLinkStateDto) -> bool {
    match link_state {
        MobileRgbLightingLinkStateDto::Retrying
        | MobileRgbLightingLinkStateDto::Disconnected
        | MobileRgbLightingLinkStateDto::Failed => true,
        MobileRgbLightingLinkStateDto::Idle
        | MobileRgbLightingLinkStateDto::Scanning
        | MobileRgbLightingLinkStateDto::Connecting
        | MobileRgbLightingLinkStateDto::Discovering
        | MobileRgbLightingLinkStateDto::Ready => false,
    }
}

#[uniffi::export]
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI methods require owned boundary inputs"
)]
impl MobileRgbLightingRouteOwner {
    /// Creates a new route owner seeded with persisted requested or confirmed state, if any.
    #[uniffi::constructor]
    #[must_use]
    pub fn new(initial_requested: Option<MobileMelkLightingRestoreStateDto>) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(RouteState::new(initial_requested)),
        })
    }

    /// Returns the current observable projection of route state.
    #[must_use]
    pub fn snapshot(&self) -> MobileRgbLightingRouteSnapshotDto {
        self.lock_state().snapshot()
    }

    /// Resets route command state after forgetting the selected accessory.
    pub fn reset_after_forget(&self) {
        let mut state = self.lock_state();
        state.requested_state = DEFAULT_REQUESTED_STATE;
        state.command_status = MobileMelkLightingCommandStatusDto::Idle;
        state.pending_command_scope = MobileRgbLightingPendingCommandScopeDto::None;
        state.restore_attempted = true;
        state.last_color_preview_at_ms = None;
    }

    /// Returns the candidate state for a power toggle without mutating route state.
    #[must_use]
    pub fn planned_power_state(&self, power_on: bool) -> MobileMelkLightingRestoreStateDto {
        MobileMelkLightingRestoreStateDto {
            power_on,
            ..self.lock_state().requested_state
        }
    }

    /// Returns the candidate state for a brightness update without mutating route state.
    #[must_use]
    pub fn planned_brightness_state(&self, brightness: u8) -> MobileMelkLightingRestoreStateDto {
        MobileMelkLightingRestoreStateDto {
            brightness,
            ..self.lock_state().requested_state
        }
    }

    /// Returns the candidate state for changing playback without mutating route state.
    #[must_use]
    pub fn planned_playback_state(
        &self,
        playback: MobileLightingPlaybackDto,
    ) -> MobileMelkLightingRestoreStateDto {
        let current = self.lock_state().requested_state;
        let power_on = if playback == MobileLightingPlaybackDto::Solid {
            current.power_on
        } else {
            true
        };
        MobileMelkLightingRestoreStateDto {
            power_on,
            playback: Some(playback),
            ..current
        }
    }

    /// Plans a solid-color command without mutating route state.
    #[must_use]
    pub fn plan_solid_color(
        &self,
        red: u8,
        green: u8,
        blue: u8,
    ) -> MobileRgbLightingColorCommandPlanDto {
        let current = self.lock_state().requested_state;
        build_color_plan(current, red, green, blue)
    }

    /// Plans a throttled solid-color preview write without advancing the throttle timestamp.
    #[must_use]
    pub fn plan_color_preview(
        &self,
        red: u8,
        green: u8,
        blue: u8,
        now_ms: u64,
    ) -> Option<MobileRgbLightingColorCommandPlanDto> {
        let state = self.lock_state();
        if !preview_allowed(state.last_color_preview_at_ms, now_ms) {
            return None;
        }
        Some(build_color_plan(state.requested_state, red, green, blue))
    }

    /// Plans stopping music playback only when music is currently active.
    #[must_use]
    pub fn plan_stop_music(&self) -> Option<MobileMelkLightingRestoreStateDto> {
        let current = self.lock_state().requested_state;
        match current.playback {
            Some(MobileLightingPlaybackDto::Music { .. }) => {
                Some(MobileMelkLightingRestoreStateDto {
                    playback: Some(MobileLightingPlaybackDto::Solid),
                    ..current
                })
            }
            None
            | Some(MobileLightingPlaybackDto::Solid | MobileLightingPlaybackDto::Effect { .. }) => {
                None
            }
        }
    }

    /// Plans changing effect speed only when an effect is currently active.
    #[must_use]
    pub fn plan_effect_speed(&self, speed: u8) -> Option<MobileMelkLightingRestoreStateDto> {
        let current = self.lock_state().requested_state;
        match current.playback {
            Some(MobileLightingPlaybackDto::Effect { pattern, .. }) => {
                Some(MobileMelkLightingRestoreStateDto {
                    playback: Some(MobileLightingPlaybackDto::Effect { pattern, speed }),
                    ..current
                })
            }
            None
            | Some(MobileLightingPlaybackDto::Solid | MobileLightingPlaybackDto::Music { .. }) => {
                None
            }
        }
    }

    /// Records a command accepted by the native transport.
    pub fn record_command_sent(
        &self,
        requested_state: MobileMelkLightingRestoreStateDto,
        scope: MobileRgbLightingPendingCommandScopeDto,
    ) {
        let mut state = self.lock_state();
        state.requested_state = requested_state;
        state.command_status = MobileMelkLightingCommandStatusDto::Requested;
        state.pending_command_scope = scope;
    }

    /// Records a throttled color preview accepted by the native transport.
    pub fn record_color_preview_sent(
        &self,
        requested_state: MobileMelkLightingRestoreStateDto,
        scope: MobileRgbLightingPendingCommandScopeDto,
        now_ms: u64,
    ) {
        let mut state = self.lock_state();
        state.requested_state = requested_state;
        state.last_color_preview_at_ms = Some(now_ms);
        state.command_status = MobileMelkLightingCommandStatusDto::Requested;
        state.pending_command_scope = scope;
    }

    /// Records a schedule command accepted by the native transport.
    pub fn record_schedule_sent(&self) {
        let mut state = self.lock_state();
        state.command_status = MobileMelkLightingCommandStatusDto::Requested;
        state.pending_command_scope = MobileRgbLightingPendingCommandScopeDto::Schedule;
    }

    /// Returns the pending command scope eligible for confirmation without mutating state.
    #[must_use]
    pub fn begin_confirmation(&self) -> Option<MobileRgbLightingPendingCommandScopeDto> {
        let state = self.lock_state();
        if state.command_status != MobileMelkLightingCommandStatusDto::Requested
            || state.pending_command_scope == MobileRgbLightingPendingCommandScopeDto::None
        {
            return None;
        }
        Some(state.pending_command_scope)
    }

    /// Finalizes confirmation after the transport confirmed and persistence was attempted.
    pub fn finish_confirmation(&self, persisted: bool) {
        let mut state = self.lock_state();
        if state.command_status != MobileMelkLightingCommandStatusDto::Requested {
            return;
        }
        state.command_status = if persisted {
            MobileMelkLightingCommandStatusDto::Confirmed
        } else {
            MobileMelkLightingCommandStatusDto::Unconfirmed
        };
        state.pending_command_scope = MobileRgbLightingPendingCommandScopeDto::None;
        state.restore_attempted = true;
    }

    /// Marks the pending command unconfirmed and returns its scope for persistence cleanup.
    #[must_use]
    pub fn mark_unconfirmed(&self) -> Option<MobileRgbLightingPendingCommandScopeDto> {
        let mut state = self.lock_state();
        if state.command_status != MobileMelkLightingCommandStatusDto::Requested {
            return None;
        }
        let scope = state.pending_command_scope;
        state.command_status = MobileMelkLightingCommandStatusDto::Unconfirmed;
        state.pending_command_scope = MobileRgbLightingPendingCommandScopeDto::None;
        Some(scope)
    }

    /// Returns true when selecting `vehicle_identifier` changes the active vehicle.
    #[must_use]
    pub fn should_select_vehicle(&self, vehicle_identifier: Option<String>) -> bool {
        self.lock_state().current_vehicle_identifier != vehicle_identifier
    }

    /// Completes switching to `vehicle_identifier` using that vehicle's persisted state, if any.
    pub fn complete_vehicle_selection(
        &self,
        vehicle_identifier: Option<String>,
        restored_state: Option<MobileMelkLightingRestoreStateDto>,
    ) {
        let mut state = self.lock_state();
        state.current_vehicle_identifier = vehicle_identifier;
        state.requested_state = restored_state.unwrap_or(DEFAULT_REQUESTED_STATE);
        state.restore_attempted = false;
        state.last_color_preview_at_ms = None;
        state.command_status = MobileMelkLightingCommandStatusDto::Idle;
        state.pending_command_scope = MobileRgbLightingPendingCommandScopeDto::None;
    }

    /// Applies a transport link-state transition and returns required platform effects.
    #[must_use]
    pub fn on_link_state_changed(
        &self,
        link_state: MobileRgbLightingLinkStateDto,
    ) -> MobileRgbLightingLinkStateOutcomeDto {
        let mut state = self.lock_state();
        let resets_restore_eligibility = resets_restore_for(link_state);
        if resets_restore_eligibility {
            state.restore_attempted = false;
        }
        let invalidated_command_scope = if invalidates_command_for(link_state)
            && state.command_status == MobileMelkLightingCommandStatusDto::Requested
        {
            let scope = state.pending_command_scope;
            state.command_status = MobileMelkLightingCommandStatusDto::Unconfirmed;
            state.pending_command_scope = MobileRgbLightingPendingCommandScopeDto::None;
            Some(scope)
        } else {
            None
        };
        MobileRgbLightingLinkStateOutcomeDto {
            persisted_connection_state: persisted_connection_for(link_state),
            invalidated_command_scope,
            resets_restore_eligibility,
            clears_peripheral_identity: link_state == MobileRgbLightingLinkStateDto::Scanning,
            checks_restore: link_state == MobileRgbLightingLinkStateDto::Ready,
        }
    }

    /// Evaluates whether the connected accessory should replay its saved lighting state.
    #[must_use]
    pub fn evaluate_restore(
        &self,
        restore_enabled: bool,
        connected_identifier: Option<String>,
        persisted_identifier: Option<String>,
        candidate: Option<MobileRgbLightingRestoreCandidate>,
        profile_compatible: bool,
    ) -> MobileRgbLightingRestoreDecisionDto {
        let mut state = self.lock_state();
        if !restore_enabled || state.restore_attempted {
            return MobileRgbLightingRestoreDecisionDto::Skip;
        }
        let Some(connected_id) = connected_identifier else {
            return MobileRgbLightingRestoreDecisionDto::Skip;
        };
        if persisted_identifier.as_deref() != Some(connected_id.as_str()) {
            return MobileRgbLightingRestoreDecisionDto::Skip;
        }
        if let Some(restore_candidate) = candidate
            && restore_candidate.platform_identifier == connected_id
        {
            state.restore_attempted = true;
            return MobileRgbLightingRestoreDecisionDto::Attempt {
                requested_state: restore_candidate.requested_state,
            };
        }
        if !profile_compatible {
            state.restore_attempted = true;
            return MobileRgbLightingRestoreDecisionDto::SkipIncompatibleProfile;
        }
        MobileRgbLightingRestoreDecisionDto::Skip
    }

    /// Records the outcome of a restore write attempted after `evaluate_restore`.
    pub fn finish_restore_attempt(
        &self,
        requested_state: MobileMelkLightingRestoreStateDto,
        sent: bool,
    ) {
        let mut state = self.lock_state();
        if sent {
            state.requested_state = requested_state;
            state.command_status = MobileMelkLightingCommandStatusDto::Requested;
            state.pending_command_scope = MobileRgbLightingPendingCommandScopeDto::CompleteState;
        } else {
            state.restore_attempted = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_effect_state() -> MobileMelkLightingRestoreStateDto {
        MobileMelkLightingRestoreStateDto {
            power_on: true,
            red: 10,
            green: 20,
            blue: 30,
            brightness: 65,
            playback: Some(MobileLightingPlaybackDto::Effect {
                pattern: 16,
                speed: 80,
            }),
        }
    }

    #[test]
    fn defaults_and_forget_reset_match_expected_route_baseline() {
        let owner = MobileRgbLightingRouteOwner::new(None);
        let initial = owner.snapshot();
        assert_eq!(initial.requested_state, DEFAULT_REQUESTED_STATE);
        assert_eq!(initial.requested_playback, MobileLightingPlaybackDto::Solid);
        assert_eq!(
            initial.command_status,
            MobileMelkLightingCommandStatusDto::Idle
        );
        assert_eq!(
            initial.pending_command_scope,
            MobileRgbLightingPendingCommandScopeDto::None
        );
        assert!(!initial.restore_attempted);

        owner.record_command_sent(
            sample_effect_state(),
            MobileRgbLightingPendingCommandScopeDto::CompleteState,
        );
        let _ = owner.plan_color_preview(1, 2, 3, 100);
        owner.record_color_preview_sent(
            DEFAULT_REQUESTED_STATE,
            MobileRgbLightingPendingCommandScopeDto::Color,
            100,
        );

        owner.reset_after_forget();
        let after_forget = owner.snapshot();
        assert_eq!(after_forget.requested_state, DEFAULT_REQUESTED_STATE);
        assert_eq!(
            after_forget.command_status,
            MobileMelkLightingCommandStatusDto::Idle
        );
        assert_eq!(
            after_forget.pending_command_scope,
            MobileRgbLightingPendingCommandScopeDto::None
        );
        assert!(after_forget.restore_attempted);
        assert!(owner.plan_color_preview(9, 8, 7, 101).is_some());
    }

    #[test]
    fn color_commands_and_throttled_previews_track_playback_mode_and_30hz_gate() {
        let owner = MobileRgbLightingRouteOwner::new(Some(sample_effect_state()));

        let leaving_effect = owner
            .plan_color_preview(12, 34, 56, 0)
            .expect("first preview at t=0 should be allowed");
        assert!(leaving_effect.requires_full_state);
        assert_eq!(
            leaving_effect.scope,
            MobileRgbLightingPendingCommandScopeDto::CompleteState
        );
        assert_eq!(leaving_effect.state.playback, None);
        assert_eq!(
            leaving_effect.transport_state.playback,
            Some(MobileLightingPlaybackDto::Solid)
        );
        // Planning alone does not advance the throttle timestamp.
        assert!(owner.plan_color_preview(12, 34, 56, 10).is_some());

        owner.record_color_preview_sent(leaving_effect.state, leaving_effect.scope, 100);
        assert!(owner.plan_color_preview(1, 2, 3, 133).is_none());
        assert!(owner.plan_color_preview(1, 2, 3, 90).is_none());

        let solid_preview = owner
            .plan_color_preview(99, 88, 77, 134)
            .expect("preview at +34ms should pass 30 Hz gate");
        assert!(!solid_preview.requires_full_state);
        assert_eq!(
            solid_preview.scope,
            MobileRgbLightingPendingCommandScopeDto::Color
        );
        assert_eq!(solid_preview.state.red, 99);
        assert_eq!(solid_preview.transport_state, solid_preview.state);

        let solid_plan = owner.plan_solid_color(5, 6, 7);
        assert!(!solid_plan.requires_full_state);
        assert_eq!(
            solid_plan.scope,
            MobileRgbLightingPendingCommandScopeDto::Color
        );
    }

    #[test]
    fn playback_music_stop_and_effect_speed_guards_enforce_active_mode() {
        let owner = MobileRgbLightingRouteOwner::new(None);
        assert_eq!(owner.plan_stop_music(), None);
        assert_eq!(owner.plan_effect_speed(42), None);

        let effect_state = owner.planned_playback_state(MobileLightingPlaybackDto::Effect {
            pattern: 22,
            speed: 50,
        });
        assert!(effect_state.power_on);
        owner.record_command_sent(
            effect_state,
            MobileRgbLightingPendingCommandScopeDto::CompleteState,
        );
        assert_eq!(owner.plan_stop_music(), None);
        let speed_update = owner
            .plan_effect_speed(200)
            .expect("effect speed should be allowed during effect playback");
        assert_eq!(
            speed_update.playback,
            Some(MobileLightingPlaybackDto::Effect {
                pattern: 22,
                speed: 200,
            })
        );

        let power_off = owner.planned_power_state(false);
        owner.record_command_sent(power_off, MobileRgbLightingPendingCommandScopeDto::Power);
        let dimmed = owner.planned_brightness_state(30);
        assert!(!dimmed.power_on);
        assert_eq!(dimmed.brightness, 30);

        let music_state = owner.planned_playback_state(MobileLightingPlaybackDto::Music {
            effect: 1,
            sensitivity: 70,
        });
        owner.record_command_sent(
            music_state,
            MobileRgbLightingPendingCommandScopeDto::CompleteState,
        );
        assert_eq!(owner.plan_effect_speed(10), None);
        let stopped = owner
            .plan_stop_music()
            .expect("stop_music should transition out of music mode");
        assert_eq!(stopped.playback, Some(MobileLightingPlaybackDto::Solid));
    }

    #[test]
    fn confirmation_and_unconfirmation_preserve_in_flight_scope_until_finalized() {
        let owner = MobileRgbLightingRouteOwner::new(None);
        assert_eq!(owner.begin_confirmation(), None);
        assert_eq!(owner.mark_unconfirmed(), None);

        owner.record_schedule_sent();
        assert_eq!(
            owner.begin_confirmation(),
            Some(MobileRgbLightingPendingCommandScopeDto::Schedule)
        );
        // Refusing confirmation leaves the pending request untouched.
        assert_eq!(
            owner.snapshot().command_status,
            MobileMelkLightingCommandStatusDto::Requested
        );
        owner.finish_confirmation(true);
        let confirmed = owner.snapshot();
        assert_eq!(
            confirmed.command_status,
            MobileMelkLightingCommandStatusDto::Confirmed
        );
        assert_eq!(
            confirmed.pending_command_scope,
            MobileRgbLightingPendingCommandScopeDto::None
        );
        assert!(confirmed.restore_attempted);

        // Stale finish_confirmation cannot overwrite a confirmed state.
        owner.finish_confirmation(false);
        assert_eq!(
            owner.snapshot().command_status,
            MobileMelkLightingCommandStatusDto::Confirmed
        );

        let next = owner.planned_brightness_state(40);
        owner.record_command_sent(next, MobileRgbLightingPendingCommandScopeDto::Brightness);
        owner.finish_confirmation(false);
        assert_eq!(
            owner.snapshot().command_status,
            MobileMelkLightingCommandStatusDto::Unconfirmed
        );

        owner.record_command_sent(
            owner.planned_power_state(true),
            MobileRgbLightingPendingCommandScopeDto::Power,
        );
        assert_eq!(
            owner.mark_unconfirmed(),
            Some(MobileRgbLightingPendingCommandScopeDto::Power)
        );
        assert_eq!(
            owner.snapshot().pending_command_scope,
            MobileRgbLightingPendingCommandScopeDto::None
        );
    }

    #[test]
    fn link_state_transitions_and_vehicle_switching_manage_restore_and_pending_commands() {
        let owner = MobileRgbLightingRouteOwner::new(None);
        owner.record_command_sent(
            sample_effect_state(),
            MobileRgbLightingPendingCommandScopeDto::CompleteState,
        );
        owner.finish_confirmation(true);
        assert!(owner.snapshot().restore_attempted);

        let scanning = owner.on_link_state_changed(MobileRgbLightingLinkStateDto::Scanning);
        assert!(scanning.clears_peripheral_identity);
        assert!(scanning.resets_restore_eligibility);
        assert_eq!(scanning.invalidated_command_scope, None);
        assert_eq!(
            scanning.persisted_connection_state,
            Some(MobileRgbLightingConnectionStateDto::Unknown)
        );
        assert!(!owner.snapshot().restore_attempted);

        let ready = owner.on_link_state_changed(MobileRgbLightingLinkStateDto::Ready);
        assert!(ready.checks_restore);
        assert!(!ready.resets_restore_eligibility);
        assert_eq!(
            ready.persisted_connection_state,
            Some(MobileRgbLightingConnectionStateDto::Ready)
        );

        let idle = owner.on_link_state_changed(MobileRgbLightingLinkStateDto::Idle);
        assert_eq!(idle.persisted_connection_state, None);

        owner.record_command_sent(
            owner.planned_power_state(true),
            MobileRgbLightingPendingCommandScopeDto::Power,
        );
        let retrying = owner.on_link_state_changed(MobileRgbLightingLinkStateDto::Retrying);
        assert!(retrying.resets_restore_eligibility);
        assert_eq!(
            retrying.invalidated_command_scope,
            Some(MobileRgbLightingPendingCommandScopeDto::Power)
        );
        assert_eq!(
            owner.snapshot().command_status,
            MobileMelkLightingCommandStatusDto::Unconfirmed
        );

        assert!(!owner.should_select_vehicle(None));
        assert!(owner.should_select_vehicle(Some("aero".to_owned())));
        owner.complete_vehicle_selection(Some("aero".to_owned()), Some(sample_effect_state()));
        let switched = owner.snapshot();
        assert_eq!(switched.current_vehicle_identifier.as_deref(), Some("aero"));
        assert_eq!(switched.requested_state, sample_effect_state());
        assert_eq!(
            switched.command_status,
            MobileMelkLightingCommandStatusDto::Idle
        );
        assert_eq!(
            switched.pending_command_scope,
            MobileRgbLightingPendingCommandScopeDto::None
        );
        assert!(!switched.restore_attempted);
    }

    #[test]
    fn restore_decision_handles_opt_in_mismatch_incompatibility_and_send_failure() {
        let owner = MobileRgbLightingRouteOwner::new(None);
        let id = "A1B2C3D4-E5F6-4789-ABCD-0123456789AB".to_owned();
        let state = sample_effect_state();
        let candidate = MobileRgbLightingRestoreCandidate {
            platform_identifier: id.clone(),
            requested_state: state,
        };

        assert_eq!(
            owner.evaluate_restore(
                false,
                Some(id.clone()),
                Some(id.clone()),
                Some(candidate.clone()),
                true,
            ),
            MobileRgbLightingRestoreDecisionDto::Skip
        );
        assert_eq!(
            owner.evaluate_restore(
                true,
                Some(id.clone()),
                Some("OTHER".to_owned()),
                Some(candidate.clone()),
                true,
            ),
            MobileRgbLightingRestoreDecisionDto::Skip
        );
        assert_eq!(
            owner.evaluate_restore(true, Some(id.clone()), Some(id.clone()), None, true),
            MobileRgbLightingRestoreDecisionDto::Skip
        );
        assert!(!owner.snapshot().restore_attempted);

        assert_eq!(
            owner.evaluate_restore(true, Some(id.clone()), Some(id.clone()), None, false),
            MobileRgbLightingRestoreDecisionDto::SkipIncompatibleProfile
        );
        assert!(owner.snapshot().restore_attempted);
        assert_eq!(
            owner.evaluate_restore(
                true,
                Some(id.clone()),
                Some(id.clone()),
                Some(candidate.clone()),
                true,
            ),
            MobileRgbLightingRestoreDecisionDto::Skip
        );

        let _ = owner.on_link_state_changed(MobileRgbLightingLinkStateDto::Disconnected);
        assert_eq!(
            owner.evaluate_restore(
                true,
                Some(id.clone()),
                Some(id.clone()),
                Some(candidate.clone()),
                true,
            ),
            MobileRgbLightingRestoreDecisionDto::Attempt {
                requested_state: state,
            }
        );
        assert!(owner.snapshot().restore_attempted);

        owner.finish_restore_attempt(state, false);
        assert!(!owner.snapshot().restore_attempted);
        assert_eq!(
            owner.snapshot().command_status,
            MobileMelkLightingCommandStatusDto::Idle
        );

        assert_eq!(
            owner.evaluate_restore(true, Some(id.clone()), Some(id), Some(candidate), true),
            MobileRgbLightingRestoreDecisionDto::Attempt {
                requested_state: state,
            }
        );
        owner.finish_restore_attempt(state, true);
        let restored = owner.snapshot();
        assert_eq!(restored.requested_state, state);
        assert_eq!(
            restored.command_status,
            MobileMelkLightingCommandStatusDto::Requested
        );
        assert_eq!(
            restored.pending_command_scope,
            MobileRgbLightingPendingCommandScopeDto::CompleteState
        );
    }
}
