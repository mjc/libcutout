//! Typed native work decisions for Rust-owned startup ride restoration.

use cutout_core::{RideRestorationEffect, RideRestorationPhase};

use crate::CutoutSessionStateHandle;

/// Work approved by the Rust startup restoration state machine.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileRideRestorationEffectDto {
    /// Ignore a callback that no longer belongs to startup restoration.
    Ignore,
    /// Wait for the asynchronous marker read or retry.
    AwaitMarker,
    /// Restore a Bluetooth-selected device in native presentation.
    RestoreDevice { platform_identifier: String },
    /// Wait for a snapshot associated with the selected device.
    AwaitSnapshot { platform_identifier: String },
    /// Start native persisted ride recovery with these values.
    RecoverRide {
        restored_platform_identifier: Option<String>,
        persisted_marker: Option<Vec<u8>>,
    },
    /// Finish startup restoration without a persisted ride.
    Finished,
}

impl From<RideRestorationEffect> for MobileRideRestorationEffectDto {
    fn from(effect: RideRestorationEffect) -> Self {
        match effect {
            RideRestorationEffect::Ignore => Self::Ignore,
            RideRestorationEffect::AwaitMarker => Self::AwaitMarker,
            RideRestorationEffect::RestoreDevice {
                platform_identifier,
            } => Self::RestoreDevice {
                platform_identifier,
            },
            RideRestorationEffect::AwaitSnapshot {
                platform_identifier,
            } => Self::AwaitSnapshot {
                platform_identifier,
            },
            RideRestorationEffect::RecoverRide {
                restored_platform_identifier,
                persisted_marker,
            } => Self::RecoverRide {
                restored_platform_identifier,
                persisted_marker,
            },
            RideRestorationEffect::Finished => Self::Finished,
        }
    }
}

#[uniffi::export]
impl CutoutSessionStateHandle {
    /// Begins startup restoration on the current session root.
    pub fn start_ride_restoration(&self, marker_load_pending: bool, marker: Option<Vec<u8>>) {
        let mut inner = self.lock_inner();
        inner.restoration_mut().start(marker_load_pending, marker);
        inner.observe_link(cutout_core::LinkEvent::RestorationStarted, None, None);
    }

    /// Applies the result of the asynchronous durable marker read.
    pub fn complete_ride_restoration_marker_load(
        &self,
        marker: Option<Vec<u8>>,
    ) -> MobileRideRestorationEffectDto {
        let mut inner = self.lock_inner();
        let pending_identifier = inner
            .session_state()
            .connection
            .restoration
            .pending_platform_identifier()
            .map(str::to_owned);
        let marker_matches = match (marker.as_ref(), pending_identifier.as_deref()) {
            (Some(marker), Some(identifier)) => Some(
                Self::ride_session_marker_matches_platform_identifier(marker.clone(), identifier)
                    .unwrap_or(false),
            ),
            _ => None,
        };
        let effect: MobileRideRestorationEffectDto = inner
            .restoration_mut()
            .marker_loaded(marker, marker_matches)
            .into();
        finish_link_restoration_if_ready(&mut inner, &effect);
        effect
    }

    /// Records marker read failure without dropping a concurrent Bluetooth callback.
    pub fn fail_ride_restoration_marker_load(&self) -> MobileRideRestorationEffectDto {
        self.lock_inner().restoration_mut().marker_failed().into()
    }

    /// Restarts a marker read after a failed startup load.
    pub fn retry_ride_restoration_marker_load(&self) -> bool {
        self.lock_inner().restoration_mut().retry_marker_load()
    }

    /// Processes the Bluetooth startup restoration callback.
    pub fn resolve_ride_restoration_bluetooth(
        &self,
        platform_identifier: Option<String>,
    ) -> MobileRideRestorationEffectDto {
        let mut inner = self.lock_inner();
        let marker = inner
            .session_state()
            .connection
            .restoration
            .marker()
            .map(<[u8]>::to_vec);
        let marker_matches = match (marker.as_ref(), platform_identifier.as_deref()) {
            (Some(marker), Some(identifier)) => Some(
                Self::ride_session_marker_matches_platform_identifier(marker.clone(), identifier)
                    .unwrap_or(false),
            ),
            _ => None,
        };
        let effect: MobileRideRestorationEffectDto = inner
            .restoration_mut()
            .bluetooth_resolved(platform_identifier, marker_matches)
            .into();
        finish_link_restoration_if_ready(&mut inner, &effect);
        effect
    }

    /// Retires startup restoration after a native user action supersedes it.
    pub fn retire_ride_restoration(&self) {
        self.lock_inner().restoration_mut().retire();
    }

    /// None allows live updates. A pending restoration may issue exactly one recovery effect.
    pub fn poll_ride_restoration(
        &self,
        has_snapshot: bool,
    ) -> Option<MobileRideRestorationEffectDto> {
        let mut inner = self.lock_inner();
        let state = inner.restoration_mut();
        if !state.wait_for_recovery() {
            return None;
        }
        Some(if has_snapshot {
            state.snapshot_available().into()
        } else {
            MobileRideRestorationEffectDto::Ignore
        })
    }

    /// A retired recovery cannot rearm automatic pairing.
    pub fn finish_ride_restoration_recovery(&self) -> bool {
        let mut inner = self.lock_inner();
        if !inner.restoration_mut().recovery_finished() {
            return false;
        }
        inner.observe_link(cutout_core::LinkEvent::RestorationFinished, None, None);
        true
    }

    pub fn ride_restoration_marker_read_failed(&self) -> bool {
        match self
            .lock_inner()
            .session_state()
            .connection
            .restoration
            .phase()
        {
            RideRestorationPhase::MarkerReadFailed => true,
            _ => false,
        }
    }
}

fn finish_link_restoration_if_ready(
    inner: &mut crate::MobileSessionState,
    effect: &MobileRideRestorationEffectDto,
) {
    if let MobileRideRestorationEffectDto::Finished = effect {
        inner.observe_link(cutout_core::LinkEvent::RestorationFinished, None, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn empty_bluetooth_result_before_marker_rearms_saved_target_once() {
        let handle = CutoutSessionStateHandle::new();
        handle.configure_link(true, true);
        handle.set_saved_link(Some("board".into()));
        handle.start_ride_restoration(true, None);
        assert_eq!(
            handle.resolve_ride_restoration_bluetooth(None),
            MobileRideRestorationEffectDto::AwaitMarker
        );
        assert_eq!(
            handle.complete_ride_restoration_marker_load(None),
            MobileRideRestorationEffectDto::Finished
        );
        assert_eq!(handle.poll_ride_restoration(false), None);
        assert!(handle.link_view().can_auto_pair);
        handle.disconnect_connection_attempt();
        assert!(!handle.finish_ride_restoration_recovery());
        assert!(!handle.link_view().can_auto_pair);
    }
}
