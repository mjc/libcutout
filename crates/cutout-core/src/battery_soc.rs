//! Hybrid Coulomb state-of-charge and energy integrator.
//!
//! Ported from VESC `batt_soc.{h,c}` with Kahan compensated charge and energy integration,
//! telemetry-gap protection, explicit full-charge anchoring, and checked snapshot persistence.

use crate::battery_ocv::{BatteryEstimatorChemistry, BatteryOcvCurve, rated_ah_to_milli_ah};
use crate::quantities::BatteryLevel;
use thiserror::Error;

/// Minimum boot voltage settling duration before seeding `SoC` at low current (s).
pub const BATTERY_SOC_BOOT_SETTLE_S: f64 = 1.5;

/// Absolute pack current threshold separating idle rest from active load/charge (A).
pub const BATTERY_SOC_REST_CURRENT_THRESH_A: f64 = 0.5;

/// Maximum filtered cell-voltage slope allowed for rest drift OCV blending (V/cell/s).
pub const BATTERY_SOC_REST_DVDT_THRESH_V_CELL_S: f64 = 0.000_5;

/// Continuous idle dwell before blending drifted `SoC` toward rested OCV (s).
pub const BATTERY_SOC_REST_DWELL_S: f64 = 12.0;

/// Continuous idle dwell before transitioning to the faster rested OCV blend (s).
pub const BATTERY_SOC_REST_SNAP_DWELL_S: f64 = 60.0;

/// First-order cell-voltage low-pass time constant used for rest/charger detection (s).
pub const BATTERY_SOC_REST_VFILT_TAU_S: f64 = 2.0;

/// Exponential blend time constant for rest drift OCV correction (s).
pub const BATTERY_SOC_REST_BLEND_TAU_S: f64 = 30.0;

/// Faster exponential blend time constant after [`BATTERY_SOC_REST_SNAP_DWELL_S`] without
/// discarding the Coulomb count on a single unrelaxed voltage reading (s).
pub const BATTERY_SOC_REST_LATE_BLEND_TAU_S: f64 = 15.0;

/// Lower bound of the suppressed `LiFePO4` flat voltage plateau (V/cell).
pub const BATTERY_SOC_LIFEPO4_PLAT_LOW_V: f64 = 3.10;

/// Upper bound of the suppressed `LiFePO4` flat voltage plateau (V/cell).
pub const BATTERY_SOC_LIFEPO4_PLAT_HIGH_V: f64 = 3.40;

/// Minimum `SoC` lead required for external-charger voltage ramp detection.
pub const BATTERY_SOC_EXT_CHARGE_SOC_MARGIN: f64 = 0.03;

/// Minimum positive windowed cell-voltage slope required for external-charger detection
/// (V/cell/s, `0.36 V/cell/h`).
pub const BATTERY_SOC_EXT_CHARGE_DVDT_V_CELL_S: f64 = 0.000_1;

/// Continuous dwell and epoch window required before blending upward during external charging (s).
pub const BATTERY_SOC_EXT_CHARGE_DWELL_S: f64 = 5.0;

/// Exponential blend time constant during external-charger detection (s).
pub const BATTERY_SOC_EXT_CHARGE_TAU_S: f64 = 10.0;

/// Age after which a persisted `SoC` anchor uses a tighter rest-OCV plausibility threshold (ms).
pub const BATTERY_SOC_PERSISTED_MAX_AGE_MS: u64 = 6 * 3_600 * 1_000;

/// Maximum age accepted when restoring a persisted `SoC` anchor (ms).
pub const BATTERY_SOC_PERSISTED_EXPIRE_MS: u64 = 24 * 3_600 * 1_000;

/// Rest-OCV disagreement threshold that re-bootstraps a fresh persisted `SoC` anchor.
pub const BATTERY_SOC_PERSISTED_OCV_DISAGREE_THRESH: f64 = 0.15;

/// Tighter rest-OCV disagreement threshold for persisted anchors older than
/// [`BATTERY_SOC_PERSISTED_MAX_AGE_MS`] or with uncertain wall-clock ordering.
pub const BATTERY_SOC_PERSISTED_AGED_OCV_DISAGREE_THRESH: f64 = 0.08;

/// Default maximum telemetry interval accepted without treating the sample as a gap (s).
pub const BATTERY_SOC_DEFAULT_MAX_GAP_S: f64 = 5.0;

/// First-order low-pass filter gain matching VESC `batt_soc_lp_alpha`.
pub(crate) fn lp_alpha(tau_s: f64, dt_s: f64) -> f64 {
    if !tau_s.is_finite() || tau_s <= 0.0 || !dt_s.is_finite() || dt_s <= 0.0 {
        return 0.0;
    }
    let x = dt_s / tau_s;
    if x >= 10.0 { 1.0 } else { 1.0 - (-x).exp() }
}

/// Advances a first-order filtered cell voltage and slope estimate, returning raw `dv/dt`.
pub(crate) fn v_filt_step(
    v_filt: &mut f64,
    dv_dt: &mut f64,
    valid: &mut bool,
    v_cell: f64,
    tau_s: f64,
    dt_s: f64,
) -> f64 {
    if !dt_s.is_finite() || dt_s <= 0.0 {
        return 0.0;
    }
    if !v_cell.is_finite() || v_cell <= 0.0 {
        *valid = false;
        return 0.0;
    }
    if !*valid {
        *v_filt = v_cell;
        *dv_dt = 0.0;
        *valid = true;
        return 0.0;
    }
    let prev = *v_filt;
    let alpha = lp_alpha(tau_s, dt_s);
    let raw_dvdt = (v_cell - prev) / dt_s;
    *v_filt += alpha * (v_cell - prev);
    let slope = (*v_filt - prev) / dt_s;
    *dv_dt += alpha * (slope - *dv_dt);
    raw_dvdt
}

/// Chemistry-dependent hybrid `SoC` estimation policy.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum BatterySocPolicy {
    /// Chemistry is unknown or unsupported.
    #[default]
    Unsupported,
    /// Instantaneous voltage lookup only; Coulomb integration is disabled.
    VoltageOnly,
    /// Full Coulomb integration with idle rest and external-charger OCV fusion.
    FullHybrid,
    /// Coulomb integration with OCV fusion suppressed inside the flat `LiFePO4` plateau.
    KneeOnly,
}

impl BatterySocPolicy {
    /// Returns the stable serialized identifier for this policy.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Unsupported => "unsupported",
            Self::VoltageOnly => "voltage_only",
            Self::FullHybrid => "full_hybrid",
            Self::KneeOnly => "knee_only",
        }
    }

    /// Returns whether this policy runs Coulomb integration.
    #[must_use]
    pub const fn uses_coulomb_integration(self) -> bool {
        match self {
            Self::FullHybrid | Self::KneeOnly => true,
            Self::Unsupported | Self::VoltageOnly => false,
        }
    }
}

/// Provenance describing how the estimator's current `SoC` anchor was established.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum BatterySocAnchorSource {
    /// No anchor has been established yet.
    #[default]
    Unanchored,
    /// Seeded from initial boot voltage after settling or first active load.
    BootOcv,
    /// Corrected toward relaxed OCV after an idle rest dwell.
    RestedOcv,
    /// Blended upward after detecting an external charger voltage ramp at zero controller current.
    ExternalCharge,
    /// Explicitly anchored at 100% after a verified full-charge event.
    FullCharge,
    /// Restored from a validated persisted snapshot.
    Persisted,
}

impl BatterySocAnchorSource {
    /// Returns the stable serialized identifier for this anchor source.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Unanchored => "unanchored",
            Self::BootOcv => "boot_ocv",
            Self::RestedOcv => "rested_ocv",
            Self::ExternalCharge => "external_charge",
            Self::FullCharge => "full_charge",
            Self::Persisted => "persisted",
        }
    }

    /// Parses an anchor source identifier previously emitted by [`Self::as_str`].
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim() {
            "unanchored" => Some(Self::Unanchored),
            "boot_ocv" => Some(Self::BootOcv),
            "rested_ocv" => Some(Self::RestedOcv),
            "external_charge" => Some(Self::ExternalCharge),
            "full_charge" => Some(Self::FullCharge),
            "persisted" => Some(Self::Persisted),
            _ => None,
        }
    }
}

/// Reason why a [`BatterySocProjection`] could not produce a fresh `SoC` estimate.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum BatterySocUnavailableReason {
    /// The configured chemistry does not support estimation.
    UnsupportedChemistry,
    /// Series cell count is zero.
    InvalidCells,
    /// Rated capacity is missing, non-finite, or non-positive.
    MissingCapacity,
    /// Initial boot voltage settling window has not elapsed yet.
    SettlingAtBoot,
    /// Pack voltage is missing, non-finite, or non-positive.
    InvalidVoltage,
    /// Telemetry delta time is non-positive, non-finite, or exceeded `max_gap_s`.
    StaleOrGap,
}

impl BatterySocUnavailableReason {
    /// Returns the stable serialized identifier for this reason.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::UnsupportedChemistry => "unsupported_chemistry",
            Self::InvalidCells => "invalid_cells",
            Self::MissingCapacity => "missing_capacity",
            Self::SettlingAtBoot => "settling_at_boot",
            Self::InvalidVoltage => "invalid_voltage",
            Self::StaleOrGap => "stale_or_gap",
        }
    }
}

/// Validation failure returned when restoring a [`BatterySocEstimator`] from a snapshot.
#[derive(Clone, Copy, Debug, Error, Eq, PartialEq)]
pub enum BatterySocSnapshotError {
    /// Expected pack configuration does not support Coulomb `SoC` persistence.
    #[error("battery pack does not support Coulomb SoC persistence")]
    UnsupportedPack,
    /// Snapshot chemistry does not match the expected pack chemistry.
    #[error("SoC snapshot chemistry mismatch")]
    ChemistryMismatch,
    /// Snapshot series cell count does not match the expected pack.
    #[error("SoC snapshot series cell count mismatch")]
    CellsMismatch,
    /// Snapshot rated capacity does not match the expected pack.
    #[error("SoC snapshot rated capacity mismatch")]
    CapacityMismatch,
    /// Snapshot permille `SoC` is outside `0..=1000`.
    #[error("SoC snapshot permille value out of range")]
    InvalidSoc,
    /// Snapshot remaining amp-hours exceed the pack's usable capacity.
    #[error("SoC snapshot remaining capacity out of range")]
    InvalidRemainingCapacity,
    /// Snapshot anchor source cannot be restored.
    #[error("SoC snapshot anchor source is invalid")]
    InvalidAnchorSource,
    /// Snapshot is older than [`BATTERY_SOC_PERSISTED_EXPIRE_MS`] and must re-bootstrap from OCV.
    #[error("SoC snapshot is too old to restore")]
    StaleSnapshot,
}

/// Plain persistence record for SQLite storage of a [`BatterySocEstimator`] anchor.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BatterySocSnapshot {
    /// Pack battery chemistry.
    pub chemistry: BatteryEstimatorChemistry,
    /// Pack series cell count.
    pub cells: u8,
    /// Rated pack capacity in milliamp-hours.
    pub rated_ah_milliamp_hours: u32,
    /// State of charge in permille (`0..=1000`).
    pub soc_permille: u16,
    /// Remaining usable charge in microamp-hours.
    pub ah_remaining_microamp_hours: u64,
    /// Provenance of the persisted anchor.
    pub anchor_source: BatterySocAnchorSource,
    /// Total valid observation duration in milliseconds.
    pub observation_duration_ms: u64,
    /// Host wall-clock timestamp when this snapshot was captured (ms).
    pub updated_at_ms: u64,
}

/// One telemetry sample supplied to [`BatterySocEstimator::step`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BatterySocSample {
    /// Battery chemistry for the active pack.
    pub chemistry: BatteryEstimatorChemistry,
    /// Series cell count for the active pack.
    pub cells: u8,
    /// Rated pack capacity in amp-hours.
    pub rated_ah: f64,
    /// Measured pack voltage in volts.
    pub v_in: f64,
    /// Total battery current in amps (positive = discharge, negative = charge/regen).
    pub i_batt_tot: f64,
    /// Optional net discharged amp-hours for this step (positive = discharge, negative = charge/regen).
    ///
    /// When `None`, the estimator integrates `i_batt_tot * dt_s / 3600.0` if `i_batt_tot` is finite.
    pub delta_ah_net: Option<f64>,
    /// Elapsed time since the previous sample in seconds.
    pub dt_s: f64,
}

/// Typed output produced by [`BatterySocEstimator::step`] and [`BatterySocEstimator::projection`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BatterySocProjection {
    /// Estimated state of charge as a normalized fraction in `0.0..=1.0`.
    pub soc_fraction: Option<f64>,
    /// Estimated state of charge rounded to a whole percent in `0..=100`.
    pub soc_percent: Option<u8>,
    /// Estimated remaining usable charge in amp-hours.
    pub ah_remaining: Option<f64>,
    /// Estimated remaining usable energy in watt-hours.
    pub wh_remaining: Option<f64>,
    /// Total usable pack energy in watt-hours.
    pub wh_total: Option<f64>,
    /// Cumulative net discharged amp-hours observed in this session (negative = net charged).
    pub session_ah_net: f64,
    /// Cumulative net discharged watt-hours observed in this session (negative = net charged).
    pub session_wh_net: f64,
    /// Provenance of the active `SoC` anchor.
    pub anchor_source: BatterySocAnchorSource,
    /// Estimation policy selected for the active chemistry.
    pub policy: BatterySocPolicy,
    /// Whether an active learned [`BatteryOcvCurve`] was used for conversion.
    pub using_learned_ocv: bool,
    /// Total valid observation duration in seconds.
    pub observation_duration_s: f64,
    /// Reason why `SoC` is unavailable or held stale, when applicable.
    pub unavailable_reason: Option<BatterySocUnavailableReason>,
}

impl BatterySocProjection {
    /// Converts `soc_percent` into a [`BatteryLevel`] when available.
    #[must_use]
    pub fn battery_level(&self) -> Option<BatteryLevel> {
        self.soc_percent.map(BatteryLevel::from_percent)
    }
}

/// Computes nominal total usable pack energy in watt-hours, matching VESC `batt_soc_pack_wh_tot`.
#[must_use]
pub fn battery_pack_wh_total(
    chemistry: BatteryEstimatorChemistry,
    cells: u8,
    rated_ah: f64,
) -> f64 {
    if cells == 0 || !rated_ah.is_finite() || rated_ah <= 0.0 {
        return 0.0;
    }
    let (Some(v_low), Some((_, v_high))) = (
        chemistry.min_energy_cell_voltage(),
        chemistry.ocv_voltage_window(),
    ) else {
        return 0.0;
    };
    let avg_v = f64::midpoint(v_low, v_high) * f64::from(cells);
    chemistry.usable_ah(rated_ah) * avg_v
}

/// Estimates remaining pack energy in watt-hours using trapezoidal midpoint voltage.
///
/// Matches VESC `batt_soc_level_from_soc` using 12-step bisection for nonlinear chemistries.
#[must_use]
pub fn battery_wh_remaining_from_soc(
    chemistry: BatteryEstimatorChemistry,
    cells: u8,
    rated_ah: f64,
    soc: f64,
    ah_left: f64,
) -> f64 {
    if !soc.is_finite() || !ah_left.is_finite() || ah_left <= 0.0 {
        return 0.0;
    }
    let Some(v_cell) = chemistry.static_soc_to_v_cell(soc) else {
        return 0.0;
    };
    let v_pack = v_cell * f64::from(cells);
    pack_wh_from_pack_voltage(chemistry, cells, rated_ah, ah_left, v_pack)
}

fn pack_wh_from_pack_voltage(
    chemistry: BatteryEstimatorChemistry,
    cells: u8,
    rated_ah: f64,
    ah_left: f64,
    v_pack: f64,
) -> f64 {
    let wh_tot = battery_pack_wh_total(chemistry, cells, rated_ah);
    let Some(v_min) = chemistry.min_energy_cell_voltage() else {
        return 0.0;
    };
    if wh_tot <= 0.0 || !v_pack.is_finite() {
        return 0.0;
    }
    let avg_v = f64::midpoint(v_min * f64::from(cells), v_pack);
    (ah_left * avg_v).clamp(0.0, wh_tot)
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn round_soc_percent(soc: f64) -> u8 {
    if !soc.is_finite() {
        return 0;
    }
    (soc.clamp(0.0, 1.0) * 100.0).round() as u8
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn round_f64_to_u16(value: f64) -> u16 {
    if !value.is_finite() || value <= 0.0 {
        return 0;
    }
    value.round().clamp(0.0, f64::from(u16::MAX)) as u16
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn round_f64_to_u64(value: f64) -> u64 {
    // 2^53 is the largest contiguous exact integer representable in f64 (~9e9 Ah in microamp-hours).
    const MAX_EXACT_U64_F64: f64 = 9_007_199_254_740_992.0;
    if !value.is_finite() || value <= 0.0 {
        return 0;
    }
    value.round().clamp(0.0, MAX_EXACT_U64_F64) as u64
}

fn kahan_add(sum: &mut f64, comp: &mut f64, delta: f64) {
    let y = delta - *comp;
    let t = *sum + y;
    *comp = (t - *sum) - y;
    *sum = t;
}

fn ocv_to_soc_for_curve(
    curve: Option<&BatteryOcvCurve>,
    chemistry: BatteryEstimatorChemistry,
    cells: u8,
    v_cell: f64,
) -> f64 {
    if let Some(curve) = curve
        && let Some(eval) = curve.eval_v(chemistry, cells, v_cell)
    {
        return eval.ah_soc;
    }
    chemistry.static_ocv_to_soc(v_cell).unwrap_or(0.0)
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum ExtChargeWindow {
    #[default]
    Inactive,
    FirstEpoch {
        start_v: f64,
        elapsed_s: f64,
    },
    Rolling {
        prev_start_v: f64,
        prev_s: f64,
        cur_start_v: f64,
        cur_s: f64,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum PersistedAnchorCheck {
    #[default]
    None,
    Pending {
        age_ms: Option<u64>,
        clock_uncertain: bool,
    },
}

/// Allocation-free hybrid Coulomb `SoC` and synchronized energy integrator.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BatterySocEstimator {
    ah_left: f64,
    ah_comp: f64,
    ah_usable: f64,
    rated_ah: f64,
    soc: f64,
    session_ah_net: f64,
    session_ah_comp: f64,
    wh_consumed: f64,
    wh_consumed_comp: f64,
    wh_regenerated: f64,
    wh_regenerated_comp: f64,
    boot_settle_s: f64,
    rest_time_s: f64,
    charge_time_s: f64,
    ext_chg_window: ExtChargeWindow,
    observation_duration_s: f64,
    v_cell_filt: f64,
    dv_cell_dt: f64,
    max_gap_s: f64,
    persisted_check: PersistedAnchorCheck,
    cells: u8,
    chemistry: BatteryEstimatorChemistry,
    anchor_source: BatterySocAnchorSource,
    v_filt_valid: bool,
    anchored: bool,
}

impl Default for BatterySocEstimator {
    fn default() -> Self {
        Self::new()
    }
}

impl BatterySocEstimator {
    /// Creates an unanchored estimator using [`BATTERY_SOC_DEFAULT_MAX_GAP_S`].
    #[must_use]
    pub const fn new() -> Self {
        Self {
            ah_left: 0.0,
            ah_comp: 0.0,
            ah_usable: 0.0,
            rated_ah: 0.0,
            soc: 0.0,
            session_ah_net: 0.0,
            session_ah_comp: 0.0,
            wh_consumed: 0.0,
            wh_consumed_comp: 0.0,
            wh_regenerated: 0.0,
            wh_regenerated_comp: 0.0,
            boot_settle_s: 0.0,
            rest_time_s: 0.0,
            charge_time_s: 0.0,
            ext_chg_window: ExtChargeWindow::Inactive,
            observation_duration_s: 0.0,
            v_cell_filt: 0.0,
            dv_cell_dt: 0.0,
            max_gap_s: BATTERY_SOC_DEFAULT_MAX_GAP_S,
            persisted_check: PersistedAnchorCheck::None,
            cells: 0,
            chemistry: BatteryEstimatorChemistry::Unknown,
            anchor_source: BatterySocAnchorSource::Unanchored,
            v_filt_valid: false,
            anchored: false,
        }
    }

    /// Creates an unanchored estimator with a custom maximum telemetry gap duration in seconds.
    #[must_use]
    pub fn with_max_gap_s(max_gap_s: f64) -> Self {
        let mut estimator = Self::new();
        if max_gap_s.is_finite() && max_gap_s > 0.0 {
            estimator.max_gap_s = max_gap_s;
        }
        estimator
    }

    /// Returns the configured maximum accepted sample interval in seconds.
    #[must_use]
    pub const fn max_gap_s(&self) -> f64 {
        self.max_gap_s
    }

    /// Returns whether the estimator currently holds a valid anchored `SoC` state.
    #[must_use]
    pub const fn is_anchored(&self) -> bool {
        self.anchored
    }

    /// Returns cumulative energy discharged during the session in watt-hours.
    #[must_use]
    pub const fn wh_consumed(&self) -> f64 {
        self.wh_consumed
    }

    /// Returns cumulative energy returned via regeneration or charging during the session in Wh.
    #[must_use]
    pub const fn wh_regenerated(&self) -> f64 {
        self.wh_regenerated
    }

    /// Resets all estimator state while preserving `max_gap_s`.
    pub fn reset(&mut self) {
        let max_gap_s = self.max_gap_s;
        *self = Self::new();
        self.max_gap_s = max_gap_s;
    }

    /// Explicitly sets normalized `SoC` (`0.0..=1.0`) and updates the anchor provenance.
    ///
    /// Returns `false` if `soc` is non-finite or no valid pack capacity has been established.
    pub fn set_soc(&mut self, soc: f64, anchor_source: BatterySocAnchorSource) -> bool {
        if !soc.is_finite() || self.ah_usable <= 0.0 {
            return false;
        }
        let soc = soc.clamp(0.0, 1.0);
        self.soc = soc;
        self.ah_left = soc * self.ah_usable;
        self.ah_comp = 0.0;
        self.rest_time_s = 0.0;
        self.charge_time_s = 0.0;
        self.reset_ext_charge_window();
        self.persisted_check = PersistedAnchorCheck::None;
        self.anchor_source = anchor_source;
        self.anchored = true;
        true
    }

    /// Clears transient rest/charger dwell timers and voltage filter state without discarding the
    /// active Coulomb `SoC` anchor.
    pub fn reset_idle_timers(&mut self) {
        self.v_filt_valid = false;
        self.boot_settle_s = 0.0;
        self.rest_time_s = 0.0;
        self.charge_time_s = 0.0;
        self.reset_ext_charge_window();
    }

    const fn reset_ext_charge_window(&mut self) {
        self.ext_chg_window = ExtChargeWindow::Inactive;
    }

    /// Anchors the current pack at 100% after a verified full-charge event.
    ///
    /// Returns `false` when no supported pack context has been established yet.
    pub fn anchor_full_charge(&mut self) -> bool {
        self.set_soc(1.0, BatterySocAnchorSource::FullCharge)
    }

    /// Anchors a specific pack configuration at 100% after a verified full-charge event.
    ///
    /// Resets prior state if the pack chemistry or cell count differs. Returns `false` for
    /// unsupported chemistries, zero cells, or non-positive capacity.
    pub fn anchor_full_charge_for_pack(
        &mut self,
        chemistry: BatteryEstimatorChemistry,
        cells: u8,
        rated_ah: f64,
        curve: Option<&BatteryOcvCurve>,
    ) -> bool {
        if !chemistry.policy().uses_coulomb_integration() || cells == 0 {
            return false;
        }
        let active_curve = curve.filter(|c| c.matches(chemistry, cells));
        let usable = active_curve.map_or_else(|| chemistry.usable_ah(rated_ah), |c| c.q_total);
        if !usable.is_finite() || usable <= 0.0 {
            return false;
        }
        if self.chemistry != chemistry || self.cells != cells {
            self.reset();
            self.chemistry = chemistry;
            self.cells = cells;
        }
        self.rated_ah = rated_ah;
        self.ah_usable = usable;
        self.set_soc(1.0, BatterySocAnchorSource::FullCharge)
    }

    /// Advances the estimator by one telemetry sample and returns the resulting projection.
    pub fn step(
        &mut self,
        sample: BatterySocSample,
        curve: Option<&BatteryOcvCurve>,
    ) -> BatterySocProjection {
        let policy = sample.chemistry.policy();
        if policy == BatterySocPolicy::Unsupported {
            self.reset();
            return self
                .unavailable_projection(policy, BatterySocUnavailableReason::UnsupportedChemistry);
        }
        if sample.cells == 0 {
            self.reset();
            return self.unavailable_projection(policy, BatterySocUnavailableReason::InvalidCells);
        }
        let active_curve = curve.filter(|c| c.matches(sample.chemistry, sample.cells));
        let usable = active_curve.map_or_else(
            || sample.chemistry.usable_ah(sample.rated_ah),
            |c| c.q_total,
        );
        if !usable.is_finite() || usable <= 0.0 {
            self.reset();
            return self
                .unavailable_projection(policy, BatterySocUnavailableReason::MissingCapacity);
        }

        let v_ok = sample.v_in.is_finite() && sample.v_in > 0.0;
        let i_ok = sample.i_batt_tot.is_finite();

        if policy == BatterySocPolicy::VoltageOnly {
            self.reset();
            return self.voltage_only_projection(sample, active_curve, v_ok);
        }

        if !sample.dt_s.is_finite() || sample.dt_s <= 0.0 || sample.dt_s > self.max_gap_s {
            self.sync_pack_context(sample.chemistry, sample.cells, sample.rated_ah, usable);
            self.reset_idle_timers();
            return self
                .build_projection(active_curve, Some(BatterySocUnavailableReason::StaleOrGap));
        }

        self.sync_pack_context(sample.chemistry, sample.cells, sample.rated_ah, usable);
        self.observation_duration_s += sample.dt_s;

        if v_ok {
            let v_cell = sample.v_in / f64::from(sample.cells);
            let _ = v_filt_step(
                &mut self.v_cell_filt,
                &mut self.dv_cell_dt,
                &mut self.v_filt_valid,
                v_cell,
                BATTERY_SOC_REST_VFILT_TAU_S,
                sample.dt_s,
            );
        } else {
            self.reset_idle_timers();
        }

        if !self.anchored {
            return self.try_bootstrap_seed(sample, active_curve, v_ok, i_ok);
        }

        self.integrate_charge_and_energy(sample, v_ok, i_ok);

        if !v_ok || !i_ok || sample.i_batt_tot.abs() >= BATTERY_SOC_REST_CURRENT_THRESH_A {
            self.boot_settle_s = 0.0;
            self.rest_time_s = 0.0;
            self.charge_time_s = 0.0;
            self.reset_ext_charge_window();
            return self.build_projection(active_curve, None);
        }

        if self.check_persisted_plausibility(sample, policy, active_curve) {
            return self.build_projection(active_curve, None);
        }

        self.apply_idle_ocv_fusion(sample, policy, active_curve);
        self.build_projection(active_curve, None)
    }

    fn reset_to_pack(
        &mut self,
        chemistry: BatteryEstimatorChemistry,
        cells: u8,
        rated_ah: f64,
        usable: f64,
    ) {
        self.reset();
        self.chemistry = chemistry;
        self.cells = cells;
        self.rated_ah = rated_ah;
        self.ah_usable = usable;
    }

    fn sync_pack_context(
        &mut self,
        chemistry: BatteryEstimatorChemistry,
        cells: u8,
        rated_ah: f64,
        usable: f64,
    ) {
        if self.chemistry != chemistry || self.cells != cells {
            self.reset_to_pack(chemistry, cells, rated_ah, usable);
            return;
        }
        self.rated_ah = rated_ah;
        if (usable - self.ah_usable).abs() > 1e-6 {
            self.ah_usable = usable;
            if self.anchored {
                self.ah_left = self.soc * usable;
                self.ah_comp = 0.0;
            }
        }
    }

    fn try_bootstrap_seed(
        &mut self,
        sample: BatterySocSample,
        active_curve: Option<&BatteryOcvCurve>,
        v_ok: bool,
        i_ok: bool,
    ) -> BatterySocProjection {
        if !v_ok {
            return self.build_projection(
                active_curve,
                Some(BatterySocUnavailableReason::InvalidVoltage),
            );
        }
        self.boot_settle_s += sample.dt_s;
        if self.boot_settle_s >= BATTERY_SOC_BOOT_SETTLE_S
            || (i_ok && sample.i_batt_tot.abs() >= BATTERY_SOC_REST_CURRENT_THRESH_A)
        {
            let seed_soc = ocv_to_soc_for_curve(
                active_curve,
                sample.chemistry,
                sample.cells,
                self.v_cell_filt,
            );
            let _ = self.set_soc(seed_soc, BatterySocAnchorSource::BootOcv);
            return self.build_projection(active_curve, None);
        }
        self.build_projection(
            active_curve,
            Some(BatterySocUnavailableReason::SettlingAtBoot),
        )
    }

    fn integrate_charge_and_energy(&mut self, sample: BatterySocSample, v_ok: bool, i_ok: bool) {
        let delta_ah = match sample.delta_ah_net {
            Some(delta) => delta,
            None => {
                if i_ok {
                    (sample.i_batt_tot * sample.dt_s) / 3_600.0
                } else {
                    0.0
                }
            }
        };
        self.apply_ah_delta(delta_ah);

        if v_ok && i_ok {
            let step_energy_wh = (sample.v_in * sample.i_batt_tot * sample.dt_s) / 3_600.0;
            if step_energy_wh.is_finite() {
                if step_energy_wh >= 0.0 {
                    kahan_add(
                        &mut self.wh_consumed,
                        &mut self.wh_consumed_comp,
                        step_energy_wh,
                    );
                } else {
                    kahan_add(
                        &mut self.wh_regenerated,
                        &mut self.wh_regenerated_comp,
                        -step_energy_wh,
                    );
                }
            }
        }
    }

    fn check_persisted_plausibility(
        &mut self,
        sample: BatterySocSample,
        policy: BatterySocPolicy,
        active_curve: Option<&BatteryOcvCurve>,
    ) -> bool {
        let PersistedAnchorCheck::Pending {
            age_ms,
            clock_uncertain,
        } = self.persisted_check
        else {
            return false;
        };
        self.boot_settle_s += sample.dt_s;
        if self.boot_settle_s < BATTERY_SOC_BOOT_SETTLE_S
            || self.dv_cell_dt.abs() >= BATTERY_SOC_REST_DVDT_THRESH_V_CELL_S
        {
            return false;
        }
        let in_lfp_plateau = policy == BatterySocPolicy::KneeOnly
            && self.v_cell_filt >= BATTERY_SOC_LIFEPO4_PLAT_LOW_V
            && self.v_cell_filt <= BATTERY_SOC_LIFEPO4_PLAT_HIGH_V;
        let ocv_soc = ocv_to_soc_for_curve(
            active_curve,
            sample.chemistry,
            sample.cells,
            self.v_cell_filt,
        );
        let aged =
            clock_uncertain || age_ms.is_some_and(|age| age > BATTERY_SOC_PERSISTED_MAX_AGE_MS);
        let disagree_thresh = if aged {
            BATTERY_SOC_PERSISTED_AGED_OCV_DISAGREE_THRESH
        } else {
            BATTERY_SOC_PERSISTED_OCV_DISAGREE_THRESH
        };
        let should_rebootstrap = if in_lfp_plateau {
            aged && !(0.15..=0.92).contains(&self.soc)
        } else {
            (ocv_soc - self.soc).abs() > disagree_thresh
        };
        self.persisted_check = PersistedAnchorCheck::None;
        if should_rebootstrap {
            let _ = self.set_soc(ocv_soc, BatterySocAnchorSource::BootOcv);
            return true;
        }
        false
    }

    fn apply_idle_ocv_fusion(
        &mut self,
        sample: BatterySocSample,
        policy: BatterySocPolicy,
        active_curve: Option<&BatteryOcvCurve>,
    ) {
        let in_lfp_plateau = policy == BatterySocPolicy::KneeOnly
            && self.v_cell_filt >= BATTERY_SOC_LIFEPO4_PLAT_LOW_V
            && self.v_cell_filt <= BATTERY_SOC_LIFEPO4_PLAT_HIGH_V;
        let ocv_soc = ocv_to_soc_for_curve(
            active_curve,
            sample.chemistry,
            sample.cells,
            self.v_cell_filt,
        );

        if !in_lfp_plateau && ocv_soc > self.soc + BATTERY_SOC_EXT_CHARGE_SOC_MARGIN {
            let windowed_dvdt = self.advance_ext_charge_window(sample.dt_s);
            if windowed_dvdt.is_some_and(|slope| slope > BATTERY_SOC_EXT_CHARGE_DVDT_V_CELL_S) {
                self.rest_time_s = 0.0;
                self.charge_time_s += sample.dt_s;
                let alpha = lp_alpha(BATTERY_SOC_EXT_CHARGE_TAU_S, sample.dt_s);
                self.blend_soc_toward(ocv_soc, alpha, BatterySocAnchorSource::ExternalCharge);
                return;
            }
            self.charge_time_s = 0.0;
        } else {
            self.charge_time_s = 0.0;
            self.reset_ext_charge_window();
        }

        if self.dv_cell_dt.abs() < BATTERY_SOC_REST_DVDT_THRESH_V_CELL_S {
            self.rest_time_s += sample.dt_s;
            if !in_lfp_plateau {
                if self.rest_time_s >= BATTERY_SOC_REST_SNAP_DWELL_S {
                    let alpha = lp_alpha(BATTERY_SOC_REST_LATE_BLEND_TAU_S, sample.dt_s);
                    self.blend_soc_toward(ocv_soc, alpha, BatterySocAnchorSource::RestedOcv);
                } else if self.rest_time_s >= BATTERY_SOC_REST_DWELL_S {
                    let alpha = lp_alpha(BATTERY_SOC_REST_BLEND_TAU_S, sample.dt_s);
                    self.blend_soc_toward(ocv_soc, alpha, BatterySocAnchorSource::RestedOcv);
                }
            }
        } else {
            self.rest_time_s = 0.0;
        }
    }

    fn advance_ext_charge_window(&mut self, dt_s: f64) -> Option<f64> {
        match self.ext_chg_window {
            ExtChargeWindow::Inactive => {
                self.ext_chg_window = ExtChargeWindow::FirstEpoch {
                    start_v: self.v_cell_filt,
                    elapsed_s: 0.0,
                };
                None
            }
            ExtChargeWindow::FirstEpoch { start_v, elapsed_s } => {
                let next_s = elapsed_s + dt_s;
                if next_s >= BATTERY_SOC_EXT_CHARGE_DWELL_S {
                    let slope = (self.v_cell_filt - start_v) / next_s;
                    self.ext_chg_window = ExtChargeWindow::Rolling {
                        prev_start_v: start_v,
                        prev_s: next_s,
                        cur_start_v: self.v_cell_filt,
                        cur_s: 0.0,
                    };
                    Some(slope)
                } else {
                    self.ext_chg_window = ExtChargeWindow::FirstEpoch {
                        start_v,
                        elapsed_s: next_s,
                    };
                    None
                }
            }
            ExtChargeWindow::Rolling {
                prev_start_v,
                prev_s,
                cur_start_v,
                cur_s,
            } => {
                let next_cur_s = cur_s + dt_s;
                let elapsed = prev_s + next_cur_s;
                let slope = (elapsed > 0.0).then(|| (self.v_cell_filt - prev_start_v) / elapsed);
                self.ext_chg_window = if next_cur_s >= BATTERY_SOC_EXT_CHARGE_DWELL_S {
                    ExtChargeWindow::Rolling {
                        prev_start_v: cur_start_v,
                        prev_s: next_cur_s,
                        cur_start_v: self.v_cell_filt,
                        cur_s: 0.0,
                    }
                } else {
                    ExtChargeWindow::Rolling {
                        prev_start_v,
                        prev_s,
                        cur_start_v,
                        cur_s: next_cur_s,
                    }
                };
                slope
            }
        }
    }

    /// Returns the latest projection without advancing estimator state.
    #[must_use]
    pub fn projection(&self, curve: Option<&BatteryOcvCurve>) -> BatterySocProjection {
        let active_curve = curve.filter(|c| c.matches(self.chemistry, self.cells));
        let reason = if self.anchored {
            None
        } else {
            match self.chemistry.policy() {
                BatterySocPolicy::Unsupported => {
                    Some(BatterySocUnavailableReason::UnsupportedChemistry)
                }
                BatterySocPolicy::VoltageOnly => None,
                BatterySocPolicy::FullHybrid | BatterySocPolicy::KneeOnly => {
                    if self.cells == 0 {
                        Some(BatterySocUnavailableReason::InvalidCells)
                    } else if self.ah_usable <= 0.0 {
                        Some(BatterySocUnavailableReason::MissingCapacity)
                    } else {
                        Some(BatterySocUnavailableReason::SettlingAtBoot)
                    }
                }
            }
        };
        self.build_projection(active_curve, reason)
    }

    /// Serializes the current anchored Coulomb state into a [`BatterySocSnapshot`].
    ///
    /// Returns `None` if unanchored or if the active chemistry does not use Coulomb integration.
    #[must_use]
    pub fn to_snapshot(&self, updated_at_ms: u64) -> Option<BatterySocSnapshot> {
        if !self.anchored
            || self.ah_usable <= 0.0
            || !self.chemistry.policy().uses_coulomb_integration()
        {
            return None;
        }
        let rated_ah_milliamp_hours = rated_ah_to_milli_ah(self.rated_ah)?;
        Some(BatterySocSnapshot {
            chemistry: self.chemistry,
            cells: self.cells,
            rated_ah_milliamp_hours,
            soc_permille: round_f64_to_u16(self.soc.clamp(0.0, 1.0) * 1_000.0),
            ah_remaining_microamp_hours: round_f64_to_u64(
                self.ah_left.clamp(0.0, self.ah_usable) * 1_000_000.0,
            ),
            anchor_source: self.anchor_source,
            observation_duration_ms: round_f64_to_u64(
                self.observation_duration_s.max(0.0) * 1_000.0,
            ),
            updated_at_ms,
        })
    }

    /// Validates and restores a persisted [`BatterySocSnapshot`] for the expected pack.
    ///
    /// On error, the estimator state is left unchanged.
    ///
    /// # Errors
    ///
    /// Returns [`BatterySocSnapshotError`] when the snapshot belongs to a different pack or
    /// contains invalid fields.
    pub fn restore_from_snapshot(
        &mut self,
        snapshot: &BatterySocSnapshot,
        expected_chemistry: BatteryEstimatorChemistry,
        expected_cells: u8,
        expected_rated_ah: f64,
        curve: Option<&BatteryOcvCurve>,
    ) -> Result<(), BatterySocSnapshotError> {
        self.restore_from_snapshot_at(
            snapshot,
            expected_chemistry,
            expected_cells,
            expected_rated_ah,
            curve,
            None,
        )
    }

    /// Validates and restores a persisted [`BatterySocSnapshot`] using `now_wall_ms` to reject
    /// expired anchors and tighten the first calm rest-OCV plausibility check for older anchors.
    ///
    /// On error, the estimator state is left unchanged.
    ///
    /// # Errors
    ///
    /// Returns [`BatterySocSnapshotError`] when the snapshot belongs to a different pack, is
    /// expired, or contains invalid fields.
    pub fn restore_from_snapshot_at(
        &mut self,
        snapshot: &BatterySocSnapshot,
        expected_chemistry: BatteryEstimatorChemistry,
        expected_cells: u8,
        expected_rated_ah: f64,
        curve: Option<&BatteryOcvCurve>,
        now_wall_ms: Option<u64>,
    ) -> Result<(), BatterySocSnapshotError> {
        if !expected_chemistry.policy().uses_coulomb_integration() || expected_cells == 0 {
            return Err(BatterySocSnapshotError::UnsupportedPack);
        }
        let Some(expected_milli_ah) = rated_ah_to_milli_ah(expected_rated_ah) else {
            return Err(BatterySocSnapshotError::UnsupportedPack);
        };
        if snapshot.chemistry != expected_chemistry {
            return Err(BatterySocSnapshotError::ChemistryMismatch);
        }
        if snapshot.cells != expected_cells {
            return Err(BatterySocSnapshotError::CellsMismatch);
        }
        if snapshot.rated_ah_milliamp_hours != expected_milli_ah {
            return Err(BatterySocSnapshotError::CapacityMismatch);
        }
        if snapshot.soc_permille > 1_000 {
            return Err(BatterySocSnapshotError::InvalidSoc);
        }
        if snapshot.anchor_source == BatterySocAnchorSource::Unanchored {
            return Err(BatterySocSnapshotError::InvalidAnchorSource);
        }
        let (persisted_age_ms, persisted_clock_uncertain) = match now_wall_ms {
            Some(now_ms) if snapshot.updated_at_ms > 0 && now_ms >= snapshot.updated_at_ms => {
                (Some(now_ms - snapshot.updated_at_ms), false)
            }
            Some(_) if snapshot.updated_at_ms > 0 => (None, true),
            _ => (None, false),
        };
        if persisted_age_ms.is_some_and(|age| age > BATTERY_SOC_PERSISTED_EXPIRE_MS) {
            return Err(BatterySocSnapshotError::StaleSnapshot);
        }
        let active_curve = curve.filter(|c| c.matches(expected_chemistry, expected_cells));
        let usable = active_curve.map_or_else(
            || expected_chemistry.usable_ah(expected_rated_ah),
            |c| c.q_total,
        );
        if !usable.is_finite() || usable <= 0.0 {
            return Err(BatterySocSnapshotError::UnsupportedPack);
        }
        #[allow(clippy::cast_precision_loss)]
        let ah_remaining = (snapshot.ah_remaining_microamp_hours as f64) / 1_000_000.0;
        if !ah_remaining.is_finite() || ah_remaining > usable + 1e-3 {
            return Err(BatterySocSnapshotError::InvalidRemainingCapacity);
        }

        self.reset();
        self.chemistry = expected_chemistry;
        self.cells = expected_cells;
        self.rated_ah = expected_rated_ah;
        self.ah_usable = usable;
        self.soc = (f64::from(snapshot.soc_permille) / 1_000.0).clamp(0.0, 1.0);
        self.ah_left = ah_remaining.clamp(0.0, usable);
        self.ah_comp = 0.0;
        self.anchor_source = BatterySocAnchorSource::Persisted;
        self.anchored = true;
        self.persisted_check = PersistedAnchorCheck::Pending {
            age_ms: persisted_age_ms,
            clock_uncertain: persisted_clock_uncertain,
        };
        #[allow(clippy::cast_precision_loss)]
        {
            self.observation_duration_s = (snapshot.observation_duration_ms as f64) / 1_000.0;
        }
        Ok(())
    }

    fn apply_ah_delta(&mut self, delta_ah_net: f64) {
        if !delta_ah_net.is_finite() || delta_ah_net == 0.0 {
            return;
        }
        kahan_add(&mut self.ah_left, &mut self.ah_comp, -delta_ah_net);
        kahan_add(
            &mut self.session_ah_net,
            &mut self.session_ah_comp,
            delta_ah_net,
        );
        if !self.ah_left.is_finite() || self.ah_left <= 0.0 {
            self.ah_left = 0.0;
            if !self.ah_comp.is_finite() || self.ah_comp > 0.0 {
                self.ah_comp = 0.0;
            }
        } else if self.ah_left >= self.ah_usable {
            self.ah_left = self.ah_usable;
            if !self.ah_comp.is_finite() || self.ah_comp < 0.0 {
                self.ah_comp = 0.0;
            }
        }
        self.soc = (self.ah_left / self.ah_usable).clamp(0.0, 1.0);
    }

    fn blend_soc_toward(&mut self, target: f64, alpha: f64, source: BatterySocAnchorSource) {
        self.soc = (self.soc + alpha * (target - self.soc)).clamp(0.0, 1.0);
        self.ah_left = self.soc * self.ah_usable;
        self.ah_comp = 0.0;
        self.anchor_source = source;
    }

    fn unavailable_projection(
        &self,
        policy: BatterySocPolicy,
        reason: BatterySocUnavailableReason,
    ) -> BatterySocProjection {
        BatterySocProjection {
            soc_fraction: None,
            soc_percent: None,
            ah_remaining: None,
            wh_remaining: None,
            wh_total: None,
            session_ah_net: self.session_ah_net,
            session_wh_net: self.wh_consumed - self.wh_regenerated,
            anchor_source: BatterySocAnchorSource::Unanchored,
            policy,
            using_learned_ocv: false,
            observation_duration_s: self.observation_duration_s,
            unavailable_reason: Some(reason),
        }
    }

    fn voltage_only_projection(
        &self,
        sample: BatterySocSample,
        active_curve: Option<&BatteryOcvCurve>,
        v_ok: bool,
    ) -> BatterySocProjection {
        if !v_ok {
            return self.unavailable_projection(
                BatterySocPolicy::VoltageOnly,
                BatterySocUnavailableReason::InvalidVoltage,
            );
        }
        let v_cell = sample.v_in / f64::from(sample.cells);
        if let Some(curve) = active_curve
            && let Some(eval) = curve.eval_v(sample.chemistry, sample.cells, v_cell)
        {
            return BatterySocProjection {
                soc_fraction: Some(eval.ah_soc),
                soc_percent: Some(round_soc_percent(eval.ah_soc)),
                ah_remaining: Some(eval.ah_soc * curve.q_total),
                wh_remaining: Some(eval.wh_remaining),
                wh_total: Some(curve.wh_total),
                session_ah_net: self.session_ah_net,
                session_wh_net: self.wh_consumed - self.wh_regenerated,
                anchor_source: BatterySocAnchorSource::Unanchored,
                policy: BatterySocPolicy::VoltageOnly,
                using_learned_ocv: true,
                observation_duration_s: self.observation_duration_s,
                unavailable_reason: None,
            };
        }
        let soc = sample.chemistry.static_ocv_to_soc(v_cell).unwrap_or(0.0);
        let ah_remaining = soc * sample.chemistry.usable_ah(sample.rated_ah);
        let wh_total = battery_pack_wh_total(sample.chemistry, sample.cells, sample.rated_ah);
        let wh_remaining = pack_wh_from_pack_voltage(
            sample.chemistry,
            sample.cells,
            sample.rated_ah,
            ah_remaining,
            sample.v_in,
        );
        BatterySocProjection {
            soc_fraction: Some(soc),
            soc_percent: Some(round_soc_percent(soc)),
            ah_remaining: Some(ah_remaining),
            wh_remaining: Some(wh_remaining),
            wh_total: (wh_total > 0.0).then_some(wh_total),
            session_ah_net: self.session_ah_net,
            session_wh_net: self.wh_consumed - self.wh_regenerated,
            anchor_source: BatterySocAnchorSource::Unanchored,
            policy: BatterySocPolicy::VoltageOnly,
            using_learned_ocv: false,
            observation_duration_s: self.observation_duration_s,
            unavailable_reason: None,
        }
    }

    fn build_projection(
        &self,
        active_curve: Option<&BatteryOcvCurve>,
        unavailable_reason: Option<BatterySocUnavailableReason>,
    ) -> BatterySocProjection {
        let policy = self.chemistry.policy();
        if !self.anchored || self.ah_usable <= 0.0 {
            return BatterySocProjection {
                soc_fraction: None,
                soc_percent: None,
                ah_remaining: None,
                wh_remaining: None,
                wh_total: None,
                session_ah_net: self.session_ah_net,
                session_wh_net: self.wh_consumed - self.wh_regenerated,
                anchor_source: self.anchor_source,
                policy,
                using_learned_ocv: false,
                observation_duration_s: self.observation_duration_s,
                unavailable_reason,
            };
        }

        let (wh_remaining, wh_total, using_learned_ocv) = if let Some(curve) = active_curve
            && let Some(eval) = curve.eval_soc(self.chemistry, self.cells, self.soc, self.ah_left)
        {
            (eval.wh_remaining, curve.wh_total, true)
        } else {
            (
                battery_wh_remaining_from_soc(
                    self.chemistry,
                    self.cells,
                    self.rated_ah,
                    self.soc,
                    self.ah_left,
                ),
                battery_pack_wh_total(self.chemistry, self.cells, self.rated_ah),
                false,
            )
        };

        BatterySocProjection {
            soc_fraction: Some(self.soc),
            soc_percent: Some(round_soc_percent(self.soc)),
            ah_remaining: Some(self.ah_left),
            wh_remaining: Some(wh_remaining),
            wh_total: (wh_total > 0.0).then_some(wh_total),
            session_ah_net: self.session_ah_net,
            session_wh_net: self.wh_consumed - self.wh_regenerated,
            anchor_source: self.anchor_source,
            policy,
            using_learned_ocv,
            observation_duration_s: self.observation_duration_s,
            unavailable_reason,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::battery_ocv::BatteryOcvLearner;

    fn assert_near(actual: f64, expected: f64, tol: f64) {
        assert!(
            actual.is_finite() && (actual - expected).abs() <= tol,
            "got {actual:.9}, expected {expected:.9} (tol {tol:.9})"
        );
    }

    fn settle_pack(
        est: &mut BatterySocEstimator,
        chemistry: BatteryEstimatorChemistry,
        cells: u8,
        rated_ah: f64,
        v_cell: f64,
        dt_s: f64,
    ) -> BatterySocProjection {
        let mut proj = est.projection(None);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let steps = (3.0 / dt_s).round() as usize;
        for _ in 0..steps {
            proj = est.step(
                BatterySocSample {
                    chemistry,
                    cells,
                    rated_ah,
                    v_in: f64::from(cells) * v_cell,
                    i_batt_tot: 0.0,
                    delta_ah_net: Some(0.0),
                    dt_s,
                },
                None,
            );
        }
        proj
    }

    #[test]
    fn kahan_coulomb_and_energy_integration_with_regen() {
        let mut est = BatterySocEstimator::new();
        let chem = BatteryEstimatorChemistry::LiIon;
        let cells = 12_u8;
        let rated_ah = 50.0;
        let dt = 0.01;

        let settled = settle_pack(&mut est, chem, cells, rated_ah, 4.00, dt);
        assert_eq!(settled.anchor_source, BatterySocAnchorSource::BootOcv);
        assert_eq!(settled.unavailable_reason, None);
        let ah_start = settled.ah_remaining.unwrap();

        // 100,000 tiny 10 ms discharge steps at 1.0 A using current integration (delta_ah_net = None).
        let mut proj = settled;
        for _ in 0..100_000 {
            proj = est.step(
                BatterySocSample {
                    chemistry: chem,
                    cells,
                    rated_ah,
                    v_in: 48.0,
                    i_batt_tot: 1.0,
                    delta_ah_net: None,
                    dt_s: dt,
                },
                None,
            );
        }
        let expected_ah = 1_000.0 / 3_600.0;
        let expected_energy_wh = 48.0 * expected_ah;
        assert_near(ah_start - proj.ah_remaining.unwrap(), expected_ah, 1e-9);
        assert_near(proj.session_ah_net, expected_ah, 1e-9);
        assert_near(proj.session_wh_net, expected_energy_wh, 1e-7);

        // Regenerative braking returns charge and energy (negative polarity).
        for _ in 0..50_000 {
            proj = est.step(
                BatterySocSample {
                    chemistry: chem,
                    cells,
                    rated_ah,
                    v_in: 48.0,
                    i_batt_tot: -1.0,
                    delta_ah_net: None,
                    dt_s: dt,
                },
                None,
            );
        }
        assert_near(
            ah_start - proj.ah_remaining.unwrap(),
            0.5 * expected_ah,
            1e-9,
        );
        assert_near(est.wh_consumed(), expected_energy_wh, 1e-7);
        assert_near(est.wh_regenerated(), 0.5 * expected_energy_wh, 1e-7);
        assert_near(proj.session_wh_net, 0.5 * expected_energy_wh, 1e-7);
    }

    #[test]
    fn gap_rejection_and_boot_settle_behavior() {
        let mut est = BatterySocEstimator::with_max_gap_s(5.0);
        let chem = BatteryEstimatorChemistry::LiPo;
        let cells = 6_u8;
        let rated_ah = 10.0;

        // First idle sample starts boot settle window without anchoring yet.
        let p0 = est.step(
            BatterySocSample {
                chemistry: chem,
                cells,
                rated_ah,
                v_in: 24.0,
                i_batt_tot: 0.0,
                delta_ah_net: None,
                dt_s: 0.5,
            },
            None,
        );
        assert_eq!(
            p0.unavailable_reason,
            Some(BatterySocUnavailableReason::SettlingAtBoot)
        );
        assert_eq!(p0.soc_fraction, None);

        // Active load seeds immediately without waiting the full 1.5 s.
        let p1 = est.step(
            BatterySocSample {
                chemistry: chem,
                cells,
                rated_ah,
                v_in: 24.0,
                i_batt_tot: 5.0,
                delta_ah_net: None,
                dt_s: 0.1,
            },
            None,
        );
        assert_eq!(p1.anchor_source, BatterySocAnchorSource::BootOcv);
        assert_eq!(p1.unavailable_reason, None);
        let ah_before_gap = p1.ah_remaining.unwrap();

        // A 10 s telemetry gap must not integrate Ah/Wh and reports StaleOrGap.
        let p_gap = est.step(
            BatterySocSample {
                chemistry: chem,
                cells,
                rated_ah,
                v_in: 24.0,
                i_batt_tot: 30.0,
                delta_ah_net: None,
                dt_s: 10.0,
            },
            None,
        );
        assert_eq!(
            p_gap.unavailable_reason,
            Some(BatterySocUnavailableReason::StaleOrGap)
        );
        assert_near(p_gap.ah_remaining.unwrap(), ah_before_gap, 1e-12);

        // Non-positive dt is also rejected without integrating.
        let p_zero = est.step(
            BatterySocSample {
                chemistry: chem,
                cells,
                rated_ah,
                v_in: 24.0,
                i_batt_tot: 30.0,
                delta_ah_net: None,
                dt_s: 0.0,
            },
            None,
        );
        assert_eq!(
            p_zero.unavailable_reason,
            Some(BatterySocUnavailableReason::StaleOrGap)
        );
        assert_near(p_zero.ah_remaining.unwrap(), ah_before_gap, 1e-12);
    }

    #[test]
    fn rest_drift_external_charger_and_lifepo4_plateau_suppression() {
        let dt = 0.1;
        let cells = 12_u8;

        // Rest OCV correction pulls drifted Li-ion SoC toward relaxed OCV.
        let mut rest = BatterySocEstimator::new();
        settle_pack(
            &mut rest,
            BatteryEstimatorChemistry::LiIon,
            cells,
            50.0,
            4.05,
            dt,
        );
        assert!(rest.set_soc(0.30, BatterySocAnchorSource::BootOcv));
        let mut proj = rest.projection(None);
        for _ in 0..1_200 {
            proj = rest.step(
                BatterySocSample {
                    chemistry: BatteryEstimatorChemistry::LiIon,
                    cells,
                    rated_ah: 50.0,
                    v_in: f64::from(cells) * 4.05,
                    i_batt_tot: 0.0,
                    delta_ah_net: Some(0.0),
                    dt_s: dt,
                },
                None,
            );
        }
        assert!(proj.soc_fraction.unwrap() > 0.70);
        assert_eq!(proj.anchor_source, BatterySocAnchorSource::RestedOcv);

        // External charger voltage ramp at 0 A controller current blends upward.
        let mut chg = BatterySocEstimator::new();
        let mut v_cell = 3.70;
        settle_pack(
            &mut chg,
            BatteryEstimatorChemistry::LiIon,
            cells,
            50.0,
            v_cell,
            dt,
        );
        assert!(chg.set_soc(0.25, BatterySocAnchorSource::RestedOcv));
        for _ in 0..600 {
            v_cell += 0.005 * dt;
            proj = chg.step(
                BatterySocSample {
                    chemistry: BatteryEstimatorChemistry::LiIon,
                    cells,
                    rated_ah: 50.0,
                    v_in: f64::from(cells) * v_cell,
                    i_batt_tot: 0.0,
                    delta_ah_net: Some(0.0),
                    dt_s: dt,
                },
                None,
            );
        }
        assert!(proj.soc_fraction.unwrap() > 0.60);
        assert_eq!(proj.anchor_source, BatterySocAnchorSource::ExternalCharge);

        // LiFePO4 suppresses OCV fusion inside 3.10–3.40 V/cell plateau.
        let mut lfp = BatterySocEstimator::new();
        settle_pack(
            &mut lfp,
            BatteryEstimatorChemistry::LiFePO4,
            cells,
            20.0,
            3.30,
            dt,
        );
        assert!(lfp.set_soc(0.45, BatterySocAnchorSource::BootOcv));
        for _ in 0..600 {
            proj = lfp.step(
                BatterySocSample {
                    chemistry: BatteryEstimatorChemistry::LiFePO4,
                    cells,
                    rated_ah: 20.0,
                    v_in: f64::from(cells) * 3.32,
                    i_batt_tot: 0.0,
                    delta_ah_net: Some(0.0),
                    dt_s: dt,
                },
                None,
            );
        }
        assert_near(proj.soc_fraction.unwrap(), 0.45, 1e-6);

        // Above the upper plateau knee (3.55 V/cell), LiFePO4 rest fusion resumes.
        for _ in 0..1_200 {
            proj = lfp.step(
                BatterySocSample {
                    chemistry: BatteryEstimatorChemistry::LiFePO4,
                    cells,
                    rated_ah: 20.0,
                    v_in: f64::from(cells) * 3.55,
                    i_batt_tot: 0.0,
                    delta_ah_net: Some(0.0),
                    dt_s: dt,
                },
                None,
            );
        }
        assert!(proj.soc_fraction.unwrap() > 0.80);
    }

    #[test]
    fn voltage_only_and_unsupported_chemistries() {
        let mut est = BatterySocEstimator::new();
        let unknown = est.step(
            BatterySocSample {
                chemistry: BatteryEstimatorChemistry::Unknown,
                cells: 12,
                rated_ah: 10.0,
                v_in: 48.0,
                i_batt_tot: 0.0,
                delta_ah_net: None,
                dt_s: 0.5,
            },
            None,
        );
        assert_eq!(unknown.policy, BatterySocPolicy::Unsupported);
        assert_eq!(unknown.soc_fraction, None);
        assert_eq!(
            unknown.unavailable_reason,
            Some(BatterySocUnavailableReason::UnsupportedChemistry)
        );

        let lead = est.step(
            BatterySocSample {
                chemistry: BatteryEstimatorChemistry::LeadAcid,
                cells: 6,
                rated_ah: 12.0,
                v_in: 6.0 * 2.23,
                i_batt_tot: 0.0,
                delta_ah_net: None,
                dt_s: 0.5,
            },
            None,
        );
        assert_eq!(lead.policy, BatterySocPolicy::VoltageOnly);
        assert_eq!(lead.unavailable_reason, None);
        assert_near(lead.soc_fraction.unwrap(), 0.5, 1e-6);
        assert_eq!(lead.battery_level(), Some(BatteryLevel::from_percent(50)));
        assert!(est.to_snapshot(1_000).is_none());
    }

    #[test]
    fn full_charge_anchor_learned_curve_and_snapshot_restoration() {
        let mut lrn = BatteryOcvLearner::new(BatteryEstimatorChemistry::LiIon, 15, 6.0).unwrap();
        assert!(lrn.observe(4.14, 4.00, 0.8));
        assert!(lrn.observe(4.00, 3.84, 0.9));
        assert!(lrn.observe(3.84, 3.68, 1.0));
        assert!(lrn.observe(3.68, 3.50, 1.0));
        assert!(lrn.observe(3.50, 3.30, 0.7));
        assert!(lrn.observe(3.45, 3.22, 0.55));
        let (_, curve) = lrn.export(true);
        assert!(curve.valid);

        let mut est = BatterySocEstimator::new();
        assert!(est.anchor_full_charge_for_pack(
            BatteryEstimatorChemistry::LiIon,
            15,
            6.0,
            Some(&curve),
        ));
        let full = est.projection(Some(&curve));
        assert_eq!(full.anchor_source, BatterySocAnchorSource::FullCharge);
        assert_eq!(full.soc_percent, Some(100));
        assert!(full.using_learned_ocv);
        assert_near(full.wh_remaining.unwrap(), curve.wh_total, 1e-6);

        // Discharge 1 Ah, snapshot, and restore into a fresh estimator.
        let after = est.step(
            BatterySocSample {
                chemistry: BatteryEstimatorChemistry::LiIon,
                cells: 15,
                rated_ah: 6.0,
                v_in: 15.0 * 3.95,
                i_batt_tot: 10.0,
                delta_ah_net: Some(1.0),
                dt_s: 1.0,
            },
            Some(&curve),
        );
        let snap = est.to_snapshot(42_000).unwrap();
        assert_eq!(snap.updated_at_ms, 42_000);

        let mut restored = BatterySocEstimator::new();
        restored
            .restore_from_snapshot(
                &snap,
                BatteryEstimatorChemistry::LiIon,
                15,
                6.0,
                Some(&curve),
            )
            .unwrap();
        let rp = restored.projection(Some(&curve));
        assert_eq!(rp.anchor_source, BatterySocAnchorSource::Persisted);
        assert_near(rp.ah_remaining.unwrap(), after.ah_remaining.unwrap(), 1e-5);
        assert_near(rp.soc_fraction.unwrap(), after.soc_fraction.unwrap(), 1e-3);

        // Reject mismatched pack chemistry, cell count, capacity, and invalid fields.
        assert_eq!(
            restored.restore_from_snapshot(&snap, BatteryEstimatorChemistry::LiPo, 15, 6.0, None),
            Err(BatterySocSnapshotError::ChemistryMismatch)
        );
        assert_eq!(
            restored.restore_from_snapshot(&snap, BatteryEstimatorChemistry::LiIon, 12, 6.0, None),
            Err(BatterySocSnapshotError::CellsMismatch)
        );
        assert_eq!(
            restored.restore_from_snapshot(&snap, BatteryEstimatorChemistry::LiIon, 15, 8.0, None),
            Err(BatterySocSnapshotError::CapacityMismatch)
        );
        let mut bad_soc = snap;
        bad_soc.soc_permille = 1_001;
        assert_eq!(
            restored.restore_from_snapshot(
                &bad_soc,
                BatteryEstimatorChemistry::LiIon,
                15,
                6.0,
                Some(&curve),
            ),
            Err(BatterySocSnapshotError::InvalidSoc)
        );
        let mut bad_anchor = snap;
        bad_anchor.anchor_source = BatterySocAnchorSource::Unanchored;
        assert_eq!(
            restored.restore_from_snapshot(
                &bad_anchor,
                BatteryEstimatorChemistry::LiIon,
                15,
                6.0,
                Some(&curve),
            ),
            Err(BatterySocSnapshotError::InvalidAnchorSource)
        );
        // Existing state stayed intact across all rejected restores.
        assert_near(
            restored.projection(Some(&curve)).ah_remaining.unwrap(),
            after.ah_remaining.unwrap(),
            1e-5,
        );
    }

    #[test]
    fn rested_ocv_blends_smoothly_after_60s_parked_and_respects_lfp_plateau() {
        let mut rest = BatterySocEstimator::new();
        let pack_v = 3.90 * 20.0;
        let expected_soc = BatteryEstimatorChemistry::LiIon
            .static_ocv_to_soc(3.90)
            .unwrap();
        settle_pack(
            &mut rest,
            BatteryEstimatorChemistry::LiIon,
            20,
            10.0,
            3.90,
            0.1,
        );
        assert!(rest.set_soc(0.25, BatterySocAnchorSource::BootOcv));
        let mut proj = rest.projection(None);
        for _ in 0..65 {
            proj = rest.step(
                BatterySocSample {
                    chemistry: BatteryEstimatorChemistry::LiIon,
                    cells: 20,
                    rated_ah: 10.0,
                    v_in: pack_v,
                    i_batt_tot: 0.0,
                    delta_ah_net: Some(0.0),
                    dt_s: 1.0,
                },
                None,
            );
        }
        assert_eq!(proj.anchor_source, BatterySocAnchorSource::RestedOcv);
        // After 65 s it must blend significantly without instantaneously snapping to expected_soc.
        assert!(proj.soc_fraction.unwrap() > 0.55);
        assert!((proj.soc_fraction.unwrap() - expected_soc).abs() > 0.01);

        // Over a longer rest it converges smoothly to the rested OCV.
        for _ in 0..120 {
            proj = rest.step(
                BatterySocSample {
                    chemistry: BatteryEstimatorChemistry::LiIon,
                    cells: 20,
                    rated_ah: 10.0,
                    v_in: pack_v,
                    i_batt_tot: 0.0,
                    delta_ah_net: Some(0.0),
                    dt_s: 1.0,
                },
                None,
            );
        }
        assert_near(proj.soc_fraction.unwrap(), expected_soc, 1e-3);

        let mut lfp = BatterySocEstimator::new();
        let lfp_v = 3.30 * 16.0;
        settle_pack(
            &mut lfp,
            BatteryEstimatorChemistry::LiFePO4,
            16,
            10.0,
            3.30,
            0.1,
        );
        assert!(lfp.set_soc(0.25, BatterySocAnchorSource::BootOcv));
        let mut lfp_proj = lfp.projection(None);
        for _ in 0..75 {
            lfp_proj = lfp.step(
                BatterySocSample {
                    chemistry: BatteryEstimatorChemistry::LiFePO4,
                    cells: 16,
                    rated_ah: 10.0,
                    v_in: lfp_v,
                    i_batt_tot: 0.0,
                    delta_ah_net: Some(0.0),
                    dt_s: 1.0,
                },
                None,
            );
        }
        assert_eq!(lfp_proj.anchor_source, BatterySocAnchorSource::BootOcv);
        assert_near(lfp_proj.soc_fraction.unwrap(), 0.25, 1e-6);
    }

    #[test]
    fn noisy_realistic_external_charge_ramp_blends_upward() {
        let dt = 0.1;
        let cells = 12_u8;
        let mut chg = BatterySocEstimator::new();
        let mut v_cell = 3.70;
        settle_pack(
            &mut chg,
            BatteryEstimatorChemistry::LiIon,
            cells,
            50.0,
            v_cell,
            dt,
        );
        assert!(chg.set_soc(0.25, BatterySocAnchorSource::RestedOcv));
        let mut proj = chg.projection(None);
        // 0.0002 V/cell/s (0.72 V/cell/h) with +-2 mV/cell sample-to-sample noise.
        for k in 0..600_u32 {
            v_cell += 0.000_2 * dt;
            let noise = if k % 2 == 0 { 0.002 } else { -0.002 };
            proj = chg.step(
                BatterySocSample {
                    chemistry: BatteryEstimatorChemistry::LiIon,
                    cells,
                    rated_ah: 50.0,
                    v_in: f64::from(cells) * (v_cell + noise),
                    i_batt_tot: 0.0,
                    delta_ah_net: Some(0.0),
                    dt_s: dt,
                },
                None,
            );
        }
        assert_eq!(proj.anchor_source, BatterySocAnchorSource::ExternalCharge);
        assert!(proj.soc_fraction.unwrap() > 0.35);
    }

    #[test]
    fn persisted_soc_rebootstraps_on_overnight_charge_and_rejects_expired_snapshots() {
        let snap = BatterySocSnapshot {
            chemistry: BatteryEstimatorChemistry::LiIon,
            cells: 16,
            rated_ah_milliamp_hours: 10_000,
            soc_permille: 250,
            ah_remaining_microamp_hours: 2_375_000,
            anchor_source: BatterySocAnchorSource::RestedOcv,
            observation_duration_ms: 120_000,
            updated_at_ms: 1_000_000,
        };

        // Snapshot older than 24 h is rejected outright.
        let mut expired = BatterySocEstimator::new();
        assert_eq!(
            expired.restore_from_snapshot_at(
                &snap,
                BatteryEstimatorChemistry::LiIon,
                16,
                10.0,
                None,
                Some(1_000_000 + BATTERY_SOC_PERSISTED_EXPIRE_MS + 1),
            ),
            Err(BatterySocSnapshotError::StaleSnapshot)
        );

        // Overnight charge (10 h later, 4.18 V/cell) re-bootstraps after ~1.5 s calm rest.
        let mut overnight = BatterySocEstimator::new();
        overnight
            .restore_from_snapshot_at(
                &snap,
                BatteryEstimatorChemistry::LiIon,
                16,
                10.0,
                None,
                Some(1_000_000 + 10 * 3_600 * 1_000),
            )
            .unwrap();
        let mut proj = overnight.projection(None);
        for _ in 0..3 {
            proj = overnight.step(
                BatterySocSample {
                    chemistry: BatteryEstimatorChemistry::LiIon,
                    cells: 16,
                    rated_ah: 10.0,
                    v_in: 16.0 * 4.18,
                    i_batt_tot: 0.0,
                    delta_ah_net: Some(0.0),
                    dt_s: 1.0,
                },
                None,
            );
        }
        assert_eq!(proj.anchor_source, BatterySocAnchorSource::BootOcv);
        assert!(proj.soc_fraction.unwrap() > 0.90);
    }

    #[test]
    fn persisted_soc_preserves_fresh_under_load_and_checks_aged_lfp() {
        let snap = BatterySocSnapshot {
            chemistry: BatteryEstimatorChemistry::LiIon,
            cells: 16,
            rated_ah_milliamp_hours: 10_000,
            soc_permille: 250,
            ah_remaining_microamp_hours: 2_375_000,
            anchor_source: BatterySocAnchorSource::RestedOcv,
            observation_duration_ms: 120_000,
            updated_at_ms: 1_000_000,
        };
        let mut proj = BatterySocEstimator::new().projection(None);

        // Fresh reconnect under load keeps the persisted anchor until calm rest.
        let mut under_load = BatterySocEstimator::new();
        under_load
            .restore_from_snapshot_at(
                &snap,
                BatteryEstimatorChemistry::LiIon,
                16,
                10.0,
                None,
                Some(1_000_000 + 60_000),
            )
            .unwrap();
        for _ in 0..5 {
            proj = under_load.step(
                BatterySocSample {
                    chemistry: BatteryEstimatorChemistry::LiIon,
                    cells: 16,
                    rated_ah: 10.0,
                    v_in: 16.0 * 4.10,
                    i_batt_tot: 10.0,
                    delta_ah_net: Some(0.0),
                    dt_s: 1.0,
                },
                None,
            );
        }
        assert_eq!(proj.anchor_source, BatterySocAnchorSource::Persisted);
        assert_near(proj.soc_fraction.unwrap(), 0.25, 1e-3);

        // Aged LFP snapshot below 15% re-bootstraps once calm inside the 3.30 V plateau.
        let lfp_snap = BatterySocSnapshot {
            chemistry: BatteryEstimatorChemistry::LiFePO4,
            cells: 16,
            rated_ah_milliamp_hours: 10_000,
            soc_permille: 100,
            ah_remaining_microamp_hours: 950_000,
            anchor_source: BatterySocAnchorSource::RestedOcv,
            observation_duration_ms: 120_000,
            updated_at_ms: 1_000_000,
        };
        let mut lfp = BatterySocEstimator::new();
        lfp.restore_from_snapshot_at(
            &lfp_snap,
            BatteryEstimatorChemistry::LiFePO4,
            16,
            10.0,
            None,
            Some(1_000_000 + 10 * 3_600 * 1_000),
        )
        .unwrap();
        for _ in 0..3 {
            proj = lfp.step(
                BatterySocSample {
                    chemistry: BatteryEstimatorChemistry::LiFePO4,
                    cells: 16,
                    rated_ah: 10.0,
                    v_in: 16.0 * 3.30,
                    i_batt_tot: 0.0,
                    delta_ah_net: Some(0.0),
                    dt_s: 1.0,
                },
                None,
            );
        }
        assert_eq!(proj.anchor_source, BatterySocAnchorSource::BootOcv);
        assert!(proj.soc_fraction.unwrap() > 0.30);
    }

    #[test]
    fn gap_sample_syncs_rated_and_usable_capacity() {
        let mut est = BatterySocEstimator::new();
        settle_pack(
            &mut est,
            BatteryEstimatorChemistry::LiIon,
            12,
            10.0,
            3.90,
            0.1,
        );
        assert!(est.set_soc(0.5, BatterySocAnchorSource::BootOcv));
        let gap_proj = est.step(
            BatterySocSample {
                chemistry: BatteryEstimatorChemistry::LiIon,
                cells: 12,
                rated_ah: 20.0,
                v_in: 12.0 * 3.90,
                i_batt_tot: 0.0,
                delta_ah_net: None,
                dt_s: est.max_gap_s() + 1.0,
            },
            None,
        );
        let expected_usable = BatteryEstimatorChemistry::LiIon.usable_ah(20.0);
        assert_eq!(
            gap_proj.unavailable_reason,
            Some(BatterySocUnavailableReason::StaleOrGap)
        );
        assert_near(est.rated_ah, 20.0, 1e-12);
        assert_near(est.ah_usable, expected_usable, 1e-12);
        assert_near(gap_proj.soc_fraction.unwrap(), 0.5, 1e-12);
        assert_near(gap_proj.ah_remaining.unwrap(), 0.5 * expected_usable, 1e-12);
    }
}
