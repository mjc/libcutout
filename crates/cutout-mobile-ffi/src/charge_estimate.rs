//! Charging time estimation and voltage-sag modeling for mobile sessions.

use std::sync::{Arc, Mutex, PoisonError};

use cutout_application::charging::estimate::{
    ChargeEstimatorApplication, ChargeProfile, EstimateInput, EstimateTelemetry,
};
use cutout_core::{
    BatteryLevel as CoreBatteryLevel, BatteryLevelBasis, CapacitySource, ChargeEstimateError,
    ChargeEstimateResetReason, ChargeEstimateState, ChargeEstimateUnavailableReason, ChargeMode,
    ChargeTimeEstimate, Duration as CoreDuration, EffectiveResistance, EstimateConfidence,
    EstimateKind, Measured, PowerFlowDirection as CorePowerFlowDirection, Speed,
    VoltageSagEstimate, VoltageSagModel,
};

use crate::{
    BatteryCurrentReading, BatteryLevel, BatteryLevelReading, MobileConnectionAttemptSnapshotDto,
    MobileConnectionAttemptTokenDto, MobileMonotonicMillisDto, MobileTelemetrySnapshotDto,
    MobileValueQualityDto, MobileValueSourceDto, MobileVerificationStatusDto, PowerFlowDirection,
    VescBoardProfile, core_battery_level, core_measured, core_measured_battery_current,
    core_measured_voltage, core_ride_operating_state, core_temperature,
};

/// Fixed-unit duration used by the charging estimator boundary.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileDurationDto {
    /// Duration in milliseconds.
    pub milliseconds: u64,
}

/// Source of usable pack capacity for charging estimates.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileChargeCapacitySourceDto {
    /// Capacity selected from a verified protocol profile.
    ProtocolProfile,

    /// Capacity measured from the physical pack.
    HardwareMeasured,

    /// Capacity inferred from incomplete evidence.
    Estimated,
}

/// Estimate confidence exposed to mobile presentation.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, uniffi::Enum)]
pub enum MobileEstimateConfidenceDto {
    /// Weak or substantially inferred evidence.
    Low,

    /// Useful evidence with material uncertainty.
    Medium,

    /// Verified and stable evidence.
    High,
}

/// Kind of charge-time estimate.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileEstimateKindDto {
    /// Time at the currently observed charging rate.
    AtPresentCurrent,

    /// Time integrated from a verified charge profile.
    ProfileBackedTimeToFull,

    /// Time adjusted from observed live taper behavior.
    ObservedTaperTimeToFull,

    /// Time extrapolated from observed SOC progress without measured charge current.
    ObservedProgressTimeToFull,
}

/// Reason a charge estimate is unavailable.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileChargeEstimateUnavailableReasonDto {
    /// The device is not explicitly charging.
    NotCharging,

    /// No battery current was supplied.
    CurrentMissing,

    /// Current direction or charge semantics are unverified.
    CurrentDirectionUnverified,

    /// Current is too small to produce a useful estimate.
    CurrentTooSmall,

    /// No usable SOC evidence was supplied.
    BatteryLevelMissing,

    /// No verified usable capacity was supplied.
    CapacityMissing,

    /// The supplied profile is missing or unverified.
    UnsupportedProfile,

    /// Current samples are too variable.
    UnstableCurrent,

    /// A sample is older than the freshness policy.
    StaleInput,

    /// Temperature is outside the conservative model.
    TemperatureOutOfModel,

    /// Independent charging inputs disagree.
    ContradictoryInputs,
}

/// Reason the bounded estimator accumulator was reset.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileChargeEstimateResetReasonDto {
    /// The active session changed.
    SessionChanged,

    /// Charging stopped.
    ChargingStopped,

    /// A stale sample gap interrupted the window.
    StaleGap,

    /// A timestamp moved backwards.
    TimestampOrder,

    /// Current provenance changed.
    CurrentEvidenceChanged,

    /// Usable capacity changed.
    CapacityChanged,

    /// The selected charge profile changed.
    ProfileChanged,

    /// The caller explicitly reset the estimator.
    Manual,
}

/// Why the estimator has not produced a valid result.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileChargeEstimateErrorDto {
    /// Input timestamps were invalid.
    TimestampOrder,

    /// Checked arithmetic could not represent the result.
    ArithmeticOverflow,
}

/// Explicit usable capacity/profile configuration.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileChargeProfileDto {
    /// Stable active session identity.
    pub session_id: u64,

    /// Verified battery/charger profile identity.
    pub profile_id: u32,

    /// Usable capacity in milliamp-hours.
    pub capacity_milliamp_hours: u32,

    /// Capacity provenance.
    pub capacity_source: MobileChargeCapacitySourceDto,

    /// Capacity verification state.
    pub verification: MobileVerificationStatusDto,

    /// Independent charge-flow/polarity verification state.
    pub charge_flow_verification: MobileVerificationStatusDto,
}

/// Current-rate summary used by an available estimate.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileCurrentRateSummaryDto {
    /// Smoothed charging current magnitude in milliamps.
    pub mean_milliamps: u32,

    /// Minimum admitted charging current magnitude.
    pub minimum_milliamps: u32,

    /// Maximum admitted charging current magnitude.
    pub maximum_milliamps: u32,

    /// Current range divided by mean, in permille.
    pub variability_permille: u16,
}

/// Recent voltage-sag evidence emitted by the Rust estimator.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileVoltageSagEstimateDto {
    /// Estimated loaded-minus-no-load pack voltage in millivolts.
    pub delta_millivolts: i32,

    /// Latest observed current used to project sag.
    pub load_current: BatteryCurrentReading,

    /// Effective pack resistance learned from observed load steps, in milliohms.
    pub effective_resistance_milliohms: u32,

    /// Number of admitted load-step observations.
    pub observations: u16,

    /// Confidence in this sag evidence.
    pub confidence: MobileEstimateConfidenceDto,

    /// Timestamp at which the evidence was calculated.
    pub calculated_at: MobileMonotonicMillisDto,

    /// Timestamp after which the evidence is stale.
    pub valid_until: MobileMonotonicMillisDto,
}

/// Persistable learned voltage-sag model for one stable EUC identity.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileVoltageSagModelDto {
    /// Persisted schema version.
    pub schema_version: u16,

    /// Learned effective pack resistance in milliohms.
    pub effective_resistance_milliohms: u32,

    /// Number of admitted load-step observations.
    pub observations: u16,

    /// Whether every admitted step came from hardware-verified telemetry.
    pub hardware_verified: bool,
}

/// Charge estimate result with conservative bounds and provenance.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileChargeTimeEstimateDto {
    /// Conservative lower duration.
    pub lower: MobileDurationDto,

    /// Expected duration at the admitted current rate.
    pub expected: MobileDurationDto,

    /// Conservative upper duration.
    pub upper: MobileDurationDto,

    /// Estimate semantics.
    pub kind: MobileEstimateKindDto,

    /// Combined evidence confidence.
    pub confidence: MobileEstimateConfidenceDto,

    /// Current-rate evidence.
    pub current_rate: MobileCurrentRateSummaryDto,

    /// SOC value used by the calculation.
    pub battery_level: BatteryLevelReading,

    /// Whether SOC was reported or profile-estimated.
    pub battery_level_basis: MobileBatteryLevelBasisDto,

    /// Profile identity when SOC was profile-estimated.
    pub battery_profile_id: Option<u32>,

    /// Capacity provenance.
    pub capacity_source: MobileChargeCapacitySourceDto,

    /// Sag evidence incorporated into the bounds.
    pub voltage_sag: Option<MobileVoltageSagEstimateDto>,

    /// Host calculation timestamp.
    pub calculated_at: MobileMonotonicMillisDto,

    /// Timestamp after which this result is stale.
    pub valid_until: MobileMonotonicMillisDto,
}

/// SOC basis used by a charge estimate.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileBatteryLevelBasisDto {
    /// SOC was reported by the device.
    Reported,

    /// SOC was derived from a verified voltage/profile basis.
    ProfileEstimated,
}

/// Mobile charging-state value.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MobileChargeModeDto {
    /// Charging state is unknown, collecting evidence, or stale.
    Unknown,
    /// The device reports that charging is active.
    Charging,

    /// The device reports that charging is not active.
    NotCharging,
}

/// Mobile charging-state reading with provenance.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record, serde::Serialize)]
pub struct MobileChargeModeReadingDto {
    /// Charging-state value.
    pub value: MobileChargeModeDto,

    /// Value source.
    pub source: MobileValueSourceDto,

    /// Value quality.
    pub quality: MobileValueQualityDto,

    /// Value verification status.
    pub verification: MobileVerificationStatusDto,
}

/// Presentation phase and typed payload for a charge estimate.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileChargeEstimatePhaseDto {
    /// Charging has completed at full battery level.
    Full,
    /// Charging is in its final taper/balancing phase.
    Balancing,
    /// Samples are still being collected.
    CollectingSamples {
        /// Number of admitted samples.
        samples: u16,
        /// Observation duration covered by the bounded window.
        observed_for: MobileDurationDto,
    },
    /// A valid estimate is available.
    Available {
        /// Estimated remaining charge time details.
        estimate: MobileChargeTimeEstimateDto,
    },
    /// The current input cannot produce an estimate.
    Unavailable {
        /// Typed reason no estimate can be produced.
        reason: MobileChargeEstimateUnavailableReasonDto,
    },
    /// The input stream has gone stale.
    Stale,
    /// An invariant or arithmetic error occurred.
    Failed {
        /// Typed arithmetic or invariant failure.
        error: MobileChargeEstimateErrorDto,
    },
}

/// Typed state for Swift/dashboard presentation.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileChargeEstimateStateDto {
    /// Mutually exclusive estimate phase and its typed payload.
    pub phase: MobileChargeEstimatePhaseDto,
    /// Latest observed load-step sag, independent of charge-estimate availability.
    pub voltage_sag: Option<MobileVoltageSagEstimateDto>,
    /// Most recent reset reason.
    pub reset_reason: Option<MobileChargeEstimateResetReasonDto>,
}

/// Input for one Rust-owned charge estimate update.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileChargeEstimateInputDto {
    /// Host evaluation timestamp.
    pub at: MobileMonotonicMillisDto,

    /// Latest typed telemetry snapshot.
    pub snapshot: MobileTelemetrySnapshotDto,

    /// Maximum age and allowed gap for telemetry samples.
    pub freshness: MobileDurationDto,
}

/// Rust-owned charging estimate engine for mobile sessions.
#[derive(Debug, uniffi::Object)]
pub struct MobileChargeEstimator {
    application: ChargeEstimatorApplication,
    session_owner: Mutex<ChargeSessionOwner>,
    current_state: Mutex<MobileChargeEstimateStateDto>,
}

impl Default for MobileChargeEstimator {
    fn default() -> Self {
        Self {
            application: ChargeEstimatorApplication::default(),
            session_owner: Mutex::new(ChargeSessionOwner::default()),
            current_state: Mutex::new(missing_profile_charge_estimate_state()),
        }
    }
}

#[derive(Debug, Default)]
struct ChargeSessionOwner {
    token: Option<MobileConnectionAttemptTokenDto>,
    profile: Option<MobileChargeProfileDto>,
}

impl From<VoltageSagModel> for MobileVoltageSagModelDto {
    fn from(model: VoltageSagModel) -> Self {
        Self {
            schema_version: 1,
            effective_resistance_milliohms: model.effective_resistance.as_milliohms(),
            observations: model.observations,
            hardware_verified: model.hardware_verified,
        }
    }
}

impl From<MobileChargeProfileDto> for ChargeProfile {
    fn from(profile: MobileChargeProfileDto) -> Self {
        Self {
            session_id: profile.session_id,
            profile_id: profile.profile_id,
            capacity_milliamp_hours: profile.capacity_milliamp_hours,
            capacity_source: profile.capacity_source.into(),
            verification: profile.verification.into(),
            charge_flow_verification: profile.charge_flow_verification.into(),
        }
    }
}

#[uniffi::export]
impl MobileChargeEstimator {
    /// Creates an empty estimator. Configure a verified profile before use.
    #[uniffi::constructor]
    #[must_use]
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Returns the most recently projected charge estimate state.
    #[must_use]
    pub fn current_state(&self) -> MobileChargeEstimateStateDto {
        *self
            .current_state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Replaces the usable pack profile and resets bounded history.
    pub fn configure_profile(&self, profile: MobileChargeProfileDto) {
        let mut current = self
            .current_state
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        self.application.configure_profile(profile.into());
        *current = missing_profile_charge_estimate_state();
    }

    /// Apply an explicit preference change and report whether to delete the stored model.
    pub fn apply_saved_charge_profile(&self, profile: Option<MobileChargeProfileDto>) -> bool {
        let mut current = self
            .current_state
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let clear_model = if let Some(profile) = profile {
            self.application.replace_profile(profile.into())
        } else {
            self.application.clear_profile();
            true
        };
        *current = missing_profile_charge_estimate_state();
        clear_model
    }

    /// Applies the optional estimate basis carried by a board profile.
    pub fn configure_vesc_board_profile(&self, board_profile: VescBoardProfile) {
        if let Some(profile) = board_profile.charge_profile {
            self.configure_profile(profile);
        } else {
            self.clear_profile();
        }
    }

    /// Removes the profile and resets observation windows.
    pub fn clear_profile(&self) {
        let mut current = self
            .current_state
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        self.application.clear_profile();
        *current = missing_profile_charge_estimate_state();
    }

    /// Resets the current and sag observation windows.
    pub fn reset(&self) {
        let mut current = self
            .current_state
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        self.application.reset();
        *current = missing_profile_charge_estimate_state();
    }

    /// Returns the durable resistance model in the native persistence record.
    pub fn voltage_sag_model(&self) -> Option<MobileVoltageSagModelDto> {
        self.application.voltage_sag_model().map(Into::into)
    }

    /// Returns the model when a normal or forced persistence checkpoint is due.
    pub fn voltage_sag_model_for_persistence(
        &self,
        force: bool,
    ) -> Option<MobileVoltageSagModelDto> {
        self.application
            .voltage_sag_model_for_persistence(force)
            .map(Into::into)
    }

    /// Acknowledges a durable checkpoint after the persistence write succeeds.
    pub fn mark_voltage_sag_model_persisted(&self, observations: u16) -> bool {
        self.application
            .mark_voltage_sag_model_persisted(observations)
    }

    /// Decodes and restores the resistance model scoped to the active vehicle.
    #[must_use]
    pub fn restore_voltage_sag_model(&self, model: MobileVoltageSagModelDto) -> bool {
        model.schema_version == 1
            && self
                .application
                .restore_voltage_sag_model(VoltageSagModel::new(
                    EffectiveResistance::from_milliohms(model.effective_resistance_milliohms),
                    model.observations,
                    model.hardware_verified,
                ))
    }

    /// Clears the durable learned resistance for the active vehicle.
    pub fn clear_voltage_sag_model(&self) {
        let mut current = self
            .current_state
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        self.application.clear_voltage_sag_model();
        current.voltage_sag = None;
    }

    /// Adapts observed telemetry to the shared estimate operation.
    pub fn update(&self, input: MobileChargeEstimateInputDto) -> MobileChargeEstimateStateDto {
        let snapshot = input.snapshot;
        let mut current = self
            .current_state
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let result = self.application.update(EstimateInput {
            at: input.at.into_core(),
            freshness: CoreDuration::from_milliseconds(input.freshness.milliseconds),
            snapshot: EstimateTelemetry {
                at_ms: snapshot.at_ms.map(MobileMonotonicMillisDto::into_core),
                battery_current_observed_at_ms: snapshot
                    .battery_current_observed_at_ms
                    .map(MobileMonotonicMillisDto::into_core),
                voltage_observed_at_ms: snapshot
                    .voltage_observed_at_ms
                    .map(MobileMonotonicMillisDto::into_core),
                speed_observed_at_ms: snapshot
                    .speed_observed_at_ms
                    .map(MobileMonotonicMillisDto::into_core),
                battery_current: snapshot.battery_current.map(core_measured_battery_current),
                voltage: snapshot.voltage.map(core_measured_voltage),
                speed: snapshot
                    .speed
                    .map(|value| Speed::from_millimetres_per_second(value.value.value)),
                charge_mode: snapshot.charge_mode.map(core_charge_mode),
                operating_state: core_ride_operating_state(snapshot.operating_state),
                power_flow: snapshot.power_flow.map(|flow| match flow {
                    PowerFlowDirection::Discharge => CorePowerFlowDirection::Discharge,
                    PowerFlowDirection::Zero => CorePowerFlowDirection::Zero,
                    PowerFlowDirection::Charging => CorePowerFlowDirection::Charging,
                    PowerFlowDirection::Regeneration => CorePowerFlowDirection::Regeneration,
                    PowerFlowDirection::Unknown => CorePowerFlowDirection::Unknown,
                }),
                battery_level_reported: snapshot.battery_level_reported.map(core_battery_level),
                battery_level_estimated: snapshot.battery_level_estimated.map(core_battery_level),
                battery_temperature: snapshot.battery_temperature.map(core_temperature),
            },
        });
        let projected =
            mobile_charge_estimate_state(result.state, result.reset_reason, result.voltage_sag);
        *current = projected;
        projected
    }

    /// Only an attempt verified by the link owner can contribute samples. Pass the
    /// settings token separately so a stale settings callback cannot supply a profile.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI exports own option values"
    )]
    pub fn observe_session(
        &self,
        connection: Option<MobileConnectionAttemptSnapshotDto>,
        settings_token: Option<MobileConnectionAttemptTokenDto>,
        profile: Option<MobileChargeProfileDto>,
        telemetry: Option<MobileTelemetrySnapshotDto>,
        at: MobileMonotonicMillisDto,
    ) -> Option<MobileChargeEstimateStateDto> {
        let mut owner = self
            .session_owner
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let token = connection
            .filter(crate::horizon::verified_attempt)
            .and_then(|c| c.token);
        if owner.token != token {
            self.clear_profile();
            owner.token = token;
            owner.profile = None;
        }
        let token = owner.token.as_ref()?;
        let profile = profile.filter(|_| settings_token.as_ref() == Some(token));
        if owner.profile != profile {
            self.clear_profile();
            if let Some(profile) = profile {
                self.configure_profile(profile);
            }
            owner.profile = profile;
        }
        // Keep admission and the update serialized across replacement attempts.
        let estimate = self.update(MobileChargeEstimateInputDto {
            at,
            snapshot: telemetry?,
            freshness: MobileDurationDto {
                milliseconds: crate::charge_estimate_freshness_milliseconds(),
            },
        });
        drop(owner);
        Some(estimate)
    }
}

const fn missing_profile_charge_estimate_state() -> MobileChargeEstimateStateDto {
    MobileChargeEstimateStateDto {
        phase: MobileChargeEstimatePhaseDto::Unavailable {
            reason: MobileChargeEstimateUnavailableReasonDto::CapacityMissing,
        },
        voltage_sag: None,
        reset_reason: None,
    }
}

fn core_charge_mode(reading: MobileChargeModeReadingDto) -> Measured<ChargeMode> {
    core_measured(
        match reading.value {
            MobileChargeModeDto::Unknown => ChargeMode::Unknown,
            MobileChargeModeDto::Charging => ChargeMode::Charging,
            MobileChargeModeDto::NotCharging => ChargeMode::NotCharging,
        },
        reading.source,
        reading.quality,
        reading.verification,
    )
}

fn mobile_charge_estimate_state(
    state: ChargeEstimateState,
    reset_reason: Option<ChargeEstimateResetReason>,
    voltage_sag: Option<VoltageSagEstimate>,
) -> MobileChargeEstimateStateDto {
    let phase = match state {
        ChargeEstimateState::Full => MobileChargeEstimatePhaseDto::Full,
        ChargeEstimateState::Balancing => MobileChargeEstimatePhaseDto::Balancing,
        ChargeEstimateState::CollectingSamples {
            samples,
            observed_for,
        } => MobileChargeEstimatePhaseDto::CollectingSamples {
            samples,
            observed_for: mobile_duration(observed_for),
        },
        ChargeEstimateState::Available(estimate) => MobileChargeEstimatePhaseDto::Available {
            estimate: estimate.into(),
        },
        ChargeEstimateState::Unavailable { reason } => MobileChargeEstimatePhaseDto::Unavailable {
            reason: reason.into(),
        },
        ChargeEstimateState::Stale => MobileChargeEstimatePhaseDto::Stale,
        ChargeEstimateState::Failed(error) => MobileChargeEstimatePhaseDto::Failed {
            error: error.into(),
        },
        _ => MobileChargeEstimatePhaseDto::Failed {
            error: MobileChargeEstimateErrorDto::ArithmeticOverflow,
        },
    };
    MobileChargeEstimateStateDto {
        phase,
        voltage_sag: voltage_sag.map(Into::into),
        reset_reason: reset_reason.map(Into::into),
    }
}

const fn mobile_duration(duration: CoreDuration) -> MobileDurationDto {
    MobileDurationDto {
        milliseconds: duration.as_milliseconds(),
    }
}

impl From<ChargeTimeEstimate> for MobileChargeTimeEstimateDto {
    fn from(estimate: ChargeTimeEstimate) -> Self {
        let (battery_level, battery_level_basis, battery_profile_id) =
            match estimate.battery_level_basis {
                BatteryLevelBasis::Reported(level) => (
                    mobile_battery_level(level),
                    MobileBatteryLevelBasisDto::Reported,
                    None,
                ),
                BatteryLevelBasis::ProfileEstimated { level, profile, .. } => (
                    mobile_battery_level(level),
                    MobileBatteryLevelBasisDto::ProfileEstimated,
                    Some(profile.get()),
                ),
                _ => (
                    mobile_battery_level(Measured::estimated(CoreBatteryLevel::from_percent(0))),
                    MobileBatteryLevelBasisDto::ProfileEstimated,
                    None,
                ),
            };
        Self {
            lower: mobile_duration(estimate.lower),
            expected: mobile_duration(estimate.expected),
            upper: mobile_duration(estimate.upper),
            kind: estimate.kind.into(),
            confidence: estimate.confidence.into(),
            current_rate: MobileCurrentRateSummaryDto {
                mean_milliamps: estimate.current_rate.mean.as_milliamps(),
                minimum_milliamps: estimate.current_rate.minimum.as_milliamps(),
                maximum_milliamps: estimate.current_rate.maximum.as_milliamps(),
                variability_permille: estimate.current_rate.variability_permille,
            },
            battery_level,
            battery_level_basis,
            battery_profile_id,
            capacity_source: estimate.capacity_source.into(),
            voltage_sag: estimate.voltage_sag.map(Into::into),
            calculated_at: MobileMonotonicMillisDto {
                milliseconds: estimate.calculated_at.get(),
            },
            valid_until: MobileMonotonicMillisDto {
                milliseconds: estimate.valid_until.get(),
            },
        }
    }
}

pub(crate) fn mobile_battery_level(level: Measured<CoreBatteryLevel>) -> BatteryLevelReading {
    BatteryLevelReading {
        value: BatteryLevel {
            value: level.value.as_percent(),
        },
        source: level.source.into(),
        quality: level.quality.into(),
        verification: level.verification.into(),
    }
}

impl From<VoltageSagEstimate> for MobileVoltageSagEstimateDto {
    fn from(estimate: VoltageSagEstimate) -> Self {
        Self {
            delta_millivolts: estimate.delta.as_millivolts(),
            load_current: BatteryCurrentReading {
                value: estimate.load_current.value.into(),
                source: estimate.load_current.source.into(),
                quality: estimate.load_current.quality.into(),
                verification: estimate.load_current.verification.into(),
            },
            effective_resistance_milliohms: estimate.effective_resistance.as_milliohms(),
            observations: estimate.observations,
            confidence: estimate.confidence.into(),
            calculated_at: MobileMonotonicMillisDto {
                milliseconds: estimate.calculated_at.get(),
            },
            valid_until: MobileMonotonicMillisDto {
                milliseconds: estimate.valid_until.get(),
            },
        }
    }
}

impl From<MobileChargeCapacitySourceDto> for CapacitySource {
    fn from(source: MobileChargeCapacitySourceDto) -> Self {
        match source {
            MobileChargeCapacitySourceDto::ProtocolProfile => Self::ProtocolProfile,
            MobileChargeCapacitySourceDto::HardwareMeasured => Self::HardwareMeasured,
            MobileChargeCapacitySourceDto::Estimated => Self::Estimated,
        }
    }
}

impl From<MobileEstimateConfidenceDto> for EstimateConfidence {
    fn from(confidence: MobileEstimateConfidenceDto) -> Self {
        match confidence {
            MobileEstimateConfidenceDto::Low => Self::Low,
            MobileEstimateConfidenceDto::Medium => Self::Medium,
            MobileEstimateConfidenceDto::High => Self::High,
        }
    }
}

impl From<MobileEstimateKindDto> for EstimateKind {
    fn from(kind: MobileEstimateKindDto) -> Self {
        match kind {
            MobileEstimateKindDto::AtPresentCurrent => Self::AtPresentCurrent,
            MobileEstimateKindDto::ProfileBackedTimeToFull => Self::ProfileBackedTimeToFull,
            MobileEstimateKindDto::ObservedTaperTimeToFull => Self::ObservedTaperTimeToFull,
            MobileEstimateKindDto::ObservedProgressTimeToFull => Self::ObservedProgressTimeToFull,
        }
    }
}

impl From<CapacitySource> for MobileChargeCapacitySourceDto {
    fn from(source: CapacitySource) -> Self {
        match source {
            CapacitySource::ProtocolProfile => Self::ProtocolProfile,
            CapacitySource::HardwareMeasured => Self::HardwareMeasured,
            _ => Self::Estimated,
        }
    }
}

impl From<EstimateConfidence> for MobileEstimateConfidenceDto {
    fn from(confidence: EstimateConfidence) -> Self {
        match confidence {
            EstimateConfidence::Medium => Self::Medium,
            EstimateConfidence::High => Self::High,
            _ => Self::Low,
        }
    }
}

impl From<EstimateKind> for MobileEstimateKindDto {
    fn from(kind: EstimateKind) -> Self {
        match kind {
            EstimateKind::ProfileBackedTimeToFull => Self::ProfileBackedTimeToFull,
            EstimateKind::ObservedTaperTimeToFull => Self::ObservedTaperTimeToFull,
            EstimateKind::ObservedProgressTimeToFull => Self::ObservedProgressTimeToFull,
            _ => Self::AtPresentCurrent,
        }
    }
}

impl From<ChargeEstimateUnavailableReason> for MobileChargeEstimateUnavailableReasonDto {
    fn from(reason: ChargeEstimateUnavailableReason) -> Self {
        match reason {
            ChargeEstimateUnavailableReason::NotCharging => Self::NotCharging,
            ChargeEstimateUnavailableReason::CurrentMissing => Self::CurrentMissing,
            ChargeEstimateUnavailableReason::CurrentDirectionUnverified => {
                Self::CurrentDirectionUnverified
            }
            ChargeEstimateUnavailableReason::CurrentTooSmall => Self::CurrentTooSmall,
            ChargeEstimateUnavailableReason::BatteryLevelMissing => Self::BatteryLevelMissing,
            ChargeEstimateUnavailableReason::CapacityMissing => Self::CapacityMissing,
            ChargeEstimateUnavailableReason::UnsupportedProfile => Self::UnsupportedProfile,
            ChargeEstimateUnavailableReason::UnstableCurrent => Self::UnstableCurrent,
            ChargeEstimateUnavailableReason::StaleInput => Self::StaleInput,
            ChargeEstimateUnavailableReason::TemperatureOutOfModel => Self::TemperatureOutOfModel,
            ChargeEstimateUnavailableReason::ContradictoryInputs => Self::ContradictoryInputs,
            _ => Self::CurrentDirectionUnverified,
        }
    }
}

impl From<ChargeEstimateResetReason> for MobileChargeEstimateResetReasonDto {
    fn from(reason: ChargeEstimateResetReason) -> Self {
        match reason {
            ChargeEstimateResetReason::SessionChanged => Self::SessionChanged,
            ChargeEstimateResetReason::ChargingStopped => Self::ChargingStopped,
            ChargeEstimateResetReason::StaleGap => Self::StaleGap,
            ChargeEstimateResetReason::TimestampOrder => Self::TimestampOrder,
            ChargeEstimateResetReason::CurrentEvidenceChanged => Self::CurrentEvidenceChanged,
            ChargeEstimateResetReason::CapacityChanged => Self::CapacityChanged,
            ChargeEstimateResetReason::ProfileChanged => Self::ProfileChanged,
            _ => Self::Manual,
        }
    }
}

impl From<ChargeEstimateError> for MobileChargeEstimateErrorDto {
    fn from(error: ChargeEstimateError) -> Self {
        match error {
            ChargeEstimateError::TimestampOrder => Self::TimestampOrder,
            _ => Self::ArithmeticOverflow,
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{BatteryCurrent, RideOperatingState, Speed, SpeedReading, Voltage, VoltageReading};

    const fn ms(value: u64) -> MobileMonotonicMillisDto {
        MobileMonotonicMillisDto {
            milliseconds: value,
        }
    }

    #[test]
    fn charge_session_rejects_stale_tokens_and_drops_replaced_profiles() {
        let estimator = MobileChargeEstimator::new();
        let token = MobileConnectionAttemptTokenDto {
            generation: 1,
            platform_identifier: "vesc".into(),
        };
        let mut connection = MobileConnectionAttemptSnapshotDto {
            generation: 1,
            revision: 1,
            token: Some(token.clone()),
            readiness: crate::MobileConnectionReadinessDto::Verified,
            transport: crate::MobileConnectionTransportStateDto::Connected,
            deadline_ms: None,
        };
        let profile = charge_profile(MobileVerificationStatusDto::HardwareVerified);
        let observe = |connection| {
            let _ = estimator.observe_session(
                connection,
                Some(token.clone()),
                Some(profile),
                None,
                ms(0),
            );
            let state = estimator.session_owner.lock().unwrap();
            (state.token.clone(), state.profile)
        };
        assert_eq!(
            observe(Some(connection.clone())),
            (Some(token.clone()), Some(profile))
        );
        connection.generation = 2;
        assert_eq!(observe(Some(connection.clone())), (None, None));
        let next = MobileConnectionAttemptTokenDto {
            generation: 2,
            ..token.clone()
        };
        connection.token = Some(next.clone());
        assert_eq!(observe(Some(connection)), (Some(next), None));
        assert_eq!(observe(None), (None, None));
    }

    fn charge_profile(
        charge_flow_verification: MobileVerificationStatusDto,
    ) -> MobileChargeProfileDto {
        MobileChargeProfileDto {
            session_id: 1,
            profile_id: 7,
            capacity_milliamp_hours: 10_000,
            capacity_source: MobileChargeCapacitySourceDto::HardwareMeasured,
            verification: MobileVerificationStatusDto::HardwareVerified,
            charge_flow_verification,
        }
    }

    pub(crate) fn charge_estimator_snapshot(
        at: u64,
        power_flow: PowerFlowDirection,
    ) -> MobileTelemetrySnapshotDto {
        MobileTelemetrySnapshotDto {
            pack_capacity_wh: None,
            at_ms: Some(MobileMonotonicMillisDto { milliseconds: at }),
            vesc_drivetrain_context: None,
            configured_vesc_drivetrains: Vec::new(),
            speed_observed_at_ms: Some(MobileMonotonicMillisDto { milliseconds: at }),
            battery_current_observed_at_ms: Some(MobileMonotonicMillisDto { milliseconds: at }),
            voltage_observed_at_ms: Some(MobileMonotonicMillisDto { milliseconds: at }),
            pwm_observed_at_ms: None,
            power_observed_at_ms: Some(MobileMonotonicMillisDto { milliseconds: at }),
            speed: Some(SpeedReading {
                value: Speed { value: 0 },
                source: MobileValueSourceDto::Reported,
                quality: MobileValueQualityDto::Known,
                verification: MobileVerificationStatusDto::SourceVerified,
            }),
            operating_state: RideOperatingState::Charging,
            vesc_operating_mode: None,
            ebike_assist_level: None,
            ebike_assist_level_observed_at_ms: None,
            vesc_warning: None,
            ride_warning_severity: None,
            vesc_fault_code: None,
            refloat_fault_code: None,
            vesc_stop_reason: None,
            voltage: Some(VoltageReading {
                value: Voltage { value: 95_000 },
                source: MobileValueSourceDto::Reported,
                quality: MobileValueQualityDto::Known,
                verification: MobileVerificationStatusDto::SourceAndHardwareVerified,
            }),
            battery_current: Some(BatteryCurrentReading {
                value: BatteryCurrent::CurrentIn { milliamps: 2_000 },
                source: MobileValueSourceDto::Reported,
                quality: MobileValueQualityDto::Known,
                verification: MobileVerificationStatusDto::SourceAndHardwareVerified,
            }),
            charge_mode: Some(MobileChargeModeReadingDto {
                value: MobileChargeModeDto::Charging,
                source: MobileValueSourceDto::Reported,
                quality: MobileValueQualityDto::Known,
                verification: MobileVerificationStatusDto::SourceAndHardwareVerified,
            }),
            motor_current: None,
            power: None,
            power_domain: crate::MobilePowerMeasurementDomainDto::Unknown,
            power_flow: Some(power_flow),
            voltage_sag: None,
            controller_temperature: None,
            controller_temperature_observed_at_ms: Some(MobileMonotonicMillisDto {
                milliseconds: at,
            }),
            motor_temperature: None,
            motor_temperature_observed_at_ms: Some(MobileMonotonicMillisDto { milliseconds: at }),
            battery_temperature: None,
            battery_temperature_observed_at_ms: Some(MobileMonotonicMillisDto { milliseconds: at }),
            pwm: None,
            distance: None,
            trip_distance: None,
            limp_home_range: None,
            pitch: None,
            balance_angle: None,
            roll: None,
            footpad: None,
            footpad_contact_observed_at_ms: None,
            footpad_adc1_observed_at_ms: None,
            footpad_adc2_observed_at_ms: None,
            battery_level_reported: Some(BatteryLevelReading {
                value: BatteryLevel { value: 50 },
                source: MobileValueSourceDto::Reported,
                quality: MobileValueQualityDto::Known,
                verification: MobileVerificationStatusDto::SourceAndHardwareVerified,
            }),
            battery_level_reported_observed_at_ms: Some(MobileMonotonicMillisDto {
                milliseconds: at,
            }),
            battery_level_estimated: None,
            battery_level_estimated_observed_at_ms: Some(MobileMonotonicMillisDto {
                milliseconds: at,
            }),
        }
    }

    fn sag_estimator_snapshot(
        at: u64,
        power_flow: PowerFlowDirection,
    ) -> MobileTelemetrySnapshotDto {
        let mut snapshot = charge_estimator_snapshot(at, power_flow);
        snapshot.operating_state = RideOperatingState::Riding;
        snapshot
            .charge_mode
            .as_mut()
            .expect("fixture charge mode")
            .value = MobileChargeModeDto::NotCharging;
        snapshot
    }

    fn update_sag_snapshot(
        estimator: &MobileChargeEstimator,
        at: u64,
        voltage_at: u64,
        current_at: u64,
        voltage: i32,
        current: BatteryCurrent,
    ) -> MobileChargeEstimateStateDto {
        let mut snapshot = sag_estimator_snapshot(at, PowerFlowDirection::Discharge);
        snapshot.voltage_observed_at_ms = Some(ms(voltage_at));
        snapshot.battery_current_observed_at_ms = Some(ms(current_at));
        snapshot
            .voltage
            .as_mut()
            .expect("fixture voltage")
            .value
            .value = voltage;
        snapshot
            .battery_current
            .as_mut()
            .expect("fixture current")
            .value = current;
        estimator.update(MobileChargeEstimateInputDto {
            at: ms(at),
            snapshot,
            freshness: MobileDurationDto {
                milliseconds: 30_000,
            },
        })
    }

    fn assert_voltage_sag_async_pair_order(current_first: bool) {
        let estimator = MobileChargeEstimator::new();
        let _ = update_sag_snapshot(
            &estimator,
            1_000,
            1_000,
            1_000,
            100_000,
            BatteryCurrent::Zero,
        );
        let current_out = BatteryCurrent::CurrentOut { milliamps: 10_000 };
        if current_first {
            assert_eq!(
                update_sag_snapshot(&estimator, 2_000, 1_000, 2_000, 100_000, current_out)
                    .voltage_sag,
                None
            );
            let _ = update_sag_snapshot(&estimator, 3_000, 3_000, 2_000, 99_000, current_out);
        } else {
            assert_eq!(
                update_sag_snapshot(
                    &estimator,
                    2_000,
                    2_000,
                    1_000,
                    99_000,
                    BatteryCurrent::Zero,
                )
                .voltage_sag,
                None
            );
            let _ = update_sag_snapshot(&estimator, 3_000, 2_000, 3_000, 99_000, current_out);
        }

        let model = estimator
            .voltage_sag_model()
            .expect("one newly paired load step should train the model");
        assert_eq!(model.observations, 1);
        assert_eq!(model.effective_resistance_milliohms, 100);
        assert_cached_sag_pair(&estimator, current_first);
        let regressed_voltage_at = if current_first { 2_000 } else { 1_000 };
        assert_regressed_sag_pair(&estimator, model, regressed_voltage_at);
        assert_sag_recovers_after_untrusted_input(&estimator, model, regressed_voltage_at);
    }

    fn assert_cached_sag_pair(estimator: &MobileChargeEstimator, current_first: bool) {
        let voltage_at = if current_first { 3_000 } else { 2_000 };
        let current_at = if current_first { 2_000 } else { 3_000 };
        let repeated = update_sag_snapshot(
            estimator,
            4_000,
            voltage_at,
            current_at,
            99_000,
            BatteryCurrent::CurrentOut { milliamps: 10_000 },
        );
        assert_eq!(
            repeated
                .voltage_sag
                .expect("a fresh cached pair remains visible")
                .observations,
            1
        );
    }

    fn assert_regressed_sag_pair(
        estimator: &MobileChargeEstimator,
        model: MobileVoltageSagModelDto,
        regressed_voltage_at: u64,
    ) {
        let regressed = update_sag_snapshot(
            estimator,
            5_000,
            regressed_voltage_at,
            5_000,
            100_000,
            BatteryCurrent::CurrentOut { milliamps: 10_000 },
        );
        assert_eq!(
            regressed
                .voltage_sag
                .expect("fresh but regressed pair reseeds projection")
                .observations,
            1
        );
        assert_eq!(estimator.voltage_sag_model(), Some(model));
    }

    fn assert_sag_recovers_after_untrusted_input(
        estimator: &MobileChargeEstimator,
        model: MobileVoltageSagModelDto,
        regressed_voltage_at: u64,
    ) {
        let mut downgraded = sag_estimator_snapshot(6_000, PowerFlowDirection::Discharge);
        downgraded.voltage_observed_at_ms = Some(ms(regressed_voltage_at));
        downgraded.battery_current_observed_at_ms = Some(ms(5_000));
        downgraded
            .voltage
            .as_mut()
            .expect("fixture voltage")
            .quality = MobileValueQualityDto::Inferred;
        let state = estimator.update(MobileChargeEstimateInputDto {
            at: ms(6_000),
            snapshot: downgraded,
            freshness: MobileDurationDto {
                milliseconds: 30_000,
            },
        });
        assert_eq!(state.voltage_sag, None);
        assert_eq!(estimator.voltage_sag_model(), Some(model));

        let recovered = update_sag_snapshot(
            estimator,
            7_000,
            7_000,
            7_000,
            98_000,
            BatteryCurrent::CurrentOut { milliamps: 20_000 },
        );
        assert_eq!(
            recovered
                .voltage_sag
                .expect("trusted recovery projects the retained model")
                .observations,
            1
        );
        assert_eq!(estimator.voltage_sag_model(), Some(model));
    }

    #[test]
    fn voltage_sag_rejects_stale_voltage_and_resumes_from_a_fresh_pair() {
        let estimator = MobileChargeEstimator::new();
        let update = |at, voltage_at, current_at, voltage, current| {
            let mut snapshot = sag_estimator_snapshot(at, PowerFlowDirection::Discharge);
            snapshot.voltage_observed_at_ms = Some(ms(voltage_at));
            snapshot.battery_current_observed_at_ms = Some(ms(current_at));
            snapshot
                .voltage
                .as_mut()
                .expect("fixture voltage")
                .value
                .value = voltage;
            snapshot
                .battery_current
                .as_mut()
                .expect("fixture current")
                .value = current;
            estimator.update(MobileChargeEstimateInputDto {
                at: ms(at),
                snapshot,
                freshness: MobileDurationDto {
                    milliseconds: 30_000,
                },
            })
        };

        assert_eq!(
            update(1_000, 1_000, 1_000, 100_000, BatteryCurrent::Zero).voltage_sag,
            None
        );
        assert_eq!(
            update(
                7_000,
                1_000,
                7_000,
                99_000,
                BatteryCurrent::CurrentOut { milliamps: 10_000 },
            )
            .voltage_sag,
            None,
            "stale retained voltage cannot pair with fresh current"
        );
        assert_eq!(estimator.voltage_sag_model(), None);

        let _ = update(8_000, 8_000, 8_000, 100_000, BatteryCurrent::Zero);
        let sag = update(
            9_000,
            9_000,
            9_000,
            99_000,
            BatteryCurrent::CurrentOut { milliamps: 10_000 },
        )
        .voltage_sag
        .expect("fresh paired samples should produce sag");
        assert_eq!(sag.delta_millivolts, -1_000);
        assert_eq!(sag.observations, 1);
    }

    #[test]
    fn voltage_sag_admits_async_readbacks_once_in_either_order() {
        assert_voltage_sag_async_pair_order(true);
        assert_voltage_sag_async_pair_order(false);
    }

    #[test]
    fn charge_estimator_rejects_charging_while_riding() {
        for (operating_state, speed) in [
            (RideOperatingState::Riding, 0),
            (RideOperatingState::Charging, 500),
            (RideOperatingState::Charging, -500),
        ] {
            let estimator = MobileChargeEstimator::new();
            estimator.configure_profile(charge_profile(
                MobileVerificationStatusDto::HardwareVerified,
            ));
            let mut snapshot = charge_estimator_snapshot(0, PowerFlowDirection::Charging);
            snapshot.operating_state = operating_state;
            snapshot.speed = Some(SpeedReading {
                value: Speed { value: speed },
                source: MobileValueSourceDto::Reported,
                quality: MobileValueQualityDto::Known,
                verification: MobileVerificationStatusDto::SourceVerified,
            });
            snapshot.speed_observed_at_ms = Some(ms(0));
            let result = estimator.update(MobileChargeEstimateInputDto {
                at: ms(0),
                snapshot,
                freshness: MobileDurationDto {
                    milliseconds: 60_000,
                },
            });
            assert_eq!(
                result.phase,
                MobileChargeEstimatePhaseDto::Unavailable {
                    reason: MobileChargeEstimateUnavailableReasonDto::NotCharging,
                }
            );
        }
    }

    #[test]
    fn charge_estimator_rejects_stale_stationary_speed_with_fresh_charge_snapshot() {
        let estimator = MobileChargeEstimator::new();
        estimator.configure_profile(charge_profile(
            MobileVerificationStatusDto::HardwareVerified,
        ));
        let mut snapshot = charge_estimator_snapshot(10_000, PowerFlowDirection::Charging);
        snapshot.speed_observed_at_ms = Some(ms(0));
        let result = estimator.update(MobileChargeEstimateInputDto {
            at: ms(10_000),
            snapshot,
            freshness: MobileDurationDto {
                milliseconds: 60_000,
            },
        });
        assert_eq!(
            result.phase,
            MobileChargeEstimatePhaseDto::Unavailable {
                reason: MobileChargeEstimateUnavailableReasonDto::NotCharging,
            }
        );
    }

    #[test]
    fn replayed_charge_ffi_uses_the_current_fields_observation_time() {
        let estimator = MobileChargeEstimator::new();
        estimator.configure_profile(charge_profile(
            MobileVerificationStatusDto::HardwareVerified,
        ));
        for at in [0, 30_000] {
            let _ = estimator.update(MobileChargeEstimateInputDto {
                at: MobileMonotonicMillisDto { milliseconds: at },
                snapshot: charge_estimator_snapshot(at, PowerFlowDirection::Charging),
                freshness: MobileDurationDto {
                    milliseconds: 60_000,
                },
            });
        }

        let mut snapshot = charge_estimator_snapshot(30_050, PowerFlowDirection::Charging);
        snapshot.battery_current_observed_at_ms = Some(MobileMonotonicMillisDto {
            milliseconds: 30_000,
        });
        let result = estimator.update(MobileChargeEstimateInputDto {
            at: MobileMonotonicMillisDto {
                milliseconds: 30_050,
            },
            snapshot,
            freshness: MobileDurationDto {
                milliseconds: 60_000,
            },
        });
        assert_eq!(
            result.phase,
            MobileChargeEstimatePhaseDto::CollectingSamples {
                samples: 2,
                observed_for: MobileDurationDto {
                    milliseconds: 30_000,
                },
            }
        );
    }

    #[test]
    fn replayed_charge_ffi_preserves_soc_time_for_zero_or_missing_current() {
        for current in [
            None,
            Some(BatteryCurrent::Zero),
            Some(BatteryCurrent::CurrentIn { milliamps: 0 }),
        ] {
            let estimator = MobileChargeEstimator::new();
            estimator.configure_profile(charge_profile(
                MobileVerificationStatusDto::HardwareVerified,
            ));
            let update = |at, current_at, level| {
                let mut snapshot = charge_estimator_snapshot(at, PowerFlowDirection::Charging);
                if let Some(value) = current {
                    snapshot.battery_current.as_mut().unwrap().value = value;
                } else {
                    snapshot.battery_current = None;
                }
                snapshot.battery_current_observed_at_ms = Some(MobileMonotonicMillisDto {
                    milliseconds: current_at,
                });
                snapshot.battery_level_reported.as_mut().unwrap().value =
                    BatteryLevel { value: level };
                estimator.update(MobileChargeEstimateInputDto {
                    at: MobileMonotonicMillisDto { milliseconds: at },
                    snapshot,
                    freshness: MobileDurationDto {
                        milliseconds: 60_000,
                    },
                })
            };
            assert_eq!(
                update(0, 0, 50).phase,
                MobileChargeEstimatePhaseDto::CollectingSamples {
                    samples: 1,
                    observed_for: MobileDurationDto { milliseconds: 0 },
                }
            );
            let progress = update(50, 0, 51);
            assert_eq!(
                progress.phase,
                MobileChargeEstimatePhaseDto::CollectingSamples {
                    samples: 2,
                    observed_for: MobileDurationDto { milliseconds: 50 },
                },
                "{current:?}"
            );
            let available = update(30_000, 29_999, 52);
            let MobileChargeEstimatePhaseDto::Available { estimate } = available.phase else {
                panic!(
                    "expected available estimate for {current:?}, got {:?}",
                    available.phase
                );
            };
            assert_eq!(
                estimate.kind,
                MobileEstimateKindDto::ObservedProgressTimeToFull
            );
        }
    }

    #[test]
    fn charge_estimator_ffi_projects_estimates() {
        let estimator = MobileChargeEstimator::new();
        estimator.configure_profile(charge_profile(
            MobileVerificationStatusDto::HardwareVerified,
        ));
        let update = |at, power_flow| {
            estimator.update(MobileChargeEstimateInputDto {
                at: MobileMonotonicMillisDto { milliseconds: at },
                snapshot: charge_estimator_snapshot(at, power_flow),
                freshness: MobileDurationDto {
                    milliseconds: 60_000,
                },
            })
        };

        assert_eq!(
            update(0, PowerFlowDirection::Charging).phase,
            MobileChargeEstimatePhaseDto::CollectingSamples {
                samples: 1,
                observed_for: MobileDurationDto { milliseconds: 0 },
            }
        );
        assert_eq!(
            update(15_000, PowerFlowDirection::Charging).phase,
            MobileChargeEstimatePhaseDto::CollectingSamples {
                samples: 2,
                observed_for: MobileDurationDto {
                    milliseconds: 15_000,
                },
            }
        );
        let result = update(30_000, PowerFlowDirection::Charging);
        let MobileChargeEstimatePhaseDto::Available { estimate } = result.phase else {
            panic!("stable samples produce an estimate, got {:?}", result.phase);
        };
        assert_eq!(estimate.kind, MobileEstimateKindDto::AtPresentCurrent);
        assert_eq!(estimate.voltage_sag, None);

        let contradictory = update(45_000, PowerFlowDirection::Discharge);
        assert_eq!(
            contradictory.phase,
            MobileChargeEstimatePhaseDto::Unavailable {
                reason: MobileChargeEstimateUnavailableReasonDto::ContradictoryInputs,
            }
        );

        estimator.configure_profile(charge_profile(MobileVerificationStatusDto::Unverified));
        let gated = update(0, PowerFlowDirection::Charging);
        assert_eq!(
            gated.phase,
            MobileChargeEstimatePhaseDto::CollectingSamples {
                samples: 1,
                observed_for: MobileDurationDto { milliseconds: 0 },
            }
        );

        estimator.configure_profile(MobileChargeProfileDto {
            session_id: 43,
            profile_id: 43,
            capacity_milliamp_hours: 10_000,
            capacity_source: MobileChargeCapacitySourceDto::ProtocolProfile,
            verification: MobileVerificationStatusDto::SourceVerified,
            charge_flow_verification: MobileVerificationStatusDto::Unverified,
        });
        let default_profile = update(0, PowerFlowDirection::Charging);
        assert_eq!(
            default_profile.phase,
            MobileChargeEstimatePhaseDto::CollectingSamples {
                samples: 1,
                observed_for: MobileDurationDto { milliseconds: 0 },
            }
        );
    }

    #[test]
    fn aero_charge_profile_handles_zero_current_and_inferred_soc() {
        let estimator = MobileChargeEstimator::new();
        estimator.configure_profile(MobileChargeProfileDto {
            session_id: 43,
            profile_id: 43,
            capacity_milliamp_hours: 10_000,
            capacity_source: MobileChargeCapacitySourceDto::ProtocolProfile,
            verification: MobileVerificationStatusDto::SourceVerified,
            charge_flow_verification: MobileVerificationStatusDto::Unverified,
        });
        let update = |at, level, current| {
            let mut snapshot = charge_estimator_snapshot(at, PowerFlowDirection::Zero);
            snapshot.battery_level_reported = None;
            snapshot.battery_level_estimated = Some(BatteryLevelReading {
                value: BatteryLevel { value: level },
                source: MobileValueSourceDto::Estimated,
                quality: MobileValueQualityDto::Inferred,
                verification: MobileVerificationStatusDto::Inferred,
            });
            snapshot.battery_current.as_mut().unwrap().value = current;
            estimator.update(MobileChargeEstimateInputDto {
                at: MobileMonotonicMillisDto { milliseconds: at },
                snapshot,
                freshness: MobileDurationDto {
                    milliseconds: 60_000,
                },
            })
        };
        assert_eq!(
            update(0, 97, BatteryCurrent::Zero).phase,
            MobileChargeEstimatePhaseDto::Balancing
        );
        assert_eq!(
            update(1_000, 100, BatteryCurrent::Zero).phase,
            MobileChargeEstimatePhaseDto::Full
        );
        estimator.reset();
        for at in [0, 15_000, 30_000] {
            let state = update(at, 50, BatteryCurrent::CurrentIn { milliamps: 2_000 });
            if at == 30_000 {
                let MobileChargeEstimatePhaseDto::Available { estimate } = state.phase else {
                    panic!("expected available estimate, got {:?}", state.phase);
                };
                assert_eq!(estimate.expected.milliseconds, 9_000_000);
            }
        }
    }

    #[test]
    fn voltage_sag_ffi_learns_from_observed_load_steps() {
        let estimator = MobileChargeEstimator::new();
        let update = |at, voltage, current| {
            let mut snapshot = sag_estimator_snapshot(at, PowerFlowDirection::Discharge);
            snapshot
                .voltage
                .as_mut()
                .expect("fixture voltage")
                .value
                .value = voltage;
            snapshot
                .battery_current
                .as_mut()
                .expect("fixture current")
                .value = current;
            estimator.update(MobileChargeEstimateInputDto {
                at: MobileMonotonicMillisDto { milliseconds: at },
                snapshot,
                freshness: MobileDurationDto {
                    milliseconds: 30_000,
                },
            })
        };

        assert_eq!(update(0, 100_000, BatteryCurrent::Zero).voltage_sag, None);
        let sag = update(
            1_000,
            99_000,
            BatteryCurrent::CurrentOut { milliamps: 10_000 },
        )
        .voltage_sag
        .expect("the observed load step should produce sag");
        assert_eq!(sag.delta_millivolts, -1_000);
        assert_eq!(
            sag.load_current.value,
            BatteryCurrent::CurrentOut { milliamps: 10_000 }
        );
        assert_eq!(sag.effective_resistance_milliohms, 100);
        assert_eq!(sag.observations, 1);
        assert_eq!(sag.confidence, MobileEstimateConfidenceDto::Low);
    }

    #[test]
    fn voltage_sag_ffi_exports_and_restores_a_per_device_model() {
        let estimator = MobileChargeEstimator::new();
        let update = |estimator: &MobileChargeEstimator, at, voltage, current| {
            let mut snapshot = sag_estimator_snapshot(at, PowerFlowDirection::Discharge);
            snapshot
                .voltage
                .as_mut()
                .expect("fixture voltage")
                .value
                .value = voltage;
            snapshot
                .battery_current
                .as_mut()
                .expect("fixture current")
                .value = current;
            estimator.update(MobileChargeEstimateInputDto {
                at: MobileMonotonicMillisDto { milliseconds: at },
                snapshot,
                freshness: MobileDurationDto {
                    milliseconds: 30_000,
                },
            })
        };
        let _ = update(&estimator, 0, 100_000, BatteryCurrent::Zero);
        let _ = update(
            &estimator,
            1_000,
            99_000,
            BatteryCurrent::CurrentOut { milliamps: 10_000 },
        );
        let model = estimator
            .voltage_sag_model()
            .expect("learned resistance should be exportable");
        assert_eq!(model.schema_version, 1);
        assert_eq!(model.effective_resistance_milliohms, 100);
        assert_eq!(model.observations, 1);

        let restored = MobileChargeEstimator::new();
        assert!(restored.restore_voltage_sag_model(model));
        assert_eq!(
            update(
                &restored,
                60_000,
                99_000,
                BatteryCurrent::CurrentOut { milliamps: 10_000 },
            )
            .voltage_sag
            .expect("restored model should project sag")
            .delta_millivolts,
            -1_000
        );
        restored.clear_voltage_sag_model();
        assert_eq!(restored.voltage_sag_model(), None);
    }

    #[test]
    fn voltage_sag_ffi_does_not_project_non_discharging_current() {
        let model = MobileVoltageSagModelDto {
            schema_version: 1,
            effective_resistance_milliohms: 100,
            observations: 8,
            hardware_verified: true,
        };
        let charging = charge_estimator_snapshot(1_000, PowerFlowDirection::Charging);
        let regeneration = sag_estimator_snapshot(1_000, PowerFlowDirection::Regeneration);

        for (flow, mut snapshot) in [("charging", charging), ("regeneration", regeneration)] {
            snapshot
                .battery_current
                .as_mut()
                .expect("fixture current")
                .value = BatteryCurrent::CurrentOut { milliamps: 10_000 };
            let estimator = MobileChargeEstimator::new();
            assert!(estimator.restore_voltage_sag_model(model));

            let state = estimator.update(MobileChargeEstimateInputDto {
                at: MobileMonotonicMillisDto {
                    milliseconds: 1_000,
                },
                snapshot,
                freshness: MobileDurationDto {
                    milliseconds: 30_000,
                },
            });

            assert_eq!(state.voltage_sag, None, "{flow} must not produce sag");
            assert_eq!(estimator.voltage_sag_model(), Some(model));
        }
    }

    #[test]
    fn voltage_sag_model_is_cleared_for_an_incompatible_pack_replacement() {
        let estimator = MobileChargeEstimator::new();
        let mut profile = charge_profile(MobileVerificationStatusDto::HardwareVerified);
        estimator.configure_profile(profile);
        assert!(
            estimator.restore_voltage_sag_model(MobileVoltageSagModelDto {
                schema_version: 1,
                effective_resistance_milliohms: 100,
                observations: 8,
                hardware_verified: true,
            })
        );

        profile.capacity_milliamp_hours = 5_000;
        estimator.configure_profile(profile);

        assert_eq!(estimator.voltage_sag_model(), None);
    }

    #[test]
    fn charge_estimator_ffi_does_not_infer_sag_from_curve_estimated_soc() {
        let estimator = MobileChargeEstimator::new();
        estimator.configure_profile(charge_profile(
            MobileVerificationStatusDto::HardwareVerified,
        ));
        let mut snapshot = charge_estimator_snapshot(0, PowerFlowDirection::Charging);
        snapshot.voltage = Some(VoltageReading {
            value: Voltage { value: 108_000 },
            source: MobileValueSourceDto::Reported,
            quality: MobileValueQualityDto::Known,
            verification: MobileVerificationStatusDto::SourceAndHardwareVerified,
        });
        snapshot.battery_level_reported = None;
        snapshot.battery_level_estimated = Some(BatteryLevelReading {
            value: BatteryLevel { value: 50 },
            source: MobileValueSourceDto::Estimated,
            quality: MobileValueQualityDto::Inferred,
            verification: MobileVerificationStatusDto::SourceVerified,
        });
        snapshot.voltage_sag = None;

        let update = |at| {
            let mut snapshot = snapshot.clone();
            snapshot.at_ms = Some(MobileMonotonicMillisDto { milliseconds: at });
            snapshot.speed_observed_at_ms = Some(ms(at));
            snapshot.battery_current_observed_at_ms = Some(ms(at));
            snapshot.voltage_observed_at_ms = Some(ms(at));
            estimator.update(MobileChargeEstimateInputDto {
                at: MobileMonotonicMillisDto { milliseconds: at },
                snapshot,
                freshness: MobileDurationDto {
                    milliseconds: 60_000,
                },
            })
        };

        let _ = update(0);
        let _ = update(15_000);
        let result = update(30_000);
        let MobileChargeEstimatePhaseDto::Available { estimate } = result.phase else {
            panic!("stable samples produce an estimate, got {:?}", result.phase);
        };
        assert_eq!(estimate.voltage_sag, None);
    }

    #[test]
    fn current_state_tracks_configure_observe_reset_and_clear_transitions() {
        let estimator = MobileChargeEstimator::new();
        let missing_profile = missing_profile_charge_estimate_state();
        assert_eq!(estimator.current_state(), missing_profile);

        let profile = charge_profile(MobileVerificationStatusDto::HardwareVerified);
        estimator.configure_profile(profile);
        assert_eq!(estimator.current_state(), missing_profile);

        let update = |at| {
            estimator.update(MobileChargeEstimateInputDto {
                at: ms(at),
                snapshot: charge_estimator_snapshot(at, PowerFlowDirection::Charging),
                freshness: MobileDurationDto {
                    milliseconds: 60_000,
                },
            })
        };

        for at in [0, 15_000, 30_000] {
            let observed = update(at);
            assert_eq!(estimator.current_state(), observed);
        }
        let MobileChargeEstimatePhaseDto::Available { .. } = estimator.current_state().phase else {
            panic!(
                "expected available estimate after three stable samples, got {:?}",
                estimator.current_state().phase
            );
        };

        estimator.reset();
        assert_eq!(estimator.current_state(), missing_profile);

        let collecting = update(0);
        assert_eq!(estimator.current_state(), collecting);

        let mut replacement = profile;
        replacement.capacity_milliamp_hours = 8_000;
        assert!(estimator.apply_saved_charge_profile(Some(replacement)));
        assert_eq!(estimator.current_state(), missing_profile);

        let restarted = update(0);
        assert_eq!(estimator.current_state(), restarted);

        estimator.clear_profile();
        assert_eq!(estimator.current_state(), missing_profile);
    }

    #[test]
    fn current_state_clears_on_session_drop_and_sag_model_removal() {
        let estimator = MobileChargeEstimator::new();
        let missing_profile = missing_profile_charge_estimate_state();
        let token = MobileConnectionAttemptTokenDto {
            generation: 1,
            platform_identifier: "vesc".into(),
        };
        let connection = MobileConnectionAttemptSnapshotDto {
            generation: 1,
            revision: 1,
            token: Some(token.clone()),
            readiness: crate::MobileConnectionReadinessDto::Verified,
            transport: crate::MobileConnectionTransportStateDto::Connected,
            deadline_ms: None,
        };
        let profile = charge_profile(MobileVerificationStatusDto::HardwareVerified);

        let observed = estimator
            .observe_session(
                Some(connection),
                Some(token),
                Some(profile),
                Some(charge_estimator_snapshot(0, PowerFlowDirection::Charging)),
                ms(0),
            )
            .expect("verified session should produce an estimate");
        assert_eq!(estimator.current_state(), observed);

        assert_eq!(
            estimator.observe_session(None, None, None, None, ms(1_000)),
            None
        );
        assert_eq!(estimator.current_state(), missing_profile);

        let _ = update_sag_snapshot(
            &estimator,
            2_000,
            2_000,
            2_000,
            100_000,
            BatteryCurrent::Zero,
        );
        let with_sag = update_sag_snapshot(
            &estimator,
            3_000,
            3_000,
            3_000,
            99_000,
            BatteryCurrent::CurrentOut { milliamps: 10_000 },
        );
        assert!(with_sag.voltage_sag.is_some());
        assert_eq!(estimator.current_state().voltage_sag, with_sag.voltage_sag);

        estimator.clear_voltage_sag_model();
        assert_eq!(estimator.current_state().voltage_sag, None);
    }
}
