//! Presentation is a projection of the existing connection lifecycle. The
//! selected identifier may precede native discovery or survive a lost link.
use super::{ConnectionAttemptLifecycle, ConnectionAttemptToken};
use crate::MonotonicTimestamp;

/// Progress visible to a rider, independent of the current screen.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum LinkStage {
    /// Waiting for the platform.
    #[default]
    Starting,
    /// No active attempt.
    Scanning,
    /// Platform permission missing.
    PermissionDenied,
    /// Radio unavailable.
    Unavailable,
    /// Restored selection before native progress.
    Identified,
    /// Waiting for transport.
    Connecting,
    /// Waiting for services or a saved peripheral.
    Discovering,
    /// Waiting for notifications.
    Subscribing,
    /// Verified transport with a protocol owner.
    Live,
    /// Terminal attempt failure.
    Failed,
    /// Recovery of the selected target.
    Retrying,
    /// Explicit raw capture without a Ride decoder.
    Capturing,
}

/// An unverified picker hint. Never used to admit a protocol.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LinkFamily {
    /// Veteran, Leaperkim or NOSFET telemetry.
    VeteranLeaperkimNosfet,
    /// Begode or Gotway telemetry.
    BegodeGotway,
    /// VESC UART, including Refloat.
    Vesc,
    /// Backfire telemetry.
    Backfire,
    /// Catalog-backed device.
    Catalog,
}

/// Display information supplied before a decoder has established identity.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct LinkLabel {
    /// User-visible name at selection.
    pub title: String,
    /// Suggested screen before a protocol is identified.
    pub route: Option<crate::DiscoveryConnectionRoute>,
    /// Suggested decoder family, never proof of admission.
    pub family: Option<LinkFamily>,
}

/// Native transport detail for the accepted progress event.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LinkDiagnostic {
    /// Platform Bluetooth state code.
    Unavailable(i32),
    /// Model reported by the transport.
    Connecting(crate::DiscoveryElectricUnicycleModel),
    /// No usable notification characteristic.
    MissingNotifyChannel,
    /// No usable write characteristic.
    MissingWriteChannel,
    /// Session initialization failed.
    SessionFailed(String),
    /// Native connection failed.
    ConnectFailed(String),
    /// BLE service query failed.
    ServiceDiscoveryFailed(String),
    /// BLE characteristic query failed.
    CharacteristicDiscoveryFailed(String),
    /// Notification subscription failed.
    NotificationFailed(String),
    /// Notification could not be processed.
    NotificationIngestFailed(String),
    /// Identification deadline expired.
    TimedOut,
    /// Invalid probe reply.
    MalformedResponse,
    /// Incompatible protocol observations.
    ConflictingEvidence,
    /// No supported decoder.
    Unsupported,
}

/// Preferences persist across individual attempts and explicit disconnects.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct LinkPreferences {
    /// Asynchronous persisted selection admission.
    pub selection: super::SavedSelection,
    /// Preference lookup and presentation scope.
    pub cockpit: super::CockpitSelection,
    /// Last saved peripheral, independent of the active selection.
    pub saved_identifier: Option<String>,
    /// User preference for automatic connection.
    pub auto_connect: bool,
    /// Whether this session may restore saved peripherals.
    pub permits_restoration: bool,
    /// Names keyed by normalized platform identifier.
    pub names: std::collections::BTreeMap<String, String>,
}

/// Selection and progress on the existing attempt owner.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct LinkView {
    /// An explicit disconnect or replacement takes precedence over automatic recovery.
    pub drain: Option<DrainAction>,
    /// Selected platform identity, including a queued saved-device request.
    pub platform_identifier: Option<String>,
    /// Current progress.
    pub stage: LinkStage,
    /// Picker metadata for the current target.
    pub label: Option<LinkLabel>,
    /// Detail accompanying the accepted transport observation.
    pub diagnostic: Option<LinkDiagnostic>,
    /// Restoration or an explicit action controls automatic pairing.
    pub auto_pair_allowed: bool,
    /// The most recent explicit picker action targeted an unavailable device.
    pub unavailable_selection: bool,
}

impl LinkView {
    /// Platform UUIDs and Bluetooth addresses can differ in casing.
    #[must_use]
    pub fn matches(&self, identifier: &str) -> bool {
        self.platform_identifier
            .as_deref()
            .is_some_and(|id| id.eq_ignore_ascii_case(identifier))
    }

    /// A scan refresh cannot restart an active connection.
    #[must_use]
    pub fn can_auto_pair(&self) -> bool {
        self.auto_pair_allowed
            && self.platform_identifier.is_none()
            && match self.stage {
                LinkStage::Starting | LinkStage::Scanning => true,
                _ => false,
            }
    }
}

/// What should happen after the current transport flushes its recording.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DrainAction {
    /// An explicit disconnect supersedes any previous replacement.
    Stop,
    /// Start the target admitted by the most recent selection.
    Replace,
}

/// Observations and explicit user intents.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LinkEvent {
    /// The old transport is being closed before a new selection can be used.
    Drain(DrainAction),
    /// Select a nearby or saved target.
    Select {
        /// Platform identifier of the requested peripheral.
        identifier: String,
    },
    /// A saved device requires discovery before a transport exists.
    QueueSaved {
        /// The platform device to discover.
        identifier: String,
        /// Monotonic time when the search starts.
        now: MonotonicTimestamp,
        /// Duration of this discovery window.
        timeout_ms: u64,
    },
    /// Retire a matching discovery timer, never a newer selection.
    CancelSaved(u64),
    /// Apply the Rust-issued expiry for the matching saved-device wait.
    SavedTimeout(u64),
    /// A supported candidate was observed or a selection was restored.
    Identify(String),
    /// Recovery timer scheduled for this target.
    Retry(super::ConnectionRetryToken),
    /// An explicit disconnect or manual capture released selection.
    Clear,
    /// Wait until both platform and persisted ride restoration finish.
    RestorationStarted,
    /// Restoration finished without an active peripheral.
    RestorationFinished,
    /// A transport refused to start.
    Refused,
    /// A fresh scan replaces the previous action error.
    ScanUpdated,
    /// Transport progress scoped to the original attempt.
    Progress {
        /// Generation captured before queueing the observation.
        generation: u64,
        /// Revision at the source, before native queue delivery.
        revision: u64,
        /// Original platform attempt, absent outside an active link.
        token: Option<ConnectionAttemptToken>,
        /// Observed transport progress.
        stage: LinkStage,
    },
}

/// Result of applying one observation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LinkEffect {
    /// Stale or duplicate input.
    Ignored,
    /// Render the new projection.
    Applied,
    /// A selected device did not resolve to a usable protocol.
    DisconnectUnidentified,
}

impl ConnectionAttemptLifecycle {
    /// Identifies a pending discovery even across repeated requests for the same address.
    #[must_use]
    pub const fn selection_revision(&self) -> u64 {
        self.selection_revision
    }

    /// The active target doubles as the discovery request, avoiding another copy.
    #[must_use]
    pub fn pending_saved_identifier(&self) -> Option<&str> {
        self.view
            .platform_identifier
            .as_deref()
            .filter(|_| self.saved_wait_deadline.is_some())
    }

    pub(super) fn invalidate_saved_wait(&mut self) {
        self.selection_revision = self.selection_revision.wrapping_add(1);
        self.saved_wait_deadline = None;
    }

    /// Deadline for the current saved-device discovery effect.
    #[must_use]
    pub const fn saved_wait_deadline(&self) -> Option<MonotonicTimestamp> {
        self.saved_wait_deadline
    }

    /// The current presentation, read together with the session snapshot.
    #[must_use]
    pub const fn link_view(&self) -> &LinkView {
        &self.view
    }

    /// Choose a saved peripheral only after restoration and a matching usable scan.
    #[must_use]
    pub fn automatic_target<'a>(&self, available: &'a [String]) -> Option<&'a str> {
        if !self.preferences.auto_connect || !self.view.can_auto_pair() {
            return None;
        }
        let saved = self.preferences.saved_identifier.as_deref()?;
        available
            .iter()
            .find(|id| id.eq_ignore_ascii_case(saved))
            .map(String::as_str)
    }

    #[must_use]
    /// Persistent selection and automatic connection preferences.
    pub fn preferences(&self) -> &LinkPreferences {
        &self.preferences
    }

    /// Apply an explicit preference or storage readback.
    pub fn preferences_mut(&mut self) -> &mut LinkPreferences {
        &mut self.preferences
    }

    #[must_use]
    /// Only a pending timer for this selection can be displayed.
    pub fn scheduled_retry(&self) -> Option<&super::ConnectionRetry> {
        self.pending_retry.as_ref().filter(|retry| {
            self.view.stage == LinkStage::Retrying && self.view.matches(retry.platform_identifier())
        })
    }

    /// Labels and diagnostics have the same generation fence as progress.
    pub fn observe_link(
        &mut self,
        event: LinkEvent,
        label: Option<LinkLabel>,
        diagnostic: Option<LinkDiagnostic>,
    ) -> LinkEffect {
        let effect = self.apply_link_event(event);
        if effect == LinkEffect::Applied {
            if let Some(mut label) = label {
                if let Some(previous) = &self.view.label {
                    label.title.clone_from(&previous.title);
                }
                self.view.label = Some(label);
            }
            if let Some(detail) = diagnostic {
                self.view.diagnostic = Some(detail);
            }
        }
        effect
    }

    /// Apply one event. This method never initiates transport or changes a ride.
    #[must_use]
    pub fn apply_link_event(&mut self, event: LinkEvent) -> LinkEffect {
        use LinkEffect::{Applied, Ignored};
        use LinkStage as S;
        match event {
            LinkEvent::QueueSaved {
                identifier,
                now,
                timeout_ms,
            } => return self.queue_saved(identifier, now, timeout_ms),
            LinkEvent::CancelSaved(revision) => {
                if self.saved_wait_deadline.is_none() || revision != self.selection_revision {
                    return Ignored;
                }
                self.invalidate_saved_wait();
            }
            LinkEvent::SavedTimeout(revision) => {
                if revision != self.selection_revision || self.saved_wait_deadline.is_none() {
                    return Ignored;
                }
                self.invalidate_saved_wait();
                self.view.stage = S::Failed;
                self.view.diagnostic = Some(LinkDiagnostic::ConnectFailed(
                    "Device is no longer available".into(),
                ));
            }
            LinkEvent::Drain(action) => {
                if action == DrainAction::Replace && self.view.platform_identifier.is_none() {
                    return Ignored;
                }
                self.view.drain = Some(action);
            }
            LinkEvent::Select { identifier } => return self.select_identifier(identifier),
            LinkEvent::Identify(id) => {
                if self.view.platform_identifier.is_some() {
                    return if self.view.matches(&id) {
                        Applied
                    } else {
                        Ignored
                    };
                }
                self.view.platform_identifier = Some(id);
                self.view.stage = S::Identified;
            }
            LinkEvent::Retry(token) => {
                if self.scheduled_retry().map(super::ConnectionRetry::token) != Some(token) {
                    return Ignored;
                }
            }
            LinkEvent::Clear => {
                self.invalidate_saved_wait();
                self.view = LinkView {
                    stage: S::Scanning,
                    ..LinkView::default()
                }
            }
            LinkEvent::RestorationStarted => self.view.auto_pair_allowed = false,
            LinkEvent::Refused => {
                self.invalidate_saved_wait();
                if self.view.platform_identifier.is_none() {
                    self.view.stage = S::Scanning;
                }
                self.view.auto_pair_allowed = false;
                self.view.unavailable_selection = true;
            }
            LinkEvent::ScanUpdated => self.view.unavailable_selection = false,
            LinkEvent::RestorationFinished => {
                self.view.auto_pair_allowed = self.preferences.permits_restoration;
            }
            LinkEvent::Progress {
                generation,
                revision,
                token,
                stage,
            } => {
                if generation != self.snapshot.generation
                    || revision != self.snapshot.revision
                    || token != self.snapshot.token
                {
                    return Ignored;
                }
                return self.observe_progress(stage);
            }
        }
        Applied
    }

    fn queue_saved(
        &mut self,
        identifier: String,
        now: MonotonicTimestamp,
        timeout_ms: u64,
    ) -> LinkEffect {
        if identifier.is_empty()
            || (self.view.platform_identifier.is_some() && !self.view.matches(&identifier))
            || self.snapshot.token.is_some()
            || self.saved_wait_deadline.is_some()
        {
            return LinkEffect::Ignored;
        }
        self.invalidate_saved_wait();
        self.saved_wait_deadline = Some(MonotonicTimestamp::new(
            now.get().saturating_add(timeout_ms),
        ));
        self.view.platform_identifier = Some(identifier);
        self.view.stage = LinkStage::Discovering;
        self.view.auto_pair_allowed = false;
        LinkEffect::Applied
    }

    fn select_identifier(&mut self, identifier: String) -> LinkEffect {
        let retryable = match self.view.stage {
            LinkStage::Identified | LinkStage::Failed => true,
            LinkStage::Capturing => self.intent != crate::DeviceConnectionIntent::RecordOnly,
            _ => false,
        };
        if identifier.is_empty() || (self.view.matches(&identifier) && !retryable) {
            return LinkEffect::Ignored;
        }
        self.invalidate_saved_wait();
        if self.pending_retry.take().is_some() {
            self.retry_attempt = 0;
            self.failed_attempt = None;
        }
        self.view.unavailable_selection = false;
        self.view.label = None;
        self.view.diagnostic = None;
        self.view.platform_identifier = Some(identifier);
        self.view.stage = LinkStage::Discovering;
        self.view.auto_pair_allowed = false;
        LinkEffect::Applied
    }

    fn observe_progress(&mut self, stage: LinkStage) -> LinkEffect {
        use LinkEffect::{Applied, DisconnectUnidentified, Ignored};
        use LinkStage as S;
        if self.view.drain.is_some() {
            return Ignored;
        }
        let selected = self.view.platform_identifier.is_some();
        let previous = self.view.stage;
        match stage {
            S::Starting | S::Scanning if selected => return Ignored,
            S::Discovering | S::Subscribing | S::Connecting | S::Failed
                if self.pending_retry.is_some() =>
            {
                return Ignored;
            }
            S::Unavailable | S::PermissionDenied => {
                self.invalidate_saved_wait();
                self.view.platform_identifier = None;
                self.view.label = None;
            }
            S::Failed if !selected => return Ignored,
            S::Capturing
                if selected && self.intent != crate::DeviceConnectionIntent::RecordOnly =>
            {
                self.view.stage = S::Failed;
                return DisconnectUnidentified;
            }
            S::Connecting | S::Discovering | S::Subscribing | S::Live => {
                if previous == S::Failed || (!selected && !self.view.auto_pair_allowed) {
                    return Ignored;
                }
                if let Some(token) = &self.snapshot.token {
                    if selected && !self.view.matches(token.platform_identifier()) {
                        return Ignored;
                    }
                    if stage == S::Live && !self.is_verified(token) {
                        return Ignored;
                    }
                    if previous == S::Live && stage != S::Live && self.is_verified(token) {
                        return Ignored;
                    }
                    if !selected {
                        self.view.platform_identifier =
                            Some(token.platform_identifier().to_owned());
                    }
                } else if stage == S::Live {
                    return Ignored;
                }
            }
            S::Identified | S::Retrying => return Ignored,
            S::Starting | S::Scanning | S::Failed | S::Capturing => {}
        }
        self.view.stage = stage;
        Applied
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn progress(owner: &ConnectionAttemptLifecycle, stage: LinkStage) -> LinkEvent {
        LinkEvent::Progress {
            generation: owner.snapshot.generation,
            revision: owner.snapshot.revision,
            token: owner.snapshot.token.clone(),
            stage,
        }
    }

    #[test]
    fn retiring_a_verified_link_keeps_its_failure_until_the_next_attempt() {
        let mut owner = ConnectionAttemptLifecycle::default();
        let token = owner.begin("board".into(), MonotonicTimestamp::new(0));
        assert!(owner.connected(&token));
        assert!(owner.finish_detection(&token, true));
        assert_eq!(
            owner.observe_link(
                progress(&owner, LinkStage::Failed),
                None,
                Some(LinkDiagnostic::MissingWriteChannel),
            ),
            LinkEffect::Applied
        );
        assert!(owner.transport_failed(&token));
        assert_eq!(owner.link_view().stage, LinkStage::Failed);
        assert_eq!(
            owner.link_view().diagnostic,
            Some(LinkDiagnostic::MissingWriteChannel)
        );
        let _ = owner.begin("board".into(), MonotonicTimestamp::new(1));
        assert_eq!(owner.link_view().diagnostic, None);
    }

    #[test]
    fn verified_link_survives_scanning_and_old_progress_without_screen_callbacks() {
        let mut owner = ConnectionAttemptLifecycle::default();
        let token = owner.begin("board".into(), MonotonicTimestamp::new(0));
        let late = progress(&owner, LinkStage::Failed);
        assert!(owner.connected(&token));
        assert!(owner.finish_detection(&token, true));
        assert_eq!(owner.link_view().stage, LinkStage::Live);
        for stage in [
            LinkStage::Scanning,
            LinkStage::Discovering,
            LinkStage::Subscribing,
        ] {
            assert_eq!(
                owner.apply_link_event(progress(&owner, stage)),
                LinkEffect::Ignored
            );
        }
        assert_eq!(owner.link_view().stage, LinkStage::Live);
        assert_eq!(owner.apply_link_event(late.clone()), LinkEffect::Ignored);
        assert_eq!(owner.link_view().stage, LinkStage::Live);
        owner.disconnect();
        assert_eq!(owner.apply_link_event(late), LinkEffect::Ignored);
        assert_eq!(owner.link_view().platform_identifier, None);
    }

    #[test]
    fn restoration_is_order_independent_and_disconnect_does_not_rearm_it() {
        let mut owner = ConnectionAttemptLifecycle::default();
        owner.preferences.saved_identifier = Some("ABC".into());
        owner.preferences.auto_connect = true;
        owner.preferences.permits_restoration = true;
        let nearby = vec!["abc".into()];
        assert_eq!(owner.automatic_target(&nearby), None);
        let _ = owner.apply_link_event(LinkEvent::RestorationFinished);
        assert_eq!(owner.automatic_target(&nearby), Some("abc"));
        let _ = owner.begin("abc".into(), MonotonicTimestamp::new(0));
        assert_eq!(owner.automatic_target(&nearby), None);
        owner.disconnect();
        assert_eq!(owner.automatic_target(&nearby), None);
    }

    #[test]
    fn delayed_discovery_timer_cannot_retire_a_replacement_or_live_link() {
        let mut owner = ConnectionAttemptLifecycle::default();
        let queue = || LinkEvent::QueueSaved {
            identifier: "board".into(),
            now: MonotonicTimestamp::new(1_000),
            timeout_ms: 10_000,
        };
        assert_eq!(owner.apply_link_event(queue()), LinkEffect::Applied);
        let old = owner.selection_revision();
        owner.disconnect();
        assert_eq!(owner.apply_link_event(queue()), LinkEffect::Applied);
        let current = owner.selection_revision();
        assert_eq!(
            owner.apply_link_event(LinkEvent::CancelSaved(old)),
            LinkEffect::Ignored
        );
        assert_eq!(owner.pending_saved_identifier(), Some("board"));
        let token = owner.begin("BOARD".into(), MonotonicTimestamp::new(0));
        assert_eq!(owner.pending_saved_identifier(), None);
        assert_eq!(
            owner.apply_link_event(LinkEvent::CancelSaved(current)),
            LinkEffect::Ignored
        );
        assert!(owner.connected(&token));
        assert!(owner.finish_detection(&token, true));
        assert_eq!(owner.apply_link_event(queue()), LinkEffect::Ignored);
        assert_eq!(owner.link_view().stage, LinkStage::Live);
    }

    #[test]
    fn saved_timeout_is_a_rust_owned_terminal_transition_and_stale_events_are_inert() {
        let mut owner = ConnectionAttemptLifecycle::default();
        let queue = LinkEvent::QueueSaved {
            identifier: "board".into(),
            now: MonotonicTimestamp::new(100),
            timeout_ms: 50,
        };
        assert_eq!(owner.apply_link_event(queue), LinkEffect::Applied);
        let revision = owner.selection_revision();
        assert_eq!(
            owner.saved_wait_deadline(),
            Some(MonotonicTimestamp::new(150))
        );
        assert_eq!(owner.pending_saved_identifier(), Some("board"));

        assert_eq!(
            owner.apply_link_event(LinkEvent::CancelSaved(revision)),
            LinkEffect::Applied
        );
        assert_eq!(owner.link_view().stage, LinkStage::Discovering);
        assert_eq!(
            owner.apply_link_event(LinkEvent::SavedTimeout(revision)),
            LinkEffect::Ignored
        );
        assert_eq!(owner.link_view().stage, LinkStage::Discovering);

        let next = LinkEvent::QueueSaved {
            identifier: "board".into(),
            now: MonotonicTimestamp::new(200),
            timeout_ms: 50,
        };
        assert_eq!(owner.apply_link_event(next), LinkEffect::Applied);
        let current = owner.selection_revision();
        assert_eq!(
            owner.apply_link_event(LinkEvent::SavedTimeout(revision)),
            LinkEffect::Ignored
        );
        assert_eq!(owner.pending_saved_identifier(), Some("board"));
        assert_eq!(
            owner.apply_link_event(LinkEvent::SavedTimeout(current)),
            LinkEffect::Applied
        );
        assert_eq!(owner.pending_saved_identifier(), None);
        assert_eq!(owner.link_view().stage, LinkStage::Failed);
        assert_eq!(
            owner.link_view().diagnostic,
            Some(LinkDiagnostic::ConnectFailed(
                "Device is no longer available".into()
            ))
        );
        assert_eq!(
            owner.apply_link_event(LinkEvent::SavedTimeout(current)),
            LinkEffect::Ignored
        );
    }

    #[test]
    fn switching_boards_retires_the_old_timer_before_transport_starts() {
        let mut owner = ConnectionAttemptLifecycle::default();
        let first = owner.begin("a".into(), MonotonicTimestamp::new(1));
        let crate::ConnectionRetryDecision::Scheduled(timer) =
            owner.request_retry(&first, MonotonicTimestamp::new(2), 500)
        else {
            panic!("expected retry")
        };
        assert_eq!(
            owner.apply_link_event(LinkEvent::Select {
                identifier: "b".into()
            }),
            LinkEffect::Applied
        );
        assert_eq!(
            owner.apply_link_event(LinkEvent::Retry(timer.token())),
            LinkEffect::Ignored
        );
        assert!(owner.admit_retry(timer.token(), timer.deadline()).is_none());
        assert!(owner.link_view().matches("b"));
    }

    #[test]
    fn established_board_recovers_without_screen_callbacks() {
        let mut owner = ConnectionAttemptLifecycle::default();
        let first = owner.begin("board".into(), MonotonicTimestamp::new(1));
        assert!(owner.connected(&first));
        assert!(owner.finish_detection(&first, true));
        let stale = progress(&owner, LinkStage::Failed);
        assert!(owner.transport_failed(&first));
        let crate::ConnectionRetryDecision::Scheduled(timer) =
            owner.request_retry(&first, MonotonicTimestamp::new(100), 500)
        else {
            panic!("verified connection must recover")
        };
        assert_eq!(owner.link_view().stage, LinkStage::Retrying);
        let second = owner.admit_retry(timer.token(), timer.deadline()).unwrap();
        assert!(owner.connected(&second));
        assert!(owner.finish_detection(&second, true));
        assert_eq!(owner.apply_link_event(stale), LinkEffect::Ignored);
        assert!(!owner.transport_failed(&first));
        assert!(owner.is_verified(&second));
        assert_eq!(owner.link_view().stage, LinkStage::Live);
    }

    #[test]
    fn native_errors_cannot_restart_a_verified_board() {
        let mut owner = ConnectionAttemptLifecycle::default();
        let t = owner.begin("board".into(), MonotonicTimestamp::new(1));
        assert!(owner.connected(&t));
        assert!(owner.finish_detection(&t, true));
        let duplicate = LinkEvent::Select {
            identifier: "BOARD".into(),
        };
        assert_eq!(owner.apply_link_event(duplicate), LinkEffect::Ignored);
        assert_eq!(owner.link_view().stage, LinkStage::Live);
        assert!(owner.is_verified(&t));
    }

    #[test]
    fn duplicate_selection_and_late_live_cannot_start_a_new_connection() {
        let mut owner = ConnectionAttemptLifecycle::default();
        let select = |id: &str| LinkEvent::Select {
            identifier: id.into(),
        };
        assert_eq!(owner.apply_link_event(select("ABC")), LinkEffect::Applied);
        assert_eq!(owner.apply_link_event(select("abc")), LinkEffect::Ignored);
        assert_eq!(
            owner.apply_link_event(progress(&owner, LinkStage::Live)),
            LinkEffect::Ignored
        );
        assert_eq!(
            owner.apply_link_event(LinkEvent::Clear),
            LinkEffect::Applied
        );
        assert!(!owner.link_view().can_auto_pair());
        assert_eq!(
            owner.apply_link_event(progress(&owner, LinkStage::Live)),
            LinkEffect::Ignored
        );
    }
}
