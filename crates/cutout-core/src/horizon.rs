//! Portable Horizon Ride projections and scene preferences.

use std::collections::VecDeque;

use crate::{
    BatteryCurrent, ChargeMode, FootpadAdcReading, FootpadContactState, FootpadTelemetry,
    HeadroomTrend, MonotonicTimestamp, Power, PowerFlowDirection, PowerMeasurementDomain,
    RIDE_SESSION_STALE_AFTER, RideOperatingState, RideWarning, RiderPowerValue, Speed, ValueSource,
    VehicleKind,
};

/// Per-field observation timestamps retained while projecting mobile telemetry into Ride.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct CockpitTelemetryObservationTimes {
    /// Power observation timestamp in monotonic milliseconds.
    pub power_ms: Option<u64>,
    /// Controller temperature observation timestamp in monotonic milliseconds.
    pub controller_temperature_ms: Option<u64>,
    /// Motor temperature observation timestamp in monotonic milliseconds.
    pub motor_temperature_ms: Option<u64>,
    /// Battery temperature observation timestamp in monotonic milliseconds.
    pub battery_temperature_ms: Option<u64>,
    /// Reported battery level observation timestamp in monotonic milliseconds.
    pub battery_level_reported_ms: Option<u64>,
    /// Estimated battery level observation timestamp in monotonic milliseconds.
    pub battery_level_estimated_ms: Option<u64>,
}

/// Applies the source timestamps for values retained in a cockpit telemetry snapshot.
///
/// Each observed field advances the snapshot timestamp through the ordinary telemetry
/// delta path, including when the snapshot has no overall timestamp.
pub fn apply_cockpit_observation_times(
    snapshot: &mut crate::TelemetrySnapshot,
    times: CockpitTelemetryObservationTimes,
) {
    let power = snapshot.power;
    let controller_temperature = snapshot.controller_temperature;
    let motor_temperature = snapshot.motor_temperature;
    let battery_temperature = snapshot.battery_temperature;
    let battery_level_reported = snapshot.battery_level_reported;
    let battery_level_estimated = snapshot.battery_level_estimated;
    apply_observed_value(snapshot, times.power_ms, |delta| {
        delta.power = power;
    });
    apply_observed_value(snapshot, times.controller_temperature_ms, |delta| {
        delta.controller_temperature = controller_temperature;
    });
    apply_observed_value(snapshot, times.motor_temperature_ms, |delta| {
        delta.motor_temperature = motor_temperature;
    });
    apply_observed_value(snapshot, times.battery_temperature_ms, |delta| {
        delta.battery_temperature = battery_temperature;
    });
    apply_observed_value(snapshot, times.battery_level_reported_ms, |delta| {
        delta.battery_level_reported = battery_level_reported;
    });
    if let Some(at_ms) = times.battery_level_estimated_ms {
        let mut delta = crate::TelemetryDelta::empty(MonotonicTimestamp::from_milliseconds(at_ms));
        delta.battery_level_estimated = battery_level_estimated.map_or(
            crate::TelemetryFieldUpdate::Unchanged,
            crate::TelemetryFieldUpdate::Set,
        );
        snapshot.apply_delta(delta);
    }
}

fn apply_observed_value(
    snapshot: &mut crate::TelemetrySnapshot,
    at_ms: Option<u64>,
    apply: impl FnOnce(&mut crate::TelemetryDelta),
) {
    if let Some(at_ms) = at_ms {
        let mut delta = crate::TelemetryDelta::empty(MonotonicTimestamp::from_milliseconds(at_ms));
        apply(&mut delta);
        snapshot.apply_delta(delta);
    }
}

/// Resolved Horizon instrument mode for the vehicle classification.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HorizonRideMode {
    /// Classification has not resolved to a balancing or powered-drive vehicle.
    Unavailable,
    /// Wheel balance instrument layout.
    Balance,
    /// Powered drive instrument layout.
    Drive,
}

/// Signed electrical power display state.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HorizonPowerFlowState {
    /// Fresh battery discharge while moving.
    Draw,
    /// Fresh measured zero power while moving.
    Coasting,
    /// Fresh battery charge while riding.
    Regen,
    /// The resolved vehicle state is charging. This state never renders a regen track.
    Charging,
    /// Fresh battery discharge while stopped.
    Idle,
    /// Fresh measured zero power while stopped.
    StoppedZero,
    /// Power is fresh but its direction or operating context is unknown.
    UnknownDirection,
    /// Power cannot be displayed safely.
    Unavailable,
}

/// Original source of the selected power value.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HorizonPowerSource {
    /// Calculated from pack voltage and battery current.
    CalculatedPackCurrent,
    /// Reported directly by the active protocol.
    Reported,
    /// Calculated by the domain from other measured values.
    Calculated,
    /// Estimated by the domain from incomplete evidence.
    Estimated,
}

/// Freshness of one independent power-flow input.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HorizonPowerFlowFreshness {
    /// The value and its observation time are within the freshness window.
    Fresh,
    /// The observation time is in the future or outside the freshness window.
    Stale,
    /// The value or its observation time is unavailable.
    Unavailable,
}

/// Unit selected for the signed numeric power display.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HorizonPowerDisplayUnit {
    /// Values below one kilowatt are displayed in watts.
    Watts,
    /// Values of at least one kilowatt are displayed in kilowatts.
    Kilowatts,
}

/// Inputs for one signed battery-power projection.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HorizonPowerFlowInput {
    /// Power metric selected by the shared rider dashboard projection.
    pub power: RiderPowerValue,
    /// Explicit physical domain required for reported/calculated/estimated power.
    pub power_domain: PowerMeasurementDomain,
    /// Observation time for directly reported or domain-calculated power.
    ///
    /// Pack-current power uses the older of the independent voltage and current times instead.
    pub power_observed_at_ms: Option<u64>,
    /// Fresh directly-reported power fallback when the calculated pack-current candidate is stale.
    pub reported_power_fallback: Option<Power>,
    /// Observation time for `reported_power_fallback`.
    pub reported_power_fallback_observed_at_ms: Option<u64>,
    /// Physical battery current, including its known direction or measured zero.
    pub battery_current: Option<BatteryCurrent>,
    /// Observation time for battery current, not callback receipt time.
    pub battery_current_observed_at_ms: Option<u64>,
    /// Observation time for pack voltage, not callback receipt time.
    pub voltage_observed_at_ms: Option<u64>,
    /// Resolved vehicle operating state from currently admitted evidence.
    pub operating_state: RideOperatingState,
    /// Fresh speed in millimetres per second, when available.
    pub speed_mm_per_s: Option<u32>,
    /// Observation time for speed, not callback receipt time.
    pub speed_observed_at_ms: Option<u64>,
    /// Current monotonic time in milliseconds.
    pub now_ms: u64,
}

/// Power flow display projection with independent source, freshness, and scale data.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HorizonPowerFlowProjection {
    /// Signed electrical power selected from the rider dashboard projection, in milliwatts.
    pub power_milliwatts: Option<i64>,
    /// Original source of the selected power metric.
    pub power_source: Option<HorizonPowerSource>,
    /// Physical domain declared for the selected power metric.
    pub power_domain: PowerMeasurementDomain,
    /// Effective power observation time. Calculated pack power uses the older dependency time.
    pub power_observed_at_ms: Option<u64>,
    /// Independent battery-current observation time.
    pub battery_current_observed_at_ms: Option<u64>,
    /// Physical battery-current polarity used for flow classification.
    pub battery_current: Option<BatteryCurrent>,
    /// Independent voltage observation time.
    pub voltage_observed_at_ms: Option<u64>,
    /// Independent speed observation time.
    pub speed_observed_at_ms: Option<u64>,
    /// Freshness of the selected signed power value.
    pub power_freshness: HorizonPowerFlowFreshness,
    /// Freshness of the physical current direction input.
    pub current_freshness: HorizonPowerFlowFreshness,
    /// Unit chosen for the numeric value.
    pub display_unit: Option<HorizonPowerDisplayUnit>,
    /// Magnitude on the visual center-zero track (`0..=1000`).
    pub normalized_magnitude_permille: u16,
    /// Fixed full-scale basis for the track in milliwatts.
    pub scale_basis_milliwatts: u32,
    /// Semantic state for the instrument.
    pub state: HorizonPowerFlowState,
}

/// Full-scale reference used by Horizon's square-root center-zero track.
pub const HORIZON_POWER_FLOW_SCALE_BASIS_MILLIWATTS: u32 = 5_000_000;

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
    /// Fresh, calibrated ADC1, including a measured zero.
    pub left_channel_available: bool,
    /// Fresh, calibrated ADC2, including a measured zero.
    pub right_channel_available: bool,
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
    sampling: EfficiencySampling,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum EfficiencySampling {
    #[default]
    Tracking,
    /// A brief interruption can retain completed consumption until the last sample expires.
    Interrupted,
    /// While charging, keep only the completed rolling consumption until its window expires.
    Charging,
    /// Missing or expired motion evidence withholds all readings.
    Stale,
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
            sampling: EfficiencySampling::Tracking,
        }
    }

    /// Clears accumulated energy, distance, and the prior sample.
    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Withholds readings and prevents integration across a charging or missing-data interval.
    pub fn pause(&mut self) {
        self.sampling = EfficiencySampling::Stale;
    }

    /// Use the same measured pack power for the flow rail and rolling consumption.
    /// A change in the rendering clock alone must never extend the measured interval.
    #[must_use]
    pub fn observe_horizon(
        &mut self,
        input: HorizonPowerFlowInput,
        charge_mode: Option<ChargeMode>,
        battery: Option<(u8, u64)>,
        capacity_wh: Option<u32>,
    ) -> HorizonPowerFlowProjection {
        let flow = project_horizon_power_flow(input);
        if !ride_observation_is_fresh(input.speed_observed_at_ms, input.now_ms)
            || input.speed_mm_per_s.is_none()
        {
            self.pause();
        } else if charge_mode == Some(ChargeMode::Charging)
            || input.operating_state == RideOperatingState::Charging
        {
            // Keep a paused tracker withheld until a fresh valid observation arrives.
            if self.sampling != EfficiencySampling::Stale {
                self.sampling = EfficiencySampling::Charging;
            }
        } else if let Some(sample) = efficiency_observation(input, flow, battery, capacity_wh) {
            self.record(sample);
        } else if self.sampling == EfficiencySampling::Stale
            || flow.power_freshness == HorizonPowerFlowFreshness::Stale
            || flow.current_freshness == HorizonPowerFlowFreshness::Stale
            || flow
                .power_observed_at_ms
                .is_some_and(|at| !ride_observation_is_fresh(Some(at), input.now_ms))
            || flow
                .battery_current_observed_at_ms
                .is_some_and(|at| !ride_observation_is_fresh(Some(at), input.now_ms))
        {
            self.pause();
        } else {
            self.sampling = EfficiencySampling::Interrupted;
        }
        flow
    }

    /// Test fixture with synchronized, qualified samples.
    #[cfg(test)]
    fn record_sample(
        &mut self,
        timestamp_ms: u64,
        power_mw: i64,
        speed_mm_s: u32,
        battery_percent: Option<u8>,
        pack_capacity_wh: Option<u32>,
    ) {
        self.record(EfficiencySample {
            timestamp_ms,
            power_mw,
            speed_mm_s,
            battery: battery_percent.map(|percent| (percent, timestamp_ms)),
            pack_capacity_wh,
        });
    }

    fn record(&mut self, current: EfficiencySample) {
        let EfficiencySample {
            timestamp_ms,
            power_mw,
            speed_mm_s,
            pack_capacity_wh,
            ..
        } = current;
        // Never replace an endpoint when only a faster field has advanced.
        if self
            .previous
            .is_some_and(|sample| timestamp_ms <= sample.timestamp_ms)
        {
            return;
        }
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
        while self
            .window
            .front()
            .is_some_and(|bucket| bucket.expired(timestamp_ms))
        {
            self.window.pop_front();
        }
        let was_paused = std::mem::take(&mut self.sampling) != EfficiencySampling::Tracking;
        let Some(previous) = self.previous.replace(current) else {
            return;
        };
        let elapsed = timestamp_ms.saturating_sub(previous.timestamp_ms);
        if was_paused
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
        if self.sampling != EfficiencySampling::Tracking
            || is_stale
            || sample.speed_mm_s > 100_000
            || !ride_observation_is_fresh(Some(sample.timestamp_ms), now_ms)
        {
            return unavailable_efficiency();
        }
        self.window_projection(now_ms, Some(sample))
    }

    /// Ride keeps a completed rolling measurement when fresh telemetry reports charging
    /// or unknown power. Never carry range or a partial learning window across that gap.
    #[must_use]
    pub fn ride_projection(&self, now_ms: u64, is_stale: bool) -> RideEfficiencyProjection {
        match self.sampling {
            EfficiencySampling::Tracking => return self.projection(now_ms, is_stale),
            EfficiencySampling::Stale => return unavailable_efficiency(),
            EfficiencySampling::Charging | EfficiencySampling::Interrupted => {}
        }
        let Some(last) = self.previous else {
            return unavailable_efficiency();
        };
        if is_stale
            || now_ms < last.timestamp_ms
            || (self.sampling == EfficiencySampling::Interrupted
                && !ride_observation_is_fresh(Some(last.timestamp_ms), now_ms))
        {
            return unavailable_efficiency();
        }
        let recent = self.window_projection(now_ms, None);
        match recent.status {
            RideEfficiencyStatus::Ready | RideEfficiencyStatus::Recovering => recent,
            RideEfficiencyStatus::Learning | RideEfficiencyStatus::Unavailable => {
                unavailable_efficiency()
            }
        }
    }

    fn window_projection(
        &self,
        now_ms: u64,
        sample: Option<EfficiencySample>,
    ) -> RideEfficiencyProjection {
        let mut energy = 0_i128;
        let mut distance = 0_u64;
        for bucket in self.window.iter().filter(|bucket| !bucket.expired(now_ms)) {
            energy += bucket.twice_energy_mw_ms;
            distance += bucket.twice_distance_um;
        }
        let distance_mm = distance / 2_000;
        if distance_mm < RIDE_EFFICIENCY_MIN_DISTANCE_MM
            && sample.is_some_and(|s| s.speed_mm_s == 0)
        {
            return unavailable_efficiency();
        }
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
        let battery_percent = sample.and_then(|s| s.battery).and_then(|(percent, at)| {
            ride_observation_is_fresh(Some(at), now_ms).then_some(percent)
        });
        estimate_ride_efficiency(
            u64::try_from(energy.max(0) / 7_200_000).unwrap_or(u64::MAX),
            distance_mm,
            battery_percent,
            sample.and_then(|s| s.pack_capacity_wh),
            false,
        )
    }
}

fn efficiency_observation(
    input: HorizonPowerFlowInput,
    flow: HorizonPowerFlowProjection,
    battery: Option<(u8, u64)>,
    capacity_wh: Option<u32>,
) -> Option<EfficiencySample> {
    if flow.power_domain != PowerMeasurementDomain::BatteryPack {
        return None;
    }
    match flow.power_source? {
        HorizonPowerSource::Estimated => return None,
        HorizonPowerSource::Reported
        | HorizonPowerSource::Calculated
        | HorizonPowerSource::CalculatedPackCurrent => {}
    }
    match flow.state {
        HorizonPowerFlowState::UnknownDirection
        | HorizonPowerFlowState::Unavailable
        | HorizonPowerFlowState::Charging => return None,
        HorizonPowerFlowState::Draw
        | HorizonPowerFlowState::Coasting
        | HorizonPowerFlowState::Regen
        | HorizonPowerFlowState::StoppedZero
        | HorizonPowerFlowState::Idle => {}
    }
    // Do not let fresh speed, voltage or direction renew another field's clock.
    let at = input
        .speed_observed_at_ms?
        .min(flow.power_observed_at_ms?)
        .min(flow.battery_current_observed_at_ms?);
    if !ride_observation_is_fresh(Some(at), input.now_ms) {
        return None;
    }
    Some(EfficiencySample {
        timestamp_ms: at,
        power_mw: flow.power_milliwatts?,
        speed_mm_s: input.speed_mm_per_s?,
        // A battery update has its own clock and can follow the paired motion sample.
        battery: battery.filter(|&(percent, observed)| percent <= 100 && observed <= input.now_ms),
        pack_capacity_wh: capacity_wh.filter(|wh| *wh > 0),
    })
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

/// Whether a retained Refloat switch stop belongs in the live Ride warning banner.
///
/// Ready boards can keep the last dismount reason until the next engagement.
/// Leave the diagnostic stop reason intact. Motion overrides a parked state.
#[must_use]
pub fn horizon_ride_shows_footpad_stop(
    operating_state: RideOperatingState,
    speed: Option<Speed>,
) -> bool {
    match operating_state {
        RideOperatingState::Parked | RideOperatingState::Charging => {
            speed.is_some_and(Speed::is_moving)
        }
        RideOperatingState::Riding | RideOperatingState::Standing | RideOperatingState::Unknown => {
            true
        }
    }
}

/// Returns the Horizon layout for a vehicle class.
#[must_use]
pub const fn horizon_ride_mode(kind: VehicleKind) -> HorizonRideMode {
    match kind {
        VehicleKind::Unknown => HorizonRideMode::Unavailable,
        VehicleKind::ElectricUnicycle | VehicleKind::Onewheel => HorizonRideMode::Balance,
        VehicleKind::Eskate | VehicleKind::Scooter | VehicleKind::Ebike | VehicleKind::Emoto => {
            HorizonRideMode::Drive
        }
    }
}

/// Resolves the effective Horizon vehicle kind, treating identified Refloat `Unknown`
/// VESC sessions as Onewheel balance boards without promoting from footpad presence alone.
///
/// `has_footpad` is retained for signature compatibility and ignored.
#[must_use]
pub const fn resolve_horizon_vehicle_kind(
    kind: VehicleKind,
    is_refloat_package: bool,
    has_footpad: bool,
) -> VehicleKind {
    let _ = has_footpad;
    match kind {
        VehicleKind::Unknown if is_refloat_package => VehicleKind::Onewheel,
        other => other,
    }
}

/// Generation-bound inputs for resolving Horizon's layout mode and field availability.
#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct HorizonRideLayoutInput {
    /// Connection generation identifier bound to this projection.
    pub connection_generation: u64,
    /// Raw classified vehicle kind for the connection.
    pub vehicle_kind: VehicleKind,
    /// True when the active package is identified as Refloat.
    pub is_refloat_package: bool,
    /// True when fresh speed telemetry is available.
    pub speed_available: bool,
    /// True when fresh battery telemetry is available.
    pub battery_available: bool,
    /// True when fresh headroom telemetry is available.
    pub headroom_available: bool,
    /// True when fresh power telemetry is available.
    pub power_available: bool,
    /// True when fresh footpad telemetry is available.
    pub footpad_available: bool,
    /// Dashboard guidance before applying the active Ride layout and freshness.
    pub acceleration_guidance: Option<crate::RiderAccelerationGuidance>,
}

/// Generation-bound Horizon layout visibility and availability projection.
#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HorizonRideLayoutProjection {
    /// Connection generation echoed from the input so callers can discard stale projections.
    pub connection_generation: u64,
    /// Effective vehicle kind after applying Refloat resolution without footpad promotion.
    pub resolved_vehicle_kind: VehicleKind,
    /// Resolved Horizon instrument layout mode.
    pub mode: HorizonRideMode,
    /// True when fresh speed telemetry is available (independent of headroom).
    pub speed_available: bool,
    /// True when fresh battery telemetry is available (independent of headroom).
    pub battery_available: bool,
    /// True when the layout displays the balance headroom instrument.
    pub shows_headroom: bool,
    /// True when the layout displays the drive power-flow instrument.
    pub shows_power_flow: bool,
    /// True when the layout displays footpad surfaces.
    pub shows_footpad: bool,
    /// True when headroom-derived warnings are allowed for this layout.
    pub allows_headroom_warnings: bool,
    /// True when efficiency and range slots are shown for this layout.
    pub shows_efficiency_and_range: bool,
    /// True when the trip summary is shown.
    pub shows_trip: bool,
    /// True when headroom telemetry is both available and permitted by this layout.
    pub headroom_available: bool,
    /// True when power telemetry is both available and permitted by this layout.
    pub power_available: bool,
    /// True when footpad telemetry is both available and permitted by this layout.
    pub footpad_available: bool,
    /// Dashboard guidance after applying the active Ride layout and freshness.
    pub acceleration_guidance: crate::RiderAccelerationGuidance,
}

/// Resolves Horizon's generation-bound layout visibility and availability projection.
#[must_use]
pub const fn resolve_horizon_ride_layout(
    input: HorizonRideLayoutInput,
) -> HorizonRideLayoutProjection {
    let resolved_vehicle_kind =
        resolve_horizon_vehicle_kind(input.vehicle_kind, input.is_refloat_package, false);
    let mode = horizon_ride_mode(resolved_vehicle_kind);
    let shows_headroom = match mode {
        HorizonRideMode::Balance => true,
        HorizonRideMode::Drive | HorizonRideMode::Unavailable => false,
    };
    let allows_headroom_warnings = shows_headroom;
    let shows_power_flow = match mode {
        HorizonRideMode::Drive => true,
        HorizonRideMode::Balance | HorizonRideMode::Unavailable => false,
    };
    let shows_footpad = shows_headroom
        && match resolved_vehicle_kind {
            VehicleKind::Onewheel => true,
            VehicleKind::ElectricUnicycle
            | VehicleKind::Eskate
            | VehicleKind::Scooter
            | VehicleKind::Ebike
            | VehicleKind::Emoto
            | VehicleKind::Unknown => false,
        };
    let shows_efficiency_and_range = match mode {
        HorizonRideMode::Balance | HorizonRideMode::Drive => true,
        HorizonRideMode::Unavailable => false,
    };
    let shows_trip = true;

    HorizonRideLayoutProjection {
        connection_generation: input.connection_generation,
        resolved_vehicle_kind,
        mode,
        speed_available: input.speed_available,
        battery_available: input.battery_available,
        shows_headroom,
        shows_power_flow,
        shows_footpad,
        allows_headroom_warnings,
        acceleration_guidance: match input.acceleration_guidance {
            Some(guidance) => guidance.for_ride(mode, input.headroom_available),
            None => crate::RiderAccelerationGuidance::NoWarning,
        },
        shows_efficiency_and_range,
        shows_trip,
        headroom_available: shows_headroom && input.headroom_available,
        power_available: shows_power_flow && input.power_available,
        footpad_available: shows_footpad && input.footpad_available,
    }
}

/// Structured connection and telemetry readiness state for Horizon operating-state projection.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HorizonConnectionState {
    /// Demo playback session is active.
    Demo {
        /// True when the simulated demo connection is currently in a dropout.
        is_lost: bool,
    },
    /// BLE transport is actively connecting, discovering, or verifying.
    Connecting,
    /// BLE transport is attempting to re-establish a dropped link.
    Reconnecting,
    /// BLE transport is disconnected or lost before verification.
    Disconnected,
    /// Transport is verified and awaiting the first visible telemetry frame.
    WaitingForData,
    /// Transport is verified with visible telemetry.
    VerifiedTelemetry {
        /// True when the latest telemetry has aged past the freshness budget.
        is_stale: bool,
    },
}

impl HorizonConnectionState {
    /// Resolves the [`HorizonConnectionCondition`] for this state.
    #[must_use]
    pub const fn condition(self) -> HorizonConnectionCondition {
        match self {
            Self::Demo { is_lost: true } | Self::Disconnected => {
                HorizonConnectionCondition::SignalLost
            }
            Self::Demo { is_lost: false } | Self::VerifiedTelemetry { is_stale: false } => {
                HorizonConnectionCondition::Live
            }
            Self::Connecting => HorizonConnectionCondition::Connecting,
            Self::Reconnecting => HorizonConnectionCondition::Reconnecting,
            Self::WaitingForData => HorizonConnectionCondition::WaitingForData,
            Self::VerifiedTelemetry { is_stale: true } => HorizonConnectionCondition::DataStale,
        }
    }
}

/// Resolves the Horizon connection condition from a structured [`HorizonConnectionState`].
#[must_use]
pub const fn resolve_horizon_connection_condition(
    state: HorizonConnectionState,
) -> HorizonConnectionCondition {
    state.condition()
}

/// Caution margin added above the configured headroom alarm threshold in permille (`12%`).
pub const HORIZON_CAUTION_MARGIN_PERMILLE: u16 = 120;

const WEAR_ALARM_HEADROOM_PERMILLE: u16 = 100;
const WEAR_WARNING_RING_HEADROOM_PERMILLE: u16 = 150;
const WEAR_CAUTION_HEADROOM_PERMILLE: u16 = 250;
const WATCH_MIN_CRITICAL_HEADROOM_PERMILLE: u16 = 100;
const WATCH_MIN_CAUTION_HEADROOM_PERMILLE: u16 = 150;
const WATCH_LEGACY_CAUTION_MARGIN_PERMILLE: u16 = 50;

/// Severity classification for Horizon headroom and banner status presentation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HorizonMarginSeverity {
    /// Headroom is safely above the caution threshold and not dipping.
    Healthy,
    /// Headroom is within `alarm + 120` permille or trending downward (`Dipping`).
    Caution,
    /// Headroom is at or below the alarm threshold, or an active warning is present.
    Alarm,
    /// Telemetry has aged past the freshness window.
    Stale,
    /// Fresh headroom telemetry is unavailable.
    Unavailable,
}

/// Severity of the effective ride warning selected from controller, package, and reported sources.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HorizonRideWarningSeverity {
    /// Amber caution that does not indicate a critical fault or thermal limit.
    Caution,
    /// Critical fault or temperature limit that needs the critical warning treatment.
    Critical,
}

/// Classifies one effective ride warning for Horizon presentation.
///
/// `TelemetrySnapshot::ride_warning` already resolves warning source priority (VESC, then Refloat,
/// then generic reported warning); callers should classify that selected value rather than a
/// lower-priority source. Unknown warnings remain critical so newly reported faults stay visible.
#[must_use]
pub const fn horizon_ride_warning_severity(
    warning: RideWarning,
) -> Option<HorizonRideWarningSeverity> {
    match warning {
        RideWarning::None => None,
        RideWarning::LowVoltage
        | RideWarning::HighVoltage
        | RideWarning::Current
        | RideWarning::DutyPushback
        | RideWarning::SpeedPushback
        | RideWarning::Wheelslip
        | RideWarning::Sensors
        | RideWarning::LowBattery
        | RideWarning::BmsConnection => Some(HorizonRideWarningSeverity::Caution),
        RideWarning::MosfetTemperature
        | RideWarning::MotorTemperature
        | RideWarning::TemperaturePushback
        | RideWarning::Error
        | RideWarning::Unknown => Some(HorizonRideWarningSeverity::Critical),
    }
}

/// Inputs used to evaluate Horizon's margin and banner severity.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct HorizonMarginInput {
    /// Latest fresh headroom in permille (`0..=1_000`), or `None` when absent.
    pub headroom_permille: Option<u16>,
    /// Configured alarm threshold in permille (`0..=1_000`).
    pub alarm_threshold_permille: u16,
    /// Recent headroom trend direction.
    pub trend: HeadroomTrend,
    /// True when telemetry is stale or timed out.
    pub is_stale: bool,
    /// True when an active controller, guidance, or demo warning overrides headroom.
    pub has_active_warning: bool,
}

/// Evaluates Horizon margin or banner severity from freshness, active warnings, headroom,
/// alarm threshold, and trend.
#[must_use]
pub fn resolve_horizon_margin_severity(input: HorizonMarginInput) -> HorizonMarginSeverity {
    if input.is_stale {
        return HorizonMarginSeverity::Stale;
    }
    if input.has_active_warning {
        return HorizonMarginSeverity::Alarm;
    }
    let Some(headroom_permille) = input.headroom_permille else {
        return HorizonMarginSeverity::Unavailable;
    };
    if headroom_permille <= input.alarm_threshold_permille {
        return HorizonMarginSeverity::Alarm;
    }
    let caution_boundary = input
        .alarm_threshold_permille
        .saturating_add(HORIZON_CAUTION_MARGIN_PERMILLE);
    if input.trend == HeadroomTrend::Dipping || headroom_permille <= caution_boundary {
        return HorizonMarginSeverity::Caution;
    }
    HorizonMarginSeverity::Healthy
}

/// Wrist display threshold policy for Watch and Wear headroom gauges.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HorizonWristMarginPolicy {
    /// Fixed Wear watch-face bands: `< 10%` alarm + ring, `< 15%` caution + ring, `< 25%` caution.
    WearBands,
    /// Phone-evaluated Horizon alarm threshold (`<= alarm` alarm, `<= alarm + 120` caution).
    EvaluatedAlarm {
        /// Configured critical headroom threshold in permille (`0..=1_000`).
        alarm_threshold_permille: u16,
    },
    /// Legacy wrist fallback derived from an optional controller duty-alarm limit (`%`).
    LegacyDutyLimit {
        /// Optional controller duty alarm percentage (`0..=100`).
        alarm_limit_percent: Option<u8>,
    },
}

/// Wrist headroom severity and border-ring projection for Watch and Wear faces.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HorizonWristMarginProjection {
    /// Resolved severity classification (`Healthy`, `Caution`, `Alarm`, `Stale`, or `Unavailable`).
    pub severity: HorizonMarginSeverity,
    /// True when the wrist face should stroke its warning perimeter ring.
    pub shows_warning_ring: bool,
}

/// Resolves wrist headroom severity and border-ring visibility for Watch and Wear faces.
#[must_use]
pub fn resolve_horizon_wrist_margin(
    headroom_permille: Option<u16>,
    is_stale: bool,
    policy: HorizonWristMarginPolicy,
) -> HorizonWristMarginProjection {
    if is_stale {
        return HorizonWristMarginProjection {
            severity: HorizonMarginSeverity::Stale,
            shows_warning_ring: false,
        };
    }
    let Some(raw_headroom) = headroom_permille else {
        return HorizonWristMarginProjection {
            severity: HorizonMarginSeverity::Unavailable,
            shows_warning_ring: false,
        };
    };
    let headroom = raw_headroom.min(1_000);
    match policy {
        HorizonWristMarginPolicy::WearBands => {
            let severity = if headroom < WEAR_ALARM_HEADROOM_PERMILLE {
                HorizonMarginSeverity::Alarm
            } else if headroom < WEAR_CAUTION_HEADROOM_PERMILLE {
                HorizonMarginSeverity::Caution
            } else {
                HorizonMarginSeverity::Healthy
            };
            HorizonWristMarginProjection {
                severity,
                shows_warning_ring: headroom < WEAR_WARNING_RING_HEADROOM_PERMILLE,
            }
        }
        HorizonWristMarginPolicy::EvaluatedAlarm {
            alarm_threshold_permille,
        } => {
            let critical = alarm_threshold_permille.min(1_000);
            let caution = critical
                .saturating_add(HORIZON_CAUTION_MARGIN_PERMILLE)
                .min(1_000);
            let severity = if headroom <= critical {
                HorizonMarginSeverity::Alarm
            } else if headroom <= caution {
                HorizonMarginSeverity::Caution
            } else {
                HorizonMarginSeverity::Healthy
            };
            HorizonWristMarginProjection {
                severity,
                shows_warning_ring: severity == HorizonMarginSeverity::Alarm
                    || headroom < WEAR_WARNING_RING_HEADROOM_PERMILLE,
            }
        }
        HorizonWristMarginPolicy::LegacyDutyLimit {
            alarm_limit_percent,
        } => {
            let critical =
                alarm_limit_percent.map_or(WATCH_MIN_CRITICAL_HEADROOM_PERMILLE, |limit| {
                    100_u16
                        .saturating_sub(u16::from(limit))
                        .saturating_mul(10)
                        .max(WATCH_MIN_CRITICAL_HEADROOM_PERMILLE)
                });
            let caution = critical
                .saturating_add(WATCH_LEGACY_CAUTION_MARGIN_PERMILLE)
                .max(WATCH_MIN_CAUTION_HEADROOM_PERMILLE);
            let severity = if headroom < critical {
                HorizonMarginSeverity::Alarm
            } else if headroom < caution {
                HorizonMarginSeverity::Caution
            } else {
                HorizonMarginSeverity::Healthy
            };
            HorizonWristMarginProjection {
                severity,
                shows_warning_ring: severity == HorizonMarginSeverity::Alarm
                    || headroom < WEAR_WARNING_RING_HEADROOM_PERMILLE,
            }
        }
    }
}

/// Returns true when `warning` represents a thermal limit or thermal pushback condition.
#[must_use]
pub const fn is_thermal_ride_warning(warning: RideWarning) -> bool {
    match warning {
        RideWarning::MosfetTemperature
        | RideWarning::MotorTemperature
        | RideWarning::TemperaturePushback => true,
        RideWarning::None
        | RideWarning::LowVoltage
        | RideWarning::HighVoltage
        | RideWarning::Current
        | RideWarning::DutyPushback
        | RideWarning::SpeedPushback
        | RideWarning::Wheelslip
        | RideWarning::Sensors
        | RideWarning::LowBattery
        | RideWarning::Error
        | RideWarning::BmsConnection
        | RideWarning::Unknown => false,
    }
}

/// Battery level reading and monotonic observation timestamp used to validate range eligibility.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct HorizonBatteryReading {
    /// Percentage (`0..=100`).
    pub percent: u8,
    /// Monotonic observation time in milliseconds.
    pub observed_at_ms: Option<u64>,
}

/// A usable percentage and the clock of the source it came from.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HorizonBatterySample {
    /// Percentage in the inclusive range 0..=100.
    pub percent: u8,
    /// False for a controller-reported percentage.
    pub is_estimated: bool,
    /// Monotonic time of this reading, independent of packet arrival.
    pub observed_at_ms: u64,
}

/// Prefer reported evidence over an estimate only while that source is usable.
#[must_use]
pub fn resolve_horizon_battery(
    reported: Option<HorizonBatteryReading>,
    estimated: Option<HorizonBatteryReading>,
    now_ms: u64,
) -> Option<HorizonBatterySample> {
    [(reported, false), (estimated, true)]
        .into_iter()
        .find_map(|(reading, is_estimated)| {
            let reading = reading?;
            let observed_at_ms = reading.observed_at_ms?;
            (reading.percent <= 100 && ride_observation_is_fresh(Some(observed_at_ms), now_ms))
                .then_some(HorizonBatterySample {
                    percent: reading.percent,
                    is_estimated,
                    observed_at_ms,
                })
        })
}

/// Timing for a frame delivered to a watch. The frame expires with its oldest included field.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct HorizonWristTiming {
    /// Include the speed reading.
    pub speed_fresh: bool,
    /// Include duty and its associated headroom.
    pub pwm_fresh: bool,
    /// The overall telemetry sample is within the watch freshness window.
    pub sample_fresh: bool,
    /// Freshness of Watch voltage.
    pub voltage_fresh: bool,
    /// Freshness of Watch battery current.
    pub current_fresh: bool,
    /// Freshness of Watch power.
    pub power_fresh: bool,
    /// Freshness of Watch motor temperature.
    pub motor_temperature_fresh: bool,
    /// Freshness of Watch controller temperature.
    pub controller_temperature_fresh: bool,
    /// Freshness of Watch footpad contact.
    pub footpad_contact_fresh: bool,
    /// Freshness of Watch footpad ADC1.
    pub footpad_adc1_fresh: bool,
    /// Freshness of Watch footpad ADC2.
    pub footpad_adc2_fresh: bool,
    /// Selected reading with its original source time.
    pub battery: Option<HorizonBatterySample>,
    /// Elapsed time since the oldest field, for transports which forward a publication time.
    pub age_ms: u64,
    /// Time left until an already-delivered frame must be marked stale.
    pub remaining_ms: u64,
}

/// Observation clocks for Watch fields beyond speed, PWM, and battery.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct HorizonWristAdditionalTimes {
    /// Overall telemetry sample timestamp.
    pub sample_at_ms: Option<u64>,
    /// Pack voltage observation time.
    pub voltage_at_ms: Option<u64>,
    /// Battery current observation time.
    pub current_at_ms: Option<u64>,
    /// Independent power observation time.
    pub power_at_ms: Option<u64>,
    /// Motor temperature observation time.
    pub motor_temperature_at_ms: Option<u64>,
    /// Controller temperature observation time.
    pub controller_temperature_at_ms: Option<u64>,
    /// Footpad contact observation time.
    pub footpad_contact_at_ms: Option<u64>,
    /// First footpad sensor observation time.
    pub footpad_adc1_at_ms: Option<u64>,
    /// Second footpad sensor observation time.
    pub footpad_adc2_at_ms: Option<u64>,
}

/// Supply field clocks only when the corresponding values exist. A packet or
/// redraw time is never evidence that a watch reading is still valid.
#[must_use]
pub fn resolve_horizon_wrist_timing(
    connected: bool,
    speed_at: Option<u64>,
    pwm_at: Option<u64>,
    reported: Option<HorizonBatteryReading>,
    estimated: Option<HorizonBatteryReading>,
    now_ms: u64,
) -> HorizonWristTiming {
    resolve_horizon_wrist_timing_with_fields(
        connected,
        speed_at,
        pwm_at,
        reported,
        estimated,
        HorizonWristAdditionalTimes::default(),
        now_ms,
    )
}

/// Resolves Watch telemetry validity and the shared expiry from every included sample clock.
#[must_use]
pub fn resolve_horizon_wrist_timing_with_fields(
    connected: bool,
    speed_at: Option<u64>,
    pwm_at: Option<u64>,
    reported: Option<HorizonBatteryReading>,
    estimated: Option<HorizonBatteryReading>,
    additional: HorizonWristAdditionalTimes,
    now_ms: u64,
) -> HorizonWristTiming {
    if !connected {
        return HorizonWristTiming::default();
    }
    let battery = resolve_horizon_battery(reported, estimated, now_ms);
    let mut oldest = battery.map(|reading| reading.observed_at_ms);
    let mut include = |clock: Option<u64>| {
        let Some(at) = clock.filter(|&at| ride_observation_is_fresh(Some(at), now_ms)) else {
            return false;
        };
        oldest = Some(oldest.map_or(at, |previous| previous.min(at)));
        true
    };
    let mut timing = HorizonWristTiming {
        speed_fresh: include(speed_at),
        pwm_fresh: include(pwm_at),
        sample_fresh: include(additional.sample_at_ms),
        voltage_fresh: include(additional.voltage_at_ms),
        current_fresh: include(additional.current_at_ms),
        power_fresh: include(additional.power_at_ms),
        motor_temperature_fresh: include(additional.motor_temperature_at_ms),
        controller_temperature_fresh: include(additional.controller_temperature_at_ms),
        footpad_contact_fresh: include(additional.footpad_contact_at_ms),
        footpad_adc1_fresh: include(additional.footpad_adc1_at_ms),
        footpad_adc2_fresh: include(additional.footpad_adc2_at_ms),
        battery,
        ..HorizonWristTiming::default()
    };
    if let Some(at) = oldest {
        timing.age_ms = now_ms - at;
        timing.remaining_ms = RIDE_SESSION_STALE_AFTER
            .as_milliseconds()
            .saturating_sub(timing.age_ms);
    }
    timing
}

/// Inputs required to determine whether estimated range learning and calculation are eligible.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct HorizonRangeLearningInput {
    /// True when the vehicle connection is in the live phase.
    pub is_live: bool,
    /// True when the telemetry snapshot as a whole is stale.
    pub is_stale: bool,
    /// Fresh operating state, if known.
    pub operating_state: Option<RideOperatingState>,
    /// Fresh charge mode, if known.
    pub charge_mode: Option<ChargeMode>,
    /// Configured pack capacity in watt-hours (`> 0` required).
    pub pack_capacity_wh: Option<u32>,
    /// Preferred reported battery reading (`0..=100`), if present.
    pub battery_reported: Option<HorizonBatteryReading>,
    /// Fallback estimated battery reading (`0..=100`), used when reported evidence is missing or unusable.
    pub battery_estimated: Option<HorizonBatteryReading>,
    /// Current monotonic clock time in milliseconds.
    pub now_ms: u64,
}

/// Returns true when live non-charging telemetry has a positive pack rating and fresh `0..=100`
/// battery evidence.
#[must_use]
pub fn is_range_learning_eligible(input: HorizonRangeLearningInput) -> bool {
    if !input.is_live
        || input.is_stale
        || input.operating_state == Some(RideOperatingState::Charging)
        || input.charge_mode == Some(ChargeMode::Charging)
    {
        return false;
    }
    if input.pack_capacity_wh.is_none_or(|wh| wh == 0) {
        return false;
    }
    resolve_horizon_battery(
        input.battery_reported,
        input.battery_estimated,
        input.now_ms,
    )
    .is_some()
}

/// Decision for Horizon's estimated-range / thermal-fallback metric slot.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HorizonRangeSlotDecision {
    /// Display the estimated range value from the efficiency projection.
    ShowRange,
    /// Hide estimated range and restore temperature because an active thermal warning is present.
    HideForThermalWarning,
    /// Range is still being learned, or a ready range estimate is not available yet.
    LearningEligible,
    /// Range cannot be shown or learned (stale, disconnected, disabled, charging, missing inputs, or recovering).
    Unavailable,
}

/// Inputs for resolving Horizon's estimated-range / thermal-fallback metric slot.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct HorizonRangeSlotInput {
    /// Whether the user preference enables showing estimated range in the final summary slot.
    pub show_estimated_range: bool,
    /// Active controller warning, if any.
    pub warning: Option<RideWarning>,
    /// Range-learning eligibility inputs.
    pub learning: HorizonRangeLearningInput,
    /// Rolling efficiency status, when available.
    pub efficiency_status: Option<RideEfficiencyStatus>,
    /// Estimated remaining range in metres, when available.
    pub estimated_range_meters: Option<u32>,
}

/// Resolves whether Horizon's final summary slot shows estimated range, hides it for a thermal
/// warning, indicates learning eligibility, or stays unavailable.
#[must_use]
pub fn resolve_horizon_range_slot_decision(
    input: HorizonRangeSlotInput,
) -> HorizonRangeSlotDecision {
    if !input.learning.is_live || input.learning.is_stale || !input.show_estimated_range {
        return HorizonRangeSlotDecision::Unavailable;
    }
    if input.warning.is_some_and(is_thermal_ride_warning) {
        return HorizonRangeSlotDecision::HideForThermalWarning;
    }
    if !is_range_learning_eligible(input.learning) {
        return HorizonRangeSlotDecision::Unavailable;
    }
    match input.efficiency_status {
        Some(RideEfficiencyStatus::Unavailable | RideEfficiencyStatus::Recovering) => {
            HorizonRangeSlotDecision::Unavailable
        }
        Some(RideEfficiencyStatus::Learning) => HorizonRangeSlotDecision::LearningEligible,
        Some(RideEfficiencyStatus::Ready) | None => {
            if input.estimated_range_meters.is_some() {
                HorizonRangeSlotDecision::ShowRange
            } else {
                HorizonRangeSlotDecision::Unavailable
            }
        }
    }
}

/// Projects signed battery power, source freshness, and physical flow direction to Horizon.
///
/// Flow direction comes from fresh [`BatteryCurrent`] and the resolved operating state. It is
/// never inferred from the sign of a reported power fallback. A fresh power value can remain
/// available with `UnknownDirection`, but that state always clears the track magnitude.
#[must_use]
pub fn project_horizon_power_flow(input: HorizonPowerFlowInput) -> HorizonPowerFlowProjection {
    let now = MonotonicTimestamp::from_milliseconds(input.now_ms);
    let selected_power = select_horizon_power(input, now);
    let current_freshness = if input.battery_current.is_some() {
        observation_freshness(input.battery_current_observed_at_ms, now)
    } else {
        HorizonPowerFlowFreshness::Unavailable
    };
    let speed_fresh = input.speed_mm_per_s.is_some()
        && observation_freshness(input.speed_observed_at_ms, now)
            == HorizonPowerFlowFreshness::Fresh;
    let power_milliwatts = (selected_power.freshness == HorizonPowerFlowFreshness::Fresh)
        .then_some(selected_power.milliwatts)
        .flatten();
    // A fresh scalar can still lack matching current evidence for a directional rail.
    let direction_freshness = combined_freshness(
        [
            selected_power.observed_at_ms,
            input.battery_current_observed_at_ms,
        ],
        now,
    );
    let state = horizon_power_flow_state(
        input,
        now,
        power_milliwatts,
        direction_freshness,
        speed_fresh,
    );
    let track_active = match state {
        HorizonPowerFlowState::Draw
        | HorizonPowerFlowState::Idle
        | HorizonPowerFlowState::Regen => true,
        HorizonPowerFlowState::Coasting
        | HorizonPowerFlowState::Charging
        | HorizonPowerFlowState::StoppedZero
        | HorizonPowerFlowState::UnknownDirection
        | HorizonPowerFlowState::Unavailable => false,
    };
    let normalized_magnitude_permille = if track_active {
        power_milliwatts.map_or(0, horizon_power_flow_magnitude)
    } else {
        0
    };
    let display_unit = power_milliwatts.map(|power| {
        if power.unsigned_abs() >= 1_000_000 {
            HorizonPowerDisplayUnit::Kilowatts
        } else {
            HorizonPowerDisplayUnit::Watts
        }
    });

    HorizonPowerFlowProjection {
        power_milliwatts,
        power_source: selected_power.source,
        power_domain: selected_power.domain,
        power_observed_at_ms: selected_power.observed_at_ms,
        battery_current_observed_at_ms: input.battery_current_observed_at_ms,
        battery_current: input.battery_current,
        voltage_observed_at_ms: input.voltage_observed_at_ms,
        speed_observed_at_ms: input.speed_observed_at_ms,
        power_freshness: selected_power.freshness,
        current_freshness,
        display_unit,
        normalized_magnitude_permille,
        scale_basis_milliwatts: HORIZON_POWER_FLOW_SCALE_BASIS_MILLIWATTS,
        state,
    }
}

#[derive(Clone, Copy)]
struct SelectedHorizonPower {
    milliwatts: Option<i64>,
    source: Option<HorizonPowerSource>,
    domain: PowerMeasurementDomain,
    observed_at_ms: Option<u64>,
    freshness: HorizonPowerFlowFreshness,
}

fn select_horizon_power(
    input: HorizonPowerFlowInput,
    now: MonotonicTimestamp,
) -> SelectedHorizonPower {
    let pack_current_power = match input.power {
        RiderPowerValue::CalculatedPackCurrent(_) => true,
        RiderPowerValue::Reported(_)
        | RiderPowerValue::Measured(_)
        | RiderPowerValue::Unavailable => false,
    };
    let accepts_power =
        input.power_domain == PowerMeasurementDomain::BatteryPack || pack_current_power;
    let (raw_power_milliwatts, source) = if accepts_power {
        horizon_power_value(input.power)
    } else {
        (None, None)
    };
    let observed_at_ms = match source {
        Some(HorizonPowerSource::CalculatedPackCurrent) => match (
            input.battery_current_observed_at_ms,
            input.voltage_observed_at_ms,
        ) {
            (Some(current_at), Some(voltage_at)) => Some(current_at.min(voltage_at)),
            _ => None,
        },
        Some(
            HorizonPowerSource::Reported
            | HorizonPowerSource::Calculated
            | HorizonPowerSource::Estimated,
        ) => input.power_observed_at_ms,
        None => None,
    };
    let mut selected = SelectedHorizonPower {
        milliwatts: raw_power_milliwatts,
        source,
        domain: if pack_current_power {
            PowerMeasurementDomain::BatteryPack
        } else {
            input.power_domain
        },
        observed_at_ms,
        freshness: match source {
            Some(HorizonPowerSource::CalculatedPackCurrent) => combined_freshness(
                [
                    input.battery_current_observed_at_ms,
                    input.voltage_observed_at_ms,
                ],
                now,
            ),
            Some(
                HorizonPowerSource::Reported
                | HorizonPowerSource::Calculated
                | HorizonPowerSource::Estimated,
            ) => observation_freshness(input.power_observed_at_ms, now),
            None => HorizonPowerFlowFreshness::Unavailable,
        },
    };
    if raw_power_milliwatts.is_none() || source.is_none() {
        selected.freshness = HorizonPowerFlowFreshness::Unavailable;
    }
    if source == Some(HorizonPowerSource::CalculatedPackCurrent)
        && input.power_domain == PowerMeasurementDomain::BatteryPack
        && selected.freshness != HorizonPowerFlowFreshness::Fresh
    {
        let fallback_freshness =
            observation_freshness(input.reported_power_fallback_observed_at_ms, now);
        if let (Some(fallback), HorizonPowerFlowFreshness::Fresh) =
            (input.reported_power_fallback, fallback_freshness)
        {
            selected.milliwatts = Some(fallback.as_milliwatts());
            selected.source = Some(HorizonPowerSource::Reported);
            selected.domain = PowerMeasurementDomain::BatteryPack;
            selected.observed_at_ms = input.reported_power_fallback_observed_at_ms;
            selected.freshness = HorizonPowerFlowFreshness::Fresh;
        }
    }
    selected
}

fn horizon_power_flow_state(
    input: HorizonPowerFlowInput,
    now: MonotonicTimestamp,
    power_milliwatts: Option<i64>,
    direction_freshness: HorizonPowerFlowFreshness,
    speed_fresh: bool,
) -> HorizonPowerFlowState {
    let Some(power) = power_milliwatts else {
        return HorizonPowerFlowState::Unavailable;
    };
    if direction_freshness != HorizonPowerFlowFreshness::Fresh {
        return HorizonPowerFlowState::UnknownDirection;
    }
    let direction = input.battery_current.map(|current| {
        current.power_flow_fresh(
            input.operating_state,
            input
                .battery_current_observed_at_ms
                .map(MonotonicTimestamp::from_milliseconds),
            Some(now),
        )
    });
    if power_matches_direction(power, direction) {
        match direction {
            Some(PowerFlowDirection::Discharge) => {
                if is_stationary(input.operating_state, input.speed_mm_per_s, speed_fresh) {
                    HorizonPowerFlowState::Idle
                } else if is_moving(input.operating_state, input.speed_mm_per_s, speed_fresh) {
                    HorizonPowerFlowState::Draw
                } else {
                    HorizonPowerFlowState::UnknownDirection
                }
            }
            Some(PowerFlowDirection::Zero) => {
                if is_moving(input.operating_state, input.speed_mm_per_s, speed_fresh) {
                    HorizonPowerFlowState::Coasting
                } else if is_stationary(input.operating_state, input.speed_mm_per_s, speed_fresh) {
                    HorizonPowerFlowState::StoppedZero
                } else {
                    HorizonPowerFlowState::UnknownDirection
                }
            }
            Some(PowerFlowDirection::Charging)
                if !is_moving(input.operating_state, input.speed_mm_per_s, speed_fresh) =>
            {
                HorizonPowerFlowState::Charging
            }
            Some(PowerFlowDirection::Regeneration)
                if is_moving(input.operating_state, input.speed_mm_per_s, speed_fresh)
                    && input.operating_state != RideOperatingState::Charging =>
            {
                HorizonPowerFlowState::Regen
            }
            Some(
                PowerFlowDirection::Charging
                | PowerFlowDirection::Regeneration
                | PowerFlowDirection::Unknown,
            )
            | None => HorizonPowerFlowState::UnknownDirection,
        }
    } else {
        HorizonPowerFlowState::UnknownDirection
    }
}

fn power_matches_direction(power_milliwatts: i64, direction: Option<PowerFlowDirection>) -> bool {
    match direction {
        Some(PowerFlowDirection::Discharge) => power_milliwatts > 0,
        Some(PowerFlowDirection::Charging | PowerFlowDirection::Regeneration) => {
            power_milliwatts < 0
        }
        Some(PowerFlowDirection::Zero) => power_milliwatts == 0,
        Some(PowerFlowDirection::Unknown) | None => true,
    }
}

fn horizon_power_value(power: RiderPowerValue) -> (Option<i64>, Option<HorizonPowerSource>) {
    match power {
        RiderPowerValue::CalculatedPackCurrent(power) => (
            Some(power.as_milliwatts()),
            Some(HorizonPowerSource::CalculatedPackCurrent),
        ),
        RiderPowerValue::Reported(power) => (
            Some(power.as_milliwatts()),
            Some(HorizonPowerSource::Reported),
        ),
        RiderPowerValue::Measured(reading) => {
            let source = match reading.source {
                ValueSource::Reported => HorizonPowerSource::Reported,
                ValueSource::Calculated => HorizonPowerSource::Calculated,
                ValueSource::Estimated => HorizonPowerSource::Estimated,
            };
            (Some(reading.value.as_milliwatts()), Some(source))
        }
        RiderPowerValue::Unavailable => (None, None),
    }
}

fn observation_freshness(
    observed_at_ms: Option<u64>,
    now: MonotonicTimestamp,
) -> HorizonPowerFlowFreshness {
    match observed_at_ms.map(MonotonicTimestamp::from_milliseconds) {
        Some(observed_at)
            if now >= observed_at
                && now.saturating_duration_since(observed_at).as_milliseconds()
                    <= crate::CONNECTED_WHEEL_MOTION_FRESHNESS_MS =>
        {
            HorizonPowerFlowFreshness::Fresh
        }
        Some(_) => HorizonPowerFlowFreshness::Stale,
        None => HorizonPowerFlowFreshness::Unavailable,
    }
}

fn combined_freshness(
    observations: [Option<u64>; 2],
    now: MonotonicTimestamp,
) -> HorizonPowerFlowFreshness {
    let [first, second] = observations;
    // Both inputs must describe the same live interval.
    if let [Some(a), Some(b)] = observations
        && a.abs_diff(b) > RIDE_SESSION_STALE_AFTER.as_milliseconds()
    {
        return HorizonPowerFlowFreshness::Stale;
    }
    match (
        observation_freshness(first, now),
        observation_freshness(second, now),
    ) {
        (HorizonPowerFlowFreshness::Stale, _) | (_, HorizonPowerFlowFreshness::Stale) => {
            HorizonPowerFlowFreshness::Stale
        }
        (HorizonPowerFlowFreshness::Fresh, HorizonPowerFlowFreshness::Fresh) => {
            HorizonPowerFlowFreshness::Fresh
        }
        _ => HorizonPowerFlowFreshness::Unavailable,
    }
}

fn is_moving(
    operating_state: RideOperatingState,
    speed_mm_per_s: Option<u32>,
    speed_fresh: bool,
) -> bool {
    if speed_fresh {
        return speed_mm_per_s.is_some_and(|speed| speed > 0);
    }
    operating_state == RideOperatingState::Riding
}

fn is_stationary(
    operating_state: RideOperatingState,
    speed_mm_per_s: Option<u32>,
    speed_fresh: bool,
) -> bool {
    if speed_fresh {
        return speed_mm_per_s == Some(0);
    }
    match operating_state {
        RideOperatingState::Parked | RideOperatingState::Standing => true,
        RideOperatingState::Riding | RideOperatingState::Charging | RideOperatingState::Unknown => {
            false
        }
    }
}

fn horizon_power_flow_magnitude(power_milliwatts: i64) -> u16 {
    // sqrt(magnitude / 5_000_000) * 1000 == sqrt(magnitude / 5), clamped at 5 kW.
    let clamped_mw = u32::try_from(
        power_milliwatts
            .unsigned_abs()
            .min(u64::from(HORIZON_POWER_FLOW_SCALE_BASIS_MILLIWATTS)),
    )
    .unwrap_or(HORIZON_POWER_FLOW_SCALE_BASIS_MILLIWATTS);
    u16::try_from((u64::from(clamped_mw) / 5).isqrt()).unwrap_or(1000)
}

/// Typed input for one footpad ridge projection.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HorizonFootpadRidgeInput {
    /// Resolved vehicle kind.
    pub vehicle_kind: VehicleKind,
    /// Latest merged footpad telemetry, if any.
    pub footpad: Option<FootpadTelemetry>,
    /// Observation time for the contact state, in monotonic milliseconds.
    pub contact_observed_at_ms: Option<u64>,
    /// Observation time for ADC1, in monotonic milliseconds.
    pub adc1_observed_at_ms: Option<u64>,
    /// Observation time for ADC2, in monotonic milliseconds.
    pub adc2_observed_at_ms: Option<u64>,
    /// Current monotonic time in milliseconds.
    pub now_ms: u64,
}

fn ride_observation_is_fresh(observed_at_ms: Option<u64>, now_ms: u64) -> bool {
    observed_at_ms.is_some_and(|observed_at| {
        now_ms >= observed_at
            && now_ms.saturating_sub(observed_at) <= RIDE_SESSION_STALE_AFTER.as_milliseconds()
    })
}

fn footpad_glow_permille(reading: Option<FootpadAdcReading>) -> Option<u16> {
    let reading = reading?;
    let scale = reading.scale_max_milliunits?;
    if scale == 0 {
        return None;
    }
    let clamped = reading.milliunits.clamp(0, i32::from(scale));
    let permille = (i64::from(clamped) * 1000) / i64::from(scale);
    u16::try_from(permille).ok()
}

/// Projects footpad contact and trusted-normalized ADC pressure for wheel vehicles.
#[must_use]
pub fn project_horizon_footpad_ridge_input(
    input: HorizonFootpadRidgeInput,
) -> HorizonFootpadRidgeProjection {
    let empty = |mode| HorizonFootpadRidgeProjection {
        mode,
        contact_summary: HorizonFootpadContactSummary::Unavailable,
        left_contact: false,
        right_contact: false,
        left_glow_permille: 0,
        right_glow_permille: 0,
        left_channel_available: false,
        right_channel_available: false,
    };
    if input.vehicle_kind != VehicleKind::Onewheel {
        return empty(HorizonFootpadRidgeMode::Hidden);
    }
    let Some(pad) = input.footpad else {
        return empty(HorizonFootpadRidgeMode::Unavailable);
    };
    let contact_fresh = ride_observation_is_fresh(input.contact_observed_at_ms, input.now_ms);
    let adc1_fresh = ride_observation_is_fresh(input.adc1_observed_at_ms, input.now_ms);
    let adc2_fresh = ride_observation_is_fresh(input.adc2_observed_at_ms, input.now_ms);

    let left_glow_permille = if adc1_fresh {
        footpad_glow_permille(pad.adc1)
    } else {
        None
    };
    let right_glow_permille = if adc2_fresh {
        footpad_glow_permille(pad.adc2)
    } else {
        None
    };
    let has_trusted_analog = left_glow_permille.is_some() || right_glow_permille.is_some();

    let (left_contact, right_contact, contact_summary) = if contact_fresh {
        match pad.contact_state {
            Some(FootpadContactState::Both) => {
                (true, true, HorizonFootpadContactSummary::BothActive)
            }
            Some(FootpadContactState::Left) => {
                (true, false, HorizonFootpadContactSummary::LeftOnly)
            }
            Some(FootpadContactState::Right) => {
                (false, true, HorizonFootpadContactSummary::RightOnly)
            }
            Some(FootpadContactState::None) => {
                (false, false, HorizonFootpadContactSummary::NoContact)
            }
            None => (false, false, HorizonFootpadContactSummary::Unavailable),
        }
    } else {
        (false, false, HorizonFootpadContactSummary::Unavailable)
    };

    let mode = if has_trusted_analog {
        HorizonFootpadRidgeMode::Analog
    } else if contact_fresh && pad.contact_state.is_some() {
        HorizonFootpadRidgeMode::ContactOnly
    } else {
        HorizonFootpadRidgeMode::Unavailable
    };

    HorizonFootpadRidgeProjection {
        mode,
        contact_summary,
        left_contact,
        right_contact,
        left_glow_permille: left_glow_permille.unwrap_or(0),
        right_glow_permille: right_glow_permille.unwrap_or(0),
        left_channel_available: left_glow_permille.is_some(),
        right_channel_available: right_glow_permille.is_some(),
    }
}

/// Projects footpad contact and ADC pressure for wheel vehicles using a single staleness flag.
///
/// Legacy wrapper: prefer [`project_horizon_footpad_ridge_input`] so contact and ADC channels can
/// age independently.
#[must_use]
pub fn project_horizon_footpad_ridge(
    kind: VehicleKind,
    footpad: Option<FootpadTelemetry>,
    is_stale: bool,
) -> HorizonFootpadRidgeProjection {
    let now_ms = 1_000_000;
    let observed_at_ms = (!is_stale).then_some(now_ms);
    project_horizon_footpad_ridge_input(HorizonFootpadRidgeInput {
        vehicle_kind: kind,
        footpad,
        contact_observed_at_ms: observed_at_ms,
        adc1_observed_at_ms: observed_at_ms,
        adc2_observed_at_ms: observed_at_ms,
        now_ms,
    })
}

/// Telemetry and connection link condition for Horizon operating state display.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum HorizonConnectionCondition {
    /// Fresh telemetry stream is active.
    #[default]
    Live,
    /// Establishing initial BLE transport.
    Connecting,
    /// Connected and verified, awaiting the first telemetry frame.
    WaitingForData,
    /// Re-establishing a dropped connection.
    Reconnecting,
    /// Last telemetry sample aged past the freshness budget.
    DataStale,
    /// Transport link dropped after having been live.
    SignalLost,
}

/// Rider-facing Horizon operating state label.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HorizonOperatingLabel {
    /// Refloat package ready before rider engagement.
    Ready,
    /// Upright self-balancing at zero speed.
    Balancing,
    /// Explicitly parked or dismounted.
    Parked,
    /// External charger connected and charging below 100%.
    Charging,
    /// External charger connected at 100%.
    BatteryFull,
    /// Charging stopped while remaining stationary.
    ChargingStopped,
    /// Moving with positive draw (or unknown moving power).
    Riding,
    /// Moving with zero electrical power.
    Coasting,
    /// Moving with negative regenerative power.
    Regen,
    /// Stationary without parked or engagement evidence.
    Stopped,
    /// Stationary with measurable positive electrical draw.
    IdleDraw,
    /// Connecting to vehicle.
    Connecting,
    /// Waiting for first telemetry frame.
    WaitingForData,
    /// Telemetry aged past freshness window.
    DataStale,
    /// Telemetry link dropped.
    SignalLost,
    /// Attempting to reconnect.
    Reconnecting,
    /// First fresh frame after an offline/stale interval.
    SignalRestored,
}

impl HorizonOperatingLabel {
    /// Exact user-facing label matching the interactive Horizon states study.
    #[must_use]
    pub const fn display_text(self) -> &'static str {
        match self {
            Self::Ready => "Ready",
            Self::Balancing => "Balancing",
            Self::Parked => "Parked",
            Self::Charging => "Charging",
            Self::BatteryFull => "Battery full",
            Self::ChargingStopped => "Charging stopped",
            Self::Riding => "Riding",
            Self::Coasting => "Coasting",
            Self::Regen => "Regen",
            Self::Stopped => "Stopped",
            Self::IdleDraw => "Idle draw",
            Self::Connecting => "Connecting",
            Self::WaitingForData => "Waiting for data",
            Self::DataStale => "Data stale",
            Self::SignalLost => "Signal lost",
            Self::Reconnecting => "Reconnecting",
            Self::SignalRestored => "Signal restored",
        }
    }

    const fn uses_charge_hero(self) -> bool {
        match self {
            Self::Charging | Self::BatteryFull => true,
            Self::Ready
            | Self::Balancing
            | Self::Parked
            | Self::ChargingStopped
            | Self::Riding
            | Self::Coasting
            | Self::Regen
            | Self::Stopped
            | Self::IdleDraw
            | Self::Connecting
            | Self::WaitingForData
            | Self::DataStale
            | Self::SignalLost
            | Self::Reconnecting
            | Self::SignalRestored => false,
        }
    }

    const fn uses_charge_panel(self) -> bool {
        match self {
            Self::Charging | Self::BatteryFull | Self::ChargingStopped => true,
            Self::Ready
            | Self::Balancing
            | Self::Parked
            | Self::Riding
            | Self::Coasting
            | Self::Regen
            | Self::Stopped
            | Self::IdleDraw
            | Self::Connecting
            | Self::WaitingForData
            | Self::DataStale
            | Self::SignalLost
            | Self::Reconnecting
            | Self::SignalRestored => false,
        }
    }

    const fn is_moving(self) -> bool {
        match self {
            Self::Riding | Self::Coasting | Self::Regen => true,
            Self::Ready
            | Self::Balancing
            | Self::Parked
            | Self::Charging
            | Self::BatteryFull
            | Self::ChargingStopped
            | Self::Stopped
            | Self::IdleDraw
            | Self::Connecting
            | Self::WaitingForData
            | Self::DataStale
            | Self::SignalLost
            | Self::Reconnecting
            | Self::SignalRestored => false,
        }
    }

    const fn pad_glow_engaged(self) -> bool {
        match self {
            Self::Balancing | Self::Riding | Self::Coasting | Self::Regen => true,
            Self::Ready
            | Self::Parked
            | Self::Charging
            | Self::BatteryFull
            | Self::ChargingStopped
            | Self::Stopped
            | Self::IdleDraw
            | Self::Connecting
            | Self::WaitingForData
            | Self::DataStale
            | Self::SignalLost
            | Self::Reconnecting
            | Self::SignalRestored => false,
        }
    }
}

/// Inputs required to evaluate Horizon's operating-state presentation.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct HorizonOperatingInput {
    /// Link/freshness state for the telemetry stream.
    pub condition: HorizonConnectionCondition,
    /// Vehicle category selecting Balance vs Drive semantics.
    pub vehicle_kind: VehicleKind,
    /// Protocol-decoded operating state when fresh.
    pub operating_state: Option<RideOperatingState>,
    /// Normalized charge mode when fresh.
    pub charge_mode: Option<ChargeMode>,
    /// Unsigned speed magnitude in millimetres per second when fresh.
    pub speed_mm_per_s: Option<u32>,
    /// Signed electrical power in milliwatts (`> 0` draw, `< 0` regen).
    pub power_milliwatts: Option<i64>,
    /// Fresh battery percentage (`0..=100`).
    pub battery_percent: Option<u8>,
    /// Whether Refloat package Ready vs Parked transitions apply.
    pub is_refloat_package: bool,
    /// Whether either footpad contact sensor currently detects pressure.
    pub footpad_active: bool,
}

/// Complete UI projection derived from [`HorizonOperatingTracker`].
#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HorizonOperatingProjection {
    /// Resolved state classification.
    pub label: HorizonOperatingLabel,
    /// Non-empty hero subtitle / status badge string.
    pub display_text: &'static str,
    /// True when live readings, warnings, and pad contact markers must be withheld.
    pub is_missing: bool,
    /// True when scenic colors should desaturate (`saturate(0.16)`).
    pub is_offline_desaturated: bool,
    /// True on the frame a fresh live sample recovers after a stale/lost/reconnecting gap.
    pub is_restored_transition: bool,
    /// True when the speed hero is replaced by the charging percentage arc.
    pub uses_charge_hero: bool,
    /// True when the upper instrument row displays Pack voltage + Charge power/Battery.
    pub uses_charge_panel: bool,
    /// True when charging is active and below 100% (animates road spark).
    pub charge_spark_active: bool,
    /// True while riding/coasting/regenerating; false clears scenic road traveler motion.
    pub is_moving: bool,
    /// True when engagement/balancing should keep footpad ridge glow active (`800ms` settle).
    pub pad_glow_engaged: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum OperatingIdentity {
    Refloat,
    Vehicle(VehicleKind),
}

/// Stateful per-connection tracker distinguishing `Ready` vs `Parked`,
/// `Charging stopped` after unplugging/halting, and signal recovery transitions.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct HorizonOperatingTracker {
    identity: Option<OperatingIdentity>,
    has_engaged: bool,
    was_charging: bool,
    was_offline: bool,
}

impl HorizonOperatingTracker {
    /// Creates a clean tracker for a new connection attempt.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            identity: None,
            has_engaged: false,
            was_charging: false,
            was_offline: false,
        }
    }

    /// Resets session history on disconnect or device switch.
    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Waiting for a first packet is not a loss. During reconnect it must retain
    /// the loss until a live frame can consume the restoration transition.
    fn missing_label(
        &mut self,
        condition: HorizonConnectionCondition,
    ) -> Option<HorizonOperatingLabel> {
        let label = match condition {
            HorizonConnectionCondition::Live => return None,
            HorizonConnectionCondition::Connecting => {
                return Some(HorizonOperatingLabel::Connecting);
            }
            HorizonConnectionCondition::WaitingForData => {
                return Some(HorizonOperatingLabel::WaitingForData);
            }
            HorizonConnectionCondition::Reconnecting => HorizonOperatingLabel::Reconnecting,
            HorizonConnectionCondition::DataStale => HorizonOperatingLabel::DataStale,
            HorizonConnectionCondition::SignalLost => HorizonOperatingLabel::SignalLost,
        };
        self.was_offline = true;
        Some(label)
    }

    /// Resolves the next operating state without discarding prior engagement or charging
    /// continuity across temporary link loss for the same resolved vehicle identity.
    pub fn update(&mut self, input: HorizonOperatingInput) -> HorizonOperatingProjection {
        let effective_kind =
            resolve_horizon_vehicle_kind(input.vehicle_kind, input.is_refloat_package, false);
        let next_identity = if effective_kind == VehicleKind::Onewheel && input.is_refloat_package {
            OperatingIdentity::Refloat
        } else {
            OperatingIdentity::Vehicle(effective_kind)
        };
        if input.condition == HorizonConnectionCondition::Connecting {
            self.reset();
        }
        if input.condition == HorizonConnectionCondition::Live
            || effective_kind != VehicleKind::Unknown
        {
            if self
                .identity
                .is_some_and(|previous| previous != next_identity)
            {
                self.reset();
            }
            self.identity = Some(next_identity);
        }

        if let Some(label) = self.missing_label(input.condition) {
            return HorizonOperatingProjection {
                label,
                display_text: label.display_text(),
                is_missing: true,
                is_offline_desaturated: true,
                is_restored_transition: false,
                uses_charge_hero: false,
                uses_charge_panel: false,
                charge_spark_active: false,
                is_moving: false,
                pad_glow_engaged: false,
            };
        }

        let is_restored_transition = self.was_offline;
        self.was_offline = false;

        let moving = input.speed_mm_per_s.is_some_and(|speed| speed > 0);
        let explicitly_charging = !moving
            && (input.operating_state == Some(RideOperatingState::Charging)
                || input.charge_mode == Some(ChargeMode::Charging));
        let explicitly_engaged =
            moving || input.operating_state == Some(RideOperatingState::Riding);

        let label = if explicitly_charging {
            self.was_charging = true;
            if input.battery_percent == Some(100) {
                HorizonOperatingLabel::BatteryFull
            } else {
                HorizonOperatingLabel::Charging
            }
        } else if explicitly_engaged {
            self.has_engaged = true;
            self.was_charging = false;
            if moving {
                match input.power_milliwatts {
                    Some(mw) if mw < 0 => HorizonOperatingLabel::Regen,
                    Some(0) => HorizonOperatingLabel::Coasting,
                    _ => HorizonOperatingLabel::Riding,
                }
            } else if horizon_ride_mode(effective_kind) == HorizonRideMode::Balance {
                HorizonOperatingLabel::Balancing
            } else {
                HorizonOperatingLabel::Stopped
            }
        } else if self.was_charging
            && (input.charge_mode == Some(ChargeMode::NotCharging)
                || input.operating_state.is_some())
        {
            HorizonOperatingLabel::ChargingStopped
        } else if input.operating_state == Some(RideOperatingState::Parked) {
            if next_identity == OperatingIdentity::Refloat
                && (!self.has_engaged || input.footpad_active)
            {
                HorizonOperatingLabel::Ready
            } else {
                HorizonOperatingLabel::Parked
            }
        } else if input.power_milliwatts.is_some_and(|mw| mw > 0) {
            HorizonOperatingLabel::IdleDraw
        } else {
            HorizonOperatingLabel::Stopped
        };

        HorizonOperatingProjection {
            label,
            display_text: label.display_text(),
            is_missing: false,
            is_offline_desaturated: false,
            is_restored_transition,
            uses_charge_hero: label.uses_charge_hero(),
            uses_charge_panel: label.uses_charge_panel(),
            charge_spark_active: label == HorizonOperatingLabel::Charging,
            is_moving: label.is_moving(),
            pad_glow_engaged: label.pad_glow_engaged(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn power_flow_input() -> HorizonPowerFlowInput {
        HorizonPowerFlowInput {
            power: RiderPowerValue::Reported(Power::from_milliwatts(900_000)),
            power_domain: PowerMeasurementDomain::BatteryPack,
            power_observed_at_ms: Some(9_000),
            reported_power_fallback: None,
            reported_power_fallback_observed_at_ms: None,
            battery_current: Some(BatteryCurrent::current_out(100)),
            battery_current_observed_at_ms: Some(9_000),
            voltage_observed_at_ms: Some(9_000),
            operating_state: RideOperatingState::Riding,
            speed_mm_per_s: Some(5_000),
            speed_observed_at_ms: Some(9_000),
            now_ms: 10_000,
        }
    }

    #[test]
    fn watch_deadline_uses_only_included_field_clocks() {
        let estimate = Some(HorizonBatteryReading {
            percent: 56,
            observed_at_ms: Some(4_000),
        });
        let project = |connected, pwm| {
            resolve_horizon_wrist_timing(connected, Some(4_900), pwm, None, estimate, 5_000)
        };
        assert_eq!(project(false, Some(4_500)), HorizonWristTiming::default());
        for unusable in [None, Some(2_999), Some(5_001)] {
            let frame = project(true, unusable);
            assert!(frame.speed_fresh);
            assert!(!frame.pwm_fresh);
            assert!(frame.battery.unwrap().is_estimated);
            assert_eq!((frame.age_ms, frame.remaining_ms), (1_000, 1_000));
        }
        let oldest = project(true, Some(3_100));
        assert!(oldest.pwm_fresh);
        assert_eq!((oldest.age_ms, oldest.remaining_ms), (1_900, 100));
        assert_eq!(project(true, Some(3_000)).remaining_ms, 0);
        assert_eq!(
            resolve_horizon_wrist_timing(true, None, None, None, None, 5_000),
            HorizonWristTiming::default()
        );
    }

    #[test]
    fn watch_additional_fields_share_the_oldest_fresh_observation_deadline() {
        let timing = resolve_horizon_wrist_timing_with_fields(
            true,
            Some(4_950),
            None,
            None,
            None,
            HorizonWristAdditionalTimes {
                sample_at_ms: Some(4_900),
                voltage_at_ms: Some(3_100),
                current_at_ms: None,
                power_at_ms: None,
                motor_temperature_at_ms: Some(5_001),
                controller_temperature_at_ms: None,
                footpad_contact_at_ms: None,
                footpad_adc1_at_ms: None,
                footpad_adc2_at_ms: None,
            },
            5_000,
        );
        assert!(timing.sample_fresh);
        assert!(timing.voltage_fresh);
        assert!(!timing.motor_temperature_fresh);
        assert_eq!((timing.age_ms, timing.remaining_ms), (1_900, 100));
    }

    #[test]
    fn battery_selection_preserves_zero_and_the_selected_sources_clock() {
        let reading = |percent, observed_at_ms| {
            Some(HorizonBatteryReading {
                percent,
                observed_at_ms,
            })
        };
        let estimate = reading(63, Some(4_900));
        assert_eq!(
            resolve_horizon_battery(reading(0, Some(3_000)), estimate, 5_000),
            Some(HorizonBatterySample {
                percent: 0,
                observed_at_ms: 3_000,
                is_estimated: false
            })
        );
        for unusable in [
            None,
            reading(82, None),
            reading(82, Some(2_999)),
            reading(82, Some(5_001)),
            reading(101, Some(5_000)),
        ] {
            assert_eq!(
                resolve_horizon_battery(unusable, estimate, 5_000),
                Some(HorizonBatterySample {
                    percent: 63,
                    observed_at_ms: 4_900,
                    is_estimated: true
                })
            );
            assert_eq!(resolve_horizon_battery(unusable, unusable, 5_000), None);
        }
    }

    #[test]
    fn skewed_report_and_current_keep_watts_without_direction_or_motion() {
        for (power_at, current_at) in [(5_000, 10_000), (10_000, 7_000)] {
            let mut input = power_flow_input();
            input.battery_current_observed_at_ms = Some(current_at);
            input.power_observed_at_ms = Some(power_at);
            let reported = project_horizon_power_flow(input);
            input.power = RiderPowerValue::CalculatedPackCurrent(Power::from_milliwatts(12_000));
            input.voltage_observed_at_ms = None;
            input.reported_power_fallback = Some(Power::from_milliwatts(900_000));
            input.reported_power_fallback_observed_at_ms = Some(power_at);
            for flow in [reported, project_horizon_power_flow(input)] {
                assert_eq!(flow.power_milliwatts, Some(900_000));
                assert_eq!(flow.state, HorizonPowerFlowState::UnknownDirection);
                assert_eq!(flow.normalized_magnitude_permille, 0);
            }
        }
    }

    #[test]
    fn expired_power_cannot_seed_a_new_window_and_missing_current_expires() {
        let mut tracker = RideEfficiencyTracker::new();
        let mut input = power_flow_input();
        input.speed_mm_per_s = Some(50_000);
        for (now, power_at) in [(5_000, 500), (5_500, 5_500), (10_500, 10_500)] {
            input.now_ms = now;
            input.speed_observed_at_ms = Some(now);
            input.power_observed_at_ms = Some(power_at);
            input.battery_current_observed_at_ms = Some(power_at);
            let _ = tracker.observe_horizon(input, None, None, None);
            if now == 5_500 {
                assert_eq!(
                    tracker.ride_projection(now, false).status,
                    RideEfficiencyStatus::Learning
                );
            }
        }
        assert_eq!(
            tracker.ride_projection(10_500, false).status,
            RideEfficiencyStatus::Ready
        );
        input.battery_current = None;
        let _ = tracker.observe_horizon(input, None, None, None);
        assert_eq!(
            tracker.ride_projection(12_501, false),
            unavailable_efficiency()
        );
    }

    #[test]
    fn parked_without_motion_is_not_learning() {
        let mut tracker = RideEfficiencyTracker::new();
        let mut input = power_flow_input();
        input.speed_mm_per_s = Some(0);
        input.operating_state = RideOperatingState::Parked;
        let _ = tracker.observe_horizon(input, None, Some((50, 9_000)), Some(900));
        assert_eq!(
            tracker.ride_projection(input.now_ms, false),
            unavailable_efficiency()
        );
    }

    #[test]
    fn stale_efficiency_cannot_be_resurrected_by_missing_current_or_charging() {
        let mut tracker = RideEfficiencyTracker::new();
        let mut input = power_flow_input();
        input.speed_mm_per_s = Some(50_000);
        for at in [0, 5_000] {
            input.now_ms = at;
            input.speed_observed_at_ms = Some(at);
            input.power_observed_at_ms = Some(at);
            input.battery_current_observed_at_ms = Some(at);
            let _ = tracker.observe_horizon(input, None, Some((50, at)), Some(900));
        }
        assert_eq!(
            tracker.ride_projection(5_000, false).status,
            RideEfficiencyStatus::Ready
        );
        tracker.pause();
        assert_eq!(
            tracker.ride_projection(5_000, false),
            unavailable_efficiency()
        );

        // Fresh speed with missing current must not resurrect the paused window.
        input.now_ms = 5_500;
        input.speed_observed_at_ms = Some(5_500);
        input.power_observed_at_ms = Some(5_500);
        input.battery_current = None;
        input.battery_current_observed_at_ms = Some(5_500);
        let _ = tracker.observe_horizon(input, None, Some((50, 5_500)), Some(900));
        assert_eq!(
            tracker.ride_projection(5_500, false),
            unavailable_efficiency()
        );

        // A charging frame while already stale must also keep readings withheld.
        input.now_ms = 6_000;
        input.speed_observed_at_ms = Some(6_000);
        input.speed_mm_per_s = Some(0);
        let _ = tracker.observe_horizon(input, Some(ChargeMode::Charging), None, None);
        assert_eq!(
            tracker.ride_projection(6_000, false),
            unavailable_efficiency()
        );
    }

    #[test]
    fn power_or_current_older_than_two_seconds_pauses_efficiency_even_when_flow_is_fresh() {
        for (power_at, current_at) in [(7_500, 10_000), (10_000, 7_500), (7_500, 7_500)] {
            let mut tracker = RideEfficiencyTracker::new();
            let mut input = power_flow_input();
            input.speed_mm_per_s = Some(50_000);
            for at in [4_000, 9_000] {
                input.now_ms = at;
                input.speed_observed_at_ms = Some(at);
                input.power_observed_at_ms = Some(at);
                input.battery_current_observed_at_ms = Some(at);
                let _ = tracker.observe_horizon(input, None, Some((50, at)), Some(900));
            }
            assert_eq!(
                tracker.ride_projection(9_000, false).status,
                RideEfficiencyStatus::Ready
            );

            input.now_ms = 10_000;
            input.speed_observed_at_ms = Some(10_000);
            input.power_observed_at_ms = Some(power_at);
            input.battery_current_observed_at_ms = Some(current_at);
            let flow = tracker.observe_horizon(input, None, Some((50, 10_000)), Some(900));
            assert_eq!(flow.power_freshness, HorizonPowerFlowFreshness::Fresh);
            assert_eq!(flow.current_freshness, HorizonPowerFlowFreshness::Fresh);
            assert_eq!(
                tracker.ride_projection(10_000, false),
                unavailable_efficiency(),
                "power_at={power_at}, current_at={current_at}"
            );
        }
    }

    #[test]
    fn speed_updates_cannot_extend_pack_power_or_keep_stale_efficiency_visible() {
        let mut tracker = RideEfficiencyTracker::new();
        let mut input = power_flow_input();
        input.speed_mm_per_s = Some(25_000);
        for at in (0..=10_000).step_by(1_000) {
            input.now_ms = at;
            input.speed_observed_at_ms = Some(at);
            input.power_observed_at_ms = Some(at);
            input.battery_current_observed_at_ms = Some(at);
            let _ = tracker.observe_horizon(input, None, Some((50, at)), Some(900));
        }
        let measured = tracker.ride_projection(10_000, false);
        assert_eq!(measured.status, RideEfficiencyStatus::Ready);
        input.now_ms = 11_000;
        input.speed_observed_at_ms = Some(11_000);
        input.speed_mm_per_s = Some(90_000);
        let _ = tracker.observe_horizon(input, None, Some((50, 10_000)), Some(900));
        assert_eq!(tracker.ride_projection(11_000, false), measured);
        assert_eq!(
            tracker.ride_projection(12_001, false),
            unavailable_efficiency()
        );
        input.now_ms = 13_001;
        input.power_observed_at_ms = Some(input.now_ms);
        input.battery_current_observed_at_ms = Some(input.now_ms);
        let rail = tracker.observe_horizon(input, None, None, None);
        assert_eq!(rail.state, HorizonPowerFlowState::Draw);
        assert_eq!(
            tracker.ride_projection(input.now_ms, false),
            unavailable_efficiency()
        );
    }

    #[test]
    fn horizon_charge_keeps_recent_consumption_without_range_or_charging_energy() {
        let mut tracker = RideEfficiencyTracker::new();
        let mut input = power_flow_input();
        input.speed_mm_per_s = Some(25_000);
        for at in (0..=10_000).step_by(1_000) {
            input.now_ms = at;
            input.power_observed_at_ms = Some(at);
            input.speed_observed_at_ms = Some(at);
            input.battery_current_observed_at_ms = Some(at);
            let _ = tracker.observe_horizon(input, None, Some((50, at)), Some(1_000));
        }
        let riding = tracker.ride_projection(10_000, false);
        assert_eq!(riding.status, RideEfficiencyStatus::Ready);
        assert_eq!(riding.wh_per_km_tenths, Some(100));
        assert_eq!(riding.estimated_range_meters, Some(50_000));

        // Independent charge evidence wins even if the motion packet still says riding.
        input.now_ms = 10_100;
        let _ = tracker.observe_horizon(input, Some(ChargeMode::Charging), None, None);
        assert_eq!(
            tracker.projection(10_100, false).status,
            RideEfficiencyStatus::Unavailable
        );
        let charging = tracker.ride_projection(17_000, false);
        assert_eq!(charging.wh_per_km_tenths, Some(100));
        assert_eq!(charging.estimated_range_meters, None);
        assert_eq!(
            tracker.ride_projection(17_000, true).status,
            RideEfficiencyStatus::Unavailable
        );
        assert_eq!(
            tracker.ride_projection(131_000, false).status,
            RideEfficiencyStatus::Unavailable
        );
    }

    #[test]
    fn horizon_efficiency_excludes_estimates_and_does_not_bridge_unknown_flow() {
        let mut tracker = RideEfficiencyTracker::new();
        let mut input = power_flow_input();
        input.speed_mm_per_s = Some(100_000);
        input.power =
            RiderPowerValue::Measured(crate::Measured::estimated(Power::from_milliwatts(900_000)));
        let _ = tracker.observe_horizon(input, None, None, None);
        assert_eq!(
            tracker.projection(10_000, false).status,
            RideEfficiencyStatus::Unavailable
        );
        input.power = power_flow_input().power;
        let _ = tracker.observe_horizon(input, None, None, None);
        assert_eq!(
            tracker.projection(10_000, false).status,
            RideEfficiencyStatus::Learning
        );
        input.battery_current = None;
        let _ = tracker.observe_horizon(input, None, None, None);
        assert_eq!(
            tracker.ride_projection(10_000, false).status,
            RideEfficiencyStatus::Unavailable
        );
        input.battery_current = power_flow_input().battery_current;
        input.power_observed_at_ms = Some(12_000);
        input.battery_current_observed_at_ms = Some(12_000);
        input.speed_observed_at_ms = Some(12_000);
        input.now_ms = 12_000;
        let _ = tracker.observe_horizon(input, None, None, None);
        assert_eq!(
            tracker.projection(12_000, false).status,
            RideEfficiencyStatus::Learning
        );
    }

    #[test]
    fn non_pack_reported_power_is_unavailable_to_horizon() {
        let mut input = power_flow_input();
        input.power = RiderPowerValue::Reported(Power::from_milliwatts(900_000));
        input.power_domain = PowerMeasurementDomain::Motor;

        let projected = project_horizon_power_flow(input);

        assert_eq!(projected.power_milliwatts, None);
        assert_eq!(projected.power_source, None);
        assert_eq!(
            input.power,
            RiderPowerValue::Reported(Power::from_milliwatts(900_000))
        );
    }

    #[test]
    fn contradictory_reported_power_sign_withholds_direction_and_track() {
        let mut input = power_flow_input();
        input.power = RiderPowerValue::Reported(Power::from_milliwatts(-1_250_000));
        let draw = project_horizon_power_flow(input);
        assert_eq!(draw.state, HorizonPowerFlowState::UnknownDirection);
        assert_eq!(draw.power_milliwatts, Some(-1_250_000));
        assert_eq!(draw.power_source, Some(HorizonPowerSource::Reported));
        assert_eq!(draw.power_freshness, HorizonPowerFlowFreshness::Fresh);
        assert_eq!(draw.current_freshness, HorizonPowerFlowFreshness::Fresh);
        assert_eq!(draw.display_unit, Some(HorizonPowerDisplayUnit::Kilowatts));
        assert_eq!(draw.normalized_magnitude_permille, 0);
        assert_eq!(
            draw.scale_basis_milliwatts,
            HORIZON_POWER_FLOW_SCALE_BASIS_MILLIWATTS
        );

        input.power = RiderPowerValue::Reported(Power::from_milliwatts(-640_000));
        input.battery_current = Some(BatteryCurrent::current_in(100));
        assert_eq!(
            project_horizon_power_flow(input).state,
            HorizonPowerFlowState::Regen
        );
    }

    #[test]
    fn nonzero_reported_power_with_zero_current_withholds_direction_and_track() {
        let mut input = power_flow_input();
        input.battery_current = Some(BatteryCurrent::Zero);

        for operating_state in [RideOperatingState::Riding, RideOperatingState::Standing] {
            input.operating_state = operating_state;
            input.speed_mm_per_s = Some(if operating_state == RideOperatingState::Riding {
                5_000
            } else {
                0
            });

            for power_milliwatts in [900_000, -900_000] {
                input.power = RiderPowerValue::Reported(Power::from_milliwatts(power_milliwatts));
                let projection = project_horizon_power_flow(input);

                assert_eq!(projection.state, HorizonPowerFlowState::UnknownDirection);
                assert_eq!(projection.power_milliwatts, Some(power_milliwatts));
                assert_eq!(projection.power_source, Some(HorizonPowerSource::Reported));
                assert_eq!(
                    projection.current_freshness,
                    HorizonPowerFlowFreshness::Fresh
                );
                assert_eq!(projection.normalized_magnitude_permille, 0);
            }
        }
    }

    #[test]
    fn power_flow_distinguishes_coasting_charging_idle_and_stopped_zero() {
        let mut input = power_flow_input();
        input.power = RiderPowerValue::Reported(Power::from_milliwatts(0));
        input.battery_current = Some(BatteryCurrent::Zero);
        assert_eq!(
            project_horizon_power_flow(input).state,
            HorizonPowerFlowState::Coasting
        );

        let mut input = power_flow_input();
        input.power = RiderPowerValue::Reported(Power::from_milliwatts(-640_000));
        input.battery_current = Some(BatteryCurrent::current_in(100));
        input.operating_state = RideOperatingState::Charging;
        input.speed_mm_per_s = Some(0);
        let charging = project_horizon_power_flow(input);
        assert_eq!(charging.state, HorizonPowerFlowState::Charging);
        assert_eq!(charging.normalized_magnitude_permille, 0);

        let mut input = power_flow_input();
        input.power = RiderPowerValue::Reported(Power::from_milliwatts(18_000));
        input.operating_state = RideOperatingState::Standing;
        input.speed_mm_per_s = Some(0);
        let idle = project_horizon_power_flow(input);
        assert_eq!(idle.state, HorizonPowerFlowState::Idle);
        assert_ne!(idle.normalized_magnitude_permille, 0);

        input.power = RiderPowerValue::Reported(Power::from_milliwatts(0));
        input.battery_current = Some(BatteryCurrent::Zero);
        let stopped = project_horizon_power_flow(input);
        assert_eq!(stopped.state, HorizonPowerFlowState::StoppedZero);
        assert_eq!(stopped.normalized_magnitude_permille, 0);
    }

    #[test]
    fn stale_speed_uses_operating_state_for_power_flow_context() {
        let mut input = power_flow_input();
        input.power = RiderPowerValue::Reported(Power::from_milliwatts(0));
        input.battery_current = Some(BatteryCurrent::Zero);
        input.speed_observed_at_ms = Some(4_999);

        input.operating_state = RideOperatingState::Riding;
        assert_eq!(
            project_horizon_power_flow(input).state,
            HorizonPowerFlowState::Coasting
        );

        input.operating_state = RideOperatingState::Standing;
        assert_eq!(
            project_horizon_power_flow(input).state,
            HorizonPowerFlowState::StoppedZero
        );
    }

    #[test]
    fn charging_state_does_not_override_battery_current_flow_direction() {
        let mut input = power_flow_input();
        input.operating_state = RideOperatingState::Charging;
        input.battery_current = Some(BatteryCurrent::current_out(100));
        assert_eq!(
            project_horizon_power_flow(input).state,
            HorizonPowerFlowState::Draw
        );

        input.battery_current = Some(BatteryCurrent::unknown(100));
        assert_eq!(
            project_horizon_power_flow(input).state,
            HorizonPowerFlowState::UnknownDirection
        );

        input.power = RiderPowerValue::Reported(Power::from_milliwatts(0));
        input.battery_current = Some(BatteryCurrent::Zero);
        assert_eq!(
            project_horizon_power_flow(input).state,
            HorizonPowerFlowState::Coasting
        );

        input.power = RiderPowerValue::Reported(Power::from_milliwatts(-640_000));
        input.battery_current = Some(BatteryCurrent::current_in(100));
        input.speed_mm_per_s = Some(0);
        assert_eq!(
            project_horizon_power_flow(input).state,
            HorizonPowerFlowState::Charging
        );

        input.battery_current_observed_at_ms = Some(4_999);
        assert_eq!(
            project_horizon_power_flow(input).state,
            HorizonPowerFlowState::UnknownDirection
        );
    }

    #[test]
    fn power_flow_keeps_fresh_unknown_direction_value_but_clears_stale_track() {
        let mut input = power_flow_input();
        input.power = RiderPowerValue::Reported(Power::from_milliwatts(-500_000));
        input.battery_current = Some(BatteryCurrent::unknown(100));
        let unknown = project_horizon_power_flow(input);
        assert_eq!(unknown.state, HorizonPowerFlowState::UnknownDirection);
        assert_eq!(unknown.power_milliwatts, Some(-500_000));
        assert_eq!(unknown.current_freshness, HorizonPowerFlowFreshness::Fresh);
        assert_eq!(unknown.normalized_magnitude_permille, 0);

        let mut input = power_flow_input();
        input.battery_current_observed_at_ms = Some(4_999);
        let stale_current = project_horizon_power_flow(input);
        assert_eq!(stale_current.state, HorizonPowerFlowState::UnknownDirection);
        assert_eq!(stale_current.power_milliwatts, Some(900_000));
        assert_eq!(
            stale_current.current_freshness,
            HorizonPowerFlowFreshness::Stale
        );
        assert_eq!(stale_current.normalized_magnitude_permille, 0);

        input.power_observed_at_ms = Some(4_999);
        let stale_power = project_horizon_power_flow(input);
        assert_eq!(stale_power.state, HorizonPowerFlowState::Unavailable);
        assert_eq!(stale_power.power_milliwatts, None);
        assert_eq!(
            stale_power.power_freshness,
            HorizonPowerFlowFreshness::Stale
        );
        assert_eq!(stale_power.normalized_magnitude_permille, 0);
    }

    #[test]
    fn calculated_pack_power_uses_older_voltage_or_current_observation_time() {
        let mut input = power_flow_input();
        input.power = RiderPowerValue::CalculatedPackCurrent(Power::from_milliwatts(1_250_000));
        input.power_observed_at_ms = None;
        input.battery_current_observed_at_ms = Some(8_000);
        input.voltage_observed_at_ms = Some(9_500);
        let calculated = project_horizon_power_flow(input);
        assert_eq!(
            calculated.power_source,
            Some(HorizonPowerSource::CalculatedPackCurrent)
        );
        assert_eq!(calculated.power_observed_at_ms, Some(8_000));
        assert_eq!(calculated.power_freshness, HorizonPowerFlowFreshness::Fresh);

        input.battery_current_observed_at_ms = Some(4_999);
        let stale_dependency = project_horizon_power_flow(input);
        assert_eq!(
            stale_dependency.power_freshness,
            HorizonPowerFlowFreshness::Stale
        );
        assert_eq!(stale_dependency.power_milliwatts, None);
        assert_eq!(stale_dependency.normalized_magnitude_permille, 0);
    }

    #[test]
    fn skewed_pack_power_preserves_fresh_reported_fallback() {
        let mut input = power_flow_input();
        input.power = RiderPowerValue::CalculatedPackCurrent(Power::from_milliwatts(1_250_000));
        input.battery_current_observed_at_ms = Some(10_000);
        input.voltage_observed_at_ms =
            Some(10_000 - RIDE_SESSION_STALE_AFTER.as_milliseconds() - 1);
        assert_eq!(project_horizon_power_flow(input).power_milliwatts, None);
        input.reported_power_fallback = Some(Power::from_milliwatts(800_000));
        input.reported_power_fallback_observed_at_ms = Some(10_000);
        let projection = project_horizon_power_flow(input);
        assert_eq!(projection.power_milliwatts, Some(800_000));
        assert_eq!(projection.power_source, Some(HorizonPowerSource::Reported));
    }

    #[test]
    fn power_direction_requires_consistent_motion_and_nonzero_power() {
        let mut input = power_flow_input();
        input.operating_state = RideOperatingState::Unknown;
        input.speed_observed_at_ms = None;
        assert_eq!(
            project_horizon_power_flow(input).state,
            HorizonPowerFlowState::UnknownDirection
        );

        input = power_flow_input();
        input.battery_current = Some(BatteryCurrent::current_in(100));
        input.power = RiderPowerValue::Reported(Power::from_milliwatts(-640_000));
        input.speed_mm_per_s = Some(0);
        assert_eq!(
            project_horizon_power_flow(input).state,
            HorizonPowerFlowState::UnknownDirection
        );
        input.speed_mm_per_s = Some(5_000);
        input.operating_state = RideOperatingState::Charging;
        assert_eq!(
            project_horizon_power_flow(input).state,
            HorizonPowerFlowState::UnknownDirection
        );

        input = power_flow_input();
        input.power = RiderPowerValue::Reported(Power::from_milliwatts(0));
        assert_eq!(
            project_horizon_power_flow(input).state,
            HorizonPowerFlowState::UnknownDirection
        );
    }

    #[test]
    fn calculated_pack_power_reports_battery_pack_domain() {
        for reported_domain in [
            PowerMeasurementDomain::Unknown,
            PowerMeasurementDomain::Motor,
            PowerMeasurementDomain::Rider,
        ] {
            let mut input = power_flow_input();
            input.power = RiderPowerValue::CalculatedPackCurrent(Power::from_milliwatts(1_250_000));
            input.power_domain = reported_domain;

            let projected = project_horizon_power_flow(input);

            assert_eq!(
                projected.power_source,
                Some(HorizonPowerSource::CalculatedPackCurrent)
            );
            assert_eq!(projected.power_domain, PowerMeasurementDomain::BatteryPack);
            assert_eq!(projected.power_milliwatts, Some(1_250_000));
        }
    }

    #[test]
    fn stale_calculated_pack_power_falls_back_and_rejects_sign_conflict() {
        let mut input = power_flow_input();
        input.power = RiderPowerValue::CalculatedPackCurrent(Power::from_milliwatts(1_250_000));
        input.power_observed_at_ms = Some(9_900);
        input.reported_power_fallback = Some(Power::from_milliwatts(-640_000));
        input.reported_power_fallback_observed_at_ms = Some(9_800);
        input.battery_current = Some(BatteryCurrent::current_out(100));
        input.battery_current_observed_at_ms = Some(4_999);
        input.voltage_observed_at_ms = Some(9_500);

        let fallback = project_horizon_power_flow(input);
        assert_eq!(fallback.power_source, Some(HorizonPowerSource::Reported));
        assert_eq!(fallback.power_milliwatts, Some(-640_000));
        assert_eq!(fallback.power_observed_at_ms, Some(9_800));
        assert_eq!(fallback.power_freshness, HorizonPowerFlowFreshness::Fresh);
        assert_eq!(fallback.current_freshness, HorizonPowerFlowFreshness::Stale);
        assert_eq!(fallback.state, HorizonPowerFlowState::UnknownDirection);
        assert_eq!(fallback.normalized_magnitude_permille, 0);

        input.battery_current_observed_at_ms = Some(9_000);
        input.voltage_observed_at_ms = Some(4_999);
        let directed = project_horizon_power_flow(input);
        assert_eq!(directed.power_source, Some(HorizonPowerSource::Reported));
        assert_eq!(directed.power_milliwatts, Some(-640_000));
        assert_eq!(directed.current_freshness, HorizonPowerFlowFreshness::Fresh);
        assert_eq!(directed.state, HorizonPowerFlowState::UnknownDirection);
        assert_eq!(directed.normalized_magnitude_permille, 0);

        input.reported_power_fallback_observed_at_ms = Some(4_999);
        let stale_fallback = project_horizon_power_flow(input);
        assert_eq!(
            stale_fallback.power_freshness,
            HorizonPowerFlowFreshness::Stale
        );
        assert_eq!(stale_fallback.power_milliwatts, None);
        assert_eq!(stale_fallback.state, HorizonPowerFlowState::Unavailable);
    }

    #[test]
    fn footpad_ridges_require_resolved_onewheel_classification() {
        assert_eq!(
            project_horizon_footpad_ridge(VehicleKind::ElectricUnicycle, None, false).mode,
            HorizonFootpadRidgeMode::Hidden
        );
        assert_eq!(
            project_horizon_footpad_ridge(VehicleKind::Onewheel, None, false).mode,
            HorizonFootpadRidgeMode::Unavailable
        );
        assert_eq!(
            project_horizon_footpad_ridge_input(HorizonFootpadRidgeInput {
                vehicle_kind: VehicleKind::Onewheel,
                footpad: None,
                contact_observed_at_ms: None,
                adc1_observed_at_ms: None,
                adc2_observed_at_ms: None,
                now_ms: 10_000,
            })
            .mode,
            HorizonFootpadRidgeMode::Unavailable,
            "identified footpad-capable vehicles must expose missing sensor data"
        );
        let pad = FootpadTelemetry {
            state: 0,
            contact_state: None,
            adc1: None,
            adc2: Some(FootpadAdcReading {
                milliunits: 1650,
                scale_max_milliunits: Some(3300),
            }),
        };
        for kind in [
            VehicleKind::Unknown,
            VehicleKind::Scooter,
            VehicleKind::ElectricUnicycle,
        ] {
            assert_eq!(
                project_horizon_footpad_ridge(kind, Some(pad), false).mode,
                HorizonFootpadRidgeMode::Hidden,
                "{kind:?} must not render a footpad surface"
            );
        }
        let ridge = project_horizon_footpad_ridge(VehicleKind::Onewheel, Some(pad), false);
        assert_eq!(ridge.mode, HorizonFootpadRidgeMode::Analog);
        assert_eq!(ridge.right_glow_permille, 500);
        let stale = project_horizon_footpad_ridge(VehicleKind::Onewheel, Some(pad), true);
        assert_eq!(stale.mode, HorizonFootpadRidgeMode::Unavailable);
        assert_eq!(stale.right_glow_permille, 0);
    }

    #[test]
    fn footpad_ridge_uses_independent_observation_times_and_trusted_normalization() {
        let pad = FootpadTelemetry {
            state: 3,
            contact_state: Some(FootpadContactState::Both),
            adc1: Some(FootpadAdcReading {
                milliunits: 0,
                scale_max_milliunits: Some(4095),
            }),
            adc2: Some(FootpadAdcReading {
                milliunits: 2048,
                scale_max_milliunits: Some(4095),
            }),
        };
        let now_ms = 10_000;
        let fresh = project_horizon_footpad_ridge_input(HorizonFootpadRidgeInput {
            vehicle_kind: VehicleKind::Onewheel,
            footpad: Some(pad),
            contact_observed_at_ms: Some(now_ms),
            adc1_observed_at_ms: Some(now_ms),
            adc2_observed_at_ms: Some(now_ms),
            now_ms,
        });
        assert_eq!(fresh.mode, HorizonFootpadRidgeMode::Analog);
        assert_eq!(
            fresh.contact_summary,
            HorizonFootpadContactSummary::BothActive
        );
        assert!(fresh.left_contact && fresh.right_contact);
        assert_eq!(fresh.left_glow_permille, 0, "valid zero must remain zero");
        assert_eq!(fresh.right_glow_permille, 500);

        let stale_left = project_horizon_footpad_ridge_input(HorizonFootpadRidgeInput {
            adc1_observed_at_ms: Some(now_ms - RIDE_SESSION_STALE_AFTER.as_milliseconds() - 1),
            ..HorizonFootpadRidgeInput {
                vehicle_kind: VehicleKind::Onewheel,
                footpad: Some(pad),
                contact_observed_at_ms: Some(now_ms),
                adc1_observed_at_ms: Some(now_ms),
                adc2_observed_at_ms: Some(now_ms),
                now_ms,
            }
        });
        assert_eq!(stale_left.mode, HorizonFootpadRidgeMode::Analog);
        assert_eq!(
            stale_left.left_glow_permille, 0,
            "stale channel loses only its own glow"
        );
        assert_eq!(stale_left.right_glow_permille, 500);
        assert!(
            stale_left.left_contact && stale_left.right_contact,
            "contact remains independent"
        );

        let stale_contact = project_horizon_footpad_ridge_input(HorizonFootpadRidgeInput {
            contact_observed_at_ms: Some(now_ms - RIDE_SESSION_STALE_AFTER.as_milliseconds() - 1),
            ..HorizonFootpadRidgeInput {
                vehicle_kind: VehicleKind::Onewheel,
                footpad: Some(pad),
                contact_observed_at_ms: Some(now_ms),
                adc1_observed_at_ms: Some(now_ms),
                adc2_observed_at_ms: Some(now_ms),
                now_ms,
            }
        });
        assert_eq!(
            stale_contact.contact_summary,
            HorizonFootpadContactSummary::Unavailable
        );
        assert!(
            !stale_contact.left_contact && !stale_contact.right_contact,
            "stale contact clears markers"
        );
        assert_eq!(
            stale_contact.right_glow_permille, 500,
            "ADC glow remains independent"
        );

        let untrusted = project_horizon_footpad_ridge_input(HorizonFootpadRidgeInput {
            vehicle_kind: VehicleKind::Onewheel,
            footpad: Some(FootpadTelemetry {
                state: 1,
                contact_state: Some(FootpadContactState::Left),
                adc1: Some(FootpadAdcReading {
                    milliunits: 1234,
                    scale_max_milliunits: None,
                }),
                adc2: Some(FootpadAdcReading {
                    milliunits: 500,
                    scale_max_milliunits: Some(0),
                }),
            }),
            contact_observed_at_ms: Some(now_ms),
            adc1_observed_at_ms: Some(now_ms),
            adc2_observed_at_ms: Some(now_ms),
            now_ms,
        });
        assert_eq!(untrusted.mode, HorizonFootpadRidgeMode::ContactOnly);
        assert_eq!(untrusted.left_glow_permille, 0);
        assert_eq!(untrusted.right_glow_permille, 0);
        assert_eq!(
            untrusted.contact_summary,
            HorizonFootpadContactSummary::LeftOnly
        );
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
        ] {
            assert_eq!(horizon_ride_mode(kind), HorizonRideMode::Drive);
        }
        assert_eq!(
            horizon_ride_mode(VehicleKind::Unknown),
            HorizonRideMode::Unavailable
        );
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
    fn rolling_efficiency_integrates_varying_power_independently_of_sample_spacing() {
        fn record_ramp(tracker: &mut RideEfficiencyTracker, times: impl IntoIterator<Item = u32>) {
            for time in times {
                tracker.record_sample(
                    u64::from(time),
                    360_000 + 72 * i64::from(time),
                    25_000 + time,
                    Some(50),
                    Some(900),
                );
            }
        }

        let mut fixed = RideEfficiencyTracker::new();
        let mut irregular = RideEfficiencyTracker::new();
        record_ramp(&mut fixed, (0..=10_000).step_by(1_000));
        let irregular_times = [0, 700, 2_300, 5_100, 6_500, 10_000];
        record_ramp(&mut irregular, irregular_times);

        // Linear ramps: mean power 720 W for 10 s = 2 Wh and mean speed
        // 30 m/s for 10 s = 300 m. Thus 6 2/3 Wh/km and 10.72896 Wh/mile.
        let measured = irregular.projection(10_000, false);
        assert_eq!(measured.status, RideEfficiencyStatus::Ready);
        assert_eq!(measured.wh_per_km_tenths, Some(67));
        assert_eq!(measured.wh_per_mile_tenths, Some(107));
        assert_eq!(measured.estimated_range_meters, Some(67_500));
        assert_eq!(fixed.projection(10_000, false), measured);

        irregular.reset();
        record_ramp(&mut irregular, irregular_times.into_iter().take(2));
        let restarted = irregular.projection(700, false);
        assert_eq!(restarted.status, RideEfficiencyStatus::Learning);
        record_ramp(&mut irregular, irregular_times.into_iter().skip(2));
        assert_eq!(irregular.projection(10_000, false), measured);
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

    #[test]
    fn refloat_ready_balancing_and_parked_follow_engagement_history() {
        let mut tracker = HorizonOperatingTracker::new();
        let ready = tracker.update(HorizonOperatingInput {
            condition: HorizonConnectionCondition::Live,
            vehicle_kind: VehicleKind::Onewheel,
            operating_state: Some(RideOperatingState::Parked),
            speed_mm_per_s: Some(0),
            is_refloat_package: true,
            footpad_active: true,
            ..HorizonOperatingInput::default()
        });
        assert_eq!(ready.label, HorizonOperatingLabel::Ready);
        assert!(!ready.pad_glow_engaged);

        let balancing = tracker.update(HorizonOperatingInput {
            condition: HorizonConnectionCondition::Live,
            vehicle_kind: VehicleKind::Onewheel,
            operating_state: Some(RideOperatingState::Riding),
            speed_mm_per_s: Some(0),
            power_milliwatts: Some(42_000),
            is_refloat_package: true,
            footpad_active: true,
            ..HorizonOperatingInput::default()
        });
        assert_eq!(balancing.label, HorizonOperatingLabel::Balancing);
        assert!(balancing.pad_glow_engaged);
        assert!(!balancing.is_moving);

        let parked = tracker.update(HorizonOperatingInput {
            condition: HorizonConnectionCondition::Live,
            vehicle_kind: VehicleKind::Onewheel,
            operating_state: Some(RideOperatingState::Parked),
            speed_mm_per_s: Some(0),
            is_refloat_package: true,
            footpad_active: false,
            ..HorizonOperatingInput::default()
        });
        assert_eq!(parked.label, HorizonOperatingLabel::Parked);
        assert!(!parked.pad_glow_engaged);
    }

    #[test]
    fn charging_full_and_interrupted_preserve_battery_and_survive_link_loss() {
        let mut tracker = HorizonOperatingTracker::new();
        let charging = tracker.update(HorizonOperatingInput {
            condition: HorizonConnectionCondition::Live,
            vehicle_kind: VehicleKind::ElectricUnicycle,
            operating_state: Some(RideOperatingState::Charging),
            charge_mode: Some(ChargeMode::Charging),
            speed_mm_per_s: Some(0),
            battery_percent: Some(68),
            ..HorizonOperatingInput::default()
        });
        assert_eq!(charging.label, HorizonOperatingLabel::Charging);
        assert!(charging.uses_charge_hero);
        assert!(charging.charge_spark_active);

        let lost = tracker.update(HorizonOperatingInput {
            condition: HorizonConnectionCondition::SignalLost,
            vehicle_kind: VehicleKind::ElectricUnicycle,
            ..HorizonOperatingInput::default()
        });
        assert!(lost.is_missing);
        assert!(lost.is_offline_desaturated);

        let ended = tracker.update(HorizonOperatingInput {
            condition: HorizonConnectionCondition::Live,
            vehicle_kind: VehicleKind::ElectricUnicycle,
            operating_state: Some(RideOperatingState::Parked),
            charge_mode: Some(ChargeMode::NotCharging),
            speed_mm_per_s: Some(0),
            battery_percent: Some(68),
            ..HorizonOperatingInput::default()
        });
        assert_eq!(ended.label, HorizonOperatingLabel::ChargingStopped);
        assert!(ended.is_restored_transition);
        assert!(!ended.uses_charge_hero);
        assert!(ended.uses_charge_panel);

        let full = tracker.update(HorizonOperatingInput {
            condition: HorizonConnectionCondition::Live,
            vehicle_kind: VehicleKind::ElectricUnicycle,
            operating_state: Some(RideOperatingState::Charging),
            charge_mode: Some(ChargeMode::Charging),
            speed_mm_per_s: Some(0),
            battery_percent: Some(100),
            ..HorizonOperatingInput::default()
        });
        assert_eq!(full.label, HorizonOperatingLabel::BatteryFull);
        assert!(full.uses_charge_hero);
        assert!(!full.charge_spark_active);
    }

    #[test]
    fn riding_power_flow_and_stopped_states_match_motion_and_power() {
        let mut tracker = HorizonOperatingTracker::new();
        assert_eq!(
            tracker
                .update(HorizonOperatingInput {
                    condition: HorizonConnectionCondition::Live,
                    vehicle_kind: VehicleKind::Eskate,
                    operating_state: Some(RideOperatingState::Riding),
                    speed_mm_per_s: Some(8_000),
                    power_milliwatts: Some(0),
                    ..HorizonOperatingInput::default()
                })
                .label,
            HorizonOperatingLabel::Coasting
        );
        assert_eq!(
            tracker
                .update(HorizonOperatingInput {
                    condition: HorizonConnectionCondition::Live,
                    vehicle_kind: VehicleKind::Eskate,
                    operating_state: Some(RideOperatingState::Riding),
                    speed_mm_per_s: Some(6_000),
                    power_milliwatts: Some(-640_000),
                    ..HorizonOperatingInput::default()
                })
                .label,
            HorizonOperatingLabel::Regen
        );
        assert_eq!(
            tracker
                .update(HorizonOperatingInput {
                    condition: HorizonConnectionCondition::Live,
                    vehicle_kind: VehicleKind::Eskate,
                    operating_state: Some(RideOperatingState::Standing),
                    speed_mm_per_s: Some(0),
                    power_milliwatts: Some(18_000),
                    ..HorizonOperatingInput::default()
                })
                .label,
            HorizonOperatingLabel::IdleDraw
        );
    }

    #[test]
    fn standing_at_zero_speed_projects_stopped_for_balance_and_drive() {
        for vehicle_kind in [VehicleKind::Onewheel, VehicleKind::Eskate] {
            let mut tracker = HorizonOperatingTracker::new();
            let projection = tracker.update(HorizonOperatingInput {
                condition: HorizonConnectionCondition::Live,
                vehicle_kind,
                operating_state: Some(RideOperatingState::Standing),
                speed_mm_per_s: Some(0),
                ..HorizonOperatingInput::default()
            });
            assert_eq!(
                projection.label,
                HorizonOperatingLabel::Stopped,
                "{vehicle_kind:?}: zero speed alone leaves engagement unknown"
            );
            assert!(!projection.pad_glow_engaged);
            assert!(!projection.is_moving);
        }
    }

    #[test]
    fn data_stale_reports_a_single_restored_transition() {
        let mut tracker = HorizonOperatingTracker::new();
        let stale = tracker.update(HorizonOperatingInput {
            condition: HorizonConnectionCondition::DataStale,
            ..HorizonOperatingInput::default()
        });
        assert_eq!(stale.label, HorizonOperatingLabel::DataStale);
        assert!(stale.is_missing);
        assert!(!stale.is_restored_transition);

        let live = HorizonOperatingInput {
            condition: HorizonConnectionCondition::Live,
            vehicle_kind: VehicleKind::Eskate,
            operating_state: Some(RideOperatingState::Riding),
            speed_mm_per_s: Some(5_000),
            power_milliwatts: Some(120_000),
            ..HorizonOperatingInput::default()
        };
        let restored = tracker.update(live);
        assert!(restored.is_restored_transition);
        assert_eq!(restored.label, HorizonOperatingLabel::Riding);

        assert!(!tracker.update(live).is_restored_transition);
    }

    #[test]
    fn initial_connecting_and_waiting_for_data_is_not_a_restored_transition() {
        let mut tracker = HorizonOperatingTracker::new();
        let connecting = tracker.update(HorizonOperatingInput {
            condition: HorizonConnectionCondition::Connecting,
            ..HorizonOperatingInput::default()
        });
        assert!(!connecting.is_restored_transition);

        let waiting = tracker.update(HorizonOperatingInput {
            condition: HorizonConnectionCondition::WaitingForData,
            ..HorizonOperatingInput::default()
        });
        assert_eq!(waiting.label, HorizonOperatingLabel::WaitingForData);
        assert!(!waiting.is_restored_transition);

        let live = HorizonOperatingInput {
            condition: HorizonConnectionCondition::Live,
            vehicle_kind: VehicleKind::Eskate,
            operating_state: Some(RideOperatingState::Riding),
            speed_mm_per_s: Some(5_000),
            power_milliwatts: Some(120_000),
            ..HorizonOperatingInput::default()
        };
        assert!(!tracker.update(live).is_restored_transition);

        // WaitingForData after a real link drop still reports restoration on recovery.
        let _ = tracker.update(HorizonOperatingInput {
            condition: HorizonConnectionCondition::SignalLost,
            ..HorizonOperatingInput::default()
        });
        let _ = tracker.update(HorizonOperatingInput {
            condition: HorizonConnectionCondition::WaitingForData,
            ..HorizonOperatingInput::default()
        });
        assert!(tracker.update(live).is_restored_transition);
    }

    #[test]
    fn unknown_refloat_resolves_to_balance_and_footpad_alone_stays_unknown() {
        assert_eq!(
            resolve_horizon_vehicle_kind(VehicleKind::Unknown, true, false),
            VehicleKind::Onewheel
        );
        assert_eq!(
            resolve_horizon_vehicle_kind(VehicleKind::Unknown, false, true),
            VehicleKind::Unknown
        );
        assert_eq!(
            resolve_horizon_vehicle_kind(VehicleKind::Ebike, true, true),
            VehicleKind::Ebike
        );
        let mut tracker = HorizonOperatingTracker::new();
        assert_eq!(
            tracker
                .update(HorizonOperatingInput {
                    condition: HorizonConnectionCondition::Live,
                    vehicle_kind: VehicleKind::Unknown,
                    operating_state: Some(RideOperatingState::Riding),
                    speed_mm_per_s: Some(0),
                    is_refloat_package: true,
                    ..HorizonOperatingInput::default()
                })
                .label,
            HorizonOperatingLabel::Balancing
        );

        let mut unknown_tracker = HorizonOperatingTracker::new();
        let parked = unknown_tracker.update(HorizonOperatingInput {
            condition: HorizonConnectionCondition::Live,
            vehicle_kind: VehicleKind::Unknown,
            operating_state: Some(RideOperatingState::Parked),
            speed_mm_per_s: Some(0),
            is_refloat_package: false,
            footpad_active: true,
            ..HorizonOperatingInput::default()
        });
        assert_eq!(parked.label, HorizonOperatingLabel::Parked);
        assert!(!parked.pad_glow_engaged);

        let stationary_riding = unknown_tracker.update(HorizonOperatingInput {
            condition: HorizonConnectionCondition::Live,
            vehicle_kind: VehicleKind::Unknown,
            operating_state: Some(RideOperatingState::Riding),
            speed_mm_per_s: Some(0),
            is_refloat_package: false,
            footpad_active: true,
            ..HorizonOperatingInput::default()
        });
        assert_eq!(stationary_riding.label, HorizonOperatingLabel::Stopped);
        assert!(!stationary_riding.pad_glow_engaged);
    }

    #[test]
    fn only_a_refloat_onewheel_can_be_ready_and_history_follows_identity() {
        let mut tracker = HorizonOperatingTracker::new();
        let parked = HorizonOperatingInput {
            condition: HorizonConnectionCondition::Live,
            vehicle_kind: VehicleKind::Onewheel,
            operating_state: Some(RideOperatingState::Parked),
            speed_mm_per_s: Some(0),
            is_refloat_package: true,
            ..HorizonOperatingInput::default()
        };
        let offline = HorizonOperatingInput {
            condition: HorizonConnectionCondition::SignalLost,
            ..HorizonOperatingInput::default()
        };
        for vehicle_kind in [
            VehicleKind::Eskate,
            VehicleKind::Scooter,
            VehicleKind::Ebike,
            VehicleKind::Emoto,
            VehicleKind::ElectricUnicycle,
        ] {
            let _ = tracker.update(HorizonOperatingInput {
                operating_state: Some(RideOperatingState::Charging),
                ..parked
            });
            let _ = tracker.update(offline);
            let replacement = tracker.update(HorizonOperatingInput {
                vehicle_kind,
                footpad_active: true,
                ..parked
            });
            assert_eq!(
                replacement.label,
                HorizonOperatingLabel::Parked,
                "{vehicle_kind:?}"
            );
            assert!(!replacement.is_restored_transition);
            assert!(!replacement.pad_glow_engaged);
        }
        let _ = tracker.update(HorizonOperatingInput {
            vehicle_kind: VehicleKind::Unknown,
            operating_state: Some(RideOperatingState::Riding),
            ..parked
        });
        let _ = tracker.update(offline);
        let recovered = tracker.update(parked);
        assert_eq!(recovered.label, HorizonOperatingLabel::Parked);
        assert!(recovered.is_restored_transition);
        let plain = tracker.update(HorizonOperatingInput {
            is_refloat_package: false,
            ..parked
        });
        assert_eq!(plain.label, HorizonOperatingLabel::Parked);
        assert_eq!(tracker.update(parked).label, HorizonOperatingLabel::Ready);
    }

    #[test]
    fn ride_layout_covers_all_vehicle_kinds_refloat_and_availability_independence() {
        let base = HorizonRideLayoutInput {
            connection_generation: 7,
            vehicle_kind: VehicleKind::Unknown,
            is_refloat_package: false,
            speed_available: true,
            battery_available: true,
            headroom_available: true,
            power_available: true,
            footpad_available: true,
            acceleration_guidance: Some(crate::RiderAccelerationGuidance::ReduceAcceleration),
        };

        // Footpad-only Unknown stays Unavailable and gates balance/drive instruments off.
        let unknown = resolve_horizon_ride_layout(base);
        assert_eq!(
            unknown,
            HorizonRideLayoutProjection {
                connection_generation: 7,
                resolved_vehicle_kind: VehicleKind::Unknown,
                mode: HorizonRideMode::Unavailable,
                speed_available: true,
                battery_available: true,
                shows_headroom: false,
                shows_power_flow: false,
                shows_footpad: false,
                allows_headroom_warnings: false,
                shows_efficiency_and_range: false,
                shows_trip: true,
                headroom_available: false,
                power_available: false,
                footpad_available: false,
                acceleration_guidance: crate::RiderAccelerationGuidance::NoWarning,
            }
        );

        // Unknown -> Scooter on the same connection generation switches to Drive cleanly.
        let scooter = resolve_horizon_ride_layout(HorizonRideLayoutInput {
            vehicle_kind: VehicleKind::Scooter,
            ..base
        });
        assert_eq!(scooter.connection_generation, 7);
        assert_eq!(scooter.resolved_vehicle_kind, VehicleKind::Scooter);
        assert_eq!(scooter.mode, HorizonRideMode::Drive);
        assert_eq!(
            scooter.acceleration_guidance,
            crate::RiderAccelerationGuidance::NoWarning
        );
        assert!(!scooter.shows_headroom);
        assert!(!scooter.allows_headroom_warnings);
        assert!(scooter.shows_power_flow);
        assert!(!scooter.shows_footpad);
        assert!(scooter.shows_efficiency_and_range);
        assert!(scooter.shows_trip);
        assert!(!scooter.headroom_available);
        assert!(scooter.power_available);
        assert!(!scooter.footpad_available);

        // Unknown with Refloat promotes to Onewheel Balance layout.
        let refloat = resolve_horizon_ride_layout(HorizonRideLayoutInput {
            is_refloat_package: true,
            ..base
        });
        assert_eq!(refloat.resolved_vehicle_kind, VehicleKind::Onewheel);
        assert_eq!(refloat.mode, HorizonRideMode::Balance);
        assert_eq!(
            refloat.acceleration_guidance,
            crate::RiderAccelerationGuidance::ReduceAcceleration
        );
        assert!(refloat.shows_headroom);
        assert!(refloat.allows_headroom_warnings);
        assert!(!refloat.shows_power_flow);
        assert!(refloat.shows_footpad);
        assert!(refloat.shows_efficiency_and_range);
        assert!(refloat.shows_trip);
        assert!(refloat.headroom_available);
        assert!(!refloat.power_available);
        assert!(refloat.footpad_available);
    }

    #[test]
    fn ride_layout_covers_all_six_vehicle_kinds_with_independent_availability() {
        let base = HorizonRideLayoutInput {
            connection_generation: 7,
            vehicle_kind: VehicleKind::Unknown,
            is_refloat_package: false,
            speed_available: true,
            battery_available: true,
            headroom_available: false,
            power_available: true,
            footpad_available: true,
            acceleration_guidance: Some(crate::RiderAccelerationGuidance::ReduceAcceleration),
        };
        // All six concrete vehicle kinds match expected modes and instrument gates.
        for (kind, mode, shows_headroom, shows_power_flow, shows_footpad) in [
            (
                VehicleKind::Onewheel,
                HorizonRideMode::Balance,
                true,
                false,
                true,
            ),
            (
                VehicleKind::ElectricUnicycle,
                HorizonRideMode::Balance,
                true,
                false,
                false,
            ),
            (
                VehicleKind::Eskate,
                HorizonRideMode::Drive,
                false,
                true,
                false,
            ),
            (
                VehicleKind::Scooter,
                HorizonRideMode::Drive,
                false,
                true,
                false,
            ),
            (
                VehicleKind::Ebike,
                HorizonRideMode::Drive,
                false,
                true,
                false,
            ),
            (
                VehicleKind::Emoto,
                HorizonRideMode::Drive,
                false,
                true,
                false,
            ),
        ] {
            let layout = resolve_horizon_ride_layout(HorizonRideLayoutInput {
                vehicle_kind: kind,
                headroom_available: false,
                ..base
            });
            assert_eq!(layout.resolved_vehicle_kind, kind);
            assert_eq!(layout.mode, mode);
            assert_eq!(layout.shows_headroom, shows_headroom);
            assert_eq!(layout.allows_headroom_warnings, shows_headroom);
            assert_eq!(layout.shows_power_flow, shows_power_flow);
            assert_eq!(layout.shows_footpad, shows_footpad);
            assert!(layout.shows_efficiency_and_range);
            assert!(layout.shows_trip);
            // Speed and battery remain available independently of headroom.
            assert!(layout.speed_available);
            assert!(layout.battery_available);
            assert!(!layout.headroom_available);
            assert_eq!(
                layout.acceleration_guidance,
                crate::RiderAccelerationGuidance::NoWarning
            );
            assert_eq!(layout.power_available, shows_power_flow);
            assert_eq!(layout.footpad_available, shows_footpad);
        }
    }

    #[test]
    fn connection_state_resolves_every_variant() {
        assert_eq!(
            resolve_horizon_connection_condition(HorizonConnectionState::Demo { is_lost: true }),
            HorizonConnectionCondition::SignalLost
        );
        assert_eq!(
            resolve_horizon_connection_condition(HorizonConnectionState::Demo { is_lost: false }),
            HorizonConnectionCondition::Live
        );
        assert_eq!(
            resolve_horizon_connection_condition(HorizonConnectionState::Connecting),
            HorizonConnectionCondition::Connecting
        );
        assert_eq!(
            resolve_horizon_connection_condition(HorizonConnectionState::Reconnecting),
            HorizonConnectionCondition::Reconnecting
        );
        assert_eq!(
            resolve_horizon_connection_condition(HorizonConnectionState::Disconnected),
            HorizonConnectionCondition::SignalLost
        );
        assert_eq!(
            resolve_horizon_connection_condition(HorizonConnectionState::WaitingForData),
            HorizonConnectionCondition::WaitingForData
        );
        assert_eq!(
            resolve_horizon_connection_condition(HorizonConnectionState::VerifiedTelemetry {
                is_stale: true
            }),
            HorizonConnectionCondition::DataStale
        );
        assert_eq!(
            resolve_horizon_connection_condition(HorizonConnectionState::VerifiedTelemetry {
                is_stale: false
            }),
            HorizonConnectionCondition::Live
        );
    }

    #[test]
    fn margin_severity_covers_all_variants_and_exact_alarm_boundaries() {
        let base = HorizonMarginInput {
            headroom_permille: Some(500),
            alarm_threshold_permille: 200,
            trend: HeadroomTrend::Steady,
            is_stale: false,
            has_active_warning: false,
        };
        assert_eq!(
            resolve_horizon_margin_severity(base),
            HorizonMarginSeverity::Healthy
        );
        assert_eq!(
            resolve_horizon_margin_severity(HorizonMarginInput {
                headroom_permille: Some(321),
                ..base
            }),
            HorizonMarginSeverity::Healthy
        );
        assert_eq!(
            resolve_horizon_margin_severity(HorizonMarginInput {
                headroom_permille: Some(320),
                ..base
            }),
            HorizonMarginSeverity::Caution
        );
        assert_eq!(
            resolve_horizon_margin_severity(HorizonMarginInput {
                headroom_permille: Some(201),
                ..base
            }),
            HorizonMarginSeverity::Caution
        );
        assert_eq!(
            resolve_horizon_margin_severity(HorizonMarginInput {
                headroom_permille: Some(200),
                ..base
            }),
            HorizonMarginSeverity::Alarm
        );
        assert_eq!(
            resolve_horizon_margin_severity(HorizonMarginInput {
                headroom_permille: Some(800),
                trend: HeadroomTrend::Dipping,
                ..base
            }),
            HorizonMarginSeverity::Caution
        );
        assert_eq!(
            resolve_horizon_margin_severity(HorizonMarginInput {
                headroom_permille: None,
                trend: HeadroomTrend::Dipping,
                ..base
            }),
            HorizonMarginSeverity::Unavailable
        );
        assert_eq!(
            resolve_horizon_margin_severity(HorizonMarginInput {
                headroom_permille: Some(1_000),
                has_active_warning: true,
                ..base
            }),
            HorizonMarginSeverity::Alarm
        );
        assert_eq!(
            resolve_horizon_margin_severity(HorizonMarginInput {
                headroom_permille: None,
                has_active_warning: true,
                ..base
            }),
            HorizonMarginSeverity::Alarm
        );
        assert_eq!(
            resolve_horizon_margin_severity(HorizonMarginInput {
                headroom_permille: Some(100),
                has_active_warning: true,
                is_stale: true,
                ..base
            }),
            HorizonMarginSeverity::Stale
        );
    }

    #[test]
    fn wrist_margin_wear_and_evaluated_alarm_bands() {
        // Wear fixed <10% / <15% / <25% bands + perimeter ring below 15%.
        let wear = HorizonWristMarginPolicy::WearBands;
        assert_eq!(
            resolve_horizon_wrist_margin(Some(99), false, wear),
            HorizonWristMarginProjection {
                severity: HorizonMarginSeverity::Alarm,
                shows_warning_ring: true
            }
        );
        assert_eq!(
            resolve_horizon_wrist_margin(Some(100), false, wear),
            HorizonWristMarginProjection {
                severity: HorizonMarginSeverity::Caution,
                shows_warning_ring: true
            }
        );
        assert_eq!(
            resolve_horizon_wrist_margin(Some(149), false, wear),
            HorizonWristMarginProjection {
                severity: HorizonMarginSeverity::Caution,
                shows_warning_ring: true
            }
        );
        assert_eq!(
            resolve_horizon_wrist_margin(Some(150), false, wear),
            HorizonWristMarginProjection {
                severity: HorizonMarginSeverity::Caution,
                shows_warning_ring: false
            }
        );
        assert_eq!(
            resolve_horizon_wrist_margin(Some(249), false, wear),
            HorizonWristMarginProjection {
                severity: HorizonMarginSeverity::Caution,
                shows_warning_ring: false
            }
        );
        assert_eq!(
            resolve_horizon_wrist_margin(Some(250), false, wear),
            HorizonWristMarginProjection {
                severity: HorizonMarginSeverity::Healthy,
                shows_warning_ring: false
            }
        );
        assert_eq!(
            resolve_horizon_wrist_margin(None, false, wear),
            HorizonWristMarginProjection {
                severity: HorizonMarginSeverity::Unavailable,
                shows_warning_ring: false
            }
        );
        assert_eq!(
            resolve_horizon_wrist_margin(Some(50), true, wear),
            HorizonWristMarginProjection {
                severity: HorizonMarginSeverity::Stale,
                shows_warning_ring: false
            }
        );

        // Watch evaluated alarm threshold uses inclusive alarm and alarm + 120 boundaries.
        let evaluated = HorizonWristMarginPolicy::EvaluatedAlarm {
            alarm_threshold_permille: 200,
        };
        assert_eq!(
            resolve_horizon_wrist_margin(Some(200), false, evaluated).severity,
            HorizonMarginSeverity::Alarm
        );
        assert_eq!(
            resolve_horizon_wrist_margin(Some(320), false, evaluated).severity,
            HorizonMarginSeverity::Caution
        );
        assert_eq!(
            resolve_horizon_wrist_margin(Some(321), false, evaluated).severity,
            HorizonMarginSeverity::Healthy
        );
    }

    #[test]
    fn wrist_margin_legacy_duty_limit_bands() {
        // Watch legacy duty-limit fallback floors at <10% critical and <15% caution.
        let legacy_default = HorizonWristMarginPolicy::LegacyDutyLimit {
            alarm_limit_percent: None,
        };
        assert_eq!(
            resolve_horizon_wrist_margin(Some(99), false, legacy_default).severity,
            HorizonMarginSeverity::Alarm
        );
        assert_eq!(
            resolve_horizon_wrist_margin(Some(100), false, legacy_default).severity,
            HorizonMarginSeverity::Caution
        );
        assert_eq!(
            resolve_horizon_wrist_margin(Some(149), false, legacy_default).severity,
            HorizonMarginSeverity::Caution
        );
        assert_eq!(
            resolve_horizon_wrist_margin(Some(150), false, legacy_default).severity,
            HorizonMarginSeverity::Healthy
        );
        let legacy_eighty = HorizonWristMarginPolicy::LegacyDutyLimit {
            alarm_limit_percent: Some(80),
        };
        assert_eq!(
            resolve_horizon_wrist_margin(Some(199), false, legacy_eighty).severity,
            HorizonMarginSeverity::Alarm
        );
        assert_eq!(
            resolve_horizon_wrist_margin(Some(200), false, legacy_eighty).severity,
            HorizonMarginSeverity::Caution
        );
        assert_eq!(
            resolve_horizon_wrist_margin(Some(249), false, legacy_eighty).severity,
            HorizonMarginSeverity::Caution
        );
        assert_eq!(
            resolve_horizon_wrist_margin(Some(250), false, legacy_eighty).severity,
            HorizonMarginSeverity::Healthy
        );
    }

    #[test]
    fn range_learning_enforces_freshness_and_percent_bounds() {
        let now = 60_000_u64;
        let fresh_battery = HorizonBatteryReading {
            percent: 0,
            observed_at_ms: Some(now - 2_000),
        };
        let base_learning = HorizonRangeLearningInput {
            is_live: true,
            is_stale: false,
            operating_state: Some(RideOperatingState::Riding),
            charge_mode: Some(ChargeMode::NotCharging),
            pack_capacity_wh: Some(900),
            battery_reported: Some(fresh_battery),
            battery_estimated: None,
            now_ms: now,
        };
        assert!(is_range_learning_eligible(base_learning));
        assert!(is_range_learning_eligible(HorizonRangeLearningInput {
            battery_reported: Some(HorizonBatteryReading {
                percent: 100,
                observed_at_ms: Some(now),
            }),
            ..base_learning
        }));
        assert!(!is_range_learning_eligible(HorizonRangeLearningInput {
            battery_reported: Some(HorizonBatteryReading {
                percent: 101,
                observed_at_ms: Some(now),
            }),
            ..base_learning
        }));
        assert!(is_range_learning_eligible(HorizonRangeLearningInput {
            battery_reported: Some(HorizonBatteryReading {
                percent: 50,
                observed_at_ms: Some(now - 2_001),
            }),
            battery_estimated: Some(HorizonBatteryReading {
                percent: 50,
                observed_at_ms: Some(now),
            }),
            ..base_learning
        }));
        assert!(is_range_learning_eligible(HorizonRangeLearningInput {
            battery_reported: Some(HorizonBatteryReading {
                percent: 50,
                observed_at_ms: None,
            }),
            battery_estimated: Some(HorizonBatteryReading {
                percent: 50,
                observed_at_ms: Some(now),
            }),
            ..base_learning
        }));
        assert!(is_range_learning_eligible(HorizonRangeLearningInput {
            battery_reported: Some(HorizonBatteryReading {
                percent: 101,
                observed_at_ms: Some(now),
            }),
            battery_estimated: Some(HorizonBatteryReading {
                percent: 50,
                observed_at_ms: Some(now),
            }),
            ..base_learning
        }));
        assert!(is_range_learning_eligible(HorizonRangeLearningInput {
            battery_reported: Some(HorizonBatteryReading {
                percent: 50,
                observed_at_ms: Some(now + 1),
            }),
            battery_estimated: Some(HorizonBatteryReading {
                percent: 50,
                observed_at_ms: Some(now),
            }),
            ..base_learning
        }));
        assert!(is_range_learning_eligible(HorizonRangeLearningInput {
            battery_reported: None,
            battery_estimated: Some(HorizonBatteryReading {
                percent: 50,
                observed_at_ms: Some(now),
            }),
            ..base_learning
        }));
        assert!(!is_range_learning_eligible(HorizonRangeLearningInput {
            battery_reported: Some(HorizonBatteryReading {
                percent: 50,
                observed_at_ms: Some(now - 2_001),
            }),
            battery_estimated: Some(HorizonBatteryReading {
                percent: 50,
                observed_at_ms: Some(now - 2_001),
            }),
            ..base_learning
        }));
        assert!(!is_range_learning_eligible(HorizonRangeLearningInput {
            battery_reported: Some(HorizonBatteryReading {
                percent: 50,
                observed_at_ms: Some(now + 1),
            }),
            ..base_learning
        }));
        assert!(!is_range_learning_eligible(HorizonRangeLearningInput {
            pack_capacity_wh: Some(0),
            ..base_learning
        }));
        assert!(!is_range_learning_eligible(HorizonRangeLearningInput {
            operating_state: Some(RideOperatingState::Charging),
            ..base_learning
        }));
        assert!(!is_range_learning_eligible(HorizonRangeLearningInput {
            charge_mode: Some(ChargeMode::Charging),
            ..base_learning
        }));
    }

    #[test]
    fn range_slot_decision_enforces_thermal_and_preference_overrides() {
        let now = 60_000_u64;
        let base_learning = HorizonRangeLearningInput {
            is_live: true,
            is_stale: false,
            operating_state: Some(RideOperatingState::Riding),
            charge_mode: Some(ChargeMode::NotCharging),
            pack_capacity_wh: Some(900),
            battery_reported: Some(HorizonBatteryReading {
                percent: 0,
                observed_at_ms: Some(now - 2_000),
            }),
            battery_estimated: None,
            now_ms: now,
        };
        let base_slot = HorizonRangeSlotInput {
            show_estimated_range: true,
            warning: None,
            learning: base_learning,
            efficiency_status: Some(RideEfficiencyStatus::Ready),
            estimated_range_meters: Some(18_500),
        };
        assert_eq!(
            resolve_horizon_range_slot_decision(base_slot),
            HorizonRangeSlotDecision::ShowRange
        );
        assert_eq!(
            resolve_horizon_range_slot_decision(HorizonRangeSlotInput {
                efficiency_status: Some(RideEfficiencyStatus::Learning),
                estimated_range_meters: Some(12_000),
                ..base_slot
            }),
            HorizonRangeSlotDecision::LearningEligible
        );
        assert_eq!(
            resolve_horizon_range_slot_decision(HorizonRangeSlotInput {
                efficiency_status: Some(RideEfficiencyStatus::Learning),
                estimated_range_meters: None,
                ..base_slot
            }),
            HorizonRangeSlotDecision::LearningEligible
        );
        for efficiency_status in [None, Some(RideEfficiencyStatus::Ready)] {
            assert_eq!(
                resolve_horizon_range_slot_decision(HorizonRangeSlotInput {
                    efficiency_status,
                    estimated_range_meters: None,
                    ..base_slot
                }),
                HorizonRangeSlotDecision::Unavailable
            );
        }
        assert_eq!(
            resolve_horizon_range_slot_decision(HorizonRangeSlotInput {
                efficiency_status: Some(RideEfficiencyStatus::Recovering),
                estimated_range_meters: None,
                ..base_slot
            }),
            HorizonRangeSlotDecision::Unavailable
        );
        assert_eq!(
            resolve_horizon_range_slot_decision(HorizonRangeSlotInput {
                show_estimated_range: false,
                ..base_slot
            }),
            HorizonRangeSlotDecision::Unavailable
        );
        assert_eq!(
            resolve_horizon_range_slot_decision(HorizonRangeSlotInput {
                learning: HorizonRangeLearningInput {
                    is_stale: true,
                    ..base_learning
                },
                warning: Some(RideWarning::MosfetTemperature),
                ..base_slot
            }),
            HorizonRangeSlotDecision::Unavailable
        );
    }

    #[test]
    fn footpad_stop_is_hidden_when_parked_or_charging_without_motion() {
        for state in [RideOperatingState::Parked, RideOperatingState::Charging] {
            for speed in [None, Some(0), Some(-1), Some(1), Some(499)] {
                assert!(!horizon_ride_shows_footpad_stop(
                    state,
                    speed.map(Speed::from_millimetres_per_second),
                ));
            }
            for speed in [-5_000, -500, 500, 5_000] {
                assert!(horizon_ride_shows_footpad_stop(
                    state,
                    Some(Speed::from_millimetres_per_second(speed)),
                ));
            }
        }
        for state in [
            RideOperatingState::Riding,
            RideOperatingState::Standing,
            RideOperatingState::Unknown,
        ] {
            assert!(horizon_ride_shows_footpad_stop(
                state,
                Some(Speed::from_millimetres_per_second(0)),
            ));
            assert!(horizon_ride_shows_footpad_stop(state, None));
        }
    }

    #[test]
    fn range_slot_decision_hides_only_for_thermal_warnings() {
        let now = 60_000_u64;
        let base_slot = HorizonRangeSlotInput {
            show_estimated_range: true,
            warning: None,
            learning: HorizonRangeLearningInput {
                is_live: true,
                is_stale: false,
                operating_state: Some(RideOperatingState::Riding),
                charge_mode: Some(ChargeMode::NotCharging),
                pack_capacity_wh: Some(900),
                battery_reported: Some(HorizonBatteryReading {
                    percent: 0,
                    observed_at_ms: Some(now - 2_000),
                }),
                battery_estimated: None,
                now_ms: now,
            },
            efficiency_status: Some(RideEfficiencyStatus::Ready),
            estimated_range_meters: Some(18_500),
        };

        for thermal in [
            RideWarning::MosfetTemperature,
            RideWarning::MotorTemperature,
            RideWarning::TemperaturePushback,
        ] {
            assert!(is_thermal_ride_warning(thermal));
            assert_eq!(
                resolve_horizon_range_slot_decision(HorizonRangeSlotInput {
                    warning: Some(thermal),
                    ..base_slot
                }),
                HorizonRangeSlotDecision::HideForThermalWarning
            );
        }

        for unrelated in [
            RideWarning::None,
            RideWarning::LowVoltage,
            RideWarning::HighVoltage,
            RideWarning::Current,
            RideWarning::DutyPushback,
            RideWarning::SpeedPushback,
            RideWarning::Wheelslip,
            RideWarning::Sensors,
            RideWarning::LowBattery,
            RideWarning::Error,
            RideWarning::BmsConnection,
            RideWarning::Unknown,
        ] {
            assert!(!is_thermal_ride_warning(unrelated));
            assert_eq!(
                resolve_horizon_range_slot_decision(HorizonRangeSlotInput {
                    warning: Some(unrelated),
                    ..base_slot
                }),
                HorizonRangeSlotDecision::ShowRange
            );
        }
    }
}
