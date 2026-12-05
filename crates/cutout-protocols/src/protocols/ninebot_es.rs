//! Clean-room, read-only classic `Ninebot` ES / Max G30 plaintext scooter protocol (`5A A5`).
//!
//! Wire contract:
//! - Envelope: `5A A5 L:u8 src:u8 dst:u8 cmd:u8 reg:u8 payload[L] checksum:u16LE`, total `L + 9` bytes.
//! - Integrity (critical distinction from `Ninebot` One Z EUC): `complemented_sum16` starts at
//!   `src` (offset 3) and **EXCLUDES `L`** (`frame[3..L+7]`). `Ninebot` One Z frames include `L`
//!   and are strictly rejected here.
//! - Read-only commands: `0x01` read / `0x04` reply for ESC (`0x20`) and BMS (`0x22`) modules.
//!   Encrypted `NinebotCrypto` and modern `6e400001-...-696e65626f74` sessions stay separate.

use arrayvec::ArrayVec;
use cutout_core::{
    BatteryCurrent, BatteryLevel, Capabilities, DeviceEvent, Distance, GattChannel,
    MonotonicTimestamp, SessionOutput, Speed, TelemetryDelta, Temperature, VehicleKind, Voltage,
};

use crate::NotificationBufferState;

use crate::gatt::{
    NORDIC_UART_NOTIFY_CHANNEL, NORDIC_UART_SERVICE_CHANNEL, NORDIC_UART_WRITE_CHANNEL,
};
use crate::protocols::stream::{BoundedStreamBuffer, FrameScan};
use crate::protocols::{
    ProtocolEndpointRole, ReadOnlyProtocolCodec, current_from_positive_charge_ma, source_verified,
    wire,
};
use crate::wire_crc::complemented_sum16;

/// Nordic UART Service UUID used by classic `Ninebot` ES / G30 scooters.
pub const NINEBOT_ES_SERVICE_CHANNEL: GattChannel = NORDIC_UART_SERVICE_CHANNEL;

/// Nordic UART notify characteristic UUID used by classic `Ninebot` ES / G30 scooters.
pub const NINEBOT_ES_NOTIFY_CHANNEL: GattChannel = NORDIC_UART_NOTIFY_CHANNEL;

/// Nordic UART write characteristic UUID used by classic `Ninebot` ES / G30 scooters.
pub const NINEBOT_ES_WRITE_CHANNEL: GattChannel = NORDIC_UART_WRITE_CHANNEL;

/// ESC module bus address on `Ninebot` ES / Max G30.
pub const ES_ADDR_ESC: u8 = 0x20;
/// Internal BMS module bus address on `Ninebot` ES / Max G30.
pub const ES_ADDR_BMS: u8 = 0x22;

/// Maximum payload length in a classic `Ninebot` ES frame.
pub const NINEBOT_ES_MAX_PAYLOAD_LEN: usize = 240;

const SUBSCRIBE_CHANNELS: &[GattChannel] = &[NINEBOT_ES_NOTIFY_CHANNEL];
const MAGIC: [u8; 2] = [0x5a, 0xa5];
const MAX_BUFFER_LEN: usize = 512;

/// Validated classic `Ninebot` ES `5A A5` frame (checksum EXCLUDES `L`, stack-allocated payload).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NinebotEsFrame {
    /// Source bus address (`0x20` ESC, `0x22` BMS).
    pub src: u8,
    /// Destination bus address.
    pub dst: u8,
    /// Command byte (`0x01` read, `0x04` reply).
    pub cmd: u8,
    /// Register index.
    pub reg: u8,
    /// Payload bytes (`len == L`).
    pub payload: ArrayVec<u8, NINEBOT_ES_MAX_PAYLOAD_LEN>,
}

impl NinebotEsFrame {
    /// Parses one complete `5A A5` classic ES frame, verifying `complemented_sum16(&bytes[3..L+7])`.
    #[must_use]
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < 9 || bytes.get(0..2) != Some(&MAGIC[..]) {
            return None;
        }
        let payload_len = usize::from(*bytes.get(2)?);
        if payload_len > NINEBOT_ES_MAX_PAYLOAD_LEN {
            return None;
        }
        let total_len = payload_len.checked_add(9)?;
        if bytes.len() != total_len {
            return None;
        }
        let crc_offset = total_len.checked_sub(2)?;
        let expected = wire::le_u16(bytes, crc_offset)?;
        // Critical: old Ninebot ES excludes byte 2 (L) and checksums from byte 3 (src) onward.
        let computed = complemented_sum16(bytes.get(3..crc_offset)?);
        if computed != expected {
            return None;
        }
        let mut payload = ArrayVec::new();
        payload
            .try_extend_from_slice(bytes.get(7..crc_offset)?)
            .ok()?;
        Some(Self {
            src: *bytes.get(3)?,
            dst: *bytes.get(4)?,
            cmd: *bytes.get(5)?,
            reg: *bytes.get(6)?,
            payload,
        })
    }

    /// Encodes a classic `Ninebot` ES `5A A5` frame with checksum excluding `L`.
    #[must_use]
    pub fn encode(&self) -> Option<Vec<u8>> {
        if self.payload.len() > NINEBOT_ES_MAX_PAYLOAD_LEN {
            return None;
        }
        let len_byte = u8::try_from(self.payload.len()).ok()?;
        let mut frame = Vec::with_capacity(self.payload.len().saturating_add(9));
        frame.extend_from_slice(&MAGIC);
        frame.push(len_byte);
        frame.push(self.src);
        frame.push(self.dst);
        frame.push(self.cmd);
        frame.push(self.reg);
        frame.extend_from_slice(&self.payload);
        let checksum = complemented_sum16(frame.get(3..)?);
        frame.extend_from_slice(&checksum.to_le_bytes());
        Some(frame)
    }
}

/// Zero-allocation streaming reassembler for classic `Ninebot` ES `5A A5` frames.
#[derive(Clone, Debug, Default)]
pub struct NinebotEsFrameDecoder {
    buffer: BoundedStreamBuffer<MAX_BUFFER_LEN>,
}

impl NinebotEsFrameDecoder {
    /// Discards buffered partial bytes.
    pub fn reset(&mut self) {
        self.buffer.reset();
    }

    /// Returns whether partial notification bytes are currently buffered.
    #[must_use]
    pub fn buffer_state(&self) -> NotificationBufferState {
        self.buffer.buffer_state()
    }

    /// Feeds raw notification bytes and invokes `on_frame` for each validated frame without allocating.
    pub fn feed_bytes(&mut self, bytes: &[u8], on_frame: impl FnMut(NinebotEsFrame)) {
        self.buffer.feed_with_magic(
            bytes,
            &MAGIC,
            |buf| {
                let Some(&len_raw) = buf.get(2) else {
                    return FrameScan::NeedMore;
                };
                let payload_len = usize::from(len_raw);
                if payload_len > NINEBOT_ES_MAX_PAYLOAD_LEN {
                    return FrameScan::Invalid;
                }
                let total_len = payload_len.saturating_add(9);
                if buf.len() < total_len {
                    return FrameScan::NeedMore;
                }
                let Some(candidate) = buf.get(..total_len) else {
                    return FrameScan::Invalid;
                };
                match NinebotEsFrame::decode(candidate) {
                    Some(frame) => FrameScan::Complete {
                        frame,
                        consumed: total_len,
                    },
                    None => FrameScan::Invalid,
                }
            },
            on_frame,
        );
    }

    /// Feeds raw notification bytes and collects all validated frames.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<NinebotEsFrame> {
        let mut out = Vec::new();
        self.feed_bytes(bytes, |frame| out.push(frame));
        out
    }
}

/// Decoded classic `Ninebot` ES / Max G30 message.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NinebotEsMessage {
    /// ESC live telemetry (`src == 0x20, cmd == 0x04, reg == 0xB0`).
    EscLive {
        /// Battery percentage (`0..=100`%).
        battery_level: Option<BatteryLevel>,
        /// Vehicle speed.
        speed: Speed,
        /// Total odometer distance.
        odometer: Distance,
        /// Trip distance.
        trip_distance: Distance,
        /// Controller temperature.
        controller_temperature: Temperature,
    },
    /// BMS status (`src == 0x22, cmd == 0x04, reg == 0x31`).
    BmsStatus {
        /// State of charge (`0..=100`%).
        soc: Option<BatteryLevel>,
        /// Pack current (positive wire value = charging, negative = discharging).
        current: BatteryCurrent,
        /// Pack voltage.
        voltage: Voltage,
        /// Battery temperature.
        battery_temperature: Temperature,
    },
}

/// Decodes a validated [`NinebotEsFrame`] into a typed [`NinebotEsMessage`].
#[must_use]
pub fn decode_message(frame: &NinebotEsFrame) -> Option<NinebotEsMessage> {
    if frame.cmd != 0x04 {
        return None;
    }
    let p = frame.payload.as_slice();
    match (frame.src, frame.reg) {
        (ES_ADDR_ESC, 0xb0) if p.len() >= 26 => {
            let battery_level = u8::try_from(wire::le_u16(p, 10)?)
                .ok()
                .and_then(BatteryLevel::try_from_percent);
            let speed = Speed::from_milli_kmh(i32::from(wire::le_i16(p, 12)?));
            let odometer =
                Distance::from_millimetres(u64::from(wire::le_u32(p, 16)?).saturating_mul(1_000));
            let trip_distance =
                Distance::from_millimetres(u64::from(wire::le_u16(p, 20)?).saturating_mul(10_000));
            let controller_temperature =
                Temperature::from_millicelsius(i32::from(wire::le_i16(p, 24)?).saturating_mul(100));
            Some(NinebotEsMessage::EscLive {
                battery_level,
                speed,
                odometer,
                trip_distance,
                controller_temperature,
            })
        }
        (ES_ADDR_BMS, 0x31) if p.len() >= 10 => {
            let soc = u8::try_from(wire::le_u16(p, 2)?)
                .ok()
                .and_then(BatteryLevel::try_from_percent);
            let current =
                current_from_positive_charge_ma(i32::from(wire::le_i16(p, 4)?).saturating_mul(10));
            let voltage =
                Voltage::from_millivolts(i32::from(wire::le_u16(p, 6)?).saturating_mul(10));
            let t1_c = i32::from(*p.get(8)?) - 20;
            let t2_c = i32::from(*p.get(9)?) - 20;
            let battery_temperature =
                Temperature::from_millicelsius(t1_c.max(t2_c).saturating_mul(1_000));
            Some(NinebotEsMessage::BmsStatus {
                soc,
                current,
                voltage,
                battery_temperature,
            })
        }
        _ => None,
    }
}

/// Read-only classic `Ninebot` ES / Max G30 protocol codec.
#[derive(Clone, Debug, Default)]
pub struct NinebotEsCodec {
    decoder: NinebotEsFrameDecoder,
}

impl ReadOnlyProtocolCodec for NinebotEsCodec {
    fn protocol_id(&self) -> &'static str {
        "ninebot-es"
    }

    fn display_name(&self) -> &'static str {
        "Ninebot ES / Max G30 Classic Scooter"
    }

    fn endpoint_role(&self) -> ProtocolEndpointRole {
        ProtocolEndpointRole::WholeVehicle
    }

    fn inherent_vehicle_kind(&self) -> Option<VehicleKind> {
        Some(VehicleKind::Scooter)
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

    fn notification_buffer_state(&self) -> NotificationBufferState {
        self.decoder.buffer_state()
    }

    fn ingest_notification(
        &mut self,
        channel: GattChannel,
        _service: Option<GattChannel>,
        bytes: &[u8],
        monotonic_ms: MonotonicTimestamp,
        output: &mut Vec<SessionOutput>,
    ) {
        if channel != NINEBOT_ES_NOTIFY_CHANNEL {
            return;
        }
        self.decoder.feed_bytes(bytes, |frame| {
            let Some(message) = decode_message(&frame) else {
                return;
            };
            let mut delta = TelemetryDelta::empty(monotonic_ms);
            match message {
                NinebotEsMessage::EscLive {
                    battery_level,
                    speed,
                    odometer,
                    trip_distance,
                    controller_temperature,
                } => {
                    delta.battery_level_reported = battery_level.map(source_verified);
                    delta.speed = Some(source_verified(speed));
                    delta.distance = Some(source_verified(odometer));
                    delta.trip_distance = Some(source_verified(trip_distance));
                    delta.controller_temperature = Some(source_verified(controller_temperature));
                }
                NinebotEsMessage::BmsStatus {
                    soc,
                    current,
                    voltage,
                    battery_temperature,
                } => {
                    delta.voltage = Some(source_verified(voltage));
                    delta.battery_current = Some(source_verified(current));
                    delta.battery_level_reported = soc.map(source_verified);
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
    use crate::protocols::ninebot_z::NinebotZFrame;
    use crate::test_support::assert_streaming_codec_matrix;

    #[test]
    fn ninebot_es_passes_streaming_matrix() {
        let mut payload = [0_u8; 26];
        payload[10..12].copy_from_slice(&68_u16.to_le_bytes());
        payload[12..14].copy_from_slice(&25_000_i16.to_le_bytes());
        payload[16..20].copy_from_slice(&51_200_u32.to_le_bytes());
        payload[20..22].copy_from_slice(&420_u16.to_le_bytes());
        payload[24..26].copy_from_slice(&330_i16.to_le_bytes());
        let mut arr = ArrayVec::new();
        arr.try_extend_from_slice(&payload)
            .expect("fits ES payload");
        let valid = NinebotEsFrame {
            src: ES_ADDR_ESC,
            dst: 0x3e,
            cmd: 0x04,
            reg: 0xb0,
            payload: arr,
        }
        .encode()
        .expect("encode es");
        let mut corrupt = valid.clone();
        if let Some(last) = corrupt.last_mut() {
            *last ^= 0x01;
        }
        let events = assert_streaming_codec_matrix::<NinebotEsCodec>(
            NINEBOT_ES_NOTIFY_CHANNEL,
            Some(NINEBOT_ES_SERVICE_CHANNEL),
            &valid,
            &corrupt,
        );
        assert_eq!(events.len(), 1);
    }

    #[test]
    fn ninebot_es_rejects_ninebot_one_z_checksum_including_length() {
        let mut z_payload = ArrayVec::new();
        z_payload
            .try_extend_from_slice(&[0x01_u8; 26])
            .expect("fits Z payload");
        let z_frame = NinebotZFrame {
            src: ES_ADDR_ESC,
            dst: 0x3e,
            cmd: 0x04,
            reg: 0xb0,
            payload: z_payload,
        }
        .encode()
        .expect("encode z");

        assert_eq!(
            NinebotEsFrame::decode(&z_frame),
            None,
            "Ninebot One Z checksum (including L) MUST fail Ninebot ES validation"
        );
    }
}
