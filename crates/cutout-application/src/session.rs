//! Application-owned device session orchestration over the protocol state owner.

mod app_state;
mod battery_estimator;
mod battery_setup;
pub use battery_setup::*;

use app_state::AppSessionState;
use battery_estimator::BatteryEstimatorSessionState;
#[cfg(feature = "test-support")]
use cutout_core::SettingCompletionStrategy;
use cutout_core::{
    CameraMediaProvenance, CameraOnboardRecordingState, CameraPreviewState, CaptureAttemptSnapshot,
    CaptureCompletionDisposition, CaptureFinishToken, CaptureGeneration, CaptureOrigin,
    CaptureStage, CaptureTransportOwnership, CaptureTransportRelease, ConnectionAttemptToken,
    CutoutSessionState, HeadroomTraceBuffer, RideSessionDecision, RideSessionEffect,
    RideSessionInput, RideSessionLifecycle, RideSessionMarker, RideSessionPeaks,
    RideSessionPeaksTracker, TelemetrySnapshot,
};
use cutout_core::{
    ConnectionRetryDecision, DeviceActionId, DeviceSettingValue, MonotonicTimestamp, SettingId,
    SettingTransportStatus,
};
use cutout_protocols::{
    DeviceActionSubmissionError, DeviceActionsSnapshot, DeviceConnectionSession,
    DeviceConnectionSnapshot, DeviceConnectionStep, DeviceDetectionEvent,
    DeviceDetectionResolution, DeviceSettingRequestError, DeviceSettingsSnapshot,
    RawSettingsSnapshot, SettingDescriptor,
};

/// Atomic read of capture state and writer admission.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CaptureLifecycleSnapshot {
    pub attempt: Option<CaptureAttemptSnapshot>,
    pub can_start: bool,
    pub can_pair: bool,
}

/// Result category for an event offered to a capture writer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CaptureWriteDecision {
    Continue,
    Rejected,
    AdmissionLost,
    FailWriter,
    StaleFailure,
}

/// Writer health classification used to update the authoritative capture lifecycle.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CaptureWriterOutcome {
    Accepted,
    Rejected,
    AdmissionLost,
    Failed,
}

/// Recovery result with the unchanged or restored lifecycle and its requested platform effect.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RideSessionRecovery {
    pub state: RideSessionLifecycle,
    pub effect: RideSessionEffect,
}

/// A package change can replace the producer without changing the physical kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct CockpitIdentity {
    kind: cutout_core::VehicleKind,
    application: Option<cutout_protocols::VescApplicationDiscovery>,
}

/// Session-level operations shared by native interfaces.
///
/// Protocol identification and telemetry remain owned by the protocol state machine;
/// this service coordinates that owner with capture, camera and ride lifecycles.
#[derive(Debug, Default)]
pub struct ApplicationDeviceSession {
    protocol: DeviceConnectionSession,
    app: AppSessionState,
    battery: InstalledBattery,
    battery_estimator: BatteryEstimatorSessionState,
    cockpit_attempt: Option<ConnectionAttemptToken>,
    cockpit_identity: Option<CockpitIdentity>,
    cockpit_headroom_trace: HeadroomTraceBuffer,
    cockpit_session_peaks: RideSessionPeaksTracker,
}

impl ApplicationDeviceSession {
    /// Read-only state for native DTO projections.
    #[must_use]
    pub fn session_state(&self) -> &CutoutSessionState {
        self.protocol.session_state()
    }

    /// Capture lifecycle for application-level coordination and native DTO projection.
    #[must_use]
    #[cfg(test)]
    fn capture_lifecycle(&self) -> &cutout_core::CaptureSessionLifecycle {
        &self.app.capture
    }

    /// External camera lifecycle for native DTO projection.
    #[must_use]
    pub fn camera(&self) -> &cutout_core::CameraSessionState {
        &self.app.camera
    }

    /// Camera-media associations for native DTO projection.
    #[must_use]
    pub fn camera_provenance(&self) -> &cutout_core::CameraProvenanceState {
        &self.app.camera_provenance
    }

    /// Logical ride lifecycle for native DTO projection.
    #[must_use]
    pub fn ride_session(&self) -> &RideSessionLifecycle {
        &self.app.ride_session
    }

    /// Returns the generation of a pending automatic capture finish, if any.
    #[must_use]
    pub fn automatic_capture_to_finish(&self) -> Option<CaptureGeneration> {
        self.app.capture.automatic_capture_to_finish()
    }

    /// Coordinate startup effects on the same session as connection admission.
    pub fn restoration_mut(&mut self) -> &mut cutout_core::RideRestoration {
        &mut self.protocol.session_state_mut().connection.restoration
    }

    /// Connection preferences persist independently of the peripheral generation.
    pub fn link_preferences_mut(&mut self) -> &mut cutout_core::LinkPreferences {
        self.protocol
            .session_state_mut()
            .connection
            .preferences_mut()
    }

    pub fn observe_link(
        &mut self,
        event: cutout_core::LinkEvent,
        label: Option<cutout_core::LinkLabel>,
        diagnostic: Option<cutout_core::LinkDiagnostic>,
    ) -> cutout_core::LinkEffect {
        self.protocol
            .session_state_mut()
            .connection
            .observe_link(event, label, diagnostic)
    }

    /// One atomic connection and identity snapshot.
    #[must_use]
    pub fn snapshot(&self) -> DeviceConnectionSnapshot {
        self.protocol.snapshot()
    }

    /// Current protocol detector resolution without exposing mutable detector state.
    #[must_use]
    pub fn detector_resolution(&self) -> DeviceDetectionResolution {
        self.protocol
            .detector()
            .resolution(self.protocol.session_state())
    }

    /// Retained picker evidence for a platform identifier, including the active attempt's detector.
    #[must_use]
    pub fn discovery_resolution(
        &self,
        platform_identifier: &str,
    ) -> Option<DeviceDetectionResolution> {
        self.protocol.discovery_resolution(platform_identifier)
    }

    /// Next strict timeout deadline for any pending identity probe.
    #[must_use]
    pub fn next_probe_expiry(&self) -> Option<MonotonicTimestamp> {
        self.protocol
            .detector()
            .next_probe_expiry(self.protocol.session_state())
    }

    /// Replaces detector evidence for one current connection attempt.
    pub fn reset_detector(&mut self, token: &ConnectionAttemptToken) -> bool {
        self.protocol.reset_detector(token)
    }
    /// Replaces standalone detector evidence only while no attempt is selected.
    pub fn reset_detector_unscoped(&mut self) -> bool {
        self.protocol.reset_detector_unscoped()
    }
    /// Starts identification probes for a current attempt.
    pub fn begin_identification_probes(
        &mut self,
        token: &ConnectionAttemptToken,
        at: MonotonicTimestamp,
    ) -> Option<cutout_protocols::IdentificationProbePlan> {
        self.protocol.begin_identification_probes(token, at)
    }
    /// Starts standalone identification probes before connection admission.
    pub fn begin_identification_probes_unscoped(
        &mut self,
        at: MonotonicTimestamp,
    ) -> cutout_protocols::IdentificationProbePlan {
        self.protocol.begin_identification_probes_unscoped(at)
    }
    /// Observes detector evidence scoped to one attempt.
    pub fn observe_for_attempt(
        &mut self,
        token: &ConnectionAttemptToken,
        event: DeviceDetectionEvent<'_>,
    ) -> Option<DeviceDetectionResolution> {
        self.protocol.observe_for_attempt(token, event)
    }
    /// Observes detector evidence scoped to one current connection attempt.
    pub fn observe_detection(
        &mut self,
        token: &ConnectionAttemptToken,
        event: DeviceDetectionEvent<'_>,
    ) -> Option<DeviceDetectionResolution> {
        self.observe_for_attempt(token, event)
    }
    /// Observes standalone detector evidence when no connection attempt is selected.
    pub fn observe_detection_unscoped(
        &mut self,
        event: DeviceDetectionEvent<'_>,
    ) -> Option<DeviceDetectionResolution> {
        self.protocol.observe_detection_unscoped(event)
    }
    /// Records a standalone GATT inventory.
    pub fn observe_gatt_unscoped(
        &mut self,
        fingerprints: &[cutout_core::GattFingerprint],
    ) -> Option<DeviceDetectionResolution> {
        self.protocol.observe_gatt_unscoped(fingerprints)
    }
    /// Records a probe write for the current connection.
    pub fn observe_probe_write_at(
        &mut self,
        token: &ConnectionAttemptToken,
        probe: cutout_core::PendingProbe,
        at: MonotonicTimestamp,
    ) -> Option<DeviceDetectionResolution> {
        self.protocol.observe_probe_write_at(token, probe, at)
    }
    /// Records a standalone probe write.
    pub fn observe_probe_write_at_unscoped(
        &mut self,
        probe: cutout_core::PendingProbe,
        at: MonotonicTimestamp,
    ) -> Option<DeviceDetectionResolution> {
        self.protocol.observe_probe_write_at_unscoped(probe, at)
    }
    /// Expires probes for a current connection.
    pub fn expire_pending_probes(
        &mut self,
        token: &ConnectionAttemptToken,
        now: MonotonicTimestamp,
    ) -> Vec<cutout_core::PendingProbe> {
        self.protocol.expire_pending_probes(token, now)
    }
    /// Marks outstanding probes missing for a current connection.
    pub fn mark_pending_probes_missing(
        &mut self,
        token: &ConnectionAttemptToken,
    ) -> Vec<cutout_core::PendingProbe> {
        self.protocol.mark_pending_probes_missing(token)
    }
    /// Expires standalone probes.
    pub fn expire_pending_probes_unscoped(
        &mut self,
        now: MonotonicTimestamp,
    ) -> Vec<cutout_core::PendingProbe> {
        self.protocol.expire_pending_probes_unscoped(now)
    }
    /// Marks standalone probes missing.
    pub fn mark_pending_probes_missing_unscoped(&mut self) -> Vec<cutout_core::PendingProbe> {
        self.protocol.mark_pending_probes_missing_unscoped()
    }

    /// Replaces the selected connection attempt and its protocol-owned state.
    pub fn begin_attempt(&mut self, platform_identifier: String, at: MonotonicTimestamp) {
        self.battery = InstalledBattery::default();
        self.protocol.begin_attempt(platform_identifier, at);
        self.reset_cockpit();
        self.cockpit_attempt = self
            .protocol
            .session_state()
            .connection
            .snapshot()
            .token
            .clone();
        self.refresh_cockpit_identity();
        self.battery_estimator.reset_for_new_attempt();
        self.refresh_battery_estimator_context();
    }
    /// Admits a Rust-approved retry and returns its new attempt identity.
    pub fn admit_retry(
        &mut self,
        retry: cutout_core::ConnectionRetryToken,
        at: MonotonicTimestamp,
    ) -> Option<ConnectionAttemptToken> {
        let token = self.protocol.admit_retry(retry, at)?;
        self.battery = InstalledBattery::default();
        self.reset_cockpit();
        self.cockpit_attempt = Some(token.clone());
        self.refresh_cockpit_identity();
        self.battery_estimator.reset_for_new_attempt();
        self.refresh_battery_estimator_context();
        Some(token)
    }
    /// Invalidates the current connection and decoder.
    pub fn disconnect(&mut self) {
        self.battery = InstalledBattery::default();
        self.protocol.disconnect();
        self.set_connection_intent(cutout_core::DeviceConnectionIntent::Use);
        self.retire_cockpit();
        self.battery_estimator.notify_disconnect();
    }
    /// Records loss of the matching physical link.
    pub fn link_down(&mut self, token: &ConnectionAttemptToken) {
        let was_current = self.protocol.session_state().connection.is_current(token);
        self.protocol.link_down(token);
        if self.cockpit_attempt.as_ref() == Some(token) {
            self.retire_cockpit();
        }
        if was_current {
            self.battery_estimator.notify_disconnect();
        }
    }
    /// Records failure for the matching connection attempt.
    pub fn transport_failed(&mut self, token: &ConnectionAttemptToken) {
        let was_current = self.protocol.session_state().connection.is_current(token);
        self.protocol.transport_failed(token);
        if self.cockpit_attempt.as_ref() == Some(token) {
            self.retire_cockpit();
        }
        if was_current {
            self.battery_estimator.notify_disconnect();
        }
    }
    /// Execute the detector and authorize its transport effect while the same
    /// session is borrowed. A timer is never evidence of a protocol.
    #[must_use]
    pub fn advance_detection(
        &mut self,
        token: &ConnectionAttemptToken,
        event: cutout_core::ConnectionDetectionEvent,
        at: MonotonicTimestamp,
    ) -> cutout_core::ConnectionDetectionAction {
        use cutout_core::{ConnectionDetectionAction as Action, ConnectionDetectionEvent as Event};
        let state = self.session_state();
        if !state.connection.is_pending(token) {
            return Action::Ignored;
        }
        match event {
            Event::Deadline => self.expire_attempt(token, at),
            Event::Evidence => self.resolve(token, false, at),
            Event::ProbeFinished => {
                let complete = !self.detector_resolution().awaits_passive_evidence();
                self.resolve(token, complete, at);
            }
        }
        self.session_state().detection_action(token)
    }

    /// Resolves identification for the current attempt.
    pub fn resolve(
        &mut self,
        token: &ConnectionAttemptToken,
        identification_complete: bool,
        at: MonotonicTimestamp,
    ) {
        self.protocol.resolve(token, identification_complete, at);
        self.refresh_cockpit_identity();
        self.refresh_battery_estimator_context();
    }
    /// Ingests one protocol input through the protocol owner.
    pub fn ingest(
        &mut self,
        token: &ConnectionAttemptToken,
        input: &cutout_core::OwnedSessionInput,
    ) -> Option<DeviceConnectionStep> {
        let mut step = self.protocol.ingest(token, input)?;
        let telemetry = step.telemetry;
        let is_verified = self.protocol.session_state().connection.is_verified(token);
        let observed_at = input_monotonic_timestamp(input);
        if is_verified && telemetry != TelemetrySnapshot::default() {
            // Observing also refreshes the cockpit identity.
            self.observe_cockpit_snapshot(token, &telemetry, observed_at);
        } else {
            self.refresh_cockpit_identity();
        }
        if let cutout_core::OwnedSessionInput::LinkDown = input
            && self.cockpit_attempt.as_ref() == Some(token)
        {
            self.retire_cockpit();
            self.battery_estimator.notify_disconnect();
        }
        self.battery.observe_motion(input, &step);
        if self.battery.has_selection() {
            self.evaluate_installed_battery(token);
            step.pack_energy = self.ride_pack_energy();
        }
        if is_verified && telemetry != TelemetrySnapshot::default() {
            self.step_battery_estimator(token, &telemetry, input_step_monotonic_timestamp(input));
        }
        Some(step)
    }

    /// Projects the session-owned rolling headroom trace.
    #[must_use]
    pub fn cockpit_headroom_trace(
        &self,
        now: MonotonicTimestamp,
        stale_after_ms: u64,
        alarm_threshold_permille: u16,
    ) -> cutout_core::HeadroomTraceProjection {
        self.cockpit_headroom_trace
            .project(now, stale_after_ms, alarm_threshold_permille)
    }

    /// Returns peaks accumulated during the active connection attempt.
    #[must_use]
    pub fn cockpit_session_peaks(&self) -> RideSessionPeaks {
        self.cockpit_session_peaks.snapshot()
    }

    /// Records one live telemetry observation for the active connection attempt.
    pub fn observe_cockpit_snapshot(
        &mut self,
        token: &ConnectionAttemptToken,
        snapshot: &TelemetrySnapshot,
        observed_at: MonotonicTimestamp,
    ) {
        self.refresh_cockpit_identity();
        if self.cockpit_attempt.as_ref() != Some(token) {
            return;
        }
        self.cockpit_headroom_trace
            .observe_snapshot(snapshot, observed_at);
        self.cockpit_session_peaks
            .observe_with_fallback(snapshot, observed_at);
    }

    /// Clears all session-owned cockpit history.
    pub fn reset_cockpit(&mut self) {
        self.cockpit_headroom_trace.clear();
        self.cockpit_session_peaks.reset();
    }

    fn refresh_cockpit_identity(&mut self) {
        let identity = self
            .protocol
            .snapshot()
            .identity
            .map(|identity| CockpitIdentity {
                kind: identity.vehicle_kind(),
                application: identity.vesc_application,
            });
        self.set_cockpit_identity(identity);
    }

    fn set_cockpit_identity(&mut self, identity: Option<CockpitIdentity>) {
        if self.cockpit_identity != identity {
            self.reset_cockpit();
            self.cockpit_identity = identity;
        }
    }

    fn retire_cockpit(&mut self) {
        self.reset_cockpit();
        self.cockpit_attempt = None;
        self.cockpit_identity = None;
    }
    /// Configures a VESC board profile for the matching pending attempt.
    pub fn configure_vesc_board_profile(
        &mut self,
        token: &ConnectionAttemptToken,
        profile: cutout_protocols::VescBoardProfile,
    ) -> bool {
        let configured = self.protocol.configure_vesc_board_profile(token, profile);
        if configured {
            self.battery_estimator.set_vesc_board_profile(profile);
            self.refresh_battery_estimator_context();
        }
        configured
    }
    /// Returns the profile-selected default charge information.
    #[must_use]
    pub fn default_charge_profile(&self) -> Option<cutout_core::ChargeProfile> {
        self.protocol.default_charge_profile()
    }
    /// Current protocol validation authorization.
    #[must_use]
    pub fn validation_authorized(&self) -> bool {
        self.protocol.validation_authorized()
    }
    /// Grants protocol validation controls to a verified attempt.
    pub fn authorize_validation(&mut self, token: &ConnectionAttemptToken) -> bool {
        self.protocol.authorize_validation(token)
    }
    /// Revokes protocol validation controls for an attempt.
    pub fn revoke_validation(&mut self, token: &ConnectionAttemptToken) -> bool {
        self.protocol.revoke_validation(token)
    }
    /// Protocol setting descriptors paired with current validation authorization.
    #[must_use]
    pub fn settings_descriptors(&self) -> Vec<SettingDescriptor> {
        self.protocol.settings_descriptors()
    }
    /// Semantic setting snapshot.
    #[must_use]
    pub fn settings_snapshot(&self) -> DeviceSettingsSnapshot {
        self.protocol.settings_snapshot()
    }
    /// Semantic action snapshot.
    #[must_use]
    pub fn actions_snapshot(&self) -> DeviceActionsSnapshot {
        self.protocol.actions_snapshot()
    }
    /// Semantic action catalog.
    #[must_use]
    pub fn action_descriptors(&self) -> Vec<cutout_protocols::ActionDescriptor> {
        self.protocol.action_descriptors()
    }
    /// Submits one legal action step.
    ///
    /// # Errors
    /// Returns the protocol request error when the token or action is not admitted.
    pub fn submit_action(
        &mut self,
        token: &ConnectionAttemptToken,
        id: DeviceActionId,
        at: MonotonicTimestamp,
    ) -> Result<DeviceConnectionStep, DeviceActionSubmissionError> {
        self.protocol.submit_action(token, id, at)
    }
    /// Submits one validated semantic setting value.
    ///
    /// # Errors
    /// Returns the protocol request error when transport policy, token, or setting validation
    /// rejects the command.
    pub fn submit_setting(
        &mut self,
        token: &ConnectionAttemptToken,
        id: SettingId,
        value: DeviceSettingValue,
        at: MonotonicTimestamp,
    ) -> Result<DeviceConnectionStep, DeviceSettingRequestError> {
        self.protocol
            .session_state_mut()
            .settings
            .require_managed_transport();
        self.protocol.submit_setting(token, id, value, at)
    }
    /// Next setting or polling deadline for this verified connection.
    #[must_use]
    pub fn next_wakeup_at(
        &self,
        token: &ConnectionAttemptToken,
        can_poll: bool,
    ) -> Option<MonotonicTimestamp> {
        self.protocol.next_wakeup_at(token, can_poll)
    }
    /// Advances setting transport deadlines without polling.
    pub fn tick_setting_transport(
        &mut self,
        token: &ConnectionAttemptToken,
        at: MonotonicTimestamp,
    ) -> bool {
        self.protocol.tick_setting_transport(token, at)
    }
    /// Whether a queued setting write remains current at the native write boundary.
    #[must_use]
    pub fn setting_transport_is_current(
        &self,
        token: &ConnectionAttemptToken,
        request_id: u64,
        at: MonotonicTimestamp,
    ) -> bool {
        self.protocol
            .setting_transport_is_current(token, request_id, at)
    }
    /// Whether a queued settings read remains current at the native write boundary.
    #[must_use]
    pub fn setting_read_transport_is_current(
        &self,
        token: &ConnectionAttemptToken,
        request_id: u64,
        at: MonotonicTimestamp,
    ) -> bool {
        self.protocol
            .setting_read_transport_is_current(token, request_id, at)
    }
    /// Marks an admitted setting write's native transport state.
    pub fn mark_setting_transport(
        &mut self,
        token: &ConnectionAttemptToken,
        id: SettingId,
        request_id: u64,
        status: SettingTransportStatus,
        at: MonotonicTimestamp,
    ) -> bool {
        self.protocol
            .mark_setting_transport(token, id, request_id, status, at)
    }
    /// Marks an admitted settings read's native transport state.
    pub fn mark_setting_read_transport(
        &mut self,
        token: &ConnectionAttemptToken,
        request_id: u64,
        status: SettingTransportStatus,
        at: MonotonicTimestamp,
    ) -> bool {
        self.protocol
            .mark_setting_read_transport(token, request_id, status, at)
    }
    /// Raw settings pages retained for an explicit read-only projection.
    #[must_use]
    pub fn raw_settings_snapshot(&self) -> RawSettingsSnapshot {
        self.protocol.raw_settings_snapshot()
    }
    /// Rated pack energy for this verified connection, if resolved.
    #[must_use]
    pub fn ride_pack_energy(&self) -> Option<cutout_core::Energy> {
        self.selected_energy()
    }

    /// Read-only controller setup for this verified connection attempt.
    #[must_use]
    pub fn vesc_motor_configuration(
        &self,
        token: &ConnectionAttemptToken,
    ) -> Option<cutout_protocols::VescMotorConfiguration> {
        self.protocol.vesc_motor_configuration(token)
    }

    /// Latest protocol telemetry snapshot.
    #[must_use]
    pub fn telemetry_snapshot(&self) -> Option<TelemetrySnapshot> {
        self.protocol.telemetry_snapshot()
    }

    /// Requests retry policy from the shared connection lifecycle.
    pub fn request_retry(
        &mut self,
        token: &ConnectionAttemptToken,
        now: MonotonicTimestamp,
        jitter_permille: u16,
    ) -> ConnectionRetryDecision {
        self.protocol
            .session_state_mut()
            .connection
            .request_retry(token, now, jitter_permille)
    }
    /// Cancels a matching retry timer and its retry budget.
    pub fn cancel_retry(&mut self, token: cutout_core::ConnectionRetryToken) -> bool {
        self.protocol
            .session_state_mut()
            .connection
            .cancel_retry(token)
    }
    /// Accepts the native connected callback for the attempt.
    pub fn connected(&mut self, token: &ConnectionAttemptToken) {
        self.protocol
            .session_state_mut()
            .connection
            .connected(token);
    }
    /// Expires an attempt at the supplied monotonic time.
    pub fn expire_attempt(&mut self, token: &ConnectionAttemptToken, at: MonotonicTimestamp) {
        self.protocol
            .session_state_mut()
            .connection
            .expire(token, at);
        if self.cockpit_attempt.as_ref() == Some(token)
            && !self.protocol.session_state().connection.is_verified(token)
        {
            self.retire_cockpit();
            self.battery_estimator.notify_disconnect();
        }
    }
    /// Marks protocol detection complete or record-only for an attempt.
    #[cfg(feature = "test-support")]
    #[doc(hidden)]
    pub fn finish_detection(&mut self, token: &ConnectionAttemptToken, supported: bool) -> bool {
        self.protocol
            .session_state_mut()
            .connection
            .finish_detection(token, supported)
    }
    /// Deadline for a pending retry token.
    #[must_use]
    pub fn retry_deadline(
        &self,
        token: cutout_core::ConnectionRetryToken,
    ) -> Option<MonotonicTimestamp> {
        self.protocol
            .session_state()
            .connection
            .retry_deadline(token)
    }
    /// Selects the session's connection intent.
    pub fn set_connection_intent(&mut self, intent: cutout_core::DeviceConnectionIntent) {
        self.protocol.session_state_mut().connection.intent = intent;
    }
    /// Records one setting submission in the shared observation state.
    #[cfg(feature = "test-support")]
    #[doc(hidden)]
    pub fn record_setting_submission(
        &mut self,
        id: SettingId,
        value: DeviceSettingValue,
        outcome: cutout_core::SettingSubmissionOutcome,
        strategy: SettingCompletionStrategy,
        at: MonotonicTimestamp,
    ) {
        self.protocol
            .session_state_mut()
            .settings
            .submission(id, value, outcome, strategy, at);
    }
    /// Records one measured setting observation.
    #[cfg(feature = "test-support")]
    #[doc(hidden)]
    pub fn observe_setting_measured(
        &mut self,
        id: SettingId,
        measured: cutout_core::Measured<DeviceSettingValue>,
        at: MonotonicTimestamp,
    ) {
        self.protocol
            .session_state_mut()
            .settings
            .observe_measured(id, measured, at);
    }

    /// Records one scan observation in the shared discovery inventory.
    pub fn observe_discovery(&mut self, observation: cutout_core::DiscoveryObservation) {
        self.protocol
            .session_state_mut()
            .observe_discovery(observation);
    }

    /// Selects a discovered platform identifier in the shared inventory.
    pub fn select_discovered_platform(&mut self, platform_identifier: String) {
        self.protocol
            .session_state_mut()
            .select_discovered_platform(platform_identifier);
    }

    /// Clears device evidence and detector state while retaining discovery inventory.
    pub fn reset_device_identity_and_detector_unscoped(&mut self) -> bool {
        if !self.protocol.reset_detector_unscoped() {
            return false;
        }
        self.protocol.session_state_mut().reset_device_identity();
        true
    }

    /// Clears device identity for one current attempt, retaining discovery inventory.
    pub fn reset_device_identity_and_detector(&mut self, token: &ConnectionAttemptToken) -> bool {
        if !self.protocol.session_state().connection.is_current(token) {
            return false;
        }
        self.protocol.session_state_mut().reset_device_identity();
        self.protocol.reset_detector(token)
    }

    /// Clears standalone link-local probes while preserving identity and discovery facts.
    pub fn reset_link_probes_unscoped(&mut self) -> bool {
        if !self.protocol.reset_detector_unscoped() {
            return false;
        }
        self.protocol
            .session_state_mut()
            .identity_mut()
            .reset_link_probes();
        true
    }

    /// Clears link probes and detector state for the current attempt, in established order.
    pub fn reset_link_probes_and_detector(&mut self, token: &ConnectionAttemptToken) -> bool {
        if !self.protocol.session_state().connection.is_current(token) {
            return false;
        }
        self.protocol
            .session_state_mut()
            .identity_mut()
            .reset_link_probes();
        self.protocol.reset_detector(token)
    }

    /// Reads capture admission as one coherent value.
    #[must_use]
    pub fn capture_snapshot(&self) -> CaptureLifecycleSnapshot {
        let capture = &self.app.capture;
        CaptureLifecycleSnapshot {
            attempt: capture.snapshot(),
            can_start: capture.can_start(),
            can_pair: capture.can_pair(),
        }
    }

    /// Reserves a writer generation before native construction begins.
    pub fn begin_capture(
        &mut self,
        origin: CaptureOrigin,
        ownership: CaptureTransportOwnership,
        connection_attempt: Option<ConnectionAttemptToken>,
    ) -> Option<CaptureGeneration> {
        self.app.begin_capture(
            origin,
            ownership,
            connection_attempt,
            &self.protocol.session_state().connection,
        )
    }

    /// Reads protocol identity for one connection attempt, including invalidated proof.
    #[must_use]
    pub fn capture_identity_update(
        &self,
        token: &ConnectionAttemptToken,
    ) -> Option<cutout_protocols::CaptureIdentityUpdate> {
        self.protocol.capture_identity(token)
    }

    /// Admits recording after the native writer reports successful startup.
    pub fn capture_writer_started(&mut self, generation: CaptureGeneration) -> bool {
        self.app.capture.writer_started(generation)
    }

    /// Retains constructor failure for the matching writer generation.
    pub fn capture_writer_start_failed(&mut self, generation: CaptureGeneration) -> bool {
        self.app.capture.writer_start_failed(generation)
    }

    /// Claims one manual finish operation before native code starts an asynchronous flush.
    pub fn begin_capture_finish(
        &mut self,
        generation: CaptureGeneration,
    ) -> Option<CaptureFinishToken> {
        self.app.capture.begin_finish(generation)
    }

    /// Applies the durable flush receipt and returns the transport effect still owned here.
    pub fn finish_capture_flush(
        &mut self,
        token: CaptureFinishToken,
        succeeded: bool,
    ) -> CaptureTransportRelease {
        self.app
            .finish_capture_flush(token, succeeded, &self.protocol.session_state().connection)
    }

    /// Marks failed evidence without allowing later counters to clear it.
    pub fn capture_writer_failed(&mut self, generation: CaptureGeneration) -> bool {
        self.app.capture.writer_failed(generation)
    }

    /// Detaches active capture ownership while the native writer completes.
    pub fn retire_capture_writer(&mut self, generation: CaptureGeneration) -> bool {
        self.app.capture.retire(generation)
    }

    /// Consumes one generation-fenced terminal receipt.
    pub fn complete_capture_writer(
        &mut self,
        generation: CaptureGeneration,
        succeeded: bool,
    ) -> CaptureCompletionDisposition {
        self.app.capture.complete(generation, succeeded)
    }

    /// Applies authoritative writer health, preserving Saving until its finish token resolves.
    pub fn apply_capture_writer_health(
        &mut self,
        generation: Option<CaptureGeneration>,
        fatal: bool,
        healthy: CaptureWriteDecision,
    ) -> CaptureWriteDecision {
        let Some(generation) = generation else {
            return CaptureWriteDecision::StaleFailure;
        };
        let capture = &mut self.app.capture;
        let Some(attempt) = capture.snapshot() else {
            return CaptureWriteDecision::StaleFailure;
        };
        if attempt.generation != generation {
            return CaptureWriteDecision::StaleFailure;
        }
        match attempt.stage {
            CaptureStage::Recording | CaptureStage::SaveFailed => {
                if fatal {
                    capture.writer_failed(generation);
                    CaptureWriteDecision::FailWriter
                } else {
                    healthy
                }
            }
            CaptureStage::Saving => {
                if fatal {
                    CaptureWriteDecision::FailWriter
                } else {
                    healthy
                }
            }
            CaptureStage::Starting
            | CaptureStage::Finalizing
            | CaptureStage::Saved
            | CaptureStage::Failed => CaptureWriteDecision::StaleFailure,
        }
    }

    /// Applies an individual event result to the writer lifecycle.
    pub fn apply_capture_write_outcome(
        &mut self,
        generation: Option<CaptureGeneration>,
        outcome: CaptureWriterOutcome,
    ) -> CaptureWriteDecision {
        match outcome {
            CaptureWriterOutcome::Accepted => CaptureWriteDecision::Continue,
            CaptureWriterOutcome::Rejected => CaptureWriteDecision::Rejected,
            CaptureWriterOutcome::AdmissionLost => CaptureWriteDecision::AdmissionLost,
            CaptureWriterOutcome::Failed => {
                if generation.is_some_and(|generation| self.capture_writer_failed(generation)) {
                    CaptureWriteDecision::FailWriter
                } else {
                    CaptureWriteDecision::StaleFailure
                }
            }
        }
    }

    /// Admits one camera-media association only while its capture generation accepts results.
    pub fn record_camera_media_provenance(
        &mut self,
        generation: CaptureGeneration,
        record: CameraMediaProvenance,
    ) -> bool {
        self.app.record_camera_media_provenance(generation, record)
    }

    /// Clears camera-media associations.
    pub fn clear_camera_media_provenance(&mut self) {
        self.app.camera_provenance.clear();
    }

    /// Advances the camera scan generation.
    pub fn advance_camera_discovery_generation(&mut self) {
        self.app.camera.advance_discovery_generation();
    }
    /// Advances the camera preview generation.
    pub fn advance_camera_preview_generation(&mut self) {
        self.app.camera.advance_preview_generation();
    }
    /// Invalidates camera lifecycle tokens.
    pub fn invalidate_camera_lifecycle(&mut self) {
        self.app.camera.invalidate();
    }
    /// Records current preview state.
    pub fn observe_camera_preview(&mut self, state: CameraPreviewState) {
        self.app.camera.observe_preview(state);
    }
    /// Records current onboard recording state.
    pub fn observe_camera_onboard_recording(&mut self, state: CameraOnboardRecordingState) {
        self.app.camera.observe_onboard_recording(state);
    }

    /// Applies one ride-session event and commits its returned lifecycle state atomically.
    pub fn transition_ride_session(&mut self, input: RideSessionInput) -> RideSessionDecision {
        let decision = self.app.ride_session.transition(input);
        self.app.ride_session = decision.state().clone();
        decision
    }

    /// Recovers a persisted ride marker without replacing a live identity or pending cleanup.
    pub fn recover_ride_session_marker(
        &mut self,
        marker: RideSessionMarker,
        restored_platform_identifier: Option<&str>,
    ) -> RideSessionRecovery {
        let current = &self.app.ride_session;
        if current.marker().is_some() {
            return RideSessionRecovery {
                state: current.clone(),
                effect: RideSessionEffect::None,
            };
        }
        let decision = RideSessionLifecycle::recover(
            marker,
            restored_platform_identifier,
            current.app_presence(),
        );
        let (state, effect) = decision.into_parts();
        self.app.ride_session = state.clone();
        RideSessionRecovery { state, effect }
    }

    /// Validates a query fragment immediately before its native submission.
    #[must_use]
    pub fn application_query_transport_is_current(
        &self,
        token: &ConnectionAttemptToken,
        query_id: u64,
        at: MonotonicTimestamp,
    ) -> bool {
        self.protocol
            .application_query_transport_is_current(token, query_id, at)
    }

    /// Records one indexed native fragment receipt for the current attempt.
    pub fn mark_application_query_transport(
        &mut self,
        token: &ConnectionAttemptToken,
        query_id: u64,
        index: u16,
        count: u16,
        status: cutout_core::ApplicationQueryTransportStatus,
        at: MonotonicTimestamp,
    ) -> bool {
        self.protocol
            .mark_application_query_transport(token, query_id, index, count, status, at)
    }

    /// Advances application-query deadlines without scheduling protocol writes.
    pub fn tick_application_query_transport(
        &mut self,
        token: &ConnectionAttemptToken,
        at: MonotonicTimestamp,
    ) -> bool {
        self.protocol.tick_application_query_transport(token, at)
    }

    /// Prepares controller-scoped user geometry without admitting CAN traffic.
    #[must_use]
    pub fn prepare_vesc_controller_drivetrain_selection(
        &self,
        token: &ConnectionAttemptToken,
        target: cutout_core::VescDrivetrainTarget,
        drivetrain: cutout_core::VescDrivetrain,
    ) -> Option<cutout_protocols::VescDrivetrainSelection> {
        self.protocol
            .prepare_vesc_controller_drivetrain_selection(token, target, drivetrain)
    }

    /// Applies durable geometry without sending controller configuration commands.
    pub fn apply_vesc_drivetrain_selection(
        &mut self,
        selection: cutout_protocols::VescDrivetrainSelection,
        profile: cutout_core::VescDrivetrainProfile,
    ) -> bool {
        self.protocol
            .apply_vesc_drivetrain_selection(selection, profile)
    }

    /// Current attempt's local user geometry.
    #[must_use]
    pub fn user_vesc_drivetrain(
        &self,
        token: &ConnectionAttemptToken,
    ) -> Option<cutout_core::VescDrivetrainProfile> {
        self.protocol.user_vesc_drivetrain(token)
    }

    /// Configuration for this attempt and controller association.
    #[must_use]
    pub fn user_vesc_controller_drivetrain(
        &self,
        token: &ConnectionAttemptToken,
        target: cutout_core::VescDrivetrainTarget,
    ) -> Option<cutout_core::VescDrivetrainProfile> {
        self.protocol.user_vesc_controller_drivetrain(token, target)
    }

    /// Restores a known association without overwriting an edit on the same route.
    pub fn restore_vesc_controller_drivetrain(
        &mut self,
        token: &ConnectionAttemptToken,
        profile: cutout_core::VescDrivetrainProfile,
    ) -> bool {
        self.protocol
            .restore_vesc_controller_drivetrain(token, profile)
    }

    /// Configured profiles for this verified standard VESC attempt.
    #[must_use]
    pub fn configured_vesc_drivetrains(
        &self,
        token: &ConnectionAttemptToken,
    ) -> Vec<cutout_core::VescDrivetrainProfile> {
        self.protocol.configured_vesc_drivetrains(token)
    }

    /// Effective user geometry for this exact verified attempt.
    #[must_use]
    pub fn vesc_drivetrain_context(
        &self,
        token: &ConnectionAttemptToken,
    ) -> Option<cutout_core::VescDrivetrainProfile> {
        self.protocol.vesc_drivetrain_context(token)
    }

    /// Attaches a saved or selected physical type to this exact attempt.
    pub fn configure_vehicle_kind(
        &mut self,
        token: &ConnectionAttemptToken,
        kind: cutout_core::VehicleKind,
    ) -> bool {
        let configured = self.protocol.configure_vehicle_kind(token, kind);
        if configured {
            self.refresh_cockpit_identity();
        }
        configured
    }

    /// Restores a saved association only before another choice reaches this attempt.
    pub fn restore_vehicle_kind(
        &mut self,
        token: &ConnectionAttemptToken,
        kind: cutout_core::VehicleKind,
    ) -> bool {
        let restored = self.protocol.restore_vehicle_kind(token, kind);
        if restored {
            self.refresh_cockpit_identity();
        }
        restored
    }

    /// Validates a user vehicle choice without changing the current classification.
    #[must_use]
    pub fn prepare_vehicle_kind_selection(
        &self,
        token: &ConnectionAttemptToken,
        kind: cutout_core::VehicleKind,
    ) -> Option<cutout_protocols::VehicleKindSelection> {
        self.protocol.prepare_vehicle_kind_selection(token, kind)
    }

    /// Applies a persisted choice only while its admitted attempt still owns the connection.
    pub fn apply_vehicle_kind_selection(
        &mut self,
        selection: cutout_protocols::VehicleKindSelection,
    ) -> bool {
        let applied = self.protocol.apply_vehicle_kind_selection(selection);
        if applied {
            self.refresh_cockpit_identity();
        }
        applied
    }

    /// Activates local phone commands for one current attempt.
    ///
    /// # Errors
    /// Returns a typed refusal without activating an unavailable route.
    pub fn activate_phone_drive(
        &mut self,
        token: &ConnectionAttemptToken,
        expected_input_generation: u64,
        limits: cutout_core::PhoneDriveLimits,
        at: MonotonicTimestamp,
    ) -> Result<cutout_core::PhoneDriveActivationId, cutout_protocols::PhoneDriveActivationError>
    {
        self.protocol
            .activate_phone_drive(token, expected_input_generation, limits, at)
    }

    /// Observes native contact time separately from host receipt time.
    #[must_use]
    pub fn observe_phone_drive_contacts_at(
        &mut self,
        token: &ConnectionAttemptToken,
        generation: u64,
        contacts: cutout_core::PhoneDriveContacts,
        observed_at: MonotonicTimestamp,
        at: MonotonicTimestamp,
    ) -> Option<DeviceConnectionStep> {
        self.protocol
            .observe_phone_drive_contacts_at(token, generation, contacts, observed_at, at)
    }

    /// Advances drive deadlines even when ordinary protocol polling cannot run.
    #[must_use]
    pub fn tick_phone_drive(
        &mut self,
        token: &ConnectionAttemptToken,
        at: MonotonicTimestamp,
        can_submit: bool,
    ) -> Option<DeviceConnectionStep> {
        self.protocol.tick_phone_drive(token, at, can_submit)
    }

    /// Revalidates a drive write immediately before native submission.
    #[must_use]
    pub fn phone_drive_transport_is_current(
        &self,
        token: &ConnectionAttemptToken,
        write: cutout_core::PhoneDriveWrite,
        at: MonotonicTimestamp,
    ) -> bool {
        self.protocol
            .phone_drive_transport_is_current(token, write, at)
    }

    /// Records host submission evidence without claiming controller application.
    pub fn mark_phone_drive_transport(
        &mut self,
        token: &ConnectionAttemptToken,
        write: cutout_core::PhoneDriveWrite,
        status: cutout_core::ApplicationQueryTransportStatus,
        at: MonotonicTimestamp,
    ) -> bool {
        self.protocol
            .mark_phone_drive_transport(token, write, status, at)
    }

    /// Returns input feedback independently from controller application.
    #[must_use]
    pub fn phone_drive_input_snapshot(&self) -> cutout_core::PhoneDriveInputSnapshot {
        self.protocol.phone_drive_input_snapshot()
    }

    /// Retires held input and retains bounded neutral intent for the same live attempt.
    pub fn cancel_phone_drive(&mut self, reason: cutout_core::PhoneDriveCancelReason) {
        self.protocol.cancel_phone_drive(reason);
    }

    /// Applies a complete persisted configuration to the exact currently eligible attempt.
    pub fn apply_phone_drive_preferences(
        &mut self,
        token: &ConnectionAttemptToken,
        mode: cutout_core::PhoneControlMode,
        limits: cutout_core::PhoneDriveLimits,
    ) -> bool {
        self.protocol
            .apply_phone_drive_preferences(token, mode, limits)
    }

    /// Whether this attempt can show device-scoped phone settings.
    #[must_use]
    pub fn phone_drive_target_is_current(&self, token: &ConnectionAttemptToken) -> bool {
        self.protocol.phone_drive_target_is_current(token)
    }

    /// Whether the saved configuration belongs to this verified attempt.
    #[must_use]
    pub fn phone_drive_preferences_are_current(&self, token: &ConnectionAttemptToken) -> bool {
        self.protocol.phone_drive_preferences_are_current(token)
    }

    /// Reports that the ride input surface is covered by its settings sheet.
    pub fn set_phone_drive_settings_presented(
        &mut self,
        token: &ConnectionAttemptToken,
        presented: bool,
    ) -> bool {
        self.protocol
            .set_phone_drive_settings_presented(token, presented)
    }

    /// Whether this connection owns the presented settings sheet.
    #[must_use]
    pub fn phone_drive_settings_are_presented(&self, token: &ConnectionAttemptToken) -> bool {
        self.protocol.phone_drive_settings_are_presented(token)
    }

    /// Cancels from a native lifecycle event at its host receipt time.
    pub fn cancel_phone_drive_at(
        &mut self,
        reason: cutout_core::PhoneDriveCancelReason,
        at: MonotonicTimestamp,
    ) {
        self.protocol.cancel_phone_drive_at(reason, at);
    }

    /// Current phone-drive route for the active connection.
    #[must_use]
    pub fn phone_drive_availability(&self) -> cutout_core::PhoneDriveAvailability {
        self.protocol.phone_drive_availability()
    }

    /// Drains phone-drive facts recorded by this session.
    ///
    /// Taking the facts leaves the gesture and grant as they are.
    #[must_use]
    pub fn take_phone_drive_evidence(&mut self) -> Vec<cutout_core::PhoneDriveEvidence> {
        self.protocol.take_phone_drive_evidence()
    }
}

fn input_monotonic_timestamp(input: &cutout_core::OwnedSessionInput) -> MonotonicTimestamp {
    input.monotonic_ms().unwrap_or_default()
}

fn input_step_monotonic_timestamp(
    input: &cutout_core::OwnedSessionInput,
) -> Option<MonotonicTimestamp> {
    input.monotonic_ms()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn attempt_token(session: &ApplicationDeviceSession) -> ConnectionAttemptToken {
        match session.session_state().connection.snapshot().token.clone() {
            Some(token) => token,
            None => panic!("attempt token should be selected"),
        }
    }

    fn cockpit_snapshot(at_ms: u64, pwm_permille: i16, battery_percent: u8) -> TelemetrySnapshot {
        TelemetrySnapshot {
            at_ms: Some(MonotonicTimestamp::new(at_ms)),
            pwm_observed_at_ms: Some(MonotonicTimestamp::new(at_ms)),
            pwm: Some(cutout_core::Measured::reported(
                cutout_core::DutyCycle::from_permille(pwm_permille),
            )),
            battery_level_reported: Some(cutout_core::Measured::reported(
                cutout_core::BatteryLevel::from_percent(battery_percent),
            )),
            ..TelemetrySnapshot::default()
        }
    }

    const VESC_REPLY: &[u8] = &[
        2, 20, 157, 7, 1, 2, 97, 98, 99, 49, 50, 51, 0, 117, 115, 101, 114, 104, 97, 115, 104, 0,
        38, 208, 3,
    ];

    #[test]
    fn cockpit_observations_are_scoped_and_reset_with_attempt_lifecycle() {
        let mut session = ApplicationDeviceSession::default();
        session.begin_attempt("board-a".to_owned(), MonotonicTimestamp::new(1));
        let first_token = attempt_token(&session);
        session.observe_cockpit_snapshot(
            &first_token,
            &cockpit_snapshot(10, 700, 95),
            MonotonicTimestamp::new(10),
        );
        assert_eq!(
            session.cockpit_session_peaks().min_headroom_permille,
            Some(300)
        );
        assert_eq!(
            session
                .cockpit_headroom_trace(MonotonicTimestamp::new(10), 1_000, 250)
                .points
                .len(),
            1
        );

        session.begin_attempt("board-b".to_owned(), MonotonicTimestamp::new(20));
        assert_eq!(session.cockpit_session_peaks(), RideSessionPeaks::default());
        assert_eq!(
            session
                .cockpit_headroom_trace(MonotonicTimestamp::new(20), 1_000, 250)
                .points,
            Vec::new()
        );
        let second_token = attempt_token(&session);
        session.observe_cockpit_snapshot(
            &first_token,
            &cockpit_snapshot(30, 800, 80),
            MonotonicTimestamp::new(30),
        );
        assert_eq!(session.cockpit_session_peaks(), RideSessionPeaks::default());

        session.observe_cockpit_snapshot(
            &second_token,
            &cockpit_snapshot(40, 600, 90),
            MonotonicTimestamp::new(40),
        );
        session.disconnect();
        assert_eq!(session.cockpit_session_peaks(), RideSessionPeaks::default());
        assert_eq!(
            session
                .cockpit_headroom_trace(MonotonicTimestamp::new(40), 1_000, 250)
                .points,
            Vec::new()
        );
    }

    #[test]
    fn cockpit_history_resets_on_application_change_with_same_vehicle_kind() {
        let mut session = ApplicationDeviceSession::default();
        session.begin_attempt("board-a".to_owned(), MonotonicTimestamp::new(1));
        let token = attempt_token(&session);
        for application in [
            cutout_protocols::VescApplicationDiscovery::Refloat,
            cutout_protocols::VescApplicationDiscovery::Absent,
            cutout_protocols::VescApplicationDiscovery::Refloat,
        ] {
            let identity = Some(CockpitIdentity {
                kind: cutout_core::VehicleKind::Onewheel,
                application: Some(application),
            });
            session.set_cockpit_identity(identity);
            assert_eq!(session.cockpit_session_peaks(), RideSessionPeaks::default());
            assert_eq!(
                session
                    .cockpit_headroom_trace(MonotonicTimestamp::new(10), 1_000, 250)
                    .points,
                [] as [cutout_core::HeadroomTracePoint; 0]
            );
            // Repeated identity refreshes must retain the current session history.
            session
                .cockpit_session_peaks
                .observe_with_fallback(&cockpit_snapshot(10, 700, 95), MonotonicTimestamp::new(10));
            session
                .cockpit_headroom_trace
                .observe_snapshot(&cockpit_snapshot(10, 700, 95), MonotonicTimestamp::new(10));
            session.set_cockpit_identity(identity);
            assert_eq!(
                session.cockpit_session_peaks().min_headroom_permille,
                Some(300)
            );
            assert_eq!(
                session
                    .cockpit_headroom_trace(MonotonicTimestamp::new(10), 1_000, 250)
                    .points
                    .len(),
                1
            );
            assert_eq!(session.cockpit_attempt.as_ref(), Some(&token));
        }
    }

    #[test]
    fn cockpit_history_resets_when_vehicle_kind_changes_within_attempt() {
        let mut session = ApplicationDeviceSession::default();
        session.begin_attempt("board-a".to_owned(), MonotonicTimestamp::new(1));
        let token = attempt_token(&session);

        session.connected(&token);
        let _ = session.observe_for_attempt(
            &token,
            DeviceDetectionEvent::Notification { bytes: VESC_REPLY },
        );
        session.resolve(&token, false, MonotonicTimestamp::new(2));
        assert_eq!(
            session
                .snapshot()
                .identity
                .expect("VESC detection should resolve an identity")
                .vehicle_kind(),
            cutout_core::VehicleKind::Unknown
        );

        let startup = session
            .ingest(
                &token,
                &cutout_core::OwnedSessionInput::LinkUp {
                    monotonic_ms: MonotonicTimestamp::new(10),
                    max_write_len: None,
                },
            )
            .expect("the verified VESC session should accept link-up");
        let query = startup
            .result
            .outputs
            .iter()
            .find_map(|output| {
                let cutout_core::SessionOutput::Transport(cutout_core::TransportAction::Write {
                    bytes,
                    ..
                }) = output
                else {
                    return None;
                };
                bytes.application_query()
            })
            .expect("VESC startup should request application identification");
        assert!(session.mark_application_query_transport(
            &token,
            query.id.get(),
            0,
            1,
            cutout_core::ApplicationQueryTransportStatus::Submitted,
            MonotonicTimestamp::new(10),
        ));
        let _ = session.tick_application_query_transport(&token, MonotonicTimestamp::new(3_000));
        assert_eq!(
            session
                .snapshot()
                .identity
                .expect("VESC identity should remain present")
                .vesc_application,
            Some(cutout_protocols::VescApplicationDiscovery::Absent)
        );

        session.observe_cockpit_snapshot(
            &token,
            &cockpit_snapshot(10, 700, 95),
            MonotonicTimestamp::new(10),
        );
        assert_eq!(
            session.cockpit_session_peaks().min_headroom_permille,
            Some(300)
        );
        assert_eq!(
            session
                .cockpit_headroom_trace(MonotonicTimestamp::new(10), 1_000, 250)
                .points
                .len(),
            1
        );

        assert!(session.configure_vehicle_kind(&token, cutout_core::VehicleKind::Scooter));
        assert_eq!(
            session
                .snapshot()
                .identity
                .expect("configured VESC should retain its identity")
                .vehicle_kind(),
            cutout_core::VehicleKind::Scooter
        );
        assert_eq!(session.cockpit_session_peaks(), RideSessionPeaks::default());
        assert_eq!(
            session
                .cockpit_headroom_trace(MonotonicTimestamp::new(10), 1_000, 250)
                .points,
            Vec::new()
        );
        assert_eq!(session.cockpit_attempt.as_ref(), Some(&token));
    }

    #[test]
    fn capture_health_does_not_bypass_an_admitted_saving_operation() {
        let mut session = ApplicationDeviceSession::default();
        let generation = session
            .begin_capture(
                CaptureOrigin::Manual,
                CaptureTransportOwnership::Borrowed,
                None,
            )
            .expect("slot available");
        assert!(session.capture_writer_started(generation));
        let finish = session
            .begin_capture_finish(generation)
            .expect("recording can finish");
        assert_eq!(
            session
                .capture_snapshot()
                .attempt
                .map(|attempt| attempt.stage),
            Some(CaptureStage::Saving)
        );
        assert_eq!(
            session.apply_capture_writer_health(
                Some(generation),
                true,
                CaptureWriteDecision::Continue
            ),
            CaptureWriteDecision::FailWriter
        );
        assert_eq!(
            session
                .capture_snapshot()
                .attempt
                .map(|attempt| attempt.stage),
            Some(CaptureStage::Saving)
        );
        assert_eq!(
            session.finish_capture_flush(finish, false),
            CaptureTransportRelease::Rejected
        );
        assert_eq!(
            session
                .capture_snapshot()
                .attempt
                .map(|attempt| attempt.stage),
            Some(CaptureStage::SaveFailed)
        );
    }

    fn camera_provenance(path: &str) -> CameraMediaProvenance {
        CameraMediaProvenance::new(
            cutout_core::CameraSourceKind::Fixture,
            path,
            42,
            7,
            "00:00:07",
            "ride.pevcap",
            cutout_core::CameraMediaCaptureTiming {
                captured_at_monotonic: MonotonicTimestamp::new(100),
                captured_at_wall_clock: cutout_core::WallClockUnixTimestamp::new(1_000),
                clock_uncertainty: cutout_core::CameraClockUncertainty::Unknown,
            },
        )
        .expect("valid fixture provenance")
    }

    fn application_values(
        session: &ApplicationDeviceSession,
    ) -> (
        cutout_core::CaptureSessionLifecycle,
        RideSessionLifecycle,
        cutout_core::CameraSessionState,
        cutout_core::CameraProvenanceState,
    ) {
        (
            session.capture_lifecycle().clone(),
            session.ride_session().clone(),
            *session.camera(),
            session.camera_provenance().clone(),
        )
    }

    fn session_with_capture_ride_camera_and_provenance() -> (
        ApplicationDeviceSession,
        ConnectionAttemptToken,
        CaptureGeneration,
    ) {
        let mut session = ApplicationDeviceSession::default();
        session.begin_attempt("device-a".into(), MonotonicTimestamp::new(1));
        let first_attempt = session
            .snapshot()
            .connection
            .token
            .expect("first attempt is current");
        session.set_connection_intent(cutout_core::DeviceConnectionIntent::RecordOnly);

        let capture_generation = session
            .begin_capture(
                CaptureOrigin::Manual,
                CaptureTransportOwnership::CaptureOwned,
                Some(first_attempt.clone()),
            )
            .expect("record-only capture is admitted");
        assert!(session.capture_writer_started(capture_generation));
        session.observe_camera_preview(CameraPreviewState::Live);
        session.observe_camera_onboard_recording(CameraOnboardRecordingState::Recording);
        assert!(session.record_camera_media_provenance(
            capture_generation,
            camera_provenance("/media/ride-1.mp4")
        ));
        session.transition_ride_session(RideSessionInput::Start {
            identity: cutout_core::RideSessionIdentity::new_session("device-a".into()),
        });
        (session, first_attempt, capture_generation)
    }

    #[test]
    fn application_state_survives_connection_changes_and_fences_old_capture_results() {
        let (mut session, first_attempt, capture_generation) =
            session_with_capture_ride_camera_and_provenance();
        let expected = application_values(&session);

        session.link_down(&first_attempt);
        assert_eq!(
            application_values(&session),
            expected,
            "link loss preserves app state"
        );

        let retry = match session.request_retry(&first_attempt, MonotonicTimestamp::new(10), 500) {
            ConnectionRetryDecision::Scheduled(retry) => retry,
            decision => panic!("expected retry admission, got {decision:?}"),
        };
        assert_eq!(
            application_values(&session),
            expected,
            "retry scheduling preserves app state"
        );
        session
            .admit_retry(retry.token(), retry.deadline())
            .expect("scheduled retry is admitted");
        assert_eq!(
            application_values(&session),
            expected,
            "admitted retry preserves app state"
        );

        session.disconnect();
        assert_eq!(
            application_values(&session),
            expected,
            "disconnect preserves app state"
        );

        session.begin_attempt("device-b".into(), MonotonicTimestamp::new(20));
        assert_eq!(
            application_values(&session),
            expected,
            "new device preserves app state"
        );

        let finish = session
            .begin_capture_finish(capture_generation)
            .expect("active capture can finish");
        assert_eq!(
            session.finish_capture_flush(finish, true),
            CaptureTransportRelease::WriterOnly
        );
        assert_eq!(
            session.complete_capture_writer(capture_generation, true),
            CaptureCompletionDisposition::CurrentAttempt
        );

        let next_generation = session
            .begin_capture(
                CaptureOrigin::Manual,
                CaptureTransportOwnership::Borrowed,
                None,
            )
            .expect("completed capture releases the writer slot");
        assert_ne!(next_generation, capture_generation);
        assert!(!session.record_camera_media_provenance(
            capture_generation,
            camera_provenance("/media/late-old-generation.mp4")
        ));
    }

    #[test]
    fn camera_observations_leave_the_ride_lifecycle_unchanged() {
        let mut session = ApplicationDeviceSession::default();
        let ride_session = session.ride_session().clone();

        session.observe_camera_onboard_recording(CameraOnboardRecordingState::Recording);
        session.observe_camera_preview(CameraPreviewState::Interrupted);

        assert_eq!(session.ride_session(), &ride_session);
        assert_eq!(
            session.camera().onboard_recording(),
            CameraOnboardRecordingState::Recording
        );
        assert_eq!(session.camera().preview(), CameraPreviewState::Interrupted);
    }
}
