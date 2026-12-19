//! Battery chemistry policies and online 20-bin OCV curve learning.
//!
//! Ported from VESC `batt_ocv.{h,c}` and `utils_math.c` (`utils_batt_liion_norm_v_to_capacity`),
//! extended with explicit pouch `LiPo` chemistry support and typed snapshot persistence.

use crate::battery_soc::{BatterySocPolicy, lp_alpha, v_filt_step};
use thiserror::Error;

/// Number of uniform voltage bins in the online OCV curve learner.
pub const BATTERY_OCV_BINS: usize = 20;

/// Minimum normalized diagonal variance retained per bin to preserve adaptability.
pub const BATTERY_OCV_PMIN: f64 = 0.05;

/// Minimum bin confidence coverage required before a learned curve becomes active.
pub const BATTERY_OCV_ACTIVE_MIN_COVERAGE: f64 = 0.25;

/// Maximum absolute battery current considered at rest for OCV anchor collection (A).
pub const BATTERY_OCV_REST_CURRENT_A: f64 = 0.30;

/// Maximum absolute filtered cell-voltage slope considered settled at rest (V/cell/s).
pub const BATTERY_OCV_REST_DVDT_V_S: f64 = 0.000_15;

/// Maximum cell-voltage drift tolerated during a rest dwell window (V/cell).
pub const BATTERY_OCV_REST_DRIFT_V: f64 = 0.004;

/// Minimum continuous rest dwell time before qualifying an OCV anchor (s).
pub const BATTERY_OCV_REST_DWELL_S: f64 = 90.0;

/// Maximum elapsed duration for a single trip or steady-load observation segment (s).
pub const BATTERY_OCV_MAX_TRIP_S: f64 = 7_200.0;

/// Minimum discharge current for ESR-compensated steady-load observations (A).
pub const BATTERY_OCV_LOAD_CURRENT_MIN_A: f64 = 2.0;

/// Minimum continuous steady-load dwell before anchoring or observing (s).
pub const BATTERY_OCV_LOAD_SETTLE_S: f64 = 20.0;

/// Kalman observation weight applied to ESR-compensated steady-load segments.
pub const BATTERY_OCV_LOAD_WEIGHT: f64 = 0.20;

/// Kalman observation weight applied to the rest segment immediately following a load segment.
pub const BATTERY_OCV_LOAD_REST_WEIGHT: f64 = 0.50;

const OCV_MEAS_VARIANCE: f64 = 0.15;
const OCV_MIN_DV_CELL_V: f64 = 0.10;
const OCV_MIN_DQ_FRAC: f64 = 0.05;
const OCV_SANITY_MIN_RATIO: f64 = 0.25;
const OCV_SANITY_MAX_RATIO: f64 = 2.5;
const OCV_BIN_FLOOR_FRAC: f64 = 0.05;
const OCV_ALPHA_MIN: f64 = 0.5;
const OCV_ALPHA_MAX: f64 = 1.5;
const OCV_V_END_MARGIN_V: f64 = 0.10;
const OCV_V_START_MARGIN_V: f64 = 0.05;
const MIN_PRIOR_BIN_DS: f64 = 1e-4;
const LOAD_VFILT_TAU_S: f64 = 4.0;
const LOAD_IFILT_TAU_S: f64 = 2.0;
const LOAD_CURRENT_TOL_A: f64 = 0.5;
const LOAD_CURRENT_TOL_FRAC: f64 = 0.10;
const REST_VFILT_TAU_S: f64 = 4.0;
const MAX_COLLECT_DT_S: f64 = 1.0;

/// Polynomial coefficients from VESC `utils_batt_liion_norm_v_to_capacity`.
const LIION_POLY: [f64; 5] = [-2.979_767, 5.487_810, -3.501_286, 1.675_683, 0.317_147];

/// Monotonic piecewise-linear OCV-to-SoC lookup table for pouch `LiPo` cells (3.30–4.20 V).
const LIPO_OCV_POINTS: [(f64, f64); 10] = [
    (3.30, 0.00),
    (3.60, 0.05),
    (3.70, 0.15),
    (3.75, 0.25),
    (3.79, 0.40),
    (3.84, 0.55),
    (3.92, 0.70),
    (4.02, 0.85),
    (4.11, 0.93),
    (4.20, 1.00),
];

/// Supported battery chemistry models for `SoC` and OCV estimation.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum BatteryEstimatorChemistry {
    /// Cylindrical NMC/NCA lithium-ion (`3.20–4.20 V/cell`, 85% usable capacity window).
    LiIon,
    /// Pouch lithium-polymer (`3.30–4.20 V/cell`, 95% usable capacity window).
    LiPo,
    /// Lithium iron phosphate (`2.60–3.60 V/cell`, knee-only hybrid correction).
    LiFePO4,
    /// Lead-acid (`2.10–2.36 V/cell`, voltage-only policy).
    LeadAcid,
    /// Unconfigured or unsupported chemistry.
    #[default]
    Unknown,
}

impl BatteryEstimatorChemistry {
    /// Returns the stable serialized identifier for this chemistry.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::LiIon => "li_ion",
            Self::LiPo => "lipo",
            Self::LiFePO4 => "lifepo4",
            Self::LeadAcid => "lead_acid",
            Self::Unknown => "unknown",
        }
    }

    /// Parses a chemistry identifier previously emitted by [`Self::as_str`] or common aliases.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        let normalized = value.trim().to_ascii_lowercase();
        match normalized.as_str() {
            "li_ion" | "li-ion" | "liion" => Some(Self::LiIon),
            "lipo" | "li_po" | "li-po" => Some(Self::LiPo),
            "lifepo4" | "li_fe_po4" | "lfp" => Some(Self::LiFePO4),
            "lead_acid" | "lead-acid" | "leadacid" => Some(Self::LeadAcid),
            "unknown" => Some(Self::Unknown),
            _ => None,
        }
    }

    /// Returns the hybrid `SoC` estimation policy assigned to this chemistry.
    #[must_use]
    pub const fn policy(self) -> BatterySocPolicy {
        match self {
            Self::LiIon | Self::LiPo => BatterySocPolicy::FullHybrid,
            Self::LiFePO4 => BatterySocPolicy::KneeOnly,
            Self::LeadAcid => BatterySocPolicy::VoltageOnly,
            Self::Unknown => BatterySocPolicy::Unsupported,
        }
    }

    /// Returns the usable capacity in amp-hours inside the chemistry's estimation window.
    ///
    /// - `LiIon`: `0.85 * rated_ah` (matches VESC `batt_soc_usable_ah`).
    /// - `LiPo`: `0.95 * rated_ah` (pouch `LiPo` `3.30–4.20 V/cell` usable window).
    /// - `LiFePO4` and `LeadAcid`: `1.0 * rated_ah`.
    /// - `Unknown`, non-finite, or non-positive values: `0.0`.
    #[must_use]
    pub fn usable_ah(self, rated_ah: f64) -> f64 {
        if !rated_ah.is_finite() || rated_ah <= 0.0 {
            return 0.0;
        }
        match self {
            Self::LiIon => rated_ah * 0.85,
            Self::LiPo => rated_ah * 0.95,
            Self::LiFePO4 | Self::LeadAcid => rated_ah,
            Self::Unknown => 0.0,
        }
    }

    /// Returns the per-cell OCV window `(v_min, v_max)` in volts, if supported.
    #[must_use]
    pub const fn ocv_voltage_window(self) -> Option<(f64, f64)> {
        match self {
            Self::LiIon => Some((3.20, 4.20)),
            Self::LiPo => Some((3.30, 4.20)),
            Self::LiFePO4 => Some((2.60, 3.60)),
            Self::LeadAcid => Some((2.10, 2.36)),
            Self::Unknown => None,
        }
    }

    /// Returns the lower per-cell voltage used for trapezoidal energy calculations.
    ///
    /// Matches VESC `cell_v_min` (`2.80 V` for `LiFePO4`, distinct from the `2.60 V` OCV floor).
    #[must_use]
    pub const fn min_energy_cell_voltage(self) -> Option<f64> {
        match self {
            Self::LiIon => Some(3.20),
            Self::LiPo => Some(3.30),
            Self::LiFePO4 => Some(2.80),
            Self::LeadAcid => Some(2.10),
            Self::Unknown => None,
        }
    }

    /// Returns whether online 20-bin OCV curve learning is supported for this chemistry.
    #[must_use]
    pub const fn supports_ocv_learning(self) -> bool {
        match self {
            Self::LiIon | Self::LiPo => true,
            Self::LiFePO4 | Self::LeadAcid | Self::Unknown => false,
        }
    }

    /// Evaluates the static per-cell open-circuit voltage to normalized `SoC` (`0.0..=1.0`).
    ///
    /// Returns `None` for [`Self::Unknown`] or non-finite/non-positive cell voltages.
    #[must_use]
    pub fn static_ocv_to_soc(self, v_cell: f64) -> Option<f64> {
        if !v_cell.is_finite() || v_cell <= 0.0 {
            return None;
        }
        let soc = match self {
            Self::LiIon => {
                let norm_v = map_range(v_cell, 3.20, 4.20, 0.0, 1.0);
                liion_norm_v_to_capacity(norm_v)
            }
            Self::LiPo => lipo_ocv_to_soc(v_cell),
            Self::LiFePO4 => map_range(v_cell, 2.60, 3.60, 0.0, 1.0),
            Self::LeadAcid => map_range(v_cell, 2.10, 2.36, 0.0, 1.0),
            Self::Unknown => return None,
        };
        Some(soc.clamp(0.0, 1.0))
    }

    /// Inverts [`Self::static_ocv_to_soc`] to a per-cell voltage in volts.
    ///
    /// Uses closed-form linear inversion for `LiFePO4` and `LeadAcid`, and 12-step bisection
    /// (~0.25 mV resolution) for `LiIon` and `LiPo` to match VESC `soc_to_v_cell`.
    #[must_use]
    pub fn static_soc_to_v_cell(self, soc: f64) -> Option<f64> {
        if !soc.is_finite() {
            return None;
        }
        let soc = soc.clamp(0.0, 1.0);
        match self {
            Self::LiFePO4 => Some(2.60 + soc * (3.60 - 2.60)),
            Self::LeadAcid => Some(2.10 + soc * (2.36 - 2.10)),
            Self::LiIon | Self::LiPo => {
                let (mut lo, mut hi) = self.ocv_voltage_window()?;
                for _ in 0..12 {
                    let mid = f64::midpoint(lo, hi);
                    if self.static_ocv_to_soc(mid).unwrap_or(0.0) < soc {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                Some(f64::midpoint(lo, hi))
            }
            Self::Unknown => None,
        }
    }
}

/// Evaluates the exact VESC `utils_batt_liion_norm_v_to_capacity` polynomial.
#[must_use]
pub fn liion_norm_v_to_capacity(norm_v: f64) -> f64 {
    if !norm_v.is_finite() {
        return 0.0;
    }
    let v = norm_v.clamp(0.0, 1.0);
    let v2 = v * v;
    let v3 = v2 * v;
    let v4 = v3 * v;
    let v5 = v4 * v;
    LIION_POLY[0] * v5
        + LIION_POLY[1] * v4
        + LIION_POLY[2] * v3
        + LIION_POLY[3] * v2
        + LIION_POLY[4] * v
}

fn lipo_ocv_to_soc(v_cell: f64) -> f64 {
    let first = LIPO_OCV_POINTS[0];
    if v_cell <= first.0 {
        return first.1;
    }
    for pair in LIPO_OCV_POINTS.windows(2) {
        let (v0, s0) = pair[0];
        let (v1, s1) = pair[1];
        if v_cell <= v1 {
            let t = (v_cell - v0) / (v1 - v0);
            return s0 + t * (s1 - s0);
        }
    }
    LIPO_OCV_POINTS[LIPO_OCV_POINTS.len() - 1].1
}

fn map_range(x: f64, in_min: f64, in_max: f64, out_min: f64, out_max: f64) -> f64 {
    (x - in_min) * (out_max - out_min) / (in_max - in_min) + out_min
}

fn bin_bounds(v_min: f64, v_max: f64, bin: usize) -> (f64, f64) {
    #[allow(clippy::cast_precision_loss)]
    let dv = (v_max - v_min) / (BATTERY_OCV_BINS as f64);
    #[allow(clippy::cast_precision_loss)]
    let v0 = v_min + (bin as f64) * dv;
    (v0, v0 + dv)
}

fn bin_overlap(v_min: f64, v_max: f64, bin: usize, v_end: f64, v_start: f64) -> f64 {
    let (b0, b1) = bin_bounds(v_min, v_max, bin);
    let dv = b1 - b0;
    let lo = v_end.max(b0);
    let hi = v_start.min(b1);
    if hi > lo && dv > 0.0 {
        (hi - lo) / dv
    } else {
        0.0
    }
}

fn prior_bin_ah(chemistry: BatteryEstimatorChemistry, q_usable: f64, bin: usize) -> f64 {
    let Some((v_min, v_max)) = chemistry.ocv_voltage_window() else {
        return 0.0;
    };
    let (v0, v1) = bin_bounds(v_min, v_max, bin);
    let s0 = chemistry.static_ocv_to_soc(v0).unwrap_or(0.0);
    let s1 = chemistry.static_ocv_to_soc(v1).unwrap_or(0.0);
    let ds = (s1 - s0).max(MIN_PRIOR_BIN_DS);
    ds * q_usable
}

fn bin_conf(p: f64) -> f64 {
    ((1.0 - p) / (1.0 - BATTERY_OCV_PMIN)).clamp(0.0, 1.0)
}

fn p_to_f64(p16: u16) -> f64 {
    f64::from(p16) / 65_535.0
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn f64_to_p(p: f64) -> u16 {
    if !p.is_finite() {
        return u16::MAX;
    }
    (p.clamp(BATTERY_OCV_PMIN, 1.0) * 65_535.0).round() as u16
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn round_f64_to_u16(value: f64) -> u16 {
    if !value.is_finite() || value <= 0.0 {
        return 0;
    }
    value.round().clamp(0.0, f64::from(u16::MAX)) as u16
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn round_f64_to_u32(value: f64) -> u32 {
    if !value.is_finite() || value <= 0.0 {
        return 0;
    }
    value.round().clamp(0.0, f64::from(u32::MAX)) as u32
}

pub(crate) fn rated_ah_to_milli_ah(rated_ah: f64) -> Option<u32> {
    if !rated_ah.is_finite() || rated_ah <= 0.0 {
        return None;
    }
    let scaled = (rated_ah * 1_000.0).round();
    if !scaled.is_finite() || scaled < 1.0 || scaled > f64::from(u32::MAX) {
        return None;
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    Some(scaled as u32)
}

/// Voltage evaluation output from [`BatteryOcvCurve::eval_v`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BatteryOcvEval {
    /// Normalized charge state of charge in `0.0..=1.0`.
    pub ah_soc: f64,
    /// Normalized remaining energy fraction in `0.0..=1.0`.
    pub wh_level: f64,
    /// Remaining pack energy in watt-hours.
    pub wh_remaining: f64,
}

/// Energy evaluation output from [`BatteryOcvCurve::eval_soc`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BatteryOcvEnergyEval {
    /// Normalized remaining energy fraction in `0.0..=1.0`.
    pub wh_level: f64,
    /// Remaining pack energy in watt-hours.
    pub wh_remaining: f64,
}

/// Compact exported 20-bin cumulative OCV curve for fast, allocation-free evaluation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BatteryOcvCurve {
    /// Normalized cumulative charge per bin (`0..=65535`).
    pub q_cum: [u16; BATTERY_OCV_BINS],
    /// Normalized cumulative energy per bin (`0..=65535`).
    pub wh_cum: [u16; BATTERY_OCV_BINS],
    /// Total effective usable capacity across the chemistry's voltage window (Ah).
    pub q_total: f64,
    /// Total effective pack energy across the chemistry's voltage window (Wh).
    pub wh_total: f64,
    /// Series cell count this curve applies to.
    pub cells: u8,
    /// Battery chemistry this curve applies to.
    pub chemistry: BatteryEstimatorChemistry,
    /// Whether the curve is enabled, sufficiently covered (`>= 25%`), and numerically valid.
    pub valid: bool,
}

impl Default for BatteryOcvCurve {
    fn default() -> Self {
        Self {
            q_cum: [0; BATTERY_OCV_BINS],
            wh_cum: [0; BATTERY_OCV_BINS],
            q_total: 0.0,
            wh_total: 0.0,
            cells: 0,
            chemistry: BatteryEstimatorChemistry::Unknown,
            valid: false,
        }
    }
}

impl BatteryOcvCurve {
    /// Returns whether this curve is valid and matches the supplied pack chemistry and cells.
    #[must_use]
    pub fn matches(&self, chemistry: BatteryEstimatorChemistry, cells: u8) -> bool {
        self.valid
            && self.chemistry == chemistry
            && self.cells == cells
            && self.chemistry.ocv_voltage_window().is_some()
            && self.q_total.is_finite()
            && self.q_total > 0.0
            && self.wh_total.is_finite()
            && self.wh_total > 0.0
            && self.q_cum[BATTERY_OCV_BINS - 1] > 0
            && self.wh_cum[BATTERY_OCV_BINS - 1] > 0
    }

    /// Evaluates charge `SoC`, energy fraction, and remaining Wh at per-cell voltage `v_cell`.
    #[must_use]
    pub fn eval_v(
        &self,
        chemistry: BatteryEstimatorChemistry,
        cells: u8,
        v_cell: f64,
    ) -> Option<BatteryOcvEval> {
        if !self.matches(chemistry, cells) || !v_cell.is_finite() {
            return None;
        }
        let (v_min, v_max) = chemistry.ocv_voltage_window()?;
        #[allow(clippy::cast_precision_loss)]
        let bins_f = BATTERY_OCV_BINS as f64;
        let pos = ((v_cell - v_min) * (bins_f / (v_max - v_min))).clamp(0.0, bins_f);
        let (q_norm, wh_norm) = if pos >= bins_f {
            (1.0, 1.0)
        } else {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let i = (pos.floor() as usize).min(BATTERY_OCV_BINS - 1);
            #[allow(clippy::cast_precision_loss)]
            let frac = pos - (i as f64);
            let q_lo = if i > 0 { self.q_cum[i - 1] } else { 0 };
            let wh_lo = if i > 0 { self.wh_cum[i - 1] } else { 0 };
            let q =
                (f64::from(q_lo) + frac * f64::from(self.q_cum[i].saturating_sub(q_lo))) / 65_535.0;
            let w = (f64::from(wh_lo) + frac * f64::from(self.wh_cum[i].saturating_sub(wh_lo)))
                / 65_535.0;
            (q.clamp(0.0, 1.0), w.clamp(0.0, 1.0))
        };
        Some(BatteryOcvEval {
            ah_soc: q_norm,
            wh_level: wh_norm,
            wh_remaining: wh_norm * self.wh_total,
        })
    }

    /// Evaluates normalized energy fraction and remaining Wh from charge `SoC` and Ah remaining.
    ///
    /// Pass a negative `ah_left` to skip the `ah_left / (ah_soc * q_total)` ratio scaling,
    /// matching VESC `batt_ocv_eval_soc`.
    #[must_use]
    pub fn eval_soc(
        &self,
        chemistry: BatteryEstimatorChemistry,
        cells: u8,
        ah_soc: f64,
        ah_left: f64,
    ) -> Option<BatteryOcvEnergyEval> {
        if !self.matches(chemistry, cells) || !ah_soc.is_finite() || !ah_left.is_finite() {
            return None;
        }
        let ah_soc = ah_soc.clamp(0.0, 1.0);
        let q_scaled = ah_soc * 65_535.0;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let q_floor = q_scaled.floor() as u32;
        let q_ceil = q_floor.saturating_add(u32::from(q_scaled > f64::from(q_floor)));
        let mut lo = 0_usize;
        let mut hi = BATTERY_OCV_BINS - 1;
        while lo < hi {
            let mid = usize::midpoint(lo, hi);
            if u32::from(self.q_cum[mid]) < q_ceil {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        let q_lo = if lo > 0 { self.q_cum[lo - 1] } else { 0 };
        let wh_lo = if lo > 0 { self.wh_cum[lo - 1] } else { 0 };
        let dq = self.q_cum[lo].saturating_sub(q_lo);
        let frac = if dq > 0 {
            (q_scaled - f64::from(q_lo)) / f64::from(dq)
        } else {
            0.0
        };
        let mut wh_norm =
            (f64::from(wh_lo) + frac * f64::from(self.wh_cum[lo].saturating_sub(wh_lo))) / 65_535.0;
        let q_target = ah_soc * self.q_total;
        if q_target > 1e-4 && ah_left >= 0.0 {
            wh_norm *= ah_left / q_target;
        }
        let wh_norm = wh_norm.clamp(0.0, 1.0);
        Some(BatteryOcvEnergyEval {
            wh_level: wh_norm,
            wh_remaining: wh_norm * self.wh_total,
        })
    }
}

/// Validation failure returned when restoring a [`BatteryOcvLearner`] from a snapshot.
#[derive(Clone, Copy, Debug, Error, Eq, PartialEq)]
pub enum BatteryOcvSnapshotError {
    /// Snapshot or expected pack configuration does not support OCV learning.
    #[error("battery pack does not support OCV learning")]
    UnsupportedPack,
    /// Snapshot chemistry does not match the expected pack chemistry.
    #[error("OCV snapshot chemistry mismatch")]
    ChemistryMismatch,
    /// Snapshot series cell count does not match the expected pack.
    #[error("OCV snapshot series cell count mismatch")]
    CellsMismatch,
    /// Snapshot rated capacity does not match the expected pack.
    #[error("OCV snapshot rated capacity mismatch")]
    CapacityMismatch,
    /// One or more stored bin capacities are out of the valid learned range.
    #[error("OCV snapshot bin capacity out of range")]
    InvalidBinCapacity,
    /// One or more stored bin variances are below [`BATTERY_OCV_PMIN`].
    #[error("OCV snapshot bin variance out of range")]
    InvalidBinVariance,
}

/// Plain persistence record for SQLite storage of a [`BatteryOcvLearner`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BatteryOcvSnapshot {
    /// Pack battery chemistry.
    pub chemistry: BatteryEstimatorChemistry,
    /// Pack series cell count.
    pub cells: u8,
    /// Rated pack capacity in milliamp-hours.
    pub rated_ah_milliamp_hours: u32,
    /// Number of accepted Kalman updates.
    pub update_count: u16,
    /// Learned per-bin capacity in microamp-hours.
    pub q_bins_microamp_hours: [u32; BATTERY_OCV_BINS],
    /// Normalized per-bin diagonal variance encoded in `0..=65535`.
    pub p_bins: [u16; BATTERY_OCV_BINS],
}

/// Online 20-bin diagonal-Kalman OCV curve learner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BatteryOcvLearner {
    q: [f64; BATTERY_OCV_BINS],
    p: [u16; BATTERY_OCV_BINS],
    rated_ah: f64,
    q_usable: f64,
    update_count: u16,
    cells: u8,
    chemistry: BatteryEstimatorChemistry,
}

impl BatteryOcvLearner {
    /// Returns whether online OCV learning supports the given pack configuration.
    #[must_use]
    pub fn pack_supported(chemistry: BatteryEstimatorChemistry, cells: u8, rated_ah: f64) -> bool {
        chemistry.supports_ocv_learning() && cells > 0 && chemistry.usable_ah(rated_ah) > 0.0
    }

    /// Initializes a new learner seeded from the chemistry's static OCV prior.
    ///
    /// Returns `None` if the pack configuration is not supported for OCV learning.
    #[must_use]
    pub fn new(chemistry: BatteryEstimatorChemistry, cells: u8, rated_ah: f64) -> Option<Self> {
        if !Self::pack_supported(chemistry, cells, rated_ah) {
            return None;
        }
        let q_usable = chemistry.usable_ah(rated_ah);
        let mut q = [0.0; BATTERY_OCV_BINS];
        for (i, slot) in q.iter_mut().enumerate() {
            *slot = prior_bin_ah(chemistry, q_usable, i);
        }
        Some(Self {
            q,
            p: [u16::MAX; BATTERY_OCV_BINS],
            rated_ah,
            q_usable,
            update_count: 0,
            cells,
            chemistry,
        })
    }

    /// Returns the pack chemistry owned by this learner.
    #[must_use]
    pub const fn chemistry(&self) -> BatteryEstimatorChemistry {
        self.chemistry
    }

    /// Returns the series cell count owned by this learner.
    #[must_use]
    pub const fn cells(&self) -> u8 {
        self.cells
    }

    /// Returns the rated pack capacity in amp-hours.
    #[must_use]
    pub const fn rated_ah(&self) -> f64 {
        self.rated_ah
    }

    /// Returns the chemistry-adjusted usable capacity in amp-hours.
    #[must_use]
    pub const fn q_usable(&self) -> f64 {
        self.q_usable
    }

    /// Returns the number of accepted Kalman updates applied to this learner.
    #[must_use]
    pub const fn update_count(&self) -> u16 {
        self.update_count
    }

    /// Returns the current learned capacity per bin in amp-hours.
    #[must_use]
    pub const fn q_bins(&self) -> &[f64; BATTERY_OCV_BINS] {
        &self.q
    }

    /// Returns the current encoded diagonal variance per bin (`0..=65535`).
    #[must_use]
    pub const fn p_bins(&self) -> &[u16; BATTERY_OCV_BINS] {
        &self.p
    }

    /// Applies an unweighted (`weight = 1.0`) discharge segment observation.
    pub fn observe(&mut self, v_start_cell: f64, v_end_cell: f64, delta_ah: f64) -> bool {
        self.observe_weighted(v_start_cell, v_end_cell, delta_ah, 1.0)
    }

    /// Applies a weighted diagonal-Kalman discharge segment observation.
    ///
    /// Returns `true` when the observation passes sanity checks and updates the bin state.
    pub fn observe_weighted(
        &mut self,
        mut v_start_cell: f64,
        mut v_end_cell: f64,
        delta_ah: f64,
        weight: f64,
    ) -> bool {
        let Some((v_min, v_max)) = self.chemistry.ocv_voltage_window() else {
            return false;
        };
        if !v_start_cell.is_finite()
            || !v_end_cell.is_finite()
            || !delta_ah.is_finite()
            || !weight.is_finite()
            || weight <= 0.0
            || weight > 1.0
            || v_start_cell <= v_end_cell
            || v_end_cell < (v_min - OCV_V_END_MARGIN_V)
            || v_start_cell > (v_max + OCV_V_START_MARGIN_V)
            || delta_ah < OCV_MIN_DQ_FRAC * self.q_usable
        {
            return false;
        }
        v_start_cell = v_start_cell.clamp(v_min, v_max);
        v_end_cell = v_end_cell.clamp(v_min, v_max);
        if (v_start_cell - v_end_cell) < OCV_MIN_DV_CELL_V {
            return false;
        }

        let mut q_pred = 0.0;
        let mut q_prior = 0.0;
        let mut s_var = 0.0;
        for i in 0..BATTERY_OCV_BINS {
            let f = bin_overlap(v_min, v_max, i, v_end_cell, v_start_cell);
            q_pred += f * self.q[i];
            q_prior += f * prior_bin_ah(self.chemistry, self.q_usable, i);
            s_var += f * f * p_to_f64(self.p[i]);
        }
        if q_prior <= 1e-4
            || delta_ah < OCV_SANITY_MIN_RATIO * q_prior
            || delta_ah > OCV_SANITY_MAX_RATIO * q_prior
        {
            return false;
        }

        let denom = s_var + OCV_MEAS_VARIANCE;
        let innov = delta_ah - q_pred;
        for i in 0..BATTERY_OCV_BINS {
            let f = bin_overlap(v_min, v_max, i, v_end_cell, v_start_cell);
            if f <= 0.0 {
                continue;
            }
            let p_old = p_to_f64(self.p[i]);
            let k = (weight * f * p_old) / denom;
            let q_min = OCV_BIN_FLOOR_FRAC * prior_bin_ah(self.chemistry, self.q_usable, i);
            self.q[i] = (self.q[i] + k * innov).max(q_min);
            let p_new = ((1.0 - k * f) * p_old).max(BATTERY_OCV_PMIN);
            self.p[i] = f64_to_p(p_new);
        }
        self.update_count = self.update_count.saturating_add(1);
        true
    }

    /// Exports a monotonic cumulative OCV curve and returns the bin confidence coverage (`0.0..=1.0`).
    ///
    /// The exported curve has `valid == true` only when `enabled` is true, coverage is at least
    /// [`BATTERY_OCV_ACTIVE_MIN_COVERAGE`], and both total charge and energy are positive.
    #[must_use]
    pub fn export(&self, enabled: bool) -> (f64, BatteryOcvCurve) {
        let Some((v_min, v_max)) = self.chemistry.ocv_voltage_window() else {
            return (0.0, BatteryOcvCurve::default());
        };
        let mut conf_sum = 0.0;
        let mut q_obs = 0.0;
        let mut q_pri_obs = 0.0;
        for i in 0..BATTERY_OCV_BINS {
            let conf = bin_conf(p_to_f64(self.p[i]));
            let pri = prior_bin_ah(self.chemistry, self.q_usable, i);
            conf_sum += conf;
            q_obs += conf * self.q[i];
            q_pri_obs += conf * pri;
        }
        #[allow(clippy::cast_precision_loss)]
        let cov = conf_sum / (BATTERY_OCV_BINS as f64);
        let alpha = if q_pri_obs > 1e-4 {
            q_obs / q_pri_obs
        } else {
            1.0
        }
        .clamp(OCV_ALPHA_MIN, OCV_ALPHA_MAX);

        let mut q_tot = 0.0;
        let mut wh_tot = 0.0;
        for i in 0..BATTERY_OCV_BINS {
            let conf = bin_conf(p_to_f64(self.p[i]));
            let pri = prior_bin_ah(self.chemistry, self.q_usable, i);
            let q_eff = conf * self.q[i] + (1.0 - conf) * (alpha * pri);
            let (b0, b1) = bin_bounds(v_min, v_max, i);
            let bin_pack_v = f64::midpoint(b0, b1) * f64::from(self.cells);
            q_tot += q_eff;
            wh_tot += q_eff * bin_pack_v;
        }

        let mut q_cum = [0_u16; BATTERY_OCV_BINS];
        let mut wh_cum = [0_u16; BATTERY_OCV_BINS];
        if q_tot > 0.0 && wh_tot > 0.0 {
            let mut q_run = 0.0;
            let mut wh_run = 0.0;
            let mut q_prev = 0_u16;
            let mut wh_prev = 0_u16;
            for i in 0..BATTERY_OCV_BINS {
                let conf = bin_conf(p_to_f64(self.p[i]));
                let pri = prior_bin_ah(self.chemistry, self.q_usable, i);
                let q_eff = conf * self.q[i] + (1.0 - conf) * (alpha * pri);
                let (b0, b1) = bin_bounds(v_min, v_max, i);
                let bin_pack_v = f64::midpoint(b0, b1) * f64::from(self.cells);
                q_run += q_eff;
                wh_run += q_eff * bin_pack_v;
                let mut qv = if i == BATTERY_OCV_BINS - 1 {
                    u16::MAX
                } else {
                    round_f64_to_u16((q_run / q_tot) * 65_535.0)
                };
                let mut whv = if i == BATTERY_OCV_BINS - 1 {
                    u16::MAX
                } else {
                    round_f64_to_u16((wh_run / wh_tot) * 65_535.0)
                };
                if qv < q_prev {
                    qv = q_prev;
                }
                if whv < wh_prev {
                    whv = wh_prev;
                }
                q_cum[i] = qv;
                wh_cum[i] = whv;
                q_prev = qv;
                wh_prev = whv;
            }
        }

        let curve = BatteryOcvCurve {
            q_cum,
            wh_cum,
            q_total: q_tot,
            wh_total: wh_tot,
            cells: self.cells,
            chemistry: self.chemistry,
            valid: enabled && cov >= BATTERY_OCV_ACTIVE_MIN_COVERAGE && q_tot > 0.0 && wh_tot > 0.0,
        };
        (cov, curve)
    }

    /// Serializes the learner into a plain SQLite-friendly [`BatteryOcvSnapshot`].
    #[must_use]
    pub fn to_snapshot(&self) -> BatteryOcvSnapshot {
        let mut q_bins_microamp_hours = [0_u32; BATTERY_OCV_BINS];
        for (dst, &q_ah) in q_bins_microamp_hours.iter_mut().zip(self.q.iter()) {
            *dst = round_f64_to_u32(q_ah * 1_000_000.0);
        }
        BatteryOcvSnapshot {
            chemistry: self.chemistry,
            cells: self.cells,
            rated_ah_milliamp_hours: rated_ah_to_milli_ah(self.rated_ah).unwrap_or(0),
            update_count: self.update_count,
            q_bins_microamp_hours,
            p_bins: self.p,
        }
    }

    /// Validates and restores a learner from a persisted [`BatteryOcvSnapshot`].
    ///
    /// # Errors
    ///
    /// Returns [`BatteryOcvSnapshotError`] when the snapshot or expected pack is unsupported,
    /// belongs to a different chemistry/cell-count/capacity, or contains out-of-range bins.
    pub fn from_snapshot(
        snapshot: &BatteryOcvSnapshot,
        expected_chemistry: BatteryEstimatorChemistry,
        expected_cells: u8,
        expected_rated_ah: f64,
    ) -> Result<Self, BatteryOcvSnapshotError> {
        let Some(expected_milli_ah) = rated_ah_to_milli_ah(expected_rated_ah) else {
            return Err(BatteryOcvSnapshotError::UnsupportedPack);
        };
        if !Self::pack_supported(expected_chemistry, expected_cells, expected_rated_ah) {
            return Err(BatteryOcvSnapshotError::UnsupportedPack);
        }
        if snapshot.chemistry != expected_chemistry {
            return Err(BatteryOcvSnapshotError::ChemistryMismatch);
        }
        if snapshot.cells != expected_cells {
            return Err(BatteryOcvSnapshotError::CellsMismatch);
        }
        if snapshot.rated_ah_milliamp_hours != expected_milli_ah {
            return Err(BatteryOcvSnapshotError::CapacityMismatch);
        }
        let p_min_u16 = f64_to_p(BATTERY_OCV_PMIN);
        let q_usable = expected_chemistry.usable_ah(expected_rated_ah);
        let mut q = [0.0; BATTERY_OCV_BINS];
        for i in 0..BATTERY_OCV_BINS {
            if snapshot.p_bins[i] < p_min_u16 {
                return Err(BatteryOcvSnapshotError::InvalidBinVariance);
            }
            let q_ah = f64::from(snapshot.q_bins_microamp_hours[i]) / 1_000_000.0;
            let q_min = OCV_BIN_FLOOR_FRAC * prior_bin_ah(expected_chemistry, q_usable, i);
            if !q_ah.is_finite() || q_ah + 1e-6 < q_min || q_ah > q_usable {
                return Err(BatteryOcvSnapshotError::InvalidBinCapacity);
            }
            q[i] = q_ah.max(q_min);
        }
        Ok(Self {
            q,
            p: snapshot.p_bins,
            rated_ah: expected_rated_ah,
            q_usable,
            update_count: snapshot.update_count,
            cells: expected_cells,
            chemistry: expected_chemistry,
        })
    }
}

/// One telemetry sample supplied to [`BatteryOcvCollector::step`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BatteryOcvCollectSample {
    /// Measured pack terminal voltage in volts.
    pub v_in: f64,
    /// Optional ESR-compensated pack voltage in volts (`None` when unavailable or invalid).
    pub v_comp: Option<f64>,
    /// Total battery current in amps (positive = discharge, negative = charge/regen).
    pub i_batt_tot: f64,
    /// Net discharged amp-hours over this step (positive = discharge, negative = charge/regen).
    pub delta_ah_net: f64,
    /// Elapsed time since the previous sample in seconds.
    pub dt_s: f64,
    /// Whether the underlying measurements are valid.
    pub meas_valid: bool,
    /// Whether a controller fault is active.
    pub fault_active: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct FilteredCellVoltage {
    value: f64,
    dv_dt: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct TripState {
    v_start_cell: f64,
    in_trip: bool,
    trip_ah: f64,
    trip_ah_comp: f64,
    trip_s: f64,
    trip_weight: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct LoadAnchor {
    v_cell: f64,
    ah: f64,
    ah_comp: f64,
    elapsed_s: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct LoadFilter {
    i_filt: f64,
    v_filt: f64,
    stable_s: f64,
}

/// Allocation-free rest-to-rest and steady-load observation collector for [`BatteryOcvLearner`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BatteryOcvCollector {
    v_filt: Option<FilteredCellVoltage>,
    trip: Option<TripState>,
    load_anchor: Option<LoadAnchor>,
    load_filter: Option<LoadFilter>,
    rest_time_s: f64,
    rest_v_ref: f64,
    rest_qualified: bool,
    endpoint_done: bool,
}

impl BatteryOcvCollector {
    /// Creates an empty collector with no active rest anchor or trip state.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            v_filt: None,
            trip: None,
            load_anchor: None,
            load_filter: None,
            rest_time_s: 0.0,
            rest_v_ref: 0.0,
            rest_qualified: false,
            endpoint_done: false,
        }
    }

    /// Clears all collector filters, dwell timers, and open trip anchors.
    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Returns whether the pack is currently qualified at rest.
    #[must_use]
    pub const fn is_rest_qualified(&self) -> bool {
        self.rest_qualified
    }

    /// Returns whether the collector holds an active rest anchor for a trip segment.
    #[must_use]
    pub const fn has_anchor(&self) -> bool {
        self.trip.is_some()
    }

    /// Returns the accumulated rest dwell time in seconds.
    #[must_use]
    pub const fn rest_time_s(&self) -> f64 {
        self.rest_time_s
    }

    /// Returns the accumulated discharged amp-hours for the active rest-to-rest trip.
    #[must_use]
    pub const fn trip_ah(&self) -> f64 {
        match self.trip {
            Some(trip) => trip.trip_ah,
            None => 0.0,
        }
    }

    /// Returns the Kalman weight that will be applied to the next rest-to-rest observation.
    #[must_use]
    pub const fn trip_weight(&self) -> f64 {
        match self.trip {
            Some(trip) => trip.trip_weight,
            None => 1.0,
        }
    }

    /// Returns the accumulated discharged amp-hours for the active steady-load segment.
    #[must_use]
    pub const fn load_ah(&self) -> f64 {
        match self.load_anchor {
            Some(anchor) => anchor.ah,
            None => 0.0,
        }
    }

    /// Returns the accumulated steady-load stability dwell in seconds.
    #[must_use]
    pub const fn load_stable_s(&self) -> f64 {
        match self.load_filter {
            Some(filter) => filter.stable_s,
            None => 0.0,
        }
    }

    /// Advances the collector by one sample and returns `true` if a learner update was emitted.
    pub fn step(
        &mut self,
        learner: &mut BatteryOcvLearner,
        sample: BatteryOcvCollectSample,
    ) -> bool {
        if !sample.dt_s.is_finite() || sample.dt_s <= 0.0 || learner.cells == 0 {
            return false;
        }
        if !sample.meas_valid
            || sample.fault_active
            || !sample.v_in.is_finite()
            || sample.v_in <= 0.0
            || !sample.i_batt_tot.is_finite()
            || !sample.delta_ah_net.is_finite()
        {
            self.abort_trip();
            self.reset_rest();
            self.v_filt = None;
            return false;
        }

        let (v_cell_filt, dv_cell_dt) = self.update_v_filt(
            sample.v_in / f64::from(learner.cells),
            REST_VFILT_TAU_S,
            sample.dt_s,
        );

        let idle = sample.i_batt_tot.abs() < BATTERY_OCV_REST_CURRENT_A
            && (sample.delta_ah_net.abs() * 3_600.0) < (BATTERY_OCV_REST_CURRENT_A * sample.dt_s);

        if let Some(ref mut trip) = self.trip {
            if !idle {
                trip.in_trip = true;
            }
            if trip.in_trip {
                let y = sample.delta_ah_net - trip.trip_ah_comp;
                let t = trip.trip_ah + y;
                trip.trip_ah_comp = (t - trip.trip_ah) - y;
                trip.trip_ah = t;
                trip.trip_s += sample.dt_s;
                if trip.trip_s > BATTERY_OCV_MAX_TRIP_S {
                    self.abort_trip();
                }
            }
        }

        let load_emitted = self.observe_steady_load(learner, sample);

        if !idle || sample.dt_s > MAX_COLLECT_DT_S {
            self.reset_rest();
            return load_emitted;
        }

        // Reject rest if cell voltage drifts more than 4 mV from rest-start reference.
        if self.rest_time_s <= 0.0 {
            self.rest_v_ref = v_cell_filt;
        } else if (v_cell_filt - self.rest_v_ref).abs() > BATTERY_OCV_REST_DRIFT_V {
            self.reset_rest();
            self.rest_v_ref = v_cell_filt;
            return false;
        }

        self.rest_time_s += sample.dt_s;
        let qual = self.rest_time_s >= BATTERY_OCV_REST_DWELL_S
            && dv_cell_dt.abs() < BATTERY_OCV_REST_DVDT_V_S;
        self.rest_qualified = qual;
        if !qual {
            self.endpoint_done = false;
            return false;
        }

        let mut emitted = false;
        if !self.endpoint_done {
            if let Some(trip) = self.trip
                && trip.in_trip
            {
                let weight = if trip.trip_weight > 0.0 {
                    trip.trip_weight
                } else {
                    1.0
                };
                emitted =
                    learner.observe_weighted(trip.v_start_cell, v_cell_filt, trip.trip_ah, weight);
            }
            self.trip = Some(TripState {
                v_start_cell: v_cell_filt,
                in_trip: false,
                trip_ah: 0.0,
                trip_ah_comp: 0.0,
                trip_s: 0.0,
                trip_weight: 1.0,
            });
            self.load_anchor = Some(LoadAnchor {
                v_cell: v_cell_filt,
                ah: 0.0,
                ah_comp: 0.0,
                elapsed_s: 0.0,
            });
            self.load_filter = None;
            self.endpoint_done = true;
        } else if let Some(ref mut trip) = self.trip
            && !trip.in_trip
        {
            // Track slow resting drift (e.g. trickle charging) until departure.
            trip.v_start_cell = v_cell_filt;
            if let Some(ref mut anchor) = self.load_anchor {
                anchor.v_cell = v_cell_filt;
            }
        }
        emitted
    }

    fn update_v_filt(&mut self, v_cell: f64, tau_s: f64, dt_s: f64) -> (f64, f64) {
        let mut value = self.v_filt.map_or(0.0, |f| f.value);
        let mut dv_dt = self.v_filt.map_or(0.0, |f| f.dv_dt);
        let mut valid = self.v_filt.is_some();
        let _ = v_filt_step(&mut value, &mut dv_dt, &mut valid, v_cell, tau_s, dt_s);
        if valid {
            self.v_filt = Some(FilteredCellVoltage { value, dv_dt });
            (value, dv_dt)
        } else {
            self.v_filt = None;
            (0.0, 0.0)
        }
    }

    fn reset_rest(&mut self) {
        self.rest_time_s = 0.0;
        self.rest_v_ref = 0.0;
        self.rest_qualified = false;
        self.endpoint_done = false;
    }

    fn abort_trip(&mut self) {
        self.trip = None;
        self.load_anchor = None;
        self.load_filter = None;
    }

    fn observe_steady_load(
        &mut self,
        learner: &mut BatteryOcvLearner,
        sample: BatteryOcvCollectSample,
    ) -> bool {
        if let Some(ref mut anchor) = self.load_anchor
            && sample.delta_ah_net > 0.0
        {
            let y = sample.delta_ah_net - anchor.ah_comp;
            let t = anchor.ah + y;
            anchor.ah_comp = (t - anchor.ah) - y;
            anchor.ah = t;
            anchor.elapsed_s += sample.dt_s;
            if !anchor.ah.is_finite() {
                self.load_anchor = None;
            }
        }

        let valid_v_comp = sample.v_comp.filter(|v| v.is_finite() && *v > 0.0);
        let Some(v_comp) = valid_v_comp.filter(|_| {
            sample.i_batt_tot >= BATTERY_OCV_LOAD_CURRENT_MIN_A
                && sample.delta_ah_net > 0.0
                && sample.dt_s <= MAX_COLLECT_DT_S
        }) else {
            self.load_filter = None;
            if sample.delta_ah_net < 0.0 || sample.i_batt_tot < 0.0 {
                self.load_anchor = None;
            }
            return false;
        };

        let v_cell = v_comp / f64::from(learner.cells);
        let (load_v_filt, load_stable_s) = if let Some(ref mut filter) = self.load_filter {
            let current_ref = filter.i_filt;
            let tol_a = LOAD_CURRENT_TOL_A.max(current_ref.abs() * LOAD_CURRENT_TOL_FRAC);
            if (sample.i_batt_tot - current_ref).abs() <= tol_a {
                filter.stable_s += sample.dt_s;
            } else {
                filter.stable_s = 0.0;
            }
            filter.i_filt +=
                lp_alpha(LOAD_IFILT_TAU_S, sample.dt_s) * (sample.i_batt_tot - filter.i_filt);
            filter.v_filt += lp_alpha(LOAD_VFILT_TAU_S, sample.dt_s) * (v_cell - filter.v_filt);
            (filter.v_filt, filter.stable_s)
        } else {
            self.load_filter = Some(LoadFilter {
                i_filt: sample.i_batt_tot,
                v_filt: v_cell,
                stable_s: 0.0,
            });
            (v_cell, 0.0)
        };

        if load_stable_s < BATTERY_OCV_LOAD_SETTLE_S {
            return false;
        }

        let Some(ref mut anchor) = self.load_anchor else {
            self.load_anchor = Some(LoadAnchor {
                v_cell: load_v_filt,
                ah: 0.0,
                ah_comp: 0.0,
                elapsed_s: 0.0,
            });
            return false;
        };

        if anchor.ah >= OCV_MIN_DQ_FRAC * learner.q_usable
            && (anchor.v_cell - load_v_filt) >= OCV_MIN_DV_CELL_V
        {
            let emitted = learner.observe_weighted(
                anchor.v_cell,
                load_v_filt,
                anchor.ah,
                BATTERY_OCV_LOAD_WEIGHT,
            );
            if emitted {
                *anchor = LoadAnchor {
                    v_cell: load_v_filt,
                    ah: 0.0,
                    ah_comp: 0.0,
                    elapsed_s: 0.0,
                };
                if let Some(ref mut trip) = self.trip {
                    trip.v_start_cell = load_v_filt;
                    trip.trip_ah = 0.0;
                    trip.trip_ah_comp = 0.0;
                    trip.trip_s = 0.0;
                    trip.trip_weight = BATTERY_OCV_LOAD_REST_WEIGHT;
                }
            }
            return emitted;
        }

        if anchor.elapsed_s > BATTERY_OCV_MAX_TRIP_S {
            *anchor = LoadAnchor {
                v_cell: load_v_filt,
                ah: 0.0,
                ah_comp: 0.0,
                elapsed_s: 0.0,
            };
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_near(actual: f64, expected: f64, tol: f64) {
        assert!(
            actual.is_finite() && (actual - expected).abs() <= tol,
            "got {actual:.8}, expected {expected:.8} (tol {tol:.8})"
        );
    }

    #[test]
    fn liion_polynomial_matches_vesc_reference() {
        assert_near(liion_norm_v_to_capacity(-0.5), 0.0, 1e-9);
        assert_near(liion_norm_v_to_capacity(0.0), 0.0, 1e-9);
        assert_near(liion_norm_v_to_capacity(0.25), 0.147_836_17, 1e-6);
        assert_near(liion_norm_v_to_capacity(0.50), 0.389_703_91, 1e-6);
        assert_near(liion_norm_v_to_capacity(0.75), 0.732_591_61, 1e-6);
        assert_near(liion_norm_v_to_capacity(1.0), 0.999_587, 1e-6);
        assert_near(liion_norm_v_to_capacity(1.5), 0.999_587, 1e-6);
    }

    #[test]
    fn chemistry_policies_windows_and_usable_capacity() {
        assert_eq!(
            BatteryEstimatorChemistry::LiIon.policy(),
            BatterySocPolicy::FullHybrid
        );
        assert_eq!(
            BatteryEstimatorChemistry::LiPo.policy(),
            BatterySocPolicy::FullHybrid
        );
        assert_eq!(
            BatteryEstimatorChemistry::LiFePO4.policy(),
            BatterySocPolicy::KneeOnly
        );
        assert_eq!(
            BatteryEstimatorChemistry::LeadAcid.policy(),
            BatterySocPolicy::VoltageOnly
        );
        assert_eq!(
            BatteryEstimatorChemistry::Unknown.policy(),
            BatterySocPolicy::Unsupported
        );

        assert_near(BatteryEstimatorChemistry::LiIon.usable_ah(10.0), 8.5, 1e-9);
        assert_near(BatteryEstimatorChemistry::LiPo.usable_ah(10.0), 9.5, 1e-9);
        assert_near(
            BatteryEstimatorChemistry::LiFePO4.usable_ah(10.0),
            10.0,
            1e-9,
        );
        assert_near(
            BatteryEstimatorChemistry::LeadAcid.usable_ah(10.0),
            10.0,
            1e-9,
        );
        assert_near(
            BatteryEstimatorChemistry::Unknown.usable_ah(10.0),
            0.0,
            1e-9,
        );
        assert_near(
            BatteryEstimatorChemistry::LiIon.usable_ah(f64::NAN),
            0.0,
            1e-9,
        );
        assert_near(BatteryEstimatorChemistry::LiPo.usable_ah(-1.0), 0.0, 1e-9);

        assert_eq!(
            BatteryEstimatorChemistry::LiIon.ocv_voltage_window(),
            Some((3.20, 4.20))
        );
        assert_eq!(
            BatteryEstimatorChemistry::LiPo.ocv_voltage_window(),
            Some((3.30, 4.20))
        );
        assert_eq!(
            BatteryEstimatorChemistry::LiFePO4.ocv_voltage_window(),
            Some((2.60, 3.60))
        );
        assert_eq!(
            BatteryEstimatorChemistry::LeadAcid.ocv_voltage_window(),
            Some((2.10, 2.36))
        );
        assert_eq!(
            BatteryEstimatorChemistry::Unknown.ocv_voltage_window(),
            None
        );

        assert!(BatteryEstimatorChemistry::LiIon.supports_ocv_learning());
        assert!(BatteryEstimatorChemistry::LiPo.supports_ocv_learning());
        assert!(!BatteryEstimatorChemistry::LiFePO4.supports_ocv_learning());
        assert!(!BatteryEstimatorChemistry::LeadAcid.supports_ocv_learning());
        assert!(!BatteryEstimatorChemistry::Unknown.supports_ocv_learning());

        for chem in [
            BatteryEstimatorChemistry::LiIon,
            BatteryEstimatorChemistry::LiPo,
            BatteryEstimatorChemistry::LiFePO4,
            BatteryEstimatorChemistry::LeadAcid,
            BatteryEstimatorChemistry::Unknown,
        ] {
            assert_eq!(BatteryEstimatorChemistry::parse(chem.as_str()), Some(chem));
        }
        assert_eq!(
            BatteryEstimatorChemistry::parse("LI-PO"),
            Some(BatteryEstimatorChemistry::LiPo)
        );
        assert_eq!(BatteryEstimatorChemistry::parse("nicd"), None);
    }

    #[test]
    fn lipo_curve_is_monotonic_and_distinct_from_liion() {
        let mut prev = -1.0;
        for step in 0..=100_u32 {
            let v = 3.25 + f64::from(step) * 0.01;
            let soc = BatteryEstimatorChemistry::LiPo
                .static_ocv_to_soc(v)
                .unwrap();
            assert!(soc >= prev - 1e-12 && (0.0..=1.0).contains(&soc));
            prev = soc;
        }
        assert_near(
            BatteryEstimatorChemistry::LiPo
                .static_ocv_to_soc(3.30)
                .unwrap(),
            0.0,
            1e-9,
        );
        assert_near(
            BatteryEstimatorChemistry::LiPo
                .static_ocv_to_soc(3.60)
                .unwrap(),
            0.05,
            1e-9,
        );
        assert_near(
            BatteryEstimatorChemistry::LiPo
                .static_ocv_to_soc(3.75)
                .unwrap(),
            0.25,
            1e-9,
        );
        assert_near(
            BatteryEstimatorChemistry::LiPo
                .static_ocv_to_soc(3.84)
                .unwrap(),
            0.55,
            1e-9,
        );
        assert_near(
            BatteryEstimatorChemistry::LiPo
                .static_ocv_to_soc(4.20)
                .unwrap(),
            1.0,
            1e-9,
        );
        // At 3.75 V/cell, pouch LiPo sits lower than cylindrical Li-ion.
        let lipo_375 = BatteryEstimatorChemistry::LiPo
            .static_ocv_to_soc(3.75)
            .unwrap();
        let liion_375 = BatteryEstimatorChemistry::LiIon
            .static_ocv_to_soc(3.75)
            .unwrap();
        assert!(liion_375 - lipo_375 > 0.15);

        // LiPo learner supports online learning across 3.30–4.20 V/cell.
        let mut lipo = BatteryOcvLearner::new(BatteryEstimatorChemistry::LiPo, 6, 5.0).unwrap();
        for _ in 0..2 {
            assert!(lipo.observe(4.20, 4.02, 0.70));
            assert!(lipo.observe(4.02, 3.84, 1.40));
            assert!(lipo.observe(3.84, 3.70, 1.90));
            assert!(lipo.observe(3.70, 3.30, 0.70));
        }
        let (cov, curve) = lipo.export(true);
        assert!(cov >= BATTERY_OCV_ACTIVE_MIN_COVERAGE && curve.valid);
        let low = curve
            .eval_v(BatteryEstimatorChemistry::LiPo, 6, 3.30)
            .unwrap();
        let high = curve
            .eval_v(BatteryEstimatorChemistry::LiPo, 6, 4.20)
            .unwrap();
        assert_near(low.ah_soc, 0.0, 1e-9);
        assert_near(high.ah_soc, 1.0, 1e-9);
    }

    #[test]
    fn ocv_learner_partial_coverage_alpha_threshold_and_outliers() {
        let mut lrn = BatteryOcvLearner::new(BatteryEstimatorChemistry::LiIon, 15, 6.0).unwrap();
        assert!(BatteryOcvLearner::new(BatteryEstimatorChemistry::LiFePO4, 15, 6.0).is_none());
        assert!(BatteryOcvLearner::new(BatteryEstimatorChemistry::LiIon, 0, 6.0).is_none());
        assert!(BatteryOcvLearner::new(BatteryEstimatorChemistry::LiIon, 15, 0.0).is_none());

        // Fresh learner has zero coverage and stays inactive.
        let (cov0, curve0) = lrn.export(true);
        assert_near(cov0, 0.0, 1e-9);
        assert!(!curve0.valid);

        // Reject invalid weights, inverted voltage, small dV, and extreme outliers.
        assert!(!lrn.observe_weighted(4.10, 3.80, 1.0, 0.0));
        assert!(!lrn.observe_weighted(4.10, 3.80, 1.0, 1.01));
        assert!(!lrn.observe_weighted(4.10, 3.80, 1.0, f64::NAN));
        assert!(!lrn.observe(3.80, 4.10, 1.0));
        assert!(!lrn.observe(3.85, 3.80, 1.0));
        assert!(!lrn.observe(3.45, 3.22, 5.0));

        // One slightly higher-than-prior segment scales unobserved bins up via global alpha
        // while remaining below the 25% activation coverage threshold.
        assert!(lrn.observe(4.14, 4.00, 1.0));
        let (cov1, curve1) = lrn.export(true);
        assert!(cov1 > 0.0 && cov1 < BATTERY_OCV_ACTIVE_MIN_COVERAGE);
        assert!(!curve1.valid);
        assert!(curve1.q_total > lrn.q_usable());

        // Full-span observations cross the 25% threshold and respect the enabled flag.
        assert!(lrn.observe(4.00, 3.84, 0.9));
        assert!(lrn.observe(3.84, 3.68, 1.0));
        assert!(lrn.observe(3.68, 3.50, 1.0));
        assert!(lrn.observe(3.50, 3.30, 0.7));
        assert!(lrn.observe(3.45, 3.22, 0.55));
        assert!(lrn.observe(4.22, 4.02, 1.0));

        let (cov_disabled, curve_disabled) = lrn.export(false);
        assert!(cov_disabled >= BATTERY_OCV_ACTIVE_MIN_COVERAGE);
        assert!(!curve_disabled.valid);

        let (cov, curve) = lrn.export(true);
        assert!(cov >= BATTERY_OCV_ACTIVE_MIN_COVERAGE && curve.valid);
        assert_eq!(curve.q_cum[BATTERY_OCV_BINS - 1], u16::MAX);
        assert_eq!(curve.wh_cum[BATTERY_OCV_BINS - 1], u16::MAX);

        let ev_lo = curve
            .eval_v(BatteryEstimatorChemistry::LiIon, 15, 3.20)
            .unwrap();
        assert_near(ev_lo.ah_soc, 0.0, 1e-9);
        assert_near(ev_lo.wh_level, 0.0, 1e-9);
        assert_near(ev_lo.wh_remaining, 0.0, 1e-9);

        let ev_hi = curve
            .eval_v(BatteryEstimatorChemistry::LiIon, 15, 4.20)
            .unwrap();
        assert_near(ev_hi.ah_soc, 1.0, 1e-9);
        assert_near(ev_hi.wh_level, 1.0, 1e-9);
        assert_near(ev_hi.wh_remaining, curve.wh_total, 1e-6);

        let ev_mid = curve
            .eval_v(BatteryEstimatorChemistry::LiIon, 15, 3.85)
            .unwrap();
        let inv = curve
            .eval_soc(
                BatteryEstimatorChemistry::LiIon,
                15,
                ev_mid.ah_soc,
                ev_mid.ah_soc * curve.q_total,
            )
            .unwrap();
        assert_near(inv.wh_level, ev_mid.wh_level, 0.01);
        assert_near(inv.wh_remaining, ev_mid.wh_remaining, 1.0);

        // Negative ah_left skips ratio scaling; huge ah_left clamps to full energy.
        let unscaled = curve
            .eval_soc(BatteryEstimatorChemistry::LiIon, 15, 0.5, -1.0)
            .unwrap();
        assert!(unscaled.wh_level > 0.0 && unscaled.wh_level < 1.0);
        let big = curve
            .eval_soc(BatteryEstimatorChemistry::LiIon, 15, 0.5, 100.0)
            .unwrap();
        assert_near(big.wh_level, 1.0, 1e-6);
        assert_near(big.wh_remaining, curve.wh_total, 1e-6);

        // Mismatched cell count and chemistry return None.
        assert!(
            curve
                .eval_v(BatteryEstimatorChemistry::LiIon, 12, 3.85)
                .is_none()
        );
        assert!(
            curve
                .eval_v(BatteryEstimatorChemistry::LiPo, 15, 3.85)
                .is_none()
        );
    }

    #[test]
    fn collector_rest_to_rest_emits_observation() {
        let cells = 15_u8;
        let mut lrn = BatteryOcvLearner::new(BatteryEstimatorChemistry::LiIon, cells, 6.0).unwrap();
        let mut col = BatteryOcvCollector::new();

        for _ in 0..200 {
            col.step(
                &mut lrn,
                BatteryOcvCollectSample {
                    v_in: f64::from(cells) * 4.10,
                    v_comp: None,
                    i_batt_tot: 0.0,
                    delta_ah_net: 0.0,
                    dt_s: 0.5,
                    meas_valid: true,
                    fault_active: false,
                },
            );
        }
        assert!(col.is_rest_qualified() && col.has_anchor());

        for _ in 0..720 {
            col.step(
                &mut lrn,
                BatteryOcvCollectSample {
                    v_in: f64::from(cells) * 3.70,
                    v_comp: None,
                    i_batt_tot: 18.0,
                    delta_ah_net: (18.0 * 0.5) / 3_600.0,
                    dt_s: 0.5,
                    meas_valid: true,
                    fault_active: false,
                },
            );
        }

        let mut rest_emitted = false;
        for _ in 0..260 {
            rest_emitted |= col.step(
                &mut lrn,
                BatteryOcvCollectSample {
                    v_in: f64::from(cells) * 3.80,
                    v_comp: None,
                    i_batt_tot: 0.0,
                    delta_ah_net: 0.0,
                    dt_s: 0.5,
                    meas_valid: true,
                    fault_active: false,
                },
            );
        }
        assert!(rest_emitted && lrn.update_count() == 1);
    }

    #[test]
    fn collector_steady_load_weighting_and_oscillation_reset() {
        // Steady-load ESR-compensated path emits a low-weight observation and halves rest weight.
        let mut lrn2 = BatteryOcvLearner::new(BatteryEstimatorChemistry::LiIon, 12, 20.0).unwrap();
        let mut col2 = BatteryOcvCollector::new();
        for _ in 0..100 {
            col2.step(
                &mut lrn2,
                BatteryOcvCollectSample {
                    v_in: 12.0 * 4.10,
                    v_comp: None,
                    i_batt_tot: 0.0,
                    delta_ah_net: 0.0,
                    dt_s: 1.0,
                    meas_valid: true,
                    fault_active: false,
                },
            );
        }
        assert!(col2.has_anchor());
        let mut discharged = 0.0;
        let mut emitted = false;
        for _ in 0..1_400 {
            let dah = 5.0 / 3_600.0;
            discharged += dah;
            let vcomp = 12.0 * (4.10 - 0.08 * discharged);
            emitted = col2.step(
                &mut lrn2,
                BatteryOcvCollectSample {
                    v_in: vcomp - 0.5,
                    v_comp: Some(vcomp),
                    i_batt_tot: 5.0,
                    delta_ah_net: dah,
                    dt_s: 1.0,
                    meas_valid: true,
                    fault_active: false,
                },
            );
            if emitted {
                break;
            }
        }
        assert!(emitted && lrn2.update_count() == 1);
        assert_near(col2.load_ah(), 0.0, 1e-9);
        assert_near(col2.trip_ah(), 0.0, 1e-9);
        assert_near(col2.trip_weight(), BATTERY_OCV_LOAD_REST_WEIGHT, 1e-9);

        // Oscillating current resets the steady-load dwell and emits nothing.
        let mut col3 = BatteryOcvCollector::new();
        for i in 0..400 {
            let amps = if i % 2 == 0 { 3.0 } else { 7.0 };
            assert!(!col3.step(
                &mut lrn2,
                BatteryOcvCollectSample {
                    v_in: 12.0 * 3.80,
                    v_comp: Some(12.0 * 3.80),
                    i_batt_tot: amps,
                    delta_ah_net: amps / 3_600.0,
                    dt_s: 1.0,
                    meas_valid: true,
                    fault_active: false,
                },
            ));
        }
        assert!(col3.load_stable_s() < BATTERY_OCV_LOAD_SETTLE_S);
        assert_eq!(lrn2.update_count(), 1);
    }

    #[test]
    fn collector_rejects_rest_voltage_drift() {
        let mut lrn = BatteryOcvLearner::new(BatteryEstimatorChemistry::LiIon, 15, 6.0).unwrap();
        let mut col = BatteryOcvCollector::new();
        for _ in 0..200 {
            col.step(
                &mut lrn,
                BatteryOcvCollectSample {
                    v_in: 15.0 * 3.80,
                    v_comp: None,
                    i_batt_tot: 0.0,
                    delta_ah_net: 0.0,
                    dt_s: 0.5,
                    meas_valid: true,
                    fault_active: false,
                },
            );
        }
        assert!(col.is_rest_qualified());
        let mut v_cell = 3.80;
        let mut reset_seen = false;
        for _ in 0..100 {
            v_cell += 0.000_5;
            col.step(
                &mut lrn,
                BatteryOcvCollectSample {
                    v_in: 15.0 * v_cell,
                    v_comp: None,
                    i_batt_tot: 0.0,
                    delta_ah_net: 0.0,
                    dt_s: 0.5,
                    meas_valid: true,
                    fault_active: false,
                },
            );
            if col.rest_time_s() == 0.0 && !col.is_rest_qualified() {
                reset_seen = true;
                break;
            }
        }
        assert!(reset_seen);
    }

    #[test]
    fn snapshot_round_trip_and_mismatch_rejection() {
        let mut lrn = BatteryOcvLearner::new(BatteryEstimatorChemistry::LiIon, 15, 6.0).unwrap();
        assert!(lrn.observe(4.14, 3.84, 1.8));
        assert!(lrn.observe(3.84, 3.50, 2.0));
        let snap = lrn.to_snapshot();

        let restored =
            BatteryOcvLearner::from_snapshot(&snap, BatteryEstimatorChemistry::LiIon, 15, 6.0)
                .unwrap();
        assert_eq!(restored.update_count(), lrn.update_count());
        for i in 0..BATTERY_OCV_BINS {
            assert_near(restored.q_bins()[i], lrn.q_bins()[i], 1e-6);
            assert_eq!(restored.p_bins()[i], lrn.p_bins()[i]);
        }

        assert_eq!(
            BatteryOcvLearner::from_snapshot(&snap, BatteryEstimatorChemistry::LiPo, 15, 6.0),
            Err(BatteryOcvSnapshotError::ChemistryMismatch)
        );
        assert_eq!(
            BatteryOcvLearner::from_snapshot(&snap, BatteryEstimatorChemistry::LiIon, 12, 6.0),
            Err(BatteryOcvSnapshotError::CellsMismatch)
        );
        assert_eq!(
            BatteryOcvLearner::from_snapshot(&snap, BatteryEstimatorChemistry::LiIon, 15, 6.5),
            Err(BatteryOcvSnapshotError::CapacityMismatch)
        );
        assert_eq!(
            BatteryOcvLearner::from_snapshot(&snap, BatteryEstimatorChemistry::LiFePO4, 15, 6.0),
            Err(BatteryOcvSnapshotError::UnsupportedPack)
        );

        let mut bad_p = snap;
        bad_p.p_bins[3] = 0;
        assert_eq!(
            BatteryOcvLearner::from_snapshot(&bad_p, BatteryEstimatorChemistry::LiIon, 15, 6.0),
            Err(BatteryOcvSnapshotError::InvalidBinVariance)
        );

        let mut bad_q = snap;
        bad_q.q_bins_microamp_hours[3] = 0;
        assert_eq!(
            BatteryOcvLearner::from_snapshot(&bad_q, BatteryEstimatorChemistry::LiIon, 15, 6.0),
            Err(BatteryOcvSnapshotError::InvalidBinCapacity)
        );
    }

    #[test]
    fn collector_rejected_steady_load_preserves_trip_and_enforces_min_dv() {
        // Sub-threshold dV (within the removed 1e-5 epsilon) must not trigger or disturb trip state.
        let mut lrn_eps =
            BatteryOcvLearner::new(BatteryEstimatorChemistry::LiIon, 12, 20.0).unwrap();
        let mut col_eps = BatteryOcvCollector::new();
        for _ in 0..100 {
            col_eps.step(
                &mut lrn_eps,
                BatteryOcvCollectSample {
                    v_in: 12.0 * 4.10,
                    v_comp: None,
                    i_batt_tot: 0.0,
                    delta_ah_net: 0.0,
                    dt_s: 1.0,
                    meas_valid: true,
                    fault_active: false,
                },
            );
        }
        assert!(col_eps.has_anchor());
        let v_eps = 12.0 * 4.000_005;
        for _ in 0..25 {
            assert!(!col_eps.step(
                &mut lrn_eps,
                BatteryOcvCollectSample {
                    v_in: v_eps - 0.5,
                    v_comp: Some(v_eps),
                    i_batt_tot: 5.0,
                    delta_ah_net: 0.04,
                    dt_s: 1.0,
                    meas_valid: true,
                    fault_active: false,
                },
            ));
        }
        assert_eq!(lrn_eps.update_count(), 0);
        assert_near(col_eps.load_ah(), 1.0, 1e-9);
        assert_near(col_eps.trip_ah(), 1.0, 1e-9);
        assert_near(col_eps.trip_weight(), 1.0, 1e-9);

        // Candidate failing observe_weighted sanity checks must preserve anchor, trip, and weight.
        let mut lrn_rej =
            BatteryOcvLearner::new(BatteryEstimatorChemistry::LiIon, 12, 20.0).unwrap();
        let mut col_rej = BatteryOcvCollector::new();
        for _ in 0..100 {
            col_rej.step(
                &mut lrn_rej,
                BatteryOcvCollectSample {
                    v_in: 12.0 * 4.10,
                    v_comp: None,
                    i_batt_tot: 0.0,
                    delta_ah_net: 0.0,
                    dt_s: 1.0,
                    meas_valid: true,
                    fault_active: false,
                },
            );
        }
        let v_rej = 12.0 * 3.99;
        for _ in 0..21 {
            assert!(!col_rej.step(
                &mut lrn_rej,
                BatteryOcvCollectSample {
                    v_in: v_rej - 0.5,
                    v_comp: Some(v_rej),
                    i_batt_tot: 5.0,
                    delta_ah_net: 0.6,
                    dt_s: 1.0,
                    meas_valid: true,
                    fault_active: false,
                },
            ));
        }
        assert_eq!(lrn_rej.update_count(), 0);
        assert_near(col_rej.load_ah(), 12.6, 1e-9);
        assert_near(col_rej.trip_ah(), 12.6, 1e-9);
        assert_near(col_rej.trip_weight(), 1.0, 1e-9);
    }
}
