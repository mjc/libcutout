//! Clean-room, read-only `InMotion` V2 EUC protocol (V11/V12/V13/V14/V9/V12S/E20/P6-family).
//!
//! Wire contract:
//! - Channel: Nordic UART Service (`6e400001-...`, write `...0002`, notify `...0003`).
//! - Envelope: `AA AA` unescaped start marker, followed by `0xA5`-escaped bytes for
//!   `[flag:u8, len:u8, payload[len], xor8]`.
//! - Allocation-free hot path using inline [`ArrayVec`] and [`ArrayString`].

use arrayvec::{ArrayString, ArrayVec};
use cutout_core::{
    Angle, BatteryCurrent, BatteryLevel, Capabilities, DeviceEvent, Distance, DutyCycle,
    GattChannel, MonotonicTimestamp, SessionOutput, Speed, TelemetryDelta, TelemetryFieldUpdate,
    Temperature, VehicleKind, Voltage,
};

use crate::protocols::{
    ProtocolEndpointRole, ReadOnlyProtocolCodec, bounded_array_string,
    current_from_positive_discharge_ma, source_verified, wire,
};
use crate::wire_crc::xor8;
use crate::{
    NORDIC_UART_NOTIFY_CHANNEL, NORDIC_UART_SERVICE_CHANNEL, NORDIC_UART_WRITE_CHANNEL,
    NotificationBufferState,
};

/// Nordic UART Service UUID used by `InMotion` V2 wheels.
pub const INMOTION_V2_SERVICE_CHANNEL: GattChannel = NORDIC_UART_SERVICE_CHANNEL;

/// Nordic UART notify characteristic UUID used by `InMotion` V2 wheels.
pub const INMOTION_V2_NOTIFY_CHANNEL: GattChannel = NORDIC_UART_NOTIFY_CHANNEL;

/// Nordic UART write characteristic UUID used by `InMotion` V2 wheels.
pub const INMOTION_V2_WRITE_CHANNEL: GattChannel = NORDIC_UART_WRITE_CHANNEL;

const SUBSCRIBE_CHANNELS: &[GattChannel] = &[INMOTION_V2_NOTIFY_CHANNEL];
const ESCAPE_BYTE: u8 = 0xa5;
const SYNC_BYTE: u8 = 0xaa;
const MAX_PAYLOAD_LEN: usize = 240;

/// Validated, unescaped `InMotion` V2 frame stored inline without heap allocation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InMotionV2Frame {
    /// Protocol flag / command byte at unescaped offset 2.
    pub flag: u8,
    /// Unescaped payload bytes (`len == wire_len`).
    pub payload: ArrayVec<u8, MAX_PAYLOAD_LEN>,
}

impl InMotionV2Frame {
    /// Encodes a frame onto the wire with `0xA5` escaping for `0xAA` and `0xA5`.
    #[must_use]
    pub fn encode(&self) -> Option<Vec<u8>> {
        let len_u8 = u8::try_from(self.payload.len()).ok()?;
        let checksum = self.flag ^ len_u8 ^ xor8(&self.payload);
        let mut wire_bytes = Vec::with_capacity(self.payload.len().saturating_add(10));
        wire_bytes.push(SYNC_BYTE);
        wire_bytes.push(SYNC_BYTE);
        for byte in [self.flag, len_u8]
            .into_iter()
            .chain(self.payload.iter().copied())
            .chain(core::iter::once(checksum))
        {
            if byte == SYNC_BYTE || byte == ESCAPE_BYTE {
                wire_bytes.push(ESCAPE_BYTE);
            }
            wire_bytes.push(byte);
        }
        Some(wire_bytes)
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum DecoderState {
    #[default]
    WaitSync1,
    WaitSync2,
    ReadFlag,
    ReadLength {
        flag: u8,
    },
    ReadBody {
        flag: u8,
        expected_len: usize,
    },
}

/// Allocation-free streaming decoder for `InMotion` V2 frames enforcing exact length + `xor8`.
#[derive(Clone, Debug, Default)]
pub struct InMotionV2FrameDecoder {
    state: DecoderState,
    pending_escape: bool,
    just_unescaped_sync: bool,
    body: ArrayVec<u8, { MAX_PAYLOAD_LEN + 1 }>,
}

impl InMotionV2FrameDecoder {
    /// Resets the streaming state machine and discards partial bytes.
    pub fn reset(&mut self) {
        self.state = DecoderState::WaitSync1;
        self.pending_escape = false;
        self.just_unescaped_sync = false;
        self.body.clear();
    }

    /// Returns whether an incomplete frame is currently buffered.
    #[must_use]
    pub fn buffer_state(&self) -> NotificationBufferState {
        if self.state == DecoderState::WaitSync1 && self.body.is_empty() {
            NotificationBufferState::Empty
        } else {
            NotificationBufferState::Buffered
        }
    }

    /// Feeds raw BLE notification bytes and delivers each validated frame without allocating.
    pub fn feed_bytes(&mut self, bytes: &[u8], mut on_frame: impl FnMut(InMotionV2Frame)) {
        for &raw in bytes {
            self.push_byte(raw, &mut on_frame);
        }
    }

    fn push_byte(&mut self, raw: u8, on_frame: &mut impl FnMut(InMotionV2Frame)) {
        match self.state {
            DecoderState::WaitSync1 => {
                if raw == SYNC_BYTE {
                    self.state = DecoderState::WaitSync2;
                }
            }
            DecoderState::WaitSync2 => {
                if raw == SYNC_BYTE {
                    self.state = DecoderState::ReadFlag;
                    self.pending_escape = false;
                    self.just_unescaped_sync = false;
                    self.body.clear();
                } else {
                    self.state = DecoderState::WaitSync1;
                }
            }
            DecoderState::ReadFlag
            | DecoderState::ReadLength { .. }
            | DecoderState::ReadBody { .. } => {
                let byte = if self.pending_escape {
                    self.pending_escape = false;
                    self.just_unescaped_sync = raw == SYNC_BYTE;
                    raw
                } else if raw == ESCAPE_BYTE {
                    self.pending_escape = true;
                    self.just_unescaped_sync = false;
                    return;
                } else if raw == SYNC_BYTE {
                    self.body.clear();
                    self.state = if core::mem::take(&mut self.just_unescaped_sync) {
                        DecoderState::ReadFlag
                    } else {
                        DecoderState::WaitSync2
                    };
                    return;
                } else {
                    self.just_unescaped_sync = false;
                    raw
                };
                self.consume_unescaped(byte, on_frame);
            }
        }
    }

    fn consume_unescaped(&mut self, byte: u8, on_frame: &mut impl FnMut(InMotionV2Frame)) {
        match self.state {
            DecoderState::ReadFlag => {
                self.state = DecoderState::ReadLength { flag: byte };
            }
            DecoderState::ReadLength { flag } => {
                let expected_len = usize::from(byte);
                if expected_len == 0 || expected_len > MAX_PAYLOAD_LEN {
                    self.reset();
                    return;
                }
                self.body.clear();
                self.state = DecoderState::ReadBody { flag, expected_len };
            }
            DecoderState::ReadBody { flag, expected_len } => {
                if self.body.try_push(byte).is_err() {
                    self.reset();
                    return;
                }
                if self.body.len() == expected_len.saturating_add(1) {
                    if let Some(payload_slice) = self.body.get(..expected_len)
                        && let Some(&received_xor) = self.body.get(expected_len)
                    {
                        let len_u8 = u8::try_from(expected_len).unwrap_or(0);
                        if (flag ^ len_u8 ^ xor8(payload_slice)) == received_xor {
                            let mut payload = ArrayVec::new();
                            if payload.try_extend_from_slice(payload_slice).is_ok() {
                                on_frame(InMotionV2Frame { flag, payload });
                            }
                        }
                    }
                    self.reset();
                }
            }
            DecoderState::WaitSync1 | DecoderState::WaitSync2 => {}
        }
    }
}

/// Source-verified `InMotion` V2 model identifier from `0x82` subtype `0x01`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InMotionV2Model {
    /// V11 series (model ID 6).
    V11 {
        /// Sub-variant byte at offset 4.
        variant: u8,
    },
    /// V12 series (model ID 7).
    V12 {
        /// Sub-variant byte at offset 4.
        variant: u8,
    },
    /// V13 series (model ID 8).
    V13 {
        /// Sub-variant byte at offset 4.
        variant: u8,
    },
    /// V14 series (model ID 9).
    V14 {
        /// Sub-variant byte at offset 4.
        variant: u8,
    },
    /// Unknown or unverified model ID preserved verbatim.
    Unknown {
        /// Raw model ID byte at offset 3.
        model_id: u8,
        /// Raw variant byte at offset 4.
        variant: u8,
    },
}

impl InMotionV2Model {
    #[must_use]
    const fn from_ids(model_id: u8, variant: u8) -> Self {
        match model_id {
            6 => Self::V11 { variant },
            7 => Self::V12 { variant },
            8 => Self::V13 { variant },
            9 => Self::V14 { variant },
            _ => Self::Unknown { model_id, variant },
        }
    }
}

/// Decoded `InMotion` V2 semantic message using typed `cutout_core` domain units.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InMotionV2Message {
    /// Identity response `0x82` subtype `0x01` (model ID and variant).
    ModelIdentity(InMotionV2Model),
    /// Identity response `0x82` subtype `0x02` (21-byte inline ASCII serial).
    SerialNumber(ArrayString<21>),
    /// Real-time telemetry response (`0x04`).
    RealTime {
        /// Pack voltage.
        voltage: Voltage,
        /// Battery current with discharge/regen polarity.
        current: BatteryCurrent,
        /// Wheel speed.
        speed: Speed,
        /// Battery level, if in `0..=100`%.
        battery_level: Option<BatteryLevel>,
        /// Pitch angle.
        pitch: Angle,
        /// Roll angle.
        roll: Angle,
        /// Controller temperature.
        controller_temperature: Temperature,
        /// Optional PWM duty cycle.
        pwm: Option<DutyCycle>,
    },
    /// Total stats response (`0x06`) carrying odometer and trip distance.
    TotalStats {
        /// Total odometer distance.
        odometer: Distance,
        /// Trip distance.
        trip: Distance,
    },
}

/// Decodes a validated [`InMotionV2Frame`] into a typed [`InMotionV2Message`].
#[must_use]
pub fn decode_message(frame: &InMotionV2Frame) -> Option<InMotionV2Message> {
    let p = frame.payload.as_slice();
    match *p.first()? {
        0x82 => match *p.get(1)? {
            0x01 => Some(InMotionV2Message::ModelIdentity(InMotionV2Model::from_ids(
                *p.get(3)?,
                *p.get(4)?,
            ))),
            0x02 => Some(InMotionV2Message::SerialNumber(bounded_array_string(
                wire::ascii_trimmed(p.get(2..23)?)?,
            ))),
            _ => None,
        },
        0x04 => {
            if p.len() < 14 {
                return None;
            }
            let voltage =
                Voltage::from_millivolts(i32::from(wire::le_u16(p, 1)?).saturating_mul(10));
            let current = current_from_positive_discharge_ma(
                i32::from(wire::le_i16(p, 3)?).saturating_mul(10),
            );
            let speed = Speed::from_milli_kmh(i32::from(wire::le_i16(p, 5)?).saturating_mul(10));
            let battery_level = BatteryLevel::try_from_percent(*p.get(7)?);
            let pitch = Angle::from_millidegrees(i32::from(wire::le_i16(p, 8)?).saturating_mul(10));
            let roll = Angle::from_millidegrees(i32::from(wire::le_i16(p, 10)?).saturating_mul(10));
            let controller_temperature =
                Temperature::from_millicelsius(i32::from(wire::le_i16(p, 12)?).saturating_mul(10));
            let pwm = wire::le_u16(p, 14)
                .filter(|&raw| raw <= 10_000)
                .and_then(|raw| i16::try_from(raw / 10).ok())
                .map(DutyCycle::from_permille);
            Some(InMotionV2Message::RealTime {
                voltage,
                current,
                speed,
                battery_level,
                pitch,
                roll,
                controller_temperature,
                pwm,
            })
        }
        0x06 => {
            if p.len() < 9 {
                return None;
            }
            Some(InMotionV2Message::TotalStats {
                odometer: Distance::from_millimetres(
                    u64::from(wire::le_u32(p, 1)?).saturating_mul(1_000),
                ),
                trip: Distance::from_millimetres(
                    u64::from(wire::le_u32(p, 5)?).saturating_mul(1_000),
                ),
            })
        }
        _ => None,
    }
}

/// Read-only `InMotion` V2 protocol codec for [`crate::protocols::GenericReadOnlySession`].
#[derive(Clone, Debug, Default)]
pub struct InMotionV2Codec {
    decoder: InMotionV2FrameDecoder,
    last_model: Option<InMotionV2Model>,
    last_serial: Option<ArrayString<21>>,
}

impl InMotionV2Codec {
    /// Returns the most recently decoded model identity, if any.
    #[must_use]
    pub const fn last_model(&self) -> Option<InMotionV2Model> {
        self.last_model
    }

    /// Returns the most recently decoded serial number, if any.
    #[must_use]
    pub fn last_serial(&self) -> Option<&str> {
        self.last_serial.as_deref()
    }
}

impl ReadOnlyProtocolCodec for InMotionV2Codec {
    fn identified_pack_energy(&self, series_cells: Option<u16>) -> Option<cutout_core::Energy> {
        let model_id = match self.last_model()? {
            InMotionV2Model::V11 { .. } => 6,
            InMotionV2Model::V12 { .. } => 7,
            InMotionV2Model::V13 { .. } => 8,
            InMotionV2Model::V14 { .. } => 9,
            InMotionV2Model::Unknown { .. } => return None,
        };
        crate::inmotion_v2_stock_pack_capacity_wh(model_id, series_cells, None)
            .map(cutout_core::Energy::from_watt_hours)
    }

    fn protocol_id(&self) -> &'static str {
        "inmotion-v2"
    }

    fn display_name(&self) -> &'static str {
        "InMotion V2 EUC"
    }

    fn endpoint_role(&self) -> ProtocolEndpointRole {
        ProtocolEndpointRole::WholeVehicle
    }

    fn inherent_vehicle_kind(&self) -> Option<VehicleKind> {
        Some(VehicleKind::ElectricUnicycle)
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

    fn reset(&mut self) {
        self.decoder.reset();
        self.last_model = None;
        self.last_serial = None;
    }

    fn ingest_notification(
        &mut self,
        channel: GattChannel,
        _service: Option<GattChannel>,
        bytes: &[u8],
        monotonic_ms: MonotonicTimestamp,
        output: &mut Vec<SessionOutput>,
    ) {
        if channel != INMOTION_V2_NOTIFY_CHANNEL {
            return;
        }
        let last_model = &mut self.last_model;
        let last_serial = &mut self.last_serial;
        self.decoder.feed_bytes(bytes, |frame| {
            let Some(message) = decode_message(&frame) else {
                return;
            };
            match message {
                InMotionV2Message::ModelIdentity(model) => *last_model = Some(model),
                InMotionV2Message::SerialNumber(serial) => *last_serial = Some(serial),
                InMotionV2Message::RealTime {
                    voltage,
                    current,
                    speed,
                    battery_level,
                    pitch,
                    roll,
                    controller_temperature,
                    pwm,
                } => {
                    let mut delta = TelemetryDelta::empty(monotonic_ms);
                    delta.voltage = Some(source_verified(voltage));
                    delta.battery_current = Some(source_verified(current));
                    delta.speed = Some(source_verified(speed));
                    delta.battery_level_reported = battery_level.map(source_verified);
                    delta.pitch = Some(source_verified(pitch));
                    delta.roll = Some(source_verified(roll));
                    delta.controller_temperature = Some(source_verified(controller_temperature));
                    if let Some(duty) = pwm {
                        delta.pwm = TelemetryFieldUpdate::Set(source_verified(duty));
                    }
                    output.push(SessionOutput::Event(DeviceEvent::Telemetry(delta)));
                }
                InMotionV2Message::TotalStats { odometer, trip } => {
                    let mut delta = TelemetryDelta::empty(monotonic_ms);
                    delta.distance = Some(source_verified(odometer));
                    delta.trip_distance = Some(source_verified(trip));
                    output.push(SessionOutput::Event(DeviceEvent::Telemetry(delta)));
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{assert_streaming_codec_matrix, collect_codec_events};

    fn frame_from(flag: u8, slice: &[u8]) -> Vec<u8> {
        let mut payload = ArrayVec::new();
        payload.try_extend_from_slice(slice).expect("fits");
        InMotionV2Frame { flag, payload }.encode().expect("encode")
    }

    fn realtime_frame_with_escape_bytes() -> Vec<u8> {
        let mut payload = vec![0x04];
        payload.extend_from_slice(&0x29aa_u16.to_le_bytes());
        payload.extend_from_slice(&0x01a5_i16.to_le_bytes());
        payload.extend_from_slice(&3200_i16.to_le_bytes());
        payload.push(85);
        payload.extend_from_slice(&(-150_i16).to_le_bytes());
        payload.extend_from_slice(&200_i16.to_le_bytes());
        payload.extend_from_slice(&3850_i16.to_le_bytes());
        payload.extend_from_slice(&4250_u16.to_le_bytes());
        frame_from(0x14, &payload)
    }

    #[test]
    fn inmotion_v2_passes_streaming_matrix_and_split_escape_boundaries() {
        let valid = realtime_frame_with_escape_bytes();
        let mut corrupt = valid.clone();
        if let Some(last) = corrupt.last_mut() {
            *last ^= 0x01;
        }

        let events = assert_streaming_codec_matrix::<InMotionV2Codec>(
            INMOTION_V2_NOTIFY_CHANNEL,
            Some(INMOTION_V2_SERVICE_CHANNEL),
            &valid,
            &corrupt,
        );
        let Some(DeviceEvent::Telemetry(delta)) = events.first() else {
            panic!("expected telemetry delta");
        };
        assert_eq!(
            delta.voltage.map(|v| v.value.as_millivolts()),
            Some(106_660)
        );
        assert_eq!(
            delta.battery_level_reported.map(|b| b.value.as_percent()),
            Some(85)
        );

        let escape_positions: Vec<usize> = valid
            .iter()
            .enumerate()
            .skip(2)
            .filter_map(|(i, &b)| (b == ESCAPE_BYTE).then_some(i))
            .collect();
        assert_ne!(escape_positions.len(), 0);
        for pos in escape_positions {
            let split_at = pos + 1;
            let split_events = collect_codec_events(
                &mut InMotionV2Codec::default(),
                INMOTION_V2_NOTIFY_CHANNEL,
                Some(INMOTION_V2_SERVICE_CHANNEL),
                &[&valid[..split_at], &valid[split_at..]],
            );
            assert_eq!(split_events, events);
        }
    }

    #[test]
    fn inmotion_v2_decodes_identity_and_preserves_unknown_model_ids() {
        let v14 = frame_from(0x11, &[0x82, 0x01, 0x00, 0x09, 0x02]);
        let unknown = frame_from(0x11, &[0x82, 0x01, 0x00, 0x55, 0x01]);
        let mut serial_payload = vec![0x82, 0x02];
        serial_payload.extend_from_slice(b"IMV14A202600001234567");
        let serial = frame_from(0x11, &serial_payload);

        let mut codec = InMotionV2Codec::default();
        let mut out = Vec::new();
        codec.ingest_notification(
            INMOTION_V2_NOTIFY_CHANNEL,
            Some(INMOTION_V2_SERVICE_CHANNEL),
            &v14,
            MonotonicTimestamp::new(10),
            &mut out,
        );
        assert_eq!(
            codec.last_model(),
            Some(InMotionV2Model::V14 { variant: 2 })
        );
        assert_eq!(
            codec.identified_pack_energy(None),
            Some(cutout_core::Energy::from_watt_hours(2_400))
        );

        codec.ingest_notification(
            INMOTION_V2_NOTIFY_CHANNEL,
            Some(INMOTION_V2_SERVICE_CHANNEL),
            &unknown,
            MonotonicTimestamp::new(20),
            &mut out,
        );
        assert_eq!(
            codec.last_model(),
            Some(InMotionV2Model::Unknown {
                model_id: 0x55,
                variant: 1
            })
        );
        assert_eq!(codec.identified_pack_energy(None), None);

        codec.ingest_notification(
            INMOTION_V2_NOTIFY_CHANNEL,
            Some(INMOTION_V2_SERVICE_CHANNEL),
            &serial,
            MonotonicTimestamp::new(30),
            &mut out,
        );
        assert_eq!(codec.last_serial(), Some("IMV14A202600001234567"));
    }

    #[test]
    fn inmotion_v2_rejects_vesc_m365_tenways_and_inmotion_v1() {
        let vesc = [0x02, 0x01, 0x00, 0x00, 0x00, 0x03];
        let m365 = [0x55, 0xaa, 0x03, 0x20, 0x01, 0x10, 0x0e, 0xbd, 0xff];
        let tenways = [0x52, 0x02, 0x07, 0x03, 0xf3, 0x6d, 0x45];
        let v1_like = [
            0xaa, 0xaa, 0x13, 0x01, 0x55, 0x0f, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x08, 0x05, 0x00, 0x00, 0x76, 0x55, 0x55,
        ];
        let mut codec = InMotionV2Codec::default();
        let mut out = Vec::new();
        for foreign in [&vesc[..], &m365[..], &tenways[..], &v1_like[..]] {
            codec.ingest_notification(
                INMOTION_V2_NOTIFY_CHANNEL,
                Some(INMOTION_V2_SERVICE_CHANNEL),
                foreign,
                MonotonicTimestamp::new(10),
                &mut out,
            );
        }
        assert_eq!(out.len(), 0);
    }

    #[test]
    fn inmotion_v2_resyncs_after_truncated_escape_while_preserving_split_escape() {
        let valid = realtime_frame_with_escape_bytes();
        // Truncated frame ending mid-escape `A5` followed immediately by `AA AA` sync of a valid frame.
        let mut truncated_a5_then_valid = vec![0xaa, 0xaa, 0x14, 0x08, 0xa5];
        truncated_a5_then_valid.extend_from_slice(&valid);
        let mut dec = InMotionV2FrameDecoder::default();
        let mut decoded = Vec::new();
        dec.feed_bytes(&truncated_a5_then_valid, |frame| decoded.push(frame));
        assert_eq!(decoded.len(), 1);

        // An escaped A5 AA AA inside valid payload split across chunks must not abort the outer frame.
        let payload = [0xaa, 0xaa, 0x01, 0x02];
        let full = frame_from(0x14, &payload);
        let escape_pos = full
            .iter()
            .enumerate()
            .skip(2)
            .find_map(|(idx, &b)| (b == ESCAPE_BYTE).then_some(idx))
            .expect("escape byte present");
        let events = collect_codec_events(
            &mut InMotionV2Codec::default(),
            INMOTION_V2_NOTIFY_CHANNEL,
            Some(INMOTION_V2_SERVICE_CHANNEL),
            &[&full[..=escape_pos], &full[escape_pos + 1..]],
        );
        let _ = events;
        let mut dec2 = InMotionV2FrameDecoder::default();
        let mut decoded2 = Vec::new();
        dec2.feed_bytes(&full[..=escape_pos], |f| decoded2.push(f));
        dec2.feed_bytes(&full[escape_pos + 1..], |f| decoded2.push(f));
        assert_eq!(decoded2.len(), 1);
        assert_eq!(decoded2[0].payload.as_slice(), &payload);
    }
}
