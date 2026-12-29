//! Deterministic, isolated demo telemetry simulator for UI previews and interactive trials.

use std::f64::consts::{PI, TAU};

use crate::{
    BatteryCurrent, BatteryLevel, DutyCycle, HeadroomTraceBuffer, HeadroomTraceProjection,
    Measured, MonotonicTimestamp, Power, PowerMeasurementDomain, RideSessionPeaks,
    RideSessionPeaksTracker, Speed, TelemetryObservationClock, TelemetryObservationTimestamps,
    TelemetrySnapshot, Temperature, VehicleKind, Voltage,
};

const LOOP_MS: u64 = 60_000;
const SURGE_CENTER_MS: f64 = 24_000.0;
const SURGE_HALF_WIDTH_MS: f64 = 3_500.0;
const WARNING_PWM_THRESHOLD_PERMILLE: u16 = 820;

/// Repeating E-Skate power phases within one [`LOOP_MS`] demo loop.
///
/// Moving draw starts at 10,000 ms, zero-current coasting at 45,000 ms, regenerative braking
/// (negative battery current) at 52,000 ms, and moving draw resumes at 55,000 ms through the
/// loop boundary. Before 10,000 ms the board keeps drawing from the previous loop's resumed draw.
const ESKATE_POWER_PHASE_BOUNDARIES: [(u64, EskatePowerPhase); 4] = [
    (10_000, EskatePowerPhase::Draw),
    (45_000, EskatePowerPhase::Coast),
    (52_000, EskatePowerPhase::Regen),
    (55_000, EskatePowerPhase::Draw),
];

/// E-Skate electrical power phase for a point in the demo loop.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum EskatePowerPhase {
    /// Motor draw: positive battery current.
    Draw,
    /// Free rolling: zero battery current.
    Coast,
    /// Regenerative braking: negative battery current.
    Regen,
}

/// Classifies `elapsed_ms` into the repeating E-Skate power phases.
fn eskate_power_phase(elapsed_ms: u64) -> EskatePowerPhase {
    let cycle_ms = elapsed_ms % LOOP_MS;
    ESKATE_POWER_PHASE_BOUNDARIES
        .iter()
        .rev()
        .find(|(start_ms, _)| cycle_ms >= *start_ms)
        .map_or(EskatePowerPhase::Draw, |(_, phase)| *phase)
}

/// Vehicle preset simulated in isolated Demo Mode.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum DemoVehicleProfile {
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

impl DemoVehicleProfile {
    /// Human-readable display name for the simulated demo vehicle.
    #[must_use]
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::ElectricUnicycle => "Demo EUC — Trail 134V",
            Self::VescBalanceBoard => "Demo Float Board",
            Self::ElectricSkateboard => "Demo E-Skate",
            Self::ElectricScooter => "Demo E-Scooter",
            Self::ElectricBike => "Demo E-Bike",
            Self::ElectricMotorcycle => "Demo E-Moto",
        }
    }

    /// Physical vehicle class represented by this demo profile.
    #[must_use]
    pub const fn vehicle_kind(self) -> VehicleKind {
        match self {
            Self::ElectricUnicycle => VehicleKind::ElectricUnicycle,
            Self::VescBalanceBoard => VehicleKind::Onewheel,
            Self::ElectricSkateboard => VehicleKind::Eskate,
            Self::ElectricScooter => VehicleKind::Scooter,
            Self::ElectricBike => VehicleKind::Ebike,
            Self::ElectricMotorcycle => VehicleKind::Emoto,
        }
    }

    /// Whether this demo profile has a supported charging fixture.
    #[must_use]
    pub const fn supports_charging(self) -> bool {
        match self {
            Self::VescBalanceBoard => true,
            _ => false,
        }
    }
}

/// One deterministic telemetry frame produced by [`sample_demo_telemetry`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DemoTelemetryFrame {
    /// Active demo vehicle profile.
    pub profile: DemoVehicleProfile,
    /// Human-readable demo vehicle name.
    pub display_name: String,
    /// Physical vehicle category.
    pub vehicle_kind: VehicleKind,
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

impl DemoTelemetryFrame {
    fn to_telemetry_snapshot(&self) -> TelemetrySnapshot {
        let battery_current = match self.battery_current_milliamps.cmp(&0) {
            std::cmp::Ordering::Greater => {
                BatteryCurrent::current_out(self.battery_current_milliamps.unsigned_abs())
            }
            std::cmp::Ordering::Less => {
                BatteryCurrent::current_in(self.battery_current_milliamps.unsigned_abs())
            }
            std::cmp::Ordering::Equal => BatteryCurrent::Zero,
        };
        let voltage_mv = i32::try_from(self.voltage_millivolts).unwrap_or(i32::MAX);
        let pwm = self.pwm_permille.map(|permille| {
            Measured::reported(DutyCycle::from_permille(
                i16::try_from(permille.min(1_000)).unwrap_or(1_000),
            ))
        });

        let at = MonotonicTimestamp::from_milliseconds(self.elapsed_ms);
        let mut observation_timestamps = TelemetryObservationTimestamps::default();
        observation_timestamps.set(TelemetryObservationClock::BatteryLevelReported, Some(at));
        TelemetrySnapshot {
            at_ms: Some(at),
            speed: Some(Measured::reported(Speed::from_millimetres_per_second(
                self.speed_mm_per_s,
            ))),
            speed_observed_at_ms: Some(at),
            voltage: Some(Measured::reported(Voltage::from_millivolts(voltage_mv))),
            voltage_observed_at_ms: Some(at),
            battery_current: Some(Measured::reported(battery_current)),
            power: Some(Measured::reported(Power::from_milliwatts(i64::from(
                self.power_milliwatts,
            )))),
            power_domain: PowerMeasurementDomain::BatteryPack,
            observation_timestamps,
            controller_temperature: Some(Measured::reported(Temperature::from_millicelsius(
                self.temperature_millicelsius,
            ))),
            pwm,
            pwm_observed_at_ms: pwm.as_ref().map(|_| at),
            battery_level_reported: Some(Measured::reported(BatteryLevel::from_percent(
                self.battery_percent,
            ))),
            ..TelemetrySnapshot::default()
        }
    }
}

/// Samples a deterministic telemetry frame for `profile` at `elapsed_ms`.
///
/// Uses zero randomness and produces a smooth looping 60-second trail profile with periodic
/// high-load acceleration pushes on EUC and VESC profiles, while omitting PWM headroom on
/// E-Skate.
#[must_use]
pub fn sample_demo_telemetry(profile: DemoVehicleProfile, elapsed_ms: u64) -> DemoTelemetryFrame {
    let cycle_ms = u32::try_from(elapsed_ms % LOOP_MS).unwrap_or(0);
    let cycle_f = f64::from(cycle_ms);
    let loop_f = f64::from(u32::try_from(LOOP_MS).unwrap_or(60_000));
    let theta = (cycle_f / loop_f) * TAU;

    let surge = if (cycle_f - SURGE_CENTER_MS).abs() < SURGE_HALF_WIDTH_MS {
        let normalized = (cycle_f - SURGE_CENTER_MS) / SURGE_HALF_WIDTH_MS;
        f64::midpoint(1.0, (PI * normalized).cos())
    } else {
        0.0
    };

    let (latitude_e7, longitude_e7) = sample_scenic_coordinates(theta);
    let drain_steps = u8::try_from((elapsed_ms / 45_000).min(72)).unwrap_or(72);

    match profile {
        DemoVehicleProfile::ElectricUnicycle => sample_euc_frame(
            elapsed_ms,
            theta,
            surge,
            drain_steps,
            latitude_e7,
            longitude_e7,
        ),
        DemoVehicleProfile::VescBalanceBoard => sample_vesc_frame(
            elapsed_ms,
            theta,
            surge,
            drain_steps,
            latitude_e7,
            longitude_e7,
        ),
        DemoVehicleProfile::ElectricSkateboard => sample_eskate_frame(
            elapsed_ms,
            theta,
            surge,
            drain_steps,
            latitude_e7,
            longitude_e7,
        ),
        DemoVehicleProfile::ElectricScooter => sample_scooter_frame(
            elapsed_ms,
            theta,
            surge,
            drain_steps,
            latitude_e7,
            longitude_e7,
        ),
        DemoVehicleProfile::ElectricBike => sample_ebike_frame(
            elapsed_ms,
            theta,
            surge,
            drain_steps,
            latitude_e7,
            longitude_e7,
        ),
        DemoVehicleProfile::ElectricMotorcycle => sample_emoto_frame(
            elapsed_ms,
            theta,
            surge,
            drain_steps,
            latitude_e7,
            longitude_e7,
        ),
    }
}

fn sample_euc_frame(
    elapsed_ms: u64,
    theta: f64,
    surge: f64,
    drain_steps: u8,
    latitude_e7: i32,
    longitude_e7: i32,
) -> DemoTelemetryFrame {
    let speed_mm_per_s = round_to_i32(10_500.0 + 2_500.0 * theta.sin() + 4_200.0 * surge);
    let pwm_val = round_to_u16(480.0 + 160.0 * theta.sin() + 260.0 * surge).clamp(150, 960);
    let battery_percent = 92_u8.saturating_sub(drain_steps);
    let battery_current_milliamps =
        round_to_i32(14_000.0 + f64::from(pwm_val) * 48.0 + 14_000.0 * surge);
    let resting_mv = 112_000_u32.saturating_add(u32::from(battery_percent).saturating_mul(220));
    let sag_mv = u32::try_from((battery_current_milliamps / 1_000).max(0) * 55).unwrap_or(0);
    let voltage_millivolts = resting_mv.saturating_sub(sag_mv).max(96_000);
    let power_milliwatts = compute_power_milliwatts(voltage_millivolts, battery_current_milliamps);
    let motor_current_milliamps = Some(
        battery_current_milliamps
            .saturating_add(8_000)
            .saturating_add(round_to_i32(12_000.0 * surge)),
    );
    let temperature_millicelsius = 36_000 + round_to_i32(f64::from(pwm_val) * 9.0);
    let pitch_millidegrees = Some(round_to_i32(1_200.0 * theta.cos() + 3_200.0 * surge));
    let roll_millidegrees = Some(round_to_i32(6_500.0 * (2.0 * theta).sin()));
    let trip_distance_mm = elapsed_ms.saturating_mul(11);
    let odometer_mm = 1_420_000_000_u64.saturating_add(trip_distance_mm);
    let warning_active = pwm_val >= WARNING_PWM_THRESHOLD_PERMILLE;

    DemoTelemetryFrame {
        profile: DemoVehicleProfile::ElectricUnicycle,
        display_name: DemoVehicleProfile::ElectricUnicycle
            .display_name()
            .to_owned(),
        vehicle_kind: DemoVehicleProfile::ElectricUnicycle.vehicle_kind(),
        elapsed_ms,
        speed_mm_per_s,
        pwm_permille: Some(pwm_val),
        battery_percent,
        voltage_millivolts,
        battery_current_milliamps,
        motor_current_milliamps,
        power_milliwatts,
        temperature_millicelsius,
        pitch_millidegrees,
        roll_millidegrees,
        trip_distance_mm,
        odometer_mm,
        latitude_e7,
        longitude_e7,
        warning_active,
        warning_message: warning_active.then(|| "Reduce acceleration".to_owned()),
        is_demo_isolated: true,
    }
}

fn sample_vesc_frame(
    elapsed_ms: u64,
    theta: f64,
    surge: f64,
    drain_steps: u8,
    latitude_e7: i32,
    longitude_e7: i32,
) -> DemoTelemetryFrame {
    let speed_mm_per_s = round_to_i32(6_800.0 + 1_700.0 * theta.sin() + 2_600.0 * surge);
    let pwm_val = round_to_u16(490.0 + 150.0 * theta.sin() + 250.0 * surge).clamp(150, 950);
    let battery_percent = 88_u8.saturating_sub(drain_steps);
    let battery_current_milliamps =
        round_to_i32(12_000.0 + f64::from(pwm_val) * 38.0 + 11_000.0 * surge);
    let resting_mv = 68_000_u32.saturating_add(u32::from(battery_percent).saturating_mul(160));
    let sag_mv = u32::try_from((battery_current_milliamps / 1_000).max(0) * 65).unwrap_or(0);
    let voltage_millivolts = resting_mv.saturating_sub(sag_mv).max(60_000);
    let power_milliwatts = compute_power_milliwatts(voltage_millivolts, battery_current_milliamps);
    let motor_current_milliamps = Some(
        battery_current_milliamps
            .saturating_add(14_000)
            .saturating_add(round_to_i32(16_000.0 * surge)),
    );
    let temperature_millicelsius = 38_500 + round_to_i32(f64::from(pwm_val) * 10.0);
    let pitch_millidegrees = Some(round_to_i32(1_500.0 * theta.cos() + 2_800.0 * surge));
    let roll_millidegrees = Some(round_to_i32(4_800.0 * (2.0 * theta).sin()));
    let trip_distance_mm = elapsed_ms.saturating_mul(7);
    let odometer_mm = 640_000_000_u64.saturating_add(trip_distance_mm);
    let warning_active = pwm_val >= WARNING_PWM_THRESHOLD_PERMILLE;

    DemoTelemetryFrame {
        profile: DemoVehicleProfile::VescBalanceBoard,
        display_name: DemoVehicleProfile::VescBalanceBoard
            .display_name()
            .to_owned(),
        vehicle_kind: DemoVehicleProfile::VescBalanceBoard.vehicle_kind(),
        elapsed_ms,
        speed_mm_per_s,
        pwm_permille: Some(pwm_val),
        battery_percent,
        voltage_millivolts,
        battery_current_milliamps,
        motor_current_milliamps,
        power_milliwatts,
        temperature_millicelsius,
        pitch_millidegrees,
        roll_millidegrees,
        trip_distance_mm,
        odometer_mm,
        latitude_e7,
        longitude_e7,
        warning_active,
        warning_message: warning_active.then(|| "Reduce acceleration".to_owned()),
        is_demo_isolated: true,
    }
}

fn sample_eskate_frame(
    elapsed_ms: u64,
    theta: f64,
    surge: f64,
    drain_steps: u8,
    latitude_e7: i32,
    longitude_e7: i32,
) -> DemoTelemetryFrame {
    // Speed stays positive through all phases: the lowest baseline is 8,500 - 2,200 mm/s.
    let speed_mm_per_s = round_to_i32(8_500.0 + 2_200.0 * theta.sin() + 3_200.0 * surge);
    let battery_percent = 85_u8.saturating_sub(drain_steps);
    let (battery_current_milliamps, motor_current_milliamps) = match eskate_power_phase(elapsed_ms)
    {
        EskatePowerPhase::Draw => {
            let battery_current =
                round_to_i32(15_000.0 + 12_000.0 * theta.sin().abs() + 24_000.0 * surge);
            let motor_current = battery_current
                .saturating_add(10_000)
                .saturating_add(round_to_i32(15_000.0 * surge));
            (battery_current, Some(motor_current))
        }
        EskatePowerPhase::Coast => (0, Some(0)),
        EskatePowerPhase::Regen => {
            let battery_current = -round_to_i32(6_000.0 + 3_000.0 * theta.sin().abs());
            (battery_current, Some(battery_current))
        }
    };
    let resting_mv = 41_000_u32.saturating_add(u32::from(battery_percent).saturating_mul(94));
    let sag_mv = u32::try_from((battery_current_milliamps / 1_000).max(0) * 50).unwrap_or(0);
    let voltage_millivolts = resting_mv.saturating_sub(sag_mv).max(36_000);
    // Power always follows voltage times the signed battery current, including regen.
    let power_milliwatts = compute_power_milliwatts(voltage_millivolts, battery_current_milliamps);
    let temperature_millicelsius =
        34_000 + round_to_i32(6_000.0 * surge + 2_500.0 * theta.sin().abs());
    let trip_distance_mm = elapsed_ms.saturating_mul(9);
    let odometer_mm = 310_000_000_u64.saturating_add(trip_distance_mm);

    DemoTelemetryFrame {
        profile: DemoVehicleProfile::ElectricSkateboard,
        display_name: DemoVehicleProfile::ElectricSkateboard
            .display_name()
            .to_owned(),
        vehicle_kind: DemoVehicleProfile::ElectricSkateboard.vehicle_kind(),
        elapsed_ms,
        speed_mm_per_s,
        pwm_permille: None,
        battery_percent,
        voltage_millivolts,
        battery_current_milliamps,
        motor_current_milliamps,
        power_milliwatts,
        temperature_millicelsius,
        pitch_millidegrees: None,
        roll_millidegrees: None,
        trip_distance_mm,
        odometer_mm,
        latitude_e7,
        longitude_e7,
        warning_active: false,
        warning_message: None,
        is_demo_isolated: true,
    }
}

fn sample_scooter_frame(
    elapsed_ms: u64,
    theta: f64,
    surge: f64,
    drain_steps: u8,
    latitude_e7: i32,
    longitude_e7: i32,
) -> DemoTelemetryFrame {
    let speed_mm_per_s = round_to_i32(8_200.0 + 1_900.0 * theta.sin() + 3_000.0 * surge);
    let pwm_val = round_to_u16(360.0 + 140.0 * theta.sin() + 220.0 * surge).clamp(120, 790);
    let battery_percent = 89_u8.saturating_sub(drain_steps);
    let battery_current_milliamps =
        round_to_i32(10_000.0 + f64::from(pwm_val) * 32.0 + 12_000.0 * surge);
    let resting_mv = 51_200_u32.saturating_add(u32::from(battery_percent).saturating_mul(160));
    let sag_mv = u32::try_from((battery_current_milliamps / 1_000).max(0) * 55).unwrap_or(0);
    let voltage_millivolts = resting_mv.saturating_sub(sag_mv).max(46_000);
    let power_milliwatts = compute_power_milliwatts(voltage_millivolts, battery_current_milliamps);
    let motor_current_milliamps = Some(
        battery_current_milliamps
            .saturating_add(9_000)
            .saturating_add(round_to_i32(14_000.0 * surge)),
    );
    let temperature_millicelsius = 35_000 + round_to_i32(f64::from(pwm_val) * 8.0);
    let trip_distance_mm = elapsed_ms.saturating_mul(8);
    let odometer_mm = 420_000_000_u64.saturating_add(trip_distance_mm);

    DemoTelemetryFrame {
        profile: DemoVehicleProfile::ElectricScooter,
        display_name: DemoVehicleProfile::ElectricScooter
            .display_name()
            .to_owned(),
        vehicle_kind: DemoVehicleProfile::ElectricScooter.vehicle_kind(),
        elapsed_ms,
        speed_mm_per_s,
        pwm_permille: Some(pwm_val),
        battery_percent,
        voltage_millivolts,
        battery_current_milliamps,
        motor_current_milliamps,
        power_milliwatts,
        temperature_millicelsius,
        pitch_millidegrees: None,
        roll_millidegrees: None,
        trip_distance_mm,
        odometer_mm,
        latitude_e7,
        longitude_e7,
        warning_active: false,
        warning_message: None,
        is_demo_isolated: true,
    }
}

fn sample_ebike_frame(
    elapsed_ms: u64,
    theta: f64,
    surge: f64,
    drain_steps: u8,
    latitude_e7: i32,
    longitude_e7: i32,
) -> DemoTelemetryFrame {
    let speed_mm_per_s = round_to_i32(6_400.0 + 1_300.0 * theta.sin() + 1_500.0 * surge);
    let battery_percent = 91_u8.saturating_sub(drain_steps);
    let battery_current_milliamps =
        round_to_i32(4_500.0 + 3_500.0 * theta.sin().abs() + 6_500.0 * surge);
    let resting_mv = 32_000_u32.saturating_add(u32::from(battery_percent).saturating_mul(100));
    let sag_mv = u32::try_from((battery_current_milliamps / 1_000).max(0) * 45).unwrap_or(0);
    let voltage_millivolts = resting_mv.saturating_sub(sag_mv).max(30_000);
    let power_milliwatts = compute_power_milliwatts(voltage_millivolts, battery_current_milliamps);
    let motor_current_milliamps = Some(battery_current_milliamps.saturating_add(3_000));
    let temperature_millicelsius =
        29_000 + round_to_i32(4_000.0 * surge + 1_500.0 * theta.sin().abs());
    let trip_distance_mm = elapsed_ms.saturating_mul(6);
    let odometer_mm = 195_000_000_u64.saturating_add(trip_distance_mm);

    DemoTelemetryFrame {
        profile: DemoVehicleProfile::ElectricBike,
        display_name: DemoVehicleProfile::ElectricBike.display_name().to_owned(),
        vehicle_kind: DemoVehicleProfile::ElectricBike.vehicle_kind(),
        elapsed_ms,
        speed_mm_per_s,
        pwm_permille: None,
        battery_percent,
        voltage_millivolts,
        battery_current_milliamps,
        motor_current_milliamps,
        power_milliwatts,
        temperature_millicelsius,
        pitch_millidegrees: None,
        roll_millidegrees: None,
        trip_distance_mm,
        odometer_mm,
        latitude_e7,
        longitude_e7,
        warning_active: false,
        warning_message: None,
        is_demo_isolated: true,
    }
}

fn sample_emoto_frame(
    elapsed_ms: u64,
    theta: f64,
    surge: f64,
    drain_steps: u8,
    latitude_e7: i32,
    longitude_e7: i32,
) -> DemoTelemetryFrame {
    let speed_mm_per_s = round_to_i32(14_000.0 + 3_200.0 * theta.sin() + 5_000.0 * surge);
    let pwm_val = round_to_u16(420.0 + 170.0 * theta.sin() + 260.0 * surge).clamp(150, 910);
    let battery_percent = 87_u8.saturating_sub(drain_steps);
    let battery_current_milliamps =
        round_to_i32(22_000.0 + f64::from(pwm_val) * 65.0 + 26_000.0 * surge);
    let resting_mv = 64_000_u32.saturating_add(u32::from(battery_percent).saturating_mul(200));
    let sag_mv = u32::try_from((battery_current_milliamps / 1_000).max(0) * 50).unwrap_or(0);
    let voltage_millivolts = resting_mv.saturating_sub(sag_mv).max(58_000);
    let power_milliwatts = compute_power_milliwatts(voltage_millivolts, battery_current_milliamps);
    let motor_current_milliamps = Some(
        battery_current_milliamps
            .saturating_add(24_000)
            .saturating_add(round_to_i32(30_000.0 * surge)),
    );
    let temperature_millicelsius = 40_000 + round_to_i32(f64::from(pwm_val) * 11.0);
    let trip_distance_mm = elapsed_ms.saturating_mul(14);
    let odometer_mm = 980_000_000_u64.saturating_add(trip_distance_mm);
    let warning_active = pwm_val >= WARNING_PWM_THRESHOLD_PERMILLE;

    DemoTelemetryFrame {
        profile: DemoVehicleProfile::ElectricMotorcycle,
        display_name: DemoVehicleProfile::ElectricMotorcycle
            .display_name()
            .to_owned(),
        vehicle_kind: DemoVehicleProfile::ElectricMotorcycle.vehicle_kind(),
        elapsed_ms,
        speed_mm_per_s,
        pwm_permille: Some(pwm_val),
        battery_percent,
        voltage_millivolts,
        battery_current_milliamps,
        motor_current_milliamps,
        power_milliwatts,
        temperature_millicelsius,
        pitch_millidegrees: None,
        roll_millidegrees: None,
        trip_distance_mm,
        odometer_mm,
        latitude_e7,
        longitude_e7,
        warning_active,
        warning_message: warning_active.then(|| "Reduce acceleration".to_owned()),
        is_demo_isolated: true,
    }
}

fn sample_scenic_coordinates(theta: f64) -> (i32, i32) {
    let base_lat_e7 = 400_150_000_i32;
    let base_lon_e7 = -1_052_705_000_i32;
    let d_lat = round_to_i32(4_200.0 * theta.sin() + 900.0 * (2.0 * theta).sin());
    let d_lon = round_to_i32(5_400.0 * theta.cos());
    (
        base_lat_e7.saturating_add(d_lat),
        base_lon_e7.saturating_add(d_lon),
    )
}

fn compute_power_milliwatts(voltage_millivolts: u32, battery_current_milliamps: i32) -> i32 {
    let mw = i64::from(voltage_millivolts) * i64::from(battery_current_milliamps) / 1_000;
    i32::try_from(mw).unwrap_or(if mw < 0 { i32::MIN } else { i32::MAX })
}

fn apply_parked_override(frame: &mut DemoTelemetryFrame) {
    frame.speed_mm_per_s = 0;
    frame.pwm_permille = frame.pwm_permille.map(|_| 0);
    frame.battery_current_milliamps = 500;
    frame.motor_current_milliamps = frame.motor_current_milliamps.map(|_| 0);
    frame.power_milliwatts =
        i32::try_from(i64::from(frame.voltage_millivolts) * 500 / 1_000).unwrap_or(0);
    frame.warning_active = false;
    frame.warning_message = None;
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "rounded f64 is clamped to i32::MIN..=i32::MAX before conversion"
)]
fn round_to_i32(value: f64) -> i32 {
    value
        .round()
        .clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "simulated PWM permille is clamped to 0..=1_000 before conversion to u16"
)]
fn round_to_u16(value: f64) -> u16 {
    value.round().clamp(0.0, 1_000.0) as u16
}

/// Stateful deterministic demo simulator maintaining a rolling headroom trace, session peaks,
/// and injectable telemetry dropout windows.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DemoTelemetrySimulator {
    profile: DemoVehicleProfile,
    headroom_trace: HeadroomTraceBuffer,
    session_peaks: RideSessionPeaksTracker,
    dropout_windows: Vec<(u64, u64)>,
    last_step_ms: Option<u64>,
}

impl DemoTelemetrySimulator {
    /// Creates a new simulator for `profile`.
    #[must_use]
    pub const fn new(profile: DemoVehicleProfile) -> Self {
        Self {
            profile,
            headroom_trace: HeadroomTraceBuffer::new(),
            session_peaks: RideSessionPeaksTracker::new(),
            dropout_windows: Vec::new(),
            last_step_ms: None,
        }
    }

    /// Returns the active simulated vehicle profile.
    #[must_use]
    pub const fn profile(&self) -> DemoVehicleProfile {
        self.profile
    }

    /// Advances or samples the simulation at `elapsed_ms`, updating internal trace and peaks
    /// unless `elapsed_ms` falls inside an injected dropout window.
    pub fn step(&mut self, elapsed_ms: u64) -> DemoTelemetryFrame {
        self.step_with_parked(elapsed_ms, false)
    }

    /// Advances or samples the simulation at `elapsed_ms`, applying a parked override before
    /// updating internal trace and peaks so stationary demo sessions do not accumulate moving
    /// peaks underneath.
    pub fn step_with_parked(&mut self, elapsed_ms: u64, parked: bool) -> DemoTelemetryFrame {
        if self.last_step_ms.is_some_and(|prev| elapsed_ms < prev) {
            self.headroom_trace.clear();
            self.session_peaks.reset();
        }
        self.last_step_ms = Some(elapsed_ms);
        let mut frame = sample_demo_telemetry(self.profile, elapsed_ms);
        if parked {
            apply_parked_override(&mut frame);
        }
        if !self.is_in_dropout(elapsed_ms) {
            let snapshot = frame.to_telemetry_snapshot();
            self.headroom_trace
                .observe_snapshot(&snapshot, MonotonicTimestamp::from_milliseconds(elapsed_ms));
            self.session_peaks.observe(&snapshot);
        }
        frame
    }

    /// Schedules a telemetry dropout window covering `[start_ms, start_ms + duration_ms)`.
    pub fn inject_dropout(&mut self, start_ms: u64, duration_ms: u64) {
        if duration_ms > 0 {
            self.dropout_windows
                .push((start_ms, start_ms.saturating_add(duration_ms)));
        }
    }

    /// Projects the rolling 10-second headroom trace ending at `now_ms`.
    #[must_use]
    pub fn project_headroom_trace(
        &self,
        now_ms: u64,
        stale_after_ms: u64,
        alarm_threshold_permille: u16,
    ) -> HeadroomTraceProjection {
        self.headroom_trace.project(
            MonotonicTimestamp::from_milliseconds(now_ms),
            stale_after_ms,
            alarm_threshold_permille,
        )
    }

    /// Returns accumulated live peaks for this demo session.
    #[must_use]
    pub const fn session_peaks(&self) -> RideSessionPeaks {
        self.session_peaks.snapshot()
    }

    /// Clears retained headroom samples, session peaks, and injected dropout windows.
    pub fn reset(&mut self) {
        self.headroom_trace.clear();
        self.session_peaks.reset();
        self.dropout_windows.clear();
        self.last_step_ms = None;
    }

    /// Returns whether `elapsed_ms` falls inside any injected telemetry dropout window.
    #[must_use]
    pub fn is_in_dropout(&self, elapsed_ms: u64) -> bool {
        self.dropout_windows
            .iter()
            .any(|&(start_ms, end_ms)| elapsed_ms >= start_ms && elapsed_ms < end_ms)
    }

    /// Returns the connected dropout interval containing `elapsed_ms`, if any.
    ///
    /// Overlapping and adjacent windows are coalesced in the returned projection. The simulator
    /// keeps the original scheduled windows so expiry remains deterministic for out-of-order
    /// samples and reset can clear the complete schedule.
    #[must_use]
    pub fn active_dropout_window(&self, elapsed_ms: u64) -> Option<(u64, u64)> {
        let mut intervals: Vec<_> = self
            .dropout_windows
            .iter()
            .copied()
            .filter(|&(start_ms, end_ms)| start_ms <= elapsed_ms && elapsed_ms < end_ms)
            .collect();
        intervals.sort_unstable();
        let &(mut start_ms, mut end_ms) = intervals.first()?;
        for (next_start_ms, next_end_ms) in intervals.into_iter().skip(1) {
            if next_start_ms <= end_ms {
                start_ms = start_ms.min(next_start_ms);
                end_ms = end_ms.max(next_end_ms);
            }
        }
        Some((start_ms, end_ms))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::HeadroomTrend;

    #[test]
    fn sample_demo_telemetry_is_deterministic_and_truthful_per_profile() {
        let euc_a = sample_demo_telemetry(DemoVehicleProfile::ElectricUnicycle, 24_000);
        let euc_b = sample_demo_telemetry(DemoVehicleProfile::ElectricUnicycle, 24_000);
        assert_eq!(euc_a, euc_b);
        assert_eq!(euc_a.display_name, "Demo EUC — Trail 134V");
        assert_eq!(euc_a.vehicle_kind, VehicleKind::ElectricUnicycle);
        assert!(euc_a.is_demo_isolated);
        assert!(euc_a.pwm_permille.is_some_and(|pwm| pwm >= 820));
        assert!(euc_a.warning_active);
        assert_eq!(
            euc_a.warning_message.as_deref(),
            Some("Reduce acceleration")
        );
        assert!(euc_a.pitch_millidegrees.is_some());
        assert!(euc_a.roll_millidegrees.is_some());

        let vesc = sample_demo_telemetry(DemoVehicleProfile::VescBalanceBoard, 24_000);
        assert_eq!(vesc.display_name, "Demo Float Board");
        assert_eq!(vesc.vehicle_kind, VehicleKind::Onewheel);
        assert!(vesc.pwm_permille.is_some_and(|pwm| pwm >= 820));
        assert!(vesc.warning_active);

        let eskate = sample_demo_telemetry(DemoVehicleProfile::ElectricSkateboard, 24_000);
        assert_eq!(eskate.display_name, "Demo E-Skate");
        assert_eq!(eskate.vehicle_kind, VehicleKind::Eskate);
        assert_eq!(eskate.pwm_permille, None);
        assert!(!eskate.warning_active);
        assert_eq!(eskate.warning_message, None);
        assert_eq!(eskate.pitch_millidegrees, None);
        assert_eq!(eskate.roll_millidegrees, None);
        assert!(eskate.is_demo_isolated);

        let scooter = sample_demo_telemetry(DemoVehicleProfile::ElectricScooter, 24_000);
        assert_eq!(scooter.display_name, "Demo E-Scooter");
        assert_eq!(scooter.vehicle_kind, VehicleKind::Scooter);
        assert!(scooter.pwm_permille.is_some());
        assert!(scooter.is_demo_isolated);

        let ebike = sample_demo_telemetry(DemoVehicleProfile::ElectricBike, 24_000);
        assert_eq!(ebike.display_name, "Demo E-Bike");
        assert_eq!(ebike.vehicle_kind, VehicleKind::Ebike);
        assert_eq!(ebike.pwm_permille, None);
        assert!(!ebike.warning_active);
        assert!(ebike.is_demo_isolated);

        let emoto = sample_demo_telemetry(DemoVehicleProfile::ElectricMotorcycle, 24_000);
        assert_eq!(emoto.display_name, "Demo E-Moto");
        assert_eq!(emoto.vehicle_kind, VehicleKind::Emoto);
        assert!(emoto.pwm_permille.is_some());
        assert!(emoto.is_demo_isolated);
    }

    #[test]
    fn simulator_injects_dropout_gap_staleness_and_resets_cleanly() {
        let mut sim = DemoTelemetrySimulator::new(DemoVehicleProfile::ElectricUnicycle);
        assert_eq!(sim.profile(), DemoVehicleProfile::ElectricUnicycle);
        sim.inject_dropout(2_000, 3_000);

        for t in (0..=6_000).step_by(500) {
            let _ = sim.step(t);
        }

        // At t=4_500 (inside dropout [2_000, 5_000)), last sample was t=1_500 -> stale if threshold 2_000.
        let mut mid_dropout = DemoTelemetrySimulator::new(DemoVehicleProfile::ElectricUnicycle);
        mid_dropout.inject_dropout(2_000, 3_000);
        for t in (0..=4_500).step_by(500) {
            let _ = mid_dropout.step(t);
        }
        let stale = mid_dropout.project_headroom_trace(4_500, 2_000, 200);
        assert!(stale.is_stale);
        assert_eq!(stale.trend, HeadroomTrend::Unavailable);
        assert_eq!(stale.latest_headroom_permille, None);
        assert!(stale.trailing_gap_ms.is_some());

        // After dropout resumes at 5_000..=6_000, trace shows a discontinuity break.
        let resumed = sim.project_headroom_trace(6_000, 2_000, 200);
        assert!(!resumed.is_stale);
        assert!(
            resumed
                .points
                .iter()
                .skip(1)
                .any(|point| !point.connected_to_previous)
        );
        assert!(sim.session_peaks().max_speed.is_some());
        assert!(sim.session_peaks().peak_pwm_permille.is_some());

        sim.reset();
        let after_reset = sim.project_headroom_trace(6_000, 2_000, 200);
        assert_eq!(after_reset.points, Vec::new());
        assert_eq!(sim.session_peaks(), RideSessionPeaks::default());
    }

    #[test]
    fn dropout_windows_overlap_coalesce_and_expire_at_their_end() {
        let mut sim = DemoTelemetrySimulator::new(DemoVehicleProfile::ElectricUnicycle);
        sim.inject_dropout(1_000, 2_000);
        sim.inject_dropout(2_500, 2_000);
        sim.inject_dropout(8_000, 1_000);

        assert_eq!(sim.active_dropout_window(999), None);
        assert_eq!(sim.active_dropout_window(1_000), Some((1_000, 3_000)));
        assert_eq!(sim.active_dropout_window(2_999), Some((1_000, 4_500)));
        assert_eq!(sim.active_dropout_window(3_000), Some((2_500, 4_500)));
        assert_eq!(sim.active_dropout_window(4_500), None);
        assert_eq!(sim.active_dropout_window(8_999), Some((8_000, 9_000)));
        assert_eq!(sim.active_dropout_window(9_000), None);

        sim.reset();
        assert_eq!(sim.active_dropout_window(2_000), None);
    }

    #[test]
    fn demo_charging_eligibility_is_owned_by_vehicle_profile() {
        for profile in [
            DemoVehicleProfile::ElectricUnicycle,
            DemoVehicleProfile::ElectricSkateboard,
            DemoVehicleProfile::ElectricScooter,
            DemoVehicleProfile::ElectricBike,
            DemoVehicleProfile::ElectricMotorcycle,
        ] {
            assert!(!profile.supports_charging(), "{profile:?}");
        }
        assert!(DemoVehicleProfile::VescBalanceBoard.supports_charging());
    }

    #[test]
    fn eskate_simulator_omits_headroom_while_tracking_speed_and_power_peaks() {
        let mut sim = DemoTelemetrySimulator::new(DemoVehicleProfile::ElectricSkateboard);
        for t in (0..=3_000).step_by(500) {
            let frame = sim.step(t);
            assert_eq!(frame.pwm_permille, None);
        }
        let trace = sim.project_headroom_trace(3_000, 2_000, 200);
        assert_eq!(trace.points, Vec::new());
        let peaks = sim.session_peaks();
        assert!(peaks.max_speed.is_some());
        assert!(peaks.max_power.is_some());
        assert_eq!(peaks.peak_pwm_permille, None);
        assert_eq!(peaks.min_headroom_permille, None);
    }

    #[test]
    fn eskate_power_phases_repeat_with_consistent_signed_power() {
        fn eskate(elapsed_ms: u64) -> DemoTelemetryFrame {
            sample_demo_telemetry(DemoVehicleProfile::ElectricSkateboard, elapsed_ms)
        }

        // Explicit phase boundaries: draw at 10,000 ms, coast at 45,000 ms, regen at 52,000 ms,
        // and draw again at 55,000 ms.
        let draw = eskate(10_000);
        assert!(draw.battery_current_milliamps > 0);
        assert!(draw.power_milliwatts > 0);

        assert!(eskate(44_999).battery_current_milliamps > 0);
        let coast = eskate(45_000);
        assert_eq!(coast.battery_current_milliamps, 0);
        assert_eq!(coast.power_milliwatts, 0);
        assert_eq!(eskate(51_999).battery_current_milliamps, 0);

        let regen = eskate(52_000);
        assert!(regen.battery_current_milliamps < 0);
        assert!(regen.power_milliwatts < 0);
        assert!(eskate(54_999).battery_current_milliamps < 0);

        let draw_again = eskate(55_000);
        assert!(draw_again.battery_current_milliamps > 0);
        assert!(draw_again.power_milliwatts > 0);

        // Speed remains positive while coasting and regenerating.
        assert!(coast.speed_mm_per_s > 0);
        assert!(regen.speed_mm_per_s > 0);

        // Every phase reports power as voltage times its signed battery current.
        for frame in [draw, coast, regen, draw_again] {
            assert_eq!(
                frame.power_milliwatts,
                compute_power_milliwatts(frame.voltage_millivolts, frame.battery_current_milliamps)
            );
        }

        // The same timestamp yields an identical frame, and each phase repeats every loop.
        // Power can change between loops as the simulated pack drains and voltage falls.
        for elapsed_ms in [10_000, 45_000, 52_000, 55_000] {
            let frame = eskate(elapsed_ms);
            assert_eq!(frame, eskate(elapsed_ms));
            let next_loop = eskate(elapsed_ms + LOOP_MS);
            assert_eq!(
                frame.battery_current_milliamps,
                next_loop.battery_current_milliamps
            );
            assert_eq!(frame.speed_mm_per_s, next_loop.speed_mm_per_s);
            assert_eq!(
                next_loop.power_milliwatts,
                compute_power_milliwatts(
                    next_loop.voltage_millivolts,
                    next_loop.battery_current_milliamps
                )
            );
        }
    }

    #[test]
    fn demo_telemetry_snapshot_populates_per_field_observation_timestamps() {
        let expected_at = Some(MonotonicTimestamp::from_milliseconds(12_500));
        let euc_frame = sample_demo_telemetry(DemoVehicleProfile::ElectricUnicycle, 12_500);
        let euc_snap = euc_frame.to_telemetry_snapshot();
        assert_eq!(euc_snap.power_domain, PowerMeasurementDomain::BatteryPack);
        assert_eq!(euc_snap.speed_observed_at_ms, expected_at);
        assert_eq!(euc_snap.voltage_observed_at_ms, expected_at);
        assert_eq!(euc_snap.pwm_observed_at_ms, expected_at);

        let eskate_frame = sample_demo_telemetry(DemoVehicleProfile::ElectricSkateboard, 12_500);
        let eskate_snap = eskate_frame.to_telemetry_snapshot();
        assert_eq!(
            eskate_snap.power_domain,
            PowerMeasurementDomain::BatteryPack
        );
        assert_eq!(eskate_snap.speed_observed_at_ms, expected_at);
        assert_eq!(eskate_snap.voltage_observed_at_ms, expected_at);
        assert_eq!(eskate_snap.pwm_observed_at_ms, None);
    }

    #[test]
    fn step_with_parked_keeps_peaks_and_trace_stationary() {
        let mut sim = DemoTelemetrySimulator::new(DemoVehicleProfile::ElectricUnicycle);
        let parked = sim.step_with_parked(24_000, true);
        assert_eq!(parked.speed_mm_per_s, 0);
        assert_eq!(parked.pwm_permille, Some(0));
        assert!(!parked.warning_active);
        assert_eq!(parked.warning_message, None);

        let peaks = sim.session_peaks();
        assert_eq!(peaks.max_speed, Some(Speed::from_millimetres_per_second(0)));
        assert_eq!(peaks.peak_pwm_permille, Some(0));

        let trace = sim.project_headroom_trace(24_000, 2_000, 200);
        assert_eq!(trace.latest_headroom_permille, Some(1_000));
    }
}
