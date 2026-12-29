//! Rust-owned scheduling and acknowledgement policy for WatchConnectivity delivery.
use std::sync::{Mutex, PoisonError};

/// State fields that cause a durable watch context refresh when their value changes.
///
/// Fast changing telemetry is deliberately excluded so readings continue to use the reachable
/// message cadence without causing repeated durable context writes.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileWatchTransitionStateDto {
    pub state: String,
    pub ride_mode: String,
    pub operating_state: Option<String>,
    pub recording: bool,
    pub is_parked: Option<bool>,
    pub is_balancing: bool,
    pub warning_title: Option<String>,
    pub warning_critical: bool,
    pub shows_warning_ring: Option<bool>,
}

/// WatchConnectivity effects selected for one frame and delivery request.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, uniffi::Record)]
pub struct MobileWatchDeliveryDecision {
    /// Replace the watch's durable application context with the current frame.
    pub update_application_context: bool,
    /// Send a reachable message containing the current frame.
    pub send_message: bool,
    /// The message should carry the notice supplied with this request.
    pub include_notice: bool,
}

#[derive(Debug, Default)]
struct WatchDeliveryState {
    last_context_state: Option<MobileWatchTransitionStateDto>,
    last_context_at_ms: Option<u64>,
    last_message_at_ms: Option<u64>,
}

/// Owns Watch delivery timing and state-change coalescing for one WCSession.
#[derive(Debug, Default, uniffi::Object)]
pub struct MobileWatchDeliveryHandle {
    state: Mutex<WatchDeliveryState>,
}

impl MobileWatchDeliveryHandle {
    fn lock(&self) -> std::sync::MutexGuard<'_, WatchDeliveryState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[uniffi::export]
impl MobileWatchDeliveryHandle {
    /// Create an independent policy for a WatchConnectivity session.
    #[uniffi::constructor]
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether timing or an explicit request makes building a frame worthwhile.
    pub fn should_build_frame(
        &self,
        now_ms: u64,
        reachable: bool,
        force: bool,
        has_notice: bool,
    ) -> bool {
        let state = self.lock();
        force
            || (has_notice && reachable)
            || state.last_context_at_ms.is_none_or(|last| {
                now_ms
                    .checked_sub(last)
                    .is_none_or(|elapsed| elapsed >= 15_000)
            })
            || (reachable
                && state.last_message_at_ms.is_none_or(|last| {
                    now_ms
                        .checked_sub(last)
                        .is_none_or(|elapsed| elapsed >= 500)
                }))
    }

    /// Decide which effects to perform for the transition state at monotonic `now_ms`.
    ///
    /// Application context is refreshed at least every 15 seconds and immediately when one of
    /// the nine transition fields changes or a force request arrives. Reachable messages are
    /// throttled to 500 ms. Notices are transient reachable messages and never replace context.
    /// Failed context writes must be reported with `record_application_context_result` so the
    /// state remains due. An unexpected clock rollback makes timed work due.
    pub fn decide(
        &self,
        now_ms: u64,
        transition: MobileWatchTransitionStateDto,
        reachable: bool,
        force: bool,
        has_notice: bool,
    ) -> MobileWatchDeliveryDecision {
        let state = self.lock();
        let changed = state.last_context_state.as_ref() != Some(&transition);
        let context_due = state.last_context_at_ms.is_none_or(|last| {
            now_ms
                .checked_sub(last)
                .is_none_or(|elapsed| elapsed >= 15_000)
        });
        let message_due = state.last_message_at_ms.is_none_or(|last| {
            now_ms
                .checked_sub(last)
                .is_none_or(|elapsed| elapsed >= 500)
        });

        let update_application_context = !has_notice && (force || changed || context_due);
        let send_message =
            reachable && (has_notice || force || update_application_context || message_due);
        MobileWatchDeliveryDecision {
            update_application_context,
            send_message,
            include_notice: send_message && has_notice,
        }
    }

    /// Acknowledge a context write. Failed writes leave the prior state and clock untouched.
    pub fn record_application_context_result(
        &self,
        now_ms: u64,
        transition: MobileWatchTransitionStateDto,
        succeeded: bool,
    ) {
        if !succeeded {
            return;
        }
        let mut state = self.lock();
        state.last_context_state = Some(transition);
        state.last_context_at_ms = Some(now_ms);
    }

    /// Record that a reachable message was handed to WatchConnectivity.
    pub fn record_message_dispatched(&self, now_ms: u64) {
        self.lock().last_message_at_ms = Some(now_ms);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn transition(state: &str) -> MobileWatchTransitionStateDto {
        MobileWatchTransitionStateDto {
            state: state.to_owned(),
            ride_mode: "drive".to_owned(),
            operating_state: Some("riding".to_owned()),
            recording: true,
            is_parked: Some(false),
            is_balancing: false,
            warning_title: None,
            warning_critical: false,
            shows_warning_ring: Some(false),
        }
    }

    fn decide(
        policy: &MobileWatchDeliveryHandle,
        now_ms: u64,
        state: &str,
        reachable: bool,
        force: bool,
        has_notice: bool,
    ) -> MobileWatchDeliveryDecision {
        policy.decide(now_ms, transition(state), reachable, force, has_notice)
    }

    #[test]
    fn first_frame_is_context_and_message_when_reachable() {
        let policy = MobileWatchDeliveryHandle::new();
        assert_eq!(
            decide(&policy, 10, "live", true, false, false),
            MobileWatchDeliveryDecision {
                update_application_context: true,
                send_message: true,
                include_notice: false,
            }
        );
    }

    #[test]
    fn preflight_skips_frame_build_until_due_or_forced() {
        let policy = MobileWatchDeliveryHandle::new();
        policy.record_application_context_result(100, transition("live"), true);
        policy.record_message_dispatched(100);
        assert!(!policy.should_build_frame(101, true, false, false));
        assert!(policy.should_build_frame(101, true, true, false));
        assert!(policy.should_build_frame(101, true, false, true));
        assert!(policy.should_build_frame(15_100, false, false, false));
    }

    #[test]
    fn transition_changes_and_force_bypass_context_interval() {
        let policy = MobileWatchDeliveryHandle::new();
        policy.record_application_context_result(10, transition("live"), true);
        policy.record_message_dispatched(10);
        assert!(decide(&policy, 11, "charging", false, false, false).update_application_context);
        assert!(decide(&policy, 11, "live", false, true, false).update_application_context);
    }

    #[test]
    fn successful_context_acknowledgement_coalesces_unchanged_state() {
        let policy = MobileWatchDeliveryHandle::new();
        policy.record_application_context_result(100, transition("live"), true);
        policy.record_message_dispatched(100);
        let quiet = decide(&policy, 101, "live", true, false, false);
        assert!(!quiet.update_application_context);
        assert!(!quiet.send_message);
        assert!(decide(&policy, 15_100, "live", false, false, false).update_application_context);
    }

    #[test]
    fn failed_context_write_does_not_acknowledge_state_or_interval() {
        let policy = MobileWatchDeliveryHandle::new();
        policy.record_application_context_result(100, transition("live"), false);
        assert!(decide(&policy, 101, "live", false, false, false).update_application_context);
    }

    #[test]
    fn reading_churn_does_not_change_the_nine_field_transition_state() {
        let policy = MobileWatchDeliveryHandle::new();
        let accepted = transition("live");
        policy.record_application_context_result(100, accepted.clone(), true);
        policy.record_message_dispatched(100);
        // Speed, voltage, current and power are presentation values, not transition inputs.
        // Their churn therefore leaves this typed state unchanged between delivery intervals.
        let next_reading = transition("live");
        assert_eq!(accepted, next_reading);
        let decision = policy.decide(101, next_reading, true, false, false);
        assert!(!decision.update_application_context);
        assert!(!decision.send_message);
    }

    #[test]
    fn reachable_message_throttle_and_notice_semantics_are_rust_owned() {
        let policy = MobileWatchDeliveryHandle::new();
        policy.record_application_context_result(100, transition("live"), true);
        policy.record_message_dispatched(100);
        assert!(!decide(&policy, 599, "live", true, false, false).send_message);
        assert!(decide(&policy, 600, "live", true, false, false).send_message);
        let notice = decide(&policy, 101, "live", true, false, true);
        assert!(!notice.update_application_context);
        assert!(notice.send_message);
        assert!(notice.include_notice);
        assert!(!decide(&policy, 101, "live", false, false, true).send_message);
    }

    #[test]
    fn clock_rollback_makes_both_timed_channels_due() {
        let policy = MobileWatchDeliveryHandle::new();
        policy.record_application_context_result(20_000, transition("live"), true);
        policy.record_message_dispatched(20_000);
        let decision = decide(&policy, 1, "live", true, false, false);
        assert!(decision.update_application_context);
        assert!(decision.send_message);
    }

    #[test]
    fn force_requests_durable_update_and_reachable_delivery() {
        let policy = MobileWatchDeliveryHandle::new();
        policy.record_application_context_result(100, transition("live"), true);
        policy.record_message_dispatched(100);
        let decision = decide(&policy, 101, "live", true, true, false);
        assert!(decision.update_application_context);
        assert!(decision.send_message);
    }
}
