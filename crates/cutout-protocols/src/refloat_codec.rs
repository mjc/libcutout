use arrayvec::{ArrayString, ArrayVec};
use cutout_core::{
    Angle, BatteryCurrentPolarity, BatteryLevel, Distance, DutyCycle, FootpadAdcReading,
    FootpadContactObservation, FootpadContactState, FootpadTelemetryPatch, Measured,
    MonotonicTimestamp, PhaseCurrent, ReportedBatteryCurrent, RideOperatingMode,
    RideOperatingState, RideStopReason, RideWarning, Speed, TelemetryDelta, Temperature, Voltage,
};
use thiserror::Error;

use crate::{VESC_MAX_FRAME_LEN, wire_crc::crc16_xmodem};

/// VESC command id for custom package app data.
pub const VESC_COMM_CUSTOM_APP_DATA: u8 = 36;

/// Refloat package interface id used inside VESC custom app data.
pub const REFLOAT_PACKAGE_INTERFACE_ID: u8 = 101;

/// Refloat INFO command id.
pub const REFLOAT_COMMAND_INFO: u8 = 0;

/// Refloat compact all-data command id (`COMMAND_GET_ALLDATA`).
pub const REFLOAT_COMMAND_GET_ALLDATA: u8 = 10;

/// Refloat internal dynamic realtime data command id (`COMMAND_REALTIME_DATA_INTERNAL`).
pub const REFLOAT_COMMAND_REALTIME_DATA: u8 = 31;

/// Refloat internal dynamic realtime data id discovery command id.
pub const REFLOAT_COMMAND_REALTIME_DATA_IDS: u8 = 32;

/// Refloat public bitmask realtime data command id (`COMMAND_REALTIME_DATA`, Refloat v1.3+).
pub const REFLOAT_COMMAND_REALTIME_DATA_MASKED: u8 = 33;

/// Refloat `COMMAND_REALTIME_DATA` control flag requesting `float32_auto` values.
pub const REFLOAT_RT_CONTROL_FLOAT32: u8 = 0x01;

/// Bitmask 1 flags for Refloat `COMMAND_REALTIME_DATA` (`cmd 33`).
pub const REFLOAT_RT_MASK1_EXTRA_FLAGS: u32 = 1 << 0;
/// Bitmask 1 state-flags bit for Refloat `COMMAND_REALTIME_DATA`.
pub const REFLOAT_RT_MASK1_STATE_FLAGS: u32 = 1 << 1;
/// Bitmask 1 speed (km/h) bit for Refloat `COMMAND_REALTIME_DATA`.
pub const REFLOAT_RT_MASK1_SPEED: u32 = 1 << 6;
/// Bitmask 1 ERPM bit for Refloat `COMMAND_REALTIME_DATA`.
pub const REFLOAT_RT_MASK1_ERPM: u32 = 1 << 7;
/// Bitmask 1 motor current bit for Refloat `COMMAND_REALTIME_DATA`.
pub const REFLOAT_RT_MASK1_CURRENT: u32 = 1 << 8;
/// Bitmask 1 directional motor current bit for Refloat `COMMAND_REALTIME_DATA`.
pub const REFLOAT_RT_MASK1_DIR_CURRENT: u32 = 1 << 9;
/// Bitmask 1 filtered motor current bit for Refloat `COMMAND_REALTIME_DATA`.
pub const REFLOAT_RT_MASK1_FILT_CURRENT: u32 = 1 << 10;
/// Bitmask 1 duty cycle bit for Refloat `COMMAND_REALTIME_DATA`.
pub const REFLOAT_RT_MASK1_DUTY_CYCLE: u32 = 1 << 11;
/// Bitmask 1 battery voltage bit for Refloat `COMMAND_REALTIME_DATA`.
pub const REFLOAT_RT_MASK1_BATTERY_VOLTAGE: u32 = 1 << 12;
/// Bitmask 1 battery current bit for Refloat `COMMAND_REALTIME_DATA`.
pub const REFLOAT_RT_MASK1_BATTERY_CURRENT: u32 = 1 << 13;
/// Bitmask 1 battery state of charge bit for Refloat `COMMAND_REALTIME_DATA`.
pub const REFLOAT_RT_MASK1_BATTERY_SOC: u32 = 1 << 14;
/// Bitmask 1 MOSFET temperature bit for Refloat `COMMAND_REALTIME_DATA`.
pub const REFLOAT_RT_MASK1_MOSFET_TEMP: u32 = 1 << 15;
/// Bitmask 1 motor temperature bit for Refloat `COMMAND_REALTIME_DATA`.
pub const REFLOAT_RT_MASK1_MOTOR_TEMP: u32 = 1 << 16;
/// Bitmask 1 board pitch angle bit for Refloat `COMMAND_REALTIME_DATA`.
pub const REFLOAT_RT_MASK1_PITCH: u32 = 1 << 17;
/// Bitmask 1 balance pitch angle bit for Refloat `COMMAND_REALTIME_DATA`.
pub const REFLOAT_RT_MASK1_BALANCE_PITCH: u32 = 1 << 18;
/// Bitmask 1 board roll angle bit for Refloat `COMMAND_REALTIME_DATA`.
pub const REFLOAT_RT_MASK1_ROLL: u32 = 1 << 19;
/// Bitmask 1 left footpad ADC bit for Refloat `COMMAND_REALTIME_DATA`.
pub const REFLOAT_RT_MASK1_ADC_LEFT: u32 = 1 << 20;
/// Bitmask 1 right footpad ADC bit for Refloat `COMMAND_REALTIME_DATA`.
pub const REFLOAT_RT_MASK1_ADC_RIGHT: u32 = 1 << 21;

/// Bitmask 2 cumulative odometer (metres) bit for Refloat `COMMAND_REALTIME_DATA`.
pub const REFLOAT_RT_MASK2_ODOMETER: u32 = 1 << 0;
/// Bitmask 2 absolute trip distance since boot (metres) bit for Refloat `COMMAND_REALTIME_DATA`.
pub const REFLOAT_RT_MASK2_DISTANCE_ABS: u32 = 1 << 1;

/// Default mask 1 requested by the read-only cockpit adapter.
pub const REFLOAT_RT_DEFAULT_MASK1: u32 = REFLOAT_RT_MASK1_EXTRA_FLAGS
    | REFLOAT_RT_MASK1_STATE_FLAGS
    | REFLOAT_RT_MASK1_SPEED
    | REFLOAT_RT_MASK1_CURRENT
    | REFLOAT_RT_MASK1_FILT_CURRENT
    | REFLOAT_RT_MASK1_DUTY_CYCLE
    | REFLOAT_RT_MASK1_BATTERY_VOLTAGE
    | REFLOAT_RT_MASK1_BATTERY_CURRENT
    | REFLOAT_RT_MASK1_BATTERY_SOC
    | REFLOAT_RT_MASK1_MOSFET_TEMP
    | REFLOAT_RT_MASK1_MOTOR_TEMP
    | REFLOAT_RT_MASK1_PITCH
    | REFLOAT_RT_MASK1_BALANCE_PITCH
    | REFLOAT_RT_MASK1_ROLL
    | REFLOAT_RT_MASK1_ADC_LEFT
    | REFLOAT_RT_MASK1_ADC_RIGHT;

/// Default mask 2 requested by the read-only cockpit adapter.
pub const REFLOAT_RT_DEFAULT_MASK2: u32 = REFLOAT_RT_MASK2_ODOMETER | REFLOAT_RT_MASK2_DISTANCE_ABS;

/// Maximum Refloat field ids kept by the read-only adapter.
pub const REFLOAT_MAX_REALTIME_FIELDS: usize = 32;

/// Maximum bytes retained for a Refloat realtime field id.
pub const REFLOAT_MAX_FIELD_ID_LEN: usize = 48;

const FRAME_END: u8 = 3;
const REFLOAT_RT_EXTRA_FATAL_ERROR: u8 = 1 << 3;
const FRAME_START_SHORT: u8 = 2;
const FRAME_START_LONG: u8 = 3;
const REFLOAT_MAX_FRAME_LEN: usize = VESC_MAX_FRAME_LEN;
const REFLOAT_ALLDATA_MODE_FULL: u8 = 3;
const REFLOAT_ALLDATA_FAULT_MARKER: u8 = 69;
const INFO_STRING_LEN: usize = 20;
const INFO_V2_BODY_LEN: usize = 58;
const REFLOAT_BEEP_DUTY: u8 = 6;
const REFLOAT_SAT_PUSHBACK_SPEED: u8 = 5;
const REFLOAT_SAT_PUSHBACK_ERROR: u8 = 7;
const REFLOAT_BEEP_PUSHBACK_SPEED: u8 = 11;
const REFLOAT_BEEP_BMS_ERROR: u8 = 17;
const REFLOAT_BEEP_BOARD_IDLE: u8 = 9;
const REFLOAT_BEEP_FIRMWARE_FAULT: u8 = 19;

/// Refloat read-only package request.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RefloatReadOnlyRequest {
    /// Request package information with the current full response shape.
    Info,

    /// Request dynamic realtime field ids.
    RealtimeDataIds,

    /// Request one internal dynamic realtime data sample (`cmd 31`).
    RealtimeData,

    /// Request one bitmask-selected realtime data sample (`cmd 33`, Refloat v1.3+).
    RealtimeDataMasked,

    /// Request one compact mode-3 all-data sample (`cmd 10`, all Refloat versions).
    AllData,
}

/// Result of feeding bytes into a Refloat stream decoder.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RefloatStreamResult {
    /// The decoder accepted bytes but is still waiting for a complete reply.
    Buffered,

    /// The decoder completed this many read-only replies.
    Replies {
        /// Number of complete replies emitted in this feed.
        count: usize,
        /// Whether a malformed frame was skipped before a reply was decoded.
        malformed_frames: bool,
    },
}

/// Borrowed Refloat package reply delivered while decoding a frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RefloatReply<'a> {
    /// Package information.
    Info(&'a RefloatInfo),

    /// Dynamic realtime field ids.
    RealtimeFieldIds(&'a RefloatRealtimeFieldIds),

    /// Dynamic realtime data (`cmd 31`).
    RealtimeData(&'a RefloatRealtimeData),

    /// Bitmask-selected realtime data (`cmd 33`, Refloat v1.3+).
    RealtimeDataMasked(&'a RefloatMaskedRealtimeData),

    /// Compact mode-3 all-data telemetry (`cmd 10`).
    AllData(&'a RefloatAllData),
}

impl RefloatReply<'_> {
    /// Positive wire evidence, independent of whether an INFO request was submitted.
    /// Float shares the package interface and `GET_ALLDATA`. A bare command ID or
    /// empty field table cannot identify Refloat.
    pub(crate) fn identifies_refloat(&self) -> bool {
        match self {
            Self::Info(info) => info.package_name.eq_ignore_ascii_case("Refloat"),
            Self::RealtimeFieldIds(ids) => {
                let contains = |current: &str, legacy: &str| {
                    ids.always
                        .iter()
                        .any(|id| id.as_str() == current || id.as_str() == legacy)
                };
                contains("speed", "motor.speed")
                    && contains("batt_voltage", "motor.batt_voltage")
                    && contains("pitch", "imu.pitch")
            }
            Self::RealtimeDataMasked(data) => {
                data.package_state.is_some() && data.batt_voltage.is_some()
            }
            Self::RealtimeData(_) | Self::AllData(_) => false,
        }
    }
}

/// Refloat INFO v2 package information.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RefloatInfo {
    /// Actual INFO response version.
    pub info_version: u8,

    /// Echoed INFO flags.
    pub flags: u8,

    /// Package name.
    pub package_name: ArrayString<INFO_STRING_LEN>,

    /// Package major version.
    pub package_major: u8,

    /// Package minor version.
    pub package_minor: u8,

    /// Package patch version.
    pub package_patch: u8,

    /// Package version suffix.
    pub package_version_suffix: ArrayString<INFO_STRING_LEN>,

    /// First four bytes of the source git hash.
    pub git_hash: u32,

    /// System tick rate in Hz.
    pub tick_rate_hz: u32,

    /// Package capability bitmask.
    pub capabilities: u32,

    /// Extra INFO flags.
    pub extra_flags: u8,
}

impl RefloatInfo {
    /// Returns whether two INFO replies describe the same installed package identity.
    ///
    /// `flags` contains request flags echoed by the controller and can vary between
    /// otherwise identical INFO replies, so it is intentionally excluded.
    #[must_use]
    pub fn same_package_identity(&self, other: &Self) -> bool {
        self.package_name
            .eq_ignore_ascii_case(other.package_name.as_str())
            && self.package_major == other.package_major
            && self.package_minor == other.package_minor
            && self.package_patch == other.package_patch
            && self.package_version_suffix == other.package_version_suffix
            && self.git_hash == other.git_hash
    }
}

/// Dynamic Refloat realtime field ids.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RefloatRealtimeFieldIds {
    /// Fields always present in realtime data.
    pub always: ArrayVec<ArrayString<REFLOAT_MAX_FIELD_ID_LEN>, REFLOAT_MAX_REALTIME_FIELDS>,

    /// Fields present only when the board is running.
    pub runtime: ArrayVec<ArrayString<REFLOAT_MAX_FIELD_ID_LEN>, REFLOAT_MAX_REALTIME_FIELDS>,
}

/// One named Refloat realtime value.
#[derive(Clone, Debug, PartialEq)]
pub struct RefloatRealtimeValue {
    /// Dynamic field id.
    pub id: ArrayString<REFLOAT_MAX_FIELD_ID_LEN>,

    /// Decoded float16 value.
    pub value: f32,
}

/// Refloat realtime data sample.
#[derive(Clone, Debug, PartialEq)]
pub struct RefloatRealtimeData {
    /// Refloat payload mask.
    pub mask: u8,

    /// Extra state flags.
    pub extra_flags: u8,

    /// Refloat system time in ticks.
    pub time_ticks: u32,

    /// Package state nibble.
    pub package_state: u8,

    /// Package mode nibble.
    pub package_mode: u8,

    /// Footpad state.
    pub footpad_state: u8,

    /// Charging flag.
    pub charging: bool,

    /// Active Refloat fatal error.
    pub fatal_error: Option<RefloatFatalError>,

    /// Darkride flag.
    pub darkride: bool,

    /// Wheelslip flag.
    pub wheelslip: bool,

    /// Stop condition nibble.
    pub stop_condition: u8,

    /// Setpoint adjustment type nibble.
    pub sat: u8,

    /// Active Refloat beep reason.
    pub beep_reason: u8,

    /// Always-present dynamic values.
    pub values: ArrayVec<RefloatRealtimeValue, REFLOAT_MAX_REALTIME_FIELDS>,

    /// Runtime dynamic values, present when mask bit 0 is set.
    pub runtime_values: ArrayVec<RefloatRealtimeValue, REFLOAT_MAX_REALTIME_FIELDS>,

    /// Charging current, present when mask bit 1 is set.
    pub charging_current: Option<f32>,

    /// Charging voltage, present when mask bit 1 is set.
    pub charging_voltage: Option<f32>,

    /// Low 32 bits of the active alert mask, present when mask bit 2 is set.
    pub active_alert_mask_low: Option<u32>,

    /// High 32 bits of the active alert mask, present when mask bit 2 is set.
    pub active_alert_mask_high: Option<u32>,

    /// VESC firmware fault code, present when mask bit 2 is set.
    pub firmware_fault_code: Option<u8>,
}

/// Fatal condition reported by Refloat realtime state.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RefloatFatalError {
    /// Refloat currently uses the fatal bit for firmware faults.
    FirmwareFault,
}

/// Bitmask-selected Refloat realtime data sample (`COMMAND_REALTIME_DATA`, cmd 33).
#[derive(Clone, Debug, PartialEq)]
pub struct RefloatMaskedRealtimeData {
    /// Echoed control flags (bit 0 indicates `float32_auto`).
    pub control_flags: u8,
    /// Echoed mask 1 bitfield.
    pub mask1: u32,
    /// Echoed mask 2 bitfield.
    pub mask2: u32,
    /// Refloat system time in ticks.
    pub time_ticks: u32,
    /// Optional extra flags byte.
    pub extra_flags: Option<u8>,
    /// Package state nibble when state flags were requested.
    pub package_state: Option<u8>,
    /// Package mode nibble when state flags were requested.
    pub package_mode: Option<u8>,
    /// Footpad state bits when state flags were requested.
    pub footpad_state: Option<u8>,
    /// Charging flag when state flags were requested.
    pub charging: bool,
    /// Active Refloat fatal error observed in state flags or the extra-flags byte.
    pub fatal_error: Option<RefloatFatalError>,
    /// Darkride flag when state flags were requested.
    pub darkride: bool,
    /// Wheelslip flag when state flags were requested.
    pub wheelslip: bool,
    /// Stop condition nibble when state flags were requested.
    pub stop_condition: u8,
    /// Setpoint adjustment type nibble when state flags were requested.
    pub sat: u8,
    /// Active Refloat beep reason when state flags were requested.
    pub beep_reason: u8,
    /// Speed in km/h.
    pub speed_kmh: Option<f32>,
    /// Motor phase current in amps.
    pub current: Option<f32>,
    /// Filtered motor current in amps.
    pub filt_current: Option<f32>,
    /// Duty cycle ratio (`0.0..=1.0`).
    pub duty_cycle: Option<f32>,
    /// Battery pack voltage in volts.
    pub batt_voltage: Option<f32>,
    /// Battery current in amps.
    pub batt_current: Option<f32>,
    /// Battery state of charge ratio (`0.0..=1.0`).
    pub battery_soc: Option<f32>,
    /// Controller MOSFET temperature in Celsius.
    pub mosfet_temp: Option<f32>,
    /// Motor temperature in Celsius.
    pub motor_temp: Option<f32>,
    /// Board pitch angle in degrees.
    pub pitch: Option<f32>,
    /// Balance-loop pitch angle in degrees.
    pub balance_pitch: Option<f32>,
    /// Board roll angle in degrees.
    pub roll: Option<f32>,
    /// Left footpad ADC reading in volts.
    pub adc_left: Option<f32>,
    /// Right footpad ADC reading in volts.
    pub adc_right: Option<f32>,
    /// Cumulative odometer in metres.
    pub odometer_metres: Option<u32>,
    /// Absolute trip distance since boot in metres.
    pub distance_abs_metres: Option<f32>,
}

impl RefloatMaskedRealtimeData {
    /// Converts decoded masked Refloat realtime values to shared telemetry.
    #[allow(
        clippy::too_many_lines,
        reason = "Maps every decoded Refloat masked telemetry field to TelemetryDelta in one place."
    )]
    #[must_use]
    pub fn to_delta(
        &self,
        at_ms: MonotonicTimestamp,
        reports_battery_current: bool,
    ) -> TelemetryDelta {
        let has_state = self.package_state.is_some();
        let state_observed = has_state || self.fatal_error.is_some();
        let stop_reason = refloat_stop_reason(self.stop_condition);
        TelemetryDelta {
            speed: self
                .speed_kmh
                .filter(|value| value.is_finite())
                .map(|kilometres_per_hour| {
                    Measured::reported(Speed::from_metres_per_second(kilometres_per_hour / 3.6))
                }),
            battery_current: reports_battery_current
                .then_some(self.batt_current)
                .flatten()
                .and_then(battery_current_milliamps)
                .map(|milliamps| {
                    Measured::reported(
                        ReportedBatteryCurrent::from_milliamps(milliamps)
                            .normalize(BatteryCurrentPolarity::PositiveIsOut),
                    )
                }),
            voltage: self
                .batt_voltage
                .filter(|value| value.is_finite())
                .map(|volts| Measured::reported(Voltage::from_millivolts(milliscale(volts)))),
            motor_current: self
                .current
                .or(self.filt_current)
                .filter(|value| value.is_finite())
                .map(|amps| Measured::reported(PhaseCurrent::from_milliamps(milliscale(amps)))),
            controller_temperature: self.mosfet_temp.filter(|value| value.is_finite()).map(
                |celsius| Measured::reported(Temperature::from_millicelsius(milliscale(celsius))),
            ),
            motor_temperature: self
                .motor_temp
                .filter(|value| value.is_finite())
                .map(|celsius| {
                    Measured::reported(Temperature::from_millicelsius(milliscale(celsius)))
                }),
            pwm: self
                .duty_cycle
                .filter(|value| value.is_finite())
                .map(|duty| Measured::reported(DutyCycle::from_permille(permille(duty))))
                .into(),
            distance: self.odometer_metres.map(|metres| {
                Measured::reported(Distance::from_millimetres(
                    u64::from(metres).saturating_mul(1_000),
                ))
            }),
            trip_distance: self
                .distance_abs_metres
                .and_then(distance_metres_to_millimetres)
                .map(|millimetres| Measured::reported(Distance::from_millimetres(millimetres))),
            pitch: self
                .pitch
                .filter(|value| value.is_finite())
                .map(|degrees| Measured::reported(Angle::from_millidegrees(milliscale(degrees)))),
            balance_angle: self
                .balance_pitch
                .filter(|value| value.is_finite())
                .map(|degrees| Measured::reported(Angle::from_millidegrees(milliscale(degrees)))),
            roll: self
                .roll
                .filter(|value| value.is_finite())
                .map(|degrees| Measured::reported(Angle::from_millidegrees(milliscale(degrees)))),
            operating_state: self
                .package_state
                .map(|state| refloat_operating_state(state, self.charging)),
            operating_mode: self
                .package_mode
                .map(|mode| refloat_operating_mode(mode, self.darkride)),
            refloat_warning: state_observed.then(|| {
                if self.fatal_error.is_some() {
                    RideWarning::Error
                } else if self.wheelslip {
                    RideWarning::Wheelslip
                } else if stop_reason != RideStopReason::None {
                    RideWarning::None
                } else {
                    refloat_ride_warning(self.sat, self.beep_reason)
                }
            }),
            refloat_fault_code: refloat_fault_code_update(state_observed, self.fatal_error, None),
            ride_stop_reason: has_state.then_some(stop_reason),
            footpad: {
                let contact = self.footpad_state.map(|state| FootpadContactObservation {
                    state,
                    contact_state: refloat_footpad_contact_state(state),
                });
                let adc1 = self.adc_left.and_then(refloat_adc_reading);
                let adc2 = self.adc_right.and_then(refloat_adc_reading);
                (contact.is_some() || adc1.is_some() || adc2.is_some()).then_some(
                    FootpadTelemetryPatch {
                        contact,
                        adc1,
                        adc2,
                    },
                )
            },
            battery_level_reported: self
                .battery_soc
                .and_then(battery_soc_ratio_to_percent)
                .map(|percent| Measured::reported(BatteryLevel::from_percent(percent))),
            ..TelemetryDelta::empty(at_ms)
        }
    }
}

/// Compact mode-3 Refloat all-data telemetry sample (`COMMAND_GET_ALLDATA`, cmd 10).
#[derive(Clone, Debug, PartialEq)]
pub struct RefloatAllData {
    /// Requested response mode (`1..=4`), or `69` when a firmware fault is active.
    pub mode: u8,
    /// Active VESC fault code when `mode == 69`.
    pub fault_code: Option<u8>,
    /// Legacy compatibility state nibble (`state_compat`).
    pub state_compat: u8,
    /// Legacy compatibility setpoint adjustment nibble (`sat_compat`).
    pub sat_compat: u8,
    /// Legacy footpad switch state (`0 = none`, `1 = half`, `2 = both`).
    pub switch_compat: u8,
    /// Handtest mode bit from switch flags.
    pub handtest: bool,
    /// Active beep reason nibble.
    pub beep_reason: u8,
    /// Left footpad ADC reading in volts.
    pub adc_left: Option<f32>,
    /// Right footpad ADC reading in volts.
    pub adc_right: Option<f32>,
    /// Board pitch angle in degrees.
    pub pitch: Option<f32>,
    /// Balance-loop pitch angle in degrees.
    pub balance_pitch: Option<f32>,
    /// Board roll angle in degrees.
    pub roll: Option<f32>,
    /// Battery pack voltage in volts.
    pub batt_voltage: Option<f32>,
    /// Wheel speed in metres per second.
    pub speed_mps: Option<f32>,
    /// Motor phase current in amps.
    pub current: Option<f32>,
    /// Battery current in amps.
    pub batt_current: Option<f32>,
    /// Duty cycle ratio (`-1.28..=1.27`).
    pub duty_raw: Option<f32>,
    /// Absolute trip distance since boot in metres (mode >= 2).
    pub distance_abs_metres: Option<f32>,
    /// Controller MOSFET temperature in Celsius (mode >= 2).
    pub mosfet_temp: Option<f32>,
    /// Motor temperature in Celsius (mode >= 2).
    pub motor_temp: Option<f32>,
    /// Cumulative odometer in metres (mode >= 3).
    pub odometer_metres: Option<u32>,
    /// Battery level percentage (`0.0..=125.0`, mode >= 3).
    pub battery_percent: Option<f32>,
}

impl RefloatAllData {
    /// Converts decoded compact Refloat all-data values to shared telemetry.
    #[allow(
        clippy::too_many_lines,
        reason = "Maps every decoded Refloat all-data telemetry field to TelemetryDelta in one place."
    )]
    #[must_use]
    pub fn to_delta(
        &self,
        at_ms: MonotonicTimestamp,
        reports_battery_current: bool,
    ) -> TelemetryDelta {
        if self.fault_code.is_some() {
            return TelemetryDelta {
                refloat_warning: Some(RideWarning::Error),
                refloat_fault_code: self
                    .fault_code
                    .map_or(cutout_core::TelemetryFieldUpdate::Unchanged, |raw_code| {
                        cutout_core::TelemetryFieldUpdate::Set(raw_code)
                    }),
                ..TelemetryDelta::empty(at_ms)
            };
        }
        let stop_reason = refloat_compat_stop_reason(self.state_compat);
        let operating_state = refloat_compat_operating_state(self.state_compat);
        let operating_mode = refloat_compat_operating_mode(self.state_compat, self.handtest);
        let ride_warning = if self.state_compat == 3 {
            RideWarning::Wheelslip
        } else if stop_reason != RideStopReason::None {
            RideWarning::None
        } else {
            refloat_compat_ride_warning(self.sat_compat, self.beep_reason)
        };
        // The compact packet does not identify a side for half-switch or unknown states.
        let footpad_contact = match self.switch_compat {
            0 => Some(FootpadContactState::None),
            2 => Some(FootpadContactState::Both),
            _ => None,
        };
        let footpad_state = match footpad_contact {
            Some(FootpadContactState::None) => 0,
            Some(FootpadContactState::Left) => 1,
            Some(FootpadContactState::Right) => 2,
            Some(FootpadContactState::Both) => 3,
            None => self.switch_compat,
        };

        TelemetryDelta {
            speed: self
                .speed_mps
                .filter(|value| value.is_finite())
                .map(|mps| Measured::reported(Speed::from_metres_per_second(mps))),
            battery_current: reports_battery_current
                .then_some(self.batt_current)
                .flatten()
                .and_then(battery_current_milliamps)
                .map(|milliamps| {
                    Measured::reported(
                        ReportedBatteryCurrent::from_milliamps(milliamps)
                            .normalize(BatteryCurrentPolarity::PositiveIsOut),
                    )
                }),
            voltage: self
                .batt_voltage
                .filter(|value| value.is_finite())
                .map(|volts| Measured::reported(Voltage::from_millivolts(milliscale(volts)))),
            motor_current: self
                .current
                .filter(|value| value.is_finite())
                .map(|amps| Measured::reported(PhaseCurrent::from_milliamps(milliscale(amps)))),
            controller_temperature: self.mosfet_temp.filter(|value| value.is_finite()).map(
                |celsius| Measured::reported(Temperature::from_millicelsius(milliscale(celsius))),
            ),
            motor_temperature: self
                .motor_temp
                .filter(|value| value.is_finite())
                .map(|celsius| {
                    Measured::reported(Temperature::from_millicelsius(milliscale(celsius)))
                }),
            pwm: self
                .duty_raw
                .filter(|value| value.is_finite())
                .map(|duty| Measured::reported(DutyCycle::from_permille(permille(duty.abs()))))
                .into(),
            distance: self.odometer_metres.map(|metres| {
                Measured::reported(Distance::from_millimetres(
                    u64::from(metres).saturating_mul(1_000),
                ))
            }),
            trip_distance: self
                .distance_abs_metres
                .and_then(distance_metres_to_millimetres)
                .map(|millimetres| Measured::reported(Distance::from_millimetres(millimetres))),
            pitch: self
                .pitch
                .filter(|value| value.is_finite())
                .map(|degrees| Measured::reported(Angle::from_millidegrees(milliscale(degrees)))),
            balance_angle: self
                .balance_pitch
                .filter(|value| value.is_finite())
                .map(|degrees| Measured::reported(Angle::from_millidegrees(milliscale(degrees)))),
            roll: self
                .roll
                .filter(|value| value.is_finite())
                .map(|degrees| Measured::reported(Angle::from_millidegrees(milliscale(degrees)))),
            operating_state: Some(operating_state),
            operating_mode: Some(operating_mode),
            refloat_warning: Some(ride_warning),
            refloat_fault_code: cutout_core::TelemetryFieldUpdate::Invalid,
            ride_stop_reason: Some(stop_reason),
            footpad: Some(FootpadTelemetryPatch {
                contact: Some(FootpadContactObservation {
                    state: footpad_state,
                    contact_state: footpad_contact,
                }),
                adc1: self.adc_left.and_then(refloat_adc_reading),
                adc2: self.adc_right.and_then(refloat_adc_reading),
            }),
            battery_level_reported: self
                .battery_percent
                .and_then(battery_percent_to_u8)
                .map(|percent| Measured::reported(BatteryLevel::from_percent(percent))),
            ..TelemetryDelta::empty(at_ms)
        }
    }
}

impl RefloatRealtimeData {
    /// Converts decoded Refloat realtime values to shared telemetry.
    #[must_use]
    pub fn to_delta(
        &self,
        at_ms: MonotonicTimestamp,
        reports_battery_current: bool,
    ) -> TelemetryDelta {
        let stop_reason = refloat_stop_reason(self.stop_condition);
        TelemetryDelta {
            speed: self
                .value("speed")
                .or_else(|| self.value("motor.speed"))
                .map(|kilometres_per_hour| {
                    Measured::reported(Speed::from_metres_per_second(kilometres_per_hour / 3.6))
                }),
            battery_current: reports_battery_current
                .then(|| self.value_with_legacy("batt_current", "motor.batt_current"))
                .flatten()
                .and_then(battery_current_milliamps)
                .map(|milliamps| {
                    Measured::reported(
                        ReportedBatteryCurrent::from_milliamps(milliamps)
                            .normalize(BatteryCurrentPolarity::PositiveIsOut),
                    )
                }),
            voltage: self
                .value_with_legacy("batt_voltage", "motor.batt_voltage")
                .map(|volts| Measured::reported(Voltage::from_millivolts(milliscale(volts)))),
            motor_current: self
                .value_with_legacy("current", "filt_current")
                .or_else(|| self.value_with_legacy("motor.current", "motor.filt_current"))
                .map(|amps| Measured::reported(PhaseCurrent::from_milliamps(milliscale(amps)))),
            controller_temperature: self
                .value_with_legacy("mosfet_temp", "motor.mosfet_temp")
                .map(|celsius| {
                    Measured::reported(Temperature::from_millicelsius(milliscale(celsius)))
                }),
            motor_temperature: self
                .value_with_legacy("motor_temp", "motor.motor_temp")
                .map(|celsius| {
                    Measured::reported(Temperature::from_millicelsius(milliscale(celsius)))
                }),
            pwm: self
                .value_with_legacy("duty_cycle", "motor.duty_cycle")
                .map(|duty| Measured::reported(DutyCycle::from_permille(permille(duty))))
                .into(),
            pitch: self
                .value_with_legacy("pitch", "imu.pitch")
                .map(|degrees| Measured::reported(Angle::from_millidegrees(milliscale(degrees)))),
            balance_angle: self
                .value_with_legacy("balance_pitch", "imu.balance_pitch")
                .map(|degrees| Measured::reported(Angle::from_millidegrees(milliscale(degrees)))),
            roll: self
                .value_with_legacy("roll", "imu.roll")
                .map(|degrees| Measured::reported(Angle::from_millidegrees(milliscale(degrees)))),
            operating_state: Some(refloat_operating_state(self.package_state, self.charging)),
            operating_mode: Some(refloat_operating_mode(self.package_mode, self.darkride)),
            refloat_warning: Some(if self.fatal_error.is_some() {
                RideWarning::Error
            } else if self.wheelslip {
                RideWarning::Wheelslip
            } else if stop_reason != RideStopReason::None {
                RideWarning::None
            } else {
                refloat_ride_warning(self.sat, self.beep_reason)
            }),
            refloat_fault_code: refloat_fault_code_update(
                true,
                self.fatal_error,
                self.firmware_fault_code,
            ),
            ride_stop_reason: Some(stop_reason),
            footpad: Some(FootpadTelemetryPatch {
                contact: Some(FootpadContactObservation {
                    state: self.footpad_state,
                    contact_state: refloat_footpad_contact_state(self.footpad_state),
                }),
                adc1: self
                    .value_with_legacy("adc_left", "footpad.adc1")
                    .and_then(refloat_adc_reading),
                adc2: self
                    .value_with_legacy("adc_right", "footpad.adc2")
                    .and_then(refloat_adc_reading),
            }),
            ..TelemetryDelta::empty(at_ms)
        }
    }

    fn value(&self, id: &str) -> Option<f32> {
        self.values
            .iter()
            .chain(self.runtime_values.iter())
            .find(|value| value.id.as_str() == id)
            .map(|value| value.value)
    }

    fn value_with_legacy(&self, current: &str, legacy: &str) -> Option<f32> {
        self.value(current).or_else(|| self.value(legacy))
    }
}

/// Refloat/VESC ADC channels report 0..3.3 V (see SensorsAdcchannel1/2 schema).
/// Only this Refloat source is trusted; out-of-range readings keep no scale.
const REFLOAT_ADC_SCALE_MAX_MILLIUNITS: u16 = 3300;

fn refloat_adc_reading(volts: f32) -> Option<FootpadAdcReading> {
    if !volts.is_finite() {
        return None;
    }
    let milliunits = milliscale(volts);
    let scale_max_milliunits = (0..=i32::from(REFLOAT_ADC_SCALE_MAX_MILLIUNITS))
        .contains(&milliunits)
        .then_some(REFLOAT_ADC_SCALE_MAX_MILLIUNITS);
    Some(FootpadAdcReading {
        milliunits,
        scale_max_milliunits,
    })
}

const fn refloat_footpad_contact_state(state: u8) -> Option<FootpadContactState> {
    match state {
        0 => Some(FootpadContactState::None),
        1 => Some(FootpadContactState::Left),
        2 => Some(FootpadContactState::Right),
        3 => Some(FootpadContactState::Both),
        _ => None,
    }
}

const fn refloat_operating_mode(package_mode: u8, darkride: bool) -> RideOperatingMode {
    if darkride {
        return RideOperatingMode::Darkride;
    }
    match package_mode {
        0 => RideOperatingMode::Normal,
        1 => RideOperatingMode::Handtest,
        2 => RideOperatingMode::Flywheel,
        _ => RideOperatingMode::Unknown,
    }
}

fn refloat_fault_code_update(
    state_observed: bool,
    fatal_error: Option<RefloatFatalError>,
    fault_code: Option<u8>,
) -> cutout_core::TelemetryFieldUpdate<u8> {
    match (state_observed, fatal_error, fault_code) {
        (_, _, Some(raw_code)) => cutout_core::TelemetryFieldUpdate::Set(raw_code),
        (true, None, None) => cutout_core::TelemetryFieldUpdate::Invalid,
        (false, _, None) | (true, Some(_), None) => cutout_core::TelemetryFieldUpdate::Unchanged,
    }
}

const fn refloat_ride_warning(sat: u8, beep_reason: u8) -> RideWarning {
    match sat {
        REFLOAT_SAT_PUSHBACK_SPEED => return RideWarning::SpeedPushback,
        6 => return RideWarning::DutyPushback,
        REFLOAT_SAT_PUSHBACK_ERROR => return RideWarning::Error,
        10 => return RideWarning::HighVoltage,
        11 => return RideWarning::LowVoltage,
        12 => return RideWarning::TemperaturePushback,
        _ => {}
    }
    match beep_reason {
        1 => RideWarning::LowVoltage,
        2 => RideWarning::HighVoltage,
        3 => RideWarning::MosfetTemperature,
        4 => RideWarning::MotorTemperature,
        5 => RideWarning::Current,
        REFLOAT_BEEP_DUTY => RideWarning::DutyPushback,
        7 => RideWarning::Sensors,
        8 => RideWarning::LowBattery,
        10 | REFLOAT_BEEP_FIRMWARE_FAULT => RideWarning::Error,
        REFLOAT_BEEP_BOARD_IDLE => RideWarning::None,
        REFLOAT_BEEP_PUSHBACK_SPEED => RideWarning::SpeedPushback,
        REFLOAT_BEEP_BMS_ERROR => RideWarning::BmsConnection,
        _ if sat != 0 || beep_reason != 0 => RideWarning::Unknown,
        _ => RideWarning::None,
    }
}

const fn refloat_stop_reason(stop_condition: u8) -> RideStopReason {
    match stop_condition {
        1 => RideStopReason::Pitch,
        2 => RideStopReason::Roll,
        3 => RideStopReason::SwitchHalf,
        4 => RideStopReason::SwitchFull,
        5 => RideStopReason::Reverse,
        6 => RideStopReason::QuickStop,
        _ => RideStopReason::None,
    }
}

const REFLOAT_PACKAGE_STATE_READY: u8 = 2;
const REFLOAT_PACKAGE_STATE_RUNNING: u8 = 3;

const fn refloat_operating_state(package_state: u8, charging: bool) -> RideOperatingState {
    if charging {
        return RideOperatingState::Charging;
    }
    match package_state {
        REFLOAT_PACKAGE_STATE_READY => RideOperatingState::Parked,
        REFLOAT_PACKAGE_STATE_RUNNING => RideOperatingState::Riding,
        _ => RideOperatingState::Unknown,
    }
}

pub(crate) const fn refloat_compat_operating_state(state_compat: u8) -> RideOperatingState {
    match state_compat {
        14 => RideOperatingState::Charging,
        1..=5 => RideOperatingState::Riding,
        6..=13 | 15 => RideOperatingState::Parked,
        _ => RideOperatingState::Unknown,
    }
}

pub(crate) const fn refloat_compat_operating_mode(
    state_compat: u8,
    handtest: bool,
) -> RideOperatingMode {
    if state_compat == 4 {
        RideOperatingMode::Darkride
    } else if handtest {
        RideOperatingMode::Handtest
    } else if state_compat == 5 {
        RideOperatingMode::Flywheel
    } else {
        RideOperatingMode::Normal
    }
}

pub(crate) const fn refloat_compat_stop_reason(state_compat: u8) -> RideStopReason {
    match state_compat {
        6 => RideStopReason::Pitch,
        7 => RideStopReason::Roll,
        8 => RideStopReason::SwitchHalf,
        9 => RideStopReason::SwitchFull,
        12 => RideStopReason::Reverse,
        13 => RideStopReason::QuickStop,
        _ => RideStopReason::None,
    }
}

pub(crate) const fn refloat_compat_ride_warning(sat_compat: u8, beep_reason: u8) -> RideWarning {
    match sat_compat {
        3 => return RideWarning::DutyPushback,
        4 => return RideWarning::HighVoltage,
        5 => return RideWarning::LowVoltage,
        6 => return RideWarning::TemperaturePushback,
        7 => return RideWarning::SpeedPushback,
        8 => return RideWarning::Error,
        _ => {}
    }
    refloat_ride_warning(0, beep_reason)
}

pub(crate) fn is_balance_package_name(name: &str) -> bool {
    name.eq_ignore_ascii_case("Refloat") || name.eq_ignore_ascii_case("Float")
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "finite non-negative metres are clamped to u64 bounds before conversion"
)]
fn distance_metres_to_millimetres(metres: f32) -> Option<u64> {
    if !metres.is_finite() || metres < 0.0 {
        return None;
    }
    let millimetres = (f64::from(metres) * 1_000.0).round();
    if !(0.0..=1e15).contains(&millimetres) {
        return None;
    }
    Some(millimetres as u64)
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "finite battery percentage is clamped into 0..=100 before u8 cast"
)]
fn battery_percent_to_u8(percent: f32) -> Option<u8> {
    if !percent.is_finite() || !(0.0..=125.0).contains(&percent) {
        return None;
    }
    Some(percent.round().clamp(0.0, 100.0) as u8)
}

fn battery_soc_ratio_to_percent(ratio: f32) -> Option<u8> {
    if !ratio.is_finite() || !(0.0..=1.25).contains(&ratio) {
        return None;
    }
    battery_percent_to_u8(ratio * 100.0)
}

#[allow(clippy::cast_possible_truncation)]
fn milliscale(value: f32) -> i32 {
    (value * 1_000.0).round() as i32
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "milliamps are checked against i32 bounds"
)]
fn battery_current_milliamps(amps: f32) -> Option<i32> {
    if !amps.is_finite() {
        return None;
    }

    let milliamps = (f64::from(amps) * 1_000.0).round();
    if milliamps < f64::from(i32::MIN) || milliamps > f64::from(i32::MAX) {
        return None;
    }
    Some(milliamps as i32)
}

#[allow(clippy::cast_possible_truncation)]
fn permille(value: f32) -> i16 {
    let value = (value * 1_000.0).round();
    value.clamp(f32::from(i16::MIN), f32::from(i16::MAX)) as i16
}

/// Refloat codec failure.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum RefloatCodecError {
    /// Output frame was too large for the bounded buffer.
    #[error("Refloat frame exceeded bounded output")]
    FrameTooLong,

    /// The VESC frame was incomplete.
    #[error("incomplete Refloat VESC frame")]
    IncompleteFrame,

    /// The VESC frame was malformed.
    #[error("malformed Refloat VESC frame")]
    MalformedFrame,

    /// The VESC frame checksum did not match.
    #[error("bad Refloat VESC frame checksum")]
    BadChecksum,

    /// The VESC frame was not a custom-app packet.
    #[error("unexpected Refloat VESC command")]
    UnexpectedVescCommand,

    /// The custom-app packet did not target Refloat.
    #[error("unexpected Refloat package interface")]
    UnexpectedPackageInterface,

    /// The Refloat command id is not supported by this read-only adapter.
    #[error("unsupported Refloat command")]
    UnsupportedCommand,

    /// The Refloat payload ended before all required fields were present.
    #[error("short Refloat payload")]
    ShortPayload,

    /// The Refloat payload exceeded a bounded collection.
    #[error("Refloat payload exceeded bounded collection")]
    TooManyItems,

    /// The Refloat payload contained invalid UTF-8.
    #[error("invalid Refloat string")]
    InvalidString,

    /// Realtime data arrived before dynamic field ids were discovered.
    #[error("Refloat realtime data arrived before field ids")]
    MissingRealtimeFieldIds,
}

/// Stateful decoder for VESC custom-app Refloat replies.
#[derive(Clone, Debug, Default)]
pub struct RefloatStreamDecoder {
    buffer: ArrayVec<u8, REFLOAT_MAX_FRAME_LEN>,
    field_ids: Option<RefloatRealtimeFieldIds>,
    info: Option<RefloatInfo>,
}

impl RefloatStreamDecoder {
    /// Creates an empty Refloat stream decoder.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            buffer: ArrayVec::new_const(),
            field_ids: None,
            info: None,
        }
    }

    /// Returns the discovered realtime field ids, if present.
    #[must_use]
    pub const fn field_ids(&self) -> Option<&RefloatRealtimeFieldIds> {
        self.field_ids.as_ref()
    }

    /// Discards partial frames and discovered field descriptors while retaining the last package
    /// identity. Session-level identity replacement checks must continue to work after malformed
    /// or oversized notifications reset the framing state.
    pub(crate) fn reset_stream_preserving_info(&mut self) {
        self.buffer.clear();
        self.field_ids = None;
    }

    /// Returns the number of bytes needed to complete the buffered frame.
    pub(crate) fn pending_frame_bytes(&self) -> Option<usize> {
        self.header_frame_len()
            .ok()
            .flatten()
            .map(|frame_len| frame_len.saturating_sub(self.buffer.len()))
    }

    /// Feeds BLE UART bytes and returns decoded Refloat replies.
    ///
    /// # Errors
    ///
    /// Returns [`RefloatCodecError`] if framing, checksums, or bounded parsing
    /// fail.
    pub fn feed_result(
        &mut self,
        bytes: &[u8],
        mut on_reply: impl FnMut(RefloatReply<'_>),
    ) -> Result<RefloatStreamResult, RefloatCodecError> {
        let mut reply_count = 0;
        let mut first_error = None;
        for byte in bytes {
            if self.buffer.try_push(*byte).is_err() {
                self.buffer.remove(0);
                if self.buffer.try_push(*byte).is_err() {
                    return Err(RefloatCodecError::FrameTooLong);
                }
                first_error.get_or_insert(RefloatCodecError::FrameTooLong);
            }
            self.decode_pending(&mut on_reply, &mut reply_count, &mut first_error);
        }
        self.decode_pending(&mut on_reply, &mut reply_count, &mut first_error);

        if reply_count == 0
            && let Some(error) = first_error
        {
            return Err(error);
        }

        Ok(if reply_count == 0 {
            RefloatStreamResult::Buffered
        } else {
            RefloatStreamResult::Replies {
                count: reply_count,
                malformed_frames: first_error.is_some(),
            }
        })
    }

    fn decode_pending(
        &mut self,
        on_reply: &mut impl FnMut(RefloatReply<'_>),
        reply_count: &mut usize,
        first_error: &mut Option<RefloatCodecError>,
    ) {
        loop {
            match self.take_next_frame() {
                Ok(Some(frame)) => match self.decode_frame(&frame, on_reply) {
                    Ok(()) => *reply_count += 1,
                    Err(error) if is_foreign_frame(error) => {}
                    Err(error) => {
                        first_error.get_or_insert(error);
                    }
                },
                Ok(None) => break,
                Err(error) => {
                    first_error.get_or_insert(error);
                }
            }
        }
    }

    fn take_next_frame(
        &mut self,
    ) -> Result<Option<ArrayVec<u8, REFLOAT_MAX_FRAME_LEN>>, RefloatCodecError> {
        while self.buffer.first().is_some_and(|byte| {
            !(match *byte {
                FRAME_START_SHORT | FRAME_START_LONG => true,
                _ => false,
            })
        }) {
            self.buffer.remove(0);
        }

        let frame_len = match self.header_frame_len() {
            Ok(Some(frame_len)) => frame_len,
            Ok(None) => return Ok(None),
            Err(error) => {
                self.buffer.remove(0);
                return Err(error);
            }
        };
        if self.buffer.len() < frame_len {
            return Ok(None);
        }
        if self.buffer.get(frame_len - 1).copied() != Some(FRAME_END) {
            self.buffer.remove(0);
            return Err(RefloatCodecError::MalformedFrame);
        }

        let mut frame = ArrayVec::new();
        for byte in self.buffer.drain(0..frame_len) {
            frame
                .try_push(byte)
                .map_err(|_byte| RefloatCodecError::FrameTooLong)?;
        }
        Ok(Some(frame))
    }

    fn header_frame_len(&self) -> Result<Option<usize>, RefloatCodecError> {
        let Some(start) = self.buffer.first().copied() else {
            return Ok(None);
        };
        let (payload_len, header_len, frame_len_extra) = match start {
            FRAME_START_SHORT => {
                let Some(payload_len) = self.buffer.get(1).copied().map(usize::from) else {
                    return Ok(None);
                };
                (payload_len, 2, 5)
            }
            FRAME_START_LONG => {
                let Some(msb) = self.buffer.get(1).copied() else {
                    return Ok(None);
                };
                let Some(lsb) = self.buffer.get(2).copied() else {
                    return Ok(None);
                };
                (usize::from(u16::from_be_bytes([msb, lsb])), 3, 6)
            }
            _ => unreachable!("non-frame starts are discarded above"),
        };
        let frame_len = payload_len
            .checked_add(frame_len_extra)
            .ok_or(RefloatCodecError::FrameTooLong)?;
        if payload_len == 0 || header_len >= frame_len || frame_len > REFLOAT_MAX_FRAME_LEN {
            return Err(RefloatCodecError::FrameTooLong);
        }
        Ok(Some(frame_len))
    }

    fn decode_frame(
        &mut self,
        frame: &[u8],
        on_reply: &mut impl FnMut(RefloatReply<'_>),
    ) -> Result<(), RefloatCodecError> {
        let start = frame
            .first()
            .copied()
            .ok_or(RefloatCodecError::IncompleteFrame)?;
        let (payload_len, payload_start): (usize, usize) = match start {
            FRAME_START_SHORT => {
                let payload_len = frame
                    .get(1)
                    .copied()
                    .map(usize::from)
                    .ok_or(RefloatCodecError::IncompleteFrame)?;
                (payload_len, 2)
            }
            FRAME_START_LONG => {
                let msb = frame
                    .get(1)
                    .copied()
                    .ok_or(RefloatCodecError::IncompleteFrame)?;
                let lsb = frame
                    .get(2)
                    .copied()
                    .ok_or(RefloatCodecError::IncompleteFrame)?;
                (usize::from(u16::from_be_bytes([msb, lsb])), 3)
            }
            _ => return Err(RefloatCodecError::MalformedFrame),
        };
        let payload_end = payload_start
            .checked_add(payload_len)
            .ok_or(RefloatCodecError::FrameTooLong)?;
        let payload = frame
            .get(payload_start..payload_end)
            .ok_or(RefloatCodecError::IncompleteFrame)?;
        let checksum = read_u16_at(frame, payload_end)?;
        if crc16_xmodem(payload) != checksum {
            return Err(RefloatCodecError::BadChecksum);
        }

        let mut cursor = Cursor::new(payload);
        if cursor.read_u8()? != VESC_COMM_CUSTOM_APP_DATA {
            return Err(RefloatCodecError::UnexpectedVescCommand);
        }
        if cursor.read_u8()? != REFLOAT_PACKAGE_INTERFACE_ID {
            return Err(RefloatCodecError::UnexpectedPackageInterface);
        }
        match cursor.read_u8()? {
            REFLOAT_COMMAND_INFO => {
                let info = parse_info(cursor.remaining())?;
                let changed_package = self
                    .info
                    .as_ref()
                    .is_some_and(|previous| !previous.same_package_identity(&info));
                let first_info_is_incompatible =
                    self.info.is_none() && !is_balance_package_name(&info.package_name);
                if changed_package || first_info_is_incompatible {
                    self.field_ids = None;
                }
                self.info = Some(info.clone());
                on_reply(RefloatReply::Info(&info));
            }
            REFLOAT_COMMAND_GET_ALLDATA => {
                let data = parse_all_data(cursor.remaining())?;
                on_reply(RefloatReply::AllData(&data));
            }
            REFLOAT_COMMAND_REALTIME_DATA_IDS => {
                let ids = parse_realtime_ids(cursor.remaining())?;
                on_reply(RefloatReply::RealtimeFieldIds(&ids));
                self.field_ids = Some(ids);
            }
            REFLOAT_COMMAND_REALTIME_DATA => {
                let ids = self
                    .field_ids
                    .as_ref()
                    .ok_or(RefloatCodecError::MissingRealtimeFieldIds)?;
                let data = parse_realtime_data(cursor.remaining(), ids)?;
                on_reply(RefloatReply::RealtimeData(&data));
            }
            REFLOAT_COMMAND_REALTIME_DATA_MASKED => {
                let data = parse_realtime_data_masked(cursor.remaining())?;
                on_reply(RefloatReply::RealtimeDataMasked(&data));
            }
            _ => return Err(RefloatCodecError::UnsupportedCommand),
        }
        Ok(())
    }
}

const fn is_foreign_frame(error: RefloatCodecError) -> bool {
    match error {
        RefloatCodecError::UnexpectedVescCommand
        | RefloatCodecError::UnexpectedPackageInterface
        | RefloatCodecError::UnsupportedCommand => true,
        _ => false,
    }
}

/// Encodes a Refloat read-only request as a complete VESC UART frame.
///
/// # Errors
///
/// Returns [`RefloatCodecError::FrameTooLong`] if the bounded output cannot hold
/// the request.
pub fn encode_refloat_request(
    request: RefloatReadOnlyRequest,
    output: &mut ArrayVec<u8, VESC_MAX_FRAME_LEN>,
) -> Result<(), RefloatCodecError> {
    let mut app_data = ArrayVec::<u8, 16>::new();
    app_data
        .try_push(REFLOAT_PACKAGE_INTERFACE_ID)
        .map_err(|_byte| RefloatCodecError::FrameTooLong)?;
    match request {
        RefloatReadOnlyRequest::Info => {
            app_data
                .try_push(REFLOAT_COMMAND_INFO)
                .map_err(|_byte| RefloatCodecError::FrameTooLong)?;
            app_data
                .try_push(2)
                .map_err(|_byte| RefloatCodecError::FrameTooLong)?;
            app_data
                .try_push(0)
                .map_err(|_byte| RefloatCodecError::FrameTooLong)?;
        }
        RefloatReadOnlyRequest::RealtimeDataIds => {
            app_data
                .try_push(REFLOAT_COMMAND_REALTIME_DATA_IDS)
                .map_err(|_byte| RefloatCodecError::FrameTooLong)?;
        }
        RefloatReadOnlyRequest::RealtimeData => {
            app_data
                .try_push(REFLOAT_COMMAND_REALTIME_DATA)
                .map_err(|_byte| RefloatCodecError::FrameTooLong)?;
        }
        RefloatReadOnlyRequest::RealtimeDataMasked => {
            app_data
                .try_push(REFLOAT_COMMAND_REALTIME_DATA_MASKED)
                .map_err(|_byte| RefloatCodecError::FrameTooLong)?;
            app_data
                .try_push(REFLOAT_RT_CONTROL_FLOAT32)
                .map_err(|_byte| RefloatCodecError::FrameTooLong)?;
            app_data
                .try_extend_from_slice(&REFLOAT_RT_DEFAULT_MASK1.to_be_bytes())
                .map_err(|_err| RefloatCodecError::FrameTooLong)?;
            app_data
                .try_extend_from_slice(&REFLOAT_RT_DEFAULT_MASK2.to_be_bytes())
                .map_err(|_err| RefloatCodecError::FrameTooLong)?;
        }
        RefloatReadOnlyRequest::AllData => {
            app_data
                .try_push(REFLOAT_COMMAND_GET_ALLDATA)
                .map_err(|_byte| RefloatCodecError::FrameTooLong)?;
            app_data
                .try_push(REFLOAT_ALLDATA_MODE_FULL)
                .map_err(|_byte| RefloatCodecError::FrameTooLong)?;
        }
    }
    encode_custom_app_frame(&app_data, output)
}

pub(crate) fn encode_custom_app_frame(
    app_data: &[u8],
    output: &mut ArrayVec<u8, VESC_MAX_FRAME_LEN>,
) -> Result<(), RefloatCodecError> {
    let payload_len = app_data
        .len()
        .checked_add(1)
        .ok_or(RefloatCodecError::FrameTooLong)?;
    let payload_len_u8 =
        u8::try_from(payload_len).map_err(|_len| RefloatCodecError::FrameTooLong)?;
    let total_len = payload_len
        .checked_add(5)
        .ok_or(RefloatCodecError::FrameTooLong)?;
    if total_len > output.capacity() {
        return Err(RefloatCodecError::FrameTooLong);
    }

    let mut payload = ArrayVec::<u8, VESC_MAX_FRAME_LEN>::new();
    payload
        .try_push(VESC_COMM_CUSTOM_APP_DATA)
        .map_err(|_byte| RefloatCodecError::FrameTooLong)?;
    payload
        .try_extend_from_slice(app_data)
        .map_err(|_err| RefloatCodecError::FrameTooLong)?;
    let crc = crc16_xmodem(&payload);

    output.clear();
    output
        .try_push(FRAME_START_SHORT)
        .map_err(|_byte| RefloatCodecError::FrameTooLong)?;
    output
        .try_push(payload_len_u8)
        .map_err(|_byte| RefloatCodecError::FrameTooLong)?;
    output
        .try_extend_from_slice(&payload)
        .map_err(|_err| RefloatCodecError::FrameTooLong)?;
    output
        .try_extend_from_slice(&crc.to_be_bytes())
        .map_err(|_err| RefloatCodecError::FrameTooLong)?;
    output
        .try_push(FRAME_END)
        .map_err(|_byte| RefloatCodecError::FrameTooLong)?;
    Ok(())
}

fn parse_info(bytes: &[u8]) -> Result<RefloatInfo, RefloatCodecError> {
    if bytes.len() == 3 {
        let mut cursor = Cursor::new(bytes);
        let version_tenths = cursor.read_u8()?;
        if version_tenths < 10 {
            return Err(RefloatCodecError::UnsupportedCommand);
        }
        let build_number = cursor.read_u8()?;
        let led_type = cursor.read_u8()?;
        let mut package_name = ArrayString::new();
        // Per Refloat INFO v1 docs, Refloat v1.0.x reports led_type=3 for external LEDs;
        // Float reports 0 (none), 1 (internal), or 2 (external module).
        let name = if led_type == 3 { "Refloat" } else { "Float" };
        package_name
            .try_push_str(name)
            .map_err(|_err| RefloatCodecError::InvalidString)?;
        let capabilities = match led_type {
            1 => 0x1,
            2 | 3 => 0x3,
            _ => 0,
        };
        return Ok(RefloatInfo {
            info_version: 1,
            flags: build_number,
            package_name,
            package_major: version_tenths / 10,
            package_minor: version_tenths % 10,
            package_patch: 0,
            package_version_suffix: ArrayString::new(),
            git_hash: 0,
            tick_rate_hz: 0,
            capabilities,
            extra_flags: 0,
        });
    }
    if bytes.len() < INFO_V2_BODY_LEN {
        return Err(RefloatCodecError::ShortPayload);
    }
    let mut cursor = Cursor::new(bytes);
    let info_version = cursor.read_u8()?;
    if info_version != 2 {
        return Err(RefloatCodecError::UnsupportedCommand);
    }
    let flags = cursor.read_u8()?;
    let package_name = read_fixed_string(cursor.read_bytes(INFO_STRING_LEN)?)?;
    let package_major = cursor.read_u8()?;
    let package_minor = cursor.read_u8()?;
    let package_patch = cursor.read_u8()?;
    let package_version_suffix = read_fixed_string(cursor.read_bytes(INFO_STRING_LEN)?)?;
    let git_hash = cursor.read_u32()?;
    let tick_rate_hz = cursor.read_u32()?;
    let capabilities = cursor.read_u32()?;
    let extra_flags = cursor.read_u8()?;

    Ok(RefloatInfo {
        info_version,
        flags,
        package_name,
        package_major,
        package_minor,
        package_patch,
        package_version_suffix,
        git_hash,
        tick_rate_hz,
        capabilities,
        extra_flags,
    })
}

fn parse_realtime_ids(bytes: &[u8]) -> Result<RefloatRealtimeFieldIds, RefloatCodecError> {
    let mut cursor = Cursor::new(bytes);
    let always = read_id_list(&mut cursor)?;
    let runtime = read_id_list(&mut cursor)?;
    Ok(RefloatRealtimeFieldIds { always, runtime })
}

fn parse_realtime_data(
    bytes: &[u8],
    ids: &RefloatRealtimeFieldIds,
) -> Result<RefloatRealtimeData, RefloatCodecError> {
    let mut cursor = Cursor::new(bytes);
    let mask = cursor.read_u8()?;
    let extra_flags = cursor.read_u8()?;
    let time_ticks = cursor.read_u32()?;
    let state_flags = cursor.read_u32()?;
    let values = read_values(&mut cursor, &ids.always)?;
    let runtime_values = if mask & 0x1 == 0x1 {
        read_values(&mut cursor, &ids.runtime)?
    } else {
        ArrayVec::new()
    };
    let (charging_current, charging_voltage) = if mask & 0x2 == 0x2 {
        (
            Some(read_float16(&mut cursor)?),
            Some(read_float16(&mut cursor)?),
        )
    } else {
        (None, None)
    };
    let (active_alert_mask_low, active_alert_mask_high, firmware_fault_code) = if mask & 0x4 == 0x4
    {
        (
            Some(cursor.read_u32()?),
            Some(cursor.read_u32()?),
            Some(cursor.read_u8()?),
        )
    } else {
        (None, None, None)
    };

    Ok(RefloatRealtimeData {
        mask,
        extra_flags,
        time_ticks,
        package_state: ((state_flags >> 24) & 0x0f) as u8,
        package_mode: ((state_flags >> 28) & 0x0f) as u8,
        footpad_state: ((state_flags >> 22) & 0x03) as u8,
        charging: state_flags & (1 << 21) != 0,
        fatal_error: ((state_flags & (1 << 20)) != 0
            || extra_flags & REFLOAT_RT_EXTRA_FATAL_ERROR != 0)
            .then_some(RefloatFatalError::FirmwareFault),
        darkride: state_flags & (1 << 17) != 0,
        wheelslip: state_flags & (1 << 16) != 0,
        stop_condition: ((state_flags >> 8) & 0x0f) as u8,
        sat: ((state_flags >> 12) & 0x0f) as u8,
        beep_reason: (state_flags & 0xff) as u8,
        values,
        runtime_values,
        charging_current,
        charging_voltage,
        active_alert_mask_low,
        active_alert_mask_high,
        firmware_fault_code,
    })
}

fn read_id_list(
    cursor: &mut Cursor<'_>,
) -> Result<
    ArrayVec<ArrayString<REFLOAT_MAX_FIELD_ID_LEN>, REFLOAT_MAX_REALTIME_FIELDS>,
    RefloatCodecError,
> {
    let count = cursor.read_u8()?;
    let mut output = ArrayVec::new();
    for _ in 0..count {
        output
            .try_push(cursor.read_string()?)
            .map_err(|_id| RefloatCodecError::TooManyItems)?;
    }
    Ok(output)
}

fn read_values(
    cursor: &mut Cursor<'_>,
    ids: &ArrayVec<ArrayString<REFLOAT_MAX_FIELD_ID_LEN>, REFLOAT_MAX_REALTIME_FIELDS>,
) -> Result<ArrayVec<RefloatRealtimeValue, REFLOAT_MAX_REALTIME_FIELDS>, RefloatCodecError> {
    let mut output = ArrayVec::new();
    for id in ids {
        output
            .try_push(RefloatRealtimeValue {
                id: *id,
                value: read_float16(cursor)?,
            })
            .map_err(|_value| RefloatCodecError::TooManyItems)?;
    }
    Ok(output)
}

fn read_float16(cursor: &mut Cursor<'_>) -> Result<f32, RefloatCodecError> {
    Ok(float16_to_f32(cursor.read_u16()?))
}

fn read_float_auto(cursor: &mut Cursor<'_>, use_f32: bool) -> Result<f32, RefloatCodecError> {
    if use_f32 {
        Ok(vesc_float32_auto_to_f32(cursor.read_u32()?))
    } else {
        read_float16(cursor)
    }
}

fn read_masked_float(
    cursor: &mut Cursor<'_>,
    mask: u32,
    bit: u32,
    use_f32: bool,
) -> Result<Option<f32>, RefloatCodecError> {
    if mask & bit == 0 {
        return Ok(None);
    }
    read_float_auto(cursor, use_f32).map(Some)
}

const fn refloat_extra_flags_have_fatal_error(extra_flags: Option<u8>) -> bool {
    match extra_flags {
        Some(flags) => flags & REFLOAT_RT_EXTRA_FATAL_ERROR != 0,
        None => false,
    }
}

#[allow(
    clippy::too_many_lines,
    reason = "Wire bitmask decoding mirrors Refloat cmd_realtime_data field order directly."
)]
fn parse_realtime_data_masked(
    bytes: &[u8],
) -> Result<RefloatMaskedRealtimeData, RefloatCodecError> {
    let mut cursor = Cursor::new(bytes);
    let control_flags = cursor.read_u8()?;
    let use_f32 = control_flags & REFLOAT_RT_CONTROL_FLOAT32 != 0;
    let mask1 = cursor.read_u32()?;
    // Bits 2..=5 and 31 are undefined/unsupported in this mask1 layout; reject rather than misalign.
    if mask1 & 0x8000_003c != 0 {
        return Err(RefloatCodecError::UnsupportedCommand);
    }
    let mask2 = cursor.read_u32()?;
    let time_ticks = cursor.read_u32()?;

    let extra_flags = if mask1 & REFLOAT_RT_MASK1_EXTRA_FLAGS != 0 {
        Some(cursor.read_u8()?)
    } else {
        None
    };

    let (
        package_state,
        package_mode,
        footpad_state,
        charging,
        fatal_error,
        darkride,
        wheelslip,
        stop_condition,
        sat,
        beep_reason,
    ) = if mask1 & REFLOAT_RT_MASK1_STATE_FLAGS != 0 {
        let state_flags = cursor.read_u32()?;
        (
            Some(((state_flags >> 24) & 0x0f) as u8),
            Some(((state_flags >> 28) & 0x0f) as u8),
            Some(((state_flags >> 22) & 0x03) as u8),
            state_flags & (1 << 21) != 0,
            (state_flags & (1 << 20) != 0 || refloat_extra_flags_have_fatal_error(extra_flags))
                .then_some(RefloatFatalError::FirmwareFault),
            state_flags & (1 << 17) != 0,
            state_flags & (1 << 16) != 0,
            ((state_flags >> 8) & 0x0f) as u8,
            ((state_flags >> 12) & 0x0f) as u8,
            (state_flags & 0xff) as u8,
        )
    } else {
        (
            None,
            None,
            None,
            false,
            refloat_extra_flags_have_fatal_error(extra_flags)
                .then_some(RefloatFatalError::FirmwareFault),
            false,
            false,
            0,
            0,
            0,
        )
    };

    let speed_kmh = read_masked_float(&mut cursor, mask1, REFLOAT_RT_MASK1_SPEED, use_f32)?;
    let _erpm = read_masked_float(&mut cursor, mask1, REFLOAT_RT_MASK1_ERPM, use_f32)?;
    let current = read_masked_float(&mut cursor, mask1, REFLOAT_RT_MASK1_CURRENT, use_f32)?;
    let _dir_current =
        read_masked_float(&mut cursor, mask1, REFLOAT_RT_MASK1_DIR_CURRENT, use_f32)?;
    let filt_current =
        read_masked_float(&mut cursor, mask1, REFLOAT_RT_MASK1_FILT_CURRENT, use_f32)?;
    let duty_cycle = read_masked_float(&mut cursor, mask1, REFLOAT_RT_MASK1_DUTY_CYCLE, use_f32)?;
    let batt_voltage = read_masked_float(
        &mut cursor,
        mask1,
        REFLOAT_RT_MASK1_BATTERY_VOLTAGE,
        use_f32,
    )?;
    let batt_current = read_masked_float(
        &mut cursor,
        mask1,
        REFLOAT_RT_MASK1_BATTERY_CURRENT,
        use_f32,
    )?;
    let battery_soc = read_masked_float(&mut cursor, mask1, REFLOAT_RT_MASK1_BATTERY_SOC, use_f32)?;
    let mosfet_temp = read_masked_float(&mut cursor, mask1, REFLOAT_RT_MASK1_MOSFET_TEMP, use_f32)?;
    let motor_temp = read_masked_float(&mut cursor, mask1, REFLOAT_RT_MASK1_MOTOR_TEMP, use_f32)?;
    let pitch = read_masked_float(&mut cursor, mask1, REFLOAT_RT_MASK1_PITCH, use_f32)?;
    let balance_pitch =
        read_masked_float(&mut cursor, mask1, REFLOAT_RT_MASK1_BALANCE_PITCH, use_f32)?;
    let roll = read_masked_float(&mut cursor, mask1, REFLOAT_RT_MASK1_ROLL, use_f32)?;
    let adc_left = read_masked_float(&mut cursor, mask1, REFLOAT_RT_MASK1_ADC_LEFT, use_f32)?;
    let adc_right = read_masked_float(&mut cursor, mask1, REFLOAT_RT_MASK1_ADC_RIGHT, use_f32)?;

    // Consume remaining mask1 optional float bits (22..=30) if requested by another client.
    for bit_index in 22_u32..=30_u32 {
        let _ignored = read_masked_float(&mut cursor, mask1, 1 << bit_index, use_f32)?;
    }

    let odometer_metres = if mask2 & REFLOAT_RT_MASK2_ODOMETER != 0 {
        Some(cursor.read_u32()?)
    } else {
        None
    };
    let distance_abs_metres =
        read_masked_float(&mut cursor, mask2, REFLOAT_RT_MASK2_DISTANCE_ABS, use_f32)?;

    Ok(RefloatMaskedRealtimeData {
        control_flags,
        mask1,
        mask2,
        time_ticks,
        extra_flags,
        package_state,
        package_mode,
        footpad_state,
        charging,
        fatal_error,
        darkride,
        wheelslip,
        stop_condition,
        sat,
        beep_reason,
        speed_kmh,
        current,
        filt_current,
        duty_cycle,
        batt_voltage,
        batt_current,
        battery_soc,
        mosfet_temp,
        motor_temp,
        pitch,
        balance_pitch,
        roll,
        adc_left,
        adc_right,
        odometer_metres,
        distance_abs_metres,
    })
}

pub(crate) fn parse_all_data(bytes: &[u8]) -> Result<RefloatAllData, RefloatCodecError> {
    let mut cursor = Cursor::new(bytes);
    let mode = cursor.read_u8()?;
    if mode == REFLOAT_ALLDATA_FAULT_MARKER {
        let fault_code = cursor.read_u8()?;
        return Ok(RefloatAllData {
            mode,
            fault_code: Some(fault_code),
            state_compat: 0,
            sat_compat: 0,
            switch_compat: 0,
            handtest: false,
            beep_reason: 0,
            adc_left: None,
            adc_right: None,
            pitch: None,
            balance_pitch: None,
            roll: None,
            batt_voltage: None,
            speed_mps: None,
            current: None,
            batt_current: None,
            duty_raw: None,
            distance_abs_metres: None,
            mosfet_temp: None,
            motor_temp: None,
            odometer_metres: None,
            battery_percent: None,
        });
    }

    let _balance_current = f32::from(cursor.read_i16()?) / 10.0;
    let balance_pitch = f32::from(cursor.read_i16()?) / 10.0;
    let roll = f32::from(cursor.read_i16()?) / 10.0;

    let state_sat = cursor.read_u8()?;
    let state_compat = state_sat & 0x0f;
    let sat_compat = (state_sat >> 4) & 0x0f;

    let switch_beep = cursor.read_u8()?;
    let switch_compat = switch_beep & 0x07;
    let handtest = (switch_beep & 0x08) != 0;
    let beep_reason = (switch_beep >> 4) & 0x0f;

    let adc_left = f32::from(cursor.read_u8()?) / 50.0;
    let adc_right = f32::from(cursor.read_u8()?) / 50.0;

    // Skip 6 packed setpoint bytes (setpoint, atr, brake_tilt, torque_tilt, turn_tilt, remote).
    let _setpoints = cursor.read_bytes(6)?;

    let pitch = f32::from(cursor.read_i16()?) / 10.0;
    let _booster = cursor.read_u8()?;

    let batt_voltage = f32::from(cursor.read_i16()?) / 10.0;
    let _erpm = cursor.read_i16()?;
    let speed_mps = f32::from(cursor.read_i16()?) / 10.0;
    let current = f32::from(cursor.read_i16()?) / 10.0;
    let batt_current = f32::from(cursor.read_i16()?) / 10.0;
    let duty_raw = f32::from(i16::from(cursor.read_u8()?) - 128) / 100.0;
    let _foc_id = cursor.read_u8()?;

    let (distance_abs_metres, mosfet_temp, motor_temp) = if mode >= 2 {
        let distance_abs = vesc_float32_auto_to_f32(cursor.read_u32()?);
        let mosfet = f32::from(cursor.read_u8()?) / 2.0;
        let motor = f32::from(cursor.read_u8()?) / 2.0;
        let _batt_temp = cursor.read_u8()?;
        (Some(distance_abs), Some(mosfet), Some(motor))
    } else {
        (None, None, None)
    };

    let (odometer_metres, battery_percent) = if mode >= 3 {
        let odometer = cursor.read_u32()?;
        let _ah = cursor.read_i16()?;
        let _ah_charged = cursor.read_i16()?;
        let _wh = cursor.read_i16()?;
        let _wh_charged = cursor.read_i16()?;
        let battery_pct = f32::from(cursor.read_u8()?) / 2.0;
        (Some(odometer), Some(battery_pct))
    } else {
        (None, None)
    };

    Ok(RefloatAllData {
        mode,
        fault_code: None,
        state_compat,
        sat_compat,
        switch_compat,
        handtest,
        beep_reason,
        adc_left: Some(adc_left),
        adc_right: Some(adc_right),
        pitch: Some(pitch),
        balance_pitch: Some(balance_pitch),
        roll: Some(roll),
        batt_voltage: Some(batt_voltage),
        speed_mps: Some(speed_mps),
        current: Some(current),
        batt_current: Some(batt_current),
        duty_raw: Some(duty_raw),
        distance_abs_metres,
        mosfet_temp,
        motor_temp,
        odometer_metres,
        battery_percent,
    })
}

pub(crate) fn vesc_float32_auto_to_f32(word: u32) -> f32 {
    let exponent = ((word >> 23) & 0xff).cast_signed();
    let sig_bits = word & 0x007f_ffff;
    let negative = (word & (1_u32 << 31)) != 0;
    if exponent == 0 && sig_bits == 0 {
        return 0.0;
    }
    let mut significand = (f64::from(sig_bits) / (8_388_608.0 * 2.0)) + 0.5;
    if negative {
        significand = -significand;
    }
    #[allow(
        clippy::cast_possible_truncation,
        reason = "Refloat float32_auto decodes into IEEE f32 range"
    )]
    let value = (significand * 2.0_f64.powi(exponent - 126)) as f32;
    value
}

fn read_fixed_string(bytes: &[u8]) -> Result<ArrayString<INFO_STRING_LEN>, RefloatCodecError> {
    let len = bytes
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(bytes.len());
    let string = core::str::from_utf8(bytes.get(..len).ok_or(RefloatCodecError::ShortPayload)?)
        .map_err(|_err| RefloatCodecError::InvalidString)?;
    let mut output = ArrayString::new();
    output
        .try_push_str(string)
        .map_err(|_err| RefloatCodecError::InvalidString)?;
    Ok(output)
}

fn read_u16_at(bytes: &[u8], offset: usize) -> Result<u16, RefloatCodecError> {
    let pair = bytes
        .get(offset..offset + 2)
        .ok_or(RefloatCodecError::IncompleteFrame)?;
    let array = <[u8; 2]>::try_from(pair).map_err(|_err| RefloatCodecError::IncompleteFrame)?;
    Ok(u16::from_be_bytes(array))
}

fn float16_to_f32(bits: u16) -> f32 {
    let sign = (u32::from(bits & 0x8000)) << 16;
    let exponent = u32::from((bits >> 10) & 0x1f);
    let fraction = u32::from(bits & 0x03ff);
    let output = match exponent {
        0 if fraction == 0 => sign,
        0 => {
            let mut frac = fraction;
            let mut exp = -14_i32;
            while frac & 0x0400 == 0 {
                frac <<= 1;
                exp -= 1;
            }
            frac &= 0x03ff;
            sign | (u32::try_from(exp + 127).unwrap_or(0) << 23) | (frac << 13)
        }
        _ => sign | ((exponent + 112) << 23) | (fraction << 13),
    };
    f32::from_bits(output)
}

struct Cursor<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> Cursor<'a> {
    const fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, offset: 0 }
    }

    fn remaining(&self) -> &'a [u8] {
        self.bytes.get(self.offset..).unwrap_or_default()
    }

    fn read_bytes(&mut self, len: usize) -> Result<&'a [u8], RefloatCodecError> {
        let end = self
            .offset
            .checked_add(len)
            .ok_or(RefloatCodecError::ShortPayload)?;
        let slice = self
            .bytes
            .get(self.offset..end)
            .ok_or(RefloatCodecError::ShortPayload)?;
        self.offset = end;
        Ok(slice)
    }

    fn read_u8(&mut self) -> Result<u8, RefloatCodecError> {
        let byte = self
            .bytes
            .get(self.offset)
            .copied()
            .ok_or(RefloatCodecError::ShortPayload)?;
        self.offset += 1;
        Ok(byte)
    }

    fn read_u16(&mut self) -> Result<u16, RefloatCodecError> {
        let bytes = self.read_bytes(2)?;
        let array = <[u8; 2]>::try_from(bytes).map_err(|_err| RefloatCodecError::ShortPayload)?;
        Ok(u16::from_be_bytes(array))
    }

    fn read_i16(&mut self) -> Result<i16, RefloatCodecError> {
        let bytes = self.read_bytes(2)?;
        let array = <[u8; 2]>::try_from(bytes).map_err(|_err| RefloatCodecError::ShortPayload)?;
        Ok(i16::from_be_bytes(array))
    }

    fn read_u32(&mut self) -> Result<u32, RefloatCodecError> {
        let bytes = self.read_bytes(4)?;
        let array = <[u8; 4]>::try_from(bytes).map_err(|_err| RefloatCodecError::ShortPayload)?;
        Ok(u32::from_be_bytes(array))
    }

    fn read_string(&mut self) -> Result<ArrayString<REFLOAT_MAX_FIELD_ID_LEN>, RefloatCodecError> {
        let len = usize::from(self.read_u8()?);
        let bytes = self.read_bytes(len)?;
        let string =
            core::str::from_utf8(bytes).map_err(|_err| RefloatCodecError::InvalidString)?;
        let mut output = ArrayString::new();
        output
            .try_push_str(string)
            .map_err(|_err| RefloatCodecError::InvalidString)?;
        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn crc16_matches_xmodem_golden_vectors() {
        assert_eq!(super::crc16_xmodem(b""), 0);
        assert_eq!(super::crc16_xmodem(b"123456789"), 0x31c3);
        assert_eq!(super::crc16_xmodem(&[0x00, 0x7f, 0x80, 0xff]), 0xf151);
        assert_eq!(super::crc16_xmodem(&[36, 101, 0, 2, 0]), 0x0247);
    }

    // Bit-serial division provides an independent oracle for the table-driven CRC.
    fn reference_crc16(bytes: &[u8]) -> u16 {
        let mut remainder = 0_u16;
        for byte in bytes {
            for bit in (0..8).rev() {
                let feedback = (remainder >> 15) ^ u16::from((byte >> bit) & 1);
                remainder <<= 1;
                if feedback != 0 {
                    remainder ^= 0x1021;
                }
            }
        }
        remainder
    }

    proptest! {
        #[test]
        fn crc16_matches_independent_reference_for_bounded_payloads(
            bytes in proptest::collection::vec(any::<u8>(), 0..=VESC_MAX_FRAME_LEN)
        ) {
            prop_assert_eq!(crc16_xmodem(&bytes), reference_crc16(&bytes));
        }
    }

    #[derive(Clone, Debug, PartialEq)]
    enum CapturedReply {
        Info(RefloatInfo),
        RealtimeFieldIds(Box<RefloatRealtimeFieldIds>),
        RealtimeData(Box<RefloatRealtimeData>),
        RealtimeDataMasked(Box<RefloatMaskedRealtimeData>),
        AllData(Box<RefloatAllData>),
    }

    #[test]
    fn encodes_refloat_info_request_as_vesc_custom_app_data() {
        let mut frame = ArrayVec::new();

        encode_refloat_request(RefloatReadOnlyRequest::Info, &mut frame).expect("request encodes");

        assert_eq!(frame.as_slice(), &[2, 5, 36, 101, 0, 2, 0, 2, 71, 3]);
    }

    #[test]
    fn decodes_refloat_info_v2_frame() {
        let frame = custom_app_frame(&info_payload());
        let mut decoder = RefloatStreamDecoder::new();

        let (_, replies) = feed_captured(&mut decoder, &frame).expect("decode succeeds");
        assert_eq!(
            replies.as_slice(),
            &[CapturedReply::Info(RefloatInfo {
                info_version: 2,
                flags: 0,
                package_name: fixed_string("Refloat"),
                package_major: 1,
                package_minor: 2,
                package_patch: 3,
                package_version_suffix: fixed_string("dev"),
                git_hash: 0x1234_5678,
                tick_rate_hz: 10_000,
                capabilities: 0x8000_0001,
                extra_flags: 0,
            })]
        );
    }

    #[test]
    fn discovers_realtime_ids_without_static_layout() {
        let frame = custom_app_frame(&ids_payload());
        let mut decoder = RefloatStreamDecoder::new();

        let (_, replies) = feed_captured(&mut decoder, &frame).expect("decode succeeds");
        assert!(matches!(
            replies.as_slice(),
            [CapturedReply::RealtimeFieldIds(_)]
        ));
        let ids = decoder.field_ids().expect("ids retained");
        assert_eq!(
            ids.always.as_slice(),
            &[field_id("motor.speed"), field_id("imu.roll")]
        );
        assert_eq!(ids.runtime.as_slice(), &[field_id("setpoint")]);
    }

    #[test]
    fn stream_decoder_reports_malformed_frame_with_following_valid_reply() {
        let mut decoder = RefloatStreamDecoder::new();
        let ids = custom_app_frame(&ids_payload());
        feed_captured(&mut decoder, &ids).expect("field ids decode");

        let valid = custom_app_frame(&realtime_payload());
        let mut corrupt = valid.clone();
        let checksum_index = corrupt.len() - 2;
        corrupt[checksum_index] ^= 0xff;
        let mut input = ArrayVec::<u8, REFLOAT_MAX_FRAME_LEN>::new();
        input.try_extend_from_slice(&corrupt).unwrap();
        input.try_extend_from_slice(&valid).unwrap();

        let (result, replies) = feed_captured(&mut decoder, &input).expect("valid reply survives");

        assert_eq!(
            result,
            RefloatStreamResult::Replies {
                count: 1,
                malformed_frames: true,
            }
        );
        assert_eq!(replies.len(), 1);
    }

    #[test]
    fn decodes_live_realtime_ids_long_frame() {
        let mut decoder = RefloatStreamDecoder::new();
        let mut result = RefloatStreamResult::Buffered;
        let mut replies = Vec::new();
        for chunk in live_realtime_ids_chunks() {
            (result, replies) = feed_captured(&mut decoder, chunk).expect("live ids chunk decodes");
        }

        assert_eq!(
            result,
            RefloatStreamResult::Replies {
                count: 1,
                malformed_frames: false,
            }
        );
        assert!(matches!(
            replies.as_slice(),
            [CapturedReply::RealtimeFieldIds(_)]
        ));
        let ids = decoder.field_ids().expect("ids retained");
        assert_eq!(ids.always.len(), 16);
        assert_eq!(ids.runtime.len(), 10);
        assert_eq!(
            ids.always.first().map(ArrayString::as_str),
            Some("motor.speed")
        );
        assert_eq!(
            ids.always.last().map(ArrayString::as_str),
            Some("remote.input")
        );
        assert_eq!(
            ids.runtime.first().map(ArrayString::as_str),
            Some("setpoint")
        );
        assert_eq!(
            ids.runtime.last().map(ArrayString::as_str),
            Some("booster.current")
        );
    }

    #[test]
    fn captured_refloat_field_ids_promote_and_reach_the_live_decoder() {
        use crate::{DeviceConnectionSession, DeviceDetectionEvent, ProtocolFamilyState};
        use cutout_core::{
            DeviceEvent, GattFingerprint, GattRoles, MonotonicMillisDto, SessionInputDto,
            SessionOutput, VerificationStatus,
        };
        let mut owner = DeviceConnectionSession::default();
        owner.begin_attempt("VESC BLE UART".into(), MonotonicTimestamp::new(0));
        let token = owner.snapshot().connection.token.unwrap();
        owner.session_state_mut().connection.connected(&token);
        let channel = crate::VESC_NOTIFY_CHANNEL;
        let service = crate::NORDIC_UART_SERVICE_CHANNEL;
        let gatt = [GattFingerprint {
            service,
            characteristic: channel,
            roles: GattRoles::empty().with_notify(),
            verification: VerificationStatus::HardwareVerified,
        }];
        let _ = owner.observe_for_attempt(&token, DeviceDetectionEvent::Gatt { gatt: &gatt });
        let chunks = live_realtime_ids_chunks();
        let (last, prefix) = chunks.split_last().unwrap();
        let mut detect = |bytes: &[u8]| {
            owner
                .observe_for_attempt(
                    &token,
                    DeviceDetectionEvent::NotificationOnChannel {
                        channel,
                        service: Some(service),
                        bytes,
                    },
                )
                .unwrap()
                .protocol
        };
        for chunk in prefix {
            assert_eq!(detect(chunk), ProtocolFamilyState::Unknown);
        }
        assert_eq!(detect(last), ProtocolFamilyState::Vesc);
        owner.resolve(&token, true, MonotonicTimestamp::new(1));
        let at = MonotonicMillisDto { milliseconds: 1 };
        let _ = owner
            .ingest(
                &token,
                &SessionInputDto::LinkUp {
                    monotonic_ms: at,
                    max_write_len: None,
                },
            )
            .unwrap();
        // CoreBluetooth forwards only the notification that completed detection.
        let mut telemetry = false;
        for chunk in core::iter::once(*last).chain(live_realtime_data_chunks()) {
            let step = owner
                .ingest(
                    &token,
                    &SessionInputDto::Notification {
                        service: Some(service.as_bytes()),
                        channel: channel.as_bytes(),
                        bytes: chunk.to_vec(),
                        monotonic_ms: at,
                    },
                )
                .unwrap();
            telemetry |= step.result.outputs.iter().any(|item| {
                matches!(item,
                    SessionOutput::Event(DeviceEvent::Telemetry(delta)) if delta.voltage.is_some()
                )
            });
        }
        assert!(
            telemetry,
            "command 31 requires the field table from command 32"
        );
        assert_eq!(
            owner.snapshot().identity.unwrap().vesc_application,
            Some(crate::VescApplicationDiscovery::Refloat)
        );
    }

    #[test]
    fn live_refloat_replay_chunk_modes_are_equivalent() {
        let captured = decode_live_refloat_captured_chunks();
        let whole = decode_live_refloat_whole_frames();
        let one_byte = decode_live_refloat_one_byte_chunks();

        assert_eq!(captured, whole);
        assert_eq!(captured, one_byte);
        assert!(matches!(
            captured.as_slice(),
            [
                CapturedReply::RealtimeFieldIds(_),
                CapturedReply::RealtimeData(_)
            ]
        ));
        let CapturedReply::RealtimeData(data) = &captured[1] else {
            panic!("expected realtime data");
        };
        assert_eq!(data.time_ticks, 3_111_813);
        assert_eq!(data.package_state, 2);
        assert_eq!(data.values.len(), 16);
        assert_eq!(
            data.values.get(6).map(|value| value.id.as_str()),
            Some("motor.batt_voltage")
        );
    }

    #[test]
    fn decodes_realtime_data_using_discovered_ids() {
        let mut decoder = RefloatStreamDecoder::new();
        decoder
            .feed_result(&custom_app_frame(&ids_payload()), |_| {})
            .expect("ids decode");

        let (_, replies) = feed_captured(&mut decoder, &custom_app_frame(&realtime_payload()))
            .expect("data decode");

        let [CapturedReply::RealtimeData(data)] = replies.as_slice() else {
            panic!("expected realtime data");
        };
        assert_eq!(data.mask, 0x4);
        assert_eq!(data.time_ticks, 42);
        assert_eq!(data.package_state, 3);
        assert_eq!(data.package_mode, 1);
        assert_eq!(data.footpad_state, 3);
        assert!(!data.charging);
        assert_eq!(data.fatal_error, Some(RefloatFatalError::FirmwareFault));
        assert!(!data.darkride);
        assert!(!data.wheelslip);
        assert_eq!(data.stop_condition, 6);
        assert_eq!(data.sat, 10);
        assert_eq!(data.beep_reason, 8);
        assert_eq!(data.values.len(), 2);
        assert_eq!(
            data.values.first().map(|value| value.id.as_str()),
            Some("motor.speed")
        );
        assert_eq!(data.values.first().map(|value| value.value), Some(1.0));
        assert_eq!(
            data.values.get(1).map(|value| value.id.as_str()),
            Some("imu.roll")
        );
        assert_eq!(data.values.get(1).map(|value| value.value), Some(-2.0));
        assert!(data.runtime_values.is_empty());
        assert_eq!(data.active_alert_mask_low, Some(0x0000_0004));
        assert_eq!(data.active_alert_mask_high, Some(0));
        assert_eq!(data.firmware_fault_code, Some(0));
    }

    #[test]
    fn decodes_full_nibbles_for_realtime_package_state_and_mode() {
        let mut decoder = RefloatStreamDecoder::new();
        decoder
            .feed_result(&custom_app_frame(&ids_payload()), |_| {})
            .expect("ids decode");
        let mut realtime = realtime_payload();
        realtime[8] = 0xBA;

        let (_, replies) =
            feed_captured(&mut decoder, &custom_app_frame(&realtime)).expect("data decode");

        let [CapturedReply::RealtimeData(data)] = replies.as_slice() else {
            panic!("expected realtime data");
        };
        assert_eq!(data.package_state, 10);
        assert_eq!(data.package_mode, 11);
    }

    #[test]
    fn realtime_data_reports_refloat_speed_without_board_profile() {
        let mut decoder = RefloatStreamDecoder::new();
        decoder
            .feed_result(&custom_app_frame(&ids_payload()), |_| {})
            .expect("ids decode");
        let (_, replies) = feed_captured(&mut decoder, &custom_app_frame(&realtime_payload()))
            .expect("data decode");
        let [CapturedReply::RealtimeData(data)] = replies.as_slice() else {
            panic!("expected realtime data");
        };

        assert_eq!(
            data.to_delta(MonotonicTimestamp::from_milliseconds(42), true)
                .speed,
            Some(Measured::reported(Speed::from_millimetres_per_second(278)))
        );
    }

    #[test]
    fn realtime_data_maps_refloat_1_3_short_field_ids() {
        let mut values = ArrayVec::new();
        for (id, value) in [
            ("speed", 36.0),
            ("current", 3.0),
            ("batt_current", -4.0),
            ("batt_voltage", 75.5),
            ("mosfet_temp", 32.0),
            ("motor_temp", 48.0),
            ("duty_cycle", 0.25),
            ("pitch", -1.5),
            ("balance_pitch", 0.5),
            ("roll", 2.0),
            ("adc_left", 3.12),
            ("adc_right", 3.08),
        ] {
            values.push(RefloatRealtimeValue {
                id: field_id(id),
                value,
            });
        }
        let data = RefloatRealtimeData {
            mask: 0,
            extra_flags: 0,
            time_ticks: 0,
            package_state: REFLOAT_PACKAGE_STATE_RUNNING,
            package_mode: 0,
            footpad_state: 3,
            charging: false,
            fatal_error: None,
            darkride: false,
            wheelslip: false,
            stop_condition: 0,
            sat: 0,
            beep_reason: 0,
            values,
            runtime_values: ArrayVec::new(),
            charging_current: None,
            charging_voltage: None,
            active_alert_mask_low: None,
            active_alert_mask_high: None,
            firmware_fault_code: None,
        };

        let delta = data.to_delta(MonotonicTimestamp::from_milliseconds(42), true);
        assert_eq!(
            delta
                .speed
                .map(|value| value.value.as_millimetres_per_second()),
            Some(10_000)
        );
        assert_eq!(
            delta.voltage.map(|value| value.value.as_millivolts()),
            Some(75_500)
        );
        assert_eq!(
            delta.pitch.map(|value| value.value.as_millidegrees()),
            Some(-1_500)
        );
        let footpad = delta.footpad.unwrap();
        assert_eq!(footpad.adc1.unwrap().milliunits, 3_120);
        assert_eq!(footpad.adc2.unwrap().milliunits, 3_080);
        assert_eq!(footpad.adc1.unwrap().scale_max_milliunits, Some(3300));
        assert_eq!(footpad.adc2.unwrap().scale_max_milliunits, Some(3300));
    }

    #[test]
    fn realtime_data_uses_filtered_current_when_raw_current_is_missing() {
        let mut data = realtime_data_fixture();
        data.values.push(RefloatRealtimeValue {
            id: field_id("filt_current"),
            value: 2.5,
        });

        assert_eq!(
            data.to_delta(MonotonicTimestamp::from_milliseconds(42), false)
                .motor_current
                .map(|value| value.value.as_milliamps()),
            Some(2_500)
        );
    }

    #[test]
    fn invalid_refloat_battery_current_is_not_projected_as_zero() {
        for value in [
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::MAX,
            -f32::MAX,
        ] {
            let mut data = realtime_data_fixture();
            data.values.push(RefloatRealtimeValue {
                id: field_id("batt_current"),
                value,
            });

            assert_eq!(
                data.to_delta(MonotonicTimestamp::from_milliseconds(42), true)
                    .battery_current,
                None,
                "invalid battery current {value:?} is omitted"
            );
        }
    }

    #[test]
    fn valid_zero_refloat_battery_current_projects_to_zero() {
        let mut data = realtime_data_fixture();
        data.values.push(RefloatRealtimeValue {
            id: field_id("batt_current"),
            value: 0.0,
        });

        assert_eq!(
            data.to_delta(MonotonicTimestamp::from_milliseconds(42), true)
                .battery_current
                .map(|reading| reading.value),
            Some(cutout_core::BatteryCurrent::Zero)
        );
    }

    #[test]
    fn finite_refloat_float16_keeps_extended_exponent_values_finite() {
        assert_eq!(float16_to_f32(0x7c00).to_bits(), 65_536.0_f32.to_bits());
        assert_eq!(float16_to_f32(0x7fff).to_bits(), 131_008.0_f32.to_bits());
        assert_eq!(float16_to_f32(0xfc00).to_bits(), (-65_536.0_f32).to_bits());
        assert_eq!(float16_to_f32(0xffff).to_bits(), (-131_008.0_f32).to_bits());
    }

    #[test]
    fn realtime_data_maps_named_refloat_fields_to_shared_telemetry() {
        let mut decoder = RefloatStreamDecoder::new();
        decoder
            .feed_result(&custom_app_frame(&telemetry_ids_payload()), |_| {})
            .expect("ids decode");
        let (_, replies) =
            feed_captured(&mut decoder, &custom_app_frame(&telemetry_values_payload()))
                .expect("data decode");
        let [CapturedReply::RealtimeData(data)] = replies.as_slice() else {
            panic!("expected realtime data");
        };

        let without_battery_current =
            data.to_delta(MonotonicTimestamp::from_milliseconds(42), false);
        assert_eq!(without_battery_current.battery_current, None);

        let delta = data.to_delta(MonotonicTimestamp::from_milliseconds(42), true);

        assert_eq!(
            delta.battery_current.map(|value| value.value),
            Some(cutout_core::BatteryCurrent::current_in(4_000))
        );
        assert_eq!(
            delta.voltage.map(|value| value.value.as_millivolts()),
            Some(75_500)
        );
        assert_eq!(
            delta.motor_current.map(|value| value.value.as_milliamps()),
            Some(3_000)
        );
        assert_eq!(
            delta
                .controller_temperature
                .map(|value| value.value.as_millicelsius()),
            Some(32_000)
        );
        assert_eq!(
            delta
                .motor_temperature
                .map(|value| value.value.as_millicelsius()),
            Some(48_000)
        );
        assert_eq!(
            delta.pwm.map(|value| value.value.as_permille()),
            cutout_core::TelemetryFieldUpdate::Set(250)
        );
        assert_eq!(
            delta.pitch.map(|value| value.value.as_millidegrees()),
            Some(4_000)
        );
        assert_eq!(
            delta.roll.map(|value| value.value.as_millidegrees()),
            Some(-2_000)
        );
        assert_eq!(
            delta.footpad,
            Some(FootpadTelemetryPatch {
                contact: Some(FootpadContactObservation {
                    state: 3,
                    contact_state: Some(FootpadContactState::Both),
                }),
                adc1: Some(FootpadAdcReading {
                    milliunits: 1_250,
                    scale_max_milliunits: Some(3300),
                }),
                adc2: Some(FootpadAdcReading {
                    milliunits: 875,
                    scale_max_milliunits: Some(3300),
                }),
            })
        );
        assert_eq!(delta.operating_state, Some(RideOperatingState::Riding));
    }

    #[test]
    fn refloat_footpad_contact_state_decodes_documented_states() {
        assert_eq!(
            refloat_footpad_contact_state(0),
            Some(FootpadContactState::None)
        );
        assert_eq!(
            refloat_footpad_contact_state(1),
            Some(FootpadContactState::Left)
        );
        assert_eq!(
            refloat_footpad_contact_state(2),
            Some(FootpadContactState::Right)
        );
        assert_eq!(
            refloat_footpad_contact_state(3),
            Some(FootpadContactState::Both)
        );
        assert_eq!(refloat_footpad_contact_state(4), None);
    }

    #[test]
    fn realtime_data_maps_refloat_state_and_documented_warnings() {
        let mut data = realtime_data_fixture();

        let delta = data.to_delta(MonotonicTimestamp::from_milliseconds(42), false);

        assert_eq!(delta.operating_state, Some(RideOperatingState::Parked));
        assert_eq!(delta.refloat_warning, Some(RideWarning::None));
        assert_eq!(delta.ride_stop_reason, Some(RideStopReason::None));

        data.beep_reason = REFLOAT_BEEP_DUTY;
        for (stop_condition, reason) in [
            (1, RideStopReason::Pitch),
            (2, RideStopReason::Roll),
            (3, RideStopReason::SwitchHalf),
            (4, RideStopReason::SwitchFull),
            (5, RideStopReason::Reverse),
            (6, RideStopReason::QuickStop),
            (u8::MAX, RideStopReason::None),
        ] {
            data.stop_condition = stop_condition;
            let delta = data.to_delta(MonotonicTimestamp::from_milliseconds(42), false);
            assert_eq!(
                delta.ride_stop_reason,
                Some(reason),
                "stop {stop_condition}"
            );
            if reason != RideStopReason::None {
                assert_eq!(delta.refloat_warning, Some(RideWarning::None));
            }
        }

        data.package_state = 3;
        data.stop_condition = 0;
        for (beep_reason, warning) in [
            (1, RideWarning::LowVoltage),
            (2, RideWarning::HighVoltage),
            (3, RideWarning::MosfetTemperature),
            (4, RideWarning::MotorTemperature),
            (5, RideWarning::Current),
            (REFLOAT_BEEP_DUTY, RideWarning::DutyPushback),
            (REFLOAT_BEEP_PUSHBACK_SPEED, RideWarning::SpeedPushback),
            (REFLOAT_BEEP_BMS_ERROR, RideWarning::BmsConnection),
            (7, RideWarning::Sensors),
            (8, RideWarning::LowBattery),
            (9, RideWarning::None),
            (10, RideWarning::Error),
            (12, RideWarning::Unknown),
            (19, RideWarning::Error),
            (u8::MAX, RideWarning::Unknown),
        ] {
            data.beep_reason = beep_reason;
            let delta = data.to_delta(MonotonicTimestamp::from_milliseconds(43), false);
            assert_eq!(delta.operating_state, Some(RideOperatingState::Riding));
            assert_eq!(
                delta.refloat_warning,
                Some(warning),
                "beep reason {beep_reason}"
            );
        }

        data.beep_reason = 0;
        data.fatal_error = Some(RefloatFatalError::FirmwareFault);
        let delta = data.to_delta(MonotonicTimestamp::from_milliseconds(44), false);
        assert_eq!(delta.refloat_warning, Some(RideWarning::Error));

        data.fatal_error = None;
        data.wheelslip = true;
        let delta = data.to_delta(MonotonicTimestamp::from_milliseconds(45), false);
        assert_eq!(delta.refloat_warning, Some(RideWarning::Wheelslip));

        data.wheelslip = false;
        for (sat, warning) in [
            (REFLOAT_SAT_PUSHBACK_SPEED, RideWarning::SpeedPushback),
            (6, RideWarning::DutyPushback),
            (REFLOAT_SAT_PUSHBACK_ERROR, RideWarning::Error),
            (10, RideWarning::HighVoltage),
            (11, RideWarning::LowVoltage),
            (12, RideWarning::TemperaturePushback),
        ] {
            data.sat = sat;
            let delta = data.to_delta(MonotonicTimestamp::from_milliseconds(45), false);
            assert_eq!(delta.refloat_warning, Some(warning), "SAT {sat}");
        }
    }

    fn realtime_data_fixture() -> RefloatRealtimeData {
        RefloatRealtimeData {
            mask: 0,
            extra_flags: 0,
            time_ticks: 0,
            package_state: 2,
            package_mode: 0,
            footpad_state: 0,
            charging: false,
            fatal_error: None,
            darkride: false,
            wheelslip: false,
            stop_condition: 0,
            sat: 0,
            beep_reason: 0,
            values: ArrayVec::new(),
            runtime_values: ArrayVec::new(),
            charging_current: None,
            charging_voltage: None,
            active_alert_mask_low: None,
            active_alert_mask_high: None,
            firmware_fault_code: None,
        }
    }

    fn masked_realtime_data_fixture() -> RefloatMaskedRealtimeData {
        RefloatMaskedRealtimeData {
            control_flags: 0,
            mask1: REFLOAT_RT_MASK1_STATE_FLAGS,
            mask2: 0,
            time_ticks: 0,
            extra_flags: Some(0),
            package_state: Some(3),
            package_mode: Some(0),
            footpad_state: Some(3),
            charging: false,
            fatal_error: None,
            darkride: false,
            wheelslip: false,
            stop_condition: 0,
            sat: 0,
            beep_reason: 0,
            speed_kmh: None,
            current: None,
            filt_current: None,
            duty_cycle: None,
            batt_voltage: None,
            batt_current: None,
            battery_soc: None,
            mosfet_temp: None,
            motor_temp: None,
            pitch: None,
            balance_pitch: None,
            roll: None,
            adc_left: None,
            adc_right: None,
            odometer_metres: None,
            distance_abs_metres: None,
        }
    }

    #[test]
    fn realtime_state_clears_refloat_fault_code_only_when_fatal_state_is_clear() {
        use cutout_core::{TelemetryFieldUpdate, TelemetrySnapshot};

        let mut snapshot = TelemetrySnapshot::default();
        let fault = parse_all_data(&[REFLOAT_ALLDATA_FAULT_MARKER, 0x35])
            .expect("fault all-data decodes")
            .to_delta(MonotonicTimestamp::from_milliseconds(1), false);
        assert_eq!(fault.refloat_fault_code, TelemetryFieldUpdate::Set(0x35));
        snapshot.apply_delta(fault);
        assert_eq!(snapshot.refloat_fault_code(), Some(0x35));

        let masked = masked_realtime_data_fixture();
        let healthy_masked = masked.to_delta(MonotonicTimestamp::from_milliseconds(2), false);
        assert_eq!(healthy_masked.refloat_warning, Some(RideWarning::None));
        assert_eq!(
            healthy_masked.refloat_fault_code,
            TelemetryFieldUpdate::Invalid
        );
        snapshot.apply_delta(healthy_masked);
        assert_eq!(snapshot.refloat_fault_code(), None);

        let fault = TelemetryFieldUpdate::Set(0x42);
        snapshot.apply_delta(TelemetryDelta {
            refloat_warning: Some(RideWarning::Error),
            refloat_fault_code: fault,
            ..TelemetryDelta::empty(MonotonicTimestamp::from_milliseconds(3))
        });
        let mut active_masked = masked.clone();
        active_masked.fatal_error = Some(RefloatFatalError::FirmwareFault);
        let active_masked = active_masked.to_delta(MonotonicTimestamp::from_milliseconds(4), false);
        assert_eq!(
            active_masked.refloat_fault_code,
            TelemetryFieldUpdate::Unchanged
        );
        snapshot.apply_delta(active_masked);
        assert_eq!(snapshot.refloat_fault_code(), Some(0x42));

        let mut partial_masked = masked.clone();
        partial_masked.mask1 = REFLOAT_RT_MASK1_EXTRA_FLAGS;
        partial_masked.package_state = None;
        let partial_masked =
            partial_masked.to_delta(MonotonicTimestamp::from_milliseconds(5), false);
        assert_eq!(
            partial_masked.refloat_fault_code,
            TelemetryFieldUpdate::Unchanged
        );
        snapshot.apply_delta(partial_masked);
        assert_eq!(snapshot.refloat_fault_code(), Some(0x42));

        let mut regular = realtime_data_fixture();
        regular.fatal_error = Some(RefloatFatalError::FirmwareFault);
        regular.firmware_fault_code = Some(0x51);
        let active_regular = regular.to_delta(MonotonicTimestamp::from_milliseconds(5), false);
        assert_eq!(
            active_regular.refloat_fault_code,
            TelemetryFieldUpdate::Set(0x51)
        );
        snapshot.apply_delta(active_regular);
        assert_eq!(snapshot.refloat_fault_code(), Some(0x51));

        regular.fatal_error = None;
        regular.firmware_fault_code = None;
        let healthy_regular = regular.to_delta(MonotonicTimestamp::from_milliseconds(6), false);
        assert_eq!(
            healthy_regular.refloat_fault_code,
            TelemetryFieldUpdate::Invalid
        );
        snapshot.apply_delta(healthy_regular);
        assert_eq!(snapshot.refloat_fault_code(), None);

        regular.fatal_error = Some(RefloatFatalError::FirmwareFault);
        let active_regular = regular.to_delta(MonotonicTimestamp::from_milliseconds(7), false);
        assert_eq!(
            active_regular.refloat_fault_code,
            TelemetryFieldUpdate::Unchanged
        );
        snapshot.apply_delta(TelemetryDelta {
            refloat_fault_code: TelemetryFieldUpdate::Set(0x61),
            ..TelemetryDelta::empty(MonotonicTimestamp::from_milliseconds(8))
        });
        snapshot.apply_delta(active_regular);
        assert_eq!(snapshot.refloat_fault_code(), Some(0x61));
    }

    #[test]
    fn masked_extra_fatal_flag_is_preserved_when_state_fatal_bit_is_clear() {
        use cutout_core::TelemetryFieldUpdate;

        fn payload(mask1: u32, state_flags: Option<u32>) -> ArrayVec<u8, 32> {
            let mut bytes = ArrayVec::<u8, 32>::new();
            bytes.push(0);
            bytes
                .try_extend_from_slice(&mask1.to_be_bytes())
                .expect("mask one fits");
            bytes
                .try_extend_from_slice(&0_u32.to_be_bytes())
                .expect("mask two fits");
            bytes
                .try_extend_from_slice(&1_u32.to_be_bytes())
                .expect("tick fits");
            bytes.push(1 << 3);
            if let Some(flags) = state_flags {
                bytes
                    .try_extend_from_slice(&flags.to_be_bytes())
                    .expect("state flags fit");
            }
            bytes
        }

        for (mask1, state_flags) in [
            (
                REFLOAT_RT_MASK1_EXTRA_FLAGS | REFLOAT_RT_MASK1_STATE_FLAGS,
                Some(0),
            ),
            (REFLOAT_RT_MASK1_EXTRA_FLAGS, None),
        ] {
            let parsed = parse_realtime_data_masked(&payload(mask1, state_flags))
                .expect("masked frame decodes");
            assert_eq!(parsed.package_state, state_flags.map(|_| 0));
            assert_eq!(parsed.fatal_error, Some(RefloatFatalError::FirmwareFault));
            let delta = parsed.to_delta(MonotonicTimestamp::from_milliseconds(1), false);
            assert_eq!(delta.refloat_warning, Some(RideWarning::Error));
            assert_eq!(delta.refloat_fault_code, TelemetryFieldUpdate::Unchanged);
        }
    }

    #[test]
    fn realtime_data_maps_refloat_operating_modes() {
        let mut data = realtime_data_fixture();
        assert_eq!(
            data.to_delta(MonotonicTimestamp::from_milliseconds(45), false)
                .operating_mode,
            Some(RideOperatingMode::Normal)
        );
        data.darkride = true;
        assert_eq!(
            data.to_delta(MonotonicTimestamp::from_milliseconds(45), false)
                .operating_mode,
            Some(RideOperatingMode::Darkride)
        );
        data.darkride = false;
        for (package_mode, mode) in [
            (1, RideOperatingMode::Handtest),
            (2, RideOperatingMode::Flywheel),
            (u8::MAX, RideOperatingMode::Unknown),
        ] {
            data.package_mode = package_mode;
            assert_eq!(
                data.to_delta(MonotonicTimestamp::from_milliseconds(45), false)
                    .operating_mode,
                Some(mode)
            );
        }
    }

    #[test]
    fn realtime_data_requires_discovered_ids() {
        let mut decoder = RefloatStreamDecoder::new();

        assert_eq!(
            decoder.feed_result(&custom_app_frame(&realtime_payload()), |_| {}),
            Err(RefloatCodecError::MissingRealtimeFieldIds)
        );
    }

    #[test]
    fn ignores_foreign_vesc_frame_and_decodes_following_refloat_frame() {
        let foreign = [2, 1, 1, 0x10, 0x21, 3];
        let refloat = custom_app_frame(&ids_payload());
        let mut bytes = Vec::from(foreign);
        bytes.extend_from_slice(&refloat);
        let mut decoder = RefloatStreamDecoder::new();

        let (_, replies) = feed_captured(&mut decoder, &bytes).expect("mixed stream decodes");

        assert!(matches!(
            replies.as_slice(),
            [CapturedReply::RealtimeFieldIds(_)]
        ));
    }

    #[test]
    fn oversized_frame_does_not_block_following_refloat_frame() {
        let refloat = custom_app_frame(&ids_payload());
        let mut bytes = vec![FRAME_START_LONG, 0xff, 0xff];
        bytes.extend_from_slice(&refloat);
        let mut decoder = RefloatStreamDecoder::new();

        let (_, replies) = feed_captured(&mut decoder, &bytes).expect("decoder recovers");

        assert!(matches!(
            replies.as_slice(),
            [CapturedReply::RealtimeFieldIds(_)]
        ));
    }

    fn custom_app_frame(app_data: &[u8]) -> ArrayVec<u8, VESC_MAX_FRAME_LEN> {
        let mut frame = ArrayVec::new();
        encode_custom_app_frame(app_data, &mut frame).expect("frame encodes");
        frame
    }

    fn compact_all_data_mode1_frame(
        switch_compat: u8,
        adc_left: u8,
        adc_right: u8,
    ) -> ArrayVec<u8, VESC_MAX_FRAME_LEN> {
        let mut app_data = ArrayVec::<u8, 64>::new();
        app_data
            .try_extend_from_slice(&[
                REFLOAT_PACKAGE_INTERFACE_ID,
                REFLOAT_COMMAND_GET_ALLDATA,
                1, // mode 1
            ])
            .expect("header fits");
        app_data
            .try_extend_from_slice(&[0; 6])
            .expect("base angles and current fit");
        app_data.push(0); // state/sat
        app_data.push(switch_compat);
        app_data.push(adc_left);
        app_data.push(adc_right);
        app_data
            .try_extend_from_slice(&[0; 6])
            .expect("setpoints fit");
        app_data.try_extend_from_slice(&[0; 2]).expect("pitch fits");
        app_data.push(0); // booster
        app_data
            .try_extend_from_slice(&[0; 12])
            .expect("remaining base fields fit");
        custom_app_frame(&app_data)
    }

    fn info_payload() -> ArrayVec<u8, VESC_MAX_FRAME_LEN> {
        let mut payload = ArrayVec::new();
        payload
            .try_extend_from_slice(&[101, 0, 2, 0])
            .expect("header fits");
        append_fixed(&mut payload, "Refloat");
        payload
            .try_extend_from_slice(&[1, 2, 3])
            .expect("version fits");
        append_fixed(&mut payload, "dev");
        payload
            .try_extend_from_slice(&0x1234_5678_u32.to_be_bytes())
            .expect("git hash fits");
        payload
            .try_extend_from_slice(&10_000_u32.to_be_bytes())
            .expect("tick rate fits");
        payload
            .try_extend_from_slice(&0x8000_0001_u32.to_be_bytes())
            .expect("capabilities fit");
        payload.try_push(0).expect("extra flags fit");
        payload
    }

    fn ids_payload() -> ArrayVec<u8, VESC_MAX_FRAME_LEN> {
        let mut payload = ArrayVec::new();
        payload
            .try_extend_from_slice(&[101, 32, 2])
            .expect("header fits");
        append_string(&mut payload, "motor.speed");
        append_string(&mut payload, "imu.roll");
        payload.try_push(1).expect("runtime count fits");
        append_string(&mut payload, "setpoint");
        payload
    }

    fn realtime_payload() -> ArrayVec<u8, VESC_MAX_FRAME_LEN> {
        let mut payload = ArrayVec::new();
        payload
            .try_extend_from_slice(&[101, 31, 0x4, 0])
            .expect("header fits");
        payload
            .try_extend_from_slice(&42_u32.to_be_bytes())
            .expect("time fits");
        payload
            .try_extend_from_slice(&0x13d0_a608_u32.to_be_bytes())
            .expect("state fits");
        payload
            .try_extend_from_slice(&0x3c00_u16.to_be_bytes())
            .expect("value fits");
        payload
            .try_extend_from_slice(&0xc000_u16.to_be_bytes())
            .expect("value fits");
        payload
            .try_extend_from_slice(&0x0000_0004_u32.to_be_bytes())
            .expect("alerts fit");
        payload
            .try_extend_from_slice(&0_u32.to_be_bytes())
            .expect("alerts fit");
        payload.try_push(0).expect("fault fits");
        payload
    }

    fn telemetry_ids_payload() -> ArrayVec<u8, VESC_MAX_FRAME_LEN> {
        let mut payload = ArrayVec::new();
        payload
            .try_extend_from_slice(&[101, 32, 11])
            .expect("header fits");
        for id in [
            "motor.speed",
            "motor.current",
            "motor.batt_current",
            "motor.batt_voltage",
            "motor.mosfet_temp",
            "motor.motor_temp",
            "motor.duty_cycle",
            "imu.pitch",
            "imu.roll",
            "footpad.adc1",
            "footpad.adc2",
        ] {
            append_string(&mut payload, id);
        }
        payload.try_push(0).expect("runtime count fits");
        payload
    }

    fn telemetry_values_payload() -> ArrayVec<u8, VESC_MAX_FRAME_LEN> {
        let mut payload = ArrayVec::new();
        payload
            .try_extend_from_slice(&[101, 31, 0x4, 0])
            .expect("header fits");
        payload
            .try_extend_from_slice(&42_u32.to_be_bytes())
            .expect("time fits");
        payload
            .try_extend_from_slice(&0x13c0_a608_u32.to_be_bytes())
            .expect("state fits");
        for half in [
            0x3c00_u16, // 1.0 m/s
            0x4200_u16, // 3.0 A motor
            0xc400_u16, // -4.0 A battery
            0x54b8_u16, // 75.5 V battery
            0x5000_u16, // 32 C controller
            0x5200_u16, // 48 C motor
            0x3400_u16, // 0.25 duty
            0x4400_u16, // 4 degrees pitch
            0xc000_u16, // -2 degrees roll
            0x3d00_u16, // 1.25 adc1
            0x3b00_u16, // 0.875 adc2
        ] {
            payload
                .try_extend_from_slice(&half.to_be_bytes())
                .expect("value fits");
        }
        payload
            .try_extend_from_slice(&0_u32.to_be_bytes())
            .expect("alerts fit");
        payload
            .try_extend_from_slice(&0_u32.to_be_bytes())
            .expect("alerts fit");
        payload.try_push(0).expect("fault fits");
        payload
    }

    fn append_fixed(payload: &mut ArrayVec<u8, VESC_MAX_FRAME_LEN>, string: &str) {
        let mut bytes = [0_u8; INFO_STRING_LEN];
        for (slot, byte) in bytes.iter_mut().zip(string.as_bytes()) {
            *slot = *byte;
        }
        payload.try_extend_from_slice(&bytes).expect("string fits");
    }

    fn append_string(payload: &mut ArrayVec<u8, VESC_MAX_FRAME_LEN>, string: &str) {
        payload
            .try_push(u8::try_from(string.len()).expect("fixture string length fits"))
            .expect("string length fits");
        payload
            .try_extend_from_slice(string.as_bytes())
            .expect("string fits");
    }

    fn fixed_string(value: &str) -> ArrayString<INFO_STRING_LEN> {
        let mut output = ArrayString::new();
        output.try_push_str(value).expect("fixture string fits");
        output
    }

    fn field_id(value: &str) -> ArrayString<REFLOAT_MAX_FIELD_ID_LEN> {
        let mut output = ArrayString::new();
        output.try_push_str(value).expect("fixture string fits");
        output
    }

    const LIVE_IDS_CHUNK_0: [u8; 3] = hex_literal::hex!("030196");
    const LIVE_IDS_CHUNK_1: [u8; 20] =
        hex_literal::hex!("246520100b6d6f746f722e73706565640a6d6f74");
    const LIVE_IDS_CHUNK_2: [u8; 20] =
        hex_literal::hex!("6f722e6572706d0d6d6f746f722e63757272656e");
    const LIVE_IDS_CHUNK_3: [u8; 20] =
        hex_literal::hex!("74116d6f746f722e6469725f63757272656e7412");
    const LIVE_IDS_CHUNK_4: [u8; 20] =
        hex_literal::hex!("6d6f746f722e66696c745f63757272656e74106d");
    const LIVE_IDS_CHUNK_5: [u8; 20] =
        hex_literal::hex!("6f746f722e647574795f6379636c65126d6f746f");
    const LIVE_IDS_CHUNK_6: [u8; 20] =
        hex_literal::hex!("722e626174745f766f6c74616765126d6f746f72");
    const LIVE_IDS_CHUNK_7: [u8; 20] =
        hex_literal::hex!("2e626174745f63757272656e74116d6f746f722e");
    const LIVE_IDS_CHUNK_8: [u8; 20] =
        hex_literal::hex!("6d6f736665745f74656d70106d6f746f722e6d6f");
    const LIVE_IDS_CHUNK_9: [u8; 20] =
        hex_literal::hex!("746f725f74656d7009696d752e70697463681169");
    const LIVE_IDS_CHUNK_10: [u8; 20] =
        hex_literal::hex!("6d752e62616c616e63655f706974636808696d75");
    const LIVE_IDS_CHUNK_11: [u8; 20] =
        hex_literal::hex!("2e726f6c6c0c666f6f747061642e616463310c66");
    const LIVE_IDS_CHUNK_12: [u8; 20] =
        hex_literal::hex!("6f6f747061642e616463320c72656d6f74652e69");
    const LIVE_IDS_CHUNK_13: [u8; 20] =
        hex_literal::hex!("6e7075740a08736574706f696e740c6174722e73");
    const LIVE_IDS_CHUNK_14: [u8; 20] =
        hex_literal::hex!("6574706f696e74136272616b655f74696c742e73");
    const LIVE_IDS_CHUNK_15: [u8; 20] =
        hex_literal::hex!("6574706f696e7414746f727175655f74696c742e");
    const LIVE_IDS_CHUNK_16: [u8; 20] =
        hex_literal::hex!("736574706f696e74127475726e5f74696c742e73");
    const LIVE_IDS_CHUNK_17: [u8; 20] =
        hex_literal::hex!("6574706f696e740f72656d6f74652e736574706f");
    const LIVE_IDS_CHUNK_18: [u8; 20] =
        hex_literal::hex!("696e740f62616c616e63655f63757272656e740e");
    const LIVE_IDS_CHUNK_19: [u8; 20] =
        hex_literal::hex!("6174722e616363656c5f646966660f6174722e73");
    const LIVE_IDS_CHUNK_20: [u8; 20] =
        hex_literal::hex!("706565645f626f6f73740f626f6f737465722e63");
    const LIVE_IDS_CHUNK_21: [u8; 6] = hex_literal::hex!("757272656e74");
    const LIVE_IDS_CHUNK_22: [u8; 3] = hex_literal::hex!("7b8503");

    fn live_realtime_ids_chunks() -> [&'static [u8]; 23] {
        [
            &LIVE_IDS_CHUNK_0,
            &LIVE_IDS_CHUNK_1,
            &LIVE_IDS_CHUNK_2,
            &LIVE_IDS_CHUNK_3,
            &LIVE_IDS_CHUNK_4,
            &LIVE_IDS_CHUNK_5,
            &LIVE_IDS_CHUNK_6,
            &LIVE_IDS_CHUNK_7,
            &LIVE_IDS_CHUNK_8,
            &LIVE_IDS_CHUNK_9,
            &LIVE_IDS_CHUNK_10,
            &LIVE_IDS_CHUNK_11,
            &LIVE_IDS_CHUNK_12,
            &LIVE_IDS_CHUNK_13,
            &LIVE_IDS_CHUNK_14,
            &LIVE_IDS_CHUNK_15,
            &LIVE_IDS_CHUNK_16,
            &LIVE_IDS_CHUNK_17,
            &LIVE_IDS_CHUNK_18,
            &LIVE_IDS_CHUNK_19,
            &LIVE_IDS_CHUNK_20,
            &LIVE_IDS_CHUNK_21,
            &LIVE_IDS_CHUNK_22,
        ]
    }

    const LIVE_DATA_CHUNK_0: [u8; 2] = hex_literal::hex!("0236");
    const LIVE_DATA_CHUNK_1: [u8; 20] =
        hex_literal::hex!("24651f0406002f7b850200000080008000000080");
    const LIVE_DATA_CHUNK_2: [u8; 20] =
        hex_literal::hex!("0000000bc553bc00004e834ddc4aea4ae73cdf1a");
    const LIVE_DATA_CHUNK_3: [u8; 14] = hex_literal::hex!("9a1a9a0000000000000000000000");
    const LIVE_DATA_CHUNK_4: [u8; 3] = hex_literal::hex!("9aca03");

    fn live_realtime_data_chunks() -> [&'static [u8]; 5] {
        [
            &LIVE_DATA_CHUNK_0,
            &LIVE_DATA_CHUNK_1,
            &LIVE_DATA_CHUNK_2,
            &LIVE_DATA_CHUNK_3,
            &LIVE_DATA_CHUNK_4,
        ]
    }

    fn decode_live_refloat_captured_chunks() -> Vec<CapturedReply> {
        let mut decoder = RefloatStreamDecoder::new();
        let mut output = Vec::new();
        for chunk in live_realtime_ids_chunks()
            .into_iter()
            .chain(live_realtime_data_chunks())
        {
            collect_replies(&mut decoder, chunk, &mut output);
        }
        output
    }

    fn decode_live_refloat_whole_frames() -> Vec<CapturedReply> {
        let ids = concat_chunks(&live_realtime_ids_chunks());
        let data = concat_chunks(&live_realtime_data_chunks());
        let mut decoder = RefloatStreamDecoder::new();
        let mut output = Vec::new();
        collect_replies(&mut decoder, ids.as_slice(), &mut output);
        collect_replies(&mut decoder, data.as_slice(), &mut output);
        output
    }

    fn decode_live_refloat_one_byte_chunks() -> Vec<CapturedReply> {
        let ids = concat_chunks(&live_realtime_ids_chunks());
        let data = concat_chunks(&live_realtime_data_chunks());
        let mut decoder = RefloatStreamDecoder::new();
        let mut output = Vec::new();
        for byte in ids.iter().chain(data.iter()) {
            collect_replies(&mut decoder, core::slice::from_ref(byte), &mut output);
        }
        output
    }

    fn collect_replies(
        decoder: &mut RefloatStreamDecoder,
        chunk: &[u8],
        output: &mut Vec<CapturedReply>,
    ) {
        let (_, replies) = feed_captured(decoder, chunk).expect("live replay decodes");
        output.extend(replies);
    }

    fn feed_captured(
        decoder: &mut RefloatStreamDecoder,
        bytes: &[u8],
    ) -> Result<(RefloatStreamResult, Vec<CapturedReply>), RefloatCodecError> {
        let mut replies = Vec::new();
        let result = decoder.feed_result(bytes, |reply| {
            replies.push(match reply {
                RefloatReply::Info(info) => CapturedReply::Info(info.clone()),
                RefloatReply::RealtimeFieldIds(ids) => {
                    CapturedReply::RealtimeFieldIds(Box::new(ids.clone()))
                }
                RefloatReply::RealtimeData(data) => {
                    CapturedReply::RealtimeData(Box::new(data.clone()))
                }
                RefloatReply::RealtimeDataMasked(data) => {
                    CapturedReply::RealtimeDataMasked(Box::new(data.clone()))
                }
                RefloatReply::AllData(data) => CapturedReply::AllData(Box::new(data.clone())),
            });
        })?;
        Ok((result, replies))
    }

    #[test]
    fn encodes_and_decodes_masked_realtime_data_with_pitch_roll_odometer_trip_and_soc() {
        let mut request = ArrayVec::new();
        encode_refloat_request(RefloatReadOnlyRequest::RealtimeDataMasked, &mut request)
            .expect("masked request encodes");
        assert_eq!(request[0], FRAME_START_SHORT);
        assert_eq!(request[2], VESC_COMM_CUSTOM_APP_DATA);
        assert_eq!(request[3], REFLOAT_PACKAGE_INTERFACE_ID);
        assert_eq!(request[4], REFLOAT_COMMAND_REALTIME_DATA_MASKED);
        assert_eq!(request[5], REFLOAT_RT_CONTROL_FLOAT32);

        let mut app_data = ArrayVec::<u8, 256>::new();
        app_data.push(REFLOAT_PACKAGE_INTERFACE_ID);
        app_data.push(REFLOAT_COMMAND_REALTIME_DATA_MASKED);
        app_data.push(REFLOAT_RT_CONTROL_FLOAT32);
        app_data
            .try_extend_from_slice(&REFLOAT_RT_DEFAULT_MASK1.to_be_bytes())
            .expect("mask1 fits");
        app_data
            .try_extend_from_slice(&REFLOAT_RT_DEFAULT_MASK2.to_be_bytes())
            .expect("mask2 fits");
        app_data
            .try_extend_from_slice(&12_345_u32.to_be_bytes())
            .expect("time fits");
        app_data.push(0x01); // extra_flags
        // mode=0 (Normal), state=3 (Running), footpad=3 (Both), charging=0, fatal=0, darkride=0, wheelslip=0, sat=0, stop=0, beep=0
        let state_flags: u32 = (3 << 24) | (3 << 22);
        app_data
            .try_extend_from_slice(&state_flags.to_be_bytes())
            .expect("state_flags fits");
        let float_fields: [f32; 14] = [
            25.2, // speed km/h -> 7.0 m/s
            34.5, // current A
            33.0, // filt_current A
            0.42, // duty_cycle
            63.4, // batt_voltage V
            18.2, // batt_current A
            0.78, // battery_soc -> 78%
            36.5, // mosfet_temp C
            41.2, // motor_temp C
            -2.4, // pitch deg
            -1.9, // balance_pitch deg
            3.7,  // roll deg
            3.12, // adc_left V
            3.08, // adc_right V
        ];
        for value in float_fields {
            app_data
                .try_extend_from_slice(&value.to_bits().to_be_bytes())
                .expect("float fits");
        }
        // mask2: odometer (metres u32) + distance_abs (metres f32)
        app_data
            .try_extend_from_slice(&145_230_u32.to_be_bytes())
            .expect("odometer fits");
        app_data
            .try_extend_from_slice(&4_250.5_f32.to_bits().to_be_bytes())
            .expect("distance_abs fits");

        let mut frame = ArrayVec::new();
        encode_custom_app_frame(&app_data, &mut frame).expect("reply frame encodes");

        let mut decoder = RefloatStreamDecoder::new();
        let (_, replies) = feed_captured(&mut decoder, &frame).expect("masked reply decodes");
        assert_eq!(replies.len(), 1);
        let CapturedReply::RealtimeDataMasked(masked) = &replies[0] else {
            panic!("expected masked realtime reply");
        };
        let delta = masked.to_delta(MonotonicTimestamp::new(1_000), true);
        assert_eq!(
            delta.speed.unwrap().value.as_millimetres_per_second(),
            7_000
        );
        assert_eq!(delta.pitch.unwrap().value.as_millidegrees(), -2_400);
        assert_eq!(delta.balance_angle.unwrap().value.as_millidegrees(), -1_900);
        assert_eq!(delta.roll.unwrap().value.as_millidegrees(), 3_700);
        assert_eq!(delta.distance.unwrap().value.as_millimetres(), 145_230_000);
        assert_eq!(
            delta.trip_distance.unwrap().value.as_millimetres(),
            4_250_500
        );
        assert_eq!(delta.battery_level_reported.unwrap().value.as_percent(), 78);
        assert_eq!(delta.voltage.unwrap().value.as_millivolts(), 63_400);
        assert_eq!(
            delta
                .controller_temperature
                .unwrap()
                .value
                .as_millicelsius(),
            36_500
        );
        assert_eq!(
            delta.motor_temperature.unwrap().value.as_millicelsius(),
            41_200
        );
        assert_eq!(
            delta.footpad.unwrap().contact.unwrap().contact_state,
            Some(FootpadContactState::Both)
        );
    }

    #[test]
    fn masked_realtime_adc_only_reply_refreshes_only_reported_channel() {
        let mut app_data = ArrayVec::<u8, 64>::new();
        app_data.push(REFLOAT_PACKAGE_INTERFACE_ID);
        app_data.push(REFLOAT_COMMAND_REALTIME_DATA_MASKED);
        app_data.push(REFLOAT_RT_CONTROL_FLOAT32);
        app_data
            .try_extend_from_slice(&REFLOAT_RT_MASK1_ADC_LEFT.to_be_bytes())
            .expect("mask1 fits");
        app_data
            .try_extend_from_slice(&0_u32.to_be_bytes())
            .expect("mask2 fits");
        app_data
            .try_extend_from_slice(&7_u32.to_be_bytes())
            .expect("time fits");
        app_data
            .try_extend_from_slice(&2.75_f32.to_bits().to_be_bytes())
            .expect("ADC1 fits");

        let mut frame = ArrayVec::new();
        encode_custom_app_frame(&app_data, &mut frame).expect("ADC-only reply encodes");

        let mut decoder = RefloatStreamDecoder::new();
        let (_, replies) = feed_captured(&mut decoder, &frame).expect("ADC-only reply decodes");
        assert_eq!(replies.len(), 1);
        let CapturedReply::RealtimeDataMasked(masked) = &replies[0] else {
            panic!("expected masked realtime reply");
        };
        assert_eq!(masked.footpad_state, None);
        assert_eq!(masked.adc_left, Some(2.75));
        assert_eq!(masked.adc_right, None);

        let delta = masked.to_delta(MonotonicTimestamp::new(7_000), true);
        assert_eq!(
            delta.footpad,
            Some(FootpadTelemetryPatch {
                contact: None,
                adc1: Some(FootpadAdcReading {
                    milliunits: 2_750,
                    scale_max_milliunits: Some(3300),
                }),
                adc2: None,
            })
        );
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn encodes_and_decodes_all_data_mode3_with_pitch_roll_odometer_trip_and_battery() {
        let mut request = ArrayVec::new();
        encode_refloat_request(RefloatReadOnlyRequest::AllData, &mut request)
            .expect("all-data request encodes");
        assert_eq!(request[3], REFLOAT_PACKAGE_INTERFACE_ID);
        assert_eq!(request[4], REFLOAT_COMMAND_GET_ALLDATA);
        assert_eq!(request[5], REFLOAT_ALLDATA_MODE_FULL);

        let mut app_data = ArrayVec::<u8, 128>::new();
        app_data.push(REFLOAT_PACKAGE_INTERFACE_ID);
        app_data.push(REFLOAT_COMMAND_GET_ALLDATA);
        app_data.push(3); // mode 3
        app_data
            .try_extend_from_slice(&120_i16.to_be_bytes())
            .unwrap(); // balance_current 12.0A
        app_data
            .try_extend_from_slice(&(-15_i16).to_be_bytes())
            .unwrap(); // balance_pitch -1.5 deg
        app_data
            .try_extend_from_slice(&42_i16.to_be_bytes())
            .unwrap(); // roll 4.2 deg
        app_data.push((2 << 4) | 1); // sat_compat=2 (none), state_compat=1 (RUNNING)
        app_data.push(2); // switch_compat=2 (both), beep=0
        app_data.push(150); // adc_left = 3.0V
        app_data.push(155); // adc_right = 3.1V
        app_data.try_extend_from_slice(&[128; 6]).unwrap(); // 6 setpoints
        app_data
            .try_extend_from_slice(&(-28_i16).to_be_bytes())
            .unwrap(); // pitch -2.8 deg
        app_data.push(128); // booster
        app_data
            .try_extend_from_slice(&603_i16.to_be_bytes())
            .unwrap(); // voltage 60.3V
        app_data
            .try_extend_from_slice(&500_i16.to_be_bytes())
            .unwrap(); // erpm
        app_data
            .try_extend_from_slice(&55_i16.to_be_bytes())
            .unwrap(); // speed 5.5 m/s
        app_data
            .try_extend_from_slice(&210_i16.to_be_bytes())
            .unwrap(); // current 21.0A
        app_data
            .try_extend_from_slice(&95_i16.to_be_bytes())
            .unwrap(); // batt_current 9.5A
        app_data.push(128 + 35); // duty_raw 0.35
        app_data.push(222); // foc_id
        // mode >= 2
        app_data
            .try_extend_from_slice(&1_850.0_f32.to_bits().to_be_bytes())
            .unwrap(); // distance_abs 1850m
        app_data.push(64); // mosfet_temp 32.0 C
        app_data.push(78); // motor_temp 39.0 C
        app_data.push(0); // batt_temp
        // mode >= 3
        app_data
            .try_extend_from_slice(&92_100_u32.to_be_bytes())
            .unwrap(); // odometer 92100m
        app_data
            .try_extend_from_slice(&12_i16.to_be_bytes())
            .unwrap(); // ah
        app_data
            .try_extend_from_slice(&2_i16.to_be_bytes())
            .unwrap(); // ah_chg
        app_data
            .try_extend_from_slice(&60_i16.to_be_bytes())
            .unwrap(); // wh
        app_data
            .try_extend_from_slice(&10_i16.to_be_bytes())
            .unwrap(); // wh_chg
        app_data.push(164); // battery 82.0%
        assert_eq!(app_data.len(), 54);

        let mut frame = ArrayVec::new();
        encode_custom_app_frame(&app_data, &mut frame).expect("all-data reply encodes");

        let mut decoder = RefloatStreamDecoder::new();
        let (_, replies) = feed_captured(&mut decoder, &frame).expect("all-data reply decodes");
        assert_eq!(replies.len(), 1);
        let CapturedReply::AllData(all_data) = &replies[0] else {
            panic!("expected all-data reply");
        };
        let delta = all_data.to_delta(MonotonicTimestamp::new(2_000), true);
        assert_eq!(
            delta.speed.unwrap().value.as_millimetres_per_second(),
            5_500
        );
        assert_eq!(delta.pitch.unwrap().value.as_millidegrees(), -2_800);
        assert_eq!(delta.balance_angle.unwrap().value.as_millidegrees(), -1_500);
        assert_eq!(delta.roll.unwrap().value.as_millidegrees(), 4_200);
        assert_eq!(delta.distance.unwrap().value.as_millimetres(), 92_100_000);
        assert_eq!(
            delta.trip_distance.unwrap().value.as_millimetres(),
            1_850_000
        );
        assert_eq!(delta.battery_level_reported.unwrap().value.as_percent(), 82);
        assert_eq!(
            delta
                .controller_temperature
                .unwrap()
                .value
                .as_millicelsius(),
            32_000
        );
        assert_eq!(
            delta.motor_temperature.unwrap().value.as_millicelsius(),
            39_000
        );
        assert_eq!(delta.operating_state, Some(RideOperatingState::Riding));
        assert_eq!(
            delta.footpad.unwrap().contact.unwrap().contact_state,
            Some(FootpadContactState::Both)
        );
    }

    #[test]
    fn compact_all_data_half_switch_keeps_contact_side_unknown_across_adc_reversal() {
        for (adc_left, adc_right) in [(150, 100), (100, 150)] {
            let frame = compact_all_data_mode1_frame(1, adc_left, adc_right);
            let mut decoder = RefloatStreamDecoder::new();
            let (_, replies) = feed_captured(&mut decoder, &frame).expect("reply decodes");
            let [CapturedReply::AllData(data)] = replies.as_slice() else {
                panic!("expected compact all-data reply");
            };

            let delta = data.to_delta(MonotonicTimestamp::new(2_000), true);
            let footpad = delta.footpad.expect("compact reply carries footpad data");
            assert_eq!(
                footpad.contact,
                Some(FootpadContactObservation {
                    state: 1,
                    contact_state: None,
                })
            );
            assert_eq!(
                footpad.adc1.map(|reading| reading.milliunits),
                Some(i32::from(adc_left) * 20)
            );
            assert_eq!(
                footpad.adc2.map(|reading| reading.milliunits),
                Some(i32::from(adc_right) * 20)
            );
        }
    }

    #[test]
    fn refloat_adc_scale_is_only_attached_for_in_range_volts() {
        let in_range = refloat_adc_reading(3.3).unwrap();
        assert_eq!(in_range.milliunits, 3_300);
        assert_eq!(in_range.scale_max_milliunits, Some(3300));

        let zero = refloat_adc_reading(0.0).unwrap();
        assert_eq!(zero.milliunits, 0);
        assert_eq!(zero.scale_max_milliunits, Some(3300));

        let out_of_range = refloat_adc_reading(10.0).unwrap();
        assert_eq!(out_of_range.milliunits, 10_000);
        assert_eq!(out_of_range.scale_max_milliunits, None);

        let negative = refloat_adc_reading(-0.1).unwrap();
        assert_eq!(negative.milliunits, -100);
        assert_eq!(negative.scale_max_milliunits, None);

        assert!(refloat_adc_reading(f32::NAN).is_none());
    }

    fn concat_chunks<const N: usize>(chunks: &[&[u8]; N]) -> ArrayVec<u8, REFLOAT_MAX_FRAME_LEN> {
        let mut output = ArrayVec::new();
        for chunk in chunks {
            output
                .try_extend_from_slice(chunk)
                .expect("live frame fits");
        }
        output
    }
}
