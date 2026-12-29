//! Rider selection takes precedence only for this verified vehicle and installed pack.
use super::ApplicationDeviceSession;
use cutout_core::{
    BatteryDecimalUnit, BatteryPackDraft, BatteryPackEvaluation, BatteryPackReviewLatch,
    BatteryPackSelection, ConnectionAttemptToken, Energy, LiveBatteryPackEvidence, ProtocolFamily,
    ProtocolModelIdentityEvidence, RideOperatingStateDto, SeriesCount, Speed,
    parse_battery_decimal,
};
use cutout_protocols::{STOCK_PACK_VARIANTS, StockPackVariant, stock_pack_variants_for_model};
use libcutout_persistence::GarageBatteryPackSnapshot;

#[derive(Default, Debug)]
pub(super) struct InstalledBattery {
    now_ms: u64,
    motor: Option<(u64, i64)>,
    restore_sequence: u64,
    pending_restore: Option<u64>,
    saved: Option<GarageBatteryPackSnapshot>,
    review: BatteryPackReviewLatch,
    evaluation: Option<BatteryPackEvaluation>,
}

const MAX_MOTION_AGE_MS: u64 = 3_000;

impl InstalledBattery {
    pub(super) fn observe_motion(
        &mut self,
        input: &cutout_core::SessionInputDto,
        step: &cutout_protocols::DeviceConnectionStep,
    ) {
        use cutout_core::{DeviceEvent, ReadOnlyResponse, SessionInputDto, SessionOutput};
        let at = match input {
            SessionInputDto::LinkUp { monotonic_ms, .. }
            | SessionInputDto::Tick { monotonic_ms }
            | SessionInputDto::Notification { monotonic_ms, .. }
            | SessionInputDto::CommandAt { monotonic_ms, .. } => monotonic_ms.milliseconds,
            SessionInputDto::Command(_) | SessionInputDto::LinkDown => return,
        };
        self.now_ms = self.now_ms.max(at);
        if step
            .session
            .identity
            .as_ref()
            .is_none_or(|id| id.protocol != ProtocolFamily::Vesc)
        {
            return;
        }
        for event in &step.result.outputs {
            if let SessionOutput::Event(DeviceEvent::ReadOnlyResponse(
                ReadOnlyResponse::RawTelemetry(raw),
            )) = event
                && let Some(field) = raw
                    .fields
                    .iter()
                    .find(|f| f.id == cutout_protocols::VESC_RAW_ERPM_FIELD_ID)
                && self.motor.is_none_or(|(old, _)| at >= old)
            {
                self.motor = Some((at, field.value));
            }
        }
    }

    fn stationary(&self, t: &cutout_core::TelemetrySnapshotDto) -> bool {
        if t.operating_state == Some(RideOperatingStateDto::Riding) {
            return false;
        }
        let fresh = |at| self.now_ms.saturating_sub(at) <= MAX_MOTION_AGE_MS;
        if let Some(speed) = t.speed
            && t.speed_observed_at_ms
                .is_some_and(|s| fresh(s.milliseconds))
        {
            return !Speed::from_millimetres_per_second(speed.value).is_moving();
        }
        // A VESC can report motor speed before the wheel diameter and gearing are known.
        if let Some((at, rpm)) = self.motor {
            return fresh(at) && rpm == 0;
        }
        if t.speed.is_some() || !t.at_ms.is_some_and(|s| fresh(s.milliseconds)) {
            return false;
        }
        match t.operating_state {
            Some(
                RideOperatingStateDto::Parked
                | RideOperatingStateDto::Standing
                | RideOperatingStateDto::Charging,
            ) => true,
            _ => false,
        }
    }

    fn draft(&self) -> Option<&BatteryPackDraft> {
        self.saved.as_ref()?.draft.as_ref()
    }

    pub(super) fn has_selection(&self) -> bool {
        self.draft().is_some()
    }
}

#[derive(Clone, Debug)]
pub struct BatteryVariant {
    pub id: String,
    pub label: String,
    pub watt_hours: u32,
    pub series_cells: Option<u16>,
}

impl BatteryVariant {
    fn from_stock(variant: &StockPackVariant, series: Option<u16>) -> Option<Self> {
        if !variant.stock
            || series
                .zip(variant.series_cells)
                .is_some_and(|(a, b)| a != b)
        {
            return None;
        }
        let watt_hours = variant.advertised_wh?;
        let label = variant.name.unwrap_or(variant.model);
        Some(Self {
            id: format!(
                "{}/{}/{label}/{watt_hours}/{}s/{}p",
                variant.manufacturer,
                variant.model,
                variant.series_cells.unwrap_or_default(),
                variant.parallel_strings.unwrap_or_default()
            ),
            label: label.to_owned(),
            watt_hours,
            series_cells: variant.series_cells,
        })
    }
}

#[derive(Debug)]
pub struct BatterySetup {
    pub revision: u64,
    pub automatic: Option<Energy>,
    pub controller: bool,
    pub effective: Option<Energy>,
    pub saved: Option<BatteryPackDraft>,
    pub reported_series: Option<SeriesCount>,
    pub candidates: Vec<BatteryVariant>,
    pub needs_review: bool,
    pub can_edit: bool,
    controller_series: Option<SeriesCount>,
    configuration_key: Option<String>,
}

#[derive(Debug)]
pub struct BatterySetupInput {
    pub watt_hours: String,
    pub amp_hours: String,
    pub nominal_volts: String,
    pub variant_id: Option<String>,
    pub confirm_conflict: bool,
}

#[derive(Clone, Copy, Debug)]
pub enum BatterySetupError {
    InvalidInput,
    Conflict,
    Stale,
    Moving,
}

impl BatterySetup {
    #[cfg(test)]
    pub(super) fn test_with_saved(
        saved: Option<BatteryPackDraft>,
        reported_series: Option<SeriesCount>,
    ) -> Self {
        Self {
            revision: u64::from(saved.is_some()),
            automatic: None,
            controller: false,
            effective: None,
            saved,
            reported_series,
            candidates: Vec::new(),
            needs_review: false,
            can_edit: true,
            controller_series: None,
            configuration_key: None,
        }
    }

    /// # Errors
    /// Rejects a stale edit or a vehicle without stationary evidence.
    pub fn check_edit(&self, revision: u64) -> Result<(), BatterySetupError> {
        if revision != self.revision {
            return Err(BatterySetupError::Stale);
        }
        if !self.can_edit {
            return Err(BatterySetupError::Moving);
        }
        Ok(())
    }

    /// # Errors
    /// Rejects invalid or ambiguous label input and unconfirmed conflicts.
    pub fn prepare(&self, input: BatterySetupInput) -> Result<BatteryPackDraft, BatterySetupError> {
        use BatterySetupError::InvalidInput;
        if self.needs_review && !input.confirm_conflict {
            return Err(BatterySetupError::Conflict);
        }
        let mut series = self.reported_series.or(self.controller_series);
        let decimal = |s, unit| {
            parse_battery_decimal(s, unit)
                .map(cutout_core::BatteryDecimal::milli_units)
                .map_err(|_| InvalidInput)
        };
        let selection = match (
            input.variant_id,
            input.watt_hours.trim(),
            input.amp_hours.trim(),
            input.nominal_volts.trim(),
        ) {
            (Some(id), "", "", "") => {
                let variant = self
                    .candidates
                    .iter()
                    .find(|v| v.id == id)
                    .ok_or(InvalidInput)?;
                series = series.or_else(|| {
                    variant
                        .series_cells
                        .and_then(|s| u8::try_from(s).ok())
                        .map(SeriesCount::new)
                });
                BatteryPackSelection::StockVariant {
                    variant_key: id,
                    advertised_wh: variant.watt_hours,
                }
            }
            (None, wh, "", "") => BatteryPackSelection::DirectWattHours {
                milli_watt_hours: decimal(wh, BatteryDecimalUnit::WattHours)?,
            },
            (None, "", ah, voltage) => BatteryPackSelection::AmpHoursAtNominalVoltage {
                milli_amp_hours: u32::try_from(decimal(ah, BatteryDecimalUnit::AmpHours)?)
                    .map_err(|_| InvalidInput)?,
                nominal_voltage_millivolts: u32::try_from(decimal(
                    voltage,
                    BatteryDecimalUnit::Volts,
                )?)
                .map_err(|_| InvalidInput)?,
            },
            _ => return Err(InvalidInput),
        };
        BatteryPackDraft::new(selection, series, self.configuration_key.clone())
            .map_err(|_| InvalidInput)
    }
}

impl ApplicationDeviceSession {
    pub(super) fn evaluate_installed_battery(&mut self, token: &ConnectionAttemptToken) {
        let config = self.vesc_motor_configuration(token);
        let key = config.and_then(|c| c.battery_configuration_key());
        let evidence = LiveBatteryPackEvidence {
            series_cells: self
                .protocol
                .reported_series_cells()
                .or_else(|| config.and_then(|c| c.series_cells)),
            configuration_key: key.as_deref(),
        };
        let saved = self.battery.saved.as_ref().and_then(|s| s.draft.as_ref());
        self.battery.evaluation = Some(self.battery.review.evaluate(saved, evidence));
    }

    pub(super) fn selected_energy(&self) -> Option<Energy> {
        match self.battery.evaluation {
            Some(BatteryPackEvaluation::Usable { energy, .. }) => {
                let connection = self.session_state().connection.snapshot();
                (connection.readiness == cutout_core::ConnectionReadiness::Verified)
                    .then_some(energy)
            }
            Some(BatteryPackEvaluation::NeedsReview(_)) => None,
            Some(BatteryPackEvaluation::NoSelection) | None => self.protocol.ride_pack_energy(),
        }
    }

    /// A successful empty read is also a completed restore (revision zero).
    pub fn battery_setup_restored(&self, token: &ConnectionAttemptToken) -> bool {
        self.battery.saved.is_some() && self.session_state().connection.is_verified(token)
    }

    /// Reserve one storage effect for this attempt. A local edit also satisfies the read.
    pub fn begin_battery_restore(&mut self, token: &ConnectionAttemptToken) -> Option<u64> {
        if self.battery.saved.is_some()
            || self.battery.pending_restore.is_some()
            || !self.session_state().connection.is_verified(token)
            || self.snapshot().identity.is_none()
        {
            return None;
        }
        self.battery.restore_sequence = self.battery.restore_sequence.wrapping_add(1);
        self.battery.pending_restore = Some(self.battery.restore_sequence);
        self.battery.pending_restore
    }

    /// Release even if the platform worker failed before it could call SQLite.
    pub fn finish_battery_restore(&mut self, token: &ConnectionAttemptToken, id: u64) {
        if self.session_state().connection.is_current(token)
            && self.battery.pending_restore == Some(id)
        {
            self.battery.pending_restore = None;
        }
    }

    /// Reject late database completions before changing this connection's range.
    pub fn apply_battery_setup(
        &mut self,
        token: &ConnectionAttemptToken,
        saved: GarageBatteryPackSnapshot,
    ) -> Option<BatterySetup> {
        if !self.session_state().connection.is_verified(token)
            || saved.platform_identifier != token.platform_identifier()
        {
            return None;
        }
        if let Some(current) = &self.battery.saved {
            if current.revision > saved.revision {
                return None;
            }
            if current.revision == saved.revision {
                return self.battery_setup(token);
            }
        }
        self.battery.saved = Some(saved);
        self.battery.review.reset();
        self.evaluate_installed_battery(token);
        self.refresh_battery_estimator_context();
        self.battery_setup(token)
    }

    /// The configuration UI reads only verified, connection-scoped evidence.
    pub fn battery_setup(&self, token: &ConnectionAttemptToken) -> Option<BatterySetup> {
        self.session_state()
            .connection
            .is_verified(token)
            .then_some(())?;
        let identity = self.snapshot().identity?;
        let config = self.vesc_motor_configuration(token);
        let reported_series = self.protocol.reported_series_cells();
        let candidate =
            |v| BatteryVariant::from_stock(v, reported_series.map(|s| u16::from(s.get())));
        let candidates = if let Some(model) = identity.model {
            stock_pack_variants_for_model(model)
                .filter_map(candidate)
                .collect()
        } else if identity.protocol == ProtocolFamily::VeteranLeaperkimNosfet
            && let ProtocolModelIdentityEvidence::ModelId(id) =
                self.session_state().identity.protocol_model
            && id.family == identity.protocol
            && let Some(pack) = STOCK_PACK_VARIANTS
                .iter()
                .find(|v| v.veteran_model_ids.contains(&id.model_id))
        {
            STOCK_PACK_VARIANTS
                .iter()
                .filter(|v| v.manufacturer == pack.manufacturer && v.model == pack.model)
                .filter_map(candidate)
                .collect()
        } else {
            Vec::new()
        };
        let can_edit = self
            .telemetry_snapshot()
            .is_some_and(|t| self.battery.stationary(&t));
        Some(BatterySetup {
            revision: self.battery.saved.as_ref().map_or(0, |s| s.revision),
            saved: self.battery.draft().cloned(),
            automatic: self.protocol.ride_pack_energy(),
            effective: self.ride_pack_energy(),
            controller: identity.protocol == ProtocolFamily::Vesc,
            reported_series,
            controller_series: config.and_then(|c| c.series_cells),
            configuration_key: config.and_then(|c| c.battery_configuration_key()),
            candidates,
            needs_review: if let Some(BatteryPackEvaluation::NeedsReview(_)) =
                self.battery.evaluation
            {
                true
            } else {
                false
            },
            can_edit,
        })
    }
}
