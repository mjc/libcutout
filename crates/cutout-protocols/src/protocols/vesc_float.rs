//! Clean-room, read-only VESC `Float` package telemetry codec.
//!
//! Wire contract:
//! - Outer transport: standard VESC `02`/`03` UART frames + `CRC16/XMODEM` over Nordic UART.
//! - Inner payload: `COMM_CUSTOM_APP_DATA` (`0x24`), package interface `0x65` (`101`),
//!   subcommands `0x00` (INFO) and `0x01` (RTDATA).
//! - Allocation-free hot path using [`BoundedStreamBuffer`], inline [`ArrayVec`], and [`ArrayString`].

use arrayvec::{ArrayString, ArrayVec};
use cutout_core::{
    Angle, Capabilities, DeviceEvent, DutyCycle, FirmwareInfo, FootpadAdcReading,
    FootpadContactObservation, FootpadContactState, FootpadTelemetryPatch, GattChannel, Measured,
    MonotonicTimestamp, ReadOnlyResponse, SessionOutput, Speed, TelemetryDelta,
    TelemetryFieldUpdate, VehicleKind, Voltage,
};

use crate::protocols::{
    ProtocolEndpointRole, ReadOnlyProtocolCodec, bounded_array_string, source_verified,
    stream::{BoundedStreamBuffer, FrameScan},
    wire,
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
/// `Float` subcommand: real-time balance data.
pub const FLOAT_CMD_GET_RTDATA: u8 = 0x01;

const SUBSCRIBE_CHANNELS: &[GattChannel] = &[VESC_FLOAT_NOTIFY_CHANNEL];
const MAX_FRAME_LEN: usize = 512;
const MAX_BUFFER_LEN: usize = 1024;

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
    /// Derives contact from the reported switch state and preserves footpad ADC readings.
    #[must_use]
    #[allow(
        clippy::cast_possible_truncation,
        reason = "bounded footpad ADC voltages rounded into integer milliunits"
    )]
    pub fn footpad_telemetry(&self) -> FootpadTelemetryPatch {
        let contact_state = match self.switch_state {
            0 => Some(FootpadContactState::None),
            // Float's half-switch state does not identify which footpad is active.
            1 => None,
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
#[derive(Clone, Copy, Debug, PartialEq)]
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
                    name: bounded_array_string(name),
                }))
            }
        }
        FLOAT_CMD_GET_RTDATA => {
            if body.len() < 38 {
                return None;
            }
            Some(FloatMessage::Realtime(FloatRealtimeData {
                state: FloatBalanceState::from_raw(*body.first()?),
                switch_state: *body.get(1)?,
                pid_value: wire::be_f32(body, 2)?,
                pitch_deg: wire::be_f32(body, 6)?,
                roll_deg: wire::be_f32(body, 10)?,
                setpoint_deg: wire::be_f32(body, 14)?,
                atr_filtered_current_a: wire::be_f32(body, 18)?,
                atr_offset_deg: wire::be_f32(body, 22)?,
                torquetilt_offset_deg: wire::be_f32(body, 26)?,
                adc1_v: wire::be_f32(body, 30)?,
                adc2_v: wire::be_f32(body, 34)?,
                duty_cycle: wire::be_f32(body, 38).filter(|v| (-1.0..=1.0).contains(v)),
                voltage_v: wire::be_f32(body, 42).filter(|v| *v >= 0.0 && *v < 300.0),
                speed_kph: wire::be_f32(body, 46).filter(|v| v.abs() < 200.0),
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
        });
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
            2,
            switch_state,
        ];
        for val in [
            12.5_f32, 1.25_f32, -0.5_f32, 0.75_f32, 8.0_f32, 0.3_f32, 0.2_f32, adc1, adc2,
            0.42_f32, 74.8_f32, 24.5_f32,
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
            delta
                .footpad
                .and_then(|patch| patch.contact)
                .and_then(|contact| contact.contact_state),
            Some(FootpadContactState::Both)
        );
    }

    #[test]
    fn vesc_float_contact_uses_reported_switch_state_when_adc_disagrees() {
        for (switch_state, adc1, adc2, expected_contact) in [
            (0, 3.1, 3.0, Some(FootpadContactState::None)),
            (1, 3.1, 1.5, None),
            (1, 1.5, 3.1, None),
            (2, 0.1, 0.2, Some(FootpadContactState::Both)),
        ] {
            let frame = build_rt_frame(switch_state, adc1, adc2);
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
        assert!(matches!(
            out.first(),
            Some(SessionOutput::Event(DeviceEvent::ReadOnlyResponse(
                ReadOnlyResponse::Firmware(fw)
            ))) if fw.firmware_major.map(|v| v.value) == Some(2)
                && fw.firmware_minor.map(|v| v.value) == Some(1)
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
            1,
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
