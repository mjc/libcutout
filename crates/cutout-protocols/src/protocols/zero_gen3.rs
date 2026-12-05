//! Clean-room, read-only `Zero` Motorcycles Gen3 Cypher III native BLE protocol.
//!
//! Wire contract:
//! - Service `FEFB`; characteristic suffix `-0000-1000-8000-008025000000`:
//!   data write `00000001`, notify `00000002`, incoming-credits write `00000003`,
//!   credit notify `00000004`, profile-MTU write `00000009`, notify `0000000A`.
//! - Envelope: `F1 F2 F4 F8 | N:u32LE | type:u16LE | counter:u16LE | payload[4N] | CRC32:u32LE | F8 F4 F2 F1`.
//! - Total length: `20 + 4N`. `CRC32/IEEE` covers `[0 .. 12 + 4N)`.
//! - Explicitly validates the `F8 F4 F2 F1` footer and bounds `N` before multiplication/allocation.
//! - Status body requires `payload.len() >= 70` (`N >= 18` padded to 72 bytes) before slicing model/VIN.
//! - Gen2 Classic SPP stays strictly separate and excluded from native BLE.

use arrayvec::{ArrayString, ArrayVec};
use cutout_core::{
    BatteryCurrent, BatteryLevel, Capabilities, DeviceEvent, Distance, GattChannel,
    MonotonicTimestamp, SessionOutput, Speed, TelemetryDelta, Temperature, VehicleKind, Voltage,
};

use crate::NotificationBufferState;

use crate::gatt::bluetooth_base_uuid;
use crate::protocols::stream::{BoundedStreamBuffer, FrameScan};
use crate::protocols::{
    ProtocolEndpointRole, ReadOnlyProtocolCodec, bounded_array_string,
    current_from_positive_discharge_ma, source_verified, wire,
};
use crate::wire_crc::crc32_ieee;

const fn zero_char_uuid(last_byte: u8) -> GattChannel {
    GattChannel::from_bytes([
        0x00, 0x00, 0x00, last_byte, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0x80, 0x25, 0x00,
        0x00, 0x00,
    ])
}

/// `Zero` Gen3 primary BLE service UUID (`FEFB`).
pub const ZERO_GEN3_SERVICE_CHANNEL: GattChannel = bluetooth_base_uuid(0xfefb);
/// Data write characteristic (`00000001-0000-1000-8000-008025000000`).
pub const ZERO_GEN3_DATA_WRITE_CHANNEL: GattChannel = zero_char_uuid(0x01);
/// Data notify characteristic (`00000002-0000-1000-8000-008025000000`).
pub const ZERO_GEN3_DATA_NOTIFY_CHANNEL: GattChannel = zero_char_uuid(0x02);
/// Incoming-credits write characteristic (`00000003-...`).
pub const ZERO_GEN3_CREDITS_WRITE_CHANNEL: GattChannel = zero_char_uuid(0x03);
/// Outgoing-credits notify characteristic (`00000004-...`).
pub const ZERO_GEN3_CREDITS_NOTIFY_CHANNEL: GattChannel = zero_char_uuid(0x04);
/// Profile-MTU write characteristic (`00000009-...`).
pub const ZERO_GEN3_MTU_WRITE_CHANNEL: GattChannel = zero_char_uuid(0x09);
/// Profile-MTU notify characteristic (`0000000A-...`).
pub const ZERO_GEN3_MTU_NOTIFY_CHANNEL: GattChannel = zero_char_uuid(0x0a);

/// Packet type 3: Bike status / identity body (`payload.len() >= 70`, `N >= 18`).
pub const ZERO_PACKET_STATUS: u16 = 3;
/// Packet type 22: Live riding telemetry.
pub const ZERO_PACKET_LIVE_DATA: u16 = 22;

/// Maximum payload length in a `Zero` Gen3 packet (`4 * 256 = 1024` bytes).
pub const ZERO_GEN3_MAX_PAYLOAD_LEN: usize = 1024;

const SUBSCRIBE_CHANNELS: &[GattChannel] = &[
    ZERO_GEN3_DATA_NOTIFY_CHANNEL,
    ZERO_GEN3_CREDITS_NOTIFY_CHANNEL,
    ZERO_GEN3_MTU_NOTIFY_CHANNEL,
];
const MAGIC_HEADER: [u8; 4] = [0xf1, 0xf2, 0xf4, 0xf8];
const MAGIC_FOOTER: [u8; 4] = [0xf8, 0xf4, 0xf2, 0xf1];
const MAX_WORDS_N: u32 = 256; // 1024-byte max payload, 1044-byte max frame
const MAX_BUFFER_LEN: usize = 2048;

/// Explicit credit-based flow-control state for `Zero` Gen3 BLE transport.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ZeroGen3CreditFlow {
    /// Initial incoming credits granted to the bike (reference default: 20).
    pub incoming_credits: u8,
    /// Outgoing chunk credits currently granted by the bike.
    pub outgoing_credits: u32,
    /// Negotiated profile chunk size in bytes (distinct from ATT MTU).
    pub profile_chunk_size: Option<u16>,
}

impl Default for ZeroGen3CreditFlow {
    fn default() -> Self {
        Self {
            incoming_credits: 20,
            outgoing_credits: 0,
            profile_chunk_size: None,
        }
    }
}

impl ZeroGen3CreditFlow {
    /// Records credits granted by the bike on `00000004`.
    pub fn grant_outgoing(&mut self, credits: u8) {
        self.outgoing_credits = self.outgoing_credits.saturating_add(u32::from(credits));
    }

    /// Consumes one outgoing chunk credit if available.
    pub fn consume_outgoing(&mut self) -> bool {
        if self.outgoing_credits == 0 {
            return false;
        }
        self.outgoing_credits -= 1;
        true
    }
}

/// Validated `Zero` Gen3 BLE packet (footer and `CRC32/IEEE` verified, stack-allocated payload).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ZeroGen3Packet {
    /// Packet type (`LE u16` at offset 8).
    pub packet_type: u16,
    /// Counter field (`LE u16` at offset 10; not assumed monotonic).
    pub counter: u16,
    /// 4-byte-aligned payload (`len == 4 * N`).
    pub payload: ArrayVec<u8, ZERO_GEN3_MAX_PAYLOAD_LEN>,
}

impl ZeroGen3Packet {
    /// Parses one complete `Zero` Gen3 packet, enforcing bounded `N`, mandatory `F8 F4 F2 F1`
    /// footer, and `CRC32/IEEE` over `[0..12+4N)`.
    #[must_use]
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < 20 || bytes.get(0..4) != Some(&MAGIC_HEADER[..]) {
            return None;
        }
        let words_n = wire::le_u32(bytes, 4)?;
        if words_n > MAX_WORDS_N {
            return None;
        }
        let payload_len = usize::try_from(words_n.checked_mul(4)?).ok()?;
        let crc_pos = 12_usize.checked_add(payload_len)?;
        let footer_pos = crc_pos.checked_add(4)?;
        let total_len = footer_pos.checked_add(4)?;
        if bytes.len() != total_len {
            return None;
        }
        if bytes.get(footer_pos..total_len) != Some(&MAGIC_FOOTER[..]) {
            return None;
        }
        let stored_crc = wire::le_u32(bytes, crc_pos)?;
        let computed_crc = crc32_ieee(bytes.get(..crc_pos)?);
        if stored_crc != computed_crc {
            return None;
        }
        let mut payload = ArrayVec::new();
        payload
            .try_extend_from_slice(bytes.get(12..crc_pos)?)
            .ok()?;
        Some(Self {
            packet_type: wire::le_u16(bytes, 8)?,
            counter: wire::le_u16(bytes, 10)?,
            payload,
        })
    }

    /// Encodes a `Zero` Gen3 packet, zero-padding payload to a 4-byte word boundary.
    #[must_use]
    pub fn encode(packet_type: u16, counter: u16, payload: &[u8]) -> Option<Vec<u8>> {
        let padded_len = payload.len().checked_add(3)? & !3;
        let words_n = u32::try_from(padded_len / 4).ok()?;
        if words_n > MAX_WORDS_N {
            return None;
        }
        let mut frame = Vec::with_capacity(padded_len.saturating_add(20));
        frame.extend_from_slice(&MAGIC_HEADER);
        frame.extend_from_slice(&words_n.to_le_bytes());
        frame.extend_from_slice(&packet_type.to_le_bytes());
        frame.extend_from_slice(&counter.to_le_bytes());
        frame.extend_from_slice(payload);
        frame.resize(12_usize.saturating_add(padded_len), 0);
        let crc = crc32_ieee(&frame);
        frame.extend_from_slice(&crc.to_le_bytes());
        frame.extend_from_slice(&MAGIC_FOOTER);
        Some(frame)
    }
}

/// Zero-allocation streaming reassembler for `Zero` Gen3 packets.
#[derive(Clone, Debug, Default)]
pub struct ZeroGen3FrameDecoder {
    buffer: BoundedStreamBuffer<MAX_BUFFER_LEN>,
}

impl ZeroGen3FrameDecoder {
    /// Discards buffered partial bytes.
    pub fn reset(&mut self) {
        self.buffer.reset();
    }

    /// Returns whether partial notification bytes are currently buffered.
    #[must_use]
    pub fn buffer_state(&self) -> NotificationBufferState {
        self.buffer.buffer_state()
    }

    /// Feeds raw notification bytes and invokes `on_packet` for each validated packet without allocating.
    pub fn feed_bytes(&mut self, bytes: &[u8], on_packet: impl FnMut(ZeroGen3Packet)) {
        self.buffer.feed_with_magic(
            bytes,
            &MAGIC_HEADER,
            |buf| {
                let Some(words_n) = wire::le_u32(buf, 4) else {
                    return FrameScan::NeedMore;
                };
                if words_n > MAX_WORDS_N {
                    return FrameScan::Invalid;
                }
                let Ok(payload_len) = usize::try_from(words_n.saturating_mul(4)) else {
                    return FrameScan::Invalid;
                };
                let total_len = 20_usize.saturating_add(payload_len);
                if buf.len() < total_len {
                    return FrameScan::NeedMore;
                }
                let Some(candidate) = buf.get(..total_len) else {
                    return FrameScan::Invalid;
                };
                match ZeroGen3Packet::decode(candidate) {
                    Some(pkt) => FrameScan::Complete {
                        frame: pkt,
                        consumed: total_len,
                    },
                    None => FrameScan::Invalid,
                }
            },
            on_packet,
        );
    }

    /// Feeds raw notification bytes and collects all validated packets.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<ZeroGen3Packet> {
        let mut out = Vec::new();
        self.feed_bytes(bytes, |pkt| out.push(pkt));
        out
    }
}

/// Decoded `Zero` Gen3 semantic message.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ZeroGen3Message {
    /// Status body (`type == 3`, requires full `>= 70`-byte body / `N >= 18`).
    Status {
        /// Battery SOC percentage (`0..=100`%).
        battery_level: Option<BatteryLevel>,
        /// Total odometer distance.
        odometer: Distance,
        /// Trimmed model label from status body.
        model: Option<ArrayString<32>>,
        /// Trimmed VIN string from status body.
        vin: Option<ArrayString<32>>,
    },
    /// Live data packet (`type == 22`).
    LiveData {
        /// Vehicle speed.
        speed: Speed,
        /// Battery SOC percentage (`0..=100`%).
        battery_level: Option<BatteryLevel>,
        /// Pack voltage.
        voltage: Voltage,
        /// Pack current (positive wire value = discharge).
        current: BatteryCurrent,
        /// Motor temperature.
        motor_temperature: Temperature,
        /// Controller temperature.
        controller_temperature: Temperature,
        /// Battery temperature.
        battery_temperature: Temperature,
    },
}

/// Decodes a validated [`ZeroGen3Packet`] strictly enforcing bounds (status requires `>= 70` bytes).
#[must_use]
pub fn decode_message(pkt: &ZeroGen3Packet) -> Option<ZeroGen3Message> {
    let p = pkt.payload.as_slice();
    match pkt.packet_type {
        ZERO_PACKET_STATUS => {
            // Full described status body requires at least 70 bytes (N >= 18 => 72 padded bytes).
            if p.len() < 70 {
                return None;
            }
            let battery_level = BatteryLevel::try_from_percent(*p.first()?);
            let odometer =
                Distance::from_millimetres(u64::from(wire::le_u32(p, 4)?).saturating_mul(1_000));
            let model = wire::ascii_trimmed(p.get(36..52)?).map(bounded_array_string);
            let vin = wire::ascii_trimmed(p.get(52..70)?).map(bounded_array_string);
            Some(ZeroGen3Message::Status {
                battery_level,
                odometer,
                model,
                vin,
            })
        }
        ZERO_PACKET_LIVE_DATA => {
            if p.len() < 16 {
                return None;
            }
            let speed = Speed::from_deci_kmh(i32::from(wire::le_i16(p, 0)?));
            let battery_level = BatteryLevel::try_from_percent(*p.get(2)?);
            let voltage =
                Voltage::from_millivolts(i32::from(wire::le_u16(p, 4)?).saturating_mul(10));
            let current = current_from_positive_discharge_ma(
                i32::from(wire::le_i16(p, 6)?).saturating_mul(100),
            );
            let motor_temperature =
                Temperature::from_millicelsius(i32::from(wire::le_i16(p, 8)?).saturating_mul(100));
            let controller_temperature =
                Temperature::from_millicelsius(i32::from(wire::le_i16(p, 10)?).saturating_mul(100));
            let battery_temperature =
                Temperature::from_millicelsius(i32::from(wire::le_i16(p, 12)?).saturating_mul(100));
            Some(ZeroGen3Message::LiveData {
                speed,
                battery_level,
                voltage,
                current,
                motor_temperature,
                controller_temperature,
                battery_temperature,
            })
        }
        _ => None,
    }
}

/// Read-only `Zero` Motorcycles Gen3 Cypher III BLE codec.
#[derive(Clone, Debug, Default)]
pub struct ZeroGen3Codec {
    decoder: ZeroGen3FrameDecoder,
    credits: ZeroGen3CreditFlow,
    last_model: Option<ArrayString<32>>,
    last_vin: Option<ArrayString<32>>,
}

impl ZeroGen3Codec {
    /// Returns the current transport credit flow-control state.
    #[must_use]
    pub const fn credit_flow(&self) -> &ZeroGen3CreditFlow {
        &self.credits
    }

    /// Returns the most recently decoded model string, if any.
    #[must_use]
    pub fn last_model(&self) -> Option<&str> {
        self.last_model.as_deref()
    }

    /// Returns the most recently decoded VIN string, if any.
    #[must_use]
    pub fn last_vin(&self) -> Option<&str> {
        self.last_vin.as_deref()
    }
}

impl ReadOnlyProtocolCodec for ZeroGen3Codec {
    fn protocol_id(&self) -> &'static str {
        "zero-gen3"
    }

    fn display_name(&self) -> &'static str {
        "Zero Motorcycles Gen3 BLE"
    }

    fn endpoint_role(&self) -> ProtocolEndpointRole {
        ProtocolEndpointRole::WholeVehicle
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

    fn reset(&mut self) {
        self.decoder.reset();
        self.credits = ZeroGen3CreditFlow::default();
        self.last_model = None;
        self.last_vin = None;
    }

    fn notification_buffer_state(&self) -> NotificationBufferState {
        self.decoder.buffer_state()
    }

    fn ingest_notification(
        &mut self,
        channel: GattChannel,
        service: Option<GattChannel>,
        bytes: &[u8],
        monotonic_ms: MonotonicTimestamp,
        output: &mut Vec<SessionOutput>,
    ) {
        if let Some(svc) = service
            && svc != ZERO_GEN3_SERVICE_CHANNEL
        {
            return;
        }
        if channel == ZERO_GEN3_CREDITS_NOTIFY_CHANNEL {
            if let Some(&granted) = bytes.first() {
                self.credits.grant_outgoing(granted);
            }
            return;
        }
        if channel == ZERO_GEN3_MTU_NOTIFY_CHANNEL {
            if let Some(chunk_size) = wire::le_u16(bytes, 0) {
                self.credits.profile_chunk_size = Some(chunk_size);
            }
            return;
        }
        if channel != ZERO_GEN3_DATA_NOTIFY_CHANNEL {
            return;
        }
        let last_model = &mut self.last_model;
        let last_vin = &mut self.last_vin;
        self.decoder.feed_bytes(bytes, |pkt| {
            let Some(message) = decode_message(&pkt) else {
                return;
            };
            let mut delta = TelemetryDelta::empty(monotonic_ms);
            match message {
                ZeroGen3Message::Status {
                    battery_level,
                    odometer,
                    model,
                    vin,
                } => {
                    if let Some(m) = model {
                        *last_model = Some(m);
                    }
                    if let Some(v) = vin {
                        *last_vin = Some(v);
                    }
                    delta.battery_level_reported = battery_level.map(source_verified);
                    delta.distance = Some(source_verified(odometer));
                }
                ZeroGen3Message::LiveData {
                    speed,
                    battery_level,
                    voltage,
                    current,
                    motor_temperature,
                    controller_temperature,
                    battery_temperature,
                } => {
                    delta.speed = Some(source_verified(speed));
                    delta.battery_level_reported = battery_level.map(source_verified);
                    delta.voltage = Some(source_verified(voltage));
                    delta.battery_current = Some(source_verified(current));
                    delta.motor_temperature = Some(source_verified(motor_temperature));
                    delta.controller_temperature = Some(source_verified(controller_temperature));
                    delta.battery_temperature = Some(source_verified(battery_temperature));
                }
            }
            output.push(SessionOutput::Event(DeviceEvent::Telemetry(delta)));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::assert_streaming_codec_matrix;

    #[test]
    fn zero_gen3_live_passes_streaming_matrix_and_enforces_footer_and_n_bounds() {
        let mut payload = vec![0_u8; 16];
        payload[0..2].copy_from_slice(&855_i16.to_le_bytes()); // 85.5 km/h
        payload[2] = 72; // 72% SOC
        payload[4..6].copy_from_slice(&10_640_u16.to_le_bytes()); // 106.40 V
        payload[6..8].copy_from_slice(&450_i16.to_le_bytes()); // 45.0 A
        payload[8..10].copy_from_slice(&520_i16.to_le_bytes()); // 52.0 C motor
        payload[10..12].copy_from_slice(&410_i16.to_le_bytes()); // 41.0 C ctrl
        payload[12..14].copy_from_slice(&310_i16.to_le_bytes()); // 31.0 C batt

        let valid = ZeroGen3Packet::encode(ZERO_PACKET_LIVE_DATA, 0, &payload).expect("encode");
        let mut bad_footer = valid.clone();
        if let Some(last) = bad_footer.last_mut() {
            *last = 0x00;
        }
        assert_eq!(
            ZeroGen3Packet::decode(&bad_footer),
            None,
            "missing/corrupt F8 F4 F2 F1 footer MUST be rejected"
        );

        let events = assert_streaming_codec_matrix::<ZeroGen3Codec>(
            ZERO_GEN3_DATA_NOTIFY_CHANNEL,
            Some(ZERO_GEN3_SERVICE_CHANNEL),
            &valid,
            &bad_footer,
        );
        let Some(DeviceEvent::Telemetry(delta)) = events.first() else {
            panic!("expected live telemetry");
        };
        assert_eq!(
            delta.voltage.map(|v| v.value.as_millivolts()),
            Some(106_400)
        );

        // Overflowing N (0x4000_0001) must fail safely without panic or allocation.
        let mut huge_n = vec![0xf1, 0xf2, 0xf4, 0xf8, 0x01, 0x00, 0x00, 0x40];
        huge_n.extend_from_slice(&[0_u8; 20]);
        assert_eq!(ZeroGen3Packet::decode(&huge_n), None);
    }

    #[test]
    fn zero_gen3_status_requires_70_byte_body_and_tracks_credits() {
        // 68-byte body (N = 17) must be rejected by status decoder (requires >= 70 / N >= 18).
        let short_status = ZeroGen3Packet::encode(ZERO_PACKET_STATUS, 0, &[0_u8; 68]).unwrap();
        let pkt_short = ZeroGen3Packet::decode(&short_status).unwrap();
        assert_eq!(decode_message(&pkt_short), None);

        // 72-byte body (N = 18) with model and VIN decodes cleanly.
        let mut full_body = vec![0_u8; 72];
        full_body[0] = 89;
        full_body[4..8].copy_from_slice(&12_345_000_u32.to_le_bytes());
        full_body[36..41].copy_from_slice(b"SR/F\0");
        full_body[52..69].copy_from_slice(b"538SM2A76PCB00001");
        let full_pkt = ZeroGen3Packet::encode(ZERO_PACKET_STATUS, 0, &full_body).unwrap();

        let mut codec = ZeroGen3Codec::default();
        let mut out = Vec::new();
        codec.ingest_notification(
            ZERO_GEN3_CREDITS_NOTIFY_CHANNEL,
            Some(ZERO_GEN3_SERVICE_CHANNEL),
            &[5],
            MonotonicTimestamp::new(10),
            &mut out,
        );
        codec.ingest_notification(
            ZERO_GEN3_MTU_NOTIFY_CHANNEL,
            Some(ZERO_GEN3_SERVICE_CHANNEL),
            &244_u16.to_le_bytes(),
            MonotonicTimestamp::new(15),
            &mut out,
        );
        codec.ingest_notification(
            ZERO_GEN3_DATA_NOTIFY_CHANNEL,
            Some(ZERO_GEN3_SERVICE_CHANNEL),
            &full_pkt,
            MonotonicTimestamp::new(20),
            &mut out,
        );
        assert_eq!(codec.credit_flow().outgoing_credits, 5);
        assert_eq!(codec.credit_flow().profile_chunk_size, Some(244));
        assert_eq!(codec.last_model(), Some("SR/F"));
        assert_eq!(codec.last_vin(), Some("538SM2A76PCB00001"));
    }
}
