//! Startup ride restoration decisions shared by native clients.

/// Current phase of startup ride restoration.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub enum RideRestorationPhase {
    /// Startup restoration has not begun, or has finished.
    #[default]
    Complete,
    /// Waiting for the Bluetooth restoration callback and durable marker read.
    AwaitingBluetooth,
    /// A restored device is known and its ride snapshot may still arrive.
    AwaitingSnapshot {
        /// Platform identifier delivered by Bluetooth.
        platform_identifier: String,
    },
    /// Recovery is running in the native live activity coordinator.
    Recovering,
    /// The marker read failed; a later retry can resume startup restoration.
    MarkerReadFailed,
}

/// Native work approved by the ride restoration state machine.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RideRestorationEffect {
    /// Ignore a callback that no longer belongs to startup restoration.
    Ignore,
    /// Wait for the durable marker read to finish.
    AwaitMarker,
    /// Restore the selected device identity in native presentation.
    RestoreDevice {
        /// Platform identifier delivered by Bluetooth.
        platform_identifier: String,
    },
    /// Wait for the live activity snapshot associated with this device.
    AwaitSnapshot {
        /// Platform identifier delivered by Bluetooth.
        platform_identifier: String,
    },
    /// Recover a persisted ride using the supplied device identity and marker.
    RecoverRide {
        /// Restored peripheral, when one was returned.
        restored_platform_identifier: Option<String>,
        /// Opaque persisted ride marker for the recovery coordinator.
        persisted_marker: Option<Vec<u8>>,
    },
    /// Startup restoration finished without a persisted ride.
    Finished,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct BluetoothResult {
    // A callback with no peripheral is still a completed callback.
    identifier: Option<String>,
}

/// Owns startup Bluetooth and ride restoration policy for one session.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RideRestoration {
    phase: RideRestorationPhase,
    marker_load_pending: bool,
    marker: Option<Vec<u8>>,
    bluetooth: Option<BluetoothResult>,
}

impl RideRestoration {
    /// Begins startup restoration with the current marker read status.
    pub fn start(&mut self, marker_load_pending: bool, marker: Option<Vec<u8>>) {
        self.phase = RideRestorationPhase::AwaitingBluetooth;
        self.marker_load_pending = marker_load_pending;
        self.marker = marker;
        self.bluetooth = None;
    }

    /// Returns the platform identifier waiting for marker matching, if any.
    #[must_use]
    pub fn pending_platform_identifier(&self) -> Option<&str> {
        self.bluetooth.as_ref()?.identifier.as_deref()
    }

    /// Returns the retained opaque marker bytes, if the startup read found one.
    #[must_use]
    pub fn marker(&self) -> Option<&[u8]> {
        self.marker.as_deref()
    }

    /// Records a successful marker read and resumes a deferred Bluetooth callback.
    pub fn marker_loaded(
        &mut self,
        marker: Option<Vec<u8>>,
        pending_marker_matches: Option<bool>,
    ) -> RideRestorationEffect {
        if self.phase != RideRestorationPhase::AwaitingBluetooth
            && self.phase != RideRestorationPhase::MarkerReadFailed
        {
            return RideRestorationEffect::Ignore;
        }
        self.marker_load_pending = false;
        self.marker = marker;
        self.phase = RideRestorationPhase::AwaitingBluetooth;
        let Some(result) = self.bluetooth.take() else {
            return RideRestorationEffect::AwaitMarker;
        };
        self.resolve_bluetooth(result.identifier, pending_marker_matches)
    }

    /// Records a failed marker read while retaining any Bluetooth callback for retry.
    pub fn marker_failed(&mut self) -> RideRestorationEffect {
        if self.phase != RideRestorationPhase::AwaitingBluetooth {
            return RideRestorationEffect::Ignore;
        }
        self.marker_load_pending = false;
        self.phase = RideRestorationPhase::MarkerReadFailed;
        RideRestorationEffect::AwaitMarker
    }

    /// Restarts marker loading after a previous read failure.
    pub fn retry_marker_load(&mut self) -> bool {
        if self.phase != RideRestorationPhase::MarkerReadFailed {
            return false;
        }
        self.phase = RideRestorationPhase::AwaitingBluetooth;
        self.marker_load_pending = true;
        true
    }

    /// Processes the Bluetooth restoration result after native marker matching.
    pub fn bluetooth_resolved(
        &mut self,
        platform_identifier: Option<String>,
        marker_matches: Option<bool>,
    ) -> RideRestorationEffect {
        if self.phase == RideRestorationPhase::MarkerReadFailed {
            self.bluetooth = Some(BluetoothResult {
                identifier: platform_identifier,
            });
            return RideRestorationEffect::AwaitMarker;
        }
        if self.phase != RideRestorationPhase::AwaitingBluetooth {
            return RideRestorationEffect::Ignore;
        }
        if self.marker_load_pending {
            self.bluetooth = Some(BluetoothResult {
                identifier: platform_identifier,
            });
            return RideRestorationEffect::AwaitMarker;
        }
        self.resolve_bluetooth(platform_identifier, marker_matches)
    }

    /// Retires startup callbacks after a native user action supersedes restoration.
    pub fn retire(&mut self) {
        self.phase = RideRestorationPhase::Complete;
        self.marker_load_pending = false;
        self.marker = None;
        self.bluetooth = None;
    }

    /// Returns whether ride presentation must wait for startup restoration.
    #[must_use]
    pub fn wait_for_recovery(&self) -> bool {
        self.phase != RideRestorationPhase::Complete
    }

    /// Approves native persisted ride recovery after a matching snapshot arrives.
    pub fn snapshot_available(&mut self) -> RideRestorationEffect {
        let RideRestorationPhase::AwaitingSnapshot {
            platform_identifier,
        } = &self.phase
        else {
            return RideRestorationEffect::Ignore;
        };
        let effect = RideRestorationEffect::RecoverRide {
            restored_platform_identifier: Some(platform_identifier.clone()),
            persisted_marker: self.marker.clone(),
        };
        self.phase = RideRestorationPhase::Recovering;
        effect
    }

    /// Marks native ride recovery as finished and returns the state to idle.
    pub fn recovery_finished(&mut self) -> bool {
        if self.phase != RideRestorationPhase::Recovering {
            return false;
        }
        self.retire();
        true
    }

    /// Exposes the current phase for focused state assertions.
    #[must_use]
    pub fn phase(&self) -> &RideRestorationPhase {
        &self.phase
    }

    fn resolve_bluetooth(
        &mut self,
        platform_identifier: Option<String>,
        marker_matches: Option<bool>,
    ) -> RideRestorationEffect {
        let Some(identifier) = platform_identifier else {
            if self.marker.is_some() {
                self.phase = RideRestorationPhase::Recovering;
                return RideRestorationEffect::RecoverRide {
                    restored_platform_identifier: None,
                    persisted_marker: self.marker.clone(),
                };
            }
            self.phase = RideRestorationPhase::Complete;
            return RideRestorationEffect::Finished;
        };

        if self.marker.is_none() {
            self.phase = RideRestorationPhase::Complete;
            return RideRestorationEffect::RestoreDevice {
                platform_identifier: identifier,
            };
        }
        if marker_matches == Some(false) {
            self.phase = RideRestorationPhase::Recovering;
            return RideRestorationEffect::RecoverRide {
                restored_platform_identifier: Some(identifier),
                persisted_marker: self.marker.clone(),
            };
        }
        self.phase = RideRestorationPhase::AwaitingSnapshot {
            platform_identifier: identifier.clone(),
        };
        RideRestorationEffect::AwaitSnapshot {
            platform_identifier: identifier,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{RideRestoration, RideRestorationEffect, RideRestorationPhase};

    #[test]
    fn defers_bluetooth_until_marker_read_then_uses_rust_decision() {
        let mut restoration = RideRestoration::default();
        restoration.start(true, None);

        assert_eq!(
            restoration.bluetooth_resolved(Some("board-1".into()), None),
            RideRestorationEffect::AwaitMarker
        );
        assert_eq!(restoration.pending_platform_identifier(), Some("board-1"));
        assert_eq!(
            restoration.marker_loaded(Some(vec![1, 2]), Some(true)),
            RideRestorationEffect::AwaitSnapshot {
                platform_identifier: "board-1".into()
            }
        );
        assert_eq!(
            restoration.phase(),
            &RideRestorationPhase::AwaitingSnapshot {
                platform_identifier: "board-1".into()
            }
        );
    }

    #[test]
    fn failed_marker_read_can_be_retried_without_losing_bluetooth_result() {
        let mut restoration = RideRestoration::default();
        restoration.start(true, None);
        assert_eq!(
            restoration.marker_failed(),
            RideRestorationEffect::AwaitMarker
        );
        assert_eq!(
            restoration.bluetooth_resolved(Some("board-1".into()), None),
            RideRestorationEffect::AwaitMarker
        );
        assert!(restoration.retry_marker_load());
        assert_eq!(
            restoration.marker_loaded(None, None),
            RideRestorationEffect::RestoreDevice {
                platform_identifier: "board-1".into()
            }
        );
    }

    #[test]
    fn marker_mismatch_recovers_and_missing_marker_restores_device_only() {
        let mut restoration = RideRestoration::default();
        restoration.start(false, Some(vec![7]));
        assert_eq!(
            restoration.bluetooth_resolved(Some("board-1".into()), Some(false)),
            RideRestorationEffect::RecoverRide {
                restored_platform_identifier: Some("board-1".into()),
                persisted_marker: Some(vec![7])
            }
        );

        restoration.start(false, None);
        assert_eq!(
            restoration.bluetooth_resolved(Some("board-2".into()), None),
            RideRestorationEffect::RestoreDevice {
                platform_identifier: "board-2".into()
            }
        );
    }

    #[test]
    fn bluetooth_finished_without_a_peripheral_before_storage_responds() {
        let mut state = RideRestoration::default();
        state.start(true, None);
        assert_eq!(
            state.bluetooth_resolved(None, None),
            RideRestorationEffect::AwaitMarker
        );
        assert_eq!(
            state.marker_loaded(None, None),
            RideRestorationEffect::Finished
        );
        assert!(!state.wait_for_recovery());
    }

    #[test]
    fn reading_the_gate_does_not_consume_the_first_ride_snapshot() {
        let mut state = RideRestoration::default();
        state.start(false, Some(vec![1]));
        state.bluetooth_resolved(Some("board".into()), Some(true));
        assert!(state.wait_for_recovery());
        assert!(matches!(
            state.snapshot_available(),
            RideRestorationEffect::RecoverRide { .. }
        ));
        assert_eq!(state.snapshot_available(), RideRestorationEffect::Ignore);
    }

    #[test]
    fn no_device_with_marker_requests_ride_recovery() {
        let mut restoration = RideRestoration::default();
        restoration.start(false, Some(vec![9]));
        assert_eq!(
            restoration.bluetooth_resolved(None, None),
            RideRestorationEffect::RecoverRide {
                restored_platform_identifier: None,
                persisted_marker: Some(vec![9])
            }
        );
    }
}
