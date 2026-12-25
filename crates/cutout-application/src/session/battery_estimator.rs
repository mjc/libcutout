//! Session-owned wiring for [`BatteryEstimatorEngine`].
//!
//! Feeds verified, attempt-scoped telemetry into the protocol-agnostic `ESR` + Coulomb + `OCV`
//! estimator while keeping it strictly inactive whenever disabled or ineligible.

use super::{ApplicationDeviceSession, BatterySetup};
use cutout_core::{
    BatteryCurrent, BatteryEsrFilterProfile, BatteryEstimatorChemistry,
    BatteryEstimatorEligibility, BatteryEstimatorEngine, BatteryEstimatorPackContext,
    BatteryEstimatorPersistedState, BatteryEstimatorProjection, BatteryEstimatorRestoreOutcome,
    BatteryEstimatorSample, BatteryEstimatorSettings, BatteryLevel, BatteryPackDraft,
    BatteryPackSelection, Capacity, ChargeProfile, ConnectionAttemptToken, ConnectionReadiness,
    Energy, ModelRegistryEntry, MonotonicTimestamp, ProtocolFamily, RideWarning, SeriesCount,
    TelemetrySnapshot, evaluate_battery_estimator_eligibility,
};
use cutout_protocols::{
    BatteryTopologyEvidence, DeviceSessionIdentity, VescBatteryType, VescBoardProfile,
    VescMotorConfiguration, resolve_stock_pack_chemistry,
};

const FNV1A_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
const FNV1A_PRIME: u64 = 0x0100_0000_01b3;
const FINGERPRINT_DOMAIN: &[u8] = b"cutout-battery-estimator-v1";

#[derive(Debug)]
pub(super) struct BatteryEstimatorSessionState {
    engine: Option<BatteryEstimatorEngine>,
    settings: BatteryEstimatorSettings,
    vesc_board_profile: Option<VescBoardProfile>,
    synced_state_key: Option<(String, u64)>,
    observed_voltage: bool,
    observed_signed_current: bool,
    last_observed_voltage_mv: Option<u32>,
    last_reported_soc_percent: Option<u8>,
    last_voltage_observed_at_ms: Option<u64>,
    last_current_observed_at_ms: Option<u64>,
    last_stepped_at_ms: Option<u64>,
    stale_notified: bool,
}

impl Default for BatteryEstimatorSessionState {
    fn default() -> Self {
        let settings = BatteryEstimatorSettings::default();
        let context = BatteryEstimatorPackContext::default();
        let engine = BatteryEstimatorEngine::new(context, settings).ok();
        Self {
            engine,
            settings,
            vesc_board_profile: None,
            synced_state_key: None,
            observed_voltage: false,
            observed_signed_current: false,
            last_observed_voltage_mv: None,
            last_reported_soc_percent: None,
            last_voltage_observed_at_ms: None,
            last_current_observed_at_ms: None,
            last_stepped_at_ms: None,
            stale_notified: false,
        }
    }
}

impl BatteryEstimatorSessionState {
    pub(super) fn reset_for_new_attempt(&mut self) {
        self.settings = BatteryEstimatorSettings::default();
        self.vesc_board_profile = None;
        self.synced_state_key = None;
        self.observed_voltage = false;
        self.observed_signed_current = false;
        self.last_observed_voltage_mv = None;
        self.last_reported_soc_percent = None;
        self.reset_telemetry_clocks();
        if let Some(engine) = &mut self.engine {
            engine.notify_disconnect();
            engine.update_settings(self.settings);
        }
    }

    pub(super) fn notify_disconnect(&mut self) {
        self.reset_telemetry_clocks();
        if let Some(engine) = &mut self.engine {
            engine.notify_disconnect();
        }
    }

    fn reset_telemetry_clocks(&mut self) {
        self.last_voltage_observed_at_ms = None;
        self.last_current_observed_at_ms = None;
        self.last_stepped_at_ms = None;
        self.stale_notified = false;
    }

    pub(super) fn set_vesc_board_profile(&mut self, profile: VescBoardProfile) {
        self.vesc_board_profile = Some(profile);
    }

    fn apply_context(&mut self, context: BatteryEstimatorPackContext) {
        if let Some(engine) = &mut self.engine
            && *engine.context() != context
        {
            let _ = engine.update_context(context);
        }
    }

    fn is_active(&self) -> bool {
        self.engine
            .as_ref()
            .is_some_and(BatteryEstimatorEngine::is_active)
    }

    fn observe_evidence(&mut self, telemetry: &TelemetrySnapshot) {
        if let Some(mv) = trusted_pack_voltage_mv(telemetry) {
            self.observed_voltage = true;
            self.last_observed_voltage_mv = Some(mv);
        }
        if let Some(soc) = baseline_reported_soc(telemetry) {
            self.last_reported_soc_percent = Some(soc.as_percent());
        }
        if telemetry.battery_current.is_some_and(|m| {
            m.verification.is_trusted() && is_nonzero_signed_battery_current(m.value)
        }) {
            self.observed_signed_current = true;
        }
    }

    fn step_sample(&mut self, sample: BatteryEstimatorSample) {
        if let Some(engine) = &mut self.engine
            && engine.is_active()
        {
            let _ = engine.step(sample);
        }
    }
}

impl ApplicationDeviceSession {
    /// Returns the Rust-owned battery estimator eligibility for the active connection.
    #[must_use]
    pub fn battery_estimator_eligibility(&self) -> BatteryEstimatorEligibility {
        if !self.is_battery_estimator_verified() {
            return evaluate_battery_estimator_eligibility(
                &BatteryEstimatorPackContext::default(),
                &self.battery_estimator.settings,
            );
        }
        let context = self.derive_battery_estimator_context();
        evaluate_battery_estimator_eligibility(&context, &self.battery_estimator.settings)
    }

    /// Returns the latest battery estimator projection for the active connection.
    #[must_use]
    pub fn battery_estimator_projection(&self) -> BatteryEstimatorProjection {
        let verified = self.is_battery_estimator_verified();
        let eligibility = self.battery_estimator_eligibility();
        let settings = self.battery_estimator.settings;
        if let Some(engine) = &self.battery_estimator.engine {
            let mut projection = *engine.last_projection();
            projection.enabled = settings.enabled;
            projection.active_mode = settings.mode;
            projection.eligibility = eligibility;
            projection.active = verified && settings.enabled && eligibility.show_in_settings;
            if verified {
                projection.observed_voltage_mv = projection
                    .observed_voltage_mv
                    .or(self.battery_estimator.last_observed_voltage_mv);
                projection.reported_soc_percent = projection
                    .reported_soc_percent
                    .or(self.battery_estimator.last_reported_soc_percent);
            }
            projection
        } else {
            BatteryEstimatorProjection {
                enabled: settings.enabled,
                active: false,
                eligibility,
                active_mode: settings.mode,
                observed_voltage_mv: verified
                    .then_some(self.battery_estimator.last_observed_voltage_mv)
                    .flatten(),
                compensated_voltage_mv: None,
                learned_esr_milliohms: None,
                esr_r_squared_permille: None,
                esr_fit_age_ms: None,
                esr_status_flags: cutout_core::BatteryEsrStatusFlags::NONE,
                reported_soc_percent: verified
                    .then_some(self.battery_estimator.last_reported_soc_percent)
                    .flatten(),
                esr_voltage_soc_percent: None,
                coulomb_soc_percent: None,
                coulomb_ah_remaining_milliamp_hours: None,
                coulomb_wh_remaining_milliwatt_hours: None,
                coulomb_anchor: cutout_core::BatterySocAnchorSource::Unanchored,
                coulomb_unavailable: None,
                ocv_coverage_permille: 0,
                ocv_curve_active: false,
                ocv_update_count: 0,
                selected_soc_percent: None,
                selected_soc_source: cutout_core::BatteryEstimatedSocSource::Inactive,
                safety_effective_resistance_milliohms: None,
                safety_resistance_provenance: cutout_core::ResistanceProvenance::Unavailable,
            }
        }
    }

    /// Returns `true` when the active verified connection's battery setup requires user review.
    #[must_use]
    pub fn battery_estimator_needs_pack_review(&self) -> bool {
        let conn = self.session_state().connection.snapshot();
        if conn.readiness != ConnectionReadiness::Verified {
            return false;
        }
        let Some(token) = conn.token.as_ref() else {
            return false;
        };
        self.battery_setup(token)
            .is_some_and(|setup| setup.needs_review)
    }

    /// Returns the currently applied battery estimator settings for the active connection.
    #[must_use]
    pub fn battery_estimator_settings(&self) -> BatteryEstimatorSettings {
        self.battery_estimator.settings
    }

    /// Applies per-device battery estimator settings (e.g. opt-in toggle, chemistry override,
    /// mode) and returns the updated projection.
    pub fn set_battery_estimator_settings(
        &mut self,
        settings: BatteryEstimatorSettings,
    ) -> BatteryEstimatorProjection {
        self.battery_estimator.settings = settings;
        if let Some(engine) = &mut self.battery_estimator.engine {
            engine.update_settings(settings);
        }
        if self.is_battery_estimator_verified() {
            self.refresh_battery_estimator_context();
        }
        self.battery_estimator_projection()
    }

    /// Restores persisted `ESR`/`OCV`/Coulomb state if its `pack_fingerprint` matches the active
    /// pack.
    pub fn restore_battery_estimator_state(
        &mut self,
        state: &BatteryEstimatorPersistedState,
    ) -> BatteryEstimatorRestoreOutcome {
        self.restore_battery_estimator_state_at(state, None)
    }

    /// Restores persisted `ESR`/`OCV`/Coulomb state using `now_wall_ms` to age the restored `ESR`
    /// fit and validate restored Coulomb `SoC` age and plausibility.
    pub fn restore_battery_estimator_state_at(
        &mut self,
        state: &BatteryEstimatorPersistedState,
        now_wall_ms: Option<u64>,
    ) -> BatteryEstimatorRestoreOutcome {
        if !self.is_battery_estimator_verified() {
            return BatteryEstimatorRestoreOutcome::IneligiblePack;
        }
        self.refresh_battery_estimator_context();
        match &mut self.battery_estimator.engine {
            Some(engine) => engine.restore_persisted_state_at(state, now_wall_ms),
            None => BatteryEstimatorRestoreOutcome::IneligiblePack,
        }
    }

    /// Returns `true` when persisted state for `(device_identity, pack_fingerprint)` has already
    /// been checked or restored during this connection attempt.
    #[must_use]
    pub fn battery_estimator_state_synced_for(
        &self,
        device_identity: &str,
        pack_fingerprint: u64,
    ) -> bool {
        self.battery_estimator
            .synced_state_key
            .as_ref()
            .is_some_and(|(id, fp)| id == device_identity && *fp == pack_fingerprint)
    }

    /// Marks `(device_identity, pack_fingerprint)` as having completed its initial database sync
    /// for this connection attempt so later preference edits never roll back live learning.
    pub fn mark_battery_estimator_state_synced(
        &mut self,
        device_identity: &str,
        pack_fingerprint: u64,
    ) {
        self.battery_estimator.synced_state_key =
            Some((device_identity.to_owned(), pack_fingerprint));
    }

    /// Returns `true` when the estimator is enabled and has completed state sync for the current
    /// pack fingerprint under `device_identity`.
    #[must_use]
    pub fn can_persist_battery_estimator_state(&self, device_identity: &str) -> bool {
        if !self.battery_estimator.settings.enabled {
            return false;
        }
        let current_fp = self.battery_estimator_pack_fingerprint();
        self.battery_estimator_state_synced_for(device_identity, current_fp)
    }

    /// Exports current persistable `ESR`/`OCV`/Coulomb state tagged with the active
    /// `pack_fingerprint`.
    #[must_use]
    pub fn export_battery_estimator_state(
        &self,
        updated_at_ms: u64,
    ) -> BatteryEstimatorPersistedState {
        match &self.battery_estimator.engine {
            Some(engine) => engine.export_persisted_state(updated_at_ms),
            None => BatteryEstimatorPersistedState {
                pack_fingerprint: 0,
                updated_at_ms,
                esr: None,
                ocv: None,
                soc: None,
            },
        }
    }

    /// Returns the active pack fingerprint used to isolate persisted estimator state.
    #[must_use]
    pub fn battery_estimator_pack_fingerprint(&self) -> u64 {
        self.battery_estimator_pack_fingerprint_for(&self.battery_estimator.settings)
    }

    /// Returns the pack fingerprint that would apply under `settings` without mutating the live
    /// engine state.
    #[must_use]
    pub fn battery_estimator_pack_fingerprint_for(
        &self,
        settings: &BatteryEstimatorSettings,
    ) -> u64 {
        if self.is_battery_estimator_verified() {
            let context = self.derive_battery_estimator_context_for(settings);
            return context.pack_fingerprint;
        }
        self.battery_estimator
            .engine
            .as_ref()
            .map_or(0, |engine| engine.context().pack_fingerprint)
    }

    /// Resets live `ESR`, `OCV`, and Coulomb estimator state while preserving current settings.
    pub fn reset_battery_estimator(&mut self) {
        self.battery_estimator.reset_telemetry_clocks();
        if let Some(engine) = &mut self.battery_estimator.engine {
            engine.reset();
        }
    }

    /// Explicitly anchors the hybrid Coulomb counter at 100% after a verified full charge.
    pub fn anchor_battery_estimator_full_charge(&mut self) -> bool {
        if !self.is_battery_estimator_verified() {
            return false;
        }
        self.refresh_battery_estimator_context();
        match &mut self.battery_estimator.engine {
            Some(engine) => engine.anchor_full_charge(),
            None => false,
        }
    }

    pub(super) fn refresh_battery_estimator_context(&mut self) {
        if !self.is_battery_estimator_verified() {
            return;
        }
        let context = self.derive_battery_estimator_context();
        self.battery_estimator.apply_context(context);
    }

    pub(super) fn step_battery_estimator(
        &mut self,
        token: &ConnectionAttemptToken,
        telemetry: &TelemetrySnapshot,
        observed_at: Option<MonotonicTimestamp>,
    ) {
        if !self.session_state().connection.is_verified(token) {
            return;
        }
        let Some(input_ms) = observed_at.map(MonotonicTimestamp::as_milliseconds) else {
            return;
        };
        let fallback_ms = telemetry
            .at_ms
            .map_or(input_ms, MonotonicTimestamp::as_milliseconds);
        let has_trusted_v = trusted_pack_voltage_mv(telemetry).is_some();
        let has_trusted_i = telemetry
            .battery_current
            .is_some_and(|m| m.verification.is_trusted() && is_signed_battery_current(m.value));
        let v_at_ms = has_trusted_v.then(|| {
            telemetry
                .voltage_observed_at_ms
                .map_or(fallback_ms, MonotonicTimestamp::as_milliseconds)
        });
        let i_at_ms = has_trusted_i.then(|| {
            telemetry
                .battery_current_observed_at_ms
                .map_or(fallback_ms, MonotonicTimestamp::as_milliseconds)
        });
        let now_ms = input_ms.max(v_at_ms.unwrap_or(0)).max(i_at_ms.unwrap_or(0));
        let fresh_window = cutout_ride_maps::TELEMETRY_FRESHNESS_MILLISECONDS;
        let v_fresh = v_at_ms.is_some_and(|t| now_ms >= t && now_ms - t <= fresh_window);
        let i_fresh = i_at_ms.is_some_and(|t| now_ms >= t && now_ms - t <= fresh_window);

        self.battery_estimator.observe_evidence(telemetry);
        if !v_fresh {
            self.battery_estimator.last_observed_voltage_mv = None;
        }
        self.refresh_battery_estimator_context();
        if !self.battery_estimator.is_active() {
            return;
        }

        let new_v = v_at_ms.is_some_and(|t| {
            v_fresh
                && self
                    .battery_estimator
                    .last_voltage_observed_at_ms
                    .is_none_or(|prev| t > prev)
        });
        let new_i = i_at_ms.is_some_and(|t| {
            i_fresh
                && self
                    .battery_estimator
                    .last_current_observed_at_ms
                    .is_none_or(|prev| t > prev)
        });

        if !new_v && !new_i {
            if (!v_fresh || !i_fresh) && !self.battery_estimator.stale_notified {
                if let Some(engine) = &mut self.battery_estimator.engine {
                    engine.notify_stale_telemetry(v_fresh, i_fresh);
                }
                self.battery_estimator.stale_notified = true;
            }
            return;
        }

        let sample_ms = match (
            new_v.then_some(v_at_ms).flatten(),
            new_i.then_some(i_at_ms).flatten(),
        ) {
            (Some(vt), Some(it)) => vt.max(it),
            (Some(vt), None) => vt,
            (None, Some(it)) => it,
            (None, None) => return,
        };
        if self
            .battery_estimator
            .last_stepped_at_ms
            .is_some_and(|prev| sample_ms <= prev)
        {
            return;
        }

        let v_ok_at_sample =
            v_at_ms.is_some_and(|t| sample_ms >= t && sample_ms - t <= fresh_window);
        let i_ok_at_sample =
            i_at_ms.is_some_and(|t| sample_ms >= t && sample_ms - t <= fresh_window);
        let mut sample = sample_from_telemetry(telemetry, MonotonicTimestamp::new(sample_ms));
        if !v_ok_at_sample {
            sample.pack_voltage_mv = None;
        }
        if !i_ok_at_sample {
            sample.pack_current = None;
        }
        if new_v {
            self.battery_estimator.last_voltage_observed_at_ms = v_at_ms;
        }
        if new_i {
            self.battery_estimator.last_current_observed_at_ms = i_at_ms;
        }
        self.battery_estimator.last_stepped_at_ms = Some(sample_ms);
        self.battery_estimator.stale_notified = !(v_ok_at_sample && i_ok_at_sample);
        self.battery_estimator.step_sample(sample);
    }

    fn is_battery_estimator_verified(&self) -> bool {
        let conn = self.session_state().connection.snapshot();
        conn.readiness == ConnectionReadiness::Verified && conn.token.is_some()
    }

    fn derive_battery_estimator_context(&self) -> BatteryEstimatorPackContext {
        self.derive_battery_estimator_context_for(&self.battery_estimator.settings)
    }

    fn derive_battery_estimator_context_for(
        &self,
        settings: &BatteryEstimatorSettings,
    ) -> BatteryEstimatorPackContext {
        let conn = self.snapshot();
        let Some(token) = conn.connection.token.as_ref() else {
            return BatteryEstimatorPackContext::default();
        };
        if conn.connection.readiness != ConnectionReadiness::Verified {
            return BatteryEstimatorPackContext::default();
        }
        let Some(identity) = conn.identity else {
            return BatteryEstimatorPackContext::default();
        };

        let is_vesc = identity.protocol == ProtocolFamily::Vesc;
        let vesc_config = is_vesc
            .then(|| self.vesc_motor_configuration(token))
            .flatten();
        let vesc_profile = is_vesc
            .then_some(self.battery_estimator.vesc_board_profile)
            .flatten();
        let setup = self.battery_setup(token);
        let setup_revision = setup.as_ref().map_or(0, |s| s.revision);
        let needs_review = setup.as_ref().is_some_and(|s| s.needs_review);

        let chemistry = derive_context_chemistry(
            identity.protocol,
            identity.model,
            setup.as_ref(),
            vesc_config,
            needs_review,
        );
        let resolved_chemistry = settings.resolved_chemistry(chemistry);
        let series_cells = derive_series_cells(
            identity.model,
            setup.as_ref(),
            vesc_config,
            vesc_profile,
            needs_review,
        );
        let rated_capacity_milliamp_hours = derive_rated_capacity_mah(
            setup.as_ref(),
            vesc_config,
            vesc_profile,
            self.default_charge_profile(),
            series_cells,
            resolved_chemistry,
            needs_review,
        );
        let config_key = vesc_config
            .as_ref()
            .and_then(VescMotorConfiguration::battery_configuration_key)
            .or_else(|| {
                setup
                    .as_ref()
                    .and_then(|s| s.saved.as_ref())
                    .and_then(|draft| draft.configuration_key().map(ToOwned::to_owned))
            });
        let pack_fingerprint = compute_pack_fingerprint(
            token.platform_identifier(),
            identity,
            setup_revision,
            config_key.as_deref(),
            series_cells,
            resolved_chemistry,
            rated_capacity_milliamp_hours,
            needs_review,
        );
        let device_reports_voltage = self.battery_estimator.observed_voltage
            || protocol_reports_voltage(identity.protocol, identity.model);
        let device_reports_signed_battery_current = derive_reports_signed_current(
            identity.protocol,
            vesc_profile,
            self.battery_estimator.observed_signed_current,
        );

        BatteryEstimatorPackContext {
            pack_fingerprint,
            device_reports_voltage,
            device_reports_signed_battery_current,
            chemistry,
            series_cells,
            parallel_cells: None,
            rated_capacity_milliamp_hours,
            baseline_pack_resistance_milliohms: None,
            filter_profile: BatteryEsrFilterProfile::BleTelemetry,
        }
    }
}

const fn is_signed_battery_current(current: BatteryCurrent) -> bool {
    match current {
        BatteryCurrent::Zero | BatteryCurrent::In(_) | BatteryCurrent::Out(_) => true,
        BatteryCurrent::Unknown(_) => false,
    }
}

const fn is_nonzero_signed_battery_current(current: BatteryCurrent) -> bool {
    match current {
        BatteryCurrent::In(_) | BatteryCurrent::Out(_) => true,
        BatteryCurrent::Zero | BatteryCurrent::Unknown(_) => false,
    }
}

fn trusted_pack_voltage_mv(telemetry: &TelemetrySnapshot) -> Option<u32> {
    telemetry
        .voltage
        .filter(|m| m.verification.is_trusted())
        .and_then(|m| u32::try_from(m.value.as_millivolts()).ok())
        .filter(|&mv| mv > 0)
}

/// Resolves the baseline wheel/controller battery percentage shown as `Reported` alongside the
/// estimator's output. Prefers trusted hardware-reported `SoC` and falls back to the protocol's
/// `battery_level_estimated` (`Measured::estimated(...)` on Veteran/NOSFET and Begode) to match
/// the Ride cockpit.
fn baseline_reported_soc(telemetry: &TelemetrySnapshot) -> Option<BatteryLevel> {
    telemetry
        .battery_level_reported
        .filter(|m| m.verification.is_trusted())
        .or(telemetry.battery_level_estimated)
        .map(|m| m.value)
}

fn sample_from_telemetry(
    telemetry: &TelemetrySnapshot,
    observed_at: MonotonicTimestamp,
) -> BatteryEstimatorSample {
    let pack_voltage_mv = trusted_pack_voltage_mv(telemetry);
    let pack_current = telemetry
        .battery_current
        .filter(|m| m.verification.is_trusted() && is_signed_battery_current(m.value))
        .map(|m| m.value);
    let reported_soc = baseline_reported_soc(telemetry);
    let temperature = telemetry
        .battery_temperature
        .or(telemetry.controller_temperature)
        .filter(|m| m.verification.is_trusted())
        .map(|m| m.value);
    let fault_active = match telemetry.ride_warning {
        Some(RideWarning::Error | RideWarning::BmsConnection) => true,
        _ => false,
    };

    BatteryEstimatorSample {
        monotonic_ms: observed_at.as_milliseconds(),
        pack_voltage_mv,
        pack_current,
        reported_soc,
        temperature,
        fault_active,
        hardware_delta_ah: None,
    }
}

fn protocol_reports_voltage(
    protocol: ProtocolFamily,
    model: Option<&'static ModelRegistryEntry>,
) -> bool {
    match protocol {
        ProtocolFamily::Vesc
        | ProtocolFamily::VeteranLeaperkimNosfet
        | ProtocolFamily::BegodeGotway
        | ProtocolFamily::Backfire => true,
        ProtocolFamily::Catalog(_) => model.is_some_and(|entry| entry.battery.is_some()),
    }
}

const fn derive_reports_signed_current(
    protocol: ProtocolFamily,
    vesc_profile: Option<VescBoardProfile>,
    observed_signed_current: bool,
) -> bool {
    match protocol {
        ProtocolFamily::Vesc => match vesc_profile {
            Some(profile) => profile.reports_battery_current,
            None => observed_signed_current,
        },
        ProtocolFamily::VeteranLeaperkimNosfet
        | ProtocolFamily::BegodeGotway
        | ProtocolFamily::Backfire
        | ProtocolFamily::Catalog(_) => observed_signed_current,
    }
}

fn derive_context_chemistry(
    protocol: ProtocolFamily,
    model: Option<&'static ModelRegistryEntry>,
    setup: Option<&BatterySetup>,
    vesc_config: Option<VescMotorConfiguration>,
    needs_review: bool,
) -> BatteryEstimatorChemistry {
    if protocol == ProtocolFamily::Vesc {
        return match vesc_config.map(|config| config.battery_type) {
            Some(VescBatteryType::LiIon) => BatteryEstimatorChemistry::LiIon,
            Some(VescBatteryType::LiIron) => BatteryEstimatorChemistry::LiFePO4,
            Some(VescBatteryType::LeadAcid) => BatteryEstimatorChemistry::LeadAcid,
            Some(VescBatteryType::Other(_)) | None => BatteryEstimatorChemistry::Unknown,
        };
    }

    if needs_review {
        return BatteryEstimatorChemistry::Unknown;
    }

    let is_stock_or_unset = match setup.and_then(|s| s.saved.as_ref()) {
        None => true,
        Some(draft) => match draft.selection() {
            BatteryPackSelection::StockVariant { .. } => true,
            BatteryPackSelection::DirectWattHours { .. }
            | BatteryPackSelection::AmpHoursAtNominalVoltage { .. } => false,
        },
    };
    if !is_stock_or_unset {
        return BatteryEstimatorChemistry::Unknown;
    }

    let observed = BatteryTopologyEvidence {
        series_cells: setup
            .and_then(|s| s.reported_series)
            .map(|series| u16::from(series.get())),
        parallel_strings: None,
    };
    model
        .and_then(|entry| resolve_stock_pack_chemistry(entry, observed))
        .unwrap_or(BatteryEstimatorChemistry::Unknown)
}

fn derive_series_cells(
    model: Option<&'static ModelRegistryEntry>,
    setup: Option<&BatterySetup>,
    vesc_config: Option<VescMotorConfiguration>,
    vesc_profile: Option<VescBoardProfile>,
    needs_review: bool,
) -> Option<u8> {
    let reported = setup.and_then(|s| s.reported_series).map(SeriesCount::get);
    let from_vesc_config = vesc_config
        .and_then(|c| c.series_cells)
        .map(SeriesCount::get);
    let from_vesc_profile = vesc_profile
        .and_then(|p| p.battery_profile)
        .map(|b| b.series_cells.get());
    let from_saved = if needs_review {
        None
    } else {
        setup
            .and_then(|s| s.saved.as_ref())
            .and_then(BatteryPackDraft::confirmed_series_cells)
            .map(SeriesCount::get)
    };
    let from_catalog = model
        .and_then(|m| m.battery.as_ref())
        .filter(|b| b.verification.is_trusted())
        .map(|b| b.series_cells.get());

    reported
        .or(from_vesc_config)
        .or(from_vesc_profile)
        .or(from_saved)
        .or(from_catalog)
        .filter(|&cells| cells > 0)
}

fn derive_rated_capacity_mah(
    setup: Option<&BatterySetup>,
    vesc_config: Option<VescMotorConfiguration>,
    vesc_profile: Option<VescBoardProfile>,
    default_charge_profile: Option<ChargeProfile>,
    series_cells: Option<u8>,
    resolved_chemistry: BatteryEstimatorChemistry,
    needs_review: bool,
) -> Option<u32> {
    // Pause Coulomb integration whenever the installed pack conflicts with live evidence.
    if needs_review {
        return None;
    }

    if let Some(draft) = setup.and_then(|s| s.saved.as_ref()) {
        return match draft.selection() {
            BatteryPackSelection::AmpHoursAtNominalVoltage {
                milli_amp_hours, ..
            } => Some(*milli_amp_hours).filter(|&mah| mah > 0),
            BatteryPackSelection::DirectWattHours { .. }
            | BatteryPackSelection::StockVariant { .. } => {
                setup.and_then(|s| s.effective).and_then(|energy| {
                    energy_wh_to_milliamp_hours(energy, series_cells, resolved_chemistry)
                })
            }
        };
    }

    vesc_config
        .and_then(|c| c.configured_capacity)
        .map(Capacity::as_milliamp_hours)
        .filter(|&mah| mah > 0)
        .or_else(|| {
            default_charge_profile
                .map(|profile| profile.usable_capacity.as_milliamp_hours())
                .filter(|&mah| mah > 0)
        })
        .or_else(|| {
            vesc_profile
                .and_then(|p| p.charge_profile)
                .map(|profile| profile.usable_capacity.as_milliamp_hours())
                .filter(|&mah| mah > 0)
        })
        .or_else(|| {
            setup.and_then(|s| s.effective).and_then(|energy| {
                energy_wh_to_milliamp_hours(energy, series_cells, resolved_chemistry)
            })
        })
}

const fn nominal_cell_millivolts(chemistry: BatteryEstimatorChemistry) -> Option<u32> {
    match chemistry {
        BatteryEstimatorChemistry::LiIon | BatteryEstimatorChemistry::LiPo => Some(3_700),
        BatteryEstimatorChemistry::LiFePO4 => Some(3_200),
        BatteryEstimatorChemistry::LeadAcid => Some(2_230),
        BatteryEstimatorChemistry::Unknown => None,
    }
}

fn energy_wh_to_milliamp_hours(
    energy: Energy,
    series_cells: Option<u8>,
    chemistry: BatteryEstimatorChemistry,
) -> Option<u32> {
    let wh = energy.as_watt_hours();
    let cells = series_cells.filter(|&c| c > 0)?;
    let nominal_cell_mv = nominal_cell_millivolts(chemistry)?;
    if wh == 0 {
        return None;
    }
    let nominal_pack_mv = u128::from(nominal_cell_mv).checked_mul(u128::from(cells))?;
    let microwatt_hours = u128::from(wh).checked_mul(1_000_000)?;
    let rounded_mah = microwatt_hours.checked_add(nominal_pack_mv / 2)? / nominal_pack_mv;
    u32::try_from(rounded_mah).ok().filter(|&mah| mah > 0)
}

#[allow(clippy::too_many_arguments)]
fn compute_pack_fingerprint(
    platform_identifier: &str,
    identity: DeviceSessionIdentity,
    setup_revision: u64,
    configuration_key: Option<&str>,
    series_cells: Option<u8>,
    resolved_chemistry: BatteryEstimatorChemistry,
    rated_capacity_milliamp_hours: Option<u32>,
    needs_review: bool,
) -> u64 {
    let mut hash = FNV1A_OFFSET_BASIS;
    fnv_write_bytes(&mut hash, FINGERPRINT_DOMAIN);
    fnv_write_str(&mut hash, platform_identifier);
    fnv_write_str(&mut hash, identity.protocol.as_str());
    match identity.model {
        Some(model) => {
            fnv_write_bytes(&mut hash, &[1]);
            fnv_write_str(&mut hash, model.manufacturer.as_str());
            fnv_write_str(&mut hash, model.model.as_str());
        }
        None => fnv_write_bytes(&mut hash, &[0]),
    }
    fnv_write_bytes(&mut hash, &setup_revision.to_le_bytes());
    match configuration_key {
        Some(key) => {
            fnv_write_bytes(&mut hash, &[1]);
            fnv_write_str(&mut hash, key);
        }
        None => fnv_write_bytes(&mut hash, &[0]),
    }
    match series_cells {
        Some(cells) => fnv_write_bytes(&mut hash, &[1, cells]),
        None => fnv_write_bytes(&mut hash, &[0]),
    }
    fnv_write_str(&mut hash, resolved_chemistry.as_str());
    match rated_capacity_milliamp_hours {
        Some(mah) => {
            fnv_write_bytes(&mut hash, &[1]);
            fnv_write_bytes(&mut hash, &mah.to_le_bytes());
        }
        None => fnv_write_bytes(&mut hash, &[0]),
    }
    fnv_write_bytes(&mut hash, &[u8::from(needs_review)]);
    hash
}

fn fnv_write_str(hash: &mut u64, value: &str) {
    let len = u64::try_from(value.len()).unwrap_or(u64::MAX);
    fnv_write_bytes(hash, &len.to_le_bytes());
    fnv_write_bytes(hash, value.as_bytes());
}

fn fnv_write_bytes(hash: &mut u64, bytes: &[u8]) {
    for &byte in bytes {
        *hash ^= u64::from(byte);
        *hash = hash.wrapping_mul(FNV1A_PRIME);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cutout_core::{
        BatteryEstimatedSocSource, BatteryEstimatorMode, BatteryEstimatorTier, Distance,
        MonotonicMillisDto, SessionInputDto,
    };
    use cutout_protocols::{
        DeviceDetectionEvent, GearRatioDenominator, MotorPolePairs, VESC_NOTIFY_CHANNEL,
        VescValuesMask, crc16_xmodem,
    };
    use libcutout_persistence::GarageBatteryPackSnapshot;

    const VESC_COMM_GET_MCCONF: u8 = 14;
    const VESC_MCCONF_SIGNATURE_V7: u32 = 1_470_992_211;
    const VESC_MCCONF_SETUP_OFFSET_V7: usize = 452;

    const VESC_REPLY: &[u8] = &[
        2, 20, 157, 7, 1, 2, 97, 98, 99, 49, 50, 51, 0, 117, 115, 101, 114, 104, 97, 115, 104, 0,
        38, 208, 3,
    ];

    fn attempt_token(session: &ApplicationDeviceSession) -> ConnectionAttemptToken {
        session
            .snapshot()
            .connection
            .token
            .expect("attempt token should exist")
    }

    fn vesc_profile(reports_current: bool, series: u8) -> VescBoardProfile {
        let profile = VescBoardProfile::new(
            MotorPolePairs::new(1),
            GearRatioDenominator::new(1),
            Distance::from_millimetres(60),
        )
        .with_vesc_battery_type(VescBatteryType::LiIon, SeriesCount::new(series));
        if reports_current {
            profile.with_reported_battery_current()
        } else {
            profile
        }
    }

    fn connect_vesc(
        session: &mut ApplicationDeviceSession,
        platform_id: &str,
        profile: Option<VescBoardProfile>,
        at_ms: u64,
    ) -> ConnectionAttemptToken {
        session.begin_attempt(platform_id.to_owned(), MonotonicTimestamp::new(at_ms));
        let token = attempt_token(session);
        session.connected(&token);
        if let Some(profile) = profile {
            assert!(session.configure_vesc_board_profile(&token, profile));
        }
        let _ = session.observe_for_attempt(
            &token,
            DeviceDetectionEvent::Notification { bytes: VESC_REPLY },
        );
        session.resolve(&token, false, MonotonicTimestamp::new(at_ms + 1));
        let _ = session.ingest(
            &token,
            &SessionInputDto::LinkUp {
                monotonic_ms: MonotonicMillisDto {
                    milliseconds: at_ms + 1,
                },
                max_write_len: None,
            },
        );
        token
    }

    fn build_vesc_values_frame(voltage_dv: i16, input_current_ca: i32) -> Vec<u8> {
        let mask = VescValuesMask::AVG_CURRENT_INPUT | VescValuesMask::VOLTAGE_IN;
        let mut payload = Vec::with_capacity(11);
        payload.push(50_u8);
        payload.extend_from_slice(&mask.bits().to_be_bytes());
        payload.extend_from_slice(&input_current_ca.to_be_bytes());
        payload.extend_from_slice(&voltage_dv.to_be_bytes());
        let crc = crc16_xmodem(&payload);
        let mut frame = Vec::with_capacity(payload.len() + 5);
        frame.push(2_u8);
        frame.push(u8::try_from(payload.len()).expect("payload fits in u8"));
        frame.extend_from_slice(&payload);
        frame.extend_from_slice(&crc.to_be_bytes());
        frame.push(3_u8);
        frame
    }

    fn build_vesc_mcconf_frame(battery_type: u8, battery_cells: u8, capacity_ah: f32) -> Vec<u8> {
        let mut payload = Vec::with_capacity(1 + VESC_MCCONF_SETUP_OFFSET_V7 + 15);
        payload.push(VESC_COMM_GET_MCCONF);
        payload.extend_from_slice(&VESC_MCCONF_SIGNATURE_V7.to_be_bytes());
        payload.resize(1 + VESC_MCCONF_SETUP_OFFSET_V7, 0_u8);
        payload.push(14_u8);
        payload.extend_from_slice(&1.0_f32.to_bits().to_be_bytes());
        payload.extend_from_slice(&0.28_f32.to_bits().to_be_bytes());
        payload.push(battery_type);
        payload.push(battery_cells);
        payload.extend_from_slice(&capacity_ah.to_bits().to_be_bytes());
        let crc = crc16_xmodem(&payload);
        let len = u16::try_from(payload.len()).expect("mcconf payload fits in u16");
        let mut frame = Vec::with_capacity(payload.len() + 6);
        frame.push(3_u8);
        frame.extend_from_slice(&len.to_be_bytes());
        frame.extend_from_slice(&payload);
        frame.extend_from_slice(&crc.to_be_bytes());
        frame.push(3_u8);
        frame
    }

    fn ingest_vesc_mcconf(
        session: &mut ApplicationDeviceSession,
        token: &ConnectionAttemptToken,
        battery_type: u8,
        battery_cells: u8,
        capacity_ah: f32,
        at_ms: u64,
    ) {
        let bytes = build_vesc_mcconf_frame(battery_type, battery_cells, capacity_ah);
        let _ = session.ingest(
            token,
            &SessionInputDto::Notification {
                service: None,
                channel: VESC_NOTIFY_CHANNEL.as_bytes(),
                bytes,
                monotonic_ms: MonotonicMillisDto {
                    milliseconds: at_ms,
                },
            },
        );
    }

    fn ingest_vesc_values(
        session: &mut ApplicationDeviceSession,
        token: &ConnectionAttemptToken,
        voltage_dv: i16,
        input_current_ca: i32,
        at_ms: u64,
    ) {
        let bytes = build_vesc_values_frame(voltage_dv, input_current_ca);
        let _ = session.ingest(
            token,
            &SessionInputDto::Notification {
                service: None,
                channel: VESC_NOTIFY_CHANNEL.as_bytes(),
                bytes,
                monotonic_ms: MonotonicMillisDto {
                    milliseconds: at_ms,
                },
            },
        );
    }

    fn saved_pack_snapshot(
        platform_id: &str,
        revision: u64,
        series: u8,
        milli_amp_hours: u32,
        nominal_voltage_millivolts: u32,
    ) -> GarageBatteryPackSnapshot {
        let draft = BatteryPackDraft::new(
            BatteryPackSelection::AmpHoursAtNominalVoltage {
                milli_amp_hours,
                nominal_voltage_millivolts,
            },
            Some(SeriesCount::new(series)),
            None,
        )
        .expect("valid draft");
        GarageBatteryPackSnapshot {
            platform_identifier: platform_id.to_owned(),
            revision,
            draft: Some(draft),
        }
    }

    #[test]
    fn default_disabled_stays_strictly_inactive_on_telemetry_ingest() {
        let mut session = ApplicationDeviceSession::default();
        let token = connect_vesc(&mut session, "vesc-a", Some(vesc_profile(true, 20)), 1);

        assert!(!session.battery_estimator_settings().enabled);
        assert!(session.battery_estimator_eligibility().show_in_settings);

        for step in 0..10_u64 {
            let current = if step % 2 == 0 { 1_500 } else { 200 };
            let voltage = if step % 2 == 0 { 740 } else { 760 };
            ingest_vesc_values(&mut session, &token, voltage, current, 100 + step * 250);
        }

        let projection = session.battery_estimator_projection();
        assert!(!projection.enabled);
        assert!(!projection.active);
        assert_eq!(
            projection.selected_soc_source,
            BatteryEstimatedSocSource::Inactive
        );
        assert_eq!(projection.learned_esr_milliohms, None);
    }

    #[test]
    fn ineligible_without_signed_current_and_eligible_with_vesc_profile() {
        let mut session = ApplicationDeviceSession::default();
        assert!(!session.battery_estimator_eligibility().show_in_settings);

        let token = connect_vesc(&mut session, "vesc-no-i", Some(vesc_profile(false, 20)), 1);
        assert!(!session.battery_estimator_eligibility().show_in_settings);
        assert_eq!(
            session.battery_estimator_eligibility().max_supported_tier,
            BatteryEstimatorTier::Ineligible
        );
        ingest_vesc_values(&mut session, &token, 760, 1_000, 100);
        assert!(!session.battery_estimator_eligibility().show_in_settings);

        let token_with_i = connect_vesc(
            &mut session,
            "vesc-with-i",
            Some(vesc_profile(true, 20)),
            200,
        );
        assert!(session.battery_estimator_eligibility().show_in_settings);
        assert!(
            session
                .battery_estimator_eligibility()
                .max_supported_tier
                .show_in_settings()
        );
        ingest_vesc_values(&mut session, &token_with_i, 760, 1_000, 300);
        assert!(session.battery_estimator_eligibility().show_in_settings);
    }

    #[test]
    fn ambiguous_chemistry_stays_unknown_until_lipo_override_unlocks_ocv_learning() {
        let mut session = ApplicationDeviceSession::default();
        let token = connect_vesc(&mut session, "vesc-chem", Some(vesc_profile(true, 20)), 1);
        assert!(
            session
                .apply_battery_setup(
                    &token,
                    saved_pack_snapshot("vesc-chem", 1, 20, 10_000, 74_000)
                )
                .is_some()
        );

        let before = session.battery_estimator_eligibility();
        assert!(before.missing_for_voltage_soc.chemistry);
        assert!(before.missing_for_coulomb.chemistry);
        assert!(!before.supports_ocv_learning);
        assert_eq!(before.max_supported_tier, BatteryEstimatorTier::EsrOnly);

        let mut settings = session.battery_estimator_settings();
        settings.enabled = true;
        settings.mode = BatteryEstimatorMode::Coulomb;
        settings.chemistry_override = Some(BatteryEstimatorChemistry::LiPo);
        let proj = session.set_battery_estimator_settings(settings);

        assert!(proj.eligibility.supports_ocv_learning);
        assert_eq!(
            proj.eligibility.max_supported_tier,
            BatteryEstimatorTier::FullHybridWithOcvLearning
        );
    }

    #[test]
    fn pack_conflict_needs_review_withholds_capacity_and_pauses_coulomb() {
        let mut session = ApplicationDeviceSession::default();
        let token = connect_vesc(
            &mut session,
            "vesc-conflict",
            Some(vesc_profile(true, 20)),
            1,
        );
        ingest_vesc_mcconf(&mut session, &token, 0, 20, 10.0, 10);
        assert!(
            session
                .apply_battery_setup(
                    &token,
                    saved_pack_snapshot("vesc-conflict", 1, 18, 10_000, 66_600)
                )
                .is_some()
        );
        let setup = session.battery_setup(&token).expect("setup available");
        assert!(setup.needs_review);
        assert!(session.battery_estimator_needs_pack_review());

        let mut settings = session.battery_estimator_settings();
        settings.enabled = true;
        settings.chemistry_override = Some(BatteryEstimatorChemistry::LiIon);
        let proj = session.set_battery_estimator_settings(settings);

        assert!(proj.eligibility.missing_for_coulomb.rated_capacity);
        assert_eq!(
            proj.eligibility.max_supported_tier,
            BatteryEstimatorTier::EsrAndVoltageSoc
        );
        assert!(!session.anchor_battery_estimator_full_charge());
    }

    #[test]
    fn non_vesc_zero_current_alone_does_not_establish_signed_current_eligibility() {
        use cutout_core::{Measured, VerificationStatus, Voltage};

        let mut zero_only = BatteryEstimatorSessionState::default();
        let mut telemetry = TelemetrySnapshot {
            voltage: Some(Measured::reported(Voltage::from_millivolts(84_000))),
            battery_current: Some(Measured::reported(BatteryCurrent::Zero)),
            ..TelemetrySnapshot::default()
        };
        zero_only.observe_evidence(&telemetry);
        assert!(zero_only.observed_voltage);
        assert!(!zero_only.observed_signed_current);
        assert!(!derive_reports_signed_current(
            ProtocolFamily::VeteranLeaperkimNosfet,
            None,
            zero_only.observed_signed_current,
        ));
        assert!(!derive_reports_signed_current(
            ProtocolFamily::BegodeGotway,
            None,
            zero_only.observed_signed_current,
        ));

        telemetry.battery_current = Some(Measured::reported(BatteryCurrent::unknown(5_000)));
        zero_only.observe_evidence(&telemetry);
        assert!(!zero_only.observed_signed_current);

        let mut untrusted = BatteryEstimatorSessionState::default();
        let mut unverified_out = Measured::reported(BatteryCurrent::current_out(5_000));
        unverified_out.verification = VerificationStatus::Unverified;
        telemetry.battery_current = Some(unverified_out);
        untrusted.observe_evidence(&telemetry);
        assert!(!untrusted.observed_signed_current);

        let mut with_out = BatteryEstimatorSessionState::default();
        telemetry.battery_current = Some(Measured::reported(BatteryCurrent::current_out(5_000)));
        with_out.observe_evidence(&telemetry);
        assert!(with_out.observed_signed_current);
        assert!(derive_reports_signed_current(
            ProtocolFamily::VeteranLeaperkimNosfet,
            None,
            with_out.observed_signed_current,
        ));

        let mut with_in = BatteryEstimatorSessionState::default();
        telemetry.battery_current = Some(Measured::reported(BatteryCurrent::current_in(2_000)));
        with_in.observe_evidence(&telemetry);
        assert!(with_in.observed_signed_current);
        assert!(derive_reports_signed_current(
            ProtocolFamily::BegodeGotway,
            None,
            with_in.observed_signed_current,
        ));

        let vesc_reports_current = vesc_profile(true, 20);
        assert!(derive_reports_signed_current(
            ProtocolFamily::Vesc,
            Some(vesc_reports_current),
            false,
        ));
    }

    #[test]
    fn stock_catalog_chemistry_resolves_verified_models_and_guards_overrides() {
        let custom_saved = BatterySetup::test_with_saved(
            Some(
                BatteryPackDraft::new(
                    BatteryPackSelection::AmpHoursAtNominalVoltage {
                        milli_amp_hours: 10_000,
                        nominal_voltage_millivolts: 111_000,
                    },
                    Some(SeriesCount::new(30)),
                    None,
                )
                .expect("valid custom pack draft"),
            ),
            Some(SeriesCount::new(30)),
        );
        let stock_saved = BatterySetup::test_with_saved(
            Some(
                BatteryPackDraft::new(
                    BatteryPackSelection::StockVariant {
                        variant_key: "nosfet-aero".to_owned(),
                        advertised_wh: 1_110,
                    },
                    Some(SeriesCount::new(30)),
                    None,
                )
                .expect("valid stock pack draft"),
            ),
            Some(SeriesCount::new(30)),
        );
        assert_eq!(
            derive_context_chemistry(
                ProtocolFamily::VeteranLeaperkimNosfet,
                Some(&cutout_protocols::NOSFET_AERO_REGISTRY_ENTRY),
                None,
                None,
                false,
            ),
            BatteryEstimatorChemistry::LiIon
        );
        assert_eq!(
            derive_context_chemistry(
                ProtocolFamily::VeteranLeaperkimNosfet,
                Some(&cutout_protocols::NOSFET_AERO_REGISTRY_ENTRY),
                Some(&stock_saved),
                None,
                false,
            ),
            BatteryEstimatorChemistry::LiIon
        );
        assert_eq!(
            derive_context_chemistry(
                ProtocolFamily::VeteranLeaperkimNosfet,
                Some(&cutout_protocols::NOSFET_AERO_REGISTRY_ENTRY),
                Some(&custom_saved),
                None,
                false,
            ),
            BatteryEstimatorChemistry::Unknown
        );
        assert_eq!(
            derive_context_chemistry(
                ProtocolFamily::VeteranLeaperkimNosfet,
                Some(&cutout_protocols::NOSFET_AERO_REGISTRY_ENTRY),
                None,
                None,
                true,
            ),
            BatteryEstimatorChemistry::Unknown
        );
    }

    #[test]
    fn vesc_chemistry_and_unknown_current_helpers_enforce_contracts() {
        assert_eq!(
            derive_context_chemistry(
                ProtocolFamily::VeteranLeaperkimNosfet,
                None,
                None,
                None,
                false,
            ),
            BatteryEstimatorChemistry::Unknown
        );
        assert_eq!(
            derive_context_chemistry(ProtocolFamily::BegodeGotway, None, None, None, false,),
            BatteryEstimatorChemistry::Unknown
        );
        assert!(!is_signed_battery_current(BatteryCurrent::unknown(500)));
        assert!(is_signed_battery_current(BatteryCurrent::Zero));
        assert!(is_signed_battery_current(BatteryCurrent::current_out(500)));
        assert!(is_signed_battery_current(BatteryCurrent::current_in(500)));
        assert!(!is_nonzero_signed_battery_current(BatteryCurrent::unknown(
            500
        )));
        assert!(!is_nonzero_signed_battery_current(BatteryCurrent::Zero));
        assert!(is_nonzero_signed_battery_current(
            BatteryCurrent::current_out(500)
        ));
        assert!(is_nonzero_signed_battery_current(
            BatteryCurrent::current_in(500)
        ));
        assert_eq!(
            energy_wh_to_milliamp_hours(
                Energy::from_watt_hours(740),
                Some(20),
                BatteryEstimatorChemistry::LiIon
            ),
            Some(10_000)
        );
        assert_eq!(
            energy_wh_to_milliamp_hours(
                Energy::from_watt_hours(740),
                Some(20),
                BatteryEstimatorChemistry::Unknown
            ),
            None
        );
        assert_eq!(
            derive_rated_capacity_mah(
                None,
                None,
                None,
                None,
                Some(20),
                BatteryEstimatorChemistry::LiIon,
                true
            ),
            None
        );
    }

    #[test]
    fn pack_change_updates_fingerprint_and_rejects_stale_restore() {
        let mut session = ApplicationDeviceSession::default();
        let token = connect_vesc(&mut session, "vesc-fp", Some(vesc_profile(true, 20)), 1);
        assert!(
            session
                .apply_battery_setup(
                    &token,
                    saved_pack_snapshot("vesc-fp", 1, 20, 10_000, 74_000)
                )
                .is_some()
        );
        let mut settings = session.battery_estimator_settings();
        settings.enabled = true;
        settings.chemistry_override = Some(BatteryEstimatorChemistry::LiIon);
        let _ = session.set_battery_estimator_settings(settings);

        let fp_rev1 = session.battery_estimator_pack_fingerprint();
        assert_ne!(fp_rev1, 0);
        assert!(session.anchor_battery_estimator_full_charge());
        let saved_rev1 = session.export_battery_estimator_state(1_000);
        assert_eq!(saved_rev1.pack_fingerprint, fp_rev1);
        assert!(saved_rev1.soc.is_some());

        assert!(
            session
                .apply_battery_setup(
                    &token,
                    saved_pack_snapshot("vesc-fp", 2, 20, 12_000, 74_000)
                )
                .is_some()
        );
        let fp_rev2 = session.battery_estimator_pack_fingerprint();
        assert_ne!(fp_rev2, fp_rev1);

        let mismatch = session.restore_battery_estimator_state(&saved_rev1);
        assert_eq!(
            mismatch,
            BatteryEstimatorRestoreOutcome::PackFingerprintMismatch {
                expected: fp_rev2,
                found: fp_rev1,
            }
        );
    }

    #[test]
    fn disconnect_preserves_exportable_state_and_round_trips_on_reconnect() {
        let mut session = ApplicationDeviceSession::default();
        let token = connect_vesc(&mut session, "vesc-rt", Some(vesc_profile(true, 20)), 1);
        assert!(
            session
                .apply_battery_setup(
                    &token,
                    saved_pack_snapshot("vesc-rt", 1, 20, 10_000, 74_000)
                )
                .is_some()
        );
        let mut settings = session.battery_estimator_settings();
        settings.enabled = true;
        settings.chemistry_override = Some(BatteryEstimatorChemistry::LiIon);
        let _ = session.set_battery_estimator_settings(settings);
        assert!(session.anchor_battery_estimator_full_charge());
        ingest_vesc_values(&mut session, &token, 820, 500, 500);

        let fp = session.battery_estimator_pack_fingerprint();
        session.disconnect();
        assert!(!session.battery_estimator_eligibility().show_in_settings);
        assert!(!session.battery_estimator_projection().active);

        let exported = session.export_battery_estimator_state(2_000);
        assert_eq!(exported.pack_fingerprint, fp);
        assert!(exported.soc.is_some());

        let mut reconnected = ApplicationDeviceSession::default();
        let token2 = connect_vesc(
            &mut reconnected,
            "vesc-rt",
            Some(vesc_profile(true, 20)),
            3_000,
        );
        assert!(
            reconnected
                .apply_battery_setup(
                    &token2,
                    saved_pack_snapshot("vesc-rt", 1, 20, 10_000, 74_000)
                )
                .is_some()
        );
        let _ = reconnected.set_battery_estimator_settings(settings);
        let outcome = reconnected.restore_battery_estimator_state(&exported);
        assert_eq!(
            outcome,
            BatteryEstimatorRestoreOutcome::Applied {
                esr_restored: false,
                ocv_restored: true,
                soc_restored: true,
            }
        );
    }

    #[test]
    fn estimated_battery_level_populates_reported_soc_and_persists_when_enabled_while_parked() {
        use cutout_core::{Measured, VerificationStatus, Voltage};

        let mut session = ApplicationDeviceSession::default();
        let token = connect_vesc(&mut session, "aero-soc", Some(vesc_profile(true, 30)), 1);

        let mut untrusted_reported = Measured::reported(BatteryLevel::from_percent(12));
        untrusted_reported.verification = VerificationStatus::Unverified;
        let untrusted_snapshot = TelemetrySnapshot {
            voltage: Some(Measured::reported(Voltage::from_millivolts(113_400))),
            battery_level_reported: Some(untrusted_reported),
            battery_level_estimated: None,
            ..TelemetrySnapshot::default()
        };
        assert_eq!(
            sample_from_telemetry(&untrusted_snapshot, MonotonicTimestamp::new(10)).reported_soc,
            None
        );

        let parked_snapshot = TelemetrySnapshot {
            voltage: Some(Measured::reported(Voltage::from_millivolts(113_400))),
            battery_level_reported: None,
            battery_level_estimated: Some(Measured::estimated(BatteryLevel::from_percent(77))),
            battery_current: Some(Measured::reported(BatteryCurrent::Zero)),
            ..TelemetrySnapshot::default()
        };
        assert_eq!(
            sample_from_telemetry(&parked_snapshot, MonotonicTimestamp::new(20)).reported_soc,
            Some(BatteryLevel::from_percent(77))
        );

        let mut both_snapshot = parked_snapshot;
        both_snapshot.battery_level_reported =
            Some(Measured::reported(BatteryLevel::from_percent(79)));
        assert_eq!(
            sample_from_telemetry(&both_snapshot, MonotonicTimestamp::new(25)).reported_soc,
            Some(BatteryLevel::from_percent(79))
        );

        session.step_battery_estimator(&token, &parked_snapshot, Some(MonotonicTimestamp::new(30)));
        let disabled = session.battery_estimator_projection();
        assert!(!disabled.enabled);
        assert_eq!(disabled.observed_voltage_mv, Some(113_400));
        assert_eq!(disabled.reported_soc_percent, Some(77));

        let mut settings = session.battery_estimator_settings();
        settings.enabled = true;
        let enabled = session.set_battery_estimator_settings(settings);
        assert!(enabled.enabled);
        assert_eq!(enabled.observed_voltage_mv, Some(113_400));
        assert_eq!(enabled.reported_soc_percent, Some(77));

        session.battery_estimator.reset_for_new_attempt();
        assert_eq!(session.battery_estimator.last_observed_voltage_mv, None);
        assert_eq!(session.battery_estimator.last_reported_soc_percent, None);
    }

    #[test]
    fn duplicate_timestamps_and_stale_held_telemetry_do_not_step_or_advance_rest() {
        use cutout_core::{Measured, Voltage};

        let mut session = ApplicationDeviceSession::default();
        let token = connect_vesc(&mut session, "vesc-stale", Some(vesc_profile(true, 20)), 1);
        assert!(
            session
                .apply_battery_setup(
                    &token,
                    saved_pack_snapshot("vesc-stale", 1, 20, 10_000, 74_000)
                )
                .is_some()
        );
        let mut settings = session.battery_estimator_settings();
        settings.enabled = true;
        settings.mode = BatteryEstimatorMode::Coulomb;
        settings.chemistry_override = Some(BatteryEstimatorChemistry::LiIon);
        let _ = session.set_battery_estimator_settings(settings);
        assert!(session.anchor_battery_estimator_full_charge());

        let snap_at = |t_ms: u64, v_mv: i32, i_ma: u32| TelemetrySnapshot {
            at_ms: Some(MonotonicTimestamp::new(t_ms)),
            voltage_observed_at_ms: Some(MonotonicTimestamp::new(t_ms)),
            battery_current_observed_at_ms: Some(MonotonicTimestamp::new(t_ms)),
            voltage: Some(Measured::reported(Voltage::from_millivolts(v_mv))),
            battery_current: Some(Measured::reported(BatteryCurrent::current_out(i_ma))),
            ..TelemetrySnapshot::default()
        };

        // Initial active discharge sample at t=1_000 ms, then duplicate t=1_000 ms and
        // untimestamped Command (None) must not trigger discontinuity or alter state.
        session.step_battery_estimator(
            &token,
            &snap_at(1_000, 80_000, 10_000),
            Some(MonotonicTimestamp::new(1_000)),
        );
        let after_first = session.battery_estimator_projection();
        session.step_battery_estimator(
            &token,
            &snap_at(1_000, 70_000, 40_000),
            Some(MonotonicTimestamp::new(1_000)),
        );
        assert_eq!(session.battery_estimator_projection(), after_first);
        session.step_battery_estimator(&token, &snap_at(2_000, 70_000, 40_000), None);
        assert_eq!(session.battery_estimator_projection(), after_first);

        // Fresh step at t=2_000 ms integrates 1 s of 10 A discharge (~2.78 mAh).
        let snap_2000 = snap_at(2_000, 80_000, 10_000);
        session.step_battery_estimator(&token, &snap_2000, Some(MonotonicTimestamp::new(2_000)));
        let ah_after_2000 = session
            .battery_estimator_projection()
            .coulomb_ah_remaining_milliamp_hours
            .unwrap();

        // Repeated ticks holding t=2_000 ms V/I must not keep integrating current.
        session.step_battery_estimator(&token, &snap_2000, Some(MonotonicTimestamp::new(2_500)));
        session.step_battery_estimator(&token, &snap_2000, Some(MonotonicTimestamp::new(3_000)));
        assert_eq!(
            session
                .battery_estimator_projection()
                .coulomb_ah_remaining_milliamp_hours,
            Some(ah_after_2000)
        );

        // Once the held sample passes the freshness window, voltage/comp expire and Coulomb
        // reports StaleOrGap without losing the anchored remaining Ah.
        session.step_battery_estimator(&token, &snap_2000, Some(MonotonicTimestamp::new(4_500)));
        let expired = session.battery_estimator_projection();
        assert_eq!(expired.observed_voltage_mv, None);
        assert_eq!(expired.compensated_voltage_mv, None);
        assert_eq!(
            expired.coulomb_unavailable,
            Some(cutout_core::BatterySocUnavailableReason::StaleOrGap)
        );
        assert_eq!(
            expired.coulomb_ah_remaining_milliamp_hours,
            Some(ah_after_2000)
        );
    }

    #[test]
    fn stale_held_idle_voltage_does_not_satisfy_rest_dwell() {
        use cutout_core::{Measured, Voltage};

        let mut session = ApplicationDeviceSession::default();
        let token = connect_vesc(&mut session, "vesc-rest", Some(vesc_profile(true, 20)), 1);
        assert!(
            session
                .apply_battery_setup(
                    &token,
                    saved_pack_snapshot("vesc-rest", 1, 20, 10_000, 74_000)
                )
                .is_some()
        );
        let mut settings = session.battery_estimator_settings();
        settings.enabled = true;
        settings.mode = BatteryEstimatorMode::Coulomb;
        settings.chemistry_override = Some(BatteryEstimatorChemistry::LiIon);
        let _ = session.set_battery_estimator_settings(settings);
        assert!(session.anchor_battery_estimator_full_charge());

        let idle_frozen = TelemetrySnapshot {
            at_ms: Some(MonotonicTimestamp::new(1_000)),
            voltage_observed_at_ms: Some(MonotonicTimestamp::new(1_000)),
            battery_current_observed_at_ms: Some(MonotonicTimestamp::new(1_000)),
            voltage: Some(Measured::reported(Voltage::from_millivolts(74_000))),
            battery_current: Some(Measured::reported(BatteryCurrent::Zero)),
            ..TelemetrySnapshot::default()
        };
        session.step_battery_estimator(&token, &idle_frozen, Some(MonotonicTimestamp::new(1_000)));
        for step in 1..=20_u64 {
            session.step_battery_estimator(
                &token,
                &idle_frozen,
                Some(MonotonicTimestamp::new(1_000 + step * 1_000)),
            );
        }
        let proj = session.battery_estimator_projection();
        assert_eq!(
            proj.coulomb_anchor,
            cutout_core::BatterySocAnchorSource::FullCharge
        );
        assert_eq!(proj.coulomb_soc_percent, Some(100));
    }
}
