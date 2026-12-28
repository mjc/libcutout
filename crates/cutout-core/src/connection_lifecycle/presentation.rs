//! Presentation is a projection of the existing connection lifecycle. The
//! selected identifier may precede native discovery or survive a lost link.
use super::{ConnectionAttemptLifecycle, ConnectionAttemptToken};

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

/// Selection and progress on the existing attempt owner.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct LinkView {
    /// Selected platform identity, including a queued saved-device request.
    pub platform_identifier: Option<String>,
    /// Current progress.
    pub stage: LinkStage,
    /// Restoration or an explicit action controls automatic pairing.
    pub auto_pair_allowed: bool,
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
            && matches!(self.stage, LinkStage::Starting | LinkStage::Scanning)
    }
}

/// Observations and explicit user intents. Native labels stay with the renderer.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LinkEvent {
    /// Select a nearby or saved target.
    Select {
        /// Platform identifier of the requested peripheral.
        identifier: String,
        /// Explicit recovery of a previously rejected request.
        allow_repeat: bool,
    },
    /// A supported candidate was observed or a selection was restored.
    Identify(String),
    /// Recovery timer scheduled for this target.
    Retry(String),
    /// An explicit disconnect or manual capture released selection.
    Clear,
    /// Startup restoration policy changed.
    AutoPair(bool),
    /// Transport progress scoped to the original attempt.
    Progress {
        /// Generation captured before queueing the observation.
        generation: u64,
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
    /// The current presentation, read together with the session snapshot.
    #[must_use]
    pub const fn link_view(&self) -> &LinkView {
        &self.view
    }

    /// Apply one event. This method never initiates transport or changes a ride.
    #[must_use]
    pub fn apply_link_event(&mut self, event: LinkEvent) -> LinkEffect {
        use LinkEffect::{Applied, Ignored};
        use LinkStage as S;
        match event {
            LinkEvent::Select {
                identifier,
                allow_repeat,
            } => {
                if identifier.is_empty()
                    || (!allow_repeat
                        && self.view.matches(&identifier)
                        && !matches!(self.view.stage, S::Identified | S::Failed))
                {
                    return Ignored;
                }
                self.view.platform_identifier = Some(identifier);
                self.view.stage = S::Discovering;
                self.view.auto_pair_allowed = true;
            }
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
            LinkEvent::Retry(id) => {
                if !self.view.matches(&id)
                    || self.snapshot.generation != 0 && self.pending_retry.is_none()
                {
                    return Ignored;
                }
                self.view.stage = S::Retrying;
            }
            LinkEvent::Clear => {
                self.view = LinkView {
                    stage: S::Scanning,
                    ..LinkView::default()
                }
            }
            LinkEvent::AutoPair(allowed) => self.view.auto_pair_allowed = allowed,
            LinkEvent::Progress {
                generation,
                token,
                stage,
            } => {
                if generation != self.snapshot.generation || token != self.snapshot.token {
                    return Ignored;
                }
                return self.observe_progress(stage);
            }
        }
        Applied
    }

    fn observe_progress(&mut self, stage: LinkStage) -> LinkEffect {
        use LinkEffect::{Applied, DisconnectUnidentified, Ignored};
        use LinkStage as S;
        let selected = self.view.platform_identifier.is_some();
        let previous = self.view.stage;
        match stage {
            S::Starting | S::Scanning if selected => return Ignored,
            S::Unavailable | S::PermissionDenied => self.view.platform_identifier = None,
            S::Failed if !selected => return Ignored,
            S::Capturing if selected => {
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
    use crate::MonotonicTimestamp;

    fn progress(owner: &ConnectionAttemptLifecycle, stage: LinkStage) -> LinkEvent {
        LinkEvent::Progress {
            generation: owner.snapshot.generation,
            token: owner.snapshot.token.clone(),
            stage,
        }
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
        owner.disconnect();
        assert_eq!(owner.apply_link_event(late), LinkEffect::Ignored);
        assert_eq!(owner.link_view().platform_identifier, None);
    }

    #[test]
    fn duplicate_selection_and_late_live_cannot_start_a_new_connection() {
        let mut owner = ConnectionAttemptLifecycle::default();
        let select = |id: &str| LinkEvent::Select {
            identifier: id.into(),
            allow_repeat: false,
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
