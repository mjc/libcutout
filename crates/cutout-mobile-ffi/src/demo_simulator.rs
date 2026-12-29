//! `UniFFI` DTO types for the isolated Demo Mode telemetry simulator.

use cutout_core::{DemoTelemetryFrame, DemoVehicleProfile};

use crate::MobileVehicleKindDto;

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

/// One deterministic telemetry frame produced by the demo telemetry simulator.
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
