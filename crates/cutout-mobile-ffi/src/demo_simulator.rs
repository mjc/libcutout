//! `UniFFI` bindings for the deterministic isolated Demo Mode telemetry simulator.

use std::sync::{Mutex, PoisonError};

use cutout_core::{DemoTelemetryFrame, DemoTelemetrySimulator, DemoVehicleProfile};

use crate::{MobileHeadroomTraceProjectionDto, MobileRideSessionPeaksDto, MobileVehicleKindDto};

/// One active interval in the demo simulator's dropout schedule.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileDemoDropoutWindowDto {
    pub start_ms: u64,
    pub end_ms: u64,
}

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

/// One deterministic telemetry frame produced by [`MobileDemoTelemetrySimulator::step`].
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

    /// Returns whether the simulator is inside an injected dropout at `elapsed_ms`.
    #[must_use]
    pub fn is_in_dropout(&self, elapsed_ms: u64) -> bool {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_in_dropout(elapsed_ms)
    }

    /// Returns the connected scheduled dropout interval containing `elapsed_ms`.
    #[must_use]
    pub fn active_dropout_window(&self, elapsed_ms: u64) -> Option<MobileDemoDropoutWindowDto> {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .active_dropout_window(elapsed_ms)
            .map(|(start_ms, end_ms)| MobileDemoDropoutWindowDto { start_ms, end_ms })
    }

    /// Projects the rolling 10-second headroom trace ending at `now_ms` in demo elapsed time.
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
    use cutout_core::sample_demo_telemetry;

    #[test]
    fn simulator_step_round_trips_all_profiles() {
        let euc = MobileDemoTelemetrySimulator::new(MobileDemoVehicleProfileDto::ElectricUnicycle)
            .step(24_000);
        assert_eq!(euc.display_name, "Demo EUC — Trail 134V");
        assert_eq!(euc.vehicle_kind, MobileVehicleKindDto::ElectricUnicycle);
        assert!(euc.warning_active);
        assert!(euc.is_demo_isolated);

        let vesc = MobileDemoTelemetrySimulator::new(MobileDemoVehicleProfileDto::VescBalanceBoard)
            .step(24_000);
        assert_eq!(vesc.display_name, "Demo Float Board");
        assert_eq!(vesc.vehicle_kind, MobileVehicleKindDto::Onewheel);
        assert!(vesc.pwm_permille.is_some());

        let eskate =
            MobileDemoTelemetrySimulator::new(MobileDemoVehicleProfileDto::ElectricSkateboard)
                .step(24_000);
        assert_eq!(eskate.display_name, "Demo E-Skate");
        assert_eq!(eskate.vehicle_kind, MobileVehicleKindDto::Eskate);
        assert_eq!(eskate.pwm_permille, None);
        assert!(!eskate.warning_active);

        let scooter =
            MobileDemoTelemetrySimulator::new(MobileDemoVehicleProfileDto::ElectricScooter)
                .step(24_000);
        assert_eq!(scooter.display_name, "Demo E-Scooter");
        assert_eq!(scooter.vehicle_kind, MobileVehicleKindDto::Scooter);
        assert!(scooter.pwm_permille.is_some());

        let ebike = MobileDemoTelemetrySimulator::new(MobileDemoVehicleProfileDto::ElectricBike)
            .step(24_000);
        assert_eq!(ebike.display_name, "Demo E-Bike");
        assert_eq!(ebike.vehicle_kind, MobileVehicleKindDto::Ebike);
        assert_eq!(ebike.pwm_permille, None);

        let emoto =
            MobileDemoTelemetrySimulator::new(MobileDemoVehicleProfileDto::ElectricMotorcycle)
                .step(24_000);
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

    #[test]
    fn ffi_sampling_matches_core_for_all_profiles_and_keeps_units_consistent() {
        let profiles = [
            MobileDemoVehicleProfileDto::ElectricUnicycle,
            MobileDemoVehicleProfileDto::VescBalanceBoard,
            MobileDemoVehicleProfileDto::ElectricSkateboard,
            MobileDemoVehicleProfileDto::ElectricScooter,
            MobileDemoVehicleProfileDto::ElectricBike,
            MobileDemoVehicleProfileDto::ElectricMotorcycle,
        ];
        for profile in profiles {
            let sim = MobileDemoTelemetrySimulator::new(profile);
            for elapsed_ms in [0, 1_000, 24_000, 45_000, 52_000, 59_999, 60_000, 123_456] {
                let core = sample_demo_telemetry(profile.into(), elapsed_ms);
                let dto = sim.step(elapsed_ms);
                assert_eq!(
                    dto,
                    MobileDemoTelemetrySimulator::new(profile).step(elapsed_ms)
                );
                assert_eq!(DemoVehicleProfile::from(dto.profile), core.profile);
                assert_eq!(dto.display_name, core.display_name);
                assert_eq!(
                    dto.vehicle_kind,
                    MobileVehicleKindDto::from(core.vehicle_kind)
                );
                assert_eq!(dto.elapsed_ms, core.elapsed_ms);
                assert_eq!(dto.speed_mm_per_s, core.speed_mm_per_s);
                assert_eq!(dto.pwm_permille, core.pwm_permille);
                assert_eq!(dto.battery_percent, core.battery_percent);
                assert_eq!(dto.voltage_millivolts, core.voltage_millivolts);
                assert_eq!(
                    dto.battery_current_milliamps,
                    core.battery_current_milliamps
                );
                assert_eq!(dto.motor_current_milliamps, core.motor_current_milliamps);
                assert_eq!(dto.power_milliwatts, core.power_milliwatts);
                assert_eq!(dto.temperature_millicelsius, core.temperature_millicelsius);
                assert_eq!(dto.pitch_millidegrees, core.pitch_millidegrees);
                assert_eq!(dto.roll_millidegrees, core.roll_millidegrees);
                assert_eq!(dto.trip_distance_mm, core.trip_distance_mm);
                assert_eq!(dto.odometer_mm, core.odometer_mm);
                assert_eq!(dto.latitude_e7, core.latitude_e7);
                assert_eq!(dto.longitude_e7, core.longitude_e7);
                assert_eq!(dto.warning_active, core.warning_active);
                assert_eq!(dto.warning_message, core.warning_message);
                assert!(dto.is_demo_isolated);

                assert!(dto.speed_mm_per_s > 0, "{profile:?} at {elapsed_ms}");
                assert!(dto.battery_percent <= 100, "{profile:?} at {elapsed_ms}");
                assert!(dto.voltage_millivolts > 0, "{profile:?} at {elapsed_ms}");
                assert!(
                    dto.pwm_permille.is_none_or(|pwm| pwm <= 1_000),
                    "{profile:?} at {elapsed_ms}"
                );
                assert_eq!(
                    dto.warning_active,
                    dto.pwm_permille.is_some_and(|pwm| pwm >= 820),
                    "{profile:?} warning at {elapsed_ms}"
                );
                assert_eq!(dto.warning_message.is_some(), dto.warning_active);
                assert_eq!(
                    i64::from(dto.power_milliwatts),
                    i64::from(dto.voltage_millivolts)
                        .saturating_mul(i64::from(dto.battery_current_milliamps))
                        / 1_000,
                    "{profile:?} power at {elapsed_ms}"
                );
            }
        }
    }

    #[test]
    fn dropout_window_freezes_peaks_and_trace_until_recovery() {
        let sim = MobileDemoTelemetrySimulator::new(MobileDemoVehicleProfileDto::ElectricUnicycle);
        for elapsed_ms in [0, 500, 1_000] {
            let _ = sim.step(elapsed_ms);
        }
        let peaks_before = sim.session_peaks();
        assert!(peaks_before.max_speed_mm_per_s.is_some());

        sim.inject_dropout(1_500, 1_500);
        for elapsed_ms in [1_500, 2_000, 2_500] {
            let _ = sim.step(elapsed_ms);
        }
        assert_eq!(
            sim.session_peaks(),
            peaks_before,
            "dropout must not advance session peaks"
        );
        let stale = sim.project_headroom_trace(2_500, 1_000, 200);
        assert!(stale.is_stale);
        assert_eq!(stale.trend, MobileHeadroomTrendDto::Unavailable);

        let _ = sim.step(3_000);
        let recovered = sim.project_headroom_trace(3_000, 1_000, 200);
        assert!(!recovered.is_stale);
        assert!(recovered.latest_headroom_permille.is_some());
        assert!(
            recovered
                .points
                .iter()
                .skip(1)
                .any(|point| !point.connected_to_previous),
            "recovery must surface the dropout gap"
        );
    }

    #[test]
    fn zero_duration_dropout_keeps_samples_live() {
        let sim = MobileDemoTelemetrySimulator::new(MobileDemoVehicleProfileDto::VescBalanceBoard);
        sim.inject_dropout(1_000, 0);
        let _ = sim.step(1_000);

        let trace = sim.project_headroom_trace(1_000, 100, 200);
        assert!(!trace.is_stale);
        assert!(trace.latest_headroom_permille.is_some());
        assert!(sim.session_peaks().max_speed_mm_per_s.is_some());
    }

    #[test]
    fn ffi_dropout_projection_tracks_overlapping_windows_and_expiry() {
        let sim = MobileDemoTelemetrySimulator::new(MobileDemoVehicleProfileDto::ElectricBike);
        sim.inject_dropout(1_000, 2_000);
        sim.inject_dropout(2_500, 2_000);

        assert!(!sim.is_in_dropout(999));
        assert_eq!(
            sim.active_dropout_window(2_999),
            Some(MobileDemoDropoutWindowDto {
                start_ms: 1_000,
                end_ms: 4_500,
            })
        );
        assert!(!sim.is_in_dropout(4_500));
        assert_eq!(sim.active_dropout_window(4_500), None);
    }
}
