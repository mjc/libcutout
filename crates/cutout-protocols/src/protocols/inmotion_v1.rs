//! Clean-room, read-only `InMotion` V1 legacy EUC protocol (V5, V8, V8F, V10, V10F).
//!
//! Wire contract:
//! - Channel: Notify `FFE0`/`FFE4`; Write `FFE5`/`FFE9`.
//! - Envelope: `AA AA`, `0xA5`-escaped body, `55 55` trailer, end-relative `sum8` at `len - 3`.
//! - Allocation-free hot path using inline [`ArrayVec`].

use arrayvec::ArrayVec;
use cutout_core::{
    BatteryCurrent, Capabilities, DeviceEvent, Distance, GattChannel, MonotonicTimestamp,
    SessionOutput, Speed, TelemetryDelta, Temperature, VehicleKind, Voltage,
};

use crate::protocols::{
    ProtocolEndpointRole, ReadOnlyProtocolCodec, current_from_positive_discharge_ma,
    source_verified, wire,
};
use crate::wire_crc::sum8;
use crate::{NotificationBufferState, SHARED_FFE0_SERVICE_CHANNEL, bluetooth_base_uuid};

/// `InMotion` V1 notify service UUID (`FFE0`).
pub const INMOTION_V1_NOTIFY_SERVICE: GattChannel = SHARED_FFE0_SERVICE_CHANNEL;

/// `InMotion` V1 notify characteristic UUID (`FFE4`).
pub const INMOTION_V1_NOTIFY_CHANNEL: GattChannel = bluetooth_base_uuid(0xffe4);

/// `InMotion` V1 write service UUID (`FFE5`).
pub const INMOTION_V1_WRITE_SERVICE: GattChannel = bluetooth_base_uuid(0xffe5);

/// `InMotion` V1 write characteristic UUID (`FFE9`).
pub const INMOTION_V1_WRITE_CHANNEL: GattChannel = bluetooth_base_uuid(0xffe9);

/// CAN-style message ID for `InMotion` V1 fast live telemetry.
pub const CAN_ID_FAST_INFO: u32 = 0x0f55_0113;

/// CAN-style message ID for `InMotion` V1 slow telemetry (odometer / trip).
pub const CAN_ID_SLOW_INFO: u32 = 0x0f55_0114;

const SUBSCRIBE_CHANNELS: &[GattChannel] = &[INMOTION_V1_NOTIFY_CHANNEL];
const SYNC_BYTE: u8 = 0xaa;
const TRAILER_BYTE: u8 = 0x55;
const ESCAPE_BYTE: u8 = 0xa5;
const MIN_BODY_LEN: usize = 17;
const MAX_BODY_LEN: usize = 256;

/// Validated, unescaped `InMotion` V1 frame stored inline without heap allocation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InMotionV1Frame {
    /// LE u32 CAN-style command ID from unescaped offset `2..6`.
    pub can_id: u32,
    /// Payload bytes stored inline.
    pub payload: ArrayVec<u8, MAX_BODY_LEN>,
    /// Format byte from ordinary offset 16.
    pub format: u8,
    /// Command ordinal from ordinary offset 17.
    pub command_ordinal: u8,
}

impl InMotionV1Frame {
    /// Parses one unescaped body using strict end-relative `sum8` at `len - 3`.
    #[must_use]
    pub fn decode_unescaped_body(body: &[u8]) -> Option<Self> {
        if body.len() < MIN_BODY_LEN || body.len() > MAX_BODY_LEN {
            return None;
        }
        let checksum_index = body.len().checked_sub(1)?;
        if sum8(body.get(..checksum_index)?) != *body.get(checksum_index)? {
            return None;
        }
        let can_id = wire::le_u32(body, 0)?;
        let mut payload = ArrayVec::new();
        if body.len() == MIN_BODY_LEN {
            if *body.get(13)? != 0x05 {
                return None;
            }
            let payload_len = usize::from(*body.get(12)?);
            if payload_len > 8 {
                return None;
            }
            payload
                .try_extend_from_slice(body.get(4..4 + payload_len)?)
                .ok()?;
            return Some(Self {
                can_id,
                payload,
                format: *body.get(14)?,
                command_ordinal: *body.get(15)?,
            });
        }
        payload
            .try_extend_from_slice(body.get(4..checksum_index)?)
            .ok()?;
        Some(Self {
            can_id,
            payload,
            format: 0,
            command_ordinal: 0,
        })
    }

    /// Encodes an ordinary 21-byte `InMotion` V1 frame with `0xA5` escaping on the body.
    #[must_use]
    pub fn encode_ordinary(&self) -> Option<Vec<u8>> {
        if self.payload.len() > 8 {
            return None;
        }
        let mut body = [0_u8; MIN_BODY_LEN];
        body[0..4].copy_from_slice(&self.can_id.to_le_bytes());
        body.get_mut(4..4 + self.payload.len())?
            .copy_from_slice(&self.payload);
        body[12] = u8::try_from(self.payload.len()).ok()?;
        body[13] = 0x05;
        body[14] = self.format;
        body[15] = self.command_ordinal;
        body[16] = sum8(&body[..16]);

        let mut wire_bytes = Vec::with_capacity(32);
        wire_bytes.push(SYNC_BYTE);
        wire_bytes.push(SYNC_BYTE);
        for byte in body {
            if byte == SYNC_BYTE || byte == TRAILER_BYTE || byte == ESCAPE_BYTE {
                wire_bytes.push(ESCAPE_BYTE);
            }
            wire_bytes.push(byte);
        }
        wire_bytes.push(TRAILER_BYTE);
        wire_bytes.push(TRAILER_BYTE);
        Some(wire_bytes)
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum V1State {
    #[default]
    WaitHeader1,
    WaitHeader2,
    InBody,
    SawTrailer1,
}

/// Allocation-free streaming decoder for `InMotion` V1 frames (`AA AA ... 55 55`, `0xA5` escape).
#[derive(Clone, Debug, Default)]
pub struct InMotionV1FrameDecoder {
    state: V1State,
    pending_escape: bool,
    prev_unescaped_sync: bool,
    body: ArrayVec<u8, MAX_BODY_LEN>,
}

impl InMotionV1FrameDecoder {
    /// Resets the streaming state machine and discards buffered partial bytes.
    pub fn reset(&mut self) {
        self.state = V1State::WaitHeader1;
        self.pending_escape = false;
        self.prev_unescaped_sync = false;
        self.body.clear();
    }

    /// Returns whether an incomplete frame is currently buffered.
    #[must_use]
    pub fn buffer_state(&self) -> NotificationBufferState {
        if self.state == V1State::WaitHeader1 && self.body.is_empty() {
            NotificationBufferState::Empty
        } else {
            NotificationBufferState::Buffered
        }
    }

    /// Feeds raw BLE notification bytes and delivers each validated frame without allocating.
    pub fn feed_bytes(&mut self, bytes: &[u8], mut on_frame: impl FnMut(InMotionV1Frame)) {
        for &raw in bytes {
            self.push_byte(raw, &mut on_frame);
        }
    }

    fn push_byte(&mut self, raw: u8, on_frame: &mut impl FnMut(InMotionV1Frame)) {
        match self.state {
            V1State::WaitHeader1 => {
                if raw == SYNC_BYTE {
                    self.state = V1State::WaitHeader2;
                }
            }
            V1State::WaitHeader2 => {
                if raw == SYNC_BYTE {
                    self.state = V1State::InBody;
                    self.pending_escape = false;
                    self.prev_unescaped_sync = false;
                    self.body.clear();
                } else {
                    self.state = V1State::WaitHeader1;
                }
            }
            V1State::InBody => {
                if self.pending_escape {
                    self.pending_escape = false;
                    self.prev_unescaped_sync = false;
                    self.push_body_byte(raw);
                    return;
                }
                if raw == ESCAPE_BYTE {
                    self.pending_escape = true;
                    self.prev_unescaped_sync = false;
                } else if raw == TRAILER_BYTE {
                    self.state = V1State::SawTrailer1;
                    self.prev_unescaped_sync = false;
                } else if raw == SYNC_BYTE {
                    if self.prev_unescaped_sync {
                        // Missing trailer followed by a fresh unescaped AA AA sync header.
                        self.body.clear();
                        self.pending_escape = false;
                        self.prev_unescaped_sync = false;
                    } else {
                        self.prev_unescaped_sync = true;
                        let _ = self.push_body_byte(raw);
                    }
                } else {
                    self.prev_unescaped_sync = false;
                    self.push_body_byte(raw);
                }
            }
            V1State::SawTrailer1 => {
                if raw == TRAILER_BYTE {
                    if let Some(frame) = InMotionV1Frame::decode_unescaped_body(&self.body) {
                        on_frame(frame);
                    }
                    self.reset();
                } else if raw == ESCAPE_BYTE {
                    if self.push_body_byte(TRAILER_BYTE) {
                        self.state = V1State::InBody;
                        self.pending_escape = true;
                        self.prev_unescaped_sync = false;
                    }
                } else if self.push_body_byte(TRAILER_BYTE) && self.push_body_byte(raw) {
                    self.state = V1State::InBody;
                    self.prev_unescaped_sync = raw == SYNC_BYTE;
                }
            }
        }
    }

    fn push_body_byte(&mut self, byte: u8) -> bool {
        if self.body.try_push(byte).is_err() {
            self.reset();
            false
        } else {
            true
        }
    }
}

/// Decoded `InMotion` V1 telemetry message using typed `cutout_core` domain units.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InMotionV1Message {
    /// Fast info (`0x0F550113`).
    FastInfo {
        /// Wheel speed.
        speed: Speed,
        /// Pack voltage.
        voltage: Voltage,
        /// Battery current with discharge/regen polarity.
        current: BatteryCurrent,
        /// Controller temperature.
        temperature: Temperature,
    },
    /// Slow info (`0x0F550114`).
    SlowInfo {
        /// Total odometer distance.
        odometer: Distance,
        /// Trip distance.
        trip: Distance,
    },
}

/// Decodes a validated [`InMotionV1Frame`] into a typed [`InMotionV1Message`].
#[must_use]
pub fn decode_message(frame: &InMotionV1Frame) -> Option<InMotionV1Message> {
    let p = frame.payload.as_slice();
    match frame.can_id {
        CAN_ID_FAST_INFO if p.len() >= 8 => Some(InMotionV1Message::FastInfo {
            speed: Speed::from_milli_kmh(i32::from(wire::le_i16(p, 0)?).saturating_mul(10)),
            voltage: Voltage::from_millivolts(i32::from(wire::le_u16(p, 2)?).saturating_mul(10)),
            current: current_from_positive_discharge_ma(
                i32::from(wire::le_i16(p, 4)?).saturating_mul(10),
            ),
            temperature: Temperature::from_millicelsius(
                i32::from(wire::le_i16(p, 6)?).saturating_mul(10),
            ),
        }),
        CAN_ID_SLOW_INFO if p.len() >= 8 => Some(InMotionV1Message::SlowInfo {
            odometer: Distance::from_millimetres(
                u64::from(wire::le_u32(p, 0)?).saturating_mul(1_000),
            ),
            trip: Distance::from_millimetres(u64::from(wire::le_u32(p, 4)?).saturating_mul(1_000)),
        }),
        _ => None,
    }
}

/// Read-only `InMotion` V1 protocol codec for [`crate::protocols::GenericReadOnlySession`].
#[derive(Clone, Debug, Default)]
pub struct InMotionV1Codec {
    decoder: InMotionV1FrameDecoder,
}

impl ReadOnlyProtocolCodec for InMotionV1Codec {
    fn protocol_id(&self) -> &'static str {
        "inmotion-v1"
    }

    fn display_name(&self) -> &'static str {
        "InMotion V1 Legacy EUC"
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
    }

    fn ingest_notification(
        &mut self,
        channel: GattChannel,
        _service: Option<GattChannel>,
        bytes: &[u8],
        monotonic_ms: MonotonicTimestamp,
        output: &mut Vec<SessionOutput>,
    ) {
        if channel != INMOTION_V1_NOTIFY_CHANNEL {
            return;
        }
        self.decoder.feed_bytes(bytes, |frame| {
            let Some(message) = decode_message(&frame) else {
                return;
            };
            let mut delta = TelemetryDelta::empty(monotonic_ms);
            match message {
                InMotionV1Message::FastInfo {
                    speed,
                    voltage,
                    current,
                    temperature,
                } => {
                    delta.speed = Some(source_verified(speed));
                    delta.voltage = Some(source_verified(voltage));
                    delta.battery_current = Some(source_verified(current));
                    delta.controller_temperature = Some(source_verified(temperature));
                }
                InMotionV1Message::SlowInfo { odometer, trip } => {
                    delta.distance = Some(source_verified(odometer));
                    delta.trip_distance = Some(source_verified(trip));
                }
            }
            output.push(SessionOutput::Event(DeviceEvent::Telemetry(delta)));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{assert_streaming_codec_matrix, collect_codec_events};

    fn fast_info_frame_with_escapes() -> Vec<u8> {
        let mut payload = ArrayVec::new();
        payload
            .try_extend_from_slice(&1850_i16.to_le_bytes())
            .unwrap();
        payload
            .try_extend_from_slice(&0x1faa_u16.to_le_bytes())
            .unwrap();
        payload
            .try_extend_from_slice(&0x02a5_i16.to_le_bytes())
            .unwrap();
        payload
            .try_extend_from_slice(&0x0d55_i16.to_le_bytes())
            .unwrap();

        InMotionV1Frame {
            can_id: CAN_ID_FAST_INFO,
            payload,
            format: 0x01,
            command_ordinal: 0x00,
        }
        .encode_ordinary()
        .expect("encode fast info")
    }

    #[test]
    fn inmotion_v1_passes_streaming_matrix_and_split_escape_boundaries() {
        let valid = fast_info_frame_with_escapes();
        let mut corrupt = valid.clone();
        let sum_pos = corrupt.len() - 3;
        corrupt[sum_pos] ^= 0x01;

        let events = assert_streaming_codec_matrix::<InMotionV1Codec>(
            INMOTION_V1_NOTIFY_CHANNEL,
            Some(INMOTION_V1_NOTIFY_SERVICE),
            &valid,
            &corrupt,
        );
        let Some(DeviceEvent::Telemetry(delta)) = events.first() else {
            panic!("expected telemetry delta");
        };
        assert_eq!(delta.voltage.map(|v| v.value.as_millivolts()), Some(81_060));
        assert_eq!(
            delta
                .controller_temperature
                .map(|t| t.value.as_millicelsius()),
            Some(34_130)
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
                &mut InMotionV1Codec::default(),
                INMOTION_V1_NOTIFY_CHANNEL,
                Some(INMOTION_V1_NOTIFY_SERVICE),
                &[&valid[..split_at], &valid[split_at..]],
            );
            assert_eq!(split_events, events);
        }
    }

    #[test]
    fn inmotion_v1_rejects_missing_trailer_oversized_and_v2_frames() {
        let valid = fast_info_frame_with_escapes();
        let truncated = &valid[..valid.len() - 2];
        let mut oversized = vec![0xaa, 0xaa];
        oversized.extend(std::iter::repeat_n(0x11, 300));
        oversized.extend_from_slice(&[0x55, 0x55]);
        let v2_like = [0xaa, 0xaa, 0x14, 0x03, 0x04, 0x10, 0x20, 0x23];

        let mut codec = InMotionV1Codec::default();
        let mut out = Vec::new();
        for bad in [truncated, &oversized[..], &v2_like[..]] {
            codec.ingest_notification(
                INMOTION_V1_NOTIFY_CHANNEL,
                Some(INMOTION_V1_NOTIFY_SERVICE),
                bad,
                MonotonicTimestamp::new(10),
                &mut out,
            );
        }
        assert_eq!(out.len(), 0);
    }

    #[test]
    fn inmotion_v1_overflow_during_saw_trailer1_resets_cleanly_to_wait_header() {
        let mut dec = InMotionV1FrameDecoder::default();
        let mut stream = vec![0xaa, 0xaa];
        stream.extend(std::iter::repeat_n(0x11, 255));
        // 0x55 enters SawTrailer1; 0x22 fills byte 256 (0x55) then overflows on 0x22 -> resets.
        stream.extend_from_slice(&[0x55, 0x22]);
        let valid = fast_info_frame_with_escapes();
        stream.extend_from_slice(&valid);

        let mut decoded = Vec::new();
        dec.feed_bytes(&stream, |frame| decoded.push(frame));
        assert_eq!(decoded.len(), 1);
    }

    #[test]
    fn inmotion_v1_resyncs_on_unescaped_header_but_ignores_escaped_a5_aa_pair() {
        let valid = fast_info_frame_with_escapes();
        // Unescaped AA AA after a truncated header/body restarts framing and decodes the second frame.
        let mut truncated_then_valid = vec![0xaa, 0xaa, 0x13, 0x01];
        truncated_then_valid.extend_from_slice(&valid);
        let mut dec = InMotionV1FrameDecoder::default();
        let mut decoded = Vec::new();
        dec.feed_bytes(&truncated_then_valid, |frame| decoded.push(frame));
        assert_eq!(decoded.len(), 1);

        // Escaped A5 AA inside a frame body followed by a literal AA must NOT restart framing.
        let mut payload = ArrayVec::new();
        payload
            .try_extend_from_slice(&[0x11, 0xaa, 0xaa, 0x22])
            .expect("payload fits");
        let escaped_frame = InMotionV1Frame {
            can_id: 0x0f,
            payload,
            format: 0,
            command_ordinal: 0,
        }
        .encode_ordinary()
        .expect("encode escaped frame");
        assert!(escaped_frame.windows(3).any(|w| w == [0xa5, 0xaa, 0xa5]));
        let mut dec2 = InMotionV1FrameDecoder::default();
        let mut decoded2 = Vec::new();
        dec2.feed_bytes(&escaped_frame, |frame| decoded2.push(frame));
        assert_eq!(decoded2.len(), 1);
    }
}
