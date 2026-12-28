//! Clean-room, read-only VESC `Float` package telemetry codec.
//!
//! Wire contract (verified against upstream `vedderb/vesc_pkg` `float/float/float.c`
//! and `refloat/doc/commands/INFO.md` as behavioral specification only):
//! - Outer transport: standard VESC `02`/`03` UART frames + `CRC16/XMODEM` over Nordic UART.
//! - Inner payload: `COMM_CUSTOM_APP_DATA` (`0x24` / `36`), package interface `0x65` (`101`),
//!   subcommands `0x00` (`GET_INFO`), `0x01` (`GET_RTDATA`, 72 bytes), and `0x0a` (`GET_ALLDATA`).
//! - Allocation-free hot path using [`BoundedStreamBuffer`], inline [`ArrayVec`], and [`ArrayString`].

use arrayvec::{ArrayString, ArrayVec};
use cutout_core::{
    Angle, Capabilities, DeviceEvent, FirmwareInfo, FootpadAdcReading, FootpadContactObservation,
    FootpadContactState, FootpadTelemetryPatch, GattChannel, Measured, MonotonicTimestamp,
    PhaseCurrent, ReadOnlyResponse, SessionOutput, TelemetryDelta, VehicleKind,
};

use crate::protocols::{
    ProtocolEndpointRole, ReadOnlyProtocolCodec, bounded_array_string, source_verified,
    stream::{BoundedStreamBuffer, FrameScan},
    wire,
};
use crate::refloat_codec::{
    RefloatAllData, parse_all_data, refloat_compat_operating_mode, refloat_compat_operating_state,
    refloat_compat_ride_warning, refloat_compat_stop_reason, vesc_float32_auto_to_f32,
};
use crate::wire_crc::crc16_xmodem;
use crate::{
    NORDIC_UART_NOTIFY_CHANNEL, NORDIC_UART_SERVICE_CHANNEL, NORDIC_UART_WRITE_CHANNEL,
    NotificationBufferState,
};

/// Nordic UART Service UUID carrying VESC custom-app streams.
pub const VESC_FLOAT_SERVICE_CHANNEL: GattChannel = NORDIC_UART_SERVICE_CHANNEL;
/// Nordic UART notify characteristic UUID carrying VESC custom-app streams.
pub const VESC_FLOAT_NOTIFY_CHANNEL: GattChannel = NORDIC_UART_NOTIFY_CHANNEL;
/// Nordic UART write characteristic UUID carrying VESC custom-app streams.
pub const VESC_FLOAT_WRITE_CHANNEL: GattChannel = NORDIC_UART_WRITE_CHANNEL;

/// VESC `COMM_CUSTOM_APP_DATA` command byte.
pub const VESC_COMM_CUSTOM_APP_DATA: u8 = 0x24;
/// Shared balance package interface byte (`101`).
pub const FLOAT_PACKAGE_INTERFACE_ID: u8 = 0x65;
/// `Float` subcommand: package info.
pub const FLOAT_CMD_GET_INFO: u8 = 0x00;
/// `Float` subcommand: real-time balance data (`72` bytes including `[101, 1]` header).
pub const FLOAT_CMD_GET_RTDATA: u8 = 0x01;
/// `Float` subcommand: compact all-data sample.
pub const FLOAT_CMD_GET_ALLDATA: u8 = 0x0a;

const SUBSCRIBE_CHANNELS: &[GattChannel] = &[VESC_FLOAT_NOTIFY_CHANNEL];
const MAX_FRAME_LEN: usize = 512;
const MAX_BUFFER_LEN: usize = 1024;
const FLOAT_RTDATA_BODY_LEN: usize = 70;
const FLOAT_INFO_V2_BODY_LEN: usize = 58;

/// `Float` balance controller state machine value (`0..=15`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FloatBalanceState {
    /// Startup / level-seeking (`0`).
    Startup,
    /// Actively balancing (`1`).
    Running,
    /// Running with tiltback active (`2`).
    RunningTiltback,
    /// Running with wheelslip detected (`3`).
    RunningWheelslip,
    /// Running upside down / darkride (`4`).
    RunningUpsideDown,
    /// Running in flywheel mode (`5`).
    RunningFlywheel,
    /// Faulted on pitch angle limit (`6`).
    FaultPitch,
    /// Faulted on roll angle limit (`7`).
    FaultRoll,
    /// Faulted on half-switch disengage (`8`).
    FaultSwitchHalf,
    /// Faulted on full-switch disengage (`9`).
    FaultSwitchFull,
    /// Legacy unused duty fault code (`10`).
    FaultDuty,
    /// Faulted on startup / idle ready (`11`).
    FaultStartup,
    /// Faulted on reverse stop (`12`).
    FaultReverse,
    /// Faulted on quickstop (`13`).
    FaultQuickstop,
    /// Charging (`14`).
    Charging,
    /// Disabled (`15`).
    Disabled,
    /// Unrecognized raw state code preserved verbatim.
    Unknown(u8),
}

impl FloatBalanceState {
    #[must_use]
    const fn from_raw(raw: u8) -> Self {
        match raw {
            0 => Self::Startup,
            1 => Self::Running,
            2 => Self::RunningTiltback,
            3 => Self::RunningWheelslip,
            4 => Self::RunningUpsideDown,
            5 => Self::RunningFlywheel,
            6 => Self::FaultPitch,
            7 => Self::FaultRoll,
            8 => Self::FaultSwitchHalf,
            9 => Self::FaultSwitchFull,
            10 => Self::FaultDuty,
            11 => Self::FaultStartup,
            12 => Self::FaultReverse,
            13 => Self::FaultQuickstop,
            14 => Self::Charging,
            15 => Self::Disabled,
            other => Self::Unknown(other),
        }
    }

    #[must_use]
    const fn raw(self) -> u8 {
        match self {
            Self::Startup => 0,
            Self::Running => 1,
            Self::RunningTiltback => 2,
            Self::RunningWheelslip => 3,
            Self::RunningUpsideDown => 4,
            Self::RunningFlywheel => 5,
            Self::FaultPitch => 6,
            Self::FaultRoll => 7,
            Self::FaultSwitchHalf => 8,
            Self::FaultSwitchFull => 9,
            Self::FaultDuty => 10,
            Self::FaultStartup => 11,
            Self::FaultReverse => 12,
            Self::FaultQuickstop => 13,
            Self::Charging => 14,
            Self::Disabled => 15,
            Self::Unknown(other) => other,
        }
    }
}

/// Package classification parsed from `FLOAT_CMD_GET_INFO`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FloatPackageIdentity {
    /// Confirmed `Float` package with semantic version.
    Float {
        /// Major version.
        major: u8,
        /// Minor version.
        minor: u8,
        /// Patch version.
        patch: u8,
    },
    /// Another custom package (for example `Refloat`) sharing interface `0x65`.
    OtherPackage {
        /// Reported package name stored inline.
        name: ArrayString<24>,
    },
}

/// Decoded `Float` real-time balance telemetry sample (`FLOAT_CMD_GET_RTDATA`, 72 bytes total).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FloatRealtimeData {
    /// PID output torque/current value.
    pub pid_value: f32,
    /// Filtered balance pitch angle in degrees.
    pub pitch_deg: f32,
    /// Board roll angle in degrees.
    pub roll_deg: f32,
    /// Balance state code (low nibble of byte 14).
    pub state: FloatBalanceState,
    /// Setpoint adjustment / tiltback code (high nibble of byte 14).
    pub sat: u8,
    /// Raw footpad switch compatibility state (`0` = off, `1` = half, `2` = on).
    pub switch_state: u8,
    /// Handtest flag (bit 3 of byte 15).
    pub handtest: bool,
    /// Beep / alert reason code (high nibble of byte 15).
    pub beep_reason: u8,
    /// Footpad ADC1 voltage in volts.
    pub adc1_v: f32,
    /// Footpad ADC2 voltage in volts.
    pub adc2_v: f32,
    /// Target balance setpoint angle in degrees.
    pub setpoint_deg: f32,
    /// ATR tilt offset in degrees.
    pub atr_offset_deg: f32,
    /// Brake-tilt offset in degrees.
    pub braketilt_offset_deg: f32,
    /// Torque-tilt offset in degrees.
    pub torquetilt_offset_deg: f32,
    /// Turn-tilt offset in degrees.
    pub turntilt_offset_deg: f32,
    /// Remote input-tilt offset in degrees.
    pub inputtilt_offset_deg: f32,
    /// Unmodified IMU pitch angle in degrees.
    pub true_pitch_deg: f32,
    /// ATR filtered current in amps.
    pub atr_filtered_current_a: f32,
    /// Acceleration difference metric.
    pub acc_diff: f32,
    /// Applied booster current in amps when not charging.
    pub applied_booster_current_a: Option<f32>,
    /// Motor current in amps when not charging.
    pub motor_current_a: Option<f32>,
    /// Charge current in amps when `state == FloatBalanceState::Charging`.
    pub charge_current_a: Option<f32>,
    /// Charge voltage in volts when `state == FloatBalanceState::Charging`.
    pub charge_voltage_v: Option<f32>,
    /// Remote throttle value.
    pub throttle_val: f32,
}

impl FloatRealtimeData {
    /// Derives contact from the reported switch state and preserves footpad ADC readings.
    #[must_use]
    #[allow(
        clippy::cast_possible_truncation,
        reason = "bounded footpad ADC voltages rounded into integer milliunits"
    )]
    pub fn footpad_telemetry(&self) -> FootpadTelemetryPatch {
        // A half-switch or unsupported state does not identify which footpad is active.
        let contact_state = match self.switch_state {
            0 => Some(FootpadContactState::None),
            2 => Some(FootpadContactState::Both),
            _ => None,
        };
        FootpadTelemetryPatch {
            contact: Some(FootpadContactObservation {
                state: self.switch_state,
                contact_state,
            }),
            adc1: Some(FootpadAdcReading {
                milliunits: (self.adc1_v.clamp(-100.0, 100.0) * 1_000.0).round() as i32,
                scale_max_milliunits: None,
            }),
            adc2: Some(FootpadAdcReading {
                milliunits: (self.adc2_v.clamp(-100.0, 100.0) * 1_000.0).round() as i32,
                scale_max_milliunits: None,
            }),
        }
    }
}

/// Decoded `Float` custom-app message.
#[derive(Clone, Debug, PartialEq)]
pub enum FloatMessage {
    /// Package info response (`0x00`, v1 or v2).
    Info(FloatPackageIdentity),
    /// Real-time balance telemetry response (`0x01`, 72 bytes).
    Realtime(FloatRealtimeData),
    /// Compact all-data telemetry response (`0x0a`).
    AllData(RefloatAllData),
}

fn read_f32_auto(body: &[u8], offset: usize) -> Option<f32> {
    let raw = wire::be_u32(body, offset)?;
    let value = vesc_float32_auto_to_f32(raw);
    value.is_finite().then_some(value)
}

/// Wraps a VESC payload into a standard `02`/`03` + `CRC16/XMODEM` + `03` frame.
#[must_use]
pub fn encode_vesc_frame(payload: &[u8]) -> Option<Vec<u8>> {
    if payload.is_empty() || payload.len().saturating_add(6) > MAX_FRAME_LEN {
        return None;
    }
    let crc = crc16_xmodem(payload).to_be_bytes();
    let mut frame = Vec::with_capacity(payload.len().saturating_add(6));
    if let Ok(short_len) = u8::try_from(payload.len()) {
        frame.push(0x02);
        frame.push(short_len);
    } else {
        let long_len = u16::try_from(payload.len()).ok()?;
        frame.push(0x03);
        frame.extend_from_slice(&long_len.to_be_bytes());
    }
    frame.extend_from_slice(payload);
    frame.extend_from_slice(&crc);
    frame.push(0x03);
    Some(frame)
}

/// Allocation-free streaming frame extractor for standard VESC `02`/`03` frames.
#[derive(Clone, Debug, Default)]
pub struct VescCustomFrameDecoder {
    buffer: BoundedStreamBuffer<MAX_BUFFER_LEN>,
}

impl VescCustomFrameDecoder {
    /// Discards buffered partial bytes.
    pub fn reset(&mut self) {
        self.buffer.reset();
    }

    /// Returns whether partial bytes remain buffered.
    #[must_use]
    pub fn buffer_state(&self) -> NotificationBufferState {
        self.buffer.buffer_state()
    }

    /// Feeds bytes and delivers each validated inline VESC payload without allocating.
    pub fn feed_bytes(&mut self, bytes: &[u8], mut on_payload: impl FnMut(&[u8])) {
        self.buffer.feed_with_predicate(
            bytes,
            |b| b == 0x02 || b == 0x03 || b == 0x04,
            |buf| {
                let Some(&kind) = buf.first() else {
                    return FrameScan::NeedMore;
                };
                if kind == 0x04 {
                    let Some(len_bytes) = buf.get(1..4) else {
                        return FrameScan::NeedMore;
                    };
                    let Ok(len_arr): Result<[u8; 3], _> = len_bytes.try_into() else {
                        return FrameScan::Invalid;
                    };
                    let payload_len = usize::try_from(u32::from_be_bytes([
                        0, len_arr[0], len_arr[1], len_arr[2],
                    ]))
                    .unwrap_or(usize::MAX);
                    let total_len = 4_usize.saturating_add(payload_len).saturating_add(3);
                    if payload_len == 0 || total_len > MAX_FRAME_LEN {
                        return FrameScan::Invalid;
                    }
                    if buf.len() < total_len {
                        return FrameScan::NeedMore;
                    }
                    let crc_pos = 4_usize.saturating_add(payload_len);
                    let valid = buf.get(total_len.saturating_sub(1)) == Some(&0x03)
                        && buf
                            .get(4..crc_pos)
                            .zip(wire::be_u16(buf, crc_pos))
                            .is_some_and(|(body, expected)| crc16_xmodem(body) == expected);
                    if !valid {
                        return FrameScan::Invalid;
                    }
                    // Skip valid bounded 0x04 extended VESC frames without re-scanning inner bytes.
                    return FrameScan::Complete {
                        frame: ArrayVec::new(),
                        consumed: total_len,
                    };
                }
                let (header_len, payload_len) = if kind == 0x02 {
                    let Some(&len) = buf.get(1) else {
                        return FrameScan::NeedMore;
                    };
                    (2_usize, usize::from(len))
                } else {
                    let Some(len) = wire::be_u16(buf, 1) else {
                        return FrameScan::NeedMore;
                    };
                    (3_usize, usize::from(len))
                };
                let total_len = header_len.saturating_add(payload_len).saturating_add(3);
                if payload_len == 0 || total_len > MAX_FRAME_LEN {
                    return FrameScan::Invalid;
                }
                if buf.len() < total_len {
                    return FrameScan::NeedMore;
                }
                let crc_pos = header_len.saturating_add(payload_len);
                let valid = buf.get(total_len.saturating_sub(1)) == Some(&0x03)
                    && buf
                        .get(header_len..crc_pos)
                        .zip(wire::be_u16(buf, crc_pos))
                        .is_some_and(|(body, expected)| crc16_xmodem(body) == expected);
                if !valid {
                    return FrameScan::Invalid;
                }
                let mut payload = ArrayVec::<u8, MAX_FRAME_LEN>::new();
                let Some(body) = buf.get(header_len..crc_pos) else {
                    return FrameScan::Invalid;
                };
                if payload.try_extend_from_slice(body).is_err() {
                    return FrameScan::Invalid;
                }
                FrameScan::Complete {
                    frame: payload,
                    consumed: total_len,
                }
            },
            |payload| {
                if !payload.is_empty() {
                    on_payload(payload.as_slice());
                }
            },
        );
    }
}

/// Decodes a VESC payload if it is a valid `Float` package message.
#[must_use]
pub fn decode_float_payload(payload: &[u8]) -> Option<FloatMessage> {
    if payload.get(0..2) != Some(&[VESC_COMM_CUSTOM_APP_DATA, FLOAT_PACKAGE_INTERFACE_ID]) {
        return None;
    }
    let subcommand = *payload.get(2)?;
    let body = payload.get(3..)?;
    match subcommand {
        FLOAT_CMD_GET_INFO => {
            if body.len() == 3 {
                let version_tenths = *body.first()?;
                if version_tenths < 10 {
                    return None;
                }
                let led_type = *body.get(2)?;
                // Float reports led_type in 0..=2; Refloat v1.0.x reports 3 for external LEDs.
                if led_type == 3 {
                    return Some(FloatMessage::Info(FloatPackageIdentity::OtherPackage {
                        name: bounded_array_string("Refloat"),
                    }));
                }
                return Some(FloatMessage::Info(FloatPackageIdentity::Float {
                    major: version_tenths / 10,
                    minor: version_tenths % 10,
                    patch: 0,
                }));
            }
            if body.len() >= FLOAT_INFO_V2_BODY_LEN && body.first() == Some(&2) {
                let name = wire::ascii_trimmed(body.get(2..22)?)?;
                let major = *body.get(22)?;
                let minor = *body.get(23)?;
                let patch = *body.get(24)?;
                return if name.eq_ignore_ascii_case("Float") {
                    Some(FloatMessage::Info(FloatPackageIdentity::Float {
                        major,
                        minor,
                        patch,
                    }))
                } else {
                    Some(FloatMessage::Info(FloatPackageIdentity::OtherPackage {
                        name: bounded_array_string(name),
                    }))
                };
            }
            None
        }
        FLOAT_CMD_GET_RTDATA => {
            if body.len() < FLOAT_RTDATA_BODY_LEN {
                return None;
            }
            let state_sat = *body.get(12)?;
            let state = FloatBalanceState::from_raw(state_sat & 0x0f);
            let sat = (state_sat >> 4) & 0x0f;
            let switch_beep = *body.get(13)?;
            let switch_state = switch_beep & 0x07;
            let handtest = (switch_beep & 0x08) != 0;
            let beep_reason = (switch_beep >> 4) & 0x0f;
            let field_a = read_f32_auto(body, 58)?;
            let field_b = read_f32_auto(body, 62)?;
            let is_charging = state == FloatBalanceState::Charging;
            Some(FloatMessage::Realtime(FloatRealtimeData {
                pid_value: read_f32_auto(body, 0)?,
                pitch_deg: read_f32_auto(body, 4)?,
                roll_deg: read_f32_auto(body, 8)?,
                state,
                sat,
                switch_state,
                handtest,
                beep_reason,
                adc1_v: read_f32_auto(body, 14)?,
                adc2_v: read_f32_auto(body, 18)?,
                setpoint_deg: read_f32_auto(body, 22)?,
                atr_offset_deg: read_f32_auto(body, 26)?,
                braketilt_offset_deg: read_f32_auto(body, 30)?,
                torquetilt_offset_deg: read_f32_auto(body, 34)?,
                turntilt_offset_deg: read_f32_auto(body, 38)?,
                inputtilt_offset_deg: read_f32_auto(body, 42)?,
                true_pitch_deg: read_f32_auto(body, 46)?,
                atr_filtered_current_a: read_f32_auto(body, 50)?,
                acc_diff: read_f32_auto(body, 54)?,
                applied_booster_current_a: (!is_charging).then_some(field_a),
                motor_current_a: (!is_charging).then_some(field_b),
                charge_current_a: is_charging.then_some(field_a),
                charge_voltage_v: is_charging.then_some(field_b),
                throttle_val: read_f32_auto(body, 66)?,
            }))
        }
        FLOAT_CMD_GET_ALLDATA => parse_all_data(body).ok().map(FloatMessage::AllData),
        _ => None,
    }
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "bounded finite floats rounded into fixed-point telemetry units"
)]
fn deg_to_mdeg(deg: f32) -> i32 {
    (deg.clamp(-360.0, 360.0) * 1_000.0).round() as i32
}

/// Read-only VESC `Float` package codec for [`crate::protocols::GenericReadOnlySession`].
#[derive(Clone, Debug, Default)]
pub struct VescFloatCodec {
    decoder: VescCustomFrameDecoder,
    identity: Option<FloatPackageIdentity>,
}

impl VescFloatCodec {
    /// Returns the most recently decoded package identity, if any.
    #[must_use]
    pub const fn package_identity(&self) -> Option<&FloatPackageIdentity> {
        self.identity.as_ref()
    }

    /// Returns `Some(VehicleKind::Onewheel)` only after validated `Float` package INFO
    /// confirms balance firmware; generic VESC or other packages return `None`.
    #[must_use]
    pub const fn confirmed_vehicle_kind(&self) -> Option<VehicleKind> {
        match self.identity {
            Some(FloatPackageIdentity::Float { .. }) => Some(VehicleKind::Onewheel),
            Some(FloatPackageIdentity::OtherPackage { .. }) | None => None,
        }
    }
}

impl ReadOnlyProtocolCodec for VescFloatCodec {
    fn protocol_id(&self) -> &'static str {
        "vesc-float"
    }

    fn display_name(&self) -> &'static str {
        "VESC Float Package"
    }

    fn endpoint_role(&self) -> ProtocolEndpointRole {
        ProtocolEndpointRole::Controller
    }

    fn inherent_vehicle_kind(&self) -> Option<VehicleKind> {
        None
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities::default()
    }

    fn subscribe_channels(&self) -> &'static [GattChannel] {
        SUBSCRIBE_CHANNELS
    }

    fn notification_buffer_state(&self) -> NotificationBufferState {
        self.decoder.buffer_state()
    }

    fn is_corroborated(&self) -> bool {
        match self.identity {
            Some(FloatPackageIdentity::Float { .. }) => true,
            _ => false,
        }
    }

    fn reset(&mut self) {
        self.decoder.reset();
        self.identity = None;
    }

    #[allow(
        clippy::cast_possible_truncation,
        reason = "bounded telemetry floats rounded into integer core units"
    )]
    fn ingest_notification(
        &mut self,
        channel: GattChannel,
        service: Option<GattChannel>,
        bytes: &[u8],
        monotonic_ms: MonotonicTimestamp,
        output: &mut Vec<SessionOutput>,
    ) {
        if let Some(svc) = service
            && svc != VESC_FLOAT_SERVICE_CHANNEL
        {
            return;
        }
        if channel != VESC_FLOAT_NOTIFY_CHANNEL {
            return;
        }
        let identity = &mut self.identity;
        self.decoder.feed_bytes(bytes, |payload| {
            let Some(message) = decode_float_payload(payload) else {
                return;
            };
            match message {
                FloatMessage::Info(info) => {
                    *identity = Some(info);
                    if let FloatPackageIdentity::Float {
                        major,
                        minor,
                        patch,
                    } = info
                    {
                        output.push(SessionOutput::Event(DeviceEvent::read_only_response(
                            ReadOnlyResponse::Firmware(FirmwareInfo {
                                firmware_major: Some(Measured::reported(u16::from(major))),
                                firmware_minor: Some(Measured::reported(u16::from(minor))),
                                firmware_patch: Some(Measured::reported(u16::from(patch))),
                                ..FirmwareInfo::default()
                            }),
                        )));
                    }
                }
                FloatMessage::Realtime(rt) => {
                    if let Some(FloatPackageIdentity::OtherPackage { .. }) = *identity {
                        return;
                    }
                    let state_raw = rt.state.raw();
                    let mut delta = TelemetryDelta::empty(monotonic_ms);
                    delta.pitch = Some(source_verified(Angle::from_millidegrees(deg_to_mdeg(
                        rt.true_pitch_deg,
                    ))));
                    delta.balance_angle = Some(source_verified(Angle::from_millidegrees(
                        deg_to_mdeg(rt.pitch_deg),
                    )));
                    delta.roll = Some(source_verified(Angle::from_millidegrees(deg_to_mdeg(
                        rt.roll_deg,
                    ))));
                    delta.footpad = Some(rt.footpad_telemetry());
                    if let Some(amps) = rt.motor_current_a.filter(|v| v.is_finite()) {
                        delta.motor_current = Some(source_verified(PhaseCurrent::from_milliamps(
                            (amps.clamp(-1_000.0, 1_000.0) * 1_000.0).round() as i32,
                        )));
                    }
                    delta.operating_state = Some(refloat_compat_operating_state(state_raw));
                    delta.operating_mode =
                        Some(refloat_compat_operating_mode(state_raw, rt.handtest));
                    delta.ride_stop_reason = Some(refloat_compat_stop_reason(state_raw));
                    delta.refloat_warning =
                        Some(refloat_compat_ride_warning(rt.sat, rt.beep_reason));
                    output.push(SessionOutput::Event(DeviceEvent::Telemetry(delta)));
                }
                FloatMessage::AllData(all) => {
                    if let Some(FloatPackageIdentity::OtherPackage { .. }) = *identity {
                        return;
                    }
                    output.push(SessionOutput::Event(DeviceEvent::Telemetry(
                        all.to_delta(monotonic_ms, false),
                    )));
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::assert_streaming_codec_matrix;
    use cutout_core::{RideOperatingState, RideStopReason};

    fn build_rt_frame(state_raw: u8, sat: u8, switch_state: u8, adc1: f32, adc2: f32) -> Vec<u8> {
        let mut payload = vec![
            VESC_COMM_CUSTOM_APP_DATA,
            FLOAT_PACKAGE_INTERFACE_ID,
            FLOAT_CMD_GET_RTDATA,
        ];
        // pid_value, pitch_angle, roll_angle
        for val in [12.5_f32, 1.25_f32, -0.5_f32] {
            payload.extend_from_slice(&val.to_be_bytes());
        }
        payload.push((state_raw & 0x0f) | ((sat & 0x0f) << 4));
        payload.push(switch_state & 0x07);
        // adc1, adc2, setpoint, atr, braketilt, torquetilt, turntilt, inputtilt,
        // true_pitch, atr_filtered_current, acc_diff, booster/charge_i, motor_i/charge_v, throttle
        for val in [
            adc1, adc2, 0.75_f32, 0.3_f32, 0.0_f32, 0.2_f32, 0.0_f32, 0.0_f32, 1.4_f32, 8.0_f32,
            0.01_f32, 0.5_f32, 18.25_f32, 0.0_f32,
        ] {
            payload.extend_from_slice(&val.to_be_bytes());
        }
        assert_eq!(payload.len(), 73);
        encode_vesc_frame(&payload).expect("encode float rt")
    }

    fn build_info_v2_frame(name: &str, major: u8, minor: u8, patch: u8) -> Vec<u8> {
        let mut payload = vec![
            VESC_COMM_CUSTOM_APP_DATA,
            FLOAT_PACKAGE_INTERFACE_ID,
            FLOAT_CMD_GET_INFO,
            2, // info v2
            0, // flags
        ];
        let mut name_buf = [0_u8; 20];
        let bytes = name.as_bytes();
        name_buf[..bytes.len()].copy_from_slice(bytes);
        payload.extend_from_slice(&name_buf);
        payload.push(major);
        payload.push(minor);
        payload.push(patch);
        payload.extend_from_slice(&[0_u8; 20]); // suffix
        payload.extend_from_slice(&[0_u8; 13]); // git_hash + tick_rate + caps + extra_flags
        encode_vesc_frame(&payload).expect("encode info v2")
    }

    #[test]
    fn vesc_float_realtime_passes_streaming_matrix_and_decodes_footpad_states() {
        let valid = build_rt_frame(1, 2, 2, 3.1, 3.0);
        let mut corrupt = valid.clone();
        let crc_idx = corrupt.len() - 2;
        corrupt[crc_idx] ^= 0x01;

        let events = assert_streaming_codec_matrix::<VescFloatCodec>(
            VESC_FLOAT_NOTIFY_CHANNEL,
            Some(VESC_FLOAT_SERVICE_CHANNEL),
            &valid,
            &corrupt,
        );
        let Some(DeviceEvent::Telemetry(delta)) = events.first() else {
            panic!("expected telemetry delta");
        };
        assert_eq!(delta.pitch.map(|v| v.value.as_millidegrees()), Some(1_400));
        assert_eq!(
            delta.balance_angle.map(|v| v.value.as_millidegrees()),
            Some(1_250)
        );
        assert_eq!(
            delta.motor_current.map(|v| v.value.as_milliamps()),
            Some(18_250)
        );
        assert_eq!(
            delta
                .footpad
                .and_then(|patch| patch.contact)
                .and_then(|contact| contact.contact_state),
            Some(FootpadContactState::Both)
        );
        assert_eq!(delta.operating_state, Some(RideOperatingState::Riding));
    }

    #[test]
    fn vesc_float_decodes_vescr_307_72_byte_hardware_rtdata_fixture() {
        // Live 72-byte [101, 1, ...] hardware response recorded in VESCR-307.
        let raw_hex = "650100000000417d8bdd4013c7c32b003ad333333ad33333417dc37c0000000000000000000000000000000000000000417e32c10000000000000000000000000000000000000000";
        let mut payload = vec![VESC_COMM_CUSTOM_APP_DATA];
        for chunk in raw_hex.as_bytes().as_chunks::<2>().0 {
            let s = core::str::from_utf8(chunk).expect("hex ascii");
            payload.push(u8::from_str_radix(s, 16).expect("hex byte"));
        }
        assert_eq!(payload.len(), 73);
        let Some(FloatMessage::Realtime(rt)) = decode_float_payload(&payload) else {
            panic!("expected decoded Float realtime message");
        };
        assert_eq!(rt.state, FloatBalanceState::FaultStartup);
        assert_eq!(rt.sat, 2);
        assert_eq!(rt.switch_state, 0);
        assert!(!rt.handtest);
        assert_eq!(rt.beep_reason, 0);
        assert!((rt.pitch_deg - 15.846_646).abs() < 1e-4);
        assert!((rt.roll_deg - 2.309_067_5).abs() < 1e-4);
        assert!((rt.setpoint_deg - 15.860_226).abs() < 1e-4);
        assert!((rt.true_pitch_deg - 15.887_391).abs() < 1e-4);
    }

    #[test]
    fn vesc_float_contact_uses_reported_switch_state_when_adc_disagrees() {
        for (switch_state, adc1, adc2, expected_contact) in [
            (0, 3.1, 3.0, Some(FootpadContactState::None)),
            (1, 3.1, 1.5, None),
            (1, 1.5, 3.1, None),
            (2, 0.1, 0.2, Some(FootpadContactState::Both)),
        ] {
            let frame = build_rt_frame(1, 2, switch_state, adc1, adc2);
            let mut codec = VescFloatCodec::default();
            let mut output = Vec::new();
            codec.ingest_notification(
                VESC_FLOAT_NOTIFY_CHANNEL,
                Some(VESC_FLOAT_SERVICE_CHANNEL),
                &frame,
                MonotonicTimestamp::new(1),
                &mut output,
            );

            let Some(SessionOutput::Event(DeviceEvent::Telemetry(delta))) = output.first() else {
                panic!("expected VESC Float telemetry");
            };
            let contact = delta
                .footpad
                .and_then(|patch| patch.contact)
                .expect("VESC Float reports switch contact");
            assert_eq!(contact.state, switch_state);
            assert_eq!(contact.contact_state, expected_contact);
        }
    }

    #[test]
    fn vesc_float_decodes_quickstop_and_charging_union() {
        let quickstop = build_rt_frame(13, 2, 0, 0.0, 0.0);
        let Some(FloatMessage::Realtime(qs)) =
            decode_float_payload(&quickstop[2..quickstop.len() - 3])
        else {
            panic!("expected quickstop sample");
        };
        assert_eq!(qs.state, FloatBalanceState::FaultQuickstop);
        assert_eq!(
            refloat_compat_stop_reason(qs.state.raw()),
            RideStopReason::QuickStop
        );

        let charging = build_rt_frame(14, 2, 0, 0.0, 0.0);
        let Some(FloatMessage::Realtime(ch)) =
            decode_float_payload(&charging[2..charging.len() - 3])
        else {
            panic!("expected charging sample");
        };
        assert_eq!(ch.state, FloatBalanceState::Charging);
        assert_eq!(ch.charge_current_a, Some(0.5));
        assert_eq!(ch.charge_voltage_v, Some(18.25));
        assert_eq!(ch.motor_current_a, None);
    }

    #[test]
    fn vesc_float_distinguishes_float_info_v1_and_v2_from_refloat() {
        // Float INFO v1: [version_tenths=20 (v2.0), build=1, led_type=2 (external module)].
        let float_v1_frame = encode_vesc_frame(&[
            VESC_COMM_CUSTOM_APP_DATA,
            FLOAT_PACKAGE_INTERFACE_ID,
            FLOAT_CMD_GET_INFO,
            20,
            1,
            2,
        ])
        .expect("encode float info v1");
        // Refloat v1.0.x INFO v1 uses led_type=3 for external LEDs.
        let refloat_v1_frame = encode_vesc_frame(&[
            VESC_COMM_CUSTOM_APP_DATA,
            FLOAT_PACKAGE_INTERFACE_ID,
            FLOAT_CMD_GET_INFO,
            10,
            1,
            3,
        ])
        .expect("encode refloat info v1");
        let refloat_v2_frame = build_info_v2_frame("Refloat", 1, 3, 0);

        let mut codec = VescFloatCodec::default();
        let mut out = Vec::new();
        assert_eq!(codec.confirmed_vehicle_kind(), None);
        codec.ingest_notification(
            VESC_FLOAT_NOTIFY_CHANNEL,
            Some(VESC_FLOAT_SERVICE_CHANNEL),
            &refloat_v1_frame,
            MonotonicTimestamp::new(5),
            &mut out,
        );
        assert_eq!(codec.confirmed_vehicle_kind(), None);
        codec.ingest_notification(
            VESC_FLOAT_NOTIFY_CHANNEL,
            Some(VESC_FLOAT_SERVICE_CHANNEL),
            &refloat_v2_frame,
            MonotonicTimestamp::new(10),
            &mut out,
        );
        assert_eq!(codec.confirmed_vehicle_kind(), None);
        codec.ingest_notification(
            VESC_FLOAT_NOTIFY_CHANNEL,
            Some(VESC_FLOAT_SERVICE_CHANNEL),
            &float_v1_frame,
            MonotonicTimestamp::new(20),
            &mut out,
        );
        assert_eq!(codec.confirmed_vehicle_kind(), Some(VehicleKind::Onewheel));
        assert!(matches!(
            out.first(),
            Some(SessionOutput::Event(DeviceEvent::ReadOnlyResponse(
                ReadOnlyResponse::Firmware(fw)
            ))) if fw.firmware_major.map(|v| v.value) == Some(2)
                && fw.firmware_minor.map(|v| v.value) == Some(0)
                && fw.firmware_patch.map(|v| v.value) == Some(0)
        ));
    }

    #[test]
    fn vesc_custom_decoder_rejects_malformed_0x04_and_preserves_following_0x03_frame() {
        let mut long_payload = vec![
            VESC_COMM_CUSTOM_APP_DATA,
            FLOAT_PACKAGE_INTERFACE_ID,
            FLOAT_CMD_GET_INFO,
            2,
            0,
        ];
        long_payload.extend_from_slice(b"Float");
        long_payload.resize(260, 0);
        let len = u16::try_from(long_payload.len()).expect("260 fits u16");
        let mut valid_long = vec![0x03];
        valid_long.extend_from_slice(&len.to_be_bytes());
        valid_long.extend_from_slice(&long_payload);
        valid_long.extend_from_slice(&crc16_xmodem(&long_payload).to_be_bytes());
        valid_long.push(0x03);
        assert_eq!(valid_long.first(), Some(&0x03));

        // Corrupt/spoofed 0x04 header whose byte 8 happens to land on valid_long's leading 0x03.
        let mut wire = vec![0x04, 0x00, 0x00, 0x02, 0xaa, 0xbb, 0xcc, 0xdd];
        wire.extend_from_slice(&valid_long);

        let mut decoder = VescCustomFrameDecoder::default();
        let mut decoded_count = 0_usize;
        decoder.feed_bytes(&wire, |payload| {
            assert_ne!(payload.len(), 0);
            if matches!(
                decode_float_payload(payload),
                Some(FloatMessage::Info(FloatPackageIdentity::Float { .. }))
            ) {
                decoded_count += 1;
            }
        });
        assert_eq!(decoded_count, 1);
    }
}
