use std::sync::{Arc, Mutex, PoisonError};

use uuid::Uuid;

use crate::{
    CutoutSessionStateHandle, MobileMapCoordinateDto, MobilePhoneLocationSampleDto,
    MobileRideMapCore, MobileRideMapCoreInner, RideDatabaseHandle, ride_maps,
};

/// One unsaved location suggested while the wheel or phone is charging during an open ride.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct MobileChargingStopPromptDto {
    /// Canonical recording identity.
    pub ride_id: String,
    /// GPS coordinate at charging detection.
    pub coordinate: MobileMapCoordinateDto,
}

/// Current native clock, location and presentation availability; device truth stays in Rust.
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct MobileChargingStopContextDto {
    /// Latest phone location, with original timestamp and accuracy.
    pub location: Option<MobilePhoneLocationSampleDto>,
    /// Current session monotonic clock.
    pub now_ms: u64,
    /// Current Unix wall time for GPS freshness.
    pub now_unix_seconds: f64,
    /// Whether native UI can currently show a prompt without replacing another editor.
    pub can_present: bool,
    /// Current iOS battery state is charging or full on external power.
    pub phone_connected_to_power: bool,
}

/// A suggestion or the portable policy's reason for suppressing it.
#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
pub enum MobileChargingStopDecisionDto {
    /// Offer the normal spot editor; nothing has been saved.
    Offer { prompt: MobileChargingStopPromptDto },
    /// No open ride, or the wheel trigger has no verified associated connection.
    NoAssociatedRide,
    /// Recording has ended.
    RideEnded,
    /// Current resolved wheel state does not establish charging.
    NotCharging,
    /// Telemetry is missing, future-dated or expired.
    StaleTelemetry,
    /// GPS is absent, stale, invalid or too imprecise.
    LocationUnavailable,
    /// Already prompted within a mile during this ride.
    NearbyPrompt,
    /// Native presentation is currently unavailable.
    PresentationUnavailable,
}

impl From<ride_maps::ChargingStopDecision> for MobileChargingStopDecisionDto {
    fn from(decision: ride_maps::ChargingStopDecision) -> Self {
        use ride_maps::ChargingStopSuppression as Reason;
        match decision {
            ride_maps::ChargingStopDecision::Offer(prompt) => Self::Offer {
                prompt: prompt.into(),
            },
            ride_maps::ChargingStopDecision::Suppressed(reason) => match reason {
                Reason::NoAssociatedRide => Self::NoAssociatedRide,
                Reason::RideEnded => Self::RideEnded,
                Reason::NotCharging => Self::NotCharging,
                Reason::StaleTelemetry => Self::StaleTelemetry,
                Reason::LocationUnavailable => Self::LocationUnavailable,
                Reason::NearbyPrompt => Self::NearbyPrompt,
                Reason::PresentationUnavailable => Self::PresentationUnavailable,
            },
        }
    }
}

impl From<ride_maps::ChargingStopPrompt> for MobileChargingStopPromptDto {
    fn from(prompt: ride_maps::ChargingStopPrompt) -> Self {
        Self {
            ride_id: prompt.ride_id.to_string(),
            coordinate: MobileMapCoordinateDto {
                latitude_degrees: prompt.coordinate.latitude_degrees(),
                longitude_degrees: prompt.coordinate.longitude_degrees(),
            },
        }
    }
}

/// Rust-owned per-ride, per-location charging-stop admission and suppression history.
#[derive(Debug, uniffi::Object)]
pub struct MobileChargingStopPrompts {
    state: Mutex<cutout_application::charging::stop_prompt::ChargingStopPromptService>,
    database: Option<Arc<RideDatabaseHandle>>,
    operation: Mutex<()>,
}

#[uniffi::export(async_runtime = "tokio")]
impl MobileChargingStopPrompts {
    /// Creates a Rust-owned suppression-history service.
    #[uniffi::constructor]
    #[must_use]
    pub fn new(database: Option<Arc<RideDatabaseHandle>>) -> Self {
        Self {
            state: Mutex::new(
                cutout_application::charging::stop_prompt::ChargingStopPromptService::default(),
            ),
            database,
            operation: Mutex::new(()),
        }
    }

    /// Acknowledges actual native presentation in the Rust-owned history.
    /// Invalid or retired prompt identities cannot consume a location.
    #[must_use]
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI owns prompt records at the presentation boundary"
    )]
    pub async fn presented(self: Arc<Self>, prompt: MobileChargingStopPromptDto) -> bool {
        let Ok(coordinate) = ride_maps::Coordinate::from_degrees(
            prompt.coordinate.latitude_degrees,
            prompt.coordinate.longitude_degrees,
        ) else {
            return false;
        };
        let prompt = ride_maps::ChargingStopPrompt {
            ride_id: match Uuid::parse_str(&prompt.ride_id) {
                Ok(ride_id) => ride_id,
                Err(_) => return false,
            },
            coordinate,
        };
        let ride_id = prompt.ride_id.to_string();
        let latitude_fixed = prompt.coordinate.latitude().as_i32();
        let longitude_fixed = prompt.coordinate.longitude().as_i32();
        let database = self
            .database
            .as_ref()
            .map(|database| database.inner.clone());
        let this = Arc::clone(&self);
        tokio::task::spawn_blocking(move || {
            let _operation = this
                .operation
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let accepted = this
                .state
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .presented(prompt);
            if !accepted {
                return false;
            }
            let Some(database) = database else {
                return true;
            };
            database
                .save_charging_stop_prompt_location(&ride_id, latitude_fixed, longitude_fixed)
                .is_ok()
        })
        .await
        .unwrap_or(false)
    }

    /// Accepting or dismissing never clears this ride's prompted areas.
    pub fn dismiss(&self) {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .dismiss();
    }
}

#[uniffi::export(async_runtime = "tokio")]
impl MobileChargingStopPrompts {
    /// Reads authoritative connection and recording facts away from the native UI thread.
    pub async fn observe(
        self: Arc<Self>,
        ride: Arc<MobileRideMapCore>,
        session: Arc<CutoutSessionStateHandle>,
        context: MobileChargingStopContextDto,
    ) -> MobileChargingStopDecisionDto {
        let database = self
            .database
            .as_ref()
            .map(|database| database.inner.clone());
        tokio::task::spawn_blocking(move || {
            let _operation = self
                .operation
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let observation = charging_observation(&ride, &session, context);
            let Some(observation) = observation else {
                return self
                    .state
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .observe(None, context.can_present)
                    .into();
            };
            let restore = self
                .state
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .history()
                .is_none_or(|(ride_id, _)| ride_id != observation.ride_id);
            let restored = if restore {
                let stored = database
                    .as_ref()
                    .and_then(|database| {
                        database
                            .charging_stop_prompt_history(&observation.ride_id.to_string())
                            .ok()
                    })
                    .unwrap_or_default();
                let locations = stored
                    .into_iter()
                    .filter_map(|(lat, lon)| ride_maps::Coordinate::from_fixed_parts(lat, lon).ok())
                    .collect();
                Some(
                    cutout_application::charging::stop_prompt::ChargingStopPromptService::restored(
                        observation.ride_id,
                        locations,
                    ),
                )
            } else {
                None
            };
            // Synchronous UI dismissal must never wait on the SQLite worker.
            let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(restored) = restored {
                *state = restored;
            }
            state.observe(Some(observation), context.can_present).into()
        })
        .await
        .unwrap_or(MobileChargingStopDecisionDto::NoAssociatedRide)
    }
}

fn charging_observation(
    ride: &MobileRideMapCore,
    session: &CutoutSessionStateHandle,
    context: MobileChargingStopContextDto,
) -> Option<ride_maps::ChargingStopObservation> {
    if context.phone_connected_to_power {
        let state = ride.inner.lock().unwrap_or_else(PoisonError::into_inner);
        return observation_for_ride(
            &state,
            ride_maps::ChargingStopEvidence::PhoneExternalPower,
            context,
        );
    }
    // Match connection and telemetry under one owner; release it before acquiring the map owner.
    let (platform_identifier, generation, telemetry) = {
        let session = session.lock_inner();
        let connection = &session.session_state().connection;
        let token = connection.snapshot().token.as_ref()?;
        let verified = connection.verified_attempt(token)?;
        (
            verified.platform_identifier().to_owned(),
            verified.generation(),
            session.telemetry_snapshot()?,
        )
    };
    observation_for_connection(ride, &platform_identifier, generation, &telemetry, context)
}

fn observation_for_connection(
    ride: &MobileRideMapCore,
    platform_identifier: &str,
    generation: u64,
    telemetry: &cutout_core::TelemetrySnapshotDto,
    context: MobileChargingStopContextDto,
) -> Option<ride_maps::ChargingStopObservation> {
    let state = ride.inner.lock().unwrap_or_else(PoisonError::into_inner);
    state.require_ready().ok()?;
    let recording = state.recording.snapshot();
    if recording.associated_vehicle.as_deref() != Some(platform_identifier)
        || recording.last_connection_transition_generation != Some(generation)
        || recording.last_connection_transition_ride_id != recording.ride_id
    {
        return None;
    }
    observation_for_ride(
        &state,
        ride_maps::ChargingStopEvidence::from_wheel(
            *telemetry,
            ride_maps::MonotonicMilliseconds::new(context.now_ms),
        ),
        context,
    )
}

fn observation_for_ride(
    state: &MobileRideMapCoreInner,
    evidence: ride_maps::ChargingStopEvidence,
    context: MobileChargingStopContextDto,
) -> Option<ride_maps::ChargingStopObservation> {
    state.require_ready().ok()?;
    let recording = state.recording.snapshot();
    let location = context.location.and_then(|sample| {
        ride_maps::ChargingLocationFix::new(
            sample.latitude_degrees,
            sample.longitude_degrees,
            sample
                .source_timestamp_unix_seconds
                .unwrap_or(unix_seconds(sample.wall_clock_unix_ms)),
            sample.horizontal_accuracy_meters?,
        )
    });
    Some(ride_maps::ChargingStopObservation {
        ride_id: Uuid::from_slice(&crate::mobile_ride_id(recording.ride_id?).bytes).ok()?,
        lifecycle: recording.lifecycle?,
        evidence,
        now: ride_maps::MonotonicMilliseconds::new(context.now_ms),
        location,
        now_unix_seconds: context.now_unix_seconds,
    })
}

#[allow(
    clippy::cast_precision_loss,
    reason = "Current Unix milliseconds fit f64 integer precision; this is the native GPS clock's seconds representation"
)]
fn unix_seconds(milliseconds: u64) -> f64 {
    milliseconds as f64 / 1_000.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use cutout_core::{ChargeMode, Measured, MonotonicTimestamp, Speed, TelemetrySnapshot};

    fn location() -> MobilePhoneLocationSampleDto {
        MobilePhoneLocationSampleDto {
            wall_clock_unix_ms: 1_000_000,
            source_timestamp_unix_seconds: Some(1_000.0),
            latitude_degrees: 0.0,
            longitude_degrees: 0.0,
            altitude_meters: 0.0,
            horizontal_accuracy_meters: Some(5.0),
            vertical_accuracy_meters: None,
            speed_meters_per_second: None,
            speed_accuracy_meters_per_second: None,
            course_degrees: None,
            course_accuracy_degrees: None,
        }
    }

    #[test]
    fn charging_stop_requires_the_current_connection_to_be_associated_with_the_recording() {
        let telemetry = TelemetrySnapshot {
            at_ms: Some(MonotonicTimestamp::new(10_000)),
            speed_observed_at_ms: Some(MonotonicTimestamp::new(10_000)),
            speed: Some(Measured::reported(Speed::from_millimetres_per_second(0))),
            charge_mode: Some(Measured::reported(ChargeMode::Charging)),
            ..TelemetrySnapshot::default()
        }
        .into();
        let ride = MobileRideMapCore::new();
        ride.ensure_recording_for_vehicle_with_connection_generation(
            "wheel",
            1_000,
            Some(3),
            Some(crate::MobileRideMapAutomaticRecordingPolicyDto::StartAndResume),
        )
        .unwrap();
        let context = MobileChargingStopContextDto {
            location: Some(location()),
            now_ms: 10_000,
            now_unix_seconds: 1_000.0,
            can_present: true,
            phone_connected_to_power: false,
        };
        assert!(observation_for_connection(&ride, "other-wheel", 3, &telemetry, context).is_none());
        assert!(observation_for_connection(&ride, "wheel", 2, &telemetry, context).is_none());
        let observation =
            observation_for_connection(&ride, "wheel", 3, &telemetry, context).unwrap();
        let mut state = ride_maps::ChargingStopPrompts::default();
        assert!(matches!(
            state.observe(Some(observation), true),
            ride_maps::ChargingStopDecision::Offer(_)
        ));
    }

    #[test]
    fn phone_power_reads_the_canonical_ride_without_requiring_wheel_connection() {
        let ride = MobileRideMapCore::new();
        let context = MobileChargingStopContextDto {
            location: Some(location()),
            now_ms: 10_000,
            now_unix_seconds: 1_000.0,
            can_present: true,
            phone_connected_to_power: true,
        };
        let session = CutoutSessionStateHandle::new();
        let observe = || charging_observation(&ride, &session, context);
        assert!(observe().is_none());
        ride.ensure_recording_for_vehicle_with_connection_generation(
            "wheel",
            1_000,
            Some(3),
            Some(crate::MobileRideMapAutomaticRecordingPolicyDto::StartAndResume),
        )
        .unwrap();
        assert!(
            charging_observation(
                &ride,
                &session,
                MobileChargingStopContextDto {
                    phone_connected_to_power: false,
                    ..context
                }
            )
            .is_none()
        );
        let mut policy = ride_maps::ChargingStopPrompts::default();
        assert!(matches!(
            policy.observe(observe(), true),
            ride_maps::ChargingStopDecision::Offer(_)
        ));
        let mut stale = observe().unwrap();
        stale.location = None;
        assert_eq!(
            policy.observe(Some(stale), true),
            ride_maps::ChargingStopDecision::Suppressed(
                ride_maps::ChargingStopSuppression::LocationUnavailable
            )
        );
    }

    #[tokio::test]
    async fn charging_stop_history_survives_repeat_observation_without_database() {
        exercise_history(None).await;
    }

    #[test]
    fn acknowledged_stop_survives_a_new_policy_and_reopened_database() {
        let _guard = crate::tests::RIDE_DATABASE_TEST_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let path = std::env::temp_dir().join(format!("cutout-stop-{}.sqlite3", Uuid::new_v4()));
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(exercise_history(Some(&path)));
        let _ = std::fs::remove_file(path);
    }

    async fn exercise_history(path: Option<&std::path::Path>) {
        let ride = MobileRideMapCore::new();
        ride.ensure_recording_for_vehicle_with_connection_generation(
            "wheel",
            1_000,
            Some(3),
            Some(crate::MobileRideMapAutomaticRecordingPolicyDto::StartAndResume),
        )
        .unwrap();
        let session = CutoutSessionStateHandle::new();
        let context = MobileChargingStopContextDto {
            location: Some(location()),
            now_ms: 10_000,
            now_unix_seconds: 1_000.0,
            can_present: true,
            phone_connected_to_power: true,
        };
        let open = |path: &std::path::Path| {
            crate::open_ride_database(path.to_string_lossy().into_owned()).unwrap()
        };
        let database = path.map(open);
        let policy = Arc::new(MobileChargingStopPrompts::new(database.clone()));
        let decision = Arc::clone(&policy)
            .observe(Arc::clone(&ride), Arc::clone(&session), context)
            .await;
        let MobileChargingStopDecisionDto::Offer { prompt } = decision else {
            panic!("expected first prompt")
        };
        assert!(Arc::clone(&policy).presented(prompt).await);
        policy.dismiss();
        let decision = policy
            .observe(Arc::clone(&ride), Arc::clone(&session), context)
            .await;
        assert_eq!(decision, MobileChargingStopDecisionDto::NearbyPrompt);
        let (Some(path), Some(database)) = (path, database) else {
            return;
        };
        database.shutdown().unwrap();
        drop(database);
        let database = open(path);
        let restored = Arc::new(MobileChargingStopPrompts::new(Some(Arc::clone(&database))));
        let decision = restored.observe(ride, session, context).await;
        database.shutdown().unwrap();
        assert_eq!(decision, MobileChargingStopDecisionDto::NearbyPrompt);
    }
}
