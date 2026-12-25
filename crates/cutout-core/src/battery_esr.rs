//! Online battery ESR estimation, snapshot persistence, and learned resistance aggregation.
//!
//! Ported from VESC's matched band-pass zero-intercept EWLS estimator (`batt_esr.{h,c}`) using
//! `f64` arithmetic internally for numerical stability while keeping the hot [`BatteryEsrEstimator::step`]
//! path allocation-free.

use thiserror::Error;

use crate::{
    BatteryCurrent, BatteryLevel, EffectiveResistance, MonotonicTimestamp, ParallelCount,
    SeriesCount, Temperature, VerificationStatus, Voltage, VoltageDelta,
};

/// Default fast low-pass time constant in seconds for 100 Hz local controller telemetry.
pub const BATTERY_ESR_TAU_FAST_S: f64 = 0.08;
/// Default slow low-pass time constant in seconds for 100 Hz local controller telemetry.
pub const BATTERY_ESR_TAU_SLOW_S: f64 = 1.20;
/// Fast low-pass time constant in seconds for asynchronous CAN-peer telemetry.
pub const BATTERY_ESR_CAN_TAU_FAST_S: f64 = 0.40;
/// Slow low-pass time constant in seconds for asynchronous CAN-peer telemetry.
pub const BATTERY_ESR_CAN_TAU_SLOW_S: f64 = 2.00;
/// Fast low-pass time constant in seconds for 2–20 Hz BLE telemetry.
pub const BATTERY_ESR_BLE_TAU_FAST_S: f64 = 0.40;
/// Slow low-pass time constant in seconds for 2–20 Hz BLE telemetry.
pub const BATTERY_ESR_BLE_TAU_SLOW_S: f64 = 2.50;
/// Maximum valid sample interval in seconds for high-rate local and CAN-peer profiles.
pub const BATTERY_ESR_DT_MAX_S: f64 = 0.50;
/// Maximum valid sample interval in seconds for the BLE telemetry profile.
pub const BATTERY_ESR_BLE_DT_MAX_S: f64 = 2.00;
/// Active-excitation forgetting time constant in seconds; paused while inactive.
pub const BATTERY_ESR_MEM_TAU_S: f64 = 30.0;
/// Band-pass current amplitude floor in amps separating load transients from ripple.
pub const BATTERY_ESR_EX_FLOOR_A: f64 = 0.30;
/// Minimum active excitation energy in `A^2 * s` required before fitting.
pub const BATTERY_ESR_MIN_EX_ENERGY_A2S: f64 = 1.50;
/// Minimum uncentered `R^2` required to accept a fitted resistance estimate.
pub const BATTERY_ESR_MIN_R2: f64 = 0.40;
/// Uncentered `R^2` threshold below which a prior estimate is invalidated as contradicted.
pub const BATTERY_ESR_CONTRA_R2: f64 = 0.15;
/// Pack-voltage-scaled numerical resistance ceiling coefficient (`Ohm / V`).
pub const BATTERY_ESR_MAX_OHM_PER_V: f64 = 0.040;
/// Minimum numerical resistance ceiling in ohms for low-voltage packs.
pub const BATTERY_ESR_MIN_OHM_BOUND: f64 = 0.50;
/// Maximum fractional voltage compensation relative to terminal voltage (`±25%`).
pub const BATTERY_ESR_MAX_COMP_FRAC: f64 = 0.25;
/// Minimum voltage-excitation variance floor preventing degenerate `R^2` fits.
const BATTERY_ESR_MIN_S_VV: f64 = 1e-8;
/// Upper bound accepted when restoring a persisted snapshot resistance in milliohms (100 Ohm).
pub const MAX_RESTORABLE_RESISTANCE_MILLIOHMS: u32 = 100_000;
/// Minimum `R^2` in permille required for [`LearnedResistanceTracker`] observations.
pub const MIN_LEARNED_OBSERVATION_R_SQ_PERMILLE: u16 = 400;
/// Fixed ring-buffer capacity for each `(SoC, temperature)` bucket in [`LearnedResistanceTracker`].
pub const RESISTANCE_BUCKET_CAPACITY: usize = 32;
/// Fixed ring-buffer capacity for pack-wide observations in [`LearnedResistanceTracker`].
pub const RESISTANCE_PACK_CAPACITY: usize = 64;
/// Default minimum qualified observations required by [`ConservativeResistancePolicy`].
pub const DEFAULT_MIN_RESISTANCE_OBSERVATIONS: u64 = 3;
/// Default maximum IQR-to-median dispersion ratio (permille) for [`ConservativeResistancePolicy`].
pub const DEFAULT_MAX_RESISTANCE_IQR_PERMILLE: u16 = 500;

/// Validated continuous-time constants derived from a [`BatteryEsrFilterProfile`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BatteryEsrFilterParams {
    /// Fast low-pass time constant in seconds.
    pub tau_fast_s: f64,
    /// Slow low-pass time constant in seconds.
    pub tau_slow_s: f64,
    /// Maximum accepted sampling interval in seconds.
    pub dt_max_s: f64,
}

impl BatteryEsrFilterParams {
    /// Fast excitation envelope time constant (`2 * tau_fast_s`).
    #[must_use]
    pub const fn tau_env_s(self) -> f64 {
        2.0 * self.tau_fast_s
    }

    /// Minimum active integration window before fitting (`2 * tau_slow_s`).
    #[must_use]
    pub const fn min_window_s(self) -> f64 {
        2.0 * self.tau_slow_s
    }

    /// Discontinuity holdoff duration (`0.5 * tau_slow_s`).
    #[must_use]
    pub const fn holdoff_s(self) -> f64 {
        0.5 * self.tau_slow_s
    }
}

/// Errors produced when configuring a [`BatteryEsrEstimator`] or restoring a [`BatteryEsrSnapshot`].
#[derive(Clone, Copy, Debug, Error, PartialEq, Eq)]
pub enum BatteryEsrError {
    /// `tau_fast_s` was not finite and strictly positive.
    #[error("tau_fast_s must be finite and positive")]
    InvalidTauFast,
    /// `tau_slow_s` was not finite and strictly positive.
    #[error("tau_slow_s must be finite and positive")]
    InvalidTauSlow,
    /// `tau_fast_s` was not strictly less than `tau_slow_s`.
    #[error("tau_fast_s must be strictly less than tau_slow_s")]
    InvalidTimeConstantOrder,
    /// `dt_max_s` was not finite and strictly positive.
    #[error("dt_max_s must be finite and positive")]
    InvalidDtMax,
    /// A snapshot marked `valid = true` had a zero or out-of-range resistance.
    #[error("snapshot resistance is out of range for a valid entry")]
    InvalidSnapshotResistance,
    /// A snapshot marked `valid = true` had `r_sq_permille > 1000`.
    #[error("snapshot r_sq_permille must be in 0..=1000")]
    InvalidSnapshotRSquared,
}

/// Sampling and matched band-pass timing profile for [`BatteryEsrEstimator`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BatteryEsrFilterProfile {
    /// Exact VESC 100 Hz local controller constants (`tau_fast = 0.08 s`, `tau_slow = 1.20 s`, `dt_max = 0.50 s`).
    HighRateLocal,
    /// Exact VESC asynchronous CAN-peer constants (`tau_fast = 0.40 s`, `tau_slow = 2.00 s`, `dt_max = 0.50 s`).
    CanAsync,
    /// BLE telemetry constants (`tau_fast = 0.40 s`, `tau_slow = 2.50 s`, `dt_max = 2.00 s`) for 2–20 Hz jitter.
    BleTelemetry,
    /// Custom timing constants in seconds; validated before constructing an estimator.
    Custom {
        /// Fast low-pass time constant in seconds.
        tau_fast_s: f64,
        /// Slow low-pass time constant in seconds.
        tau_slow_s: f64,
        /// Maximum valid sampling interval in seconds.
        dt_max_s: f64,
    },
}

impl BatteryEsrFilterProfile {
    /// Constructs a validated [`Self::Custom`] profile.
    ///
    /// # Errors
    ///
    /// Returns [`BatteryEsrError`] if any constant is non-finite or non-positive, or if
    /// `tau_fast_s >= tau_slow_s`.
    pub fn custom(
        tau_fast_s: f64,
        tau_slow_s: f64,
        dt_max_s: f64,
    ) -> Result<Self, BatteryEsrError> {
        let profile = Self::Custom {
            tau_fast_s,
            tau_slow_s,
            dt_max_s,
        };
        let _ = profile.params()?;
        Ok(profile)
    }

    /// Resolves and validates the concrete filter constants for this profile.
    ///
    /// # Errors
    ///
    /// Returns [`BatteryEsrError`] for an invalid [`Self::Custom`] profile.
    pub fn params(self) -> Result<BatteryEsrFilterParams, BatteryEsrError> {
        match self {
            Self::HighRateLocal => Ok(BatteryEsrFilterParams {
                tau_fast_s: BATTERY_ESR_TAU_FAST_S,
                tau_slow_s: BATTERY_ESR_TAU_SLOW_S,
                dt_max_s: BATTERY_ESR_DT_MAX_S,
            }),
            Self::CanAsync => Ok(BatteryEsrFilterParams {
                tau_fast_s: BATTERY_ESR_CAN_TAU_FAST_S,
                tau_slow_s: BATTERY_ESR_CAN_TAU_SLOW_S,
                dt_max_s: BATTERY_ESR_DT_MAX_S,
            }),
            Self::BleTelemetry => Ok(BatteryEsrFilterParams {
                tau_fast_s: BATTERY_ESR_BLE_TAU_FAST_S,
                tau_slow_s: BATTERY_ESR_BLE_TAU_SLOW_S,
                dt_max_s: BATTERY_ESR_BLE_DT_MAX_S,
            }),
            Self::Custom {
                tau_fast_s,
                tau_slow_s,
                dt_max_s,
            } => {
                if !tau_fast_s.is_finite() || tau_fast_s <= 0.0 {
                    return Err(BatteryEsrError::InvalidTauFast);
                }
                if !tau_slow_s.is_finite() || tau_slow_s <= 0.0 {
                    return Err(BatteryEsrError::InvalidTauSlow);
                }
                if tau_fast_s >= tau_slow_s {
                    return Err(BatteryEsrError::InvalidTimeConstantOrder);
                }
                if !dt_max_s.is_finite() || dt_max_s <= 0.0 {
                    return Err(BatteryEsrError::InvalidDtMax);
                }
                Ok(BatteryEsrFilterParams {
                    tau_fast_s,
                    tau_slow_s,
                    dt_max_s,
                })
            }
        }
    }
}

/// Bit-backed status flags emitted by [`BatteryEsrEstimator`].
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub struct BatteryEsrStatusFlags(u32);

impl BatteryEsrStatusFlags {
    /// No flags set.
    pub const NONE: Self = Self(0);
    /// Both voltage, current, and `dt` were valid and processed on the last step.
    pub const MEAS_VALID: Self = Self(1 << 0);
    /// A previously accepted resistance estimate is currently held (check fit age for freshness).
    pub const EST_VALID: Self = Self(1 << 1);
    /// Nonzero voltage compensation was applied on the last step.
    pub const COMPENSATED: Self = Self(1 << 2);
    /// Manual resistance override is currently enabled.
    pub const OVERRIDE: Self = Self(1 << 3);
    /// Last voltage sample was missing, non-finite, or non-positive.
    pub const INVALID_VOLTAGE: Self = Self(1 << 4);
    /// Last current sample was missing or non-finite.
    pub const INVALID_CURRENT: Self = Self(1 << 5);
    /// A timing gap, invalid sample, overflow, or explicit discontinuity occurred.
    pub const DISCONTINUITY: Self = Self(1 << 6);
    /// Excitation was below floor or minimum energy/window on the last step.
    pub const LOW_EXCITATION: Self = Self(1 << 7);
    /// Most recent regression update failed acceptance (`R^2`, sign, finiteness, or plausibility).
    pub const POOR_FIT: Self = Self(1 << 8);
    /// Compensation resistance or voltage delta hit a numerical safety clamp.
    pub const COMP_CLAMPED: Self = Self(1 << 9);

    const ALL_MASK: u32 = Self::MEAS_VALID.0
        | Self::EST_VALID.0
        | Self::COMPENSATED.0
        | Self::OVERRIDE.0
        | Self::INVALID_VOLTAGE.0
        | Self::INVALID_CURRENT.0
        | Self::DISCONTINUITY.0
        | Self::LOW_EXCITATION.0
        | Self::POOR_FIT.0
        | Self::COMP_CLAMPED.0;

    /// Returns the raw `u32` flag bitmask.
    #[must_use]
    pub const fn bits(self) -> u32 {
        self.0
    }

    /// Constructs flags from a raw bitmask, discarding unknown bits.
    #[must_use]
    pub const fn from_bits_truncate(bits: u32) -> Self {
        Self(bits & Self::ALL_MASK)
    }

    /// Returns `true` when no flags are set.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Returns `true` when every bit in `other` is set in `self`.
    #[must_use]
    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }

    /// Returns the bitwise union of `self` and `other`.
    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Sets every bit present in `other`.
    pub const fn insert(&mut self, other: Self) {
        self.0 |= other.0;
    }

    /// Returns `true` if [`Self::MEAS_VALID`] is set.
    #[must_use]
    pub const fn is_meas_valid(self) -> bool {
        self.contains(Self::MEAS_VALID)
    }

    /// Returns `true` if [`Self::EST_VALID`] is set.
    #[must_use]
    pub const fn is_est_valid(self) -> bool {
        self.contains(Self::EST_VALID)
    }

    /// Returns `true` if [`Self::COMPENSATED`] is set.
    #[must_use]
    pub const fn is_compensated(self) -> bool {
        self.contains(Self::COMPENSATED)
    }

    /// Returns `true` if [`Self::OVERRIDE`] is set.
    #[must_use]
    pub const fn is_override(self) -> bool {
        self.contains(Self::OVERRIDE)
    }

    /// Returns `true` if [`Self::INVALID_VOLTAGE`] is set.
    #[must_use]
    pub const fn has_invalid_voltage(self) -> bool {
        self.contains(Self::INVALID_VOLTAGE)
    }

    /// Returns `true` if [`Self::INVALID_CURRENT`] is set.
    #[must_use]
    pub const fn has_invalid_current(self) -> bool {
        self.contains(Self::INVALID_CURRENT)
    }

    /// Returns `true` if [`Self::DISCONTINUITY`] is set.
    #[must_use]
    pub const fn has_discontinuity(self) -> bool {
        self.contains(Self::DISCONTINUITY)
    }

    /// Returns `true` if [`Self::LOW_EXCITATION`] is set.
    #[must_use]
    pub const fn is_low_excitation(self) -> bool {
        self.contains(Self::LOW_EXCITATION)
    }

    /// Returns `true` if [`Self::POOR_FIT`] is set.
    #[must_use]
    pub const fn is_poor_fit(self) -> bool {
        self.contains(Self::POOR_FIT)
    }

    /// Returns `true` if [`Self::COMP_CLAMPED`] is set.
    #[must_use]
    pub const fn is_comp_clamped(self) -> bool {
        self.contains(Self::COMP_CLAMPED)
    }
}

/// Output produced by each [`BatteryEsrEstimator::step`] call.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BatteryEsrReading {
    /// IR-compensated pack voltage in volts (`0.0` when voltage input was invalid).
    pub v_comp_volts: f64,
    /// Compensation adjustment applied to terminal voltage (`v_comp - v_in`) in volts.
    pub v_comp_delta_volts: f64,
    /// Signed loaded-minus-compensated voltage delta (`v_in - v_comp`) when measurement is valid.
    pub voltage_delta: Option<VoltageDelta>,
    /// Learned pack ESR in ohms (`0.0` when no valid estimate exists).
    pub r_learned_ohm: f64,
    /// Usable resistance in ohms after override selection and plausibility clamping.
    pub r_usable_ohm: f64,
    /// Uncalibrated fit-derived uncertainty proxy in ohms.
    pub r_std_ohm: f64,
    /// Uncentered goodness-of-fit `R^2` in `0.0..=1.0`.
    pub r_sq: f64,
    /// Elapsed time since the last accepted fit in milliseconds.
    pub fit_age_ms: u64,
    /// Total accepted fit updates recorded since creation or reset.
    pub update_count: u32,
    /// Status bitmask for this step.
    pub status_flags: BatteryEsrStatusFlags,
}

impl BatteryEsrReading {
    /// Returns the learned effective resistance in milliohms when `EST_VALID` and positive.
    #[must_use]
    pub fn effective_resistance(&self) -> Option<EffectiveResistance> {
        if !self.status_flags.is_est_valid()
            || !self.r_learned_ohm.is_finite()
            || self.r_learned_ohm <= 0.0
        {
            return None;
        }
        let milliohms = round_f64_to_u32_saturating(self.r_learned_ohm * 1_000.0);
        (milliohms > 0).then_some(EffectiveResistance::from_milliohms(milliohms))
    }
}

/// Plain persistable snapshot of a [`BatteryEsrEstimator`] fit suitable for SQLite storage.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct BatteryEsrSnapshot {
    /// Learned pack resistance in milliohms.
    pub r_ohm_milliohms: u32,
    /// Fit uncertainty proxy in milliohms.
    pub r_std_milliohms: u32,
    /// Uncentered goodness-of-fit `R^2` scaled to `0..=1000`.
    pub r_sq_permille: u16,
    /// Total accepted fit updates recorded before the snapshot was taken.
    pub update_count: u32,
    /// Elapsed time since the last accepted fit in milliseconds.
    pub fit_age_ms: u64,
    /// Whether the snapshot carries a valid accepted resistance estimate.
    pub valid: bool,
}

/// Online matched band-pass zero-intercept EWLS battery ESR estimator.
#[derive(Clone, Copy, Debug, PartialEq)]
#[allow(clippy::struct_excessive_bools)]
pub struct BatteryEsrEstimator {
    profile: BatteryEsrFilterProfile,
    params: BatteryEsrFilterParams,

    filter_valid: bool,
    est_valid: bool,
    override_enabled: bool,
    v_valid: bool,
    i_valid: bool,
    meas_valid: bool,
    compensated: bool,
    comp_clamped: bool,
    poor_fit: bool,
    low_excitation: bool,
    status_flags: BatteryEsrStatusFlags,
    update_count: u32,

    v_fast: f64,
    v_slow: f64,
    i_fast: f64,
    i_slow: f64,
    x2_env: f64,

    s_ii: f64,
    s_iv: f64,
    s_vv: f64,
    w_ex: f64,
    time_since_fit_ns: u64,
    holdoff_s: f64,

    r_ohm: f64,
    r_std_ohm: f64,
    r_sq: f64,
    r_override_ohm: f64,
    v_comp: f64,
}

impl Default for BatteryEsrEstimator {
    fn default() -> Self {
        Self::high_rate_local()
    }
}

impl BatteryEsrEstimator {
    /// Creates an estimator using the validated constants from `profile`.
    ///
    /// # Errors
    ///
    /// Returns [`BatteryEsrError`] if `profile` is [`BatteryEsrFilterProfile::Custom`] with
    /// invalid constants.
    pub fn new(profile: BatteryEsrFilterProfile) -> Result<Self, BatteryEsrError> {
        let params = profile.params()?;
        Ok(Self::from_validated(profile, params))
    }

    /// Creates an estimator configured with [`BatteryEsrFilterProfile::HighRateLocal`].
    #[must_use]
    pub const fn high_rate_local() -> Self {
        Self::from_validated(
            BatteryEsrFilterProfile::HighRateLocal,
            BatteryEsrFilterParams {
                tau_fast_s: BATTERY_ESR_TAU_FAST_S,
                tau_slow_s: BATTERY_ESR_TAU_SLOW_S,
                dt_max_s: BATTERY_ESR_DT_MAX_S,
            },
        )
    }

    /// Creates an estimator configured with [`BatteryEsrFilterProfile::CanAsync`].
    #[must_use]
    pub const fn can_async() -> Self {
        Self::from_validated(
            BatteryEsrFilterProfile::CanAsync,
            BatteryEsrFilterParams {
                tau_fast_s: BATTERY_ESR_CAN_TAU_FAST_S,
                tau_slow_s: BATTERY_ESR_CAN_TAU_SLOW_S,
                dt_max_s: BATTERY_ESR_DT_MAX_S,
            },
        )
    }

    /// Creates an estimator configured with [`BatteryEsrFilterProfile::BleTelemetry`].
    #[must_use]
    pub const fn ble_telemetry() -> Self {
        Self::from_validated(
            BatteryEsrFilterProfile::BleTelemetry,
            BatteryEsrFilterParams {
                tau_fast_s: BATTERY_ESR_BLE_TAU_FAST_S,
                tau_slow_s: BATTERY_ESR_BLE_TAU_SLOW_S,
                dt_max_s: BATTERY_ESR_BLE_DT_MAX_S,
            },
        )
    }

    /// Restores an estimator from a persisted [`BatteryEsrSnapshot`].
    ///
    /// When `snapshot.valid` is `true`, seeds `r_ohm`, `r_std_ohm`, `r_sq`, `update_count`,
    /// `fit_age_ms`, and `est_valid` without fabricating fresh band-pass filter transients
    /// (`filter_valid` remains `false` until a live sample arrives). When `snapshot.valid` is
    /// `false`, returns a freshly initialized estimator for `profile`.
    ///
    /// # Errors
    ///
    /// Returns [`BatteryEsrError`] if `profile` is invalid or if a snapshot marked `valid = true`
    /// contains an invalid resistance or `r_sq_permille`.
    pub fn restore_from_snapshot(
        profile: BatteryEsrFilterProfile,
        snapshot: &BatteryEsrSnapshot,
    ) -> Result<Self, BatteryEsrError> {
        Self::restore_from_snapshot_with_elapsed(profile, snapshot, 0)
    }

    /// Restores an estimator from a persisted [`BatteryEsrSnapshot`], aging its fit timestamp by
    /// `elapsed_ms` so stale restored fits cannot bypass downstream freshness gates.
    ///
    /// # Errors
    ///
    /// Returns [`BatteryEsrError`] if `profile` is invalid or if a snapshot marked `valid = true`
    /// contains an invalid resistance or `r_sq_permille`.
    pub fn restore_from_snapshot_with_elapsed(
        profile: BatteryEsrFilterProfile,
        snapshot: &BatteryEsrSnapshot,
        elapsed_ms: u64,
    ) -> Result<Self, BatteryEsrError> {
        let mut est = Self::new(profile)?;
        if !snapshot.valid {
            return Ok(est);
        }
        if snapshot.r_ohm_milliohms == 0
            || snapshot.r_ohm_milliohms > MAX_RESTORABLE_RESISTANCE_MILLIOHMS
        {
            return Err(BatteryEsrError::InvalidSnapshotResistance);
        }
        if snapshot.r_sq_permille > 1_000 {
            return Err(BatteryEsrError::InvalidSnapshotRSquared);
        }

        est.r_ohm = f64::from(snapshot.r_ohm_milliohms) * 1e-3;
        est.r_std_ohm = f64::from(snapshot.r_std_milliohms) * 1e-3;
        est.r_sq = f64::from(snapshot.r_sq_permille) * 1e-3;
        est.update_count = snapshot.update_count;
        est.time_since_fit_ns = snapshot
            .fit_age_ms
            .saturating_add(elapsed_ms)
            .saturating_mul(1_000_000);
        est.est_valid = true;
        est.filter_valid = false;
        est.low_excitation = true;
        est.poor_fit = false;
        est.status_flags = est.build_status_flags(BatteryEsrStatusFlags::NONE);
        Ok(est)
    }

    const fn from_validated(
        profile: BatteryEsrFilterProfile,
        params: BatteryEsrFilterParams,
    ) -> Self {
        let initial_flags = BatteryEsrStatusFlags::from_bits_truncate(
            BatteryEsrStatusFlags::INVALID_VOLTAGE.bits()
                | BatteryEsrStatusFlags::INVALID_CURRENT.bits()
                | BatteryEsrStatusFlags::LOW_EXCITATION.bits(),
        );
        Self {
            profile,
            params,
            filter_valid: false,
            est_valid: false,
            override_enabled: false,
            v_valid: false,
            i_valid: false,
            meas_valid: false,
            compensated: false,
            comp_clamped: false,
            poor_fit: false,
            low_excitation: true,
            status_flags: initial_flags,
            update_count: 0,
            v_fast: 0.0,
            v_slow: 0.0,
            i_fast: 0.0,
            i_slow: 0.0,
            x2_env: 0.0,
            s_ii: 0.0,
            s_iv: 0.0,
            s_vv: 0.0,
            w_ex: 0.0,
            time_since_fit_ns: 0,
            holdoff_s: 0.0,
            r_ohm: 0.0,
            r_std_ohm: 0.0,
            r_sq: 0.0,
            r_override_ohm: 0.0,
            v_comp: 0.0,
        }
    }

    /// Exports the current learned estimate as a persistable [`BatteryEsrSnapshot`].
    #[must_use]
    pub fn snapshot(&self) -> BatteryEsrSnapshot {
        let r_ohm_milliohms = if self.est_valid && self.r_ohm.is_finite() && self.r_ohm > 0.0 {
            round_f64_to_u32_saturating(self.r_ohm * 1_000.0)
        } else {
            0
        };
        let r_std_milliohms = if self.r_std_ohm.is_finite() && self.r_std_ohm > 0.0 {
            round_f64_to_u32_saturating(self.r_std_ohm * 1_000.0)
        } else {
            0
        };
        BatteryEsrSnapshot {
            r_ohm_milliohms,
            r_std_milliohms,
            r_sq_permille: round_ratio_to_permille(self.r_sq),
            update_count: self.update_count,
            fit_age_ms: self.fit_age_ms(),
            valid: self.est_valid && r_ohm_milliohms > 0,
        }
    }

    /// Returns the configured [`BatteryEsrFilterProfile`].
    #[must_use]
    pub const fn profile(&self) -> BatteryEsrFilterProfile {
        self.profile
    }

    /// Returns the resolved [`BatteryEsrFilterParams`].
    #[must_use]
    pub const fn params(&self) -> BatteryEsrFilterParams {
        self.params
    }

    /// Resets learned state and filters while preserving any active manual override.
    pub fn reset(&mut self) {
        let override_enabled = self.override_enabled;
        let r_override_ohm = self.r_override_ohm;
        *self = Self::from_validated(self.profile, self.params);
        self.override_enabled = override_enabled;
        self.r_override_ohm = r_override_ohm;
        self.status_flags = self.build_status_flags(BatteryEsrStatusFlags::NONE);
    }

    /// Signals a measurement/source discontinuity, rebasing filters and starting holdoff
    /// (`0.5 * tau_slow_s`) without erasing the previously learned resistance.
    pub fn notify_discontinuity(&mut self) {
        self.filter_valid = false;
        self.x2_env = 0.0;
        self.holdoff_s = self.params.holdoff_s();
    }

    /// Enables a manual resistance override (`Some(r_ohm)`) or disables it (`None`).
    ///
    /// Non-finite or negative override values sanitize to `0.0` (compensation disabled while
    /// keeping override mode active). `-0.0` is normalized to `+0.0`.
    pub fn set_override(&mut self, r_ohm: Option<f64>) {
        if let Some(r) = r_ohm {
            self.override_enabled = true;
            self.r_override_ohm = if r.is_finite() && r > 0.0 { r } else { 0.0 };
        } else {
            self.override_enabled = false;
            self.r_override_ohm = 0.0;
        }
        self.status_flags = self.build_status_flags(BatteryEsrStatusFlags::NONE);
    }

    /// Returns the learned resistance in ohms (`0.0` if no valid estimate is held).
    #[must_use]
    pub fn learned_resistance_ohm(&self) -> f64 {
        if self.est_valid && self.r_ohm.is_finite() && self.r_ohm > 0.0 {
            self.r_ohm
        } else {
            0.0
        }
    }

    /// Returns the active manual override resistance in ohms (`0.0` if disabled).
    #[must_use]
    pub fn override_resistance_ohm(&self) -> f64 {
        if self.override_enabled && self.r_override_ohm.is_finite() && self.r_override_ohm > 0.0 {
            self.r_override_ohm
        } else {
            0.0
        }
    }

    /// Returns the selected resistance clamped to `[0, battery_esr_max_ohm(v_ref)]`.
    #[must_use]
    pub fn usable_resistance_ohm(&self, v_ref_volts: f64) -> f64 {
        let r_use = self.selected_resistance_unclamped();
        let r_max = battery_esr_max_ohm(v_ref_volts);
        r_use.clamp(0.0, r_max)
    }

    /// Returns the fit-derived uncertainty proxy in ohms.
    #[must_use]
    pub const fn uncertainty_ohm(&self) -> f64 {
        self.r_std_ohm
    }

    /// Returns the uncentered goodness-of-fit `R^2`.
    #[must_use]
    pub const fn r_squared(&self) -> f64 {
        self.r_sq
    }

    /// Returns elapsed time since the last accepted fit in milliseconds.
    #[must_use]
    pub const fn fit_age_ms(&self) -> u64 {
        self.time_since_fit_ns / 1_000_000
    }

    /// Returns elapsed time since the last accepted fit in seconds.
    #[must_use]
    #[allow(clippy::cast_precision_loss)]
    pub fn time_since_fit_s(&self) -> f64 {
        self.time_since_fit_ns as f64 * 1e-9
    }

    /// Returns the total accepted fit update count.
    #[must_use]
    pub const fn update_count(&self) -> u32 {
        self.update_count
    }

    /// Returns the status flags produced on the most recent step or state change.
    #[must_use]
    pub const fn status_flags(&self) -> BatteryEsrStatusFlags {
        self.status_flags
    }

    /// Returns `true` when the last accepted resistance estimate is retained.
    #[must_use]
    pub const fn is_est_valid(&self) -> bool {
        self.est_valid
    }

    /// Returns `true` when the band-pass filter state is seeded with live samples.
    #[must_use]
    pub const fn is_filter_valid(&self) -> bool {
        self.filter_valid
    }

    /// Advances a display voltage low-pass filter using the latest compensated voltage.
    ///
    /// Pass `previous <= 0.0` to seed a new display or after changing packs. Missing current
    /// falls back to terminal voltage; a finite pair rejected by the estimator leaves `previous`
    /// unchanged.
    #[must_use]
    pub fn display_voltage_step(&self, previous: f64, alpha: f64) -> f64 {
        if !self.v_valid
            || (self.i_valid && !self.meas_valid)
            || !self.v_comp.is_finite()
            || self.v_comp <= 0.0
            || !alpha.is_finite()
            || alpha <= 0.0
            || alpha > 1.0
        {
            return previous;
        }
        if previous.is_finite() && previous > 0.0 {
            previous + alpha * (self.v_comp - previous)
        } else {
            self.v_comp
        }
    }

    /// Computes IR-compensated pack voltage using the current resistance and slow baseline floor.
    #[must_use]
    pub fn compensate(&self, v_in_volts: f64, i_batt_amps: f64) -> f64 {
        let (v_comp, _, _) = self.compensate_with_ref(
            v_in_volts,
            i_batt_amps,
            self.voltage_ref_baseline(v_in_volts),
        );
        v_comp
    }

    /// Advances the estimator using typed [`Voltage`] and [`BatteryCurrent`] readings.
    ///
    /// `BatteryCurrent::Out` maps to positive discharge amps, `BatteryCurrent::In` maps to
    /// negative charge/regen amps, `BatteryCurrent::Zero` maps to `0.0 A`, and
    /// `BatteryCurrent::Unknown` or `None` is treated as an invalid current sample.
    pub fn step_typed(
        &mut self,
        voltage: Option<Voltage>,
        current: Option<BatteryCurrent>,
        dt_s: f64,
    ) -> BatteryEsrReading {
        let v_in = voltage.map_or(f64::NAN, |v| f64::from(v.as_millivolts()) * 1e-3);
        let i_batt = current
            .and_then(battery_current_to_amps)
            .unwrap_or(f64::NAN);
        self.step(v_in, i_batt, dt_s)
    }

    /// Advances the matched band-pass filters, EWLS statistics, and voltage compensation.
    ///
    /// Sign convention matches VESC `batt_esr`: `i_batt_amps > 0` for discharge (voltage sag)
    /// and `i_batt_amps < 0` for regeneration/charging (voltage rise).
    ///
    /// Allocation-free on every path.
    pub fn step(&mut self, v_in_volts: f64, i_batt_amps: f64, dt_s: f64) -> BatteryEsrReading {
        let v_valid = v_in_volts.is_finite() && v_in_volts > 0.0;
        let dt_valid = dt_s.is_finite() && dt_s > 0.0;
        let i_valid = i_batt_amps.is_finite();
        self.v_valid = v_valid;
        self.i_valid = i_valid;

        if dt_valid {
            let elapsed_ns = seconds_to_ns_saturating(dt_s);
            self.time_since_fit_ns = self.time_since_fit_ns.saturating_add(elapsed_ns);
        }

        let mut event_flags = BatteryEsrStatusFlags::NONE;
        let mut sample_ok = v_valid && i_valid && dt_valid;

        if !sample_ok {
            self.notify_discontinuity();
            if v_valid && i_valid {
                event_flags.insert(BatteryEsrStatusFlags::DISCONTINUITY);
            }
        } else if !self.filter_valid || dt_s > self.params.dt_max_s || self.holdoff_s > 0.0 {
            if self.holdoff_s > 0.0 {
                self.holdoff_s -= dt_s;
                if self.holdoff_s < 0.0 {
                    self.holdoff_s = 0.0;
                }
                event_flags.insert(BatteryEsrStatusFlags::DISCONTINUITY);
            } else if dt_s > self.params.dt_max_s {
                event_flags.insert(BatteryEsrStatusFlags::DISCONTINUITY);
            }
            self.low_excitation = true;
            self.v_fast = v_in_volts;
            self.v_slow = v_in_volts;
            self.i_fast = i_batt_amps;
            self.i_slow = i_batt_amps;
            self.x2_env = 0.0;
            self.filter_valid = true;
        } else if !self.update_ewls_stats(v_in_volts, i_batt_amps, dt_s) {
            sample_ok = false;
            event_flags.insert(BatteryEsrStatusFlags::DISCONTINUITY);
        }

        self.meas_valid = sample_ok;
        let v_ref = self.voltage_ref_baseline(v_in_volts);
        if sample_ok {
            let (v_comp, compensated, clamped) =
                self.compensate_with_ref(v_in_volts, i_batt_amps, v_ref);
            self.v_comp = v_comp;
            self.compensated = compensated;
            self.comp_clamped = clamped;
        } else {
            self.compensated = false;
            self.comp_clamped = false;
            self.v_comp = if v_valid { v_in_volts } else { 0.0 };
        }

        self.status_flags = self.build_status_flags(event_flags);

        let v_comp_delta_volts = if sample_ok {
            self.v_comp - v_in_volts
        } else {
            0.0
        };
        let voltage_delta = if sample_ok && self.v_comp.is_finite() {
            Some(VoltageDelta::from_millivolts(round_f64_to_i32_saturating(
                (v_in_volts - self.v_comp) * 1_000.0,
            )))
        } else {
            None
        };

        BatteryEsrReading {
            v_comp_volts: self.v_comp,
            v_comp_delta_volts,
            voltage_delta,
            r_learned_ohm: self.learned_resistance_ohm(),
            r_usable_ohm: self.usable_resistance_ohm(v_ref),
            r_std_ohm: self.r_std_ohm,
            r_sq: self.r_sq,
            fit_age_ms: self.fit_age_ms(),
            update_count: self.update_count,
            status_flags: self.status_flags,
        }
    }

    fn reset_ewls_stats(&mut self) {
        self.s_ii = 0.0;
        self.s_iv = 0.0;
        self.s_vv = 0.0;
        self.w_ex = 0.0;
        self.x2_env = 0.0;
    }

    fn voltage_ref_baseline(&self, v_in_volts: f64) -> f64 {
        if self.filter_valid && self.v_slow.is_finite() && self.v_slow > 0.0 {
            let slow_floor = self.v_slow * (1.0 + BATTERY_ESR_MAX_COMP_FRAC);
            if slow_floor > v_in_volts {
                slow_floor
            } else {
                v_in_volts
            }
        } else {
            v_in_volts
        }
    }

    fn selected_resistance_unclamped(&self) -> f64 {
        if self.override_enabled {
            if self.r_override_ohm.is_finite() && self.r_override_ohm > 0.0 {
                self.r_override_ohm
            } else {
                0.0
            }
        } else if self.est_valid && self.r_ohm.is_finite() && self.r_ohm > 0.0 {
            self.r_ohm
        } else {
            0.0
        }
    }

    fn build_status_flags(&self, event_flags: BatteryEsrStatusFlags) -> BatteryEsrStatusFlags {
        let mut f = event_flags;
        if !self.v_valid {
            f.insert(BatteryEsrStatusFlags::INVALID_VOLTAGE);
        }
        if !self.i_valid {
            f.insert(BatteryEsrStatusFlags::INVALID_CURRENT);
        }
        if self.meas_valid {
            f.insert(BatteryEsrStatusFlags::MEAS_VALID);
        }
        if self.est_valid {
            f.insert(BatteryEsrStatusFlags::EST_VALID);
        }
        if self.override_enabled {
            f.insert(BatteryEsrStatusFlags::OVERRIDE);
        }
        if self.compensated {
            f.insert(BatteryEsrStatusFlags::COMPENSATED);
        }
        if self.comp_clamped {
            f.insert(BatteryEsrStatusFlags::COMP_CLAMPED);
        }
        if self.low_excitation {
            f.insert(BatteryEsrStatusFlags::LOW_EXCITATION);
        }
        if self.poor_fit {
            f.insert(BatteryEsrStatusFlags::POOR_FIT);
        }
        f
    }

    fn compensate_with_ref(&self, v_in: f64, i_batt: f64, v_ref: f64) -> (f64, bool, bool) {
        if !v_in.is_finite() || v_in <= 0.0 {
            return (0.0, false, false);
        }
        if !i_batt.is_finite() || i_batt == 0.0 {
            return (v_in, false, false);
        }

        let r_raw = self.selected_resistance_unclamped();
        let r_max = battery_esr_max_ohm(v_ref);
        let mut clamped = false;
        let mut r_use = r_raw;
        if r_use > r_max {
            r_use = r_max;
            clamped = true;
        }
        if r_use <= 0.0 {
            return (v_in, false, false);
        }

        let mut delta_v = i_batt * r_use;
        let delta_max = BATTERY_ESR_MAX_COMP_FRAC * v_in;
        if !delta_v.is_finite() {
            delta_v = if i_batt > 0.0 { delta_max } else { -delta_max };
            clamped = true;
        } else if delta_v > delta_max {
            delta_v = delta_max;
            clamped = true;
        } else if delta_v < -delta_max {
            delta_v = -delta_max;
            clamped = true;
        }

        let mut v_comp = v_in + delta_v;
        if v_comp < 0.0 {
            v_comp = 0.0;
            clamped = true;
        } else if !v_comp.is_finite() {
            v_comp = v_in;
            clamped = true;
        }

        (v_comp, (v_comp - v_in).abs() > 0.0, clamped)
    }

    fn update_ewls_stats(&mut self, v_in: f64, i_batt: f64, dt: f64) -> bool {
        let af = exact_alpha(self.params.tau_fast_s, dt);
        let as_slow = exact_alpha(self.params.tau_slow_s, dt);
        let a_env = exact_alpha(self.params.tau_env_s(), dt);

        self.v_fast += af * (v_in - self.v_fast);
        self.v_slow += as_slow * (v_in - self.v_slow);
        self.i_fast += af * (i_batt - self.i_fast);
        self.i_slow += as_slow * (i_batt - self.i_slow);

        let x = self.i_fast - self.i_slow;
        let y = -(self.v_fast - self.v_slow);
        let xx = x * x;
        let xy = x * y;
        let yy = y * y;

        self.x2_env += a_env * (xx - self.x2_env);
        if !xx.is_finite()
            || !xy.is_finite()
            || !yy.is_finite()
            || !self.x2_env.is_finite()
            || self.x2_env < 0.0
        {
            self.reset_ewls_stats();
            self.filter_valid = false;
            self.poor_fit = true;
            self.low_excitation = true;
            return false;
        }

        let floor2 = BATTERY_ESR_EX_FLOOR_A * BATTERY_ESR_EX_FLOOR_A;
        let active = (self.x2_env > floor2) || (xx > floor2);
        if !active {
            // Paused forgetting: preserve sufficient statistics across quiet/constant-load periods.
            self.low_excitation = true;
            return true;
        }

        let forget = 1.0 - exact_alpha(BATTERY_ESR_MEM_TAU_S, dt);
        self.s_ii = self.s_ii * forget + dt * xx;
        self.s_iv = self.s_iv * forget + dt * xy;
        self.s_vv = self.s_vv * forget + dt * yy;
        self.w_ex = self.w_ex * forget + dt;

        if !self.s_ii.is_finite()
            || !self.s_iv.is_finite()
            || !self.s_vv.is_finite()
            || !self.w_ex.is_finite()
            || !(self.s_ii * self.s_vv).is_finite()
            || self.s_ii < 0.0
            || self.s_vv < 0.0
            || self.w_ex < 0.0
        {
            self.reset_ewls_stats();
            self.filter_valid = false;
            self.poor_fit = true;
            self.low_excitation = true;
            return false;
        }

        if self.w_ex < self.params.min_window_s()
            || self.s_ii <= BATTERY_ESR_MIN_EX_ENERGY_A2S
            || self.s_vv <= BATTERY_ESR_MIN_S_VV
        {
            self.low_excitation = true;
            return true;
        }

        self.low_excitation = false;

        let r_cand = self.s_iv / self.s_ii;
        let s_ee = (self.s_vv - r_cand * self.s_iv).max(0.0);
        let r_sq_cand = if self.s_iv > 0.0 {
            ((self.s_iv * self.s_iv) / (self.s_ii * self.s_vv)).min(1.0)
        } else {
            0.0
        };

        let dof = (self.w_ex / self.params.tau_slow_s - 1.0).max(1.0);
        let var_r = (s_ee / dof) / self.s_ii;
        let std_cand = var_r.max(0.0).sqrt();

        let v_ref = self.voltage_ref_baseline(v_in);
        let r_max = battery_esr_max_ohm(v_ref);

        if self.s_iv > 0.0
            && r_sq_cand >= BATTERY_ESR_MIN_R2
            && r_cand.is_finite()
            && r_cand >= 0.0
            && r_cand <= r_max
        {
            self.r_ohm = r_cand;
            self.r_std_ohm = std_cand;
            self.r_sq = r_sq_cand;
            self.est_valid = true;
            self.poor_fit = false;
            self.time_since_fit_ns = 0;
            self.update_count = self.update_count.saturating_add(1);
        } else {
            self.poor_fit = true;
            let contradicted = self.s_iv <= 0.0
                || r_sq_cand < BATTERY_ESR_CONTRA_R2
                || !r_cand.is_finite()
                || r_cand > r_max;
            if contradicted {
                self.est_valid = false;
                self.r_ohm = 0.0;
                self.r_std_ohm = std_cand;
                self.r_sq = r_sq_cand;
            }
        }

        true
    }
}

/// Returns the pack-voltage-scaled numerical plausibility ceiling in ohms.
#[must_use]
pub fn battery_esr_max_ohm(v_ref_volts: f64) -> f64 {
    let r = if v_ref_volts.is_finite() && v_ref_volts > 0.0 {
        BATTERY_ESR_MAX_OHM_PER_V * v_ref_volts
    } else {
        1.0
    };
    if r > BATTERY_ESR_MIN_OHM_BOUND {
        r
    } else {
        BATTERY_ESR_MIN_OHM_BOUND
    }
}

/// Converts a typed [`BatteryCurrent`] to signed amps (`Out` positive, `In` negative).
///
/// Returns `None` for [`BatteryCurrent::Unknown`].
#[must_use]
pub fn battery_current_to_amps(current: BatteryCurrent) -> Option<f64> {
    match current {
        BatteryCurrent::Zero => Some(0.0),
        BatteryCurrent::Out(m) => Some(f64::from(m.as_milliamps()) * 1e-3),
        BatteryCurrent::In(m) => Some(-(f64::from(m.as_milliamps()) * 1e-3)),
        BatteryCurrent::Unknown(_) => None,
    }
}

/// Exact discrete-time first-order filter coefficient `1 - exp(-dt/tau)`.
///
/// Uses a 4th-order Taylor expansion for `dt / tau < 0.1` to prevent catastrophic cancellation.
fn exact_alpha(tau_s: f64, dt_s: f64) -> f64 {
    if dt_s <= 0.0 {
        return 0.0;
    }
    if tau_s <= 0.0 {
        return 1.0;
    }
    let x = dt_s / tau_s;
    if x >= 10.0 {
        return 1.0;
    }
    if x < 0.1 {
        return x * (1.0 - x * (0.5 - x * ((1.0 / 6.0) - x * (1.0 / 24.0))));
    }
    1.0 - (-x).exp()
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss
)]
fn seconds_to_ns_saturating(dt_s: f64) -> u64 {
    const MAX_DT_S: f64 = (u64::MAX as f64) * 1e-9;
    if !dt_s.is_finite() || dt_s <= 0.0 {
        return 0;
    }
    if dt_s >= MAX_DT_S {
        return u64::MAX;
    }
    (dt_s * 1e9).round().clamp(0.0, u64::MAX as f64) as u64
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss
)]
fn round_f64_to_u32_saturating(value: f64) -> u32 {
    if !value.is_finite() || value <= 0.0 {
        return 0;
    }
    value.round().clamp(0.0, f64::from(u32::MAX)) as u32
}

#[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
fn round_f64_to_i32_saturating(value: f64) -> i32 {
    if !value.is_finite() {
        return 0;
    }
    value
        .round()
        .clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss
)]
fn round_ratio_to_permille(value: f64) -> u16 {
    if !value.is_finite() || value <= 0.0 {
        return 0;
    }
    (value.clamp(0.0, 1.0) * 1_000.0).round() as u16
}

/// State-of-charge band used to bucket learned internal-resistance observations.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum ResistanceSocBand {
    /// Low state of charge (`0..=25%`).
    Low,
    /// Mid state of charge (`26..=75%`).
    Mid,
    /// High state of charge (`76..=100%`).
    High,
}

impl ResistanceSocBand {
    /// Number of `SoC` bands.
    pub const COUNT: usize = 3;
    /// All `SoC` bands in ascending order.
    pub const ALL: [Self; Self::COUNT] = [Self::Low, Self::Mid, Self::High];

    /// Classifies a [`BatteryLevel`] into its `SoC` band.
    #[must_use]
    pub const fn from_level(level: BatteryLevel) -> Self {
        let pct = level.as_percent();
        if pct <= 25 {
            Self::Low
        } else if pct <= 75 {
            Self::Mid
        } else {
            Self::High
        }
    }

    /// Returns the zero-based array index for this band.
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::Low => 0,
            Self::Mid => 1,
            Self::High => 2,
        }
    }
}

/// Temperature band used to bucket learned internal-resistance observations.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum ResistanceTempBand {
    /// Cold pack (`< 10°C`).
    Cold,
    /// Cool pack (`10°C..20°C`).
    Cool,
    /// Normal ambient pack (`20°C..35°C`).
    Normal,
    /// Warm pack (`>= 35°C`).
    Warm,
}

impl ResistanceTempBand {
    /// Number of temperature bands.
    pub const COUNT: usize = 4;
    /// All temperature bands in ascending order.
    pub const ALL: [Self; Self::COUNT] = [Self::Cold, Self::Cool, Self::Normal, Self::Warm];

    /// Classifies a [`Temperature`] into its temperature band.
    #[must_use]
    pub const fn from_temperature(temp: Temperature) -> Self {
        let mc = temp.as_millicelsius();
        if mc < 10_000 {
            Self::Cold
        } else if mc < 20_000 {
            Self::Cool
        } else if mc < 35_000 {
            Self::Normal
        } else {
            Self::Warm
        }
    }

    /// Returns the zero-based array index for this band.
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::Cold => 0,
            Self::Cool => 1,
            Self::Normal => 2,
            Self::Warm => 3,
        }
    }
}

/// One candidate resistance observation submitted to [`LearnedResistanceTracker`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ResistanceObservation {
    /// Observed pack resistance in milliohms.
    pub resistance: EffectiveResistance,
    /// Goodness-of-fit `R^2` scaled to `0..=1000`.
    pub r_sq_permille: u16,
    /// Optional battery state of charge at observation time.
    pub soc: Option<BatteryLevel>,
    /// Optional pack temperature at observation time.
    pub temperature: Option<Temperature>,
    /// Verification provenance of the underlying telemetry.
    pub verification: VerificationStatus,
    /// Optional host monotonic timestamp of the observation.
    pub observed_at: Option<MonotonicTimestamp>,
}

/// Robust summary statistics computed over a bounded observation ring buffer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ResistanceStats {
    /// Exact median resistance in milliohms.
    pub median_milliohms: u32,
    /// 25th percentile (Type 7, integer-rounded) in milliohms.
    pub p25_milliohms: u32,
    /// 75th percentile (Type 7, integer-rounded) in milliohms.
    pub p75_milliohms: u32,
    /// Interquartile range (`p75 - p25`) in milliohms.
    pub iqr_milliohms: u32,
    /// Number of samples currently retained in the bounded window.
    pub sample_count: usize,
    /// Cumulative number of qualified observations recorded in this scope.
    pub total_observations: u64,
    /// Signed aging trend delta (`median - baseline`) in milliohms, when a baseline is set.
    pub delta_vs_baseline_milliohms: Option<i64>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct ResistanceRing<const N: usize> {
    samples: [u32; N],
    len: usize,
    cursor: usize,
    total: u64,
}

impl<const N: usize> Default for ResistanceRing<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> ResistanceRing<N> {
    const fn new() -> Self {
        Self {
            samples: [0; N],
            len: 0,
            cursor: 0,
            total: 0,
        }
    }

    fn push(&mut self, value: u32) {
        if N == 0 {
            return;
        }
        if let Some(slot) = self.samples.get_mut(self.cursor) {
            *slot = value;
        }
        self.cursor = (self.cursor + 1) % N;
        if self.len < N {
            self.len += 1;
        }
        self.total = self.total.saturating_add(1);
    }

    fn stats(&self, baseline: Option<EffectiveResistance>) -> Option<ResistanceStats> {
        if self.len == 0 {
            return None;
        }
        let mut sorted = [0_u32; N];
        let src = self.samples.get(..self.len)?;
        let dst = sorted.get_mut(..self.len)?;
        dst.copy_from_slice(src);
        dst.sort_unstable();

        let median_milliohms = sorted_median(dst)?;
        let p25_milliohms = sorted_quartile(dst, 1)?;
        let p75_milliohms = sorted_quartile(dst, 3)?;
        let iqr_milliohms = p75_milliohms.saturating_sub(p25_milliohms);
        let delta_vs_baseline_milliohms = baseline
            .filter(|b| b.as_milliohms() > 0)
            .map(|b| i64::from(median_milliohms) - i64::from(b.as_milliohms()));

        Some(ResistanceStats {
            median_milliohms,
            p25_milliohms,
            p75_milliohms,
            iqr_milliohms,
            sample_count: self.len,
            total_observations: self.total,
            delta_vs_baseline_milliohms,
        })
    }
}

fn sorted_median(sorted: &[u32]) -> Option<u32> {
    let n = sorted.len();
    if n == 0 {
        return None;
    }
    if n % 2 == 1 {
        sorted.get(n / 2).copied()
    } else {
        let lo = u64::from(*sorted.get(n / 2 - 1)?);
        let hi = u64::from(*sorted.get(n / 2)?);
        u32::try_from((lo + hi).div_ceil(2)).ok()
    }
}

/// Computes the Type 7 quartile (`quarter = 1` for p25, `3` for p75) rounded to nearest integer.
fn sorted_quartile(sorted: &[u32], quarter: usize) -> Option<u32> {
    let n = sorted.len();
    if n == 0 {
        return None;
    }
    if n == 1 {
        return sorted.first().copied();
    }
    let num = quarter.saturating_mul(n - 1);
    let lo_idx = num / 4;
    let rem = num % 4;
    let lo = u64::from(*sorted.get(lo_idx)?);
    if rem == 0 {
        return u32::try_from(lo).ok();
    }
    let hi = u64::from(*sorted.get(lo_idx + 1)?);
    let weight_hi = rem as u64;
    let weight_lo = 4 - weight_hi;
    u32::try_from((lo * weight_lo + hi * weight_hi + 2) / 4).ok()
}

/// Fixed-capacity aggregator of qualified pack resistance observations bucketed by `SoC` and
/// temperature.
///
/// Uses fixed-size ring buffers so recording and querying never allocate on the heap.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LearnedResistanceTracker {
    buckets: [[ResistanceRing<RESISTANCE_BUCKET_CAPACITY>; ResistanceTempBand::COUNT];
        ResistanceSocBand::COUNT],
    pack: ResistanceRing<RESISTANCE_PACK_CAPACITY>,
    baseline: Option<EffectiveResistance>,
    last_observed_at: Option<MonotonicTimestamp>,
}

impl Default for LearnedResistanceTracker {
    fn default() -> Self {
        Self::new(None)
    }
}

impl LearnedResistanceTracker {
    /// Creates an empty tracker with an optional profile/baseline resistance.
    #[must_use]
    pub const fn new(baseline: Option<EffectiveResistance>) -> Self {
        Self {
            buckets: [[ResistanceRing::new(); ResistanceTempBand::COUNT]; ResistanceSocBand::COUNT],
            pack: ResistanceRing::new(),
            baseline,
            last_observed_at: None,
        }
    }

    /// Updates the configured baseline resistance used for aging trend deltas.
    pub const fn set_baseline(&mut self, baseline: Option<EffectiveResistance>) {
        self.baseline = baseline;
    }

    /// Returns the configured baseline resistance, if any.
    #[must_use]
    pub const fn baseline(&self) -> Option<EffectiveResistance> {
        self.baseline
    }

    /// Clears all recorded observations while keeping the configured baseline.
    pub fn reset_observations(&mut self) {
        self.buckets =
            [[ResistanceRing::new(); ResistanceTempBand::COUNT]; ResistanceSocBand::COUNT];
        self.pack = ResistanceRing::new();
        self.last_observed_at = None;
    }

    /// Records a qualified observation into the pack-wide buffer and, when both `SoC` and
    /// temperature are provided, into the matching `(soc_band, temp_band)` bucket.
    ///
    /// Rejects zero or out-of-range resistance, `r_sq_permille` outside
    /// `[MIN_LEARNED_OBSERVATION_R_SQ_PERMILLE, 1000]`, and untrusted verification statuses.
    /// Returns `true` when the observation was accepted.
    pub fn record(&mut self, observation: ResistanceObservation) -> bool {
        let r_mohm = observation.resistance.as_milliohms();
        if r_mohm == 0
            || r_mohm > MAX_RESTORABLE_RESISTANCE_MILLIOHMS
            || observation.r_sq_permille < MIN_LEARNED_OBSERVATION_R_SQ_PERMILLE
            || observation.r_sq_permille > 1_000
            || !observation.verification.is_trusted()
        {
            return false;
        }

        self.pack.push(r_mohm);
        if let (Some(soc), Some(temp)) = (observation.soc, observation.temperature) {
            let soc_idx = ResistanceSocBand::from_level(soc).index();
            let temp_idx = ResistanceTempBand::from_temperature(temp).index();
            if let Some(ring) = self
                .buckets
                .get_mut(soc_idx)
                .and_then(|row| row.get_mut(temp_idx))
            {
                ring.push(r_mohm);
            }
        }
        if let Some(ts) = observation.observed_at {
            self.last_observed_at = Some(ts);
        }
        true
    }

    /// Attempts to record a [`BatteryEsrReading`] directly, skipping overrides, invalid
    /// estimates, and poor fits.
    pub fn record_from_reading(
        &mut self,
        reading: &BatteryEsrReading,
        soc: Option<BatteryLevel>,
        temperature: Option<Temperature>,
        verification: VerificationStatus,
        observed_at: Option<MonotonicTimestamp>,
    ) -> bool {
        if !reading.status_flags.is_est_valid()
            || reading.status_flags.is_override()
            || reading.status_flags.is_poor_fit()
        {
            return false;
        }
        let Some(resistance) = reading.effective_resistance() else {
            return false;
        };
        let r_sq_permille = round_ratio_to_permille(reading.r_sq);
        self.record(ResistanceObservation {
            resistance,
            r_sq_permille,
            soc,
            temperature,
            verification,
            observed_at,
        })
    }

    /// Returns robust statistics for one `(soc_band, temp_band)` bucket, if non-empty.
    #[must_use]
    pub fn bucket_stats(
        &self,
        soc_band: ResistanceSocBand,
        temp_band: ResistanceTempBand,
    ) -> Option<ResistanceStats> {
        self.buckets
            .get(soc_band.index())
            .and_then(|row| row.get(temp_band.index()))
            .and_then(|ring| ring.stats(self.baseline))
    }

    /// Returns robust statistics across all pack-wide observations, if non-empty.
    #[must_use]
    pub fn pack_stats(&self) -> Option<ResistanceStats> {
        self.pack.stats(self.baseline)
    }

    /// Returns total qualified observations accepted across the pack.
    #[must_use]
    pub const fn total_observations(&self) -> u64 {
        self.pack.total
    }

    /// Returns the timestamp of the most recently recorded observation carrying one.
    #[must_use]
    pub const fn last_observed_at(&self) -> Option<MonotonicTimestamp> {
        self.last_observed_at
    }
}

/// Converts pack resistance in milliohms to single-cell resistance (`R_cell = R_pack * P / S`).
///
/// Uses checked `u64` arithmetic with round-to-nearest integer division. Returns `None` if
/// either count is zero or if the result overflows `u32`.
#[must_use]
pub fn pack_to_cell_resistance_milliohms(
    r_pack_milliohms: u32,
    series_count: SeriesCount,
    parallel_count: ParallelCount,
) -> Option<u32> {
    let s = u64::from(series_count.get());
    let p = u64::from(parallel_count.get());
    if s == 0 || p == 0 {
        return None;
    }
    let numerator = u64::from(r_pack_milliohms).checked_mul(p)?;
    let rounded = numerator.checked_add(s / 2)? / s;
    u32::try_from(rounded).ok()
}

/// Provenance of an effective resistance chosen by [`ConservativeResistancePolicy`].
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ResistanceProvenance {
    /// Configured baseline resistance was used directly.
    Baseline,
    /// Qualified learned resistance was selected directly.
    Learned,
    /// Baseline resistance was retained as a safety floor because learned resistance was lower.
    ConservativeBaselineFloor,
    /// Neither baseline nor qualified learned resistance was available.
    Unavailable,
}

/// Result of applying [`ConservativeResistancePolicy`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EffectiveResistanceSelection {
    /// Selected resistance value, when available.
    pub resistance: Option<EffectiveResistance>,
    /// Selection provenance for telemetry and UI disclosure.
    pub provenance: ResistanceProvenance,
}

/// Conservative policy governing how learned resistance interacts with baseline safety limits.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ConservativeResistancePolicy {
    /// Minimum qualified observations required before learned resistance is eligible.
    pub min_observations: u64,
    /// Maximum allowed IQR-to-median spread in permille (`0..=1000`).
    pub max_iqr_ratio_permille: u16,
    /// Whether callers have explicitly authorized relaxing safety projections below baseline.
    pub allow_safety_relaxation: bool,
}

impl Default for ConservativeResistancePolicy {
    fn default() -> Self {
        Self::new(
            DEFAULT_MIN_RESISTANCE_OBSERVATIONS,
            DEFAULT_MAX_RESISTANCE_IQR_PERMILLE,
        )
    }
}

impl ConservativeResistancePolicy {
    /// Creates a conservative policy that refuses to lower safety resistance below baseline.
    #[must_use]
    pub const fn new(min_observations: u64, max_iqr_ratio_permille: u16) -> Self {
        Self {
            min_observations,
            max_iqr_ratio_permille,
            allow_safety_relaxation: false,
        }
    }

    /// Returns a copy with explicit authorization to relax safety limits below baseline.
    #[must_use]
    pub const fn with_safety_relaxation_authorized(mut self, allow: bool) -> Self {
        self.allow_safety_relaxation = allow;
        self
    }

    /// Selects effective resistance for **safety and warning projections**.
    ///
    /// When both baseline and qualified learned resistance exist:
    /// - If `learned > baseline`, selects `learned` ([`ResistanceProvenance::Learned`]).
    /// - If `learned < baseline`, keeps `baseline` ([`ResistanceProvenance::ConservativeBaselineFloor`])
    ///   unless `allow_safety_relaxation` is explicitly enabled.
    /// - If `learned == baseline`, returns `baseline` ([`ResistanceProvenance::Baseline`]).
    #[must_use]
    pub fn select_for_safety(
        &self,
        baseline: Option<EffectiveResistance>,
        learned: Option<ResistanceStats>,
    ) -> EffectiveResistanceSelection {
        let baseline = baseline.filter(|b| b.as_milliohms() > 0);
        let learned = self.qualified_learned(learned);
        match (baseline, learned) {
            (Some(b), Some(l)) if l.as_milliohms() > b.as_milliohms() => {
                EffectiveResistanceSelection {
                    resistance: Some(l),
                    provenance: ResistanceProvenance::Learned,
                }
            }
            (Some(b), Some(l)) if l.as_milliohms() < b.as_milliohms() => {
                if self.allow_safety_relaxation {
                    EffectiveResistanceSelection {
                        resistance: Some(l),
                        provenance: ResistanceProvenance::Learned,
                    }
                } else {
                    EffectiveResistanceSelection {
                        resistance: Some(b),
                        provenance: ResistanceProvenance::ConservativeBaselineFloor,
                    }
                }
            }
            (Some(b), _) => EffectiveResistanceSelection {
                resistance: Some(b),
                provenance: ResistanceProvenance::Baseline,
            },
            (None, Some(l)) => EffectiveResistanceSelection {
                resistance: Some(l),
                provenance: ResistanceProvenance::Learned,
            },
            (None, None) => EffectiveResistanceSelection {
                resistance: None,
                provenance: ResistanceProvenance::Unavailable,
            },
        }
    }

    /// Selects effective resistance for **display and non-safety estimation**.
    ///
    /// Prefers qualified learned resistance when present, falling back to baseline or
    /// [`ResistanceProvenance::Unavailable`].
    #[must_use]
    pub fn select_for_display(
        &self,
        baseline: Option<EffectiveResistance>,
        learned: Option<ResistanceStats>,
    ) -> EffectiveResistanceSelection {
        let baseline = baseline.filter(|b| b.as_milliohms() > 0);
        if let Some(l) = self.qualified_learned(learned) {
            return EffectiveResistanceSelection {
                resistance: Some(l),
                provenance: ResistanceProvenance::Learned,
            };
        }
        match baseline {
            Some(b) => EffectiveResistanceSelection {
                resistance: Some(b),
                provenance: ResistanceProvenance::Baseline,
            },
            None => EffectiveResistanceSelection {
                resistance: None,
                provenance: ResistanceProvenance::Unavailable,
            },
        }
    }

    fn qualified_learned(&self, learned: Option<ResistanceStats>) -> Option<EffectiveResistance> {
        let stats = learned?;
        if stats.total_observations < self.min_observations || stats.median_milliohms == 0 {
            return None;
        }
        let lhs = u128::from(stats.iqr_milliohms) * 1_000;
        let rhs = u128::from(stats.median_milliohms) * u128::from(self.max_iqr_ratio_permille);
        if lhs > rhs {
            return None;
        }
        Some(EffectiveResistance::from_milliohms(stats.median_milliohms))
    }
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

        fn next_gauss(&mut self) -> f64 {
            let u1 = self.next_u().max(1e-6);
            let u2 = self.next_u();
            (-2.0 * u1.ln()).sqrt() * (std::f64::consts::TAU * u2).cos()
        }
    }

    fn rc_alpha(tau_s: f64, dt_s: f64) -> f64 {
        let x = dt_s / tau_s;
        if x > 10.0 { 1.0 } else { -(-x).exp_m1() }
    }

    fn assert_near(actual: f64, expected: f64, tol: f64, label: &str) {
        assert!(
            actual.is_finite() && (actual - expected).abs() <= tol,
            "{label}: got {actual:.6}, expected {expected:.6} (tol {tol:.6})"
        );
    }

    #[test]
    fn instantaneous_resistive_sag_and_regen() {
        let mut st = BatteryEsrEstimator::high_rate_local();
        let r_true = 0.08;
        let dt = 0.01;
        let v_ocv = 48.0;

        let r0 = st.step(v_ocv, 0.0, dt);
        assert_near(r0.v_comp_volts, v_ocv, 1e-9, "startup v_comp");
        assert!(r0.status_flags.is_meas_valid());
        assert!(r0.status_flags.is_low_excitation());
        assert!(!r0.status_flags.is_est_valid());
        assert!(!r0.status_flags.is_compensated());

        for _ in 0..4 {
            for _ in 0..150 {
                let ib = 40.0;
                st.step(v_ocv - ib * r_true, ib, dt);
            }
            for _ in 0..150 {
                let ib = -30.0;
                st.step(v_ocv - ib * r_true, ib, dt);
            }
        }

        assert!(st.is_est_valid() && st.update_count() > 0);
        assert_near(st.learned_resistance_ohm(), r_true, 0.003, "learned ESR");
        assert_near(st.override_resistance_ohm(), 0.0, 1e-9, "override off");
        assert!(st.r_squared() > 0.99);
        assert!(st.uncertainty_ohm() < 0.002);

        let rd = st.step(v_ocv - 40.0 * r_true, 40.0, dt);
        assert_near(rd.v_comp_volts, v_ocv, 0.15, "discharge comp");
        assert!(rd.status_flags.is_compensated() && !rd.status_flags.is_comp_clamped());

        let rr = st.step(v_ocv + 30.0 * r_true, -30.0, dt);
        assert_near(rr.v_comp_volts, v_ocv, 0.12, "regen comp");

        let rz = st.step(v_ocv, 0.0, dt);
        assert_near(rz.v_comp_volts, v_ocv, 1e-9, "zero current comp");
        assert!(!rz.status_flags.is_compensated());
    }

    #[test]
    fn thevenin_first_and_second_order_polarization() {
        let dt = 0.01;
        let v_ocv = 46.8;

        let mut st1 = BatteryEsrEstimator::high_rate_local();
        let (r0, r1, tau1) = (0.06, 0.04, 2.0);
        let mut vp1 = 0.0;
        let (mut sse_raw1, mut sse_comp1, mut n1) = (0.0, 0.0, 0_u32);
        for k in 0..4_000 {
            let p = (k / 200) % 4;
            let ib = match p {
                1 => 35.0,
                2 => 15.0,
                3 => -20.0,
                _ => 0.0,
            };
            vp1 += rc_alpha(tau1, dt) * (ib * r1 - vp1);
            let v_in = v_ocv - ib * r0 - vp1;
            let reading = st1.step(v_in, ib, dt);
            if k >= 1_000 {
                sse_raw1 += (v_in - v_ocv).powi(2);
                sse_comp1 += (reading.v_comp_volts - v_ocv).powi(2);
                n1 += 1;
            }
        }
        let r_eff1 = st1.learned_resistance_ohm();
        assert!(st1.is_est_valid());
        assert!(r_eff1 >= r0 - 0.005 && r_eff1 <= r0 + r1 + 0.005);
        assert!(st1.uncertainty_ohm() > 0.0002);
        assert!((sse_comp1 / f64::from(n1)).sqrt() < (sse_raw1 / f64::from(n1)).sqrt() * 0.35);

        let mut st2 = BatteryEsrEstimator::high_rate_local();
        let (r0_2, r1_2, tau1_2, r2_2, tau2_2) = (0.05, 0.03, 1.5, 0.04, 30.0);
        vp1 = 0.0;
        let mut vp2 = 0.0;
        let (mut sse_raw2, mut sse_comp2, mut n2) = (0.0, 0.0, 0_u32);
        for k in 0..6_000 {
            let p = (k / 200) % 5;
            let ib = match p {
                1 => 35.0,
                2 => 15.0 + 10.0 * (2.0 * f64::from(k) * dt).sin(),
                3 => -20.0,
                _ => 0.0,
            };
            vp1 += rc_alpha(tau1_2, dt) * (ib * r1_2 - vp1);
            vp2 += rc_alpha(tau2_2, dt) * (ib * r2_2 - vp2);
            let v_in = v_ocv - ib * r0_2 - vp1 - vp2;
            let reading = st2.step(v_in, ib, dt);
            if k >= 2_000 {
                sse_raw2 += (v_in - v_ocv).powi(2);
                sse_comp2 += (reading.v_comp_volts - v_ocv).powi(2);
                n2 += 1;
            }
        }
        let r_eff2 = st2.learned_resistance_ohm();
        assert!(st2.is_est_valid());
        assert!(r_eff2 >= r0_2 && r_eff2 <= r0_2 + r1_2 + r2_2);
        assert!((sse_comp2 / f64::from(n2)).sqrt() < (sse_raw2 / f64::from(n2)).sqrt() * 0.45);
    }

    #[test]
    fn noise_quantization_and_vi_lag() {
        let mut rng = Lcg(0xCAFE_1234);
        let mut st = BatteryEsrEstimator::high_rate_local();
        let dt = 0.01;
        let r_true = 0.06;
        let v_ocv = 46.8;

        for k in 0..6_000 {
            let ib = if (k / 200) % 2 == 0 { 6.0 } else { 0.0 };
            let v_m = (v_ocv - ib * r_true) + 0.02 * rng.next_gauss();
            let i_m = ib + 2.0 * rng.next_gauss();
            st.step(v_m, i_m, dt);
        }
        assert!(st.is_est_valid());
        assert_near(st.learned_resistance_ohm(), r_true, 0.008, "noisy ESR");

        let mut st_lag = BatteryEsrEstimator::high_rate_local();
        let mut i_buf = [0.0_f64; 4];
        let (mut v_lpf, mut i_lpf) = (v_ocv, 0.0);
        let a_lpf = rc_alpha(1.0 / (std::f64::consts::TAU * 45.0), dt);
        for k in 0..4_000_usize {
            let p = (k / 150) % 4;
            let ib = match p {
                1 => 30.0,
                2 => 10.0 + 10.0 * (1.5 * f64::from(u32::try_from(k).unwrap()) * dt).sin(),
                3 => -20.0,
                _ => 0.0,
            };
            let v_m = (((v_ocv - ib * r_true) + 0.02 * rng.next_gauss()) * 10.0).round() / 10.0;
            i_buf[k % 4] = ((ib + 0.5 * rng.next_gauss()) * 4.0).round() / 4.0;
            let i_m = i_buf[(k + 2) % 4];
            v_lpf += a_lpf * (v_m - v_lpf);
            i_lpf += a_lpf * (i_m - i_lpf);
            st_lag.step(v_lpf, i_lpf, dt);
        }
        assert!(st_lag.is_est_valid());
        assert_near(st_lag.learned_resistance_ohm(), r_true, 0.01, "lagged ESR");
    }

    #[test]
    fn irregular_dt_and_discontinuity_recovery() {
        let mut rng = Lcg(0x55AA_3311);
        let mut st = BatteryEsrEstimator::high_rate_local();
        let r_true = 0.08;
        let mut t = 0.0;
        let mut v_ocv = 48.0;

        for _ in 0..2_500 {
            let dt = 0.005 + 0.045 * rng.next_u();
            t += dt;
            let ib = if t % 4.0 < 2.0 { 30.0 } else { 0.0 };
            st.step(
                v_ocv - ib * r_true + 0.01 * rng.next_gauss(),
                ib + 0.2 * rng.next_gauss(),
                dt,
            );
        }
        assert!(st.is_est_valid());
        assert_near(st.learned_resistance_ohm(), r_true, 0.008, "jitter ESR");

        let r_before = st.learned_resistance_ohm();
        let upd_before = st.update_count();
        v_ocv = 44.0;
        let gap = st.step(v_ocv - 25.0 * r_true, 25.0, 4.0);
        assert!(gap.status_flags.has_discontinuity());
        assert_eq!(st.update_count(), upd_before);
        assert_near(
            st.learned_resistance_ohm(),
            r_before,
            1e-9,
            "gap preserves R",
        );
        assert_near(gap.v_comp_volts, v_ocv, 0.25, "gap comp");
        assert!(st.time_since_fit_s() >= 3.9);

        let inv_v = st.step(f64::NAN, 10.0, 0.01);
        assert_near(inv_v.v_comp_volts, 0.0, 1e-9, "NaN V");
        assert!(inv_v.status_flags.has_invalid_voltage() && !inv_v.status_flags.is_meas_valid());
        let inv_i = st.step(42.0, f64::NAN, 0.01);
        assert_near(inv_i.v_comp_volts, 42.0, 1e-9, "NaN I");
        assert!(inv_i.status_flags.has_invalid_current() && !inv_i.status_flags.is_meas_valid());
        let rec = st.step(42.0, 0.0, 0.01);
        assert_near(rec.v_comp_volts, 42.0, 1e-9, "recovery");
        assert!(st.is_filter_valid());
        assert_near(st.learned_resistance_ohm(), r_before, 1e-9, "rec R");

        st.notify_discontinuity();
        assert!(!st.is_filter_valid() && st.is_est_valid());
        let age_pre = st.time_since_fit_s();
        st.step(42.0, 0.0, 0.01);
        assert!(st.is_filter_valid() && st.time_since_fit_s() > age_pre + 0.005);

        let mut fast = BatteryEsrEstimator::high_rate_local();
        let mut slow = BatteryEsrEstimator::high_rate_local();
        for k in 0..2_000 {
            let ib = if (k / 150) % 2 == 0 { 25.0 } else { 0.0 };
            fast.step(48.0 - ib * r_true, ib, 0.01);
        }
        for k in 0..200 {
            let ib = if (k / 15) % 2 == 0 { 25.0 } else { 0.0 };
            slow.step(48.0 - ib * r_true, ib, 0.10);
        }
        assert!(fast.is_est_valid() && slow.is_est_valid());
        assert_near(
            fast.learned_resistance_ohm(),
            slow.learned_resistance_ohm(),
            0.005,
            "100 Hz vs 10 Hz agreement",
        );
    }

    #[test]
    fn zero_excitation_and_paused_forgetting() {
        let mut st_quiet = BatteryEsrEstimator::high_rate_local();
        for k in 0..2_000 {
            let ib = 0.10 * (0.05 * f64::from(k)).sin();
            st_quiet.step(48.0 - ib * 0.08, ib, 0.01);
        }
        assert!(!st_quiet.is_est_valid() && st_quiet.update_count() == 0);
        assert!(st_quiet.status_flags().is_low_excitation());

        let mut rng = Lcg(0x7777_8888);
        let mut st_noise = BatteryEsrEstimator::high_rate_local();
        for _ in 0..6_000 {
            st_noise.step(48.0 + 0.03 * rng.next_gauss(), 3.0 * rng.next_gauss(), 0.01);
        }
        assert!(!st_noise.is_est_valid());
        assert!(st_noise.status_flags().is_poor_fit());

        let mut st = BatteryEsrEstimator::high_rate_local();
        let r_true = 0.10;
        let mut v_ocv = 50.0;
        for _ in 0..4 {
            for _ in 0..150 {
                st.step(v_ocv - 25.0 * r_true, 25.0, 0.01);
            }
            for _ in 0..150 {
                st.step(v_ocv, 0.0, 0.01);
            }
        }
        let r_learned = st.learned_resistance_ohm();
        assert_near(r_learned, r_true, 0.005, "initial learned");

        let mut last = st.step(v_ocv - 25.0 * r_true, 25.0, 0.01);
        for _ in 0..1_000 {
            v_ocv -= 6.0 / 60_000.0;
            last = st.step(v_ocv - 25.0 * r_true, 25.0, 0.01);
        }
        let r_after_step_settle = st.learned_resistance_ohm();
        assert_near(r_after_step_settle, r_learned, 0.005, "step-entry drift");
        for _ in 0..59_000 {
            v_ocv -= 6.0 / 60_000.0;
            last = st.step(v_ocv - 25.0 * r_true, 25.0, 0.01);
        }
        assert!(st.is_est_valid() && last.status_flags.is_compensated());
        assert_near(
            st.learned_resistance_ohm(),
            r_after_step_settle,
            1e-12,
            "paused forgetting once settled",
        );
        assert_near(last.v_comp_volts, v_ocv, 0.15, "post-idle comp");
        assert!(st.time_since_fit_s() > 590.0);

        // Fit age remains exact past float32 ULP stall at 72.8 hours once settled at idle.
        for _ in 0..800 {
            st.step(v_ocv, 0.0, 0.01);
        }
        st.time_since_fit_ns = 270_000_000_000_000;
        for _ in 0..100 {
            st.step(v_ocv, 0.0, 0.01);
        }
        assert!(st.time_since_fit_s() > 270_000.9);
        assert!(st.status_flags().is_low_excitation());
    }

    #[test]
    fn pack_diversity_and_compensation_clamping() {
        let packs = [
            (14.8, 3.0, 0.200, 0.010),
            (46.8, 35.0, 0.080, 0.005),
            (48.0, 20.0, 0.600, 0.025),
            (74.0, 100.0, 0.025, 0.003),
        ];
        for (idx, (v, i, r, tol)) in packs.iter().copied().enumerate() {
            let mut st = BatteryEsrEstimator::high_rate_local();
            for k in 0..3_000 {
                let ib = if (k / 120) % 2 == 0 { i } else { 0.0 };
                st.step(v - ib * r, ib, 0.01);
            }
            assert!(st.is_est_valid());
            assert_near(st.learned_resistance_ohm(), r, tol, "pack ESR");
            if idx == 2 {
                let clamped = st.step(36.0, 20.0, 0.01);
                assert_near(clamped.v_comp_volts, 45.0, 0.1, "25% clamp");
                assert!(clamped.status_flags.is_comp_clamped());
            }
        }
    }

    #[test]
    fn contradiction_hysteresis_override_and_display_step() {
        let mut st = BatteryEsrEstimator::high_rate_local();
        // Invalid dt omits MEAS_VALID and raises DISCONTINUITY.
        let bad_dt = st.step(48.0, 10.0, 0.0);
        assert!(!bad_dt.status_flags.is_meas_valid() && bad_dt.status_flags.has_discontinuity());

        // Contradictory polarity (voltage rises under discharge load).
        for k in 0..2_000 {
            let ib = if (k / 100) % 2 == 0 { 35.0 } else { 0.0 };
            st.step(48.0 + ib * 0.05, ib, 0.01);
        }
        assert!(!st.is_est_valid() && st.status_flags().is_poor_fit());
        assert_near(st.learned_resistance_ohm(), 0.0, 1e-9, "contradicted R");

        // Hysteresis band [0.15, 0.40) retains est_valid and flags POOR_FIT across idle.
        let mut st_hyst = BatteryEsrEstimator::high_rate_local();
        for k in 0..800 {
            let ib = if (k / 100) % 2 == 0 { 30.0 } else { 0.0 };
            st_hyst.step(48.0 - ib * 0.08, ib, 0.01);
        }
        assert!(st_hyst.is_est_valid());
        st_hyst.s_ii = 100.0;
        st_hyst.s_iv = 10.0;
        st_hyst.s_vv = 4.0; // R^2 = 0.25 in [0.15, 0.40)
        st_hyst.x2_env = 1.0;
        let hyst = st_hyst.step(48.0 - 0.1, 1.0, 0.01);
        assert!(hyst.status_flags.is_est_valid() && hyst.status_flags.is_poor_fit());
        for _ in 0..500 {
            st_hyst.step(48.0, 0.0, 0.01);
        }
        assert!(st_hyst.status_flags().is_poor_fit() && st_hyst.status_flags().is_low_excitation());
        for k in 0..4_000 {
            let ib = if (k / 100) % 2 == 0 { 30.0 } else { 0.0 };
            st_hyst.step(48.0 - ib * 0.08, ib, 0.01);
        }
        assert!(st_hyst.is_est_valid() && !st_hyst.status_flags().is_poor_fit());

        // Override sanitization, clamping, sustained ceiling, and reset preservation.
        st.set_override(Some(-1.0));
        assert_near(st.override_resistance_ohm(), 0.0, 1e-9, "negative override");
        st.set_override(Some(f64::NAN));
        assert_near(st.override_resistance_ohm(), 0.0, 1e-9, "NaN override");
        st.set_override(Some(-0.0));
        assert!(!st.override_resistance_ohm().is_sign_negative());
        st.set_override(Some(0.5));
        assert_near(st.compensate(40.0, 100.0), 50.0, 1e-6, "+25% clamp");
        assert_near(st.compensate(40.0, -100.0), 30.0, 1e-6, "-25% clamp");
        st.set_override(Some(1.2));
        assert_near(st.usable_resistance_ohm(12.0), 0.5, 1e-9, "min ceiling");
        assert_near(st.usable_resistance_ohm(48.0), 1.2, 1e-9, "48V allows 1.2");
        st.reset();
        assert!(st.status_flags().is_override());
        assert_near(
            st.override_resistance_ohm(),
            1.2,
            1e-9,
            "reset keeps override",
        );
        st.set_override(None);
        assert!(!st.status_flags().is_override());

        // Display voltage step seeding, fallback on missing current, and hold on rejected sample.
        let mut st_disp = BatteryEsrEstimator::high_rate_local();
        st_disp.step(42.0, 20.0, 0.01);
        let mut disp = st_disp.display_voltage_step(0.0, 0.25);
        assert_near(disp, 42.0, 1e-9, "display seed");
        st_disp.set_override(Some(0.3));
        st_disp.step(42.0, 20.0, 0.01);
        disp = st_disp.display_voltage_step(disp, 0.25);
        assert_near(disp, 43.5, 1e-9, "display comp step");
        st_disp.step(41.5, f64::NAN, 0.01);
        disp = st_disp.display_voltage_step(disp, 0.25);
        assert_near(disp, 43.0, 1e-9, "display missing current");
        for _ in 0..100 {
            st_disp.step(40.0, 20.0, 0.01);
        }
        let ovf = st_disp.step(50.0, 1e160, 0.01);
        assert!(ovf.status_flags.has_discontinuity() && !ovf.status_flags.is_meas_valid());
        assert_near(
            st_disp.display_voltage_step(disp, 0.25),
            disp,
            1e-9,
            "display holds on rejected finite pair",
        );
    }

    #[test]
    fn can_async_ble_telemetry_and_custom_profiles() {
        // CAN async holdoff suppresses updates for 0.5 * tau_slow = 1.0 s, then resumes.
        let mut esr = BatteryEsrEstimator::can_async();
        esr.r_ohm = 0.12;
        esr.est_valid = true;
        esr.filter_valid = true;
        esr.v_fast = 54.0;
        esr.v_slow = 54.0;
        esr.i_fast = 30.0;
        esr.i_slow = 30.0;
        esr.notify_discontinuity();
        for _ in 0..90 {
            esr.step(54.0, 30.0, 0.01);
        }
        assert_near(esr.r_ohm, 0.12, 1e-9, "holdoff preserves R");
        assert_eq!(esr.update_count(), 0);
        for _ in 0..10 {
            esr.step(54.0, 0.0, 0.01);
        }
        for _ in 0..5 {
            for _ in 0..150 {
                esr.step(54.0 - 30.0 * 0.12, 30.0, 0.01);
            }
            for _ in 0..150 {
                esr.step(54.0, 0.0, 0.01);
            }
        }
        assert!(esr.is_est_valid() && esr.update_count() > 0);
        assert_near(esr.learned_resistance_ohm(), 0.12, 0.02, "CAN resumed ESR");

        // BLE telemetry profile at ~5 Hz and ~10 Hz with jitter.
        let mut rng = Lcg(0xBEEF_1234);
        let r_true = 0.09;
        for (base_dt, jitter) in [(0.20, 0.05), (0.10, 0.03)] {
            let mut ble = BatteryEsrEstimator::ble_telemetry();
            let mut t = 0.0;
            while t < 72.0 {
                let dt = base_dt + jitter * (rng.next_u() * 2.0 - 1.0);
                t += dt;
                let ib = if t % 6.0 < 3.0 { 25.0 } else { 0.0 };
                let reading = ble.step(48.0 - ib * r_true, ib, dt);
                assert!(!reading.status_flags.has_discontinuity());
            }
            assert!(ble.is_est_valid());
            assert_near(ble.learned_resistance_ohm(), r_true, 0.01, "BLE ESR");
            let r_before = ble.learned_resistance_ohm();
            let gap = ble.step(45.0, 10.0, 2.5);
            assert!(gap.status_flags.has_discontinuity());
            assert_near(ble.learned_resistance_ohm(), r_before, 1e-9, "BLE gap");
        }

        // Custom profile validation.
        assert!(BatteryEsrFilterProfile::custom(0.0, 1.0, 0.5).is_err());
        assert!(BatteryEsrFilterProfile::custom(1.0, 1.0, 0.5).is_err());
        assert!(BatteryEsrFilterProfile::custom(2.0, 1.0, 0.5).is_err());
        assert!(BatteryEsrFilterProfile::custom(0.1, 1.0, -0.5).is_err());
        assert!(BatteryEsrFilterProfile::custom(f64::NAN, 1.0, 0.5).is_err());
        let custom = BatteryEsrFilterProfile::custom(0.1, 1.5, 0.75).unwrap();
        assert!(BatteryEsrEstimator::new(custom).is_ok());
    }

    #[test]
    fn snapshot_round_trip_and_typed_step() {
        let mut st = BatteryEsrEstimator::high_rate_local();
        for _ in 0..4 {
            for _ in 0..150 {
                st.step_typed(
                    Some(Voltage::from_millivolts(48_000 - 40 * 80)),
                    Some(BatteryCurrent::current_out(40_000)),
                    0.01,
                );
            }
            for _ in 0..150 {
                st.step_typed(
                    Some(Voltage::from_millivolts(48_000 + 30 * 80)),
                    Some(BatteryCurrent::current_in(30_000)),
                    0.01,
                );
            }
        }
        let rd = st.step_typed(
            Some(Voltage::from_millivolts(44_800)),
            Some(BatteryCurrent::current_out(40_000)),
            0.01,
        );
        assert!(rd.voltage_delta.unwrap().as_millivolts() < -2_800);
        assert!(rd.effective_resistance().unwrap().as_milliohms() >= 77);

        let snap = st.snapshot();
        assert!(snap.valid);
        assert!(snap.r_ohm_milliohms >= 77 && snap.r_ohm_milliohms <= 83);
        assert!(snap.r_sq_permille >= 990);

        let restored = BatteryEsrEstimator::restore_from_snapshot(
            BatteryEsrFilterProfile::BleTelemetry,
            &snap,
        )
        .unwrap();
        assert!(restored.is_est_valid());
        assert!(!restored.is_filter_valid());
        assert_eq!(restored.update_count(), snap.update_count);
        assert_eq!(restored.fit_age_ms(), snap.fit_age_ms);
        assert_near(
            restored.learned_resistance_ohm(),
            f64::from(snap.r_ohm_milliohms) * 1e-3,
            1e-9,
            "restored R",
        );

        let invalid_r = BatteryEsrSnapshot {
            r_ohm_milliohms: 0,
            valid: true,
            ..snap
        };
        assert_eq!(
            BatteryEsrEstimator::restore_from_snapshot(
                BatteryEsrFilterProfile::HighRateLocal,
                &invalid_r
            )
            .unwrap_err(),
            BatteryEsrError::InvalidSnapshotResistance
        );
        let invalid_r2 = BatteryEsrSnapshot {
            r_sq_permille: 1_001,
            valid: true,
            ..snap
        };
        assert_eq!(
            BatteryEsrEstimator::restore_from_snapshot(
                BatteryEsrFilterProfile::HighRateLocal,
                &invalid_r2
            )
            .unwrap_err(),
            BatteryEsrError::InvalidSnapshotRSquared
        );
        let empty = BatteryEsrEstimator::restore_from_snapshot(
            BatteryEsrFilterProfile::HighRateLocal,
            &BatteryEsrSnapshot::default(),
        )
        .unwrap();
        assert!(!empty.is_est_valid());
    }

    #[test]
    fn learned_resistance_bucketing_median_and_cell_conversion() {
        let baseline = Some(EffectiveResistance::from_milliohms(80));
        let mut tracker = LearnedResistanceTracker::new(baseline);

        // Reject untrusted, zero, and low-R^2 observations.
        assert!(!tracker.record(ResistanceObservation {
            resistance: EffectiveResistance::from_milliohms(90),
            r_sq_permille: 900,
            soc: Some(BatteryLevel::from_percent(50)),
            temperature: Some(Temperature::from_celsius(25)),
            verification: VerificationStatus::Unverified,
            observed_at: None,
        }));
        assert!(!tracker.record(ResistanceObservation {
            resistance: EffectiveResistance::from_milliohms(90),
            r_sq_permille: 300,
            soc: Some(BatteryLevel::from_percent(50)),
            temperature: Some(Temperature::from_celsius(25)),
            verification: VerificationStatus::HardwareVerified,
            observed_at: None,
        }));
        assert!(!tracker.record(ResistanceObservation {
            resistance: EffectiveResistance::from_milliohms(0),
            r_sq_permille: 900,
            soc: None,
            temperature: None,
            verification: VerificationStatus::HardwareVerified,
            observed_at: None,
        }));
        assert_eq!(tracker.total_observations(), 0);

        // Record mid-SoC normal-temp observations with a large outlier.
        for (idx, r) in [98_u32, 100, 102, 104, 900].into_iter().enumerate() {
            assert!(tracker.record(ResistanceObservation {
                resistance: EffectiveResistance::from_milliohms(r),
                r_sq_permille: 950,
                soc: Some(BatteryLevel::from_percent(50)),
                temperature: Some(Temperature::from_celsius(25)),
                verification: VerificationStatus::HardwareVerified,
                observed_at: Some(MonotonicTimestamp::from_milliseconds(1_000 + idx as u64)),
            }));
        }
        let bucket = tracker
            .bucket_stats(ResistanceSocBand::Mid, ResistanceTempBand::Normal)
            .unwrap();
        assert_eq!(bucket.median_milliohms, 102);
        assert_eq!(bucket.p25_milliohms, 100);
        assert_eq!(bucket.p75_milliohms, 104);
        assert_eq!(bucket.iqr_milliohms, 4);
        assert_eq!(bucket.delta_vs_baseline_milliohms, Some(22));
        assert_eq!(
            tracker.last_observed_at(),
            Some(MonotonicTimestamp::from_milliseconds(1_004))
        );

        // Cold low-SoC bucket is isolated.
        assert!(tracker.record(ResistanceObservation {
            resistance: EffectiveResistance::from_milliohms(180),
            r_sq_permille: 920,
            soc: Some(BatteryLevel::from_percent(20)),
            temperature: Some(Temperature::from_celsius(5)),
            verification: VerificationStatus::SourceAndHardwareVerified,
            observed_at: None,
        }));
        let cold = tracker
            .bucket_stats(ResistanceSocBand::Low, ResistanceTempBand::Cold)
            .unwrap();
        assert_eq!(cold.median_milliohms, 180);
        assert!(
            tracker
                .bucket_stats(ResistanceSocBand::High, ResistanceTempBand::Warm)
                .is_none()
        );

        // Ring buffer wraps cleanly while retaining total_observations.
        for _ in 0..40 {
            tracker.record(ResistanceObservation {
                resistance: EffectiveResistance::from_milliohms(110),
                r_sq_permille: 900,
                soc: Some(BatteryLevel::from_percent(80)),
                temperature: Some(Temperature::from_celsius(36)),
                verification: VerificationStatus::HardwareVerified,
                observed_at: None,
            });
        }
        let warm = tracker
            .bucket_stats(ResistanceSocBand::High, ResistanceTempBand::Warm)
            .unwrap();
        assert_eq!(warm.sample_count, RESISTANCE_BUCKET_CAPACITY);
        assert_eq!(warm.total_observations, 40);
        assert_eq!(warm.median_milliohms, 110);
    }

    #[test]
    fn learned_resistance_skips_override_and_converts_to_cell() {
        let mut tracker = LearnedResistanceTracker::new(None);

        // Manual override readings are skipped by record_from_reading.
        let mut ov = BatteryEsrEstimator::high_rate_local();
        ov.set_override(Some(0.25));
        let ov_rd = ov.step(48.0, 10.0, 0.01);
        assert!(!tracker.record_from_reading(
            &ov_rd,
            None,
            None,
            VerificationStatus::HardwareVerified,
            None,
        ));

        // Cell conversion R_cell = R_pack * P / S.
        assert_eq!(
            pack_to_cell_resistance_milliohms(100, SeriesCount::new(20), ParallelCount::new(4)),
            Some(20)
        );
        assert_eq!(
            pack_to_cell_resistance_milliohms(80, SeriesCount::new(12), ParallelCount::new(3)),
            Some(20)
        );
        assert_eq!(
            pack_to_cell_resistance_milliohms(105, SeriesCount::new(12), ParallelCount::new(1)),
            Some(9)
        );
        assert_eq!(
            pack_to_cell_resistance_milliohms(100, SeriesCount::new(0), ParallelCount::new(4)),
            None
        );
        assert_eq!(
            pack_to_cell_resistance_milliohms(100, SeriesCount::new(20), ParallelCount::new(0)),
            None
        );
        assert_eq!(
            pack_to_cell_resistance_milliohms(u32::MAX, SeriesCount::new(1), ParallelCount::new(2)),
            None
        );
    }

    #[test]
    fn conservative_resistance_policy_protects_safety_floor() {
        let policy = ConservativeResistancePolicy::default();
        let baseline = Some(EffectiveResistance::from_milliohms(80));
        let make_stats = |median, iqr, total| {
            Some(ResistanceStats {
                median_milliohms: median,
                p25_milliohms: median - iqr / 2,
                p75_milliohms: median + iqr / 2,
                iqr_milliohms: iqr,
                sample_count: usize::try_from(total).unwrap(),
                total_observations: total,
                delta_vs_baseline_milliohms: None,
            })
        };

        // Learned > baseline tightens safety resistance to learned.
        let higher = policy.select_for_safety(baseline, make_stats(120, 10, 5));
        assert_eq!(
            higher.resistance,
            Some(EffectiveResistance::from_milliohms(120))
        );
        assert_eq!(higher.provenance, ResistanceProvenance::Learned);

        // Learned < baseline keeps baseline floor for safety, but display uses learned.
        let lower_safety = policy.select_for_safety(baseline, make_stats(60, 6, 5));
        assert_eq!(lower_safety.resistance, baseline);
        assert_eq!(
            lower_safety.provenance,
            ResistanceProvenance::ConservativeBaselineFloor
        );
        let lower_display = policy.select_for_display(baseline, make_stats(60, 6, 5));
        assert_eq!(
            lower_display.resistance,
            Some(EffectiveResistance::from_milliohms(60))
        );
        assert_eq!(lower_display.provenance, ResistanceProvenance::Learned);

        // Explicit authorization allows relaxing safety resistance below baseline.
        let relaxed = policy
            .with_safety_relaxation_authorized(true)
            .select_for_safety(baseline, make_stats(60, 6, 5));
        assert_eq!(
            relaxed.resistance,
            Some(EffectiveResistance::from_milliohms(60))
        );
        assert_eq!(relaxed.provenance, ResistanceProvenance::Learned);

        // Insufficient observations or excessive spread fall back to baseline.
        let few = policy.select_for_safety(baseline, make_stats(120, 10, 2));
        assert_eq!(few.provenance, ResistanceProvenance::Baseline);
        let noisy = policy.select_for_safety(baseline, make_stats(120, 80, 10));
        assert_eq!(noisy.provenance, ResistanceProvenance::Baseline);

        // Missing both returns Unavailable.
        let none = policy.select_for_display(None, None);
        assert_eq!(none.resistance, None);
        assert_eq!(none.provenance, ResistanceProvenance::Unavailable);
    }
}
