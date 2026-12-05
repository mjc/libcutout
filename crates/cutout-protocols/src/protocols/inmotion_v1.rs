//! Clean-room, read-only `InMotion` V1 legacy EUC protocol (V5, V8, V8F, V10, V10F).
//!
//! Wire contract:
//! - Channel: Notify `0000ffe0-...` / `0000ffe4-...`; Write `0000ffe5-...` / `0000ffe9-...`.
//! - Envelope: unescaped `AA AA`, `0xA5`-escaped body, unescaped `55 55` trailer.
//! - Ordinary 21-byte frame layout: LE u32 CAN-style command ID at offset 2, 8-byte
//!   payload at `6..14`, payload length at 14, `0x05` at 15, format at 16, command
//!   ordinal at 17, additive low-byte checksum (`sum8`) at `len - 3` (offset 18 for
//!   21-byte frames), `55 55` at `len - 2..len`.
//! - Shares zero parser assumptions with `InMotion` V2 (`inmotion_v2.rs`).
//! - Extended-frame writing is intentionally omitted until capture resolves the
//!   checksum-offset discrepancy on extended TX frames.

use cutout_core::{
    BatteryCurrent, Capabilities, DeviceEvent, Distance, GattChannel, MonotonicTimestamp,
    SessionOutput, Speed, TelemetryDelta, Temperature, VehicleKind, Voltage,
};

use crate::protocols::{ProtocolEndpointRole, ReadOnlyProtocolCodec, source_verified, wire};
use crate::wire_crc::sum8;

/// `InMotion` V1 notify service UUID (`FFE0`).
pub const INMOTION_V1_NOTIFY_SERVICE: GattChannel = GattChannel::from_bytes([
    0x00, 0x00, 0xff, 0xe0, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0x80, 0x5f, 0x9b, 0x34, 0xfb,
]);

/// `InMotion` V1 notify characteristic UUID (`FFE4`).
pub const INMOTION_V1_NOTIFY_CHANNEL: GattChannel = GattChannel::from_bytes([
    0x00, 0x00, 0xff, 0xe4, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0x80, 0x5f, 0x9b, 0x34, 0xfb,
]);

/// `InMotion` V1 write service UUID (`FFE5`).
pub const INMOTION_V1_WRITE_SERVICE: GattChannel = GattChannel::from_bytes([
    0x00, 0x00, 0xff, 0xe5, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0x80, 0x5f, 0x9b, 0x34, 0xfb,
]);

/// `InMotion` V1 write characteristic UUID (`FFE9`).
pub const INMOTION_V1_WRITE_CHANNEL: GattChannel = GattChannel::from_bytes([
    0x00, 0x00, 0xff, 0xe9, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0x80, 0x5f, 0x9b, 0x34, 0xfb,
]);

/// CAN-style message ID for `InMotion` V1 fast live telemetry.
pub const CAN_ID_FAST_INFO: u32 = 0x0f55_0113;

/// CAN-style message ID for `InMotion` V1 slow telemetry (odometer / trip).
pub const CAN_ID_SLOW_INFO: u32 = 0x0f55_0114;

const SUBSCRIBE_CHANNELS: &[GattChannel] = &[INMOTION_V1_NOTIFY_CHANNEL];
const SYNC_BYTE: u8 = 0xaa;
const TRAILER_BYTE: u8 = 0x55;
const ESCAPE_BYTE: u8 = 0xa5;
const MIN_BODY_LEN: usize = 17; // 21 total - 2 header - 2 trailer
const MAX_BODY_LEN: usize = 256;

/// Validated, unescaped `InMotion` V1 frame.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InMotionV1Frame {
    /// LE u32 CAN-style command ID from unescaped offset `2..6`.
    pub can_id: u32,
    /// Payload bytes from unescaped offset `6..14` (or extended body before metadata).
    pub payload: Vec<u8>,
    /// Format byte from ordinary offset 16.
    pub format: u8,
    /// Command ordinal from ordinary offset 17.
    pub command_ordinal: u8,
}

impl InMotionV1Frame {
    /// Parses one unescaped body (excluding `AA AA` header and `55 55` trailer)
    /// using strict end-relative `sum8` validation at the final body byte (`len - 3` overall).
    #[must_use]
    pub fn decode_unescaped_body(body: &[u8]) -> Option<Self> {
        if body.len() < MIN_BODY_LEN || body.len() > MAX_BODY_LEN {
            return None;
        }
        let checksum_index = body.len().checked_sub(1)?;
        let expected_sum = *body.get(checksum_index)?;
        let checked_slice = body.get(..checksum_index)?;
        if sum8(checked_slice) != expected_sum {
            return None;
        }
        let can_id = wire::le_u32(body, 0)?;
        // Ordinary 21-byte layout has body length 17:
        // [0..4] can_id, [4..12] payload(8), [12] len, [13] 0x05, [14] format, [15] ordinal, [16] sum8.
        if body.len() == MIN_BODY_LEN {
            if *body.get(13)? != 0x05 {
                return None;
            }
            let payload_len = usize::from(*body.get(12)?);
            if payload_len > 8 {
                return None;
            }
            let payload = body.get(4..4 + payload_len)?.to_vec();
            return Some(Self {
                can_id,
                payload,
                format: *body.get(14)?,
                command_ordinal: *body.get(15)?,
            });
        }
        // Extended RX frame: preserve bytes after CAN ID up to the end-relative checksum.
        let payload = body.get(4..checksum_index)?.to_vec();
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

/// Bounded streaming decoder for `InMotion` V1 frames (`AA AA ... 55 55`, `0xA5` escape).
#[derive(Clone, Debug, Default)]
pub struct InMotionV1FrameDecoder {
    state: V1State,
    pending_escape: bool,
    body: Vec<u8>,
}

impl InMotionV1FrameDecoder {
    /// Resets the streaming state machine and discards buffered partial bytes.
    pub fn reset(&mut self) {
        self.state = V1State::WaitHeader1;
        self.pending_escape = false;
        self.body.clear();
    }

    /// Feeds raw BLE notification bytes and returns all validated frames.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<InMotionV1Frame> {
        let mut out = Vec::new();
        for &raw in bytes {
            self.push_byte(raw, &mut out);
        }
        out
    }

    fn push_byte(&mut self, raw: u8, out: &mut Vec<InMotionV1Frame>) {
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
                    self.body.clear();
                } else {
                    self.state = V1State::WaitHeader1;
                }
            }
            V1State::InBody => {
                if self.pending_escape {
                    self.pending_escape = false;
                    self.push_body_byte(raw);
                    return;
                }
                if raw == ESCAPE_BYTE {
                    self.pending_escape = true;
                } else if raw == TRAILER_BYTE {
                    self.state = V1State::SawTrailer1;
                } else {
                    self.push_body_byte(raw);
                }
            }
            V1State::SawTrailer1 => {
                if raw == TRAILER_BYTE {
                    if let Some(frame) = InMotionV1Frame::decode_unescaped_body(&self.body) {
                        out.push(frame);
                    }
                    self.reset();
                } else if raw == ESCAPE_BYTE {
                    // Single unescaped 0x55 followed by an escape: retain 0x55 and enter escape.
                    self.push_body_byte(TRAILER_BYTE);
                    self.state = V1State::InBody;
                    self.pending_escape = true;
                } else {
                    self.push_body_byte(TRAILER_BYTE);
                    self.push_body_byte(raw);
                    self.state = V1State::InBody;
                }
            }
        }
    }

    fn push_body_byte(&mut self, byte: u8) {
        if self.body.len() >= MAX_BODY_LEN {
            self.reset();
            return;
        }
        self.body.push(byte);
    }
}

/// Decoded `InMotion` V1 telemetry message.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InMotionV1Message {
    /// Fast info (`0x0F550113`): speed, voltage, current, controller temperature.
    FastInfo {
        /// Speed in milli-km/h.
        speed_milli_kph: i32,
        /// Pack voltage in millivolts.
        voltage_mv: i32,
        /// Battery current in milliamps (positive = discharge).
        current_ma: i32,
        /// Controller temperature in millicelsius.
        temperature_mc: i32,
    },
    /// Slow info (`0x0F550114`): odometer and trip distance in metres.
    SlowInfo {
        /// Total odometer in metres.
        odometer_metres: u32,
        /// Trip distance in metres.
        trip_metres: u32,
    },
}

/// Decodes a validated [`InMotionV1Frame`] into a typed [`InMotionV1Message`].
#[must_use]
pub fn decode_message(frame: &InMotionV1Frame) -> Option<InMotionV1Message> {
    let p = &frame.payload;
    match frame.can_id {
        CAN_ID_FAST_INFO => {
            if p.len() < 8 {
                return None;
            }
            let speed_milli_kph = i32::from(wire::le_i16(p, 0)?).saturating_mul(10);
            let voltage_mv = i32::from(wire::le_u16(p, 2)?).saturating_mul(10);
            let current_ma = i32::from(wire::le_i16(p, 4)?).saturating_mul(10);
            let temperature_mc = i32::from(wire::le_i16(p, 6)?).saturating_mul(10);
            Some(InMotionV1Message::FastInfo {
                speed_milli_kph,
                voltage_mv,
                current_ma,
                temperature_mc,
            })
        }
        CAN_ID_SLOW_INFO => {
            if p.len() < 8 {
                return None;
            }
            let odometer_metres = wire::le_u32(p, 0)?;
            let trip_metres = wire::le_u32(p, 4)?;
            Some(InMotionV1Message::SlowInfo {
                odometer_metres,
                trip_metres,
            })
        }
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
        for frame in self.decoder.push(bytes) {
            let Some(message) = decode_message(&frame) else {
                continue;
            };
            let mut delta = TelemetryDelta::empty(monotonic_ms);
            match message {
                InMotionV1Message::FastInfo {
                    speed_milli_kph,
                    voltage_mv,
                    current_ma,
                    temperature_mc,
                } => {
                    delta.speed = Some(source_verified(Speed::from_milli_kmh(speed_milli_kph)));
                    delta.voltage = Some(source_verified(Voltage::from_millivolts(voltage_mv)));
                    delta.battery_current = Some(source_verified(if current_ma >= 0 {
                        BatteryCurrent::current_out(current_ma.unsigned_abs())
                    } else {
                        BatteryCurrent::current_in(current_ma.unsigned_abs())
                    }));
                    delta.controller_temperature = Some(source_verified(
                        Temperature::from_millicelsius(temperature_mc),
                    ));
                }
                InMotionV1Message::SlowInfo {
                    odometer_metres,
                    trip_metres,
                } => {
                    delta.distance = Some(source_verified(Distance::from_millimetres(
                        u64::from(odometer_metres).saturating_mul(1_000),
                    )));
                    delta.trip_distance = Some(source_verified(Distance::from_millimetres(
                        u64::from(trip_metres).saturating_mul(1_000),
                    )));
                }
            }
            output.push(SessionOutput::Event(DeviceEvent::Telemetry(delta)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{assert_streaming_codec_matrix, collect_codec_events};

    fn fast_info_frame_with_escapes() -> Vec<u8> {
        let mut payload = Vec::with_capacity(8);
        // 18.50 km/h (1850 = 0x073A)
        payload.extend_from_slice(&1850_i16.to_le_bytes());
        // 81.06 V (8106 = 0x1FAA -> contains 0xAA, escaped on wire)
        payload.extend_from_slice(&0x1faa_u16.to_le_bytes());
        // 6.77 A (677 = 0x02A5 -> contains 0xA5, escaped on wire)
        payload.extend_from_slice(&0x02a5_i16.to_le_bytes());
        // 34.13 C (3413 = 0x0D55 -> contains 0x55, escaped on wire)
        payload.extend_from_slice(&0x0d55_i16.to_le_bytes());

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
        // Corrupt the sum8 byte right before 55 55.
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
        // Missing 55 55 trailer
        let truncated = &valid[..valid.len() - 2];
        // Oversized body without trailer
        let mut oversized = vec![0xaa, 0xaa];
        oversized.extend(std::iter::repeat_n(0x11, 300));
        oversized.extend_from_slice(&[0x55, 0x55]);
        // InMotion V2 frame (no 55 55 trailer)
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
}
