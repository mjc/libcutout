#![warn(missing_docs)]

//! `UniFFI` bindings for the `ESR` + Coulomb + `OCV` battery estimator engine and per-device
//! opt-in persistence.
//!
//! No controller or BMS writes occur in this module. All subsystem statuses are derived in Rust
//! via [`mobile_battery_estimator_subsystem_statuses`] so native UI layers do not duplicate
//! eligibility or staleness logic.

mod storage;
pub use storage::*;

use std::{
    sync::PoisonError,
    time::{Duration, Instant},
};

use cutout_application::ride_activity::telemetry_sample_is_fresh;
use cutout_core::{
    BatteryEstimatedSocSource, BatteryEstimatorChemistry, BatteryEstimatorEligibility,
    BatteryEstimatorMissingInputs, BatteryEstimatorMode, BatteryEstimatorPersistedState,
    BatteryEstimatorProjection, BatteryEstimatorRestoreOutcome, BatteryEstimatorSettings,
    BatteryEstimatorTier, BatterySocAnchorSource, BatterySocUnavailableReason,
    ResistanceProvenance, TelemetrySnapshotDto,
};
use libcutout_persistence::{
    PersistedBatteryEstimatorMode, PersistedBatteryEstimatorPreferences,
    PersistedBatteryEstimatorState,
};

use crate::{
    CutoutSessionStateHandle, MobileRideDatabaseError, RideDatabaseHandle, map_ride_database_error,
};

/// Supported battery chemistry models exposed over `UniFFI` for `SoC` and `OCV` estimation.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd, uniffi::Enum)]
pub enum MobileBatteryEstimatorChemistryDto {
    /// Cylindrical NMC/NCA lithium-ion (`3.20–4.20 V/cell`).
    LiIon,
    /// Pouch lithium-polymer (`3.30–4.20 V/cell`).
    LiPo,
    /// Lithium iron phosphate (`2.60–3.60 V/cell`, knee-only hybrid correction).
    LiFePO4,
    /// Lead-acid (`2.10–2.36 V/cell`, voltage-only policy).
    LeadAcid,
    /// Unconfigured or unsupported chemistry.
    #[default]
    Unknown,
}

impl From<BatteryEstimatorChemistry> for MobileBatteryEstimatorChemistryDto {
    fn from(value: BatteryEstimatorChemistry) -> Self {
        match value {
            BatteryEstimatorChemistry::LiIon => Self::LiIon,
            BatteryEstimatorChemistry::LiPo => Self::LiPo,
            BatteryEstimatorChemistry::LiFePO4 => Self::LiFePO4,
            BatteryEstimatorChemistry::LeadAcid => Self::LeadAcid,
            BatteryEstimatorChemistry::Unknown => Self::Unknown,
        }
    }
}

impl From<MobileBatteryEstimatorChemistryDto> for BatteryEstimatorChemistry {
    fn from(value: MobileBatteryEstimatorChemistryDto) -> Self {
        match value {
            MobileBatteryEstimatorChemistryDto::LiIon => Self::LiIon,
            MobileBatteryEstimatorChemistryDto::LiPo => Self::LiPo,
            MobileBatteryEstimatorChemistryDto::LiFePO4 => Self::LiFePO4,
            MobileBatteryEstimatorChemistryDto::LeadAcid => Self::LeadAcid,
            MobileBatteryEstimatorChemistryDto::Unknown => Self::Unknown,
        }
    }
}

/// Output selection mode controlling which `SoC` estimate is surfaced as primary.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd, uniffi::Enum)]
pub enum MobileBatteryEstimatorModeDto {
    /// Raw filtered terminal voltage mapped through the active `OCV` curve.
    Voltage,
    /// `ESR`-compensated display voltage mapped through the active `OCV` curve.
    #[default]
    Esr,
    /// Hybrid Coulomb integrator with rest/charger `OCV` fusion and graceful `ESR` fallback.
    Coulomb,
}

impl From<BatteryEstimatorMode> for MobileBatteryEstimatorModeDto {
    fn from(value: BatteryEstimatorMode) -> Self {
        match value {
            BatteryEstimatorMode::Voltage => Self::Voltage,
            BatteryEstimatorMode::Esr => Self::Esr,
            BatteryEstimatorMode::Coulomb => Self::Coulomb,
        }
    }
}

impl From<MobileBatteryEstimatorModeDto> for BatteryEstimatorMode {
    fn from(value: MobileBatteryEstimatorModeDto) -> Self {
        match value {
            MobileBatteryEstimatorModeDto::Voltage => Self::Voltage,
            MobileBatteryEstimatorModeDto::Esr => Self::Esr,
            MobileBatteryEstimatorModeDto::Coulomb => Self::Coulomb,
        }
    }
}

impl From<PersistedBatteryEstimatorMode> for MobileBatteryEstimatorModeDto {
    fn from(value: PersistedBatteryEstimatorMode) -> Self {
        match value {
            PersistedBatteryEstimatorMode::Voltage => Self::Voltage,
            PersistedBatteryEstimatorMode::Esr => Self::Esr,
            PersistedBatteryEstimatorMode::Coulomb => Self::Coulomb,
        }
    }
}

impl From<MobileBatteryEstimatorModeDto> for PersistedBatteryEstimatorMode {
    fn from(value: MobileBatteryEstimatorModeDto) -> Self {
        match value {
            MobileBatteryEstimatorModeDto::Voltage => Self::Voltage,
            MobileBatteryEstimatorModeDto::Esr => Self::Esr,
            MobileBatteryEstimatorModeDto::Coulomb => Self::Coulomb,
        }
    }
}

/// Highest estimator capability tier unlocked by the current pack metadata and settings.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd, uniffi::Enum)]
pub enum MobileBatteryEstimatorTierDto {
    /// Missing verified pack voltage or verified signed pack current; settings toggle is hidden.
    #[default]
    Ineligible,
    /// Verified voltage and signed current only; runs `ESR` without fabricating `SoC`.
    EsrOnly,
    /// Runs `ESR` and voltage `SoC`; Coulomb integration is unavailable.
    EsrAndVoltageSoc,
    /// Runs `ESR` plus hybrid Coulomb `SoC`/`Wh` without online `OCV` curve learning.
    FullHybrid,
    /// Runs full hybrid `ESR` + Coulomb `SoC`/`Wh` + online 20-bin `OCV` curve learning.
    FullHybridWithOcvLearning,
}

impl From<BatteryEstimatorTier> for MobileBatteryEstimatorTierDto {
    fn from(value: BatteryEstimatorTier) -> Self {
        match value {
            BatteryEstimatorTier::Ineligible => Self::Ineligible,
            BatteryEstimatorTier::EsrOnly => Self::EsrOnly,
            BatteryEstimatorTier::EsrAndVoltageSoc => Self::EsrAndVoltageSoc,
            BatteryEstimatorTier::FullHybrid => Self::FullHybrid,
            BatteryEstimatorTier::FullHybridWithOcvLearning => Self::FullHybridWithOcvLearning,
        }
    }
}

/// Provenance identifying how `selected_soc_percent` was produced.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, uniffi::Enum)]
pub enum MobileBatteryEstimatedSocSourceDto {
    /// Estimator is disabled or ineligible; no estimate was produced.
    #[default]
    Inactive,
    /// Filtered terminal voltage evaluated on the active `OCV` curve.
    VoltageCurve,
    /// `ESR`-compensated voltage evaluated on the active `OCV` curve.
    EsrCompensatedVoltage,
    /// Hybrid Coulomb integrator using the static chemistry `OCV` curve.
    CoulombWithStaticOcv,
    /// Hybrid Coulomb integrator backed by an active learned 20-bin `OCV` curve.
    CoulombWithLearnedOcv,
    /// Estimator is active, but the current tier or sample lacks data to compute `SoC`.
    Unavailable,
}

impl From<BatteryEstimatedSocSource> for MobileBatteryEstimatedSocSourceDto {
    fn from(value: BatteryEstimatedSocSource) -> Self {
        match value {
            BatteryEstimatedSocSource::Inactive => Self::Inactive,
            BatteryEstimatedSocSource::VoltageCurve => Self::VoltageCurve,
            BatteryEstimatedSocSource::EsrCompensatedVoltage => Self::EsrCompensatedVoltage,
            BatteryEstimatedSocSource::CoulombWithStaticOcv => Self::CoulombWithStaticOcv,
            BatteryEstimatedSocSource::CoulombWithLearnedOcv => Self::CoulombWithLearnedOcv,
            BatteryEstimatedSocSource::Unavailable => Self::Unavailable,
        }
    }
}

/// Provenance describing how the current Coulomb `SoC` anchor was established.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd, uniffi::Enum)]
pub enum MobileBatterySocAnchorSourceDto {
    /// No anchor has been established yet.
    #[default]
    Unanchored,
    /// Seeded from initial boot voltage after settling or first active load.
    BootOcv,
    /// Corrected toward relaxed `OCV` after an idle rest dwell.
    RestedOcv,
    /// Blended upward after detecting an external charger voltage ramp.
    ExternalCharge,
    /// Explicitly anchored at `100%` after a verified full-charge event.
    FullCharge,
    /// Restored from a validated persisted snapshot.
    Persisted,
}

impl From<BatterySocAnchorSource> for MobileBatterySocAnchorSourceDto {
    fn from(value: BatterySocAnchorSource) -> Self {
        match value {
            BatterySocAnchorSource::Unanchored => Self::Unanchored,
            BatterySocAnchorSource::BootOcv => Self::BootOcv,
            BatterySocAnchorSource::RestedOcv => Self::RestedOcv,
            BatterySocAnchorSource::ExternalCharge => Self::ExternalCharge,
            BatterySocAnchorSource::FullCharge => Self::FullCharge,
            BatterySocAnchorSource::Persisted => Self::Persisted,
        }
    }
}

/// Reason why Coulomb `SoC` could not produce a fresh estimate.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, uniffi::Enum)]
pub enum MobileBatterySocUnavailableReasonDto {
    /// The configured chemistry does not support Coulomb estimation.
    UnsupportedChemistry,
    /// Series cell count is absent or zero.
    InvalidCells,
    /// Rated pack capacity is missing, non-finite, or non-positive.
    MissingCapacity,
    /// Initial boot voltage settling window has not elapsed yet.
    SettlingAtBoot,
    /// Pack voltage is missing, non-finite, or non-positive.
    InvalidVoltage,
    /// Telemetry delta time is non-positive, non-finite, or exceeded the gap limit.
    StaleOrGap,
}

impl From<BatterySocUnavailableReason> for MobileBatterySocUnavailableReasonDto {
    fn from(value: BatterySocUnavailableReason) -> Self {
        match value {
            BatterySocUnavailableReason::UnsupportedChemistry => Self::UnsupportedChemistry,
            BatterySocUnavailableReason::InvalidCells => Self::InvalidCells,
            BatterySocUnavailableReason::MissingCapacity => Self::MissingCapacity,
            BatterySocUnavailableReason::SettlingAtBoot => Self::SettlingAtBoot,
            BatterySocUnavailableReason::InvalidVoltage => Self::InvalidVoltage,
            BatterySocUnavailableReason::StaleOrGap => Self::StaleOrGap,
        }
    }
}

/// Selection provenance for `safety_effective_resistance_milliohms`.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileResistanceProvenanceDto {
    /// Configured baseline resistance was used directly.
    Baseline,
    /// Qualified learned resistance was selected directly.
    Learned,
    /// Baseline resistance was retained as a safety floor because learned resistance was lower.
    ConservativeBaselineFloor,
    /// Neither baseline nor qualified learned resistance was available.
    Unavailable,
}

impl From<ResistanceProvenance> for MobileResistanceProvenanceDto {
    fn from(value: ResistanceProvenance) -> Self {
        match value {
            ResistanceProvenance::Baseline => Self::Baseline,
            ResistanceProvenance::Learned => Self::Learned,
            ResistanceProvenance::ConservativeBaselineFloor => Self::ConservativeBaselineFloor,
            ResistanceProvenance::Unavailable => Self::Unavailable,
        }
    }
}

/// Outcome returned when restoring persisted battery estimator state into a session.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileBatteryEstimatorRestoreOutcomeDto {
    /// Pack fingerprint matched and eligible sub-snapshots were checked and applied.
    Applied {
        /// `true` when the `ESR` snapshot passed validation and was restored.
        esr_restored: bool,
        /// `true` when the `OCV` learner snapshot passed validation and was restored.
        ocv_restored: bool,
        /// `true` when the Coulomb `SoC` snapshot passed validation and was restored.
        soc_restored: bool,
    },
    /// Rejected because persisted state belongs to a different pack fingerprint.
    PackFingerprintMismatch {
        /// Active pack fingerprint owned by the session.
        expected: u64,
        /// Pack fingerprint carried by the persisted payload.
        found: u64,
    },
    /// Rejected because the current pack lacks verified voltage and signed current telemetry.
    IneligiblePack,
}

impl From<BatteryEstimatorRestoreOutcome> for MobileBatteryEstimatorRestoreOutcomeDto {
    fn from(value: BatteryEstimatorRestoreOutcome) -> Self {
        match value {
            BatteryEstimatorRestoreOutcome::Applied {
                esr_restored,
                ocv_restored,
                soc_restored,
            } => Self::Applied {
                esr_restored,
                ocv_restored,
                soc_restored,
            },
            BatteryEstimatorRestoreOutcome::PackFingerprintMismatch { expected, found } => {
                Self::PackFingerprintMismatch { expected, found }
            }
            BatteryEstimatorRestoreOutcome::IneligiblePack => Self::IneligiblePack,
        }
    }
}

/// Rust-owned UI readiness status for each battery estimator subsystem (`ESR`, Coulomb, `OCV`).
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, uniffi::Enum)]
pub enum MobileBatteryEstimatorSubsystemStatusDto {
    /// Subsystem is off by user choice, disabled by policy (e.g., `LeadAcid` Coulomb or `LiFePO4`
    /// `OCV`), or not yet enabled.
    Inactive,
    /// Connected device or telemetry contract does not provide verified voltage and signed current.
    Unsupported,
    /// Pack chemistry is unknown and must be chosen before this subsystem can run.
    NeedsChemistry,
    /// Rated pack capacity is missing and must be configured before this subsystem can run.
    NeedsCapacity,
    /// Series cell count is missing and must be configured before this subsystem can run.
    NeedsCellCount,
    /// Pack metadata is present but no compatible `OCV` prior profile is available.
    NeedsPackProfile,
    /// Subsystem is eligible and waiting for enough live samples or an initial anchor.
    CollectingData,
    /// Online 20-bin `OCV` learner is actively collecting data toward activation coverage.
    Learning,
    /// Subsystem has a valid live estimate or active learned curve.
    Active,
    /// Telemetry is stale or gapped; UI must not present previous values as live.
    Paused,
}

/// Flags identifying which pack metadata inputs are still missing for a higher estimator tier.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, uniffi::Record)]
pub struct MobileBatteryEstimatorMissingInputsDto {
    /// Series cell count is absent or zero.
    pub series_cells: bool,
    /// Pack chemistry is [`MobileBatteryEstimatorChemistryDto::Unknown`].
    pub chemistry: bool,
    /// Certain rated pack capacity (`mAh`) is absent or zero.
    pub rated_capacity: bool,
}

impl From<BatteryEstimatorMissingInputs> for MobileBatteryEstimatorMissingInputsDto {
    fn from(value: BatteryEstimatorMissingInputs) -> Self {
        Self {
            series_cells: value.series_cells,
            chemistry: value.chemistry,
            rated_capacity: value.rated_capacity,
        }
    }
}

/// Rust-owned capability and settings-visibility projection for the battery estimator.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, uniffi::Record)]
pub struct MobileBatteryEstimatorEligibilityDto {
    /// `true` iff both verified pack voltage and verified signed battery current are available.
    pub show_in_settings: bool,
    /// Highest active estimator tier unlocked by the current pack context and settings.
    pub max_supported_tier: MobileBatteryEstimatorTierDto,
    /// Effective pack chemistry after applying any rider override to the derived context chemistry.
    pub resolved_chemistry: MobileBatteryEstimatorChemistryDto,
    /// Inputs missing before voltage-based `SoC` can run.
    pub missing_for_voltage_soc: MobileBatteryEstimatorMissingInputsDto,
    /// Inputs missing before Coulomb `SoC`/`Wh` integration can run.
    pub missing_for_coulomb: MobileBatteryEstimatorMissingInputsDto,
    /// Whether the pack chemistry, verified telemetry, and capacity support online `OCV` learning.
    pub supports_ocv_learning: bool,
}

impl From<BatteryEstimatorEligibility> for MobileBatteryEstimatorEligibilityDto {
    fn from(value: BatteryEstimatorEligibility) -> Self {
        Self {
            show_in_settings: value.show_in_settings,
            max_supported_tier: value.max_supported_tier.into(),
            resolved_chemistry: value.resolved_chemistry.into(),
            missing_for_voltage_soc: value.missing_for_voltage_soc.into(),
            missing_for_coulomb: value.missing_for_coulomb.into(),
            supports_ocv_learning: value.supports_ocv_learning,
        }
    }
}

/// Per-device opt-in preferences for the battery estimator.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileBatteryEstimatorPreferencesDto {
    /// Master opt-in switch (defaults to `false`).
    pub enabled: bool,
    /// Selected output mode for `selected_soc_percent` (defaults to `Esr`).
    pub mode: MobileBatteryEstimatorModeDto,
    /// Optional explicit chemistry override; `Some(Unknown)` is rejected on persistence save.
    pub chemistry_override: Option<MobileBatteryEstimatorChemistryDto>,
    /// Optional manual pack `ESR` override in milliohms (`1..=50_000` when persisted).
    pub esr_override_milliohms: Option<u32>,
    /// Enables online 20-bin `OCV` curve learning when the pack supports it (defaults to `true`).
    pub ocv_learning_enabled: bool,
    /// Host wall-clock Unix epoch timestamp in milliseconds when preferences were last saved.
    pub updated_at_ms: u64,
}

impl Default for MobileBatteryEstimatorPreferencesDto {
    fn default() -> Self {
        Self {
            enabled: false,
            mode: MobileBatteryEstimatorModeDto::Esr,
            chemistry_override: None,
            esr_override_milliohms: None,
            ocv_learning_enabled: true,
            updated_at_ms: 0,
        }
    }
}

impl From<PersistedBatteryEstimatorPreferences> for MobileBatteryEstimatorPreferencesDto {
    fn from(value: PersistedBatteryEstimatorPreferences) -> Self {
        Self {
            enabled: value.enabled,
            mode: value.mode.into(),
            chemistry_override: value.chemistry_override.map(Into::into),
            esr_override_milliohms: value.esr_override_milliohms,
            ocv_learning_enabled: value.ocv_learning_enabled,
            updated_at_ms: value.updated_at_ms,
        }
    }
}

impl From<MobileBatteryEstimatorPreferencesDto> for PersistedBatteryEstimatorPreferences {
    fn from(value: MobileBatteryEstimatorPreferencesDto) -> Self {
        Self {
            enabled: value.enabled,
            mode: value.mode.into(),
            chemistry_override: value.chemistry_override.map(Into::into),
            esr_override_milliohms: value.esr_override_milliohms,
            ocv_learning_enabled: value.ocv_learning_enabled,
            updated_at_ms: value.updated_at_ms,
        }
    }
}

impl From<BatteryEstimatorSettings> for MobileBatteryEstimatorPreferencesDto {
    fn from(value: BatteryEstimatorSettings) -> Self {
        Self {
            enabled: value.enabled,
            mode: value.mode.into(),
            chemistry_override: value.chemistry_override.map(Into::into),
            esr_override_milliohms: value.esr_override_milliohms,
            ocv_learning_enabled: value.ocv_learning_enabled,
            updated_at_ms: 0,
        }
    }
}

impl From<MobileBatteryEstimatorPreferencesDto> for BatteryEstimatorSettings {
    fn from(value: MobileBatteryEstimatorPreferencesDto) -> Self {
        Self {
            enabled: value.enabled,
            mode: value.mode.into(),
            chemistry_override: value.chemistry_override.map(Into::into),
            esr_override_milliohms: value.esr_override_milliohms,
            ocv_learning_enabled: value.ocv_learning_enabled,
        }
    }
}

/// Unified battery estimator output projection separating raw, `ESR`, voltage-`SoC`, and Coulomb
/// signals alongside Rust-derived subsystem readiness statuses.
#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct BatteryEstimatorProjectionView {
    /// Whether the user has opted into the estimator.
    pub enabled: bool,
    /// Whether the estimator is actively running (`enabled && eligibility.show_in_settings`).
    pub active: bool,
    /// Current capability and settings-visibility evaluation.
    pub eligibility: MobileBatteryEstimatorEligibilityDto,
    /// Currently configured output selection mode.
    pub active_mode: MobileBatteryEstimatorModeDto,
    /// Whether the active verified connection's battery setup conflicts with live evidence and
    /// requires user review.
    pub needs_pack_review: bool,
    /// Readiness status of the `ESR` sag-compensation subsystem.
    pub esr_status: MobileBatteryEstimatorSubsystemStatusDto,
    /// Readiness status of the hybrid Coulomb charge-counting subsystem.
    pub coulomb_status: MobileBatteryEstimatorSubsystemStatusDto,
    /// Readiness status of the online 20-bin `OCV` learning subsystem.
    pub ocv_status: MobileBatteryEstimatorSubsystemStatusDto,
    /// Observed terminal pack voltage in millivolts.
    pub observed_voltage_mv: Option<u32>,
    /// `IR`-compensated pack voltage in millivolts when `ESR` compensation was applied.
    pub compensated_voltage_mv: Option<u32>,
    /// Learned pack `ESR` in milliohms when a valid fit is held.
    pub learned_esr_milliohms: Option<u32>,
    /// Uncentered goodness-of-fit `R^2` in permille (`0..=1000`) when a valid fit is held.
    pub esr_r_squared_permille: Option<u16>,
    /// Elapsed time since the last accepted `ESR` fit in milliseconds when a valid fit is held.
    pub esr_fit_age_ms: Option<u64>,
    /// Raw `BatteryEsrStatusFlags` bitmask emitted by the `ESR` estimator.
    pub esr_status_flags: u32,
    /// Device-reported `SoC` percent retained distinctly from estimated values.
    pub reported_soc_percent: Option<u8>,
    /// `ESR`-compensated voltage `SoC` percent when the tier supports voltage `SoC`.
    pub esr_voltage_soc_percent: Option<u8>,
    /// Hybrid Coulomb `SoC` percent when the tier supports Coulomb integration and is anchored.
    pub coulomb_soc_percent: Option<u8>,
    /// Hybrid Coulomb remaining charge in milliamp-hours.
    pub coulomb_ah_remaining_milliamp_hours: Option<u32>,
    /// Hybrid Coulomb remaining energy in milliwatt-hours.
    pub coulomb_wh_remaining_milliwatt_hours: Option<u64>,
    /// Provenance of the active Coulomb anchor.
    pub coulomb_anchor: MobileBatterySocAnchorSourceDto,
    /// Reason why Coulomb `SoC` is unavailable or held stale, when applicable.
    pub coulomb_unavailable: Option<MobileBatterySocUnavailableReasonDto>,
    /// Online `OCV` curve bin confidence coverage in permille (`0..=1000`).
    pub ocv_coverage_permille: u16,
    /// Whether the learned `OCV` curve is sufficiently covered and actively used.
    pub ocv_curve_active: bool,
    /// Number of accepted Kalman updates in the `OCV` curve learner.
    pub ocv_update_count: u16,
    /// Primary `SoC` percent chosen according to `active_mode` with graceful fallback.
    pub selected_soc_percent: Option<u8>,
    /// Provenance describing how `selected_soc_percent` was produced.
    pub selected_soc_source: MobileBatteryEstimatedSocSourceDto,
    /// Conservative pack resistance in milliohms used for safety and sag warning projections.
    pub safety_effective_resistance_milliohms: Option<u32>,
    /// Selection provenance for `safety_effective_resistance_milliohms`.
    pub safety_resistance_provenance: MobileResistanceProvenanceDto,
}

/// Stable controls, capability, readiness, and primary-charge values for the estimator summary.
///
/// A diagnostic-only update never changes this record or advances its revision.
#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileBatteryEstimatorSummaryDto {
    /// Whether the user has opted into the estimator.
    pub enabled: bool,
    /// Whether the estimator can currently run for this connection.
    pub active: bool,
    /// Current capability and settings-visibility evaluation.
    pub eligibility: MobileBatteryEstimatorEligibilityDto,
    /// Configured output selection mode.
    pub active_mode: MobileBatteryEstimatorModeDto,
    /// Whether the active pack requires user review.
    pub needs_pack_review: bool,
    /// Readiness status of ESR sag compensation.
    pub esr_status: MobileBatteryEstimatorSubsystemStatusDto,
    /// Readiness status of hybrid Coulomb charge counting.
    pub coulomb_status: MobileBatteryEstimatorSubsystemStatusDto,
    /// Readiness status of online OCV learning.
    pub ocv_status: MobileBatteryEstimatorSubsystemStatusDto,
    /// Device-reported state of charge, when available.
    pub reported_soc_percent: Option<u8>,
    /// Primary state of charge chosen by the configured mode, when available.
    pub selected_soc_percent: Option<u8>,
    /// Provenance of the primary state of charge.
    pub selected_soc_source: MobileBatteryEstimatedSocSourceDto,
}

/// Measurements and estimator detail values for the battery settings detail surface.
///
/// Readiness is repeated here so a detail consumer can render its own status without combining
/// the summary and detail groups. Changes here do not invalidate the summary group.
#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileBatteryEstimatorDetailsDto {
    /// Readiness status of ESR sag compensation.
    pub esr_status: MobileBatteryEstimatorSubsystemStatusDto,
    /// Readiness status of hybrid Coulomb charge counting.
    pub coulomb_status: MobileBatteryEstimatorSubsystemStatusDto,
    /// Readiness status of online OCV learning.
    pub ocv_status: MobileBatteryEstimatorSubsystemStatusDto,
    /// Observed terminal pack voltage in millivolts.
    pub observed_voltage_mv: Option<u32>,
    /// IR-compensated pack voltage in millivolts when compensation was applied.
    pub compensated_voltage_mv: Option<u32>,
    /// Learned pack ESR in milliohms when a valid fit is held.
    pub learned_esr_milliohms: Option<u32>,
    /// Uncentered goodness-of-fit R squared in permille (`0..=1000`).
    pub esr_r_squared_permille: Option<u16>,
    /// Elapsed time since the last accepted ESR fit in milliseconds.
    pub esr_fit_age_ms: Option<u64>,
    /// Raw ESR status bitmask emitted by the estimator.
    pub esr_status_flags: u32,
    /// ESR-compensated voltage state of charge, when supported.
    pub esr_voltage_soc_percent: Option<u8>,
    /// Hybrid Coulomb state of charge when anchored.
    pub coulomb_soc_percent: Option<u8>,
    /// Hybrid Coulomb remaining charge in milliamp-hours.
    pub coulomb_ah_remaining_milliamp_hours: Option<u32>,
    /// Hybrid Coulomb remaining energy in milliwatt-hours.
    pub coulomb_wh_remaining_milliwatt_hours: Option<u64>,
    /// Provenance of the active Coulomb anchor.
    pub coulomb_anchor: MobileBatterySocAnchorSourceDto,
    /// Reason why Coulomb state of charge is unavailable or held stale.
    pub coulomb_unavailable: Option<MobileBatterySocUnavailableReasonDto>,
    /// Online OCV curve bin confidence coverage in permille (`0..=1000`).
    pub ocv_coverage_permille: u16,
    /// Whether the learned OCV curve is sufficiently covered and actively used.
    pub ocv_curve_active: bool,
    /// Number of accepted Kalman updates in the OCV curve learner.
    pub ocv_update_count: u16,
    /// Conservative pack resistance in milliohms used for safety and sag projections.
    pub safety_effective_resistance_milliohms: Option<u32>,
    /// Selection provenance for the conservative pack resistance.
    pub safety_resistance_provenance: MobileResistanceProvenanceDto,
}

impl From<BatteryEstimatorProjectionView> for MobileBatteryEstimatorSummaryDto {
    fn from(value: BatteryEstimatorProjectionView) -> Self {
        Self {
            enabled: value.enabled,
            active: value.active,
            eligibility: value.eligibility,
            active_mode: value.active_mode,
            needs_pack_review: value.needs_pack_review,
            esr_status: value.esr_status,
            coulomb_status: value.coulomb_status,
            ocv_status: value.ocv_status,
            reported_soc_percent: value.reported_soc_percent,
            selected_soc_percent: value.selected_soc_percent,
            selected_soc_source: value.selected_soc_source,
        }
    }
}

impl From<BatteryEstimatorProjectionView> for MobileBatteryEstimatorDetailsDto {
    fn from(value: BatteryEstimatorProjectionView) -> Self {
        Self {
            esr_status: value.esr_status,
            coulomb_status: value.coulomb_status,
            ocv_status: value.ocv_status,
            observed_voltage_mv: value.observed_voltage_mv,
            compensated_voltage_mv: value.compensated_voltage_mv,
            learned_esr_milliohms: value.learned_esr_milliohms,
            esr_r_squared_permille: value.esr_r_squared_permille,
            esr_fit_age_ms: value.esr_fit_age_ms,
            esr_status_flags: value.esr_status_flags,
            esr_voltage_soc_percent: value.esr_voltage_soc_percent,
            coulomb_soc_percent: value.coulomb_soc_percent,
            coulomb_ah_remaining_milliamp_hours: value.coulomb_ah_remaining_milliamp_hours,
            coulomb_wh_remaining_milliwatt_hours: value.coulomb_wh_remaining_milliwatt_hours,
            coulomb_anchor: value.coulomb_anchor,
            coulomb_unavailable: value.coulomb_unavailable,
            ocv_coverage_permille: value.ocv_coverage_permille,
            ocv_curve_active: value.ocv_curve_active,
            ocv_update_count: value.ocv_update_count,
            safety_effective_resistance_milliohms: value.safety_effective_resistance_milliohms,
            safety_resistance_provenance: value.safety_resistance_provenance,
        }
    }
}

/// One revisioned battery estimator snapshot for the current Rust-owned connection.
///
/// Each payload is complete and its revision is independent. A summary consumer can ignore
/// `details_revision`; a detail consumer can ignore `summary_revision`. `generation` fences a
/// snapshot from a replaced connection attempt.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileBatteryEstimatorProjectionSnapshotDto {
    /// Rust-issued connection generation that owns this projection.
    pub generation: u64,
    /// Advances when settings, eligibility, statuses, or primary charge values change.
    pub summary_revision: u64,
    /// Advances when measured voltage, estimator diagnostics, or detailed values change.
    pub details_revision: u64,
    /// Complete stable summary payload derived from Rust session state.
    pub summary: MobileBatteryEstimatorSummaryDto,
    /// Complete measurements and estimator-detail payload derived from Rust session state.
    pub details: MobileBatteryEstimatorDetailsDto,
}

#[derive(Debug, Default)]
pub(crate) struct BatteryEstimatorProjectionRevisionState {
    generation: Option<u64>,
    summary_revision: u64,
    details_revision: u64,
    summary: Option<MobileBatteryEstimatorSummaryDto>,
    details: Option<MobileBatteryEstimatorDetailsDto>,
}

impl BatteryEstimatorProjectionRevisionState {
    /// Observes one projection, returning the complete snapshot and whether any revision advanced.
    fn observe(
        &mut self,
        generation: u64,
        projection: BatteryEstimatorProjectionView,
    ) -> (MobileBatteryEstimatorProjectionSnapshotDto, bool) {
        let mut changed = false;
        if self.generation != Some(generation) {
            self.generation = Some(generation);
            self.summary_revision = 0;
            self.details_revision = 0;
            self.summary = None;
            self.details = None;
            changed = true;
        }

        let summary = MobileBatteryEstimatorSummaryDto::from(projection);
        if self.summary != Some(summary) {
            self.summary_revision = self.summary_revision.saturating_add(1);
            self.summary = Some(summary);
            changed = true;
        }

        let details = MobileBatteryEstimatorDetailsDto::from(projection);
        if self.details != Some(details) {
            self.details_revision = self.details_revision.saturating_add(1);
            self.details = Some(details);
            changed = true;
        }

        (
            MobileBatteryEstimatorProjectionSnapshotDto {
                generation,
                summary_revision: self.summary_revision,
                details_revision: self.details_revision,
                summary,
                details,
            },
            changed,
        )
    }
}

fn battery_estimator_freshness(
    telemetry: Option<&TelemetrySnapshotDto>,
    now_ms: u64,
) -> (bool, Option<u64>) {
    let Some(telemetry) = telemetry else {
        return (true, None);
    };
    let fallback_at = telemetry.at_ms.map(|timestamp| timestamp.milliseconds);
    let voltage_at = telemetry
        .voltage_observed_at_ms
        .map(|timestamp| timestamp.milliseconds)
        .or(fallback_at);
    let current_at = telemetry
        .battery_current_observed_at_ms
        .map(|timestamp| timestamp.milliseconds)
        .or(fallback_at);
    let is_stale = !telemetry_sample_is_fresh(voltage_at, now_ms)
        || !telemetry_sample_is_fresh(current_at, now_ms);
    if is_stale {
        return (true, None);
    }
    let next_stale_at_ms = voltage_at.zip(current_at).map(|(voltage_at, current_at)| {
        voltage_at
            .min(current_at)
            .saturating_add(cutout_ride_maps::TELEMETRY_FRESHNESS_MILLISECONDS)
            .saturating_add(1)
    });
    (false, next_stale_at_ms)
}

#[cfg(test)]
fn battery_estimator_telemetry_is_stale(
    telemetry: Option<&TelemetrySnapshotDto>,
    now_ms: u64,
) -> bool {
    battery_estimator_freshness(telemetry, now_ms).0
}

#[cfg(test)]
fn battery_estimator_next_stale_at_ms(telemetry: Option<&TelemetrySnapshotDto>) -> Option<u64> {
    let telemetry = telemetry?;
    let fallback_at = telemetry.at_ms.map(|timestamp| timestamp.milliseconds);
    let voltage_at = telemetry
        .voltage_observed_at_ms
        .map(|timestamp| timestamp.milliseconds)
        .or(fallback_at)?;
    let current_at = telemetry
        .battery_current_observed_at_ms
        .map(|timestamp| timestamp.milliseconds)
        .or(fallback_at)?;
    Some(
        voltage_at
            .min(current_at)
            .saturating_add(cutout_ride_maps::TELEMETRY_FRESHNESS_MILLISECONDS)
            .saturating_add(1),
    )
}

impl BatteryEstimatorProjectionView {
    fn from_projection(
        projection: &BatteryEstimatorProjection,
        is_stale: bool,
        needs_pack_review: bool,
    ) -> Self {
        let (esr_status, coulomb_status, ocv_status) =
            mobile_battery_estimator_subsystem_statuses(projection, is_stale, needs_pack_review);
        Self {
            enabled: projection.enabled,
            active: projection.active,
            eligibility: projection.eligibility.into(),
            active_mode: projection.active_mode.into(),
            needs_pack_review,
            esr_status,
            coulomb_status,
            ocv_status,
            observed_voltage_mv: projection.observed_voltage_mv,
            compensated_voltage_mv: projection.compensated_voltage_mv,
            learned_esr_milliohms: projection.learned_esr_milliohms,
            esr_r_squared_permille: projection.esr_r_squared_permille,
            esr_fit_age_ms: projection.esr_fit_age_ms,
            esr_status_flags: projection.esr_status_flags.bits(),
            reported_soc_percent: projection.reported_soc_percent,
            esr_voltage_soc_percent: projection.esr_voltage_soc_percent,
            coulomb_soc_percent: projection.coulomb_soc_percent,
            coulomb_ah_remaining_milliamp_hours: projection.coulomb_ah_remaining_milliamp_hours,
            coulomb_wh_remaining_milliwatt_hours: projection.coulomb_wh_remaining_milliwatt_hours,
            coulomb_anchor: projection.coulomb_anchor.into(),
            coulomb_unavailable: projection.coulomb_unavailable.map(Into::into),
            ocv_coverage_permille: projection.ocv_coverage_permille,
            ocv_curve_active: projection.ocv_curve_active,
            ocv_update_count: projection.ocv_update_count,
            selected_soc_percent: projection.selected_soc_percent,
            selected_soc_source: projection.selected_soc_source.into(),
            safety_effective_resistance_milliohms: projection.safety_effective_resistance_milliohms,
            safety_resistance_provenance: projection.safety_resistance_provenance.into(),
        }
    }
}

/// Derives `(esr_status, coulomb_status, ocv_status)` directly from a core estimator projection,
/// telemetry freshness flag, and pack-review flag so Swift and Kotlin UI layers never duplicate
/// readiness rules.
#[must_use]
pub const fn mobile_battery_estimator_subsystem_statuses(
    projection: &BatteryEstimatorProjection,
    is_stale: bool,
    needs_pack_review: bool,
) -> (
    MobileBatteryEstimatorSubsystemStatusDto,
    MobileBatteryEstimatorSubsystemStatusDto,
    MobileBatteryEstimatorSubsystemStatusDto,
) {
    use MobileBatteryEstimatorSubsystemStatusDto as Status;

    if !projection.eligibility.show_in_settings {
        return (
            Status::Unsupported,
            Status::Unsupported,
            Status::Unsupported,
        );
    }
    if !projection.enabled {
        return (Status::Inactive, Status::Inactive, Status::Inactive);
    }
    if is_stale || needs_pack_review {
        return (Status::Paused, Status::Paused, Status::Paused);
    }
    if !projection.active {
        return (Status::Inactive, Status::Inactive, Status::Inactive);
    }

    let esr_status = if projection.learned_esr_milliohms.is_some()
        || projection.esr_status_flags.is_est_valid()
        || projection.esr_status_flags.is_override()
    {
        Status::Active
    } else {
        Status::CollectingData
    };

    let missing = projection.eligibility.missing_for_coulomb;
    let tier = projection.eligibility.max_supported_tier;

    let coulomb_status = if missing.chemistry {
        Status::NeedsChemistry
    } else if missing.series_cells {
        Status::NeedsCellCount
    } else if missing.rated_capacity {
        Status::NeedsCapacity
    } else if !tier.supports_coulomb() {
        Status::Inactive
    } else {
        match projection.coulomb_unavailable {
            Some(BatterySocUnavailableReason::UnsupportedChemistry) => Status::NeedsChemistry,
            Some(BatterySocUnavailableReason::InvalidCells) => Status::NeedsCellCount,
            Some(BatterySocUnavailableReason::MissingCapacity) => Status::NeedsCapacity,
            Some(BatterySocUnavailableReason::StaleOrGap) => Status::Paused,
            Some(
                BatterySocUnavailableReason::SettlingAtBoot
                | BatterySocUnavailableReason::InvalidVoltage,
            ) => Status::CollectingData,
            None => {
                if projection.coulomb_soc_percent.is_some() {
                    Status::Active
                } else {
                    Status::CollectingData
                }
            }
        }
    };

    let ocv_status = if missing.chemistry {
        Status::NeedsChemistry
    } else if missing.series_cells {
        Status::NeedsCellCount
    } else if missing.rated_capacity {
        Status::NeedsCapacity
    } else if !projection.eligibility.supports_ocv_learning || !tier.supports_ocv_learning() {
        Status::Inactive
    } else if projection.ocv_curve_active {
        Status::Active
    } else {
        Status::Learning
    };

    (esr_status, coulomb_status, ocv_status)
}

#[uniffi::export]
impl RideDatabaseHandle {
    /// Loads saved per-device battery estimator preferences, defaulting to disabled `ESR` mode.
    ///
    /// # Errors
    ///
    /// Returns [`MobileRideDatabaseError`] when the device identity is invalid, the database is
    /// closed, or stored values cannot be decoded.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI owns boundary strings"
    )]
    pub fn battery_estimator_preferences(
        &self,
        device_identity: String,
    ) -> Result<MobileBatteryEstimatorPreferencesDto, MobileRideDatabaseError> {
        self.inner
            .battery_estimator_preferences(&device_identity)
            .map(Into::into)
            .map_err(map_ride_database_error)
    }

    /// Saves per-device battery estimator preferences atomically.
    ///
    /// # Errors
    ///
    /// Returns [`MobileRideDatabaseError`] when the identity or override fields are invalid, the
    /// database is closed, or `SQLite` cannot commit the row.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI owns boundary strings and records"
    )]
    pub fn save_battery_estimator_preferences(
        &self,
        device_identity: String,
        preferences: MobileBatteryEstimatorPreferencesDto,
    ) -> Result<(), MobileRideDatabaseError> {
        let persisted = PersistedBatteryEstimatorPreferences::from(preferences);
        self.inner
            .save_battery_estimator_preferences(&device_identity, &persisted)
            .map_err(map_ride_database_error)
    }

    /// Deletes persisted battery estimator preferences for one device identity, returning `true`
    /// when a row was removed.
    ///
    /// # Errors
    ///
    /// Returns [`MobileRideDatabaseError`] when the identity is invalid, the database is closed,
    /// or `SQLite` cannot commit the deletion.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI owns boundary strings"
    )]
    pub fn delete_battery_estimator_preferences(
        &self,
        device_identity: String,
    ) -> Result<bool, MobileRideDatabaseError> {
        self.inner
            .delete_battery_estimator_preferences(&device_identity)
            .map_err(map_ride_database_error)
    }

    /// Deletes persisted learned battery estimator state for one device identity, returning `true`
    /// when a row was removed.
    ///
    /// # Errors
    ///
    /// Returns [`MobileRideDatabaseError`] when the identity is invalid, the database is closed,
    /// or `SQLite` cannot commit the deletion.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI owns boundary strings"
    )]
    pub fn clear_battery_estimator_state(
        &self,
        device_identity: String,
    ) -> Result<bool, MobileRideDatabaseError> {
        self.inner
            .clear_battery_estimator_state(&device_identity)
            .map_err(map_ride_database_error)
    }
}

/// Cancellable observer for revisioned battery estimator projections from one session handle.
#[derive(Debug, uniffi::Object)]
pub struct MobileBatteryEstimatorObserver {
    session: std::sync::Arc<CutoutSessionStateHandle>,
    cancel: tokio::sync::watch::Sender<bool>,
}

#[uniffi::export(async_runtime = "tokio")]
impl MobileBatteryEstimatorObserver {
    /// Cancels any active wait immediately and prevents further snapshots. Idempotent.
    pub fn cancel(&self) {
        self.cancel.send_replace(true);
    }

    /// Waits for the initial snapshot (when cursor fields are omitted) or the next changed
    /// latest snapshot. Returns `None` once [`Self::cancel`] has been called.
    ///
    /// The watch is bounded and coalesces intermediate revisions. Rust also wakes the observer
    /// when the newest required telemetry sample crosses its freshness deadline.
    pub async fn next(
        &self,
        after_generation: Option<u64>,
        after_summary_revision: Option<u64>,
        after_details_revision: Option<u64>,
        now_ms: u64,
    ) -> Option<MobileBatteryEstimatorProjectionSnapshotDto> {
        let mut cancelled = self.cancel.subscribe();
        if *cancelled.borrow() {
            return None;
        }
        self.session
            .observe_device_battery_estimator_projection_until_cancelled(
                after_generation,
                after_summary_revision,
                after_details_revision,
                now_ms,
                &mut cancelled,
            )
            .await
    }
}

#[uniffi::export]
impl CutoutSessionStateHandle {
    /// Creates a cancellable observer for this session's battery estimator projection.
    #[must_use]
    pub fn create_battery_estimator_observer(
        self: std::sync::Arc<Self>,
    ) -> std::sync::Arc<MobileBatteryEstimatorObserver> {
        std::sync::Arc::new(MobileBatteryEstimatorObserver {
            session: self,
            cancel: tokio::sync::watch::channel(false).0,
        })
    }

    /// Returns the battery estimator preferences currently applied to the in-memory session.
    ///
    /// `updated_at_ms` is always `0` because the in-memory engine does not store save timestamps.
    #[must_use]
    pub fn device_battery_estimator_preferences(&self) -> MobileBatteryEstimatorPreferencesDto {
        self.lock_inner().battery_estimator_settings().into()
    }

    /// Applies updated battery estimator preferences to the in-memory session.
    pub fn apply_device_battery_estimator_preferences(
        &self,
        preferences: MobileBatteryEstimatorPreferencesDto,
    ) {
        {
            let mut session = self.lock_inner();
            session.set_battery_estimator_settings(preferences.into());
        }
        self.signal_battery_estimator_projection_changed();
    }

    /// Persists per-device battery estimator preferences before applying them to the live
    /// session, and when enabled loads and restores pack-fingerprint-matched `ESR`, `OCV`, and
    /// Coulomb `SoC` state.
    ///
    /// When a database is attached, a failed save returns an error without mutating the live
    /// session. When no database is attached (for example, a demo or in-memory session),
    /// preferences are applied directly in memory.
    ///
    /// Call off native UI and callback threads.
    ///
    /// # Errors
    ///
    /// Returns [`MobileRideDatabaseError`] when the identity or override fields are invalid, the
    /// database is closed, or `SQLite` cannot commit or read the row.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI owns boundary strings and records"
    )]
    pub fn save_device_battery_estimator_preferences(
        &self,
        device_identity: String,
        preferences: MobileBatteryEstimatorPreferencesDto,
    ) -> Result<(), MobileRideDatabaseError> {
        let generation = self.estimator_generation_for(&device_identity)?;
        let _selection = self
            .configuration_updates
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let persisted = PersistedBatteryEstimatorPreferences::from(preferences);
        let settings = BatteryEstimatorSettings::from(preferences);
        let flush_before_disable = if settings.enabled {
            None
        } else {
            let session = self.lock_inner();
            if session.can_persist_battery_estimator_state(&device_identity) {
                let updated_at_ms = if persisted.updated_at_ms > 0 {
                    persisted.updated_at_ms
                } else {
                    current_wall_time_ms()
                };
                Some(session.export_battery_estimator_state(updated_at_ms))
            } else {
                None
            }
        };
        if let Some(database) = self.diagnostic_database.as_ref() {
            database
                .save_battery_estimator_preferences(&device_identity, &persisted)
                .map_err(map_ride_database_error)?;
            if let Some(exported) = flush_before_disable {
                persist_exported_state_if_nonempty(database, &device_identity, &exported)?;
            }
        }
        self.apply_and_restore_battery_estimator(
            generation,
            &device_identity,
            settings,
            self.diagnostic_database.as_ref(),
        )
    }

    /// Loads saved per-device estimator preferences from the attached database, applies them to
    /// the session, and when enabled loads and restores pack-fingerprint-matched `ESR`, `OCV`, and
    /// Coulomb `SoC` state.
    ///
    /// Call off native UI and callback threads.
    ///
    /// # Errors
    ///
    /// Returns [`MobileRideDatabaseError::StorageFailure`] when no database is attached or
    /// another [`MobileRideDatabaseError`] when the identity is invalid or `SQLite` fails.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI owns boundary strings"
    )]
    pub fn sync_device_battery_estimator_from_database(
        &self,
        device_identity: String,
    ) -> Result<(), MobileRideDatabaseError> {
        let generation = self.estimator_generation_for(&device_identity)?;
        let _selection = self
            .configuration_updates
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let database = self
            .diagnostic_database
            .as_ref()
            .ok_or(MobileRideDatabaseError::StorageFailure)?;
        let saved_preferences = database
            .battery_estimator_preferences(&device_identity)
            .map_err(map_ride_database_error)?;
        let settings = BatteryEstimatorSettings::from(MobileBatteryEstimatorPreferencesDto::from(
            saved_preferences,
        ));
        self.apply_and_restore_battery_estimator(
            generation,
            &device_identity,
            settings,
            Some(database),
        )
    }

    /// Exports learned `ESR`, `OCV`, and Coulomb `SoC` state from the session and persists it to
    /// the attached database under `device_identity`.
    ///
    /// Call off native UI and callback threads.
    ///
    /// # Errors
    ///
    /// Returns [`MobileRideDatabaseError::StorageFailure`] when no database is attached or
    /// another [`MobileRideDatabaseError`] when the identity or snapshot fields are invalid or
    /// `SQLite` fails.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI owns boundary strings"
    )]
    pub fn persist_device_battery_estimator_state(
        &self,
        device_identity: String,
        updated_at_ms: u64,
    ) -> Result<(), MobileRideDatabaseError> {
        let database = self
            .diagnostic_database
            .as_ref()
            .ok_or(MobileRideDatabaseError::StorageFailure)?;
        let exported = {
            let session = self.lock_inner();
            if !session.can_persist_battery_estimator_state(&device_identity) {
                return Ok(());
            }
            session.export_battery_estimator_state(updated_at_ms)
        };
        persist_exported_state_if_nonempty(database, &device_identity, &exported)
    }

    /// Clears learned `ESR`, `OCV`, and Coulomb state for the active pack in the session while
    /// preserving any manual `ESR` override.
    pub fn reset_device_battery_estimator(&self) {
        self.lock_inner().reset_battery_estimator();
        self.signal_battery_estimator_projection_changed();
    }

    /// Explicitly anchors the session's hybrid Coulomb integrator at `100%` after a verified full
    /// charge. Returns `false` when inactive or when the active pack tier does not support Coulomb
    /// integration.
    pub fn anchor_device_battery_estimator_full_charge(&self) -> bool {
        let anchored = self.lock_inner().anchor_battery_estimator_full_charge();
        if anchored {
            self.signal_battery_estimator_projection_changed();
        }
        anchored
    }
}

impl CutoutSessionStateHandle {
    async fn observe_device_battery_estimator_projection_until_cancelled(
        &self,
        after_generation: Option<u64>,
        after_summary_revision: Option<u64>,
        after_details_revision: Option<u64>,
        now_ms: u64,
        cancelled: &mut tokio::sync::watch::Receiver<bool>,
    ) -> Option<MobileBatteryEstimatorProjectionSnapshotDto> {
        let mut changes = self.battery_estimator_projection_changes.subscribe();
        let observation_started = Instant::now();
        let Some((generation, summary_revision, details_revision)) = after_generation
            .zip(after_summary_revision)
            .zip(after_details_revision)
            .map(|((generation, summary_revision), details_revision)| {
                (generation, summary_revision, details_revision)
            })
        else {
            return Some(self.device_battery_estimator_projection_at(now_ms).0);
        };

        loop {
            if *cancelled.borrow() {
                return None;
            }
            let observer_now_ms = now_ms.saturating_add(
                u64::try_from(observation_started.elapsed().as_millis()).unwrap_or(u64::MAX),
            );
            let (snapshot, next_stale_at_ms) =
                self.device_battery_estimator_projection_at(observer_now_ms);
            if snapshot.generation != generation
                || snapshot.summary_revision != summary_revision
                || snapshot.details_revision != details_revision
            {
                return Some(snapshot);
            }

            if let Some(deadline) = next_stale_at_ms
                && deadline > observer_now_ms
            {
                tokio::select! {
                    stop = cancelled.changed() => {
                        if stop.is_err() || *cancelled.borrow() {
                            return None;
                        }
                    }
                    updated = changes.changed() => {
                        if updated.is_err() {
                            return Some(snapshot);
                        }
                    }
                    () = tokio::time::sleep(Duration::from_millis(deadline - observer_now_ms)) => {}
                }
            } else {
                tokio::select! {
                    stop = cancelled.changed() => {
                        if stop.is_err() || *cancelled.borrow() {
                            return None;
                        }
                    }
                    updated = changes.changed() => {
                        if updated.is_err() {
                            return Some(snapshot);
                        }
                    }
                }
            }
        }
    }

    #[cfg(test)]
    async fn observe_device_battery_estimator_projection(
        &self,
        after_generation: Option<u64>,
        after_summary_revision: Option<u64>,
        after_details_revision: Option<u64>,
        now_ms: u64,
    ) -> MobileBatteryEstimatorProjectionSnapshotDto {
        let (_tx, mut rx) = tokio::sync::watch::channel(false);
        self.observe_device_battery_estimator_projection_until_cancelled(
            after_generation,
            after_summary_revision,
            after_details_revision,
            now_ms,
            &mut rx,
        )
        .await
        .expect("uncancelled test observer returns a snapshot")
    }

    /// Observes the current projection while the caller already holds the session lock.
    ///
    /// Returns the snapshot, the next staleness deadline, and whether any revision advanced.
    pub(crate) fn battery_estimator_projection_snapshot_locked(
        &self,
        session: &crate::MobileSessionState,
        now_ms: u64,
    ) -> (
        MobileBatteryEstimatorProjectionSnapshotDto,
        Option<u64>,
        bool,
    ) {
        let generation = session.session_state().connection.snapshot().generation;
        let projection = session.battery_estimator_projection();
        let needs_pack_review = session.battery_estimator_needs_pack_review();
        let telemetry = session.telemetry_snapshot();
        let (is_stale, next_stale_at_ms) = battery_estimator_freshness(telemetry.as_ref(), now_ms);
        let projection = BatteryEstimatorProjectionView::from_projection(
            &projection,
            is_stale,
            needs_pack_review,
        );
        let (snapshot, changed) = self
            .battery_estimator_projection_revisions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .observe(generation, projection);
        (snapshot, next_stale_at_ms, changed)
    }

    fn device_battery_estimator_projection_at(
        &self,
        now_ms: u64,
    ) -> (MobileBatteryEstimatorProjectionSnapshotDto, Option<u64>) {
        let session = self.lock_inner();
        let (snapshot, next_stale_at_ms, _changed) =
            self.battery_estimator_projection_snapshot_locked(&session, now_ms);
        drop(session);
        (snapshot, next_stale_at_ms)
    }

    fn estimator_generation_for(&self, identity: &str) -> Result<u64, MobileRideDatabaseError> {
        let attempt = self.connection_attempt_snapshot();
        if attempt
            .token
            .is_some_and(|token| token.platform_identifier.trim() != identity.trim())
        {
            return Err(MobileRideDatabaseError::InvalidIdentifier);
        }
        Ok(attempt.generation)
    }

    // The transport can replace the attempt while SQLite is reading. Check under
    // the mutation lock even for a reconnect to the same platform identifier.
    fn lock_estimator_generation(
        &self,
        generation: u64,
    ) -> Result<std::sync::MutexGuard<'_, crate::MobileSessionState>, MobileRideDatabaseError> {
        let session = self.lock_inner();
        if session.session_state().connection.snapshot().generation != generation {
            return Err(MobileRideDatabaseError::InvalidIdentifier);
        }
        Ok(session)
    }

    fn apply_and_restore_battery_estimator(
        &self,
        generation: u64,
        device_identity: &str,
        settings: BatteryEstimatorSettings,
        database: Option<&libcutout_persistence::RideDatabase>,
    ) -> Result<(), MobileRideDatabaseError> {
        let (pack_fingerprint, already_synced) = {
            let session = self.lock_estimator_generation(generation)?;
            let fp = session.battery_estimator_pack_fingerprint_for(&settings);
            let synced = session.battery_estimator_state_synced_for(device_identity, fp);
            (fp, synced)
        };
        if settings.enabled
            && !already_synced
            && let Some(database) = database
        {
            let persisted_state = database
                .load_battery_estimator_state(device_identity, pack_fingerprint)
                .map_err(map_ride_database_error)?;
            let now_wall_ms = current_wall_time_ms();
            let mut session = self.lock_estimator_generation(generation)?;
            session.set_battery_estimator_settings(settings);
            if session.battery_estimator_pack_fingerprint() == pack_fingerprint
                && !session.battery_estimator_state_synced_for(device_identity, pack_fingerprint)
            {
                match persisted_state {
                    Some(persisted) => {
                        let core_state = BatteryEstimatorPersistedState {
                            pack_fingerprint: persisted.pack_fingerprint,
                            updated_at_ms: persisted.updated_at_ms,
                            esr: persisted.esr,
                            ocv: persisted.ocv,
                            soc: persisted.soc,
                        };
                        let outcome = session
                            .restore_battery_estimator_state_at(&core_state, Some(now_wall_ms));
                        match outcome {
                            BatteryEstimatorRestoreOutcome::Applied { .. } => {
                                session.mark_battery_estimator_state_synced(
                                    device_identity,
                                    pack_fingerprint,
                                );
                            }
                            BatteryEstimatorRestoreOutcome::IneligiblePack
                            | BatteryEstimatorRestoreOutcome::PackFingerprintMismatch { .. } => {}
                        }
                    }
                    None => {
                        if session.battery_estimator_eligibility().show_in_settings {
                            session.mark_battery_estimator_state_synced(
                                device_identity,
                                pack_fingerprint,
                            );
                        }
                    }
                }
            }
        } else {
            let mut session = self.lock_estimator_generation(generation)?;
            session.set_battery_estimator_settings(settings);
        }
        self.signal_battery_estimator_projection_changed();
        Ok(())
    }
}

fn current_wall_time_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|elapsed| u64::try_from(elapsed.as_millis()).ok())
        .unwrap_or(0)
}

fn persist_exported_state_if_nonempty(
    database: &libcutout_persistence::RideDatabase,
    device_identity: &str,
    exported: &BatteryEstimatorPersistedState,
) -> Result<(), MobileRideDatabaseError> {
    if exported.esr.is_none()
        && exported.soc.is_none()
        && exported
            .ocv
            .as_ref()
            .is_none_or(|ocv| ocv.update_count == 0)
    {
        return Ok(());
    }
    let persisted = PersistedBatteryEstimatorState {
        pack_fingerprint: exported.pack_fingerprint,
        updated_at_ms: exported.updated_at_ms,
        esr: exported.esr,
        ocv: exported.ocv,
        soc: exported.soc,
    };
    database
        .save_battery_estimator_state(device_identity, &persisted)
        .map_err(map_ride_database_error)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MobileSessionInputDto;
    use cutout_core::{MonotonicTimestamp, TelemetrySnapshot};
    use std::{fs, path::PathBuf, sync::Arc};

    use cutout_core::{
        BatteryEsrFilterProfile, BatteryEsrSnapshot, BatteryEsrStatusFlags,
        BatteryEstimatorPackContext, BatterySocSnapshot, evaluate_battery_estimator_eligibility,
    };

    struct TempDatabaseDir(PathBuf);

    impl TempDatabaseDir {
        fn new(label: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "cutout-battery-estimator-{label}-{}",
                uuid::Uuid::new_v4()
            ));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn db_path(&self) -> String {
            self.0.join("rides.sqlite").to_string_lossy().into_owned()
        }
    }

    impl Drop for TempDatabaseDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn base_context() -> BatteryEstimatorPackContext {
        BatteryEstimatorPackContext {
            pack_fingerprint: 42,
            device_reports_voltage: true,
            device_reports_signed_battery_current: true,
            chemistry: BatteryEstimatorChemistry::LiIon,
            series_cells: Some(20),
            parallel_cells: Some(4),
            rated_capacity_milliamp_hours: Some(15_000),
            baseline_pack_resistance_milliohms: Some(180),
            filter_profile: BatteryEsrFilterProfile::BleTelemetry,
        }
    }

    fn projection_for(
        context: &BatteryEstimatorPackContext,
        settings: &BatteryEstimatorSettings,
    ) -> BatteryEstimatorProjection {
        let eligibility = evaluate_battery_estimator_eligibility(context, settings);
        let active = settings.enabled && eligibility.show_in_settings;
        BatteryEstimatorProjection {
            enabled: settings.enabled,
            active,
            eligibility,
            active_mode: settings.mode,
            observed_voltage_mv: Some(76_800),
            compensated_voltage_mv: None,
            learned_esr_milliohms: None,
            esr_r_squared_permille: None,
            esr_fit_age_ms: None,
            esr_status_flags: BatteryEsrStatusFlags::NONE,
            reported_soc_percent: Some(68),
            esr_voltage_soc_percent: None,
            coulomb_soc_percent: None,
            coulomb_ah_remaining_milliamp_hours: None,
            coulomb_wh_remaining_milliwatt_hours: None,
            coulomb_anchor: BatterySocAnchorSource::Unanchored,
            coulomb_unavailable: None,
            ocv_coverage_permille: 0,
            ocv_curve_active: false,
            ocv_update_count: 0,
            selected_soc_percent: None,
            selected_soc_source: BatteryEstimatedSocSource::Inactive,
            safety_effective_resistance_milliohms: None,
            safety_resistance_provenance: ResistanceProvenance::Unavailable,
        }
    }

    #[test]
    fn estimator_freshness_is_derived_in_rust_from_each_required_observation_clock() {
        let current: TelemetrySnapshotDto = TelemetrySnapshot {
            at_ms: Some(MonotonicTimestamp::new(2_000)),
            voltage_observed_at_ms: Some(MonotonicTimestamp::new(1_000)),
            battery_current_observed_at_ms: Some(MonotonicTimestamp::new(2_000)),
            ..TelemetrySnapshot::default()
        }
        .into();

        assert!(!battery_estimator_telemetry_is_stale(Some(&current), 3_000));
        assert!(battery_estimator_telemetry_is_stale(Some(&current), 3_001));
        assert!(battery_estimator_telemetry_is_stale(Some(&current), 1_999));
        assert!(battery_estimator_telemetry_is_stale(None, 3_000));
        assert_eq!(
            battery_estimator_next_stale_at_ms(Some(&current)),
            Some(3_001)
        );

        let aggregate_timestamp_fallback: TelemetrySnapshotDto = TelemetrySnapshot {
            at_ms: Some(MonotonicTimestamp::new(3_000)),
            ..TelemetrySnapshot::default()
        }
        .into();
        assert!(!battery_estimator_telemetry_is_stale(
            Some(&aggregate_timestamp_fallback),
            5_000
        ));
        assert!(battery_estimator_telemetry_is_stale(
            Some(&aggregate_timestamp_fallback),
            5_001
        ));
        assert_eq!(
            battery_estimator_next_stale_at_ms(Some(&aggregate_timestamp_fallback)),
            Some(5_001)
        );
    }

    #[test]
    fn projection_revisions_isolate_details_and_restart_on_new_session_generation() {
        let settings = BatteryEstimatorSettings {
            enabled: true,
            ..BatteryEstimatorSettings::default()
        };
        let context = base_context();
        let mut projection = BatteryEstimatorProjectionView::from_projection(
            &projection_for(&context, &settings),
            false,
            false,
        );
        let mut revisions = BatteryEstimatorProjectionRevisionState::default();

        let (initial, initial_changed) = revisions.observe(7, projection);
        assert!(initial_changed);
        assert_eq!(initial.summary_revision, 1);
        assert_eq!(initial.details_revision, 1);

        let (unchanged, unchanged_changed) = revisions.observe(7, projection);
        assert!(!unchanged_changed);
        assert_eq!(unchanged, initial);

        projection.esr_fit_age_ms = Some(1_000);
        let (details_changed, details_flag) = revisions.observe(7, projection);
        assert!(details_flag);
        assert_eq!(details_changed.summary_revision, initial.summary_revision);
        assert_eq!(
            details_changed.details_revision,
            initial.details_revision + 1
        );

        projection.selected_soc_percent = Some(63);
        let (summary_changed, summary_flag) = revisions.observe(7, projection);
        assert!(summary_flag);
        assert_eq!(
            summary_changed.summary_revision,
            initial.summary_revision + 1
        );
        assert_eq!(
            summary_changed.details_revision,
            details_changed.details_revision
        );

        let (replaced, replaced_flag) = revisions.observe(8, projection);
        assert!(replaced_flag);
        assert_eq!(replaced.generation, 8);
        assert_eq!(replaced.summary_revision, 1);
        assert_eq!(replaced.details_revision, 1);
    }

    #[tokio::test]
    async fn projection_observer_coalesces_updates_and_fences_replaced_connections() {
        let session = CutoutSessionStateHandle::new();
        let initial = session
            .observe_device_battery_estimator_projection(None, None, None, 0)
            .await;
        assert_eq!(initial.summary_revision, 1);
        assert_eq!(initial.details_revision, 1);

        let connection = session.begin_connection_attempt("wheel-alpha".to_owned(), 1);
        let after_connection = session
            .observe_device_battery_estimator_projection(
                Some(initial.generation),
                Some(initial.summary_revision),
                Some(initial.details_revision),
                1,
            )
            .await;
        assert_eq!(after_connection.generation, connection.generation);
        assert_ne!(after_connection.generation, initial.generation);
        assert_eq!(after_connection.summary_revision, 1);
        assert_eq!(after_connection.details_revision, 1);

        let enabled = MobileBatteryEstimatorPreferencesDto {
            enabled: true,
            ..session.device_battery_estimator_preferences()
        };
        session.apply_device_battery_estimator_preferences(enabled);
        session.apply_device_battery_estimator_preferences(MobileBatteryEstimatorPreferencesDto {
            mode: MobileBatteryEstimatorModeDto::Voltage,
            ..enabled
        });

        let latest = tokio::time::timeout(
            Duration::from_millis(250),
            session.observe_device_battery_estimator_projection(
                Some(after_connection.generation),
                Some(after_connection.summary_revision),
                Some(after_connection.details_revision),
                1,
            ),
        )
        .await
        .expect("preference change wakes the pending observer");
        assert!(latest.summary.enabled);
        assert_eq!(
            latest.summary.active_mode,
            MobileBatteryEstimatorModeDto::Voltage
        );
        assert_eq!(
            latest.summary_revision,
            after_connection.summary_revision + 1
        );
        assert_eq!(latest.details_revision, after_connection.details_revision);
        assert_eq!(latest.details, after_connection.details);
    }

    #[tokio::test]
    async fn projection_observer_returns_when_live_telemetry_expires() {
        let session = CutoutSessionStateHandle::new();
        let token = session
            .begin_connection_attempt("battery-wheel".to_owned(), 0)
            .token
            .unwrap();
        session.connection_link_established(token.clone());
        session.observe_connection_notification(
            token.clone(),
            vec![
                2, 20, 157, 7, 1, 2, 97, 98, 99, 49, 50, 51, 0, 117, 115, 101, 114, 104, 97, 115,
                104, 0, 38, 208, 3,
            ],
        );
        session.resolve_device_session(token.clone(), false, 1);
        session
            .ingest_device_session(
                token.clone(),
                MobileSessionInputDto {
                    service: Vec::new(),
                    kind: crate::MobileSessionInputKindDto::LinkUp,
                    monotonic_ms: crate::MobileMonotonicMillisDto { milliseconds: 2 },
                    max_write_len: None,
                    channel: Vec::new(),
                    bytes: Vec::new(),
                },
            )
            .expect("linked VESC session accepts link-up");
        session
            .ingest_device_session(
                token,
                MobileSessionInputDto {
                    service: Vec::new(),
                    kind: crate::MobileSessionInputKindDto::Notification,
                    monotonic_ms: crate::MobileMonotonicMillisDto {
                        milliseconds: 3_001,
                    },
                    max_write_len: None,
                    channel: cutout_protocols::VESC_NOTIFY_CHANNEL.as_bytes().to_vec(),
                    bytes: vec![2, 11, 50, 0, 0, 1, 8, 0, 0, 4, 216, 1, 244, 17, 228, 3],
                },
            )
            .expect("VESC telemetry notification is accepted");

        session.apply_device_battery_estimator_preferences(MobileBatteryEstimatorPreferencesDto {
            enabled: true,
            ..session.device_battery_estimator_preferences()
        });
        let (fresh, _) = session.device_battery_estimator_projection_at(5_000);
        assert_ne!(
            fresh.summary.esr_status,
            MobileBatteryEstimatorSubsystemStatusDto::Paused
        );

        let stale = tokio::time::timeout(
            Duration::from_millis(250),
            session.observe_device_battery_estimator_projection(
                Some(fresh.generation),
                Some(fresh.summary_revision),
                Some(fresh.details_revision),
                5_000,
            ),
        )
        .await
        .expect("freshness deadline wakes the pending observer");
        assert_eq!(
            stale.summary.esr_status,
            MobileBatteryEstimatorSubsystemStatusDto::Paused
        );
    }

    #[tokio::test]
    async fn projection_observer_cancellation_does_not_lose_subsequent_updates() {
        let session = CutoutSessionStateHandle::new();
        let observer = Arc::clone(&session).create_battery_estimator_observer();
        let initial = observer
            .next(None, None, None, 0)
            .await
            .expect("initial snapshot");

        let cancelled = Arc::clone(&session).create_battery_estimator_observer();
        let cancel_handle = Arc::clone(&cancelled);
        let waiter = tokio::spawn(async move {
            cancelled
                .next(
                    Some(initial.generation),
                    Some(initial.summary_revision),
                    Some(initial.details_revision),
                    0,
                )
                .await
        });
        tokio::task::yield_now().await;
        cancel_handle.cancel();
        let cancelled_result = tokio::time::timeout(Duration::from_millis(100), waiter)
            .await
            .expect("explicit cancel wakes pending observer")
            .expect("observer task joins");
        assert!(cancelled_result.is_none());
        assert!(cancel_handle.next(None, None, None, 0).await.is_none());

        let dropped = tokio::time::timeout(
            Duration::from_millis(20),
            observer.next(
                Some(initial.generation),
                Some(initial.summary_revision),
                Some(initial.details_revision),
                0,
            ),
        )
        .await;
        assert!(dropped.is_err(), "unchanged observer must stay pending");

        let prefs = MobileBatteryEstimatorPreferencesDto {
            enabled: true,
            mode: MobileBatteryEstimatorModeDto::Voltage,
            ..session.device_battery_estimator_preferences()
        };
        session.apply_device_battery_estimator_preferences(prefs);

        let next = tokio::time::timeout(
            Duration::from_millis(100),
            observer.next(
                Some(initial.generation),
                Some(initial.summary_revision),
                Some(initial.details_revision),
                0,
            ),
        )
        .await
        .expect("subsequent observer receives update after prior future is dropped")
        .expect("uncancelled observer returns snapshot");
        assert!(next.summary.enabled);
        assert_eq!(
            next.summary.active_mode,
            MobileBatteryEstimatorModeDto::Voltage
        );
        assert_eq!(next.summary_revision, initial.summary_revision + 1);
        assert_eq!(next.details_revision, initial.details_revision);
    }

    #[tokio::test]
    async fn projection_observer_wakes_on_profile_resolve_and_battery_setup_changes() {
        let session = CutoutSessionStateHandle::new_demo_in_memory();

        let token = session
            .begin_connection_attempt("vesc-observer".to_owned(), 1)
            .token
            .unwrap();
        let initial = session
            .observe_device_battery_estimator_projection(None, None, None, 1)
            .await;
        assert!(!initial.summary.eligibility.show_in_settings);

        session.connection_link_established(token.clone());
        let profile = crate::VescBoardProfile {
            motor_pole_pairs: 15,
            gear_ratio_milli: 1_000,
            wheel_circumference: crate::Distance { value: 2_100 },
            battery_type: crate::VescBatteryType::LiIon,
            battery_cells: 20,
            battery_parallel_cells: 4,
            battery_cell_model: crate::VescBatteryCellModel::Unknown,
            charge_profile: Some(crate::MobileChargeProfileDto {
                session_id: 1,
                profile_id: 1,
                capacity_milliamp_hours: 15_000,
                capacity_source: crate::MobileChargeCapacitySourceDto::HardwareMeasured,
                verification: crate::MobileVerificationStatusDto::HardwareVerified,
                charge_flow_verification: crate::MobileVerificationStatusDto::HardwareVerified,
            }),
            reports_battery_current: true,
        };
        assert!(session.configure_connection_vesc_profile(token.clone(), profile));
        session.observe_connection_notification(
            token.clone(),
            vec![
                2, 20, 157, 7, 1, 2, 97, 98, 99, 49, 50, 51, 0, 117, 115, 101, 114, 104, 97, 115,
                104, 0, 38, 208, 3,
            ],
        );

        let waiter_session = Arc::clone(&session);
        let resolve_waiter = tokio::spawn(async move {
            waiter_session
                .observe_device_battery_estimator_projection(
                    Some(initial.generation),
                    Some(initial.summary_revision),
                    Some(initial.details_revision),
                    2,
                )
                .await
        });
        tokio::task::yield_now().await;
        session.resolve_device_session(token.clone(), false, 2);

        let resolved = tokio::time::timeout(Duration::from_millis(250), resolve_waiter)
            .await
            .expect("resolve_device_session wakes pending observer")
            .expect("observer task joins");
        assert!(resolved.summary.eligibility.show_in_settings);
        assert_eq!(resolved.generation, token.generation);
        assert_battery_setup_wakes_observer(&session, token, resolved).await;
    }

    async fn assert_battery_setup_wakes_observer(
        session: &Arc<CutoutSessionStateHandle>,
        token: crate::MobileConnectionAttemptTokenDto,
        resolved: MobileBatteryEstimatorProjectionSnapshotDto,
    ) {
        session
            .ingest_device_session(
                token.clone(),
                MobileSessionInputDto {
                    service: Vec::new(),
                    kind: crate::MobileSessionInputKindDto::LinkUp,
                    monotonic_ms: crate::MobileMonotonicMillisDto { milliseconds: 3 },
                    max_write_len: None,
                    channel: Vec::new(),
                    bytes: Vec::new(),
                },
            )
            .expect("linked VESC accepts link-up");
        // Fresh zero motor speed marks the vehicle stopped so battery setup edits are admitted.
        session
            .ingest_device_session(
                token.clone(),
                MobileSessionInputDto {
                    service: Vec::new(),
                    kind: crate::MobileSessionInputKindDto::Notification,
                    monotonic_ms: crate::MobileMonotonicMillisDto { milliseconds: 4 },
                    max_write_len: None,
                    channel: cutout_protocols::VESC_NOTIFY_CHANNEL.as_bytes().to_vec(),
                    bytes: vec![2, 9, 50, 0, 0, 0, 128, 0, 0, 0, 0, 16, 181, 3],
                },
            )
            .expect("stationary speed frame accepted");

        // Enable estimator with a chemistry override so saving rider Wh changes derived capacity
        // / pack eligibility or fingerprint and wakes the observer.
        let mut prefs = session.device_battery_estimator_preferences();
        prefs.enabled = true;
        prefs.chemistry_override = Some(MobileBatteryEstimatorChemistryDto::Unknown);
        session.apply_device_battery_estimator_preferences(prefs);
        let after_enable = session
            .observe_device_battery_estimator_projection(
                Some(resolved.generation),
                Some(resolved.summary_revision),
                Some(resolved.details_revision),
                4,
            )
            .await;

        let setup_before = session
            .connection_battery_setup(token.clone())
            .expect("verified session has battery setup");
        assert!(setup_before.can_edit);
        let saved_setup = session
            .save_connection_battery_setup(
                token.clone(),
                crate::MobileBatteryDraftDto {
                    expected_revision: setup_before.revision,
                    watt_hours: "900".to_owned(),
                    amp_hours: String::new(),
                    nominal_volts: String::new(),
                    variant_id: None,
                    confirm_conflict: false,
                },
            )
            .expect("save battery setup succeeds");
        assert_eq!(saved_setup.capacity_wh, Some(900));

        // Resetting battery setup must also signal the observer when derived state changes.
        let reset_waiter_session = Arc::clone(session);
        let reset_before = session
            .observe_device_battery_estimator_projection(None, None, None, 4)
            .await;
        let reset_waiter = tokio::spawn(async move {
            reset_waiter_session
                .observe_device_battery_estimator_projection(
                    Some(reset_before.generation),
                    Some(reset_before.summary_revision),
                    Some(reset_before.details_revision),
                    4,
                )
                .await
        });
        tokio::task::yield_now().await;
        let _ = session
            .reset_connection_battery_setup(token, saved_setup.revision)
            .expect("reset battery setup succeeds");
        assert!(reset_before.summary_revision >= after_enable.summary_revision);
        let _ = tokio::time::timeout(Duration::from_millis(50), reset_waiter).await;
    }

    #[tokio::test]
    async fn projection_observer_coalesces_replacement_and_ignores_unchanged_signals() {
        let session = CutoutSessionStateHandle::new();
        let initial = session
            .observe_device_battery_estimator_projection(None, None, None, 0)
            .await;

        // Signaling without any state mutation must not wake a pending observer.
        let unchanged_session = Arc::clone(&session);
        let unchanged = tokio::spawn(async move {
            unchanged_session
                .observe_device_battery_estimator_projection(
                    Some(initial.generation),
                    Some(initial.summary_revision),
                    Some(initial.details_revision),
                    0,
                )
                .await
        });
        tokio::task::yield_now().await;
        session.signal_battery_estimator_projection_changed();
        assert!(
            tokio::time::timeout(Duration::from_millis(25), unchanged)
                .await
                .is_err(),
            "unchanged signal must not advance revisions or wake observer"
        );

        // Rapid A -> B -> disconnect coalesces to the disconnected latest generation.
        let _a = session.begin_connection_attempt("wheel-a".to_owned(), 10);
        let _b = session.begin_connection_attempt("wheel-b".to_owned(), 20);
        let disconnected = session.disconnect_connection_attempt();

        let latest = tokio::time::timeout(
            Duration::from_millis(100),
            session.observe_device_battery_estimator_projection(
                Some(initial.generation),
                Some(initial.summary_revision),
                Some(initial.details_revision),
                20,
            ),
        )
        .await
        .expect("coalesced replacement wakes observer immediately");
        assert_eq!(latest.generation, disconnected.generation);
        assert_eq!(latest.summary_revision, 1);
        assert_eq!(latest.details_revision, 1);
        assert!(!latest.summary.eligibility.show_in_settings);
    }

    #[tokio::test]
    async fn projection_observer_preserves_lead_acid_policy_and_pauses_on_expiry() {
        let session = CutoutSessionStateHandle::new();
        let token = session
            .begin_connection_attempt("lead-acid-wheel".to_owned(), 0)
            .token
            .unwrap();
        session.connection_link_established(token.clone());
        let profile = crate::VescBoardProfile {
            motor_pole_pairs: 15,
            gear_ratio_milli: 1_000,
            wheel_circumference: crate::Distance { value: 2_100 },
            battery_type: crate::VescBatteryType::LeadAcid,
            battery_cells: 20,
            battery_parallel_cells: 1,
            battery_cell_model: crate::VescBatteryCellModel::Unknown,
            charge_profile: Some(crate::MobileChargeProfileDto {
                session_id: 1,
                profile_id: 1,
                capacity_milliamp_hours: 15_000,
                capacity_source: crate::MobileChargeCapacitySourceDto::HardwareMeasured,
                verification: crate::MobileVerificationStatusDto::HardwareVerified,
                charge_flow_verification: crate::MobileVerificationStatusDto::HardwareVerified,
            }),
            reports_battery_current: true,
        };
        assert!(session.configure_connection_vesc_profile(token.clone(), profile));
        session.observe_connection_notification(
            token.clone(),
            vec![
                2, 20, 157, 7, 1, 2, 97, 98, 99, 49, 50, 51, 0, 117, 115, 101, 114, 104, 97, 115,
                104, 0, 38, 208, 3,
            ],
        );
        session.resolve_device_session(token.clone(), false, 1);
        session
            .ingest_device_session(
                token.clone(),
                MobileSessionInputDto {
                    service: Vec::new(),
                    kind: crate::MobileSessionInputKindDto::LinkUp,
                    monotonic_ms: crate::MobileMonotonicMillisDto { milliseconds: 2 },
                    max_write_len: None,
                    channel: Vec::new(),
                    bytes: Vec::new(),
                },
            )
            .expect("linked VESC accepts link-up");
        session
            .ingest_device_session(
                token,
                MobileSessionInputDto {
                    service: Vec::new(),
                    kind: crate::MobileSessionInputKindDto::Notification,
                    monotonic_ms: crate::MobileMonotonicMillisDto {
                        milliseconds: 3_001,
                    },
                    max_write_len: None,
                    channel: cutout_protocols::VESC_NOTIFY_CHANNEL.as_bytes().to_vec(),
                    bytes: vec![2, 11, 50, 0, 0, 1, 8, 0, 0, 4, 216, 1, 244, 17, 228, 3],
                },
            )
            .expect("VESC telemetry accepted");

        session.apply_device_battery_estimator_preferences(MobileBatteryEstimatorPreferencesDto {
            enabled: true,
            chemistry_override: Some(MobileBatteryEstimatorChemistryDto::LeadAcid),
            ..session.device_battery_estimator_preferences()
        });

        let fresh = session
            .observe_device_battery_estimator_projection(None, None, None, 5_000)
            .await;
        assert_lead_acid_policy_and_expiry(&session, fresh).await;
    }

    async fn assert_lead_acid_policy_and_expiry(
        session: &CutoutSessionStateHandle,
        fresh: MobileBatteryEstimatorProjectionSnapshotDto,
    ) {
        assert_eq!(
            fresh.summary.eligibility.resolved_chemistry,
            MobileBatteryEstimatorChemistryDto::LeadAcid
        );
        assert_eq!(
            fresh.summary.esr_status,
            MobileBatteryEstimatorSubsystemStatusDto::CollectingData
        );
        assert_eq!(
            fresh.summary.coulomb_status,
            MobileBatteryEstimatorSubsystemStatusDto::Inactive
        );
        assert_eq!(
            fresh.summary.ocv_status,
            MobileBatteryEstimatorSubsystemStatusDto::Inactive
        );

        let paused = tokio::time::timeout(
            Duration::from_millis(250),
            session.observe_device_battery_estimator_projection(
                Some(fresh.generation),
                Some(fresh.summary_revision),
                Some(fresh.details_revision),
                5_000,
            ),
        )
        .await
        .expect("Lead Acid projection pauses on telemetry expiry");
        assert_eq!(
            paused.summary.esr_status,
            MobileBatteryEstimatorSubsystemStatusDto::Paused
        );
        assert_eq!(
            paused.summary.coulomb_status,
            MobileBatteryEstimatorSubsystemStatusDto::Paused
        );
        assert_eq!(
            paused.summary.ocv_status,
            MobileBatteryEstimatorSubsystemStatusDto::Paused
        );
    }

    #[test]
    fn freshness_treats_future_timestamp_as_stale_without_scheduling_sleep() {
        let future: TelemetrySnapshotDto = TelemetrySnapshot {
            voltage_observed_at_ms: Some(MonotonicTimestamp::new(5_000)),
            battery_current_observed_at_ms: Some(MonotonicTimestamp::new(5_000)),
            ..TelemetrySnapshot::default()
        }
        .into();

        assert_eq!(
            battery_estimator_freshness(Some(&future), 3_000),
            (true, None)
        );
        assert_eq!(
            battery_estimator_freshness(Some(&future), 5_000),
            (false, Some(7_001))
        );
        assert_eq!(
            battery_estimator_freshness(Some(&future), 7_001),
            (true, None)
        );
    }

    #[test]
    fn enum_and_preference_dto_round_trips() {
        for chemistry in [
            BatteryEstimatorChemistry::LiIon,
            BatteryEstimatorChemistry::LiPo,
            BatteryEstimatorChemistry::LiFePO4,
            BatteryEstimatorChemistry::LeadAcid,
            BatteryEstimatorChemistry::Unknown,
        ] {
            let dto = MobileBatteryEstimatorChemistryDto::from(chemistry);
            assert_eq!(BatteryEstimatorChemistry::from(dto), chemistry);
        }

        for mode in [
            BatteryEstimatorMode::Voltage,
            BatteryEstimatorMode::Esr,
            BatteryEstimatorMode::Coulomb,
        ] {
            let dto = MobileBatteryEstimatorModeDto::from(mode);
            assert_eq!(BatteryEstimatorMode::from(dto), mode);
            let persisted = PersistedBatteryEstimatorMode::from(dto);
            assert_eq!(MobileBatteryEstimatorModeDto::from(persisted), dto);
        }

        assert_eq!(
            MobileBatteryEstimatorTierDto::from(BatteryEstimatorTier::FullHybridWithOcvLearning),
            MobileBatteryEstimatorTierDto::FullHybridWithOcvLearning
        );
        let eligibility = evaluate_battery_estimator_eligibility(
            &base_context(),
            &BatteryEstimatorSettings::default(),
        );
        assert_eq!(
            MobileBatteryEstimatorEligibilityDto::from(eligibility).resolved_chemistry,
            MobileBatteryEstimatorChemistryDto::LiIon
        );
        assert_eq!(
            MobileBatteryEstimatedSocSourceDto::from(
                BatteryEstimatedSocSource::CoulombWithLearnedOcv
            ),
            MobileBatteryEstimatedSocSourceDto::CoulombWithLearnedOcv
        );
        assert_eq!(
            MobileBatterySocAnchorSourceDto::from(BatterySocAnchorSource::RestedOcv),
            MobileBatterySocAnchorSourceDto::RestedOcv
        );
        assert_eq!(
            MobileBatterySocUnavailableReasonDto::from(BatterySocUnavailableReason::StaleOrGap),
            MobileBatterySocUnavailableReasonDto::StaleOrGap
        );
        assert_eq!(
            MobileResistanceProvenanceDto::from(ResistanceProvenance::ConservativeBaselineFloor),
            MobileResistanceProvenanceDto::ConservativeBaselineFloor
        );
        assert_eq!(
            MobileBatteryEstimatorRestoreOutcomeDto::from(
                BatteryEstimatorRestoreOutcome::Applied {
                    esr_restored: true,
                    ocv_restored: false,
                    soc_restored: true,
                }
            ),
            MobileBatteryEstimatorRestoreOutcomeDto::Applied {
                esr_restored: true,
                ocv_restored: false,
                soc_restored: true,
            }
        );
        assert_eq!(
            MobileBatteryEstimatorRestoreOutcomeDto::from(
                BatteryEstimatorRestoreOutcome::PackFingerprintMismatch {
                    expected: 1,
                    found: 2,
                }
            ),
            MobileBatteryEstimatorRestoreOutcomeDto::PackFingerprintMismatch {
                expected: 1,
                found: 2,
            }
        );
        assert_eq!(
            MobileBatteryEstimatorRestoreOutcomeDto::from(
                BatteryEstimatorRestoreOutcome::IneligiblePack
            ),
            MobileBatteryEstimatorRestoreOutcomeDto::IneligiblePack
        );

        let prefs = MobileBatteryEstimatorPreferencesDto {
            enabled: true,
            mode: MobileBatteryEstimatorModeDto::Coulomb,
            chemistry_override: Some(MobileBatteryEstimatorChemistryDto::LiPo),
            esr_override_milliohms: Some(145),
            ocv_learning_enabled: false,
            updated_at_ms: 1_700_000_123_456,
        };
        let persisted = PersistedBatteryEstimatorPreferences::from(prefs);
        assert_eq!(MobileBatteryEstimatorPreferencesDto::from(persisted), prefs);

        let settings = BatteryEstimatorSettings::from(prefs);
        let mut expected_from_settings = prefs;
        expected_from_settings.updated_at_ms = 0;
        assert_eq!(
            MobileBatteryEstimatorPreferencesDto::from(settings),
            expected_from_settings
        );
    }

    #[test]
    fn subsystem_statuses_cover_eligibility_staleness_and_chemistries() {
        use MobileBatteryEstimatorSubsystemStatusDto as Status;

        let enabled_settings = BatteryEstimatorSettings {
            enabled: true,
            mode: BatteryEstimatorMode::Coulomb,
            ..BatteryEstimatorSettings::default()
        };

        let mut ineligible = base_context();
        ineligible.device_reports_signed_battery_current = false;
        assert_eq!(
            mobile_battery_estimator_subsystem_statuses(
                &projection_for(&ineligible, &enabled_settings),
                false,
                false,
            ),
            (
                Status::Unsupported,
                Status::Unsupported,
                Status::Unsupported
            )
        );

        let disabled = BatteryEstimatorSettings::default();
        assert_eq!(
            mobile_battery_estimator_subsystem_statuses(
                &projection_for(&base_context(), &disabled),
                false,
                false,
            ),
            (Status::Inactive, Status::Inactive, Status::Inactive)
        );

        let active_proj = projection_for(&base_context(), &enabled_settings);
        assert_eq!(
            mobile_battery_estimator_subsystem_statuses(&active_proj, true, false),
            (Status::Paused, Status::Paused, Status::Paused)
        );

        let mut missing_chemistry = base_context();
        missing_chemistry.chemistry = BatteryEstimatorChemistry::Unknown;
        assert_eq!(
            mobile_battery_estimator_subsystem_statuses(
                &projection_for(&missing_chemistry, &enabled_settings),
                false,
                false,
            ),
            (
                Status::CollectingData,
                Status::NeedsChemistry,
                Status::NeedsChemistry
            )
        );

        let mut missing_cells = base_context();
        missing_cells.series_cells = None;
        assert_eq!(
            mobile_battery_estimator_subsystem_statuses(
                &projection_for(&missing_cells, &enabled_settings),
                false,
                false,
            ),
            (
                Status::CollectingData,
                Status::NeedsCellCount,
                Status::NeedsCellCount
            )
        );

        let mut missing_capacity = base_context();
        missing_capacity.rated_capacity_milliamp_hours = None;
        assert_eq!(
            mobile_battery_estimator_subsystem_statuses(
                &projection_for(&missing_capacity, &enabled_settings),
                false,
                false,
            ),
            (
                Status::CollectingData,
                Status::NeedsCapacity,
                Status::NeedsCapacity
            )
        );
    }

    #[test]
    fn subsystem_statuses_pause_on_stale_or_pack_review() {
        use MobileBatteryEstimatorSubsystemStatusDto as Status;

        let enabled_settings = BatteryEstimatorSettings {
            enabled: true,
            mode: BatteryEstimatorMode::Coulomb,
            ..BatteryEstimatorSettings::default()
        };
        let active_proj = projection_for(&base_context(), &enabled_settings);
        assert_eq!(
            mobile_battery_estimator_subsystem_statuses(&active_proj, false, true),
            (Status::Paused, Status::Paused, Status::Paused)
        );
        assert_eq!(
            mobile_battery_estimator_subsystem_statuses(&active_proj, true, false),
            (Status::Paused, Status::Paused, Status::Paused)
        );

        let mut inactive_enabled = active_proj;
        inactive_enabled.active = false;
        assert_eq!(
            mobile_battery_estimator_subsystem_statuses(&inactive_enabled, false, true),
            (Status::Paused, Status::Paused, Status::Paused)
        );
        assert_eq!(
            mobile_battery_estimator_subsystem_statuses(&inactive_enabled, true, false),
            (Status::Paused, Status::Paused, Status::Paused)
        );

        let mut ineligible = base_context();
        ineligible.device_reports_signed_battery_current = false;
        assert_eq!(
            mobile_battery_estimator_subsystem_statuses(
                &projection_for(&ineligible, &enabled_settings),
                false,
                true,
            ),
            (
                Status::Unsupported,
                Status::Unsupported,
                Status::Unsupported
            )
        );

        let disabled = BatteryEstimatorSettings::default();
        assert_eq!(
            mobile_battery_estimator_subsystem_statuses(
                &projection_for(&base_context(), &disabled),
                false,
                true,
            ),
            (Status::Inactive, Status::Inactive, Status::Inactive)
        );
    }

    #[test]
    fn subsystem_statuses_cover_chemistries_and_active_states() {
        use MobileBatteryEstimatorSubsystemStatusDto as Status;

        let enabled_settings = BatteryEstimatorSettings {
            enabled: true,
            ..BatteryEstimatorSettings::default()
        };

        let mut lifepo4 = base_context();
        lifepo4.chemistry = BatteryEstimatorChemistry::LiFePO4;
        assert_eq!(
            mobile_battery_estimator_subsystem_statuses(
                &projection_for(&lifepo4, &enabled_settings),
                false,
                false,
            ),
            (
                Status::CollectingData,
                Status::CollectingData,
                Status::Inactive
            )
        );

        let mut lead_acid = base_context();
        lead_acid.chemistry = BatteryEstimatorChemistry::LeadAcid;
        assert_eq!(
            mobile_battery_estimator_subsystem_statuses(
                &projection_for(&lead_acid, &enabled_settings),
                false,
                false,
            ),
            (Status::CollectingData, Status::Inactive, Status::Inactive)
        );

        let mut lipo = base_context();
        lipo.chemistry = BatteryEstimatorChemistry::LiPo;
        let mut lipo_proj = projection_for(&lipo, &enabled_settings);
        assert_eq!(
            mobile_battery_estimator_subsystem_statuses(&lipo_proj, false, false),
            (
                Status::CollectingData,
                Status::CollectingData,
                Status::Learning
            )
        );

        lipo_proj.learned_esr_milliohms = Some(165);
        lipo_proj.esr_status_flags = BatteryEsrStatusFlags::EST_VALID;
        lipo_proj.coulomb_soc_percent = Some(72);
        lipo_proj.ocv_curve_active = true;
        assert_eq!(
            mobile_battery_estimator_subsystem_statuses(&lipo_proj, false, false),
            (Status::Active, Status::Active, Status::Active)
        );

        lipo_proj.coulomb_unavailable = Some(BatterySocUnavailableReason::StaleOrGap);
        assert_eq!(
            mobile_battery_estimator_subsystem_statuses(&lipo_proj, false, false),
            (Status::Active, Status::Paused, Status::Active)
        );

        let ocv_off = BatteryEstimatorSettings {
            ocv_learning_enabled: false,
            ..enabled_settings
        };
        assert_eq!(
            mobile_battery_estimator_subsystem_statuses(
                &projection_for(&lipo, &ocv_off),
                false,
                false,
            ),
            (
                Status::CollectingData,
                Status::CollectingData,
                Status::Inactive
            )
        );
    }

    #[test]
    fn ride_database_handle_preferences_and_state_clear_round_trip() {
        let _guard = crate::tests::RIDE_DATABASE_TEST_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let dir = TempDatabaseDir::new("db-prefs");
        let db = crate::open_ride_database(dir.db_path()).unwrap();
        let device = "ble:wheel-alpha";

        assert_eq!(
            db.battery_estimator_preferences(device.to_owned()).unwrap(),
            MobileBatteryEstimatorPreferencesDto::default()
        );

        let prefs = MobileBatteryEstimatorPreferencesDto {
            enabled: true,
            mode: MobileBatteryEstimatorModeDto::Coulomb,
            chemistry_override: Some(MobileBatteryEstimatorChemistryDto::LiPo),
            esr_override_milliohms: Some(210),
            ocv_learning_enabled: true,
            updated_at_ms: 1_700_000_000_000,
        };
        db.save_battery_estimator_preferences(device.to_owned(), prefs)
            .unwrap();
        assert_eq!(
            db.battery_estimator_preferences(device.to_owned()).unwrap(),
            prefs
        );

        let state = PersistedBatteryEstimatorState {
            pack_fingerprint: 77,
            updated_at_ms: 1_700_000_005_000,
            esr: Some(BatteryEsrSnapshot {
                r_ohm_milliohms: 185,
                r_std_milliohms: 12,
                r_sq_permille: 820,
                update_count: 14,
                fit_age_ms: 4_000,
                valid: true,
            }),
            ocv: None,
            soc: Some(BatterySocSnapshot {
                chemistry: BatteryEstimatorChemistry::LiPo,
                cells: 20,
                rated_ah_milliamp_hours: 15_000,
                soc_permille: 720,
                ah_remaining_microamp_hours: 10_260_000,
                anchor_source: BatterySocAnchorSource::RestedOcv,
                observation_duration_ms: 60_000,
                updated_at_ms: 1_700_000_005_000,
            }),
        };
        db.inner
            .save_battery_estimator_state(device, &state)
            .unwrap();
        assert!(db.clear_battery_estimator_state(device.to_owned()).unwrap());
        assert!(!db.clear_battery_estimator_state(device.to_owned()).unwrap());
        assert_eq!(
            db.inner.load_battery_estimator_state(device, 77).unwrap(),
            None
        );

        assert!(
            db.delete_battery_estimator_preferences(device.to_owned())
                .unwrap()
        );
        assert!(
            !db.delete_battery_estimator_preferences(device.to_owned())
                .unwrap()
        );
        assert_eq!(
            db.battery_estimator_preferences(device.to_owned()).unwrap(),
            MobileBatteryEstimatorPreferencesDto::default()
        );

        db.shutdown().unwrap();
    }

    #[test]
    fn estimator_restore_cannot_mutate_a_replacement_attempt() {
        let session = CutoutSessionStateHandle::new();
        let first = session.begin_connection_attempt("board".into(), 1);
        let replacement = session.begin_connection_attempt("board".into(), 2);
        let prior = session.device_battery_estimator_preferences();
        let changed = MobileBatteryEstimatorPreferencesDto {
            enabled: !prior.enabled,
            ..prior
        };
        assert_ne!(first.generation, replacement.generation);
        assert_eq!(
            session.apply_and_restore_battery_estimator(
                first.generation,
                "board",
                changed.into(),
                None
            ),
            Err(MobileRideDatabaseError::InvalidIdentifier)
        );
        assert_eq!(
            session.save_device_battery_estimator_preferences("other".into(), changed),
            Err(MobileRideDatabaseError::InvalidIdentifier)
        );
        assert_eq!(session.device_battery_estimator_preferences(), prior);
    }

    const SYNC_TEST_VESC_REPLY: &[u8] = &[
        2, 20, 157, 7, 1, 2, 97, 98, 99, 49, 50, 51, 0, 117, 115, 101, 114, 104, 97, 115, 104, 0,
        38, 208, 3,
    ];

    fn connect_verified_vesc_for_sync_test(
        handle: &CutoutSessionStateHandle,
        device: &str,
        at_ms: u64,
    ) -> cutout_core::ConnectionAttemptToken {
        use cutout_core::{Distance, MonotonicTimestamp, SeriesCount};
        use cutout_protocols::{
            DeviceDetectionEvent, GearRatioDenominator, MotorPolePairs, VescBatteryType,
            VescBoardProfile,
        };
        let mut inner = handle.lock_inner();
        inner.begin_attempt(device.to_owned(), MonotonicTimestamp::new(at_ms));
        let token = inner.snapshot().connection.token.unwrap();
        inner.connected(&token);
        let profile = VescBoardProfile::new(
            MotorPolePairs::new(1),
            GearRatioDenominator::new(1),
            Distance::from_millimetres(60),
        )
        .with_vesc_battery_type(VescBatteryType::LiIon, SeriesCount::new(20))
        .with_reported_battery_current();
        assert!(inner.configure_vesc_board_profile(&token, profile));
        let _ = inner.observe_for_attempt(
            &token,
            DeviceDetectionEvent::Notification {
                bytes: SYNC_TEST_VESC_REPLY,
            },
        );
        inner.resolve(&token, false, MonotonicTimestamp::new(at_ms + 1));
        let _ = inner.ingest(
            &token,
            &cutout_core::SessionInputDto::LinkUp {
                monotonic_ms: cutout_core::MonotonicMillisDto {
                    milliseconds: at_ms + 1,
                },
                max_write_len: None,
            },
        );
        token
    }

    fn apply_saved_pack_for_sync_test(
        handle: &CutoutSessionStateHandle,
        token: &cutout_core::ConnectionAttemptToken,
        device: &str,
        revision: u64,
        mah: u32,
    ) {
        use cutout_core::{BatteryPackDraft, BatteryPackSelection, SeriesCount};
        use libcutout_persistence::GarageBatteryPackSnapshot;
        let draft = BatteryPackDraft::new(
            BatteryPackSelection::AmpHoursAtNominalVoltage {
                milli_amp_hours: mah,
                nominal_voltage_millivolts: 74_000,
            },
            Some(SeriesCount::new(20)),
            None,
        )
        .unwrap();
        let mut inner = handle.lock_inner();
        assert!(
            inner
                .apply_battery_setup(
                    token,
                    GarageBatteryPackSnapshot {
                        platform_identifier: device.to_owned(),
                        revision,
                        draft: Some(draft),
                    },
                )
                .is_some()
        );
    }

    #[test]
    fn session_handle_sync_and_persist_round_trip() {
        let _guard = crate::tests::RIDE_DATABASE_TEST_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let dir = TempDatabaseDir::new("session-sync");
        let db = crate::open_ride_database(dir.db_path()).unwrap();
        let session = CutoutSessionStateHandle::with_database(Arc::clone(&db));
        let device = "ble:wheel-beta";
        let now_ms = current_wall_time_ms();

        // An unverified / unsynced session must never overwrite an existing learned row.
        let unverified_fp = session.lock_inner().battery_estimator_pack_fingerprint();
        let unverified_seed = PersistedBatteryEstimatorState {
            pack_fingerprint: unverified_fp,
            updated_at_ms: now_ms.saturating_sub(10_000),
            esr: Some(BatteryEsrSnapshot {
                r_ohm_milliohms: 150,
                r_std_milliohms: 10,
                r_sq_permille: 750,
                update_count: 8,
                fit_age_ms: 1_500,
                valid: true,
            }),
            ocv: None,
            soc: None,
        };
        db.inner
            .save_battery_estimator_state(device, &unverified_seed)
            .unwrap();
        let prefs = MobileBatteryEstimatorPreferencesDto {
            enabled: true,
            mode: MobileBatteryEstimatorModeDto::Coulomb,
            chemistry_override: Some(MobileBatteryEstimatorChemistryDto::LiIon),
            esr_override_milliohms: Some(150),
            ocv_learning_enabled: true,
            updated_at_ms: now_ms.saturating_sub(5_000),
        };
        db.save_battery_estimator_preferences(device.to_owned(), prefs)
            .unwrap();
        session
            .sync_device_battery_estimator_from_database(device.to_owned())
            .unwrap();
        session
            .persist_device_battery_estimator_state(device.to_owned(), now_ms)
            .unwrap();
        assert_eq!(
            db.inner
                .load_battery_estimator_state(device, unverified_fp)
                .unwrap(),
            Some(unverified_seed)
        );

        // Verified session restores pack-matched state once, resists preference-save rollback,
        // re-syncs when battery setup changes the pack fingerprint, and persists on disable.
        assert_verified_session_sync_and_disable_flush(&db, &session, device, prefs, now_ms);
    }

    fn assert_verified_session_sync_and_disable_flush(
        db: &Arc<RideDatabaseHandle>,
        session: &CutoutSessionStateHandle,
        device: &str,
        prefs: MobileBatteryEstimatorPreferencesDto,
        now_ms: u64,
    ) {
        let token = connect_verified_vesc_for_sync_test(session, device, 1);
        apply_saved_pack_for_sync_test(session, &token, device, 1, 10_000);
        let fp_rev1 = session
            .lock_inner()
            .battery_estimator_pack_fingerprint_for(&BatteryEstimatorSettings::from(prefs));
        let seeded_rev1 = PersistedBatteryEstimatorState {
            pack_fingerprint: fp_rev1,
            updated_at_ms: now_ms.saturating_sub(2_000),
            esr: Some(BatteryEsrSnapshot {
                r_ohm_milliohms: 160,
                r_std_milliohms: 10,
                r_sq_permille: 780,
                update_count: 9,
                fit_age_ms: 1_500,
                valid: true,
            }),
            ocv: None,
            soc: Some(BatterySocSnapshot {
                chemistry: BatteryEstimatorChemistry::LiIon,
                cells: 20,
                rated_ah_milliamp_hours: 10_000,
                soc_permille: 420,
                ah_remaining_microamp_hours: 3_990_000,
                anchor_source: BatterySocAnchorSource::RestedOcv,
                observation_duration_ms: 30_000,
                updated_at_ms: now_ms.saturating_sub(2_000),
            }),
        };
        db.inner
            .save_battery_estimator_state(device, &seeded_rev1)
            .unwrap();

        session
            .sync_device_battery_estimator_from_database(device.to_owned())
            .unwrap();
        let synced = session.device_battery_estimator_projection_at(0).0.summary;
        assert!(synced.enabled);
        assert_eq!(synced.active_mode, MobileBatteryEstimatorModeDto::Coulomb);
        let applied = session.device_battery_estimator_preferences();
        assert!(applied.enabled);
        assert_eq!(applied.mode, MobileBatteryEstimatorModeDto::Coulomb);
        assert_eq!(
            applied.chemistry_override,
            Some(MobileBatteryEstimatorChemistryDto::LiIon)
        );
        assert_eq!(applied.esr_override_milliohms, Some(150));
        assert!(applied.ocv_learning_enabled);
        assert_eq!(applied.updated_at_ms, 0);

        // Advance live Coulomb anchor to 100%, then change mode; live 100% must NOT roll back
        // to the stored 42% row.
        assert!(session.anchor_device_battery_estimator_full_charge());
        let mode_change = MobileBatteryEstimatorPreferencesDto {
            mode: MobileBatteryEstimatorModeDto::Esr,
            updated_at_ms: now_ms + 1_000,
            ..prefs
        };
        session
            .save_device_battery_estimator_preferences(device.to_owned(), mode_change)
            .unwrap();
        let live_after_pref_save = session.lock_inner().export_battery_estimator_state(now_ms);
        assert_eq!(live_after_pref_save.soc.unwrap().soc_permille, 1_000);

        // Turning the estimator off mid-ride must flush the live 100% state before disabling.
        let disable_prefs = MobileBatteryEstimatorPreferencesDto {
            enabled: false,
            updated_at_ms: now_ms + 2_000,
            ..mode_change
        };
        session
            .save_device_battery_estimator_preferences(device.to_owned(), disable_prefs)
            .unwrap();
        let flushed = db
            .inner
            .load_battery_estimator_state(device, fp_rev1)
            .unwrap()
            .unwrap();
        assert_eq!(flushed.soc.unwrap().soc_permille, 1_000);
        // Persisting again while disabled must not overwrite the flushed row.
        session
            .persist_device_battery_estimator_state(device.to_owned(), now_ms + 10_000)
            .unwrap();
        assert_eq!(
            db.inner
                .load_battery_estimator_state(device, fp_rev1)
                .unwrap()
                .unwrap()
                .updated_at_ms,
            now_ms + 2_000
        );

        // Applying a revised battery setup changes pack_fingerprint so re-sync can restore the
        // new pack's stored state.
        assert_pack_revision_resync(db, session, &token, device, mode_change, fp_rev1, now_ms);
    }

    fn assert_pack_revision_resync(
        db: &Arc<RideDatabaseHandle>,
        session: &CutoutSessionStateHandle,
        token: &cutout_core::ConnectionAttemptToken,
        device: &str,
        mode_change: MobileBatteryEstimatorPreferencesDto,
        fp_rev1: u64,
        now_ms: u64,
    ) {
        let reenable = MobileBatteryEstimatorPreferencesDto {
            enabled: true,
            updated_at_ms: now_ms + 3_000,
            ..mode_change
        };
        db.save_battery_estimator_preferences(device.to_owned(), reenable)
            .unwrap();
        apply_saved_pack_for_sync_test(session, token, device, 2, 12_000);
        let fp_rev2 = session
            .lock_inner()
            .battery_estimator_pack_fingerprint_for(&BatteryEstimatorSettings::from(reenable));
        assert_ne!(fp_rev2, fp_rev1);
        let seeded_rev2 = PersistedBatteryEstimatorState {
            pack_fingerprint: fp_rev2,
            updated_at_ms: now_ms.saturating_sub(1_000),
            esr: Some(BatteryEsrSnapshot {
                r_ohm_milliohms: 125,
                r_std_milliohms: 8,
                r_sq_permille: 850,
                update_count: 12,
                fit_age_ms: 500,
                valid: true,
            }),
            ocv: None,
            soc: None,
        };
        db.inner
            .save_battery_estimator_state(device, &seeded_rev2)
            .unwrap();
        session
            .sync_device_battery_estimator_from_database(device.to_owned())
            .unwrap();
        let restored_rev2 = session.lock_inner().export_battery_estimator_state(now_ms);
        assert_eq!(restored_rev2.esr.unwrap().r_ohm_milliohms, 125);

        session.reset_device_battery_estimator();

        let detached = CutoutSessionStateHandle::new();
        assert_eq!(
            detached.sync_device_battery_estimator_from_database(device.to_owned()),
            Err(MobileRideDatabaseError::StorageFailure)
        );
        assert_eq!(
            detached.persist_device_battery_estimator_state(device.to_owned(), now_ms + 20_000),
            Err(MobileRideDatabaseError::StorageFailure)
        );

        db.shutdown().unwrap();
    }

    #[test]
    fn save_device_battery_estimator_preferences_is_atomic_and_handles_detached_sessions() {
        let _guard = crate::tests::RIDE_DATABASE_TEST_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let dir = TempDatabaseDir::new("session-save-atomic");
        let db = crate::open_ride_database(dir.db_path()).unwrap();
        let session = CutoutSessionStateHandle::with_database(Arc::clone(&db));
        let device = "ble:wheel-gamma";

        let initial = MobileBatteryEstimatorPreferencesDto {
            enabled: false,
            mode: MobileBatteryEstimatorModeDto::Esr,
            chemistry_override: Some(MobileBatteryEstimatorChemistryDto::LiIon),
            esr_override_milliohms: Some(120),
            ocv_learning_enabled: true,
            updated_at_ms: 1_700_000_001_000,
        };
        session
            .save_device_battery_estimator_preferences(device.to_owned(), initial)
            .unwrap();
        let saved = session.device_battery_estimator_projection_at(0).0.summary;
        assert!(!saved.enabled);
        assert!(!saved.needs_pack_review);
        assert_eq!(saved.active_mode, MobileBatteryEstimatorModeDto::Esr);
        assert_eq!(
            db.battery_estimator_preferences(device.to_owned()).unwrap(),
            initial
        );

        let rejected = MobileBatteryEstimatorPreferencesDto {
            enabled: true,
            mode: MobileBatteryEstimatorModeDto::Coulomb,
            chemistry_override: Some(MobileBatteryEstimatorChemistryDto::LiPo),
            esr_override_milliohms: Some(250),
            ocv_learning_enabled: false,
            updated_at_ms: 1_700_000_002_000,
        };
        assert!(
            session
                .save_device_battery_estimator_preferences("   ".to_owned(), rejected)
                .is_err()
        );
        let live_after_reject = session.device_battery_estimator_preferences();
        assert!(!live_after_reject.enabled);
        assert_eq!(live_after_reject.mode, MobileBatteryEstimatorModeDto::Esr);
        assert_eq!(
            live_after_reject.chemistry_override,
            Some(MobileBatteryEstimatorChemistryDto::LiIon)
        );
        assert_eq!(live_after_reject.esr_override_milliohms, Some(120));
        assert!(live_after_reject.ocv_learning_enabled);
        assert_eq!(
            db.battery_estimator_preferences(device.to_owned()).unwrap(),
            initial
        );

        let detached = CutoutSessionStateHandle::new();
        detached
            .save_device_battery_estimator_preferences(device.to_owned(), rejected)
            .unwrap();
        let applied_detached = detached.device_battery_estimator_projection_at(0).0.summary;
        assert!(applied_detached.enabled);
        assert!(!applied_detached.needs_pack_review);
        assert_eq!(
            applied_detached.active_mode,
            MobileBatteryEstimatorModeDto::Coulomb
        );
        let live_detached = detached.device_battery_estimator_preferences();
        assert!(live_detached.enabled);
        assert_eq!(live_detached.mode, MobileBatteryEstimatorModeDto::Coulomb);
        assert_eq!(
            live_detached.chemistry_override,
            Some(MobileBatteryEstimatorChemistryDto::LiPo)
        );
        assert_eq!(live_detached.esr_override_milliohms, Some(250));
        assert!(!live_detached.ocv_learning_enabled);

        db.shutdown().unwrap();
    }
}
