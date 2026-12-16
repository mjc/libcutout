//! Portable Horizon Ride projections and scene preferences.

use std::collections::VecDeque;

use crate::{FootpadContactState, FootpadTelemetry, VehicleKind};

/// The Horizon Balance presentation is used by self-balancing wheel vehicles.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HorizonRideMode {
    /// Wheel balance instrument layout.
    Balance,
    /// Powered drive instrument layout.
    Drive,
}

/// Signed electrical power display state.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HorizonPowerFlowState {
    /// Positive electrical power while moving.
    Draw,
    /// Zero power while moving.
    Coasting,
    /// Negative electrical power while moving.
    Regen,
    /// External charging is active.
    Charging,
    /// No vehicle movement and no meaningful power flow.
    Idle,
    /// Power cannot be displayed safely.
    Unavailable,
}

/// Power flow display projection with a center-zero illustrative scale.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HorizonPowerFlowProjection {
    /// Signed electrical power in milliwatts; positive draws and negative regenerates.
    pub power_milliwatts: Option<i64>,
    /// Magnitude on the visual center-zero track (`0..=1000`).
    pub normalized_magnitude_permille: u16,
    /// Semantic state for the instrument.
    pub state: HorizonPowerFlowState,
}

/// Footpad ridge projection mode.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HorizonFootpadRidgeMode {
    /// Vehicle has no footpad surface.
    Hidden,
    /// Footpad-capable vehicle has stale or absent sensor data.
    Unavailable,
    /// Contact inputs are known but there are no analog readings.
    ContactOnly,
    /// At least one analog reading is available.
    Analog,
}

/// Compact decoded contact summary.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HorizonFootpadContactSummary {
    /// Both pads are active.
    BothActive,
    /// Only the left pad is active.
    LeftOnly,
    /// Only the right pad is active.
    RightOnly,
    /// Neither pad is active.
    NoContact,
    /// Contact is not known.
    Unavailable,
}

/// Contact and sample pressure visualization for two footpad ridges.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HorizonFootpadRidgeProjection {
    /// Rendering mode.
    pub mode: HorizonFootpadRidgeMode,
    /// Summary of decoded contact bits.
    pub contact_summary: HorizonFootpadContactSummary,
    /// Left contact bit.
    pub left_contact: bool,
    /// Right contact bit.
    pub right_contact: bool,
    /// Left pressure signal on the sample ADC scale (`0..=1000`).
    pub left_glow_permille: u16,
    /// Right pressure signal on the sample ADC scale (`0..=1000`).
    pub right_glow_permille: u16,
}

/// Rolling efficiency readiness.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RideEfficiencyStatus {
    /// Less than the minimum useful distance has been accumulated.
    Learning,
    /// A fresh rolling estimate is available.
    Ready,
    /// Required telemetry is unavailable or stale.
    Unavailable,
    /// The vehicle has returned more energy than it has drawn over the window.
    Recovering,
}

/// Efficiency and remaining range estimate.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RideEfficiencyProjection {
    /// Readiness state.
    pub status: RideEfficiencyStatus,
    /// Tenths of watt-hours per kilometre.
    pub wh_per_km_tenths: Option<u32>,
    /// Tenths of watt-hours per mile.
    pub wh_per_mile_tenths: Option<u32>,
    /// Estimated remaining range in metres.
    pub estimated_range_meters: Option<u32>,
}

/// Recent moving intervals grouped by the second in which each interval ends.
/// The window spans two minutes of monotonic time, including gaps and stops.
/// Both endpoints must be moving and no more than five seconds apart.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RideEfficiencyTracker {
    window: VecDeque<MovingSecond>,
    previous: Option<EfficiencySample>,
    last_known_capacity_wh: Option<u32>,
    paused: bool,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct MovingSecond {
    second: u64,
    // Store twice each trapezoidal integral, so short samples lose no precision.
    twice_energy_mw_ms: i128,
    twice_distance_um: u64,
}

impl MovingSecond {
    fn expired(self, now_ms: u64) -> bool {
        (now_ms / 1_000).saturating_sub(self.second) >= WINDOW_SECONDS
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct EfficiencySample {
    timestamp_ms: u64,
    power_mw: i64,
    speed_mm_s: u32,
    battery: Option<(u8, u64)>,
    pack_capacity_wh: Option<u32>,
}

/// Minimum distance required before showing a rolling efficiency value.
pub const RIDE_EFFICIENCY_MIN_DISTANCE_MM: u64 = 250_000;
/// Gaps longer than this are ignored so reconnect silence is not counted as riding.
pub const RIDE_EFFICIENCY_MAX_SAMPLE_GAP_MS: u64 = 5_000;
const WINDOW_SECONDS: u64 = 120;
const MILLIMETRES_PER_MILE: u128 = 1_609_344;

impl RideEfficiencyTracker {
    /// Creates an empty rolling tracker.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            window: VecDeque::new(),
            previous: None,
            last_known_capacity_wh: None,
            paused: false,
        }
    }

    /// Clears accumulated energy, distance, and the prior sample.
    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Withholds readings and prevents integration across a charging or missing-data interval.
    pub fn pause(&mut self) {
        self.paused = true;
    }

    /// Integrates a sample whose battery reading was taken at the same time.
    pub fn record_sample(
        &mut self,
        timestamp_ms: u64,
        power_mw: i64,
        speed_mm_s: u32,
        battery_percent: Option<u8>,
        pack_capacity_wh: Option<u32>,
    ) {
        self.record_sample_with_battery(
            timestamp_ms,
            power_mw,
            speed_mm_s,
            battery_percent.map(|percent| (percent, timestamp_ms)),
            pack_capacity_wh,
        );
    }

    /// Integrates motion with an optional (battery percent, observation time in ms) reading.
    pub fn record_sample_with_battery(
        &mut self,
        timestamp_ms: u64,
        power_mw: i64,
        speed_mm_s: u32,
        battery: Option<(u8, u64)>,
        pack_capacity_wh: Option<u32>,
    ) {
        if self.previous.is_some_and(|sample| {
            timestamp_ms < sample.timestamp_ms
                || (self.paused && timestamp_ms == sample.timestamp_ms)
        }) {
            return;
        }
        let pack_capacity_wh = pack_capacity_wh.filter(|wh| *wh > 0);
        // A temporary loss of pack evidence affects range alone. Keep the last
        // known rating solely to detect a different pack after the gap.
        if let Some(wh) = pack_capacity_wh {
            if self
                .last_known_capacity_wh
                .is_some_and(|previous| previous != wh)
            {
                self.reset();
            }
            self.last_known_capacity_wh = Some(wh);
        }
        let current = EfficiencySample {
            timestamp_ms,
            power_mw,
            speed_mm_s,
            battery: battery.filter(|&(percent, at)| percent <= 100 && at <= timestamp_ms),
            pack_capacity_wh,
        };
        while self
            .window
            .front()
            .is_some_and(|bucket| bucket.expired(timestamp_ms))
        {
            self.window.pop_front();
        }
        let was_paused = std::mem::take(&mut self.paused);
        let Some(previous) = self.previous.replace(current) else {
            return;
        };
        let elapsed = timestamp_ms.saturating_sub(previous.timestamp_ms);
        if was_paused
            || elapsed == 0
            || elapsed > RIDE_EFFICIENCY_MAX_SAMPLE_GAP_MS
            || !(1..=100_000).contains(&speed_mm_s)
            || !(1..=100_000).contains(&previous.speed_mm_s)
        {
            return;
        }
        let second = timestamp_ms / 1_000;
        let energy = (i128::from(previous.power_mw) + i128::from(power_mw)) * i128::from(elapsed);
        let distance = (u64::from(previous.speed_mm_s) + u64::from(speed_mm_s)) * elapsed;
        if let Some(bucket) = self
            .window
            .back_mut()
            .filter(|bucket| bucket.second == second)
        {
            bucket.twice_energy_mw_ms += energy;
            bucket.twice_distance_um += distance;
        } else {
            self.window.push_back(MovingSecond {
                second,
                twice_energy_mw_ms: energy,
                twice_distance_um: distance,
            });
        }
    }

    /// Returns the current efficiency projection, rejecting stale samples.
    #[must_use]
    pub fn projection(&self, now_ms: u64, is_stale: bool) -> RideEfficiencyProjection {
        let Some(sample) = self.previous else {
            return unavailable_efficiency();
        };
        if self.paused
            || is_stale
            || sample.speed_mm_s > 100_000
            || now_ms
                .checked_sub(sample.timestamp_ms)
                .is_none_or(|age| age > RIDE_EFFICIENCY_MAX_SAMPLE_GAP_MS)
        {
            return unavailable_efficiency();
        }
        let mut energy = 0_i128;
        let mut distance = 0_u64;
        for bucket in self.window.iter().filter(|bucket| !bucket.expired(now_ms)) {
            energy += bucket.twice_energy_mw_ms;
            distance += bucket.twice_distance_um;
        }
        let distance_mm = distance / 2_000;
        if distance_mm >= RIDE_EFFICIENCY_MIN_DISTANCE_MM && energy < 0 {
            return RideEfficiencyProjection {
                status: RideEfficiencyStatus::Recovering,
                ..unavailable_efficiency()
            };
        }
        if energy < 0 {
            return RideEfficiencyProjection {
                status: RideEfficiencyStatus::Learning,
                wh_per_km_tenths: None,
                wh_per_mile_tenths: None,
                estimated_range_meters: None,
            };
        }
        let battery_percent = sample.battery.and_then(|(percent, at)| {
            (now_ms.checked_sub(at)? <= RIDE_EFFICIENCY_MAX_SAMPLE_GAP_MS).then_some(percent)
        });
        estimate_ride_efficiency(
            u64::try_from(energy.max(0) / 7_200_000).unwrap_or(u64::MAX),
            distance_mm,
            battery_percent,
            sample.pack_capacity_wh,
            false,
        )
    }
}

fn unavailable_efficiency() -> RideEfficiencyProjection {
    RideEfficiencyProjection {
        status: RideEfficiencyStatus::Unavailable,
        wh_per_km_tenths: None,
        wh_per_mile_tenths: None,
        estimated_range_meters: None,
    }
}

/// Projects a completed energy/distance interval and optionally estimates remaining range.
#[must_use]
pub fn estimate_ride_efficiency(
    energy_milliwatt_hours: u64,
    distance_millimetres: u64,
    remaining_battery_percent: Option<u8>,
    pack_capacity_wh: Option<u32>,
    is_stale: bool,
) -> RideEfficiencyProjection {
    if is_stale {
        return unavailable_efficiency();
    }
    let status = if distance_millimetres < RIDE_EFFICIENCY_MIN_DISTANCE_MM {
        RideEfficiencyStatus::Learning
    } else {
        RideEfficiencyStatus::Ready
    };
    if distance_millimetres == 0 {
        return RideEfficiencyProjection {
            status,
            wh_per_km_tenths: None,
            wh_per_mile_tenths: None,
            estimated_range_meters: None,
        };
    }
    let distance = u128::from(distance_millimetres);
    let energy = u128::from(energy_milliwatt_hours);
    // Round each display unit from the original measurements, not from the other rounded unit.
    let km_tenths = u32::try_from((energy * 10_000 + distance / 2) / distance).unwrap_or(u32::MAX);
    let mile_denominator = distance * 1_000;
    let mile_numerator = energy * MILLIMETRES_PER_MILE * 10;
    let mile_tenths = u32::try_from((mile_numerator + mile_denominator / 2) / mile_denominator)
        .unwrap_or(u32::MAX);
    let remaining_wh = match (
        remaining_battery_percent.filter(|p| *p <= 100),
        pack_capacity_wh.filter(|v| *v > 0),
    ) {
        (Some(percent), Some(capacity)) => Some(u64::from(capacity) * u64::from(percent) / 100),
        _ => None,
    };
    // The estimate uses raw consumption so display rounding cannot affect distance.
    let range = remaining_wh
        .and_then(|wh| (u128::from(wh) * distance).checked_div(energy))
        .and_then(|metres| u32::try_from(metres).ok());
    RideEfficiencyProjection {
        status,
        wh_per_km_tenths: Some(km_tenths),
        wh_per_mile_tenths: Some(mile_tenths),
        estimated_range_meters: range,
    }
}

/// Persistable Horizon season selection.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum HorizonSeason {
    /// Spring landscape palette.
    Spring,
    /// Summer landscape palette; the default.
    #[default]
    Summer,
    /// Autumn landscape palette.
    Autumn,
    /// Winter landscape palette.
    Winter,
}

impl HorizonSeason {
    /// Stable storage key.
    #[must_use]
    pub const fn storage_key(self) -> &'static str {
        match self {
            Self::Spring => "spring",
            Self::Summer => "summer",
            Self::Autumn => "autumn",
            Self::Winter => "winter",
        }
    }
    /// Parses the stable storage key.
    #[must_use]
    pub fn from_storage_key(value: &str) -> Option<Self> {
        match value {
            "spring" => Some(Self::Spring),
            "summer" => Some(Self::Summer),
            "autumn" => Some(Self::Autumn),
            "winter" => Some(Self::Winter),
            _ => None,
        }
    }
}

/// Persistable Horizon time-of-day selection.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum HorizonSkyTime {
    /// Pre-sunrise sky.
    Dawn,
    /// Sunrise sky.
    Sunrise,
    /// Morning daylight.
    Morning,
    /// Midday daylight.
    Noon,
    /// Afternoon daylight.
    Afternoon,
    /// Sunset sky; the default.
    #[default]
    Sunset,
    /// Post-sunset twilight.
    Dusk,
    /// Night sky.
    Night,
}

impl HorizonSkyTime {
    /// Stable storage key.
    #[must_use]
    pub const fn storage_key(self) -> &'static str {
        match self {
            Self::Dawn => "dawn",
            Self::Sunrise => "sunrise",
            Self::Morning => "morning",
            Self::Noon => "noon",
            Self::Afternoon => "afternoon",
            Self::Sunset => "sunset",
            Self::Dusk => "dusk",
            Self::Night => "night",
        }
    }
    /// Parses the stable storage key.
    #[must_use]
    pub fn from_storage_key(value: &str) -> Option<Self> {
        match value {
            "dawn" => Some(Self::Dawn),
            "sunrise" => Some(Self::Sunrise),
            "morning" => Some(Self::Morning),
            "noon" => Some(Self::Noon),
            "afternoon" => Some(Self::Afternoon),
            "sunset" => Some(Self::Sunset),
            "dusk" => Some(Self::Dusk),
            "night" => Some(Self::Night),
            _ => None,
        }
    }
}

/// Saved Horizon landscape selections.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct HorizonScenePreferences {
    /// Selected landscape season.
    pub season: HorizonSeason,
    /// Selected sky time.
    pub sky_time: HorizonSkyTime,
}

/// Returns the Horizon layout for a vehicle class.
#[must_use]
pub const fn horizon_ride_mode(kind: VehicleKind) -> HorizonRideMode {
    match kind {
        VehicleKind::ElectricUnicycle | VehicleKind::Onewheel => HorizonRideMode::Balance,
        _ => HorizonRideMode::Drive,
    }
}

/// Projects signed power and operating conditions to the Horizon track.
#[must_use]
pub fn project_horizon_power_flow(
    power_milliwatts: Option<i64>,
    speed_mm_per_s: Option<u32>,
    is_charging: bool,
    is_stale: bool,
) -> HorizonPowerFlowProjection {
    let state = if is_stale {
        HorizonPowerFlowState::Unavailable
    } else if is_charging {
        HorizonPowerFlowState::Charging
    } else if let Some(power) = power_milliwatts {
        if power < 0 {
            HorizonPowerFlowState::Regen
        } else if power > 0 && speed_mm_per_s == Some(0) {
            HorizonPowerFlowState::Idle
        } else if power > 0 {
            HorizonPowerFlowState::Draw
        } else if speed_mm_per_s.is_some_and(|speed| speed > 0) {
            HorizonPowerFlowState::Coasting
        } else if speed_mm_per_s == Some(0) {
            HorizonPowerFlowState::Idle
        } else {
            HorizonPowerFlowState::Unavailable
        }
    } else {
        HorizonPowerFlowState::Unavailable
    };
    let magnitude = if is_stale || is_charging {
        0
    } else {
        power_milliwatts.unwrap_or(0).unsigned_abs()
    };
    // Match the mockup's square-root curve, with 5 kW as an illustrative visual reference.
    // sqrt(magnitude / 5_000_000) * 1000 == sqrt(magnitude / 5).
    let clamped_mw = u32::try_from(magnitude.min(5_000_000)).unwrap_or(5_000_000);
    let normalized = u16::try_from((u64::from(clamped_mw) / 5).isqrt()).unwrap_or(1000);
    HorizonPowerFlowProjection {
        power_milliwatts: if is_stale || is_charging {
            None
        } else {
            power_milliwatts
        },
        normalized_magnitude_permille: normalized,
        state,
    }
}

/// Projects footpad contact and sample-range ADC pressure for wheel vehicles.
#[must_use]
pub fn project_horizon_footpad_ridge(
    kind: VehicleKind,
    footpad: Option<FootpadTelemetry>,
    is_stale: bool,
) -> HorizonFootpadRidgeProjection {
    let empty = |mode| HorizonFootpadRidgeProjection {
        mode,
        contact_summary: HorizonFootpadContactSummary::Unavailable,
        left_contact: false,
        right_contact: false,
        left_glow_permille: 0,
        right_glow_permille: 0,
    };
    if kind != VehicleKind::Onewheel && footpad.is_none() {
        return empty(HorizonFootpadRidgeMode::Hidden);
    }
    let Some(pad) = footpad.filter(|_| !is_stale) else {
        return empty(HorizonFootpadRidgeMode::Unavailable);
    };
    let analog = pad.adc1_milliunits.is_some() || pad.adc2_milliunits.is_some();
    let (left, right, summary) = match pad.contact_state {
        Some(FootpadContactState::Both) => (true, true, HorizonFootpadContactSummary::BothActive),
        Some(FootpadContactState::Left) => (true, false, HorizonFootpadContactSummary::LeftOnly),
        Some(FootpadContactState::Right) => (false, true, HorizonFootpadContactSummary::RightOnly),
        Some(FootpadContactState::None) => (false, false, HorizonFootpadContactSummary::NoContact),
        None if analog => (false, false, HorizonFootpadContactSummary::Unavailable),
        None => return empty(HorizonFootpadRidgeMode::Unavailable),
    };
    let glow = |value: Option<i32>| {
        value.map_or(0, |v| {
            u16::try_from(v.clamp(0, 3300).cast_unsigned() * 1000 / 3300).unwrap_or(1000)
        })
    };
    HorizonFootpadRidgeProjection {
        mode: if analog {
            HorizonFootpadRidgeMode::Analog
        } else {
            HorizonFootpadRidgeMode::ContactOnly
        },
        contact_summary: summary,
        left_contact: left,
        right_contact: right,
        left_glow_permille: glow(pad.adc1_milliunits),
        right_glow_permille: glow(pad.adc2_milliunits),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn footpad_ridges_require_a_board_or_sensor_evidence() {
        assert_eq!(
            project_horizon_footpad_ridge(VehicleKind::ElectricUnicycle, None, false).mode,
            HorizonFootpadRidgeMode::Hidden
        );
        assert_eq!(
            project_horizon_footpad_ridge(VehicleKind::Onewheel, None, false).mode,
            HorizonFootpadRidgeMode::Unavailable
        );
        let pad = FootpadTelemetry {
            state: 0,
            contact_state: None,
            adc1_milliunits: None,
            adc2_milliunits: Some(1650),
        };
        let ridge = project_horizon_footpad_ridge(VehicleKind::Unknown, Some(pad), false);
        assert_eq!(ridge.mode, HorizonFootpadRidgeMode::Analog);
        assert_eq!(
            ridge.contact_summary,
            HorizonFootpadContactSummary::Unavailable
        );
        assert!(!ridge.left_contact && !ridge.right_contact);
        assert_eq!(
            (ridge.left_glow_permille, ridge.right_glow_permille),
            (0, 500)
        );
        let stale = project_horizon_footpad_ridge(VehicleKind::Onewheel, Some(pad), true);
        assert_eq!(stale.mode, HorizonFootpadRidgeMode::Unavailable);
        assert_eq!(stale.right_glow_permille, 0);
    }

    #[test]
    fn horizon_modes_cover_all_vehicle_kinds() {
        assert_eq!(
            horizon_ride_mode(VehicleKind::ElectricUnicycle),
            HorizonRideMode::Balance
        );
        assert_eq!(
            horizon_ride_mode(VehicleKind::Onewheel),
            HorizonRideMode::Balance
        );
        for kind in [
            VehicleKind::Eskate,
            VehicleKind::Scooter,
            VehicleKind::Ebike,
            VehicleKind::Emoto,
            VehicleKind::Unknown,
        ] {
            assert_eq!(horizon_ride_mode(kind), HorizonRideMode::Drive);
        }
    }

    #[test]
    fn efficiency_learning_ready_range_and_safety() {
        let early = estimate_ride_efficiency(5_000, 100_000, Some(50), Some(1_000), false);
        assert_eq!(early.status, RideEfficiencyStatus::Learning);
        assert_eq!(early.wh_per_km_tenths, Some(500));
        assert_eq!(early.estimated_range_meters, Some(10_000));
        let ready = estimate_ride_efficiency(50_000, 1_000_000, Some(50), Some(1_000), false);
        assert_eq!(ready.wh_per_km_tenths, Some(500));
        assert_eq!(ready.estimated_range_meters, Some(10_000));
        assert_eq!(
            estimate_ride_efficiency(50_000, 1_000_000, None, None, true).status,
            RideEfficiencyStatus::Unavailable
        );
        let zero_distance = estimate_ride_efficiency(50_000, 0, Some(50), Some(1_000), false);
        assert_eq!(zero_distance.status, RideEfficiencyStatus::Learning);
        assert_eq!(zero_distance.wh_per_km_tenths, None);
        assert_eq!(zero_distance.estimated_range_meters, None);
    }

    #[test]
    fn rolling_efficiency_expires_old_load_and_ignores_stopped_power() {
        let mut tracker = RideEfficiencyTracker::new();
        for t in 0..=30 {
            tracker.record_sample(t * 1_000, 720_000, 10_000, Some(50), Some(900));
        }
        let before = tracker.projection(30_000, false);
        for t in 31..=40 {
            tracker.record_sample(t * 1_000, 1_000_000, 0, Some(50), Some(900));
        }
        assert_eq!(tracker.projection(40_000, false), before);
        for t in 41..=161 {
            tracker.record_sample(t * 1_000, 360_000, 10_000, Some(50), Some(900));
        }
        let recent = tracker.projection(161_000, false);
        assert_eq!(recent.wh_per_km_tenths, Some(100));
        assert_eq!(recent.estimated_range_meters, Some(45_000));
        tracker.record_sample(300_000, 360_000, 10_000, Some(50), Some(900));
        assert_eq!(
            tracker.projection(300_000, false).status,
            RideEfficiencyStatus::Learning
        );
    }

    #[test]
    fn rolling_efficiency_measures_zero_without_predicting_distance() {
        let mut tracker = RideEfficiencyTracker::new();
        for t in [0, 700, 3_500, 5_000] {
            tracker.record_sample(t, 0, 50_000, Some(50), Some(900));
        }
        let coast = tracker.projection(5_000, false);
        assert_eq!(coast.status, RideEfficiencyStatus::Ready);
        assert_eq!(coast.wh_per_mile_tenths, Some(0));
        assert_eq!(coast.wh_per_km_tenths, Some(0));
        assert_eq!(coast.estimated_range_meters, None);
    }

    #[test]
    fn rolling_efficiency_credits_regeneration_and_withholds_range_during_net_recovery() {
        let mut tracker = RideEfficiencyTracker::new();
        for time in [0, 1_250, 4_400, 5_000] {
            tracker.record_sample(time, 3_600_000, 50_000, Some(50), Some(900));
        }
        // 5 Wh over 250 m, then 250 m with equal draw and regeneration.
        tracker.record_sample(10_000, -3_600_000, 50_000, Some(50), Some(900));
        let mixed = tracker.projection(10_000, false);
        assert_eq!(mixed.wh_per_km_tenths, Some(100));
        assert_eq!(mixed.estimated_range_meters, Some(45_000));
        tracker.record_sample(15_000, -3_600_000, 50_000, Some(50), Some(900));
        let balanced = tracker.projection(15_000, false);
        assert_eq!(balanced.wh_per_km_tenths, Some(0));
        assert_eq!(balanced.estimated_range_meters, None);
        tracker.record_sample(16_000, -3_600_000, 50_000, Some(50), Some(900));
        let recovery = tracker.projection(16_000, false);
        assert_eq!(recovery.status, RideEfficiencyStatus::Recovering);
        assert_eq!(recovery.wh_per_km_tenths, None);
        assert_eq!(recovery.estimated_range_meters, None);
    }

    #[test]
    fn rolling_efficiency_bounds_history_and_rejects_bad_timing() {
        let mut tracker = RideEfficiencyTracker::new();
        for time in (0..=240_000).step_by(25) {
            tracker.record_sample(time, 720_000, 10_000, Some(50), Some(900));
        }
        assert_eq!(tracker.window.len(), 120);
        let ready = tracker.projection(240_000, false);
        assert_eq!(ready.wh_per_km_tenths, Some(200));
        assert_eq!(
            tracker.projection(239_999, false).status,
            RideEfficiencyStatus::Unavailable
        );
        assert_eq!(
            tracker.projection(245_001, false).status,
            RideEfficiencyStatus::Unavailable
        );
        tracker.record_sample(246_000, 3_600_000, 50_000, Some(50), Some(900));
        assert_eq!(tracker.projection(246_000, false), ready);
        tracker.record_sample(247_000, 3_600_000, 100_001, Some(50), Some(900));
        assert_eq!(
            tracker.projection(247_000, false).status,
            RideEfficiencyStatus::Unavailable
        );
        tracker.record_sample(248_000, 720_000, 10_000, Some(50), Some(900));
        assert_eq!(tracker.projection(248_000, false), ready);
    }

    #[test]
    fn efficiency_units_are_rounded_from_the_same_unrounded_measurements() {
        let projection = estimate_ride_efficiency(20_000, 1_609_344, None, None, false);

        assert_eq!(projection.wh_per_mile_tenths, Some(200));
        assert_eq!(projection.wh_per_km_tenths, Some(124));
    }

    #[test]
    fn efficiency_survives_uncertain_capacity_but_resets_for_a_different_pack() {
        let mut tracker = RideEfficiencyTracker::new();
        for i in 0..=30 {
            tracker.record_sample(i * 1_000, 720_000, 10_000, Some(50), None);
        }
        let measured = tracker.projection(30_000, false);
        assert_eq!(measured.wh_per_km_tenths, Some(200));
        assert_eq!(measured.wh_per_mile_tenths, Some(322));
        assert_eq!(measured.estimated_range_meters, None);
        for time in [31_000, 33_000] {
            tracker.record_sample(time, 720_000, 10_000, Some(50), Some(900));
            assert_eq!(
                tracker.projection(time, false).estimated_range_meters,
                Some(22_500)
            );
            tracker.record_sample(time + 1_000, 720_000, 10_000, Some(50), None);
            // A delayed packet from before the conflict cannot restore range.
            tracker.record_sample(time, 720_000, 10_000, Some(50), Some(900));
            assert_eq!(tracker.projection(time + 1_000, false), measured);
        }
        tracker.record_sample(35_000, 720_000, 10_000, Some(50), Some(1_110));
        assert_eq!(
            tracker.projection(35_000, false).status,
            RideEfficiencyStatus::Learning
        );
    }

    #[test]
    fn range_requires_an_identified_pack_and_distinguishes_zero_from_unknown() {
        let mut tracker = RideEfficiencyTracker::new();
        for i in 0..=30 {
            tracker.record_sample(i * 1_000, 720_000, 10_000, Some(50), Some(900));
        }
        let ready = tracker.projection(30_000, false);
        assert_eq!(ready.estimated_range_meters, Some(22_500));
        tracker.record_sample(31_000, 720_000, 10_000, Some(0), Some(900));
        assert_eq!(
            tracker.projection(31_000, false).estimated_range_meters,
            Some(0)
        );
        tracker.record_sample(32_000, 720_000, 10_000, Some(50), Some(1_110));
        assert_eq!(
            tracker.projection(32_000, false).status,
            RideEfficiencyStatus::Learning
        );
        for i in 33..=63 {
            tracker.record_sample(i * 1_000, 720_000, 10_000, Some(50), None);
        }
        let unknown = tracker.projection(63_000, false);
        assert_eq!(unknown.wh_per_km_tenths, Some(200));
        assert_eq!(unknown.estimated_range_meters, None);
    }

    #[test]
    fn scene_defaults_match_horizon_walkthrough() {
        assert_eq!(
            HorizonScenePreferences::default(),
            HorizonScenePreferences {
                season: HorizonSeason::Summer,
                sky_time: HorizonSkyTime::Sunset
            }
        );
        assert_eq!(
            HorizonSeason::from_storage_key("winter"),
            Some(HorizonSeason::Winter)
        );
        assert_eq!(
            HorizonSkyTime::from_storage_key("dusk"),
            Some(HorizonSkyTime::Dusk)
        );
    }
}
