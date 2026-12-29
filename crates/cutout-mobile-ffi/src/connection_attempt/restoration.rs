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

impl CutoutSessionStateHandle {
    /// Begins startup restoration on the current session root.
    pub fn start_ride_restoration(&self, marker_load_pending: bool, marker: Option<Vec<u8>>) {
        self.lock_inner()
            .restoration_mut()
            .start(marker_load_pending, marker);
        let _ = self.apply_link_event(super::MobileLinkEventDto::RestorationStarted);
    }

    /// Applies the result of the asynchronous durable marker read.
    pub fn complete_ride_restoration_marker_load(
        &self,
        marker: Option<Vec<u8>>,
    ) -> MobileRideRestorationEffectDto {
        let pending_identifier = self
            .lock_inner()
            .session_state()
            .connection
            .restoration
            .pending_platform_identifier()
            .map(str::to_owned);
        let marker_matches = match (marker.as_ref(), pending_identifier.as_deref()) {
            (Some(marker), Some(identifier)) => Some(
                self.ride_session_marker_matches_platform_identifier(marker.clone(), identifier)
                    .unwrap_or(false),
            ),
            _ => None,
        };
        let effect: MobileRideRestorationEffectDto = self
            .lock_inner()
            .restoration_mut()
            .marker_loaded(marker, marker_matches)
            .into();
        self.finish_link_restoration_if_ready(&effect);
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
        let marker = self
            .lock_inner()
            .session_state()
            .connection
            .restoration
            .marker()
            .map(<[u8]>::to_vec);
        let marker_matches = match (marker.as_ref(), platform_identifier.as_deref()) {
            (Some(marker), Some(identifier)) => Some(
                self.ride_session_marker_matches_platform_identifier(marker.clone(), identifier)
                    .unwrap_or(false),
            ),
            _ => None,
        };
        let effect: MobileRideRestorationEffectDto = self
            .lock_inner()
            .restoration_mut()
            .bluetooth_resolved(platform_identifier, marker_matches)
            .into();
        self.finish_link_restoration_if_ready(&effect);
        effect
    }

    /// Retires startup restoration after a native user action supersedes it.
    pub fn retire_ride_restoration(&self) {
        self.lock_inner().restoration_mut().retire();
    }

    /// Returns whether startup recovery should block live ride presentation.
    pub fn ride_restoration_wait_for_recovery(&self, has_snapshot: bool) -> bool {
        self.lock_inner()
            .restoration_mut()
            .wait_for_recovery(has_snapshot)
    }

    /// Approves native ride recovery after a matching activity snapshot arrives.
    pub fn ride_restoration_snapshot_available(&self) -> MobileRideRestorationEffectDto {
        self.lock_inner()
            .restoration_mut()
            .snapshot_available()
            .into()
    }

    /// Marks asynchronous native ride recovery as finished.
    pub fn finish_ride_restoration_recovery(&self) {
        self.lock_inner().restoration_mut().recovery_finished();
        let _ = self.apply_link_event(super::MobileLinkEventDto::RestorationFinished);
    }

    /// Returns whether marker retry is currently available.
    pub fn ride_restoration_marker_read_failed(&self) -> bool {
        match self
            .lock_inner()
            .session_state()
            .connection
            .restoration
            .phase()
        {
            RideRestorationPhase::MarkerReadFailed => true,
            RideRestorationPhase::Complete
            | RideRestorationPhase::AwaitingBluetooth
            | RideRestorationPhase::AwaitingSnapshot { .. }
            | RideRestorationPhase::Recovering => false,
        }
    }

    fn finish_link_restoration_if_ready(&self, effect: &MobileRideRestorationEffectDto) {
        match effect {
            MobileRideRestorationEffectDto::RestoreDevice { .. }
            | MobileRideRestorationEffectDto::Finished => {
                let _ = self.apply_link_event(super::MobileLinkEventDto::RestorationFinished);
            }
            MobileRideRestorationEffectDto::Ignore
            | MobileRideRestorationEffectDto::AwaitMarker
            | MobileRideRestorationEffectDto::AwaitSnapshot { .. }
            | MobileRideRestorationEffectDto::RecoverRide { .. } => {}
        }
    }
}
