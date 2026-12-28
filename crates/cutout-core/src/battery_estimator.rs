//! Unified protocol-agnostic `ESR` + Coulomb + `OCV` battery estimator engine.
//!
//! Orchestrates [`BatteryEsrEstimator`], [`BatteryOcvLearner`], [`BatteryOcvCollector`],
//! [`BatterySocEstimator`], [`LearnedResistanceTracker`], and [`ConservativeResistancePolicy`]
//! behind tiered capability gating, explicit opt-in settings, pack-fingerprint invalidation, and
//! conservative safety resistance selection.
//!
//! Modeled after the closed-loop orchestration in `VESC` `motor/mc_batt.c` while supporting both
//! 100 Hz local traces and jittered 2–20 Hz `BLE` telemetry without fabricating missing signals.

use crate::battery_esr::{
    BATTERY_ESR_MIN_R2, BatteryEsrError, BatteryEsrEstimator, BatteryEsrFilterProfile,
    BatteryEsrReading, BatteryEsrSnapshot, BatteryEsrStatusFlags, ConservativeResistancePolicy,
    LearnedResistanceTracker, ResistanceProvenance, battery_current_to_amps,
};
use crate::battery_ocv::{
    BatteryEstimatorChemistry, BatteryOcvCollectSample, BatteryOcvCollector, BatteryOcvCurve,
    BatteryOcvLearner, BatteryOcvSnapshot,
};
use crate::battery_soc::{
    BATTERY_SOC_REST_VFILT_TAU_S, BatterySocAnchorSource, BatterySocEstimator,
    BatterySocProjection, BatterySocSample, BatterySocSnapshot, BatterySocUnavailableReason,
    lp_alpha,
};
use crate::{
    BatteryCurrent, BatteryLevel, EffectiveResistance, MonotonicTimestamp, Temperature,
    VerificationStatus,
};

/// Maximum `ESR` fit age in milliseconds accepted for steady-load `OCV` learning (`300 s`).
pub const BATTERY_ESTIMATOR_OCV_MAX_ESR_FIT_AGE_MS: u64 = 300_000;

/// Minimum `ESR` uncentered `R^2` required for steady-load `OCV` learning (`0.40`).
pub const BATTERY_ESTIMATOR_OCV_MIN_ESR_R_SQ: f64 = BATTERY_ESR_MIN_R2;

/// Default display voltage low-pass smoothing coefficient applied after `ESR` compensation.
pub const BATTERY_ESTIMATOR_DISPLAY_ALPHA: f64 = 0.10;

/// Time constant in seconds for rate-independent display voltage smoothing after `ESR`
/// compensation (~`0.095` per step at 10 Hz).
pub const BATTERY_ESTIMATOR_DISPLAY_TAU_S: f64 = 1.0;

/// Output selection mode controlling which `SoC` signal is surfaced as the primary estimate.
///
/// Mirrors `VESC` `mc_batt_soc_mode_t` (`VOLTAGE`, `ESR`, `COULOMB`).
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum BatteryEstimatorMode {
    /// Raw filtered terminal voltage mapped through the active `OCV` curve.
    Voltage,
    /// `ESR`-compensated display voltage mapped through the active `OCV` curve.
    #[default]
    Esr,
    /// Hybrid Coulomb integrator with rest/charger `OCV` fusion and graceful `ESR` fallback.
    Coulomb,
}

impl BatteryEstimatorMode {
    /// Returns the stable serialized identifier for this mode.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Voltage => "voltage",
            Self::Esr => "esr",
            Self::Coulomb => "coulomb",
        }
    }

    /// Parses a mode identifier previously emitted by [`Self::as_str`].
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        let normalized = value.trim().to_ascii_lowercase();
        match normalized.as_str() {
            "voltage" => Some(Self::Voltage),
            "esr" => Some(Self::Esr),
            "coulomb" => Some(Self::Coulomb),
            _ => None,
        }
    }
}

/// Per-device opt-in configuration for [`BatteryEstimatorEngine`].
///
/// Defaults to `enabled = false` so the estimator remains strictly inactive until opted in.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BatteryEstimatorSettings {
    /// Master opt-in switch; when `false` the engine is a strict no-op.
    pub enabled: bool,
    /// Selected output mode for the primary `SoC` projection.
    pub mode: BatteryEstimatorMode,
    /// Optional rider chemistry override (for example `LiPo` when a protocol cannot tell `LiPo`
    /// from cylindrical `Li-ion`).
    pub chemistry_override: Option<BatteryEstimatorChemistry>,
    /// Optional manual pack `ESR` override in milliohms; validated to be strictly `> 0`.
    pub esr_override_milliohms: Option<u32>,
    /// Enables online 20-bin `OCV` curve learning when the pack supports it.
    pub ocv_learning_enabled: bool,
}

impl Default for BatteryEstimatorSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            mode: BatteryEstimatorMode::Esr,
            chemistry_override: None,
            esr_override_milliohms: None,
            ocv_learning_enabled: true,
        }
    }
}

impl BatteryEstimatorSettings {
    /// Resolves effective pack chemistry by applying [`Self::chemistry_override`] when present.
    ///
    /// Never substitutes `LiIon` for [`BatteryEstimatorChemistry::Unknown`].
    #[must_use]
    pub const fn resolved_chemistry(
        &self,
        context_chemistry: BatteryEstimatorChemistry,
    ) -> BatteryEstimatorChemistry {
        match self.chemistry_override {
            Some(override_chem) => override_chem,
            None => context_chemistry,
        }
    }

    /// Returns the validated manual `ESR` override in ohms (`Some` only when `> 0 mΩ`).
    #[must_use]
    pub fn validated_esr_override_ohm(&self) -> Option<f64> {
        self.esr_override_milliohms
            .filter(|&mohm| mohm > 0)
            .map(|mohm| f64::from(mohm) * 1e-3)
    }
}

/// Verified protocol and pack metadata describing what estimator tiers are physically supported.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BatteryEstimatorPackContext {
    /// Stable hash or revision of installed pack identity, series count, chemistry, and rated
    /// capacity. Any change invalidates accumulated Coulomb charge and learned `OCV` curves.
    pub pack_fingerprint: u64,
    /// `true` when the connected protocol reports verified pack voltage.
    pub device_reports_voltage: bool,
    /// `true` only when the protocol/profile has verified signed pack current polarity.
    ///
    /// Unknown polarity, unsigned current, or phase-only current must set this to `false`.
    pub device_reports_signed_battery_current: bool,
    /// Chemistry resolved from device config or catalog without guessing `Li-ion`.
    pub chemistry: BatteryEstimatorChemistry,
    /// Series cell count when known and verified.
    pub series_cells: Option<u8>,
    /// Parallel cell count when known and verified.
    pub parallel_cells: Option<u8>,
    /// Rated pack capacity in `mAh`, populated only when certain from device config, resolved
    /// stock catalog variant, or rider-confirmed capacity.
    pub rated_capacity_milliamp_hours: Option<u32>,
    /// Optional baseline pack resistance in `mΩ` used as a conservative safety floor.
    pub baseline_pack_resistance_milliohms: Option<u32>,
    /// Timing and band-pass filter profile for [`BatteryEsrEstimator`].
    pub filter_profile: BatteryEsrFilterProfile,
}

impl Default for BatteryEstimatorPackContext {
    fn default() -> Self {
        Self {
            pack_fingerprint: 0,
            device_reports_voltage: false,
            device_reports_signed_battery_current: false,
            chemistry: BatteryEstimatorChemistry::Unknown,
            series_cells: None,
            parallel_cells: None,
            rated_capacity_milliamp_hours: None,
            baseline_pack_resistance_milliohms: None,
            filter_profile: BatteryEsrFilterProfile::BleTelemetry,
        }
    }
}

impl BatteryEstimatorPackContext {
    fn resolved_series_cells(&self) -> Option<u8> {
        self.series_cells.filter(|&cells| cells > 0)
    }

    fn rated_capacity_ah(&self) -> Option<f64> {
        self.rated_capacity_milliamp_hours
            .filter(|&mah| mah > 0)
            .map(|mah| f64::from(mah) * 1e-3)
    }

    fn baseline_resistance(&self) -> Option<EffectiveResistance> {
        self.baseline_pack_resistance_milliohms
            .filter(|&mohm| mohm > 0)
            .map(EffectiveResistance::from_milliohms)
    }
}

/// Highest estimator capability tier supported for a given pack and telemetry contract.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum BatteryEstimatorTier {
    /// Missing verified pack voltage or verified signed pack current; settings toggle is hidden.
    #[default]
    Ineligible,
    /// Verified voltage and signed current only; runs `ESR` without fabricating `SoC`.
    EsrOnly,
    /// Verified `V + I` plus known series cells and chemistry; runs `ESR` and voltage `SoC`,
    /// keeping Coulomb `SoC` unavailable. `LeadAcid` stops at this tier because its policy is
    /// [`crate::BatterySocPolicy::VoltageOnly`].
    EsrAndVoltageSoc,
    /// `ESR` plus hybrid Coulomb `SoC`/`Wh` without online `OCV` curve learning.
    FullHybrid,
    /// Full hybrid `ESR` + Coulomb `SoC`/`Wh` + online 20-bin `OCV` curve learning.
    FullHybridWithOcvLearning,
}

impl BatteryEstimatorTier {
    /// Returns the stable serialized identifier for this tier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ineligible => "ineligible",
            Self::EsrOnly => "esr_only",
            Self::EsrAndVoltageSoc => "esr_and_voltage_soc",
            Self::FullHybrid => "full_hybrid",
            Self::FullHybridWithOcvLearning => "full_hybrid_with_ocv_learning",
        }
    }

    /// Returns `true` when the estimator toggle may be shown in device settings.
    #[must_use]
    pub const fn show_in_settings(self) -> bool {
        match self {
            Self::Ineligible => false,
            Self::EsrOnly
            | Self::EsrAndVoltageSoc
            | Self::FullHybrid
            | Self::FullHybridWithOcvLearning => true,
        }
    }

    /// Returns `true` when this tier can compute voltage-based `SoC`.
    #[must_use]
    pub const fn supports_voltage_soc(self) -> bool {
        match self {
            Self::Ineligible | Self::EsrOnly => false,
            Self::EsrAndVoltageSoc | Self::FullHybrid | Self::FullHybridWithOcvLearning => true,
        }
    }

    /// Returns `true` when this tier runs hybrid Coulomb `SoC`/`Wh` integration.
    #[must_use]
    pub const fn supports_coulomb(self) -> bool {
        match self {
            Self::Ineligible | Self::EsrOnly | Self::EsrAndVoltageSoc => false,
            Self::FullHybrid | Self::FullHybridWithOcvLearning => true,
        }
    }

    /// Returns `true` when this tier actively runs online 20-bin `OCV` curve learning.
    #[must_use]
    pub const fn supports_ocv_learning(self) -> bool {
        match self {
            Self::FullHybridWithOcvLearning => true,
            Self::Ineligible | Self::EsrOnly | Self::EsrAndVoltageSoc | Self::FullHybrid => false,
        }
    }
}

/// Flags identifying which pack metadata inputs are still missing for a higher tier.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub struct BatteryEstimatorMissingInputs {
    /// Series cell count is absent or zero.
    pub series_cells: bool,
    /// Pack chemistry is [`BatteryEstimatorChemistry::Unknown`].
    pub chemistry: bool,
    /// Certain rated pack capacity (`mAh`) is absent or zero.
    pub rated_capacity: bool,
}

impl BatteryEstimatorMissingInputs {
    /// Convenience constant representing no missing inputs.
    pub const NONE: Self = Self {
        series_cells: false,
        chemistry: false,
        rated_capacity: false,
    };

    /// Returns `true` when no inputs are missing.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        !self.series_cells && !self.chemistry && !self.rated_capacity
    }
}

/// Rust-owned capability and settings-visibility projection for [`BatteryEstimatorEngine`].
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct BatteryEstimatorEligibility {
    /// `true` iff both verified voltage and verified signed battery current are available.
    pub show_in_settings: bool,
    /// Highest active estimator tier unlocked by the current pack context and settings.
    pub max_supported_tier: BatteryEstimatorTier,
    /// Effective pack chemistry after applying any rider override to the derived context chemistry.
    pub resolved_chemistry: BatteryEstimatorChemistry,
    /// Inputs missing before voltage-based `SoC` can run.
    pub missing_for_voltage_soc: BatteryEstimatorMissingInputs,
    /// Inputs missing before Coulomb `SoC`/`Wh` integration can run.
    pub missing_for_coulomb: BatteryEstimatorMissingInputs,
    /// Whether the pack chemistry, verified telemetry, and capacity support online `OCV` learning
    /// (independent of whether the user temporarily disabled `ocv_learning_enabled`).
    pub supports_ocv_learning: bool,
}

/// Evaluates estimator tier eligibility and settings visibility for a pack and user settings.
#[must_use]
pub fn evaluate_battery_estimator_eligibility(
    context: &BatteryEstimatorPackContext,
    settings: &BatteryEstimatorSettings,
) -> BatteryEstimatorEligibility {
    let show_in_settings =
        context.device_reports_voltage && context.device_reports_signed_battery_current;
    let chemistry = settings.resolved_chemistry(context.chemistry);
    let missing_series = context.resolved_series_cells().is_none();
    let missing_chemistry = chemistry == BatteryEstimatorChemistry::Unknown;
    let missing_capacity = context.rated_capacity_ah().is_none();

    let missing_for_voltage_soc = BatteryEstimatorMissingInputs {
        series_cells: missing_series,
        chemistry: missing_chemistry,
        rated_capacity: false,
    };
    let missing_for_coulomb = BatteryEstimatorMissingInputs {
        series_cells: missing_series,
        chemistry: missing_chemistry,
        rated_capacity: missing_capacity,
    };

    let pack_can_learn_ocv = show_in_settings
        && !missing_series
        && !missing_capacity
        && chemistry.supports_ocv_learning();

    let max_supported_tier = if !show_in_settings {
        BatteryEstimatorTier::Ineligible
    } else if missing_series || missing_chemistry {
        BatteryEstimatorTier::EsrOnly
    } else if missing_capacity || !chemistry.policy().uses_coulomb_integration() {
        BatteryEstimatorTier::EsrAndVoltageSoc
    } else if pack_can_learn_ocv && settings.ocv_learning_enabled {
        BatteryEstimatorTier::FullHybridWithOcvLearning
    } else {
        BatteryEstimatorTier::FullHybrid
    };

    BatteryEstimatorEligibility {
        show_in_settings,
        max_supported_tier,
        resolved_chemistry: chemistry,
        missing_for_voltage_soc,
        missing_for_coulomb,
        supports_ocv_learning: pack_can_learn_ocv,
    }
}

/// Provenance identifying how [`BatteryEstimatorProjection::selected_soc_percent`] was produced.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum BatteryEstimatedSocSource {
    /// Estimator is disabled or ineligible; no estimate was produced.
    #[default]
    Inactive,
    /// Filtered terminal or uncompensated voltage evaluated on the active `OCV` curve.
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

impl BatteryEstimatedSocSource {
    /// Returns the stable serialized identifier for this provenance source.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Inactive => "inactive",
            Self::VoltageCurve => "voltage_curve",
            Self::EsrCompensatedVoltage => "esr_compensated_voltage",
            Self::CoulombWithStaticOcv => "coulomb_with_static_ocv",
            Self::CoulombWithLearnedOcv => "coulomb_with_learned_ocv",
            Self::Unavailable => "unavailable",
        }
    }
}

/// One verified telemetry sample fed into [`BatteryEstimatorEngine::step`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BatteryEstimatorSample {
    /// Host monotonic timestamp in milliseconds.
    pub monotonic_ms: u64,
    /// Observed pack terminal voltage in `mV`.
    pub pack_voltage_mv: Option<u32>,
    /// Verified physical battery current (`Out` = discharge, `In` = charge/regen).
    pub pack_current: Option<BatteryCurrent>,
    /// Optional device-reported `SoC` retained separately from estimator outputs.
    pub reported_soc: Option<BatteryLevel>,
    /// Optional pack temperature used for resistance bucketing.
    pub temperature: Option<Temperature>,
    /// Whether a controller fault is active during this sample.
    pub fault_active: bool,
    /// Optional exact hardware-integrated net discharged amp-hours for this step (positive =
    /// discharge, negative = charge/regen). When `None`, signed battery current is integrated.
    pub hardware_delta_ah: Option<f64>,
}

/// Unified, honest output projection distinguishing raw, `ESR`, voltage-`SoC`, and Coulomb signals.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BatteryEstimatorProjection {
    /// Whether the user has opted into the estimator.
    pub enabled: bool,
    /// Whether the estimator is actively running (`enabled && eligibility.show_in_settings`).
    pub active: bool,
    /// Current capability and settings-visibility evaluation.
    pub eligibility: BatteryEstimatorEligibility,
    /// Currently configured output selection mode.
    pub active_mode: BatteryEstimatorMode,
    /// Observed terminal pack voltage in `mV`.
    pub observed_voltage_mv: Option<u32>,
    /// `IR`-compensated pack voltage in `mV` when `ESR` compensation was applied.
    pub compensated_voltage_mv: Option<u32>,
    /// Learned pack `ESR` in `mΩ` when a valid fit is held.
    pub learned_esr_milliohms: Option<u32>,
    /// Uncentered goodness-of-fit `R^2` in permille (`0..=1000`) when a valid fit is held.
    pub esr_r_squared_permille: Option<u16>,
    /// Elapsed time since the last accepted `ESR` fit in `ms` when a valid fit is held.
    pub esr_fit_age_ms: Option<u64>,
    /// Status bitmask emitted by [`BatteryEsrEstimator`].
    pub esr_status_flags: BatteryEsrStatusFlags,
    /// Device-reported `SoC` percent retained distinctly from estimated values.
    pub reported_soc_percent: Option<u8>,
    /// `ESR`-compensated voltage `SoC` percent when the tier supports voltage `SoC`.
    pub esr_voltage_soc_percent: Option<u8>,
    /// Hybrid Coulomb `SoC` percent when the tier supports Coulomb integration and is anchored.
    pub coulomb_soc_percent: Option<u8>,
    /// Hybrid Coulomb remaining charge in `mAh`.
    pub coulomb_ah_remaining_milliamp_hours: Option<u32>,
    /// Hybrid Coulomb remaining energy in `mWh`.
    pub coulomb_wh_remaining_milliwatt_hours: Option<u64>,
    /// Provenance of the active Coulomb anchor.
    pub coulomb_anchor: BatterySocAnchorSource,
    /// Reason why Coulomb `SoC` is unavailable or held stale, when applicable.
    pub coulomb_unavailable: Option<BatterySocUnavailableReason>,
    /// Online `OCV` curve bin confidence coverage in permille (`0..=1000`).
    pub ocv_coverage_permille: u16,
    /// Whether the learned `OCV` curve is sufficiently covered and actively used.
    pub ocv_curve_active: bool,
    /// Number of accepted Kalman updates in the `OCV` curve learner.
    pub ocv_update_count: u16,
    /// Primary `SoC` percent chosen according to [`Self::active_mode`] with graceful fallback.
    pub selected_soc_percent: Option<u8>,
    /// Provenance describing how [`Self::selected_soc_percent`] was produced.
    pub selected_soc_source: BatteryEstimatedSocSource,
    /// Conservative pack resistance in `mΩ` used for safety/sag warning projections.
    pub safety_effective_resistance_milliohms: Option<u32>,
    /// Selection provenance for [`Self::safety_effective_resistance_milliohms`].
    pub safety_resistance_provenance: ResistanceProvenance,
}

impl BatteryEstimatorProjection {
    fn inactive(
        settings: &BatteryEstimatorSettings,
        eligibility: BatteryEstimatorEligibility,
        observed_voltage_mv: Option<u32>,
        reported_soc_percent: Option<u8>,
    ) -> Self {
        Self {
            enabled: settings.enabled,
            active: false,
            eligibility,
            active_mode: settings.mode,
            observed_voltage_mv,
            compensated_voltage_mv: None,
            learned_esr_milliohms: None,
            esr_r_squared_permille: None,
            esr_fit_age_ms: None,
            esr_status_flags: BatteryEsrStatusFlags::NONE,
            reported_soc_percent,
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
}

/// Plain persistence envelope bundling all estimator sub-snapshots under one pack fingerprint.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BatteryEstimatorPersistedState {
    /// Pack fingerprint these snapshots belong to; mismatches are rejected on restore.
    pub pack_fingerprint: u64,
    /// Host wall-clock timestamp when this envelope was saved in milliseconds (`0` if unknown).
    pub updated_at_ms: u64,
    /// Optional persisted `ESR` fit snapshot.
    pub esr: Option<BatteryEsrSnapshot>,
    /// Optional persisted 20-bin `OCV` learner snapshot.
    pub ocv: Option<BatteryOcvSnapshot>,
    /// Optional persisted hybrid Coulomb `SoC` anchor snapshot.
    pub soc: Option<BatterySocSnapshot>,
}

/// Outcome returned by [`BatteryEstimatorEngine::restore_persisted_state`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BatteryEstimatorRestoreOutcome {
    /// Pack fingerprint matched and eligible sub-snapshots were checked and applied.
    Applied {
        /// `true` when the `ESR` snapshot passed validation and was restored.
        esr_restored: bool,
        /// `true` when the `OCV` learner snapshot passed validation and was restored.
        ocv_restored: bool,
        /// `true` when the Coulomb `SoC` snapshot passed validation and was restored.
        soc_restored: bool,
    },
    /// Rejected because the persisted state belongs to a different pack fingerprint.
    PackFingerprintMismatch {
        /// Active pack fingerprint owned by the engine.
        expected: u64,
        /// Pack fingerprint carried by the persisted payload.
        found: u64,
    },
    /// Rejected because the current pack lacks verified `V + I` telemetry.
    IneligiblePack,
}

impl BatteryEstimatorRestoreOutcome {
    /// Returns `true` if at least one sub-snapshot was restored.
    #[must_use]
    pub const fn any_restored(self) -> bool {
        match self {
            Self::Applied {
                esr_restored,
                ocv_restored,
                soc_restored,
            } => esr_restored || ocv_restored || soc_restored,
            Self::PackFingerprintMismatch { .. } | Self::IneligiblePack => false,
        }
    }
}

/// Unified closed-loop `ESR` + `OCV` + Coulomb battery estimator engine.
#[derive(Clone, Copy, Debug)]
pub struct BatteryEstimatorEngine {
    context: BatteryEstimatorPackContext,
    settings: BatteryEstimatorSettings,
    eligibility: BatteryEstimatorEligibility,
    resolved_chemistry: BatteryEstimatorChemistry,
    esr: BatteryEsrEstimator,
    resistance_tracker: LearnedResistanceTracker,
    resistance_policy: ConservativeResistancePolicy,
    ocv_learner: Option<BatteryOcvLearner>,
    ocv_collector: BatteryOcvCollector,
    ocv_curve: Option<BatteryOcvCurve>,
    ocv_coverage: f64,
    soc: BatterySocEstimator,
    last_monotonic_ms: Option<u64>,
    display_voltage_volts: f64,
    raw_voltage_filt_volts: f64,
    last_esr_update_count: u32,
    last_projection: BatteryEstimatorProjection,
}

impl BatteryEstimatorEngine {
    /// Constructs a new engine for the given pack context and opt-in settings.
    ///
    /// # Errors
    ///
    /// Returns [`BatteryEsrError`] if `context.filter_profile` is an invalid custom profile.
    pub fn new(
        context: BatteryEstimatorPackContext,
        settings: BatteryEstimatorSettings,
    ) -> Result<Self, BatteryEsrError> {
        let mut esr = BatteryEsrEstimator::new(context.filter_profile)?;
        esr.set_override(settings.validated_esr_override_ohm());

        let eligibility = evaluate_battery_estimator_eligibility(&context, &settings);
        let resolved_chemistry = settings.resolved_chemistry(context.chemistry);
        let resistance_tracker = LearnedResistanceTracker::new(context.baseline_resistance());
        let ocv_learner = build_ocv_learner(&context, resolved_chemistry, eligibility);
        let last_projection =
            BatteryEstimatorProjection::inactive(&settings, eligibility, None, None);

        Ok(Self {
            context,
            settings,
            eligibility,
            resolved_chemistry,
            esr,
            resistance_tracker,
            resistance_policy: ConservativeResistancePolicy::default(),
            ocv_learner,
            ocv_collector: BatteryOcvCollector::new(),
            ocv_curve: None,
            ocv_coverage: 0.0,
            soc: BatterySocEstimator::new(),
            last_monotonic_ms: None,
            display_voltage_volts: 0.0,
            raw_voltage_filt_volts: 0.0,
            last_esr_update_count: 0,
            last_projection,
        })
    }

    /// Returns the active pack context.
    #[must_use]
    pub const fn context(&self) -> &BatteryEstimatorPackContext {
        &self.context
    }

    /// Returns the active settings.
    #[must_use]
    pub const fn settings(&self) -> &BatteryEstimatorSettings {
        &self.settings
    }

    /// Returns the latest capability and settings-visibility evaluation.
    #[must_use]
    pub const fn eligibility(&self) -> &BatteryEstimatorEligibility {
        &self.eligibility
    }

    /// Returns `true` when the engine is opted in and supported by verified `V + I` telemetry.
    #[must_use]
    pub const fn is_active(&self) -> bool {
        self.settings.enabled && self.eligibility.show_in_settings
    }

    /// Returns the most recent projection without advancing estimator state.
    #[must_use]
    pub const fn last_projection(&self) -> &BatteryEstimatorProjection {
        &self.last_projection
    }

    /// Returns a reference to the underlying [`LearnedResistanceTracker`].
    #[must_use]
    pub const fn resistance_tracker(&self) -> &LearnedResistanceTracker {
        &self.resistance_tracker
    }

    /// Applies updated user settings, resetting chemistry-dependent state if resolved chemistry
    /// changes.
    pub fn update_settings(&mut self, settings: BatteryEstimatorSettings) {
        let was_active = self.is_active();
        let next_chemistry = settings.resolved_chemistry(self.context.chemistry);
        let chemistry_changed = next_chemistry != self.resolved_chemistry;
        self.settings = settings;
        self.resolved_chemistry = next_chemistry;
        self.eligibility = evaluate_battery_estimator_eligibility(&self.context, &self.settings);
        self.esr
            .set_override(self.settings.validated_esr_override_ohm());

        if chemistry_changed {
            self.reset_pack_state();
        } else {
            self.sync_ocv_learner_for_tier();
        }

        if was_active && !self.is_active() {
            self.notify_disconnect();
        }
        self.refresh_projection_after_reconfigure(chemistry_changed);
    }

    /// Updates the pack context, resetting all learned state on a `pack_fingerprint` or core pack
    /// geometry change.
    ///
    /// # Errors
    ///
    /// Returns [`BatteryEsrError`] if the new `filter_profile` is an invalid custom profile.
    pub fn update_context(
        &mut self,
        context: BatteryEstimatorPackContext,
    ) -> Result<(), BatteryEsrError> {
        let was_active = self.is_active();
        let next_chemistry = self.settings.resolved_chemistry(context.chemistry);
        let pack_changed = context.pack_fingerprint != self.context.pack_fingerprint
            || context.resolved_series_cells() != self.context.resolved_series_cells()
            || context.rated_capacity_milliamp_hours != self.context.rated_capacity_milliamp_hours
            || next_chemistry != self.resolved_chemistry;
        let profile_changed = context.filter_profile != self.context.filter_profile;

        if profile_changed || pack_changed {
            let mut next_esr = BatteryEsrEstimator::new(context.filter_profile)?;
            if !pack_changed {
                let snap = self.esr.snapshot();
                if snap.valid
                    && let Ok(restored) =
                        BatteryEsrEstimator::restore_from_snapshot(context.filter_profile, &snap)
                {
                    next_esr = restored;
                }
            }
            next_esr.set_override(self.settings.validated_esr_override_ohm());
            self.esr = next_esr;
        }

        self.context = context;
        self.resolved_chemistry = next_chemistry;
        self.eligibility = evaluate_battery_estimator_eligibility(&self.context, &self.settings);
        self.resistance_tracker
            .set_baseline(self.context.baseline_resistance());

        if pack_changed {
            self.reset_pack_state();
        } else {
            self.sync_ocv_learner_for_tier();
        }

        if was_active && !self.is_active() {
            self.notify_disconnect();
        }
        self.refresh_projection_after_reconfigure(pack_changed);
        Ok(())
    }

    /// Signals a disconnect or stream break without erasing learned `ESR` or learned `OCV` bins.
    ///
    /// Anchored Coulomb state is preserved across brief disconnects as long as the same
    /// `pack_fingerprint` reconnects.
    pub fn notify_disconnect(&mut self) {
        self.esr.notify_discontinuity();
        self.ocv_collector.reset();
        self.last_monotonic_ms = None;
        self.display_voltage_volts = 0.0;
        self.raw_voltage_filt_volts = 0.0;
    }

    /// Signals that held telemetry aged past its freshness deadline without discarding learned
    /// `ESR`, `OCV`, or anchored Coulomb state.
    pub fn notify_stale_telemetry(&mut self, voltage_fresh: bool, current_fresh: bool) {
        if voltage_fresh && current_fresh {
            return;
        }
        self.esr.notify_discontinuity();
        self.ocv_collector.reset();
        self.soc.reset_idle_timers();
        self.last_monotonic_ms = None;
        if !current_fresh {
            self.last_projection.compensated_voltage_mv = None;
        }
        if !voltage_fresh {
            self.display_voltage_volts = 0.0;
            self.raw_voltage_filt_volts = 0.0;
            self.last_projection.observed_voltage_mv = None;
            self.last_projection.compensated_voltage_mv = None;
            self.last_projection.esr_voltage_soc_percent = None;
            match self.last_projection.selected_soc_source {
                BatteryEstimatedSocSource::VoltageCurve
                | BatteryEstimatedSocSource::EsrCompensatedVoltage => {
                    self.last_projection.selected_soc_percent = None;
                    self.last_projection.selected_soc_source =
                        BatteryEstimatedSocSource::Unavailable;
                }
                _ => {}
            }
        }
        if self.last_projection.active && self.eligibility.max_supported_tier.supports_coulomb() {
            self.last_projection.coulomb_unavailable =
                Some(BatterySocUnavailableReason::StaleOrGap);
        }
    }

    /// Clears all learned `ESR`, `OCV`, Coulomb, and resistance observation state for the current
    /// pack while preserving any active manual `ESR` override.
    pub fn reset(&mut self) {
        self.esr.reset();
        self.esr
            .set_override(self.settings.validated_esr_override_ohm());
        self.reset_pack_state();
        self.refresh_projection_after_reconfigure(true);
    }

    /// Explicitly anchors the hybrid Coulomb integrator at 100% after a verified full charge.
    ///
    /// Returns `false` when inactive or when the pack tier does not support Coulomb integration.
    pub fn anchor_full_charge(&mut self) -> bool {
        if !self.is_active() || !self.eligibility.max_supported_tier.supports_coulomb() {
            return false;
        }
        let (Some(cells), Some(rated_ah)) = (
            self.context.resolved_series_cells(),
            self.context.rated_capacity_ah(),
        ) else {
            return false;
        };
        let active_curve = self
            .ocv_curve
            .as_ref()
            .filter(|curve| curve.matches(self.resolved_chemistry, cells));
        self.soc
            .anchor_full_charge_for_pack(self.resolved_chemistry, cells, rated_ah, active_curve)
    }

    /// Exports the current persistable estimator state tagged with the active `pack_fingerprint`.
    #[must_use]
    pub fn export_persisted_state(&self, updated_at_ms: u64) -> BatteryEstimatorPersistedState {
        let esr_snap = self.esr.snapshot();
        BatteryEstimatorPersistedState {
            pack_fingerprint: self.context.pack_fingerprint,
            updated_at_ms,
            esr: esr_snap.valid.then_some(esr_snap),
            ocv: self
                .ocv_learner
                .as_ref()
                .map(BatteryOcvLearner::to_snapshot),
            soc: self.soc.to_snapshot(updated_at_ms),
        }
    }

    /// Validates and restores persisted estimator snapshots if the `pack_fingerprint` matches.
    pub fn restore_persisted_state(
        &mut self,
        persisted: &BatteryEstimatorPersistedState,
    ) -> BatteryEstimatorRestoreOutcome {
        self.restore_persisted_state_at(persisted, None)
    }

    /// Validates and restores persisted estimator snapshots using `now_wall_ms` to age the
    /// restored `ESR` fit and validate restored Coulomb `SoC` age and plausibility.
    pub fn restore_persisted_state_at(
        &mut self,
        persisted: &BatteryEstimatorPersistedState,
        now_wall_ms: Option<u64>,
    ) -> BatteryEstimatorRestoreOutcome {
        if !self.eligibility.show_in_settings {
            return BatteryEstimatorRestoreOutcome::IneligiblePack;
        }
        if persisted.pack_fingerprint != self.context.pack_fingerprint {
            return BatteryEstimatorRestoreOutcome::PackFingerprintMismatch {
                expected: self.context.pack_fingerprint,
                found: persisted.pack_fingerprint,
            };
        }

        let elapsed_ms = match now_wall_ms {
            Some(now_ms) if persisted.updated_at_ms > 0 && now_ms >= persisted.updated_at_ms => {
                now_ms - persisted.updated_at_ms
            }
            Some(_) if persisted.updated_at_ms > 0 => {
                BATTERY_ESTIMATOR_OCV_MAX_ESR_FIT_AGE_MS.saturating_add(1)
            }
            _ => 0,
        };

        let mut esr_restored = false;
        if let Some(esr_snap) = persisted.esr.filter(|snap| snap.valid)
            && let Ok(mut restored) = BatteryEsrEstimator::restore_from_snapshot_with_elapsed(
                self.context.filter_profile,
                &esr_snap,
                elapsed_ms,
            )
        {
            restored.set_override(self.settings.validated_esr_override_ohm());
            self.last_esr_update_count = restored.update_count();
            self.esr = restored;
            esr_restored = true;
        }

        let ocv_restored = self.restore_ocv_snapshot(persisted.ocv);
        let soc_snap = persisted.soc.map(|mut snap| {
            if snap.updated_at_ms == 0 && persisted.updated_at_ms > 0 {
                snap.updated_at_ms = persisted.updated_at_ms;
            }
            snap
        });
        let soc_restored = self.restore_soc_snapshot(soc_snap, now_wall_ms);
        self.last_monotonic_ms = None;

        BatteryEstimatorRestoreOutcome::Applied {
            esr_restored,
            ocv_restored,
            soc_restored,
        }
    }

    /// Advances the unified closed-loop estimator by one verified telemetry sample.
    ///
    /// Strictly inert whenever `!settings.enabled` or `!eligibility.show_in_settings`: returns an
    /// inactive projection without mutating any estimator state.
    pub fn step(&mut self, sample: BatteryEstimatorSample) -> BatteryEstimatorProjection {
        let reported_soc_percent = sample.reported_soc.map(BatteryLevel::as_percent);
        if !self.is_active() {
            let projection = BatteryEstimatorProjection::inactive(
                &self.settings,
                self.eligibility,
                sample.pack_voltage_mv,
                reported_soc_percent,
            );
            self.last_projection = projection;
            return projection;
        }

        if self
            .last_monotonic_ms
            .is_some_and(|prev_ms| sample.monotonic_ms <= prev_ms)
        {
            return self.last_projection;
        }

        let dt_s = self.advance_dt_s(sample.monotonic_ms);
        let v_in = sample
            .pack_voltage_mv
            .filter(|&mv| mv > 0)
            .map_or(f64::NAN, |mv| f64::from(mv) * 1e-3);
        let i_batt = sample
            .pack_current
            .and_then(battery_current_to_amps)
            .unwrap_or(f64::NAN);

        let esr_reading = self.esr.step(v_in, i_batt, dt_s);
        self.update_voltage_filters(v_in, dt_s, &esr_reading);

        let delta_ah_net = self.compute_delta_ah(sample.hardware_delta_ah, i_batt, dt_s);
        self.step_ocv_layer(
            v_in,
            i_batt,
            delta_ah_net,
            dt_s,
            &esr_reading,
            sample.fault_active,
        );
        let coulomb_proj = self.step_coulomb_layer(i_batt, delta_ah_net, dt_s, &esr_reading);

        let (raw_voltage_soc_percent, esr_voltage_soc_percent) = if v_in.is_finite() && v_in > 0.0 {
            (
                self.voltage_soc_percent(self.raw_voltage_filt_volts),
                self.voltage_soc_percent(self.display_voltage_volts),
            )
        } else {
            (None, None)
        };
        self.record_esr_observation(
            &esr_reading,
            sample
                .reported_soc
                .or_else(|| {
                    coulomb_proj
                        .as_ref()
                        .and_then(BatterySocProjection::battery_level)
                })
                .or_else(|| esr_voltage_soc_percent.map(BatteryLevel::from_percent)),
            sample.temperature,
            sample.monotonic_ms,
        );

        let projection = self.build_projection(
            sample,
            &esr_reading,
            coulomb_proj,
            raw_voltage_soc_percent,
            esr_voltage_soc_percent,
        );
        self.last_projection = projection;
        projection
    }

    fn reset_pack_state(&mut self) {
        self.resistance_tracker.reset_observations();
        self.resistance_tracker
            .set_baseline(self.context.baseline_resistance());
        self.ocv_learner =
            build_ocv_learner(&self.context, self.resolved_chemistry, self.eligibility);
        self.ocv_collector.reset();
        self.ocv_curve = None;
        self.ocv_coverage = 0.0;
        self.soc.reset();
        self.last_monotonic_ms = None;
        self.display_voltage_volts = 0.0;
        self.raw_voltage_filt_volts = 0.0;
        self.last_esr_update_count = 0;
    }

    fn refresh_projection_after_reconfigure(&mut self, state_reset: bool) {
        let observed_voltage_mv = if state_reset {
            None
        } else {
            self.last_projection.observed_voltage_mv
        };
        let reported_soc_percent = if state_reset {
            None
        } else {
            self.last_projection.reported_soc_percent
        };
        if !self.is_active() {
            self.last_projection = BatteryEstimatorProjection::inactive(
                &self.settings,
                self.eligibility,
                observed_voltage_mv,
                reported_soc_percent,
            );
            return;
        }
        if state_reset || !self.last_projection.active {
            let mut projection = BatteryEstimatorProjection::inactive(
                &self.settings,
                self.eligibility,
                observed_voltage_mv,
                reported_soc_percent,
            );
            projection.active = true;
            projection.selected_soc_source = BatteryEstimatedSocSource::Unavailable;
            self.last_projection = projection;
        } else {
            self.last_projection.enabled = self.settings.enabled;
            self.last_projection.active = true;
            self.last_projection.active_mode = self.settings.mode;
            self.last_projection.eligibility = self.eligibility;
        }
    }

    fn sync_ocv_learner_for_tier(&mut self) {
        if self.eligibility.max_supported_tier.supports_ocv_learning() {
            if self.ocv_learner.is_none() {
                self.ocv_learner =
                    build_ocv_learner(&self.context, self.resolved_chemistry, self.eligibility);
                self.ocv_collector.reset();
            }
            self.refresh_ocv_curve();
        } else {
            self.ocv_collector.reset();
            self.refresh_ocv_curve();
        }
    }

    fn refresh_ocv_curve(&mut self) {
        if let Some(learner) = &self.ocv_learner {
            let enabled = self.eligibility.max_supported_tier.supports_ocv_learning();
            let (cov, curve) = learner.export(enabled);
            self.ocv_coverage = cov;
            self.ocv_curve = Some(curve);
        } else {
            self.ocv_coverage = 0.0;
            self.ocv_curve = None;
        }
    }

    fn active_ocv_curve(&self) -> Option<&BatteryOcvCurve> {
        let cells = self.context.resolved_series_cells()?;
        self.ocv_curve
            .as_ref()
            .filter(|curve| curve.matches(self.resolved_chemistry, cells))
    }

    fn restore_ocv_snapshot(&mut self, snapshot: Option<BatteryOcvSnapshot>) -> bool {
        let (Some(ocv_snap), Some(cells), Some(rated_ah)) = (
            snapshot,
            self.context.resolved_series_cells(),
            self.context.rated_capacity_ah(),
        ) else {
            return false;
        };
        if !self.eligibility.supports_ocv_learning {
            return false;
        }
        let Ok(restored) =
            BatteryOcvLearner::from_snapshot(&ocv_snap, self.resolved_chemistry, cells, rated_ah)
        else {
            return false;
        };
        self.ocv_learner = Some(restored);
        self.ocv_collector.reset();
        self.refresh_ocv_curve();
        true
    }

    fn restore_soc_snapshot(
        &mut self,
        snapshot: Option<BatterySocSnapshot>,
        now_wall_ms: Option<u64>,
    ) -> bool {
        let (Some(soc_snap), Some(cells), Some(rated_ah)) = (
            snapshot,
            self.context.resolved_series_cells(),
            self.context.rated_capacity_ah(),
        ) else {
            return false;
        };
        if !self.eligibility.max_supported_tier.supports_coulomb() {
            return false;
        }
        let active_curve = self.active_ocv_curve().copied();
        self.soc
            .restore_from_snapshot_at(
                &soc_snap,
                self.resolved_chemistry,
                cells,
                rated_ah,
                active_curve.as_ref(),
                now_wall_ms,
            )
            .is_ok()
    }

    fn advance_dt_s(&mut self, monotonic_ms: u64) -> f64 {
        match self.last_monotonic_ms {
            None => {
                self.last_monotonic_ms = Some(monotonic_ms);
                0.0
            }
            Some(prev_ms) if monotonic_ms <= prev_ms => 0.0,
            Some(prev_ms) => {
                self.last_monotonic_ms = Some(monotonic_ms);
                let delta_ms = monotonic_ms - prev_ms;
                #[allow(clippy::cast_precision_loss)]
                let dt_s = (delta_ms as f64) * 1e-3;
                dt_s
            }
        }
    }

    fn update_voltage_filters(&mut self, v_in: f64, dt_s: f64, esr_reading: &BatteryEsrReading) {
        if v_in.is_finite() && v_in > 0.0 {
            if self.raw_voltage_filt_volts <= 0.0 || dt_s <= 0.0 || dt_s > self.soc.max_gap_s() {
                self.raw_voltage_filt_volts = v_in;
            } else {
                let alpha = lp_alpha(BATTERY_SOC_REST_VFILT_TAU_S, dt_s);
                self.raw_voltage_filt_volts += alpha * (v_in - self.raw_voltage_filt_volts);
            }

            if self.display_voltage_volts <= 0.0 || dt_s > self.soc.max_gap_s() {
                let seed = if esr_reading.v_comp_volts.is_finite() && esr_reading.v_comp_volts > 0.0
                {
                    esr_reading.v_comp_volts
                } else {
                    v_in
                };
                self.display_voltage_volts = seed;
            } else {
                let display_alpha = lp_alpha(BATTERY_ESTIMATOR_DISPLAY_TAU_S, dt_s);
                if display_alpha > 0.0 {
                    self.display_voltage_volts = self
                        .esr
                        .display_voltage_step(self.display_voltage_volts, display_alpha);
                }
            }
        }
    }

    fn compute_delta_ah(&self, hardware_delta_ah: Option<f64>, i_batt: f64, dt_s: f64) -> f64 {
        if let Some(hw_delta) = hardware_delta_ah
            && hw_delta.is_finite()
        {
            return hw_delta;
        }
        if dt_s > 0.0 && dt_s <= self.soc.max_gap_s() && i_batt.is_finite() {
            (i_batt * dt_s) / 3_600.0
        } else {
            0.0
        }
    }

    fn step_ocv_layer(
        &mut self,
        v_in: f64,
        i_batt: f64,
        delta_ah_net: f64,
        dt_s: f64,
        esr_reading: &BatteryEsrReading,
        fault_active: bool,
    ) {
        if !self.eligibility.max_supported_tier.supports_ocv_learning() {
            self.ocv_collector.reset();
            return;
        }
        if self.ocv_learner.is_none() {
            self.ocv_learner =
                build_ocv_learner(&self.context, self.resolved_chemistry, self.eligibility);
            self.ocv_collector.reset();
        }
        let Some(learner) = &mut self.ocv_learner else {
            return;
        };

        let flags = esr_reading.status_flags;
        let comp_valid = flags.is_est_valid()
            && !flags.is_override()
            && !flags.is_poor_fit()
            && !flags.is_comp_clamped()
            && esr_reading.r_sq.is_finite()
            && esr_reading.r_sq >= BATTERY_ESTIMATOR_OCV_MIN_ESR_R_SQ
            && esr_reading.fit_age_ms <= BATTERY_ESTIMATOR_OCV_MAX_ESR_FIT_AGE_MS
            && esr_reading.v_comp_volts.is_finite()
            && esr_reading.v_comp_volts > 0.0;

        let emitted = self.ocv_collector.step(
            learner,
            BatteryOcvCollectSample {
                v_in,
                v_comp: comp_valid.then_some(esr_reading.v_comp_volts),
                i_batt_tot: i_batt,
                delta_ah_net,
                dt_s,
                meas_valid: flags.is_meas_valid(),
                fault_active,
            },
        );
        if emitted {
            self.refresh_ocv_curve();
        }
    }

    fn step_coulomb_layer(
        &mut self,
        i_batt: f64,
        delta_ah_net: f64,
        dt_s: f64,
        esr_reading: &BatteryEsrReading,
    ) -> Option<BatterySocProjection> {
        if !self.eligibility.max_supported_tier.supports_coulomb() {
            return None;
        }
        let (Some(cells), Some(rated_ah)) = (
            self.context.resolved_series_cells(),
            self.context.rated_capacity_ah(),
        ) else {
            return None;
        };
        let active_curve = self.active_ocv_curve().copied();
        let meas_valid = esr_reading.status_flags.is_meas_valid();
        let sample = BatterySocSample {
            chemistry: self.resolved_chemistry,
            cells,
            rated_ah,
            v_in: if meas_valid {
                esr_reading.v_comp_volts
            } else {
                f64::NAN
            },
            i_batt_tot: if meas_valid { i_batt } else { f64::NAN },
            delta_ah_net: Some(delta_ah_net),
            dt_s,
        };
        Some(self.soc.step(sample, active_curve.as_ref()))
    }

    fn voltage_soc_percent(&self, pack_volts: f64) -> Option<u8> {
        if !self.eligibility.max_supported_tier.supports_voltage_soc()
            || !pack_volts.is_finite()
            || pack_volts <= 0.0
        {
            return None;
        }
        let cells = self.context.resolved_series_cells()?;
        let v_cell = pack_volts / f64::from(cells);
        let fraction = if let Some(curve) = self.active_ocv_curve()
            && let Some(eval) = curve.eval_v(self.resolved_chemistry, cells, v_cell)
        {
            eval.ah_soc
        } else {
            self.resolved_chemistry.static_ocv_to_soc(v_cell)?
        };
        Some(round_fraction_to_percent(fraction))
    }

    fn record_esr_observation(
        &mut self,
        esr_reading: &BatteryEsrReading,
        soc: Option<BatteryLevel>,
        temperature: Option<Temperature>,
        monotonic_ms: u64,
    ) {
        if esr_reading.update_count <= self.last_esr_update_count {
            return;
        }
        self.last_esr_update_count = esr_reading.update_count;
        let _ = self.resistance_tracker.record_from_reading(
            esr_reading,
            soc,
            temperature,
            VerificationStatus::SourceVerified,
            Some(MonotonicTimestamp::from_milliseconds(monotonic_ms)),
        );
    }

    fn coulomb_unavailable_reason(
        &self,
        coulomb_proj: Option<&BatterySocProjection>,
    ) -> Option<BatterySocUnavailableReason> {
        if let Some(proj) = coulomb_proj {
            return proj.unavailable_reason;
        }
        if self.eligibility.missing_for_coulomb.chemistry
            || !self.resolved_chemistry.policy().uses_coulomb_integration()
        {
            Some(BatterySocUnavailableReason::UnsupportedChemistry)
        } else if self.eligibility.missing_for_coulomb.series_cells {
            Some(BatterySocUnavailableReason::InvalidCells)
        } else if self.eligibility.missing_for_coulomb.rated_capacity {
            Some(BatterySocUnavailableReason::MissingCapacity)
        } else {
            None
        }
    }

    fn select_primary_soc(
        &self,
        esr_reading: &BatteryEsrReading,
        coulomb_proj: Option<&BatterySocProjection>,
        raw_voltage_soc_percent: Option<u8>,
        esr_voltage_soc_percent: Option<u8>,
    ) -> (Option<u8>, BatteryEstimatedSocSource) {
        match self.settings.mode {
            BatteryEstimatorMode::Voltage => match raw_voltage_soc_percent {
                Some(pct) => (Some(pct), BatteryEstimatedSocSource::VoltageCurve),
                None => (None, BatteryEstimatedSocSource::Unavailable),
            },
            BatteryEstimatorMode::Esr => match esr_voltage_soc_percent {
                Some(pct) => {
                    let source = if esr_reading.status_flags.is_compensated() {
                        BatteryEstimatedSocSource::EsrCompensatedVoltage
                    } else {
                        BatteryEstimatedSocSource::VoltageCurve
                    };
                    (Some(pct), source)
                }
                None => (None, BatteryEstimatedSocSource::Unavailable),
            },
            BatteryEstimatorMode::Coulomb => {
                if let Some(proj) = coulomb_proj
                    && let Some(pct) = proj.soc_percent
                {
                    let source = if proj.using_learned_ocv {
                        BatteryEstimatedSocSource::CoulombWithLearnedOcv
                    } else {
                        BatteryEstimatedSocSource::CoulombWithStaticOcv
                    };
                    (Some(pct), source)
                } else if let Some(pct) = esr_voltage_soc_percent {
                    let source = if esr_reading.status_flags.is_compensated() {
                        BatteryEstimatedSocSource::EsrCompensatedVoltage
                    } else {
                        BatteryEstimatedSocSource::VoltageCurve
                    };
                    (Some(pct), source)
                } else {
                    (None, BatteryEstimatedSocSource::Unavailable)
                }
            }
        }
    }

    fn build_projection(
        &self,
        sample: BatteryEstimatorSample,
        esr_reading: &BatteryEsrReading,
        coulomb_proj: Option<BatterySocProjection>,
        raw_voltage_soc_percent: Option<u8>,
        esr_voltage_soc_percent: Option<u8>,
    ) -> BatteryEstimatorProjection {
        let flags = esr_reading.status_flags;
        let has_valid_esr = flags.is_est_valid() && esr_reading.r_learned_ohm > 0.0;
        let compensated_voltage_mv =
            if flags.is_compensated() && esr_reading.v_comp_volts.is_finite() {
                Some(round_f64_to_u32(esr_reading.v_comp_volts * 1_000.0))
            } else {
                None
            };
        let (selected_soc_percent, selected_soc_source) = self.select_primary_soc(
            esr_reading,
            coulomb_proj.as_ref(),
            raw_voltage_soc_percent,
            esr_voltage_soc_percent,
        );
        let safety_selection = self.resistance_policy.select_for_safety(
            self.context.baseline_resistance(),
            self.resistance_tracker.pack_stats(),
        );
        let ocv_curve_active = self.active_ocv_curve().is_some();
        let ocv_update_count = self
            .ocv_learner
            .as_ref()
            .map_or(0, BatteryOcvLearner::update_count);

        BatteryEstimatorProjection {
            enabled: self.settings.enabled,
            active: true,
            eligibility: self.eligibility,
            active_mode: self.settings.mode,
            observed_voltage_mv: sample.pack_voltage_mv,
            compensated_voltage_mv,
            learned_esr_milliohms: has_valid_esr
                .then(|| round_f64_to_u32(esr_reading.r_learned_ohm * 1_000.0)),
            esr_r_squared_permille: has_valid_esr
                .then(|| round_ratio_to_permille(esr_reading.r_sq)),
            esr_fit_age_ms: has_valid_esr.then_some(esr_reading.fit_age_ms),
            esr_status_flags: flags,
            reported_soc_percent: sample.reported_soc.map(BatteryLevel::as_percent),
            esr_voltage_soc_percent,
            coulomb_soc_percent: coulomb_proj.as_ref().and_then(|proj| proj.soc_percent),
            coulomb_ah_remaining_milliamp_hours: coulomb_proj
                .as_ref()
                .and_then(|proj| proj.ah_remaining)
                .map(|ah| round_f64_to_u32(ah * 1_000.0)),
            coulomb_wh_remaining_milliwatt_hours: coulomb_proj
                .as_ref()
                .and_then(|proj| proj.wh_remaining)
                .map(|wh| round_f64_to_u64(wh * 1_000.0)),
            coulomb_anchor: coulomb_proj
                .as_ref()
                .map_or(BatterySocAnchorSource::Unanchored, |proj| {
                    proj.anchor_source
                }),
            coulomb_unavailable: self.coulomb_unavailable_reason(coulomb_proj.as_ref()),
            ocv_coverage_permille: round_ratio_to_permille(self.ocv_coverage),
            ocv_curve_active,
            ocv_update_count,
            selected_soc_percent,
            selected_soc_source,
            safety_effective_resistance_milliohms: safety_selection
                .resistance
                .map(EffectiveResistance::as_milliohms),
            safety_resistance_provenance: safety_selection.provenance,
        }
    }
}

fn build_ocv_learner(
    context: &BatteryEstimatorPackContext,
    chemistry: BatteryEstimatorChemistry,
    eligibility: BatteryEstimatorEligibility,
) -> Option<BatteryOcvLearner> {
    if !eligibility.supports_ocv_learning {
        return None;
    }
    let cells = context.resolved_series_cells()?;
    let rated_ah = context.rated_capacity_ah()?;
    BatteryOcvLearner::new(chemistry, cells, rated_ah)
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn round_fraction_to_percent(fraction: f64) -> u8 {
    if !fraction.is_finite() {
        return 0;
    }
    (fraction.clamp(0.0, 1.0) * 100.0).round() as u8
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss
)]
fn round_ratio_to_permille(ratio: f64) -> u16 {
    if !ratio.is_finite() || ratio <= 0.0 {
        return 0;
    }
    (ratio.clamp(0.0, 1.0) * 1_000.0).round() as u16
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss
)]
fn round_f64_to_u32(value: f64) -> u32 {
    if !value.is_finite() || value <= 0.0 {
        return 0;
    }
    value.round().clamp(0.0, f64::from(u32::MAX)) as u32
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss
)]
fn round_f64_to_u64(value: f64) -> u64 {
    if !value.is_finite() || value <= 0.0 {
        return 0;
    }
    value.round().clamp(0.0, u64::MAX as f64) as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Lcg(u32);

    impl Lcg {
        fn next_u(&mut self) -> f64 {
            self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            f64::from(self.0 >> 8) * (1.0 / 16_777_216.0)
        }
    }

    fn current_from_amps(amps: f64) -> BatteryCurrent {
        let mag_ma = round_f64_to_u32(amps.abs() * 1_000.0);
        if mag_ma == 0 {
            BatteryCurrent::Zero
        } else if amps > 0.0 {
            BatteryCurrent::current_out(mag_ma)
        } else {
            BatteryCurrent::current_in(mag_ma)
        }
    }

    fn full_liion_context(
        fingerprint: u64,
        profile: BatteryEsrFilterProfile,
    ) -> BatteryEstimatorPackContext {
        BatteryEstimatorPackContext {
            pack_fingerprint: fingerprint,
            device_reports_voltage: true,
            device_reports_signed_battery_current: true,
            chemistry: BatteryEstimatorChemistry::LiIon,
            series_cells: Some(12),
            parallel_cells: Some(4),
            rated_capacity_milliamp_hours: Some(10_000),
            baseline_pack_resistance_milliohms: Some(70),
            filter_profile: profile,
        }
    }

    fn enabled_settings(mode: BatteryEstimatorMode) -> BatteryEstimatorSettings {
        BatteryEstimatorSettings {
            enabled: true,
            mode,
            ..BatteryEstimatorSettings::default()
        }
    }

    #[test]
    fn eligibility_matrix_covers_all_five_tiers() {
        let settings = BatteryEstimatorSettings::default();

        // Voltage-only device: hidden in settings and strictly ineligible.
        let v_only = BatteryEstimatorPackContext {
            device_reports_voltage: true,
            device_reports_signed_battery_current: false,
            chemistry: BatteryEstimatorChemistry::LiIon,
            series_cells: Some(12),
            rated_capacity_milliamp_hours: Some(10_000),
            ..BatteryEstimatorPackContext::default()
        };
        let e_v_only = evaluate_battery_estimator_eligibility(&v_only, &settings);
        assert!(!e_v_only.show_in_settings);
        assert_eq!(
            e_v_only.max_supported_tier,
            BatteryEstimatorTier::Ineligible
        );
        assert_eq!(
            e_v_only.resolved_chemistry,
            BatteryEstimatorChemistry::LiIon
        );
        assert!(!e_v_only.supports_ocv_learning);

        // Verified V + I without cells or chemistry -> EsrOnly.
        let esr_only = BatteryEstimatorPackContext {
            device_reports_voltage: true,
            device_reports_signed_battery_current: true,
            ..BatteryEstimatorPackContext::default()
        };
        let e_esr_only = evaluate_battery_estimator_eligibility(&esr_only, &settings);
        assert!(e_esr_only.show_in_settings);
        assert_eq!(e_esr_only.max_supported_tier, BatteryEstimatorTier::EsrOnly);
        assert!(e_esr_only.missing_for_voltage_soc.series_cells);
        assert!(e_esr_only.missing_for_voltage_soc.chemistry);
        assert!(!e_esr_only.supports_ocv_learning);

        // Unknown chemistry never silently defaults to LiIon.
        let unknown_chem = BatteryEstimatorPackContext {
            device_reports_voltage: true,
            device_reports_signed_battery_current: true,
            chemistry: BatteryEstimatorChemistry::Unknown,
            series_cells: Some(12),
            rated_capacity_milliamp_hours: Some(10_000),
            ..BatteryEstimatorPackContext::default()
        };
        let e_unknown = evaluate_battery_estimator_eligibility(&unknown_chem, &settings);
        assert_eq!(e_unknown.max_supported_tier, BatteryEstimatorTier::EsrOnly);
        assert_eq!(
            e_unknown.resolved_chemistry,
            BatteryEstimatorChemistry::Unknown
        );
        assert!(e_unknown.missing_for_voltage_soc.chemistry);

        // V + I + cells + LiIon without certain capacity -> EsrAndVoltageSoc.
        let no_cap = BatteryEstimatorPackContext {
            rated_capacity_milliamp_hours: None,
            ..full_liion_context(1, BatteryEsrFilterProfile::BleTelemetry)
        };
        let e_no_cap = evaluate_battery_estimator_eligibility(&no_cap, &settings);
        assert_eq!(
            e_no_cap.max_supported_tier,
            BatteryEstimatorTier::EsrAndVoltageSoc
        );
        assert!(e_no_cap.missing_for_voltage_soc.is_empty());
        assert!(e_no_cap.missing_for_coulomb.rated_capacity);
        assert!(!e_no_cap.supports_ocv_learning);

        // LeadAcid stops at EsrAndVoltageSoc because its policy is VoltageOnly.
        let lead = BatteryEstimatorPackContext {
            chemistry: BatteryEstimatorChemistry::LeadAcid,
            series_cells: Some(6),
            rated_capacity_milliamp_hours: Some(12_000),
            ..full_liion_context(2, BatteryEsrFilterProfile::BleTelemetry)
        };
        let e_lead = evaluate_battery_estimator_eligibility(&lead, &settings);
        assert_eq!(
            e_lead.max_supported_tier,
            BatteryEstimatorTier::EsrAndVoltageSoc
        );
        assert!(!e_lead.supports_ocv_learning);
    }

    #[test]
    fn eligibility_matrix_covers_hybrid_and_ocv_learning_tiers() {
        let settings = BatteryEstimatorSettings::default();
        let unknown_chem = BatteryEstimatorPackContext {
            device_reports_voltage: true,
            device_reports_signed_battery_current: true,
            chemistry: BatteryEstimatorChemistry::Unknown,
            series_cells: Some(12),
            rated_capacity_milliamp_hours: Some(10_000),
            ..BatteryEstimatorPackContext::default()
        };

        // LiFePO4 with certain capacity -> FullHybrid without OCV learning.
        let lfp = BatteryEstimatorPackContext {
            chemistry: BatteryEstimatorChemistry::LiFePO4,
            series_cells: Some(16),
            rated_capacity_milliamp_hours: Some(20_000),
            ..full_liion_context(3, BatteryEsrFilterProfile::BleTelemetry)
        };
        let e_lfp = evaluate_battery_estimator_eligibility(&lfp, &settings);
        assert_eq!(e_lfp.max_supported_tier, BatteryEstimatorTier::FullHybrid);
        assert!(!e_lfp.supports_ocv_learning);

        // Sloped chemistries (LiIon and LiPo) with capacity -> FullHybridWithOcvLearning.
        let liion = full_liion_context(4, BatteryEsrFilterProfile::BleTelemetry);
        let e_liion = evaluate_battery_estimator_eligibility(&liion, &settings);
        assert_eq!(
            e_liion.max_supported_tier,
            BatteryEstimatorTier::FullHybridWithOcvLearning
        );
        assert!(e_liion.supports_ocv_learning);

        let no_learn_settings = BatteryEstimatorSettings {
            ocv_learning_enabled: false,
            ..settings
        };
        let e_no_learn = evaluate_battery_estimator_eligibility(&liion, &no_learn_settings);
        assert_eq!(
            e_no_learn.max_supported_tier,
            BatteryEstimatorTier::FullHybrid
        );
        assert!(e_no_learn.supports_ocv_learning);

        let lipo_override = BatteryEstimatorSettings {
            chemistry_override: Some(BatteryEstimatorChemistry::LiPo),
            ..settings
        };
        let e_lipo = evaluate_battery_estimator_eligibility(&unknown_chem, &lipo_override);
        assert_eq!(
            e_lipo.max_supported_tier,
            BatteryEstimatorTier::FullHybridWithOcvLearning
        );
        assert_eq!(e_lipo.resolved_chemistry, BatteryEstimatorChemistry::LiPo);
        assert!(e_lipo.supports_ocv_learning);
    }

    #[test]
    fn disabled_by_default_is_strictly_inactive() {
        let context = full_liion_context(0x1001, BatteryEsrFilterProfile::HighRateLocal);
        let default_settings = BatteryEstimatorSettings::default();
        assert!(!default_settings.enabled);
        assert_eq!(default_settings.mode, BatteryEstimatorMode::Esr);
        assert!(default_settings.ocv_learning_enabled);
        assert_eq!(
            BatteryEstimatorMode::parse("COULOMB"),
            Some(BatteryEstimatorMode::Coulomb)
        );
        assert_eq!(BatteryEstimatorMode::parse("invalid"), None);

        let mut engine = BatteryEstimatorEngine::new(context, default_settings).unwrap();
        let mut last = *engine.last_projection();
        for k in 0_u64..400 {
            let amps = if (k / 100) % 2 == 0 { 30.0 } else { 0.0 };
            let voltage_mv = round_f64_to_u32((48.0 - amps * 0.08) * 1_000.0);
            last = engine.step(BatteryEstimatorSample {
                monotonic_ms: k * 10,
                pack_voltage_mv: Some(voltage_mv),
                pack_current: Some(current_from_amps(amps)),
                reported_soc: Some(BatteryLevel::from_percent(80)),
                temperature: Some(Temperature::from_millicelsius(25_000)),
                fault_active: false,
                hardware_delta_ah: None,
            });
        }
        assert!(!last.enabled);
        assert!(!last.active);
        assert_eq!(
            last.selected_soc_source,
            BatteryEstimatedSocSource::Inactive
        );
        assert_eq!(last.selected_soc_percent, None);
        assert_eq!(last.compensated_voltage_mv, None);
        assert_eq!(last.learned_esr_milliohms, None);
        assert_eq!(last.esr_voltage_soc_percent, None);
        assert_eq!(last.coulomb_soc_percent, None);
        assert_eq!(last.esr_status_flags, BatteryEsrStatusFlags::NONE);
        assert_eq!(last.reported_soc_percent, Some(80));
        let persisted = engine.export_persisted_state(4_000);
        assert_eq!(persisted.esr, None);
        assert_eq!(persisted.soc, None);
        assert_eq!(persisted.ocv.unwrap().update_count, 0);
    }

    #[test]
    fn esr_only_and_voltage_soc_tiers_keep_coulomb_unavailable() {
        let r_true = 0.08;
        let esr_only_ctx = BatteryEstimatorPackContext {
            pack_fingerprint: 0x2001,
            device_reports_voltage: true,
            device_reports_signed_battery_current: true,
            filter_profile: BatteryEsrFilterProfile::HighRateLocal,
            ..BatteryEstimatorPackContext::default()
        };
        let mut esr_engine =
            BatteryEstimatorEngine::new(esr_only_ctx, enabled_settings(BatteryEstimatorMode::Esr))
                .unwrap();
        let mut proj = *esr_engine.last_projection();
        for k in 0_u64..1_200 {
            let amps = if (k / 150) % 2 == 0 { 40.0 } else { 0.0 };
            proj = esr_engine.step(BatteryEstimatorSample {
                monotonic_ms: k * 10,
                pack_voltage_mv: Some(round_f64_to_u32((48.0 - amps * r_true) * 1_000.0)),
                pack_current: Some(current_from_amps(amps)),
                reported_soc: None,
                temperature: None,
                fault_active: false,
                hardware_delta_ah: None,
            });
        }
        assert!(proj.active);
        let learned = proj.learned_esr_milliohms.unwrap();
        assert!((72..=88).contains(&learned), "learned {learned} mOhm");
        assert_eq!(proj.esr_voltage_soc_percent, None);
        assert_eq!(proj.coulomb_soc_percent, None);
        assert_eq!(
            proj.coulomb_unavailable,
            Some(BatterySocUnavailableReason::UnsupportedChemistry)
        );
        assert_eq!(proj.selected_soc_percent, None);
        assert_eq!(
            proj.selected_soc_source,
            BatteryEstimatedSocSource::Unavailable
        );

        let no_cap_ctx = BatteryEstimatorPackContext {
            rated_capacity_milliamp_hours: None,
            ..full_liion_context(0x2002, BatteryEsrFilterProfile::HighRateLocal)
        };
        let mut volt_engine = BatteryEstimatorEngine::new(
            no_cap_ctx,
            enabled_settings(BatteryEstimatorMode::Coulomb),
        )
        .unwrap();
        for k in 0_u64..1_200 {
            let amps = if (k / 150) % 2 == 0 { 40.0 } else { 0.0 };
            proj = volt_engine.step(BatteryEstimatorSample {
                monotonic_ms: k * 10,
                pack_voltage_mv: Some(round_f64_to_u32((48.0 - amps * r_true) * 1_000.0)),
                pack_current: Some(current_from_amps(amps)),
                reported_soc: None,
                temperature: None,
                fault_active: false,
                hardware_delta_ah: None,
            });
        }
        assert!(proj.esr_voltage_soc_percent.is_some());
        assert_eq!(proj.selected_soc_percent, proj.esr_voltage_soc_percent);
        assert_eq!(proj.coulomb_soc_percent, None);
        assert_eq!(
            proj.coulomb_unavailable,
            Some(BatterySocUnavailableReason::MissingCapacity)
        );
    }

    fn step_100hz(
        engine: &mut BatteryEstimatorEngine,
        t_ms: &mut u64,
        v_ocv: f64,
        amps: f64,
        r_true: f64,
        delta_ah: f64,
    ) -> BatteryEstimatorProjection {
        let out = engine.step(BatteryEstimatorSample {
            monotonic_ms: *t_ms,
            pack_voltage_mv: Some(round_f64_to_u32((v_ocv - amps * r_true) * 1_000.0)),
            pack_current: Some(current_from_amps(amps)),
            reported_soc: None,
            temperature: Some(Temperature::from_millicelsius(25_000)),
            fault_active: false,
            hardware_delta_ah: Some(delta_ah),
        });
        *t_ms += 10;
        out
    }

    fn run_100hz_const(
        engine: &mut BatteryEstimatorEngine,
        t_ms: &mut u64,
        steps: usize,
        v_ocv_cell: f64,
        amps: f64,
        r_true: f64,
    ) -> BatteryEstimatorProjection {
        let mut proj = *engine.last_projection();
        let dah = (amps * 0.01) / 3_600.0;
        for _ in 0..steps {
            proj = step_100hz(engine, t_ms, 12.0 * v_ocv_cell, amps, r_true, dah);
        }
        proj
    }

    #[test]
    fn vesc_100hz_end_to_end_reference_trace_replay() {
        let context = full_liion_context(0x3001, BatteryEsrFilterProfile::HighRateLocal);
        let mut engine =
            BatteryEstimatorEngine::new(context, enabled_settings(BatteryEstimatorMode::Coulomb))
                .unwrap();
        let r_true = 0.080;
        let mut t_ms = 0_u64;

        // 1) Initial 3 s rest at 4.10 V/cell seeds BootOcv around 93%.
        let mut proj = run_100hz_const(&mut engine, &mut t_ms, 300, 4.10, 0.0, r_true);
        assert_eq!(proj.coulomb_anchor, BatterySocAnchorSource::BootOcv);
        let boot_soc = proj.coulomb_soc_percent.unwrap();
        assert!((90..=96).contains(&boot_soc), "boot soc {boot_soc}%");

        // 2) Discharge/regen load pulses teach ESR (~80 mOhm) and keep safety floor >= 70.
        for _ in 0..4 {
            let _ = run_100hz_const(&mut engine, &mut t_ms, 150, 4.10, 30.0, r_true);
            proj = run_100hz_const(&mut engine, &mut t_ms, 150, 4.10, -20.0, r_true);
        }
        let learned = proj.learned_esr_milliohms.unwrap();
        assert!((72..=88).contains(&learned), "learned {learned} mOhm");
        assert!(proj.esr_r_squared_permille.unwrap() >= 950);
        assert!(proj.safety_effective_resistance_milliohms.unwrap() >= 70);

        // 3) Mode switching: under steady 30 A sag, ESR mode reports > Voltage mode SoC.
        engine.update_settings(enabled_settings(BatteryEstimatorMode::Voltage));
        let voltage_proj = run_100hz_const(&mut engine, &mut t_ms, 500, 3.85, 30.0, r_true);
        engine.update_settings(enabled_settings(BatteryEstimatorMode::Esr));
        let esr_proj = run_100hz_const(&mut engine, &mut t_ms, 50, 3.85, 30.0, r_true);
        assert_eq!(
            voltage_proj.selected_soc_source,
            BatteryEstimatedSocSource::VoltageCurve
        );
        assert_eq!(
            esr_proj.selected_soc_source,
            BatteryEstimatedSocSource::EsrCompensatedVoltage
        );
        assert!(
            esr_proj.selected_soc_percent.unwrap() > voltage_proj.selected_soc_percent.unwrap()
        );

        // 4) Rest -> sustained discharge -> rest teaches at least one OCV segment update.
        engine.update_settings(enabled_settings(BatteryEstimatorMode::Coulomb));
        let _ = run_100hz_const(&mut engine, &mut t_ms, 13_000, 4.10, 0.0, r_true);
        let mut discharged = 0.0;
        let q_usable = BatteryEstimatorChemistry::LiIon.usable_ah(10.0);
        let start_soc = BatteryEstimatorChemistry::LiIon
            .static_ocv_to_soc(4.10)
            .unwrap();
        let mut v_end_cell = 4.10;
        for _ in 0..40_000 {
            let dah = (30.0 * 0.01) / 3_600.0;
            discharged += dah;
            let true_soc = (start_soc - discharged / q_usable).clamp(0.10, 1.0);
            v_end_cell = BatteryEstimatorChemistry::LiIon
                .static_soc_to_v_cell(true_soc)
                .unwrap();
            let _ = step_100hz(&mut engine, &mut t_ms, 12.0 * v_end_cell, 30.0, r_true, dah);
        }
        proj = run_100hz_const(&mut engine, &mut t_ms, 13_000, v_end_cell, 0.0, r_true);
        assert!(proj.ocv_update_count >= 1, "expected OCV learner update");
        assert_eq!(
            proj.selected_soc_source,
            BatteryEstimatedSocSource::CoulombWithStaticOcv
        );

        // 5) External charger voltage ramp at 0 A pulls Coulomb SoC upward.
        let soc_before_charge = proj.coulomb_soc_percent.unwrap();
        let mut v_chg_cell = v_end_cell;
        for _ in 0..7_000 {
            v_chg_cell = (v_chg_cell + 0.005 * 0.01).min(4.18);
            proj = step_100hz(&mut engine, &mut t_ms, 12.0 * v_chg_cell, 0.0, r_true, 0.0);
        }
        assert!(
            proj.coulomb_soc_percent.unwrap() > soc_before_charge + 15,
            "expected charger ramp lift: {} -> {}",
            soc_before_charge,
            proj.coulomb_soc_percent.unwrap()
        );
        assert_eq!(proj.coulomb_anchor, BatterySocAnchorSource::ExternalCharge);
    }

    #[test]
    fn ble_5hz_jitter_gap_protection_and_steady_load_ocv() {
        let context = full_liion_context(0x4001, BatteryEsrFilterProfile::BleTelemetry);
        let mut engine =
            BatteryEstimatorEngine::new(context, enabled_settings(BatteryEstimatorMode::Coulomb))
                .unwrap();
        let mut rng = Lcg(0xBEEF_4242);
        let r_true = 0.090;
        let mut t_ms = 0_u64;
        let mut proj = *engine.last_projection();

        // Jittered ~5 Hz (150–250 ms) alternating 25 A / 0 A pulses for 80 s.
        while t_ms < 80_000 {
            let dt_ms = 150 + round_f64_to_u64(rng.next_u() * 100.0);
            t_ms += dt_ms;
            let amps = if (t_ms / 3_000).is_multiple_of(2) {
                25.0
            } else {
                0.0
            };
            proj = engine.step(BatteryEstimatorSample {
                monotonic_ms: t_ms,
                pack_voltage_mv: Some(round_f64_to_u32((12.0 * 4.10 - amps * r_true) * 1_000.0)),
                pack_current: Some(current_from_amps(amps)),
                reported_soc: None,
                temperature: Some(Temperature::from_millicelsius(22_000)),
                fault_active: false,
                hardware_delta_ah: None,
            });
        }
        let learned_before = proj.learned_esr_milliohms.unwrap();
        assert!(
            (75..=105).contains(&learned_before),
            "BLE learned {learned_before} mOhm"
        );
        let ah_before_gap = proj.coulomb_ah_remaining_milliamp_hours.unwrap();

        // 10 s disconnect gap with 30 A on reconnect must neither wipe ESR nor integrate Ah.
        engine.notify_disconnect();
        t_ms += 10_000;
        let after_gap = engine.step(BatteryEstimatorSample {
            monotonic_ms: t_ms,
            pack_voltage_mv: Some(round_f64_to_u32((12.0 * 4.10 - 30.0 * r_true) * 1_000.0)),
            pack_current: Some(current_from_amps(30.0)),
            reported_soc: None,
            temperature: Some(Temperature::from_millicelsius(22_000)),
            fault_active: false,
            hardware_delta_ah: None,
        });
        assert_eq!(after_gap.learned_esr_milliohms, Some(learned_before));
        assert_eq!(
            after_gap.coulomb_ah_remaining_milliamp_hours,
            Some(ah_before_gap)
        );

        // Steady 35 A discharge at jittered 5 Hz triggers ESR-compensated steady-load OCV learning
        // well within the 300 s ESR fit freshness window.
        let start_t_ms = t_ms;
        let q_usable = BatteryEstimatorChemistry::LiIon.usable_ah(10.0);
        let start_soc = BatteryEstimatorChemistry::LiIon
            .static_ocv_to_soc(4.10)
            .unwrap();
        let mut discharged = 0.0;
        while t_ms - start_t_ms < 240_000 {
            let dt_ms = 150 + round_f64_to_u64(rng.next_u() * 100.0);
            t_ms += dt_ms;
            #[allow(clippy::cast_precision_loss)]
            let step_seconds = (dt_ms as f64) * 1e-3;
            discharged += (35.0 * step_seconds) / 3_600.0;
            let true_soc = (start_soc - discharged / q_usable).clamp(0.10, 1.0);
            let v_ocv_cell = BatteryEstimatorChemistry::LiIon
                .static_soc_to_v_cell(true_soc)
                .unwrap();
            proj = engine.step(BatteryEstimatorSample {
                monotonic_ms: t_ms,
                pack_voltage_mv: Some(round_f64_to_u32(
                    (12.0 * v_ocv_cell - 35.0 * r_true) * 1_000.0,
                )),
                pack_current: Some(current_from_amps(35.0)),
                reported_soc: None,
                temperature: Some(Temperature::from_millicelsius(22_000)),
                fault_active: false,
                hardware_delta_ah: None,
            });
        }
        assert!(
            proj.ocv_update_count >= 1,
            "expected steady-load OCV update: flags={:?} r_sq={:?} fit_age_ms={:?} load_ah={:.3} load_stable_s={:.1}",
            proj.esr_status_flags,
            proj.esr_r_squared_permille,
            proj.esr_fit_age_ms,
            engine.ocv_collector.load_ah(),
            engine.ocv_collector.load_stable_s(),
        );
    }

    #[test]
    fn lipo_override_uses_distinct_window_and_usable_factor() {
        let context = full_liion_context(0x5001, BatteryEsrFilterProfile::BleTelemetry);
        let mut liion_engine =
            BatteryEstimatorEngine::new(context, enabled_settings(BatteryEstimatorMode::Coulomb))
                .unwrap();
        let lipo_settings = BatteryEstimatorSettings {
            chemistry_override: Some(BatteryEstimatorChemistry::LiPo),
            ..enabled_settings(BatteryEstimatorMode::Coulomb)
        };
        let mut lipo_engine = BatteryEstimatorEngine::new(context, lipo_settings).unwrap();

        assert!(liion_engine.anchor_full_charge());
        assert!(lipo_engine.anchor_full_charge());

        let sample_375 = BatteryEstimatorSample {
            monotonic_ms: 1_000,
            pack_voltage_mv: Some(12 * 3_750),
            pack_current: Some(BatteryCurrent::Zero),
            reported_soc: None,
            temperature: None,
            fault_active: false,
            hardware_delta_ah: Some(0.0),
        };
        let liion_proj = liion_engine.step(sample_375);
        let lipo_proj = lipo_engine.step(sample_375);
        assert_eq!(liion_proj.coulomb_ah_remaining_milliamp_hours, Some(8_500));
        assert_eq!(lipo_proj.coulomb_ah_remaining_milliamp_hours, Some(9_500));
        assert_eq!(lipo_proj.esr_voltage_soc_percent, Some(25));
        assert!(liion_proj.esr_voltage_soc_percent.unwrap() > 40);

        let mut lipo_low = BatteryEstimatorEngine::new(context, lipo_settings).unwrap();
        let low_proj = lipo_low.step(BatteryEstimatorSample {
            pack_voltage_mv: Some(12 * 3_300),
            ..sample_375
        });
        assert_eq!(low_proj.esr_voltage_soc_percent, Some(0));
    }

    #[test]
    fn pack_change_invalidation_and_persistence_roundtrip() {
        let ctx_a = full_liion_context(0xAAAA, BatteryEsrFilterProfile::HighRateLocal);
        let settings = enabled_settings(BatteryEstimatorMode::Coulomb);
        let mut engine = BatteryEstimatorEngine::new(ctx_a, settings).unwrap();
        assert!(engine.anchor_full_charge());

        for k in 0_u64..1_200 {
            let amps = if (k / 150) % 2 == 0 { 30.0 } else { 0.0 };
            engine.step(BatteryEstimatorSample {
                monotonic_ms: k * 10,
                pack_voltage_mv: Some(round_f64_to_u32((48.0 - amps * 0.08) * 1_000.0)),
                pack_current: Some(current_from_amps(amps)),
                reported_soc: None,
                temperature: None,
                fault_active: false,
                hardware_delta_ah: Some(if k == 0 { 0.0 } else { 1.0 / 1_199.0 }),
            });
        }
        let persisted = engine.export_persisted_state(50_000);
        assert_eq!(persisted.pack_fingerprint, 0xAAAA);
        assert!(persisted.esr.is_some());
        assert!(persisted.soc.is_some());

        // Matching fingerprint restores ESR and SoC cleanly.
        let mut restored = BatteryEstimatorEngine::new(ctx_a, settings).unwrap();
        assert_eq!(
            restored.restore_persisted_state(&persisted),
            BatteryEstimatorRestoreOutcome::Applied {
                esr_restored: true,
                ocv_restored: true,
                soc_restored: true,
            }
        );
        let rp = restored.step(BatteryEstimatorSample {
            monotonic_ms: 100,
            pack_voltage_mv: Some(48_000),
            pack_current: Some(BatteryCurrent::Zero),
            reported_soc: None,
            temperature: None,
            fault_active: false,
            hardware_delta_ah: Some(0.0),
        });
        assert_eq!(rp.coulomb_anchor, BatterySocAnchorSource::Persisted);
        let restored_esr = rp.learned_esr_milliohms.unwrap();
        assert!(
            (72..=88).contains(&restored_esr),
            "restored {restored_esr} mOhm"
        );

        // Mismatched fingerprint is rejected without mutating state.
        let ctx_b = full_liion_context(0xBBBB, BatteryEsrFilterProfile::HighRateLocal);
        let mut other = BatteryEstimatorEngine::new(ctx_b, settings).unwrap();
        assert_eq!(
            other.restore_persisted_state(&persisted),
            BatteryEstimatorRestoreOutcome::PackFingerprintMismatch {
                expected: 0xBBBB,
                found: 0xAAAA,
            }
        );
        assert_eq!(other.export_persisted_state(50_000).esr, None);
        assert_eq!(other.export_persisted_state(50_000).soc, None);

        // Switching pack fingerprint on an active engine wipes prior learned state.
        engine.update_context(ctx_b).unwrap();
        assert_eq!(engine.export_persisted_state(51_000).esr, None);
        assert_eq!(engine.export_persisted_state(51_000).soc, None);
    }

    #[test]
    fn safety_resistance_floor_and_override_validation() {
        // Actual ESR (60 mOhm) below baseline (100 mOhm) retains conservative baseline floor.
        let high_base = BatteryEstimatorPackContext {
            baseline_pack_resistance_milliohms: Some(100),
            ..full_liion_context(0x6001, BatteryEsrFilterProfile::HighRateLocal)
        };
        let mut low_esr_engine =
            BatteryEstimatorEngine::new(high_base, enabled_settings(BatteryEstimatorMode::Esr))
                .unwrap();
        let mut proj = *low_esr_engine.last_projection();
        for k in 0_u64..1_200 {
            let amps = if (k / 150) % 2 == 0 { 30.0 } else { 0.0 };
            proj = low_esr_engine.step(BatteryEstimatorSample {
                monotonic_ms: k * 10,
                pack_voltage_mv: Some(round_f64_to_u32((48.0 - amps * 0.06) * 1_000.0)),
                pack_current: Some(current_from_amps(amps)),
                reported_soc: None,
                temperature: Some(Temperature::from_millicelsius(25_000)),
                fault_active: false,
                hardware_delta_ah: None,
            });
        }
        assert_eq!(proj.safety_effective_resistance_milliohms, Some(100));
        assert_eq!(
            proj.safety_resistance_provenance,
            ResistanceProvenance::ConservativeBaselineFloor
        );

        // Actual ESR (90 mOhm) above baseline (50 mOhm) adopts learned resistance.
        let low_base = BatteryEstimatorPackContext {
            baseline_pack_resistance_milliohms: Some(50),
            ..full_liion_context(0x6002, BatteryEsrFilterProfile::HighRateLocal)
        };
        let mut high_esr_engine =
            BatteryEstimatorEngine::new(low_base, enabled_settings(BatteryEstimatorMode::Esr))
                .unwrap();
        for k in 0_u64..1_200 {
            let amps = if (k / 150) % 2 == 0 { 30.0 } else { 0.0 };
            proj = high_esr_engine.step(BatteryEstimatorSample {
                monotonic_ms: k * 10,
                pack_voltage_mv: Some(round_f64_to_u32((48.0 - amps * 0.09) * 1_000.0)),
                pack_current: Some(current_from_amps(amps)),
                reported_soc: None,
                temperature: Some(Temperature::from_millicelsius(25_000)),
                fault_active: false,
                hardware_delta_ah: None,
            });
        }
        assert!(proj.safety_effective_resistance_milliohms.unwrap() > 75);
        assert_eq!(
            proj.safety_resistance_provenance,
            ResistanceProvenance::Learned
        );

        // Zero manual ESR override is rejected; positive override activates compensation.
        let zero_override = BatteryEstimatorSettings {
            esr_override_milliohms: Some(0),
            ..enabled_settings(BatteryEstimatorMode::Esr)
        };
        assert_eq!(zero_override.validated_esr_override_ohm(), None);
        let mut ov_engine = BatteryEstimatorEngine::new(low_base, zero_override).unwrap();
        let p0 = ov_engine.step(BatteryEstimatorSample {
            monotonic_ms: 0,
            pack_voltage_mv: Some(45_000),
            pack_current: Some(current_from_amps(20.0)),
            reported_soc: None,
            temperature: None,
            fault_active: false,
            hardware_delta_ah: None,
        });
        assert!(!p0.esr_status_flags.is_override());

        ov_engine.update_settings(BatteryEstimatorSettings {
            esr_override_milliohms: Some(120),
            ..enabled_settings(BatteryEstimatorMode::Esr)
        });
        let p1 = ov_engine.step(BatteryEstimatorSample {
            monotonic_ms: 10,
            pack_voltage_mv: Some(45_000),
            pack_current: Some(current_from_amps(20.0)),
            reported_soc: None,
            temperature: None,
            fault_active: false,
            hardware_delta_ah: None,
        });
        assert!(p1.esr_status_flags.is_override());
        assert_eq!(p1.compensated_voltage_mv, Some(47_400));
    }

    #[test]
    fn reset_and_reconfigure_clear_projection_fields() {
        let mut engine = BatteryEstimatorEngine::new(
            full_liion_context(0x7001, BatteryEsrFilterProfile::HighRateLocal),
            enabled_settings(BatteryEstimatorMode::Coulomb),
        )
        .unwrap();
        let sample = BatteryEstimatorSample {
            monotonic_ms: 10,
            pack_voltage_mv: Some(48_000),
            pack_current: Some(BatteryCurrent::Zero),
            reported_soc: Some(BatteryLevel::from_percent(82)),
            temperature: None,
            fault_active: false,
            hardware_delta_ah: None,
        };
        let proj = engine.step(sample);
        assert_eq!(proj.observed_voltage_mv, Some(48_000));
        assert_eq!(proj.reported_soc_percent, Some(82));

        engine.reset();
        let after_reset = *engine.last_projection();
        assert!(after_reset.active);
        assert_eq!(after_reset.observed_voltage_mv, None);
        assert_eq!(after_reset.reported_soc_percent, None);
        assert_eq!(after_reset.selected_soc_percent, None);
        assert_eq!(
            after_reset.selected_soc_source,
            BatteryEstimatedSocSource::Unavailable
        );

        let _ = engine.step(BatteryEstimatorSample {
            monotonic_ms: 20,
            pack_voltage_mv: Some(47_000),
            reported_soc: Some(BatteryLevel::from_percent(75)),
            ..sample
        });
        engine
            .update_context(full_liion_context(
                0x7002,
                BatteryEsrFilterProfile::HighRateLocal,
            ))
            .unwrap();
        let after_swap = *engine.last_projection();
        assert!(after_swap.active);
        assert_eq!(after_swap.observed_voltage_mv, None);
        assert_eq!(after_swap.reported_soc_percent, None);
        assert_eq!(
            after_swap.selected_soc_source,
            BatteryEstimatedSocSource::Unavailable
        );
    }

    #[test]
    fn restore_persisted_state_ignores_invalid_esr_snapshot() {
        let mut engine = BatteryEstimatorEngine::new(
            full_liion_context(0x7003, BatteryEsrFilterProfile::HighRateLocal),
            enabled_settings(BatteryEstimatorMode::Esr),
        )
        .unwrap();
        let mut t_ms = 0_u64;
        for _ in 0..4 {
            let _ = run_100hz_const(&mut engine, &mut t_ms, 150, 4.10, 30.0, 0.080);
            let _ = run_100hz_const(&mut engine, &mut t_ms, 150, 4.10, -20.0, 0.080);
        }
        let valid_esr = engine.export_persisted_state(t_ms).esr.unwrap();
        assert!(valid_esr.valid);

        let mut invalid_esr = valid_esr;
        invalid_esr.valid = false;
        let persisted = BatteryEstimatorPersistedState {
            pack_fingerprint: 0x7003,
            updated_at_ms: 0,
            esr: Some(invalid_esr),
            ocv: None,
            soc: None,
        };
        assert_eq!(
            engine.restore_persisted_state(&persisted),
            BatteryEstimatorRestoreOutcome::Applied {
                esr_restored: false,
                ocv_restored: false,
                soc_restored: false,
            }
        );
        assert_eq!(
            engine.export_persisted_state(t_ms + 10).esr,
            Some(valid_esr)
        );
    }

    #[test]
    fn disconnect_gap_and_voltage_dropout_clear_stale_voltage_soc() {
        let mut engine = BatteryEstimatorEngine::new(
            full_liion_context(0x7004, BatteryEsrFilterProfile::HighRateLocal),
            enabled_settings(BatteryEstimatorMode::Esr),
        )
        .unwrap();
        let p_initial = engine.step(BatteryEstimatorSample {
            monotonic_ms: 0,
            pack_voltage_mv: Some(48_000),
            pack_current: Some(BatteryCurrent::Zero),
            reported_soc: None,
            temperature: None,
            fault_active: false,
            hardware_delta_ah: None,
        });
        assert!(p_initial.esr_voltage_soc_percent.is_some());

        let p_dropout = engine.step(BatteryEstimatorSample {
            monotonic_ms: 10,
            pack_voltage_mv: None,
            pack_current: Some(BatteryCurrent::Zero),
            reported_soc: None,
            temperature: None,
            fault_active: false,
            hardware_delta_ah: None,
        });
        assert_eq!(p_dropout.observed_voltage_mv, None);
        assert_eq!(p_dropout.esr_voltage_soc_percent, None);
        assert_eq!(p_dropout.selected_soc_percent, None);
        assert_eq!(
            p_dropout.selected_soc_source,
            BatteryEstimatedSocSource::Unavailable
        );

        let mut voltage_mode = BatteryEstimatorEngine::new(
            full_liion_context(0x7004, BatteryEsrFilterProfile::HighRateLocal),
            enabled_settings(BatteryEstimatorMode::Voltage),
        )
        .unwrap();
        let _ = voltage_mode.step(BatteryEstimatorSample {
            monotonic_ms: 0,
            pack_voltage_mv: Some(48_000),
            pack_current: Some(BatteryCurrent::Zero),
            reported_soc: None,
            temperature: None,
            fault_active: false,
            hardware_delta_ah: None,
        });
        let p_raw_dropout = voltage_mode.step(BatteryEstimatorSample {
            monotonic_ms: 10,
            pack_voltage_mv: None,
            pack_current: Some(BatteryCurrent::Zero),
            reported_soc: None,
            temperature: None,
            fault_active: false,
            hardware_delta_ah: None,
        });
        assert_eq!(p_raw_dropout.selected_soc_percent, None);
        assert_eq!(
            p_raw_dropout.selected_soc_source,
            BatteryEstimatedSocSource::Unavailable
        );

        engine.notify_disconnect();
        assert!(engine.display_voltage_volts.abs() < 1e-12);
        assert!(engine.raw_voltage_filt_volts.abs() < 1e-12);
        assert_eq!(engine.last_monotonic_ms, None);

        let _ = engine.step(BatteryEstimatorSample {
            monotonic_ms: 100,
            pack_voltage_mv: Some(42_000),
            pack_current: Some(BatteryCurrent::Zero),
            reported_soc: None,
            temperature: None,
            fault_active: false,
            hardware_delta_ah: None,
        });
        assert!((engine.display_voltage_volts - 42.0).abs() < 0.01);

        let gap_ms = round_f64_to_u64((engine.soc.max_gap_s() + 5.0) * 1_000.0);
        let _ = engine.step(BatteryEstimatorSample {
            monotonic_ms: 100 + gap_ms,
            pack_voltage_mv: Some(48_000),
            pack_current: Some(BatteryCurrent::Zero),
            reported_soc: None,
            temperature: None,
            fault_active: false,
            hardware_delta_ah: None,
        });
        assert!((engine.display_voltage_volts - 48.0).abs() < 0.01);
    }

    #[test]
    fn duplicate_timestamp_skips_step_and_restored_esr_ages_by_wall_time() {
        let mut engine = BatteryEstimatorEngine::new(
            full_liion_context(0x7005, BatteryEsrFilterProfile::HighRateLocal),
            enabled_settings(BatteryEstimatorMode::Esr),
        )
        .unwrap();
        let mut t_ms = 0_u64;
        for _ in 0..4 {
            let _ = run_100hz_const(&mut engine, &mut t_ms, 150, 4.10, 30.0, 0.080);
            let _ = run_100hz_const(&mut engine, &mut t_ms, 150, 4.10, -20.0, 0.080);
        }
        let before = *engine.last_projection();
        let dup = engine.step(BatteryEstimatorSample {
            monotonic_ms: t_ms - 10,
            pack_voltage_mv: Some(45_000),
            pack_current: Some(BatteryCurrent::current_out(10_000)),
            reported_soc: None,
            temperature: None,
            fault_active: false,
            hardware_delta_ah: None,
        });
        assert_eq!(dup, before);

        let saved = engine.export_persisted_state(100_000);
        assert!(saved.esr.unwrap().fit_age_ms < BATTERY_ESTIMATOR_OCV_MAX_ESR_FIT_AGE_MS);
        let mut restored = BatteryEstimatorEngine::new(
            full_liion_context(0x7005, BatteryEsrFilterProfile::HighRateLocal),
            enabled_settings(BatteryEstimatorMode::Esr),
        )
        .unwrap();
        let outcome = restored.restore_persisted_state_at(&saved, Some(100_000 + 360_000));
        assert!(outcome.any_restored());
        assert!(
            restored
                .export_persisted_state(460_000)
                .esr
                .unwrap()
                .fit_age_ms
                >= BATTERY_ESTIMATOR_OCV_MAX_ESR_FIT_AGE_MS
        );
    }

    #[test]
    fn display_voltage_smoothing_is_rate_independent() {
        let mut fast = BatteryEstimatorEngine::new(
            full_liion_context(0x7006, BatteryEsrFilterProfile::HighRateLocal),
            enabled_settings(BatteryEstimatorMode::Esr),
        )
        .unwrap();
        let mut slow = BatteryEstimatorEngine::new(
            full_liion_context(0x7006, BatteryEsrFilterProfile::HighRateLocal),
            enabled_settings(BatteryEstimatorMode::Esr),
        )
        .unwrap();
        let seed = |v_mv| BatteryEstimatorSample {
            monotonic_ms: 0,
            pack_voltage_mv: Some(v_mv),
            pack_current: Some(BatteryCurrent::Zero),
            reported_soc: None,
            temperature: None,
            fault_active: false,
            hardware_delta_ah: None,
        };
        let _ = fast.step(seed(48_000));
        let _ = slow.step(seed(48_000));

        // After 1.0 s at 44 V, 20 Hz and 2 Hz must land at nearly the same smoothed voltage.
        for i in 1..=20_u64 {
            let _ = fast.step(BatteryEstimatorSample {
                monotonic_ms: i * 50,
                ..seed(44_000)
            });
        }
        for i in 1..=2_u64 {
            let _ = slow.step(BatteryEstimatorSample {
                monotonic_ms: i * 500,
                ..seed(44_000)
            });
        }
        assert!(
            (fast.display_voltage_volts - slow.display_voltage_volts).abs() < 0.05,
            "fast={} slow={}",
            fast.display_voltage_volts,
            slow.display_voltage_volts
        );
    }

    #[test]
    fn update_context_deactivation_calls_notify_disconnect() {
        let mut engine = BatteryEstimatorEngine::new(
            full_liion_context(0x7005, BatteryEsrFilterProfile::HighRateLocal),
            enabled_settings(BatteryEstimatorMode::Esr),
        )
        .unwrap();
        let _ = engine.step(BatteryEstimatorSample {
            monotonic_ms: 100,
            pack_voltage_mv: Some(48_000),
            pack_current: Some(BatteryCurrent::Zero),
            reported_soc: None,
            temperature: None,
            fault_active: false,
            hardware_delta_ah: None,
        });
        assert_eq!(engine.last_monotonic_ms, Some(100));
        assert!(engine.display_voltage_volts > 0.0);

        engine
            .update_context(BatteryEstimatorPackContext {
                device_reports_signed_battery_current: false,
                ..full_liion_context(0x7005, BatteryEsrFilterProfile::HighRateLocal)
            })
            .unwrap();
        assert!(!engine.is_active());
        assert_eq!(engine.last_monotonic_ms, None);
        assert!(engine.display_voltage_volts.abs() < 1e-12);
        assert!(engine.raw_voltage_filt_volts.abs() < 1e-12);
    }
}
