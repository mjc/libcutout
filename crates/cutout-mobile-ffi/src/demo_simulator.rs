//! `UniFFI` bindings for the deterministic isolated Demo Mode telemetry simulator.

use std::sync::{Mutex, PoisonError};

use cutout_core::{
    DemoTelemetryFrame, DemoTelemetrySimulator, DemoVehicleProfile, sample_demo_telemetry,
};

use crate::{MobileHeadroomTraceProjectionDto, MobileRideSessionPeaksDto, MobileVehicleKindDto};

/// Vehicle preset simulated in isolated Demo Mode.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, uniffi::Enum)]
pub enum MobileDemoVehicleProfileDto {
    /// High-voltage 134V trail electric unicycle with PWM headroom telemetry.
    #[default]
    ElectricUnicycle,
    /// VESC self-balancing single-wheel board with PWM headroom telemetry.
    VescBalanceBoard,
    /// Electric skateboard without PWM headroom readback.
    ElectricSkateboard,
    /// Electric scooter with VESC controller limits and duty readback.
    ElectricScooter,
    /// Electric bicycle with read-only ride telemetry and zero controller settings.
    ElectricBike,
    /// Electric motorcycle with VESC drivetrain and controller limits.
    ElectricMotorcycle,
}

impl From<MobileDemoVehicleProfileDto> for DemoVehicleProfile {
    fn from(value: MobileDemoVehicleProfileDto) -> Self {
        match value {
            MobileDemoVehicleProfileDto::ElectricUnicycle => Self::ElectricUnicycle,
            MobileDemoVehicleProfileDto::VescBalanceBoard => Self::VescBalanceBoard,
            MobileDemoVehicleProfileDto::ElectricSkateboard => Self::ElectricSkateboard,
            MobileDemoVehicleProfileDto::ElectricScooter => Self::ElectricScooter,
            MobileDemoVehicleProfileDto::ElectricBike => Self::ElectricBike,
            MobileDemoVehicleProfileDto::ElectricMotorcycle => Self::ElectricMotorcycle,
        }
    }
}

impl From<DemoVehicleProfile> for MobileDemoVehicleProfileDto {
    fn from(value: DemoVehicleProfile) -> Self {
        match value {
            DemoVehicleProfile::ElectricUnicycle => Self::ElectricUnicycle,
            DemoVehicleProfile::VescBalanceBoard => Self::VescBalanceBoard,
            DemoVehicleProfile::ElectricSkateboard => Self::ElectricSkateboard,
            DemoVehicleProfile::ElectricScooter => Self::ElectricScooter,
            DemoVehicleProfile::ElectricBike => Self::ElectricBike,
            DemoVehicleProfile::ElectricMotorcycle => Self::ElectricMotorcycle,
        }
    }
}

/// One deterministic telemetry frame produced by [`mobile_sample_demo_telemetry`] or
/// [`MobileDemoTelemetrySimulator::step`].
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileDemoTelemetryFrameDto {
    /// Active demo vehicle profile.
    pub profile: MobileDemoVehicleProfileDto,
    /// Human-readable demo vehicle name.
    pub display_name: String,
    /// Physical vehicle category.
    pub vehicle_kind: MobileVehicleKindDto,
    /// Simulation elapsed timestamp in milliseconds.
    pub elapsed_ms: u64,
    /// Simulated speed in millimetres per second.
    pub speed_mm_per_s: i32,
    /// Simulated PWM / duty usage in permille (`0..=1_000`), or `None` for E-Skate.
    pub pwm_permille: Option<u16>,
    /// Simulated battery percentage (`0..=100`).
    pub battery_percent: u8,
    /// Simulated pack voltage in millivolts.
    pub voltage_millivolts: u32,
    /// Simulated battery current in milliamps (positive = discharge).
    pub battery_current_milliamps: i32,
    /// Simulated motor phase current in milliamps, when available.
    pub motor_current_milliamps: Option<i32>,
    /// Simulated electrical power in milliwatts.
    pub power_milliwatts: i32,
    /// Simulated hottest vehicle temperature in millicelsius.
    pub temperature_millicelsius: i32,
    /// Simulated pitch angle in millidegrees, when applicable to the vehicle class.
    pub pitch_millidegrees: Option<i32>,
    /// Simulated roll angle in millidegrees, when applicable to the vehicle class.
    pub roll_millidegrees: Option<i32>,
    /// Monotonically increasing trip distance in millimetres.
    pub trip_distance_mm: u64,
    /// Cumulative odometer distance in millimetres.
    pub odometer_mm: u64,
    /// Simulated WGS84 latitude scaled by `1e7`.
    pub latitude_e7: i32,
    /// Simulated WGS84 longitude scaled by `1e7`.
    pub longitude_e7: i32,
    /// `true` during deterministic high-load acceleration pushes where PWM >= 820 permille.
    pub warning_active: bool,
    /// Rider-facing guidance message when `warning_active` is `true`.
    pub warning_message: Option<String>,
    /// Always `true` so callers can enforce demo isolation from real garage/ride storage.
    pub is_demo_isolated: bool,
}

impl From<DemoTelemetryFrame> for MobileDemoTelemetryFrameDto {
    fn from(value: DemoTelemetryFrame) -> Self {
        Self {
            profile: value.profile.into(),
            display_name: value.display_name,
            vehicle_kind: value.vehicle_kind.into(),
            elapsed_ms: value.elapsed_ms,
            speed_mm_per_s: value.speed_mm_per_s,
            pwm_permille: value.pwm_permille,
            battery_percent: value.battery_percent,
            voltage_millivolts: value.voltage_millivolts,
            battery_current_milliamps: value.battery_current_milliamps,
            motor_current_milliamps: value.motor_current_milliamps,
            power_milliwatts: value.power_milliwatts,
            temperature_millicelsius: value.temperature_millicelsius,
            pitch_millidegrees: value.pitch_millidegrees,
            roll_millidegrees: value.roll_millidegrees,
            trip_distance_mm: value.trip_distance_mm,
            odometer_mm: value.odometer_mm,
            latitude_e7: value.latitude_e7,
            longitude_e7: value.longitude_e7,
            warning_active: value.warning_active,
            warning_message: value.warning_message,
            is_demo_isolated: value.is_demo_isolated,
        }
    }
}

/// Samples a deterministic telemetry frame for `profile` at `elapsed_ms` without simulator state.
#[uniffi::export]
#[must_use]
pub fn mobile_sample_demo_telemetry(
    profile: MobileDemoVehicleProfileDto,
    elapsed_ms: u64,
) -> MobileDemoTelemetryFrameDto {
    sample_demo_telemetry(profile.into(), elapsed_ms).into()
}

/// Stateful `UniFFI` Demo Mode telemetry simulator with rolling headroom trace, session peaks,
/// and injectable telemetry dropouts.
#[derive(Debug, uniffi::Object)]
pub struct MobileDemoTelemetrySimulator {
    inner: Mutex<DemoTelemetrySimulator>,
}

#[uniffi::export]
impl MobileDemoTelemetrySimulator {
    /// Creates a new isolated demo telemetry simulator for `profile`.
    #[uniffi::constructor]
    #[must_use]
    pub fn new(profile: MobileDemoVehicleProfileDto) -> Self {
        Self {
            inner: Mutex::new(DemoTelemetrySimulator::new(profile.into())),
        }
    }

    /// Returns the active simulated vehicle profile.
    #[must_use]
    pub fn profile(&self) -> MobileDemoVehicleProfileDto {
        let inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        inner.profile().into()
    }

    /// Samples telemetry at `elapsed_ms` and updates internal cockpit state unless inside a dropout.
    #[must_use]
    pub fn step(&self, elapsed_ms: u64) -> MobileDemoTelemetryFrameDto {
        let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        inner.step(elapsed_ms).into()
    }

    /// Schedules a telemetry dropout window covering `[start_ms, start_ms + duration_ms)`.
    pub fn inject_dropout(&self, start_ms: u64, duration_ms: u64) {
        let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        inner.inject_dropout(start_ms, duration_ms);
    }

    /// Projects the rolling 10-second headroom trace ending at `now_ms`.
    #[must_use]
    pub fn project_headroom_trace(
        &self,
        now_ms: u64,
        stale_after_ms: u64,
        alarm_threshold_permille: u16,
    ) -> MobileHeadroomTraceProjectionDto {
        let inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        inner
            .project_headroom_trace(now_ms, stale_after_ms, alarm_threshold_permille)
            .into()
    }

    /// Returns accumulated live peaks for this demo session.
    #[must_use]
    pub fn session_peaks(&self) -> MobileRideSessionPeaksDto {
        let inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        inner.session_peaks().into()
    }

    /// Clears retained headroom samples, session peaks, and injected dropout windows.
    pub fn reset(&self) {
        let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        inner.reset();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MobileHeadroomTrendDto;

    #[test]
    fn stateless_demo_sampling_round_trips_all_profiles() {
        let euc =
            mobile_sample_demo_telemetry(MobileDemoVehicleProfileDto::ElectricUnicycle, 24_000);
        assert_eq!(euc.display_name, "Demo EUC — Trail 134V");
        assert_eq!(euc.vehicle_kind, MobileVehicleKindDto::ElectricUnicycle);
        assert!(euc.warning_active);
        assert!(euc.is_demo_isolated);

        let vesc =
            mobile_sample_demo_telemetry(MobileDemoVehicleProfileDto::VescBalanceBoard, 24_000);
        assert_eq!(vesc.display_name, "Demo Float Board");
        assert_eq!(vesc.vehicle_kind, MobileVehicleKindDto::Onewheel);
        assert!(vesc.pwm_permille.is_some());

        let eskate =
            mobile_sample_demo_telemetry(MobileDemoVehicleProfileDto::ElectricSkateboard, 24_000);
        assert_eq!(eskate.display_name, "Demo E-Skate");
        assert_eq!(eskate.vehicle_kind, MobileVehicleKindDto::Eskate);
        assert_eq!(eskate.pwm_permille, None);
        assert!(!eskate.warning_active);

        let scooter =
            mobile_sample_demo_telemetry(MobileDemoVehicleProfileDto::ElectricScooter, 24_000);
        assert_eq!(scooter.display_name, "Demo E-Scooter");
        assert_eq!(scooter.vehicle_kind, MobileVehicleKindDto::Scooter);
        assert!(scooter.pwm_permille.is_some());

        let ebike = mobile_sample_demo_telemetry(MobileDemoVehicleProfileDto::ElectricBike, 24_000);
        assert_eq!(ebike.display_name, "Demo E-Bike");
        assert_eq!(ebike.vehicle_kind, MobileVehicleKindDto::Ebike);
        assert_eq!(ebike.pwm_permille, None);

        let emoto =
            mobile_sample_demo_telemetry(MobileDemoVehicleProfileDto::ElectricMotorcycle, 24_000);
        assert_eq!(emoto.display_name, "Demo E-Moto");
        assert_eq!(emoto.vehicle_kind, MobileVehicleKindDto::Emoto);
        assert!(emoto.pwm_permille.is_some());
    }

    #[test]
    fn stateful_simulator_projects_dropout_trace_peaks_and_reset() {
        let sim = MobileDemoTelemetrySimulator::new(MobileDemoVehicleProfileDto::ElectricUnicycle);
        assert_eq!(sim.profile(), MobileDemoVehicleProfileDto::ElectricUnicycle);

        sim.inject_dropout(2_000, 3_000);
        for t in (0..=4_500).step_by(500) {
            let _ = sim.step(t);
        }
        let stale = sim.project_headroom_trace(4_500, 2_000, 200);
        assert!(stale.is_stale);
        assert_eq!(stale.trend, MobileHeadroomTrendDto::Unavailable);

        for t in (5_000..=6_000).step_by(500) {
            let _ = sim.step(t);
        }
        let resumed = sim.project_headroom_trace(6_000, 2_000, 200);
        assert!(!resumed.is_stale);
        assert!(
            resumed
                .points
                .iter()
                .skip(1)
                .any(|point| !point.connected_to_previous)
        );
        assert!(sim.session_peaks().max_speed_mm_per_s.is_some());

        sim.reset();
        assert_eq!(
            sim.project_headroom_trace(6_000, 2_000, 200).points,
            Vec::new()
        );
        assert_eq!(sim.session_peaks().max_speed_mm_per_s, None);
    }
}
