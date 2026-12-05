//! Clean-room, read-only VESC `Float` package telemetry codec.
//!
//! Wire contract:
//! - Outer transport: standard VESC `02`/`03` UART frames + `CRC16/XMODEM` over Nordic UART.
//! - Inner payload: `COMM_CUSTOM_APP_DATA` (`0x24`), package interface `0x65` (`101`),
//!   subcommand byte:
//!   - `0x00`: Package INFO response (`package_name`, version tuple) — distinguishes
//!     `Float` from `Refloat` and unknown custom packages.
//!   - `0x01`: `Float` real-time balance telemetry (`state`, `switch_state`, pitch/roll/
//!     setpoint, ATR/torque tilt offsets, footpad ADC1/ADC2, optional duty/voltage/speed).
//! - Unknown custom-app IDs or non-`Float` packages (including `Refloat`) are never
//!   classified as `Float`. No configuration writes are emitted.

use cutout_core::{
    Angle, Capabilities, DeviceEvent, DutyCycle, FootpadContactState, FootpadTelemetry,
    GattChannel, MonotonicTimestamp, SessionOutput, Speed, TelemetryDelta, TelemetryFieldUpdate,
    VehicleKind, Voltage,
};

use crate::protocols::{ProtocolEndpointRole, ReadOnlyProtocolCodec, source_verified, wire};
use crate::wire_crc::crc16_xmodem;

/// Nordic UART Service UUID carrying VESC custom-app streams.
pub const VESC_FLOAT_SERVICE_CHANNEL: GattChannel = GattChannel::from_bytes([
    0x6e, 0x40, 0x00, 0x01, 0xb5, 0xa3, 0xf3, 0x93, 0xe0, 0xa9, 0xe5, 0x0e, 0x24, 0xdc, 0xca, 0x9e,
]);

/// Nordic UART notify characteristic UUID carrying VESC custom-app streams.
pub const VESC_FLOAT_NOTIFY_CHANNEL: GattChannel = GattChannel::from_bytes([
    0x6e, 0x40, 0x00, 0x03, 0xb5, 0xa3, 0xf3, 0x93, 0xe0, 0xa9, 0xe5, 0x0e, 0x24, 0xdc, 0xca, 0x9e,
]);

/// Nordic UART write characteristic UUID carrying VESC custom-app streams.
pub const VESC_FLOAT_WRITE_CHANNEL: GattChannel = GattChannel::from_bytes([
    0x6e, 0x40, 0x00, 0x02, 0xb5, 0xa3, 0xf3, 0x93, 0xe0, 0xa9, 0xe5, 0x0e, 0x24, 0xdc, 0xca, 0x9e,
]);

/// VESC `COMM_CUSTOM_APP_DATA` command byte.
pub const VESC_COMM_CUSTOM_APP_DATA: u8 = 0x24;

/// Shared balance package interface byte (`101`).
pub const FLOAT_PACKAGE_INTERFACE_ID: u8 = 0x65;

/// `Float` subcommand: package info.
pub const FLOAT_CMD_GET_INFO: u8 = 0x00;

/// `Float` subcommand: real-time balance data.
pub const FLOAT_CMD_GET_RTDATA: u8 = 0x01;

const SUBSCRIBE_CHANNELS: &[GattChannel] = &[VESC_FLOAT_NOTIFY_CHANNEL];
const MAX_FRAME_LEN: usize = 512;
const MAX_BUFFER_LEN: usize = 1024;
const FOOTPAD_ENGAGED_THRESHOLD_V: f32 = 2.0;

/// `Float` balance controller state machine value.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FloatBalanceState {
    /// Disabled / idle.
    Disabled,
    /// Startup / level-seeking.
    Startup,
    /// Actively balancing.
    Running,
    /// Running with duty-cycle tiltback active.
    RunningTiltbackDuty,
    /// Running with high-voltage tiltback active.
    RunningTiltbackHighVoltage,
    /// Running with low-voltage tiltback active.
    RunningTiltbackLowVoltage,
    /// Running with temperature tiltback active.
    RunningTiltbackTemp,
    /// Faulted on pitch angle limit.
    FaultPitch,
    /// Faulted on roll angle limit.
    FaultRoll,
    /// Faulted on half-switch disengage.
    FaultSwitchHalf,
    /// Faulted on full-switch disengage.
    FaultSwitchFull,
    /// Faulted on duty limit.
    FaultDuty,
    /// Faulted on startup.
    FaultStartup,
    /// Faulted on reverse stop.
    FaultReverse,
    /// Faulted on quickstop.
    FaultQuickstop,
    /// Unrecognized raw state code preserved verbatim.
    Unknown(u8),
}

impl FloatBalanceState {
    #[must_use]
    const fn from_raw(raw: u8) -> Self {
        match raw {
            0 => Self::Disabled,
            1 => Self::Startup,
            2 => Self::Running,
            3 => Self::RunningTiltbackDuty,
            4 => Self::RunningTiltbackHighVoltage,
            5 => Self::RunningTiltbackLowVoltage,
            6 => Self::RunningTiltbackTemp,
            7 => Self::FaultPitch,
            8 => Self::FaultRoll,
            9 => Self::FaultSwitchHalf,
            10 => Self::FaultSwitchFull,
            11 => Self::FaultDuty,
            12 => Self::FaultStartup,
            13 => Self::FaultReverse,
            14 => Self::FaultQuickstop,
            other => Self::Unknown(other),
        }
    }
}

/// Package classification parsed from `FLOAT_CMD_GET_INFO`.
#[derive(Clone, Debug, Eq, PartialEq)]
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
        /// Reported package name.
        name: String,
    },
}

/// Decoded `Float` real-time balance telemetry sample (`FLOAT_CMD_GET_RTDATA`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FloatRealtimeData {
    /// Balance state code.
    pub state: FloatBalanceState,
    /// Raw footpad switch state (`0` = off, `1` = half, `2` = on).
    pub switch_state: u8,
    /// PID output torque/current value.
    pub pid_value: f32,
    /// Board pitch angle in degrees.
    pub pitch_deg: f32,
    /// Board roll angle in degrees.
    pub roll_deg: f32,
    /// Target balance setpoint angle in degrees.
    pub setpoint_deg: f32,
    /// ATR filtered current in amps.
    pub atr_filtered_current_a: f32,
    /// ATR tilt offset in degrees.
    pub atr_offset_deg: f32,
    /// Torque-tilt offset in degrees.
    pub torquetilt_offset_deg: f32,
    /// Footpad ADC1 voltage in volts.
    pub adc1_v: f32,
    /// Footpad ADC2 voltage in volts.
    pub adc2_v: f32,
    /// Optional duty cycle fraction (`-1.0..=1.0`).
    pub duty_cycle: Option<f32>,
    /// Optional pack voltage in volts.
    pub voltage_v: Option<f32>,
    /// Optional board speed in km/h.
    pub speed_kph: Option<f32>,
}

impl FloatRealtimeData {
    /// Derives [`FootpadTelemetry`] from `switch_state` and footpad ADC voltages.
    #[must_use]
    #[allow(
        clippy::cast_possible_truncation,
        reason = "bounded footpad ADC voltages rounded into integer milliunits"
    )]
    pub fn footpad_telemetry(&self) -> FootpadTelemetry {
        let left = self.adc1_v >= FOOTPAD_ENGAGED_THRESHOLD_V;
        let right = self.adc2_v >= FOOTPAD_ENGAGED_THRESHOLD_V;
        let contact_state = match (self.switch_state, left, right) {
            (0, false, false) => Some(FootpadContactState::None),
            (_, true, true) => Some(FootpadContactState::Both),
            (_, true, false) => Some(FootpadContactState::Left),
            (_, false, true) => Some(FootpadContactState::Right),
            _ => None,
        };
        FootpadTelemetry {
            state: self.switch_state,
            contact_state,
            adc1_milliunits: Some((self.adc1_v.clamp(-100.0, 100.0) * 1_000.0).round() as i32),
            adc2_milliunits: Some((self.adc2_v.clamp(-100.0, 100.0) * 1_000.0).round() as i32),
        }
    }
}

/// Decoded `Float` custom-app message.
#[derive(Clone, Debug, PartialEq)]
pub enum FloatMessage {
    /// Package info response (`0x00`).
    Info(FloatPackageIdentity),
    /// Real-time balance telemetry response (`0x01`).
    Realtime(FloatRealtimeData),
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

/// Bounded streaming frame extractor for standard VESC `02`/`03` frames.
#[derive(Clone, Debug, Default)]
pub struct VescCustomFrameDecoder {
    buffer: Vec<u8>,
}

impl VescCustomFrameDecoder {
    /// Discards buffered partial bytes.
    pub fn reset(&mut self) {
        self.buffer.clear();
    }

    /// Feeds bytes and extracts validated VESC frame payloads.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<Vec<u8>> {
        if self.buffer.len().saturating_add(bytes.len()) > MAX_BUFFER_LEN {
            self.buffer.clear();
        }
        self.buffer.extend_from_slice(bytes);
        let mut payloads = Vec::new();

        loop {
            let Some(start) = self.buffer.iter().position(|&b| b == 0x02 || b == 0x03) else {
                self.buffer.clear();
                break;
            };
            if start > 0 {
                self.buffer.drain(..start);
            }
            let Some(&kind) = self.buffer.first() else {
                break;
            };
            let (header_len, payload_len) = if kind == 0x02 {
                let Some(&len) = self.buffer.get(1) else {
                    break;
                };
                (2_usize, usize::from(len))
            } else {
                let Some(len) = wire::be_u16(&self.buffer, 1) else {
                    break;
                };
                (3_usize, usize::from(len))
            };
            let total_len = header_len.saturating_add(payload_len).saturating_add(3);
            if payload_len == 0 || total_len > MAX_FRAME_LEN {
                self.buffer.drain(..1);
                continue;
            }
            if self.buffer.len() < total_len {
                break;
            }
            let crc_pos = header_len.saturating_add(payload_len);
            let valid = self.buffer.get(total_len.saturating_sub(1)) == Some(&0x03)
                && self
                    .buffer
                    .get(header_len..crc_pos)
                    .zip(wire::be_u16(&self.buffer, crc_pos))
                    .is_some_and(|(body, expected)| crc16_xmodem(body) == expected);
            if valid {
                if let Some(body) = self.buffer.get(header_len..crc_pos) {
                    payloads.push(body.to_vec());
                }
                self.buffer.drain(..total_len);
            } else {
                self.buffer.drain(..1);
            }
        }
        payloads
    }
}

fn read_be_f32(bytes: &[u8], start: usize) -> Option<f32> {
    let bits = wire::be_u32(bytes, start)?;
    let value = f32::from_bits(bits);
    value.is_finite().then_some(value)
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
            // Layout: [0] major, [1] minor, [2] patch, [3..] NUL-terminated or ASCII package name.
            if body.len() < 4 {
                return None;
            }
            let major = *body.first()?;
            let minor = *body.get(1)?;
            let patch = *body.get(2)?;
            let name = wire::ascii_trimmed(body.get(3..)?)?;
            if name == "Float" {
                Some(FloatMessage::Info(FloatPackageIdentity::Float {
                    major,
                    minor,
                    patch,
                }))
            } else {
                Some(FloatMessage::Info(FloatPackageIdentity::OtherPackage {
                    name: name.to_owned(),
                }))
            }
        }
        FLOAT_CMD_GET_RTDATA => {
            // Minimum body: 2 state bytes + 9 f32 fields = 38 bytes.
            if body.len() < 38 {
                return None;
            }
            let state = FloatBalanceState::from_raw(*body.first()?);
            let switch_state = *body.get(1)?;
            let pid_value = read_be_f32(body, 2)?;
            let pitch_deg = read_be_f32(body, 6)?;
            let roll_deg = read_be_f32(body, 10)?;
            let setpoint_deg = read_be_f32(body, 14)?;
            let atr_filtered_current_a = read_be_f32(body, 18)?;
            let atr_offset_deg = read_be_f32(body, 22)?;
            let torquetilt_offset_deg = read_be_f32(body, 26)?;
            let adc1_v = read_be_f32(body, 30)?;
            let adc2_v = read_be_f32(body, 34)?;
            let duty_cycle = read_be_f32(body, 38).filter(|v| (-1.0..=1.0).contains(v));
            let voltage_v = read_be_f32(body, 42).filter(|v| *v >= 0.0 && *v < 300.0);
            let speed_kph = read_be_f32(body, 46).filter(|v| v.abs() < 200.0);

            Some(FloatMessage::Realtime(FloatRealtimeData {
                state,
                switch_state,
                pid_value,
                pitch_deg,
                roll_deg,
                setpoint_deg,
                atr_filtered_current_a,
                atr_offset_deg,
                torquetilt_offset_deg,
                adc1_v,
                adc2_v,
                duty_cycle,
                voltage_v,
                speed_kph,
            }))
        }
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
        // Generic VESC controller until confirmed Float package INFO arrives.
        None
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities::default()
    }

    fn subscribe_channels(&self) -> &'static [GattChannel] {
        SUBSCRIBE_CHANNELS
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
        _service: Option<GattChannel>,
        bytes: &[u8],
        monotonic_ms: MonotonicTimestamp,
        output: &mut Vec<SessionOutput>,
    ) {
        if channel != VESC_FLOAT_NOTIFY_CHANNEL {
            return;
        }
        for payload in self.decoder.push(bytes) {
            let Some(message) = decode_float_payload(&payload) else {
                continue;
            };
            match message {
                FloatMessage::Info(identity) => {
                    self.identity = Some(identity);
                }
                FloatMessage::Realtime(rt) => {
                    if let Some(FloatPackageIdentity::OtherPackage { .. }) = self.identity {
                        continue;
                    }
                    let mut delta = TelemetryDelta::empty(monotonic_ms);
                    delta.pitch = Some(source_verified(Angle::from_millidegrees(deg_to_mdeg(
                        rt.pitch_deg,
                    ))));
                    delta.roll = Some(source_verified(Angle::from_millidegrees(deg_to_mdeg(
                        rt.roll_deg,
                    ))));
                    delta.balance_angle = Some(source_verified(Angle::from_millidegrees(
                        deg_to_mdeg(rt.setpoint_deg),
                    )));
                    delta.footpad = Some(rt.footpad_telemetry());
                    if let Some(duty) = rt.duty_cycle {
                        let permille = (duty * 1_000.0).round() as i16;
                        delta.pwm = TelemetryFieldUpdate::Set(source_verified(
                            DutyCycle::from_permille(permille),
                        ));
                    }
                    if let Some(v) = rt.voltage_v {
                        delta.voltage = Some(source_verified(Voltage::from_millivolts(
                            (v * 1_000.0).round() as i32,
                        )));
                    }
                    if let Some(kph) = rt.speed_kph {
                        delta.speed = Some(source_verified(Speed::from_milli_kmh(
                            (kph * 1_000.0).round() as i32,
                        )));
                    }
                    output.push(SessionOutput::Event(DeviceEvent::Telemetry(delta)));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::assert_streaming_codec_matrix;

    fn build_rt_frame(switch_state: u8, adc1: f32, adc2: f32) -> Vec<u8> {
        let mut payload = vec![
            VESC_COMM_CUSTOM_APP_DATA,
            FLOAT_PACKAGE_INTERFACE_ID,
            FLOAT_CMD_GET_RTDATA,
            2, // Running
            switch_state,
        ];
        for val in [
            12.5_f32, // pid
            1.25_f32, // pitch
            -0.5_f32, // roll
            0.75_f32, // setpoint
            8.0_f32,  // atr current
            0.3_f32,  // atr offset
            0.2_f32,  // torquetilt offset
            adc1, adc2, 0.42_f32, // duty
            74.8_f32, // voltage
            24.5_f32, // speed kph
        ] {
            payload.extend_from_slice(&val.to_be_bytes());
        }
        encode_vesc_frame(&payload).expect("encode float rt")
    }

    #[test]
    fn vesc_float_realtime_passes_streaming_matrix_and_decodes_footpad_states() {
        let valid = build_rt_frame(2, 3.1, 3.0);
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
        assert_eq!(delta.voltage.map(|v| v.value.as_millivolts()), Some(74_800));
        assert_eq!(
            delta.footpad.and_then(|f| f.contact_state),
            Some(FootpadContactState::Both)
        );

        let disengaged = build_rt_frame(0, 0.1, 0.1);
        let mut codec = VescFloatCodec::default();
        let mut out = Vec::new();
        codec.ingest_notification(
            VESC_FLOAT_NOTIFY_CHANNEL,
            Some(VESC_FLOAT_SERVICE_CHANNEL),
            &disengaged,
            MonotonicTimestamp::new(10),
            &mut out,
        );
        assert!(matches!(
            out.first(),
            Some(SessionOutput::Event(DeviceEvent::Telemetry(d)))
                if d.footpad.and_then(|f| f.contact_state) == Some(FootpadContactState::None)
        ));
    }

    #[test]
    fn vesc_float_distinguishes_float_from_refloat_and_generic_vesc() {
        let mut float_info = vec![
            VESC_COMM_CUSTOM_APP_DATA,
            FLOAT_PACKAGE_INTERFACE_ID,
            FLOAT_CMD_GET_INFO,
            2,
            1,
            0,
        ];
        float_info.extend_from_slice(b"Float\0");
        let float_frame = encode_vesc_frame(&float_info).expect("encode float info");

        let mut refloat_info = vec![
            VESC_COMM_CUSTOM_APP_DATA,
            FLOAT_PACKAGE_INTERFACE_ID,
            FLOAT_CMD_GET_INFO,
            1,
            3,
            0,
        ];
        refloat_info.extend_from_slice(b"Refloat\0");
        let refloat_frame = encode_vesc_frame(&refloat_info).expect("encode refloat info");

        let mut codec = VescFloatCodec::default();
        let mut out = Vec::new();
        assert_eq!(codec.confirmed_vehicle_kind(), None);

        codec.ingest_notification(
            VESC_FLOAT_NOTIFY_CHANNEL,
            Some(VESC_FLOAT_SERVICE_CHANNEL),
            &refloat_frame,
            MonotonicTimestamp::new(10),
            &mut out,
        );
        assert_eq!(codec.confirmed_vehicle_kind(), None);

        codec.ingest_notification(
            VESC_FLOAT_NOTIFY_CHANNEL,
            Some(VESC_FLOAT_SERVICE_CHANNEL),
            &float_frame,
            MonotonicTimestamp::new(20),
            &mut out,
        );
        assert_eq!(codec.confirmed_vehicle_kind(), Some(VehicleKind::Onewheel));
    }
}
