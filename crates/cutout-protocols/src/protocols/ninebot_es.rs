//! Clean-room, read-only classic `Ninebot` ES / Max G30 plaintext scooter protocol (`5A A5`).
//!
//! Wire contract:
//! - Envelope: `5A A5 L:u8 src:u8 dst:u8 cmd:u8 reg:u8 payload[L] checksum:u16LE`, total `L + 9` bytes.
//! - Integrity (critical distinction from `Ninebot` One Z EUC): `complemented_sum16` starts at
//!   `src` (offset 3) and **EXCLUDES `L`** (`frame[3..L+7]`). `Ninebot` One Z frames include `L`
//!   and are strictly rejected here.
//! - Read-only commands: `0x01` read / `0x04` reply for ESC (`0x20`) and BMS (`0x22`) modules.
//!   Encrypted `NinebotCrypto` and modern `6e400001-...-696e65626f74` sessions stay separate.

use cutout_core::{
    BatteryCurrent, BatteryLevel, Capabilities, DeviceEvent, Distance, GattChannel,
    MonotonicTimestamp, SessionOutput, Speed, TelemetryDelta, Temperature, VehicleKind, Voltage,
};

use crate::protocols::{ProtocolEndpointRole, ReadOnlyProtocolCodec, source_verified, wire};
use crate::wire_crc::complemented_sum16;

/// Nordic UART Service UUID used by classic `Ninebot` ES / G30 scooters.
pub const NINEBOT_ES_SERVICE_CHANNEL: GattChannel = GattChannel::from_bytes([
    0x6e, 0x40, 0x00, 0x01, 0xb5, 0xa3, 0xf3, 0x93, 0xe0, 0xa9, 0xe5, 0x0e, 0x24, 0xdc, 0xca, 0x9e,
]);

/// Nordic UART notify characteristic UUID used by classic `Ninebot` ES / G30 scooters.
pub const NINEBOT_ES_NOTIFY_CHANNEL: GattChannel = GattChannel::from_bytes([
    0x6e, 0x40, 0x00, 0x03, 0xb5, 0xa3, 0xf3, 0x93, 0xe0, 0xa9, 0xe5, 0x0e, 0x24, 0xdc, 0xca, 0x9e,
]);

/// Nordic UART write characteristic UUID used by classic `Ninebot` ES / G30 scooters.
pub const NINEBOT_ES_WRITE_CHANNEL: GattChannel = GattChannel::from_bytes([
    0x6e, 0x40, 0x00, 0x02, 0xb5, 0xa3, 0xf3, 0x93, 0xe0, 0xa9, 0xe5, 0x0e, 0x24, 0xdc, 0xca, 0x9e,
]);

/// ESC module bus address on `Ninebot` ES / Max G30.
pub const ES_ADDR_ESC: u8 = 0x20;
/// Internal BMS module bus address on `Ninebot` ES / Max G30.
pub const ES_ADDR_BMS: u8 = 0x22;

const SUBSCRIBE_CHANNELS: &[GattChannel] = &[NINEBOT_ES_NOTIFY_CHANNEL];
const MAGIC: [u8; 2] = [0x5a, 0xa5];
const MAX_PAYLOAD_LEN: usize = 240;
const MAX_BUFFER_LEN: usize = 512;

/// Validated classic `Ninebot` ES `5A A5` frame (checksum EXCLUDES `L`).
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
    pub payload: Vec<u8>,
}

impl NinebotEsFrame {
    /// Parses one complete `5A A5` classic ES frame, verifying `complemented_sum16(&bytes[3..L+7])`.
    #[must_use]
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < 9 || bytes.get(0..2) != Some(&MAGIC[..]) {
            return None;
        }
        let payload_len = usize::from(*bytes.get(2)?);
        if payload_len > MAX_PAYLOAD_LEN {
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
        Some(Self {
            src: *bytes.get(3)?,
            dst: *bytes.get(4)?,
            cmd: *bytes.get(5)?,
            reg: *bytes.get(6)?,
            payload: bytes.get(7..crc_offset)?.to_vec(),
        })
    }

    /// Encodes a classic `Ninebot` ES `5A A5` frame with checksum excluding `L`.
    #[must_use]
    pub fn encode(&self) -> Option<Vec<u8>> {
        if self.payload.len() > MAX_PAYLOAD_LEN {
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

/// Bounded streaming reassembler for classic `Ninebot` ES `5A A5` frames.
#[derive(Clone, Debug, Default)]
pub struct NinebotEsFrameDecoder {
    buffer: Vec<u8>,
}

impl NinebotEsFrameDecoder {
    /// Discards buffered partial bytes.
    pub fn reset(&mut self) {
        self.buffer.clear();
    }

    /// Feeds raw notification bytes and returns all validated frames.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<NinebotEsFrame> {
        if self.buffer.len().saturating_add(bytes.len()) > MAX_BUFFER_LEN {
            self.buffer.clear();
        }
        self.buffer.extend_from_slice(bytes);
        let mut out = Vec::new();
        loop {
            let Some(start) = self.buffer.windows(2).position(|w| w == MAGIC) else {
                if self.buffer.last() == Some(&MAGIC[0]) {
                    self.buffer.drain(..self.buffer.len().saturating_sub(1));
                } else {
                    self.buffer.clear();
                }
                break;
            };
            if start > 0 {
                self.buffer.drain(..start);
            }
            if self.buffer.len() < 3 {
                break;
            }
            let payload_len = usize::from(self.buffer.get(2).copied().unwrap_or(0));
            if payload_len > MAX_PAYLOAD_LEN {
                self.buffer.drain(..1);
                continue;
            }
            let total_len = payload_len.saturating_add(9);
            if self.buffer.len() < total_len {
                break;
            }
            if let Some(candidate) = self.buffer.get(..total_len)
                && let Some(frame) = NinebotEsFrame::decode(candidate)
            {
                self.buffer.drain(..total_len);
                out.push(frame);
            } else {
                self.buffer.drain(..1);
            }
        }
        out
    }
}

/// Decoded classic `Ninebot` ES / Max G30 message.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum NinebotEsMessage {
    /// ESC live telemetry (`src == 0x20, cmd == 0x04, reg == 0xB0`).
    EscLive {
        /// Battery percentage `0..=100`.
        battery_pct: Option<u8>,
        /// Speed in milli-km/h.
        speed_milli_kph: i32,
        /// Total odometer in metres.
        odometer_metres: u32,
        /// Trip distance in metres.
        trip_metres: u32,
        /// Controller temperature in millicelsius.
        controller_temp_mc: i32,
    },
    /// BMS status (`src == 0x22, cmd == 0x04, reg == 0x31`).
    BmsStatus {
        /// State of charge `0..=100`%.
        soc_pct: Option<u8>,
        /// Pack current in mA (positive = charging, negative = discharging).
        current_ma: i32,
        /// Pack voltage in mV.
        voltage_mv: i32,
        /// Battery temperature in millicelsius.
        battery_temp_mc: i32,
    },
}

/// Decodes a validated [`NinebotEsFrame`] into a typed [`NinebotEsMessage`].
#[must_use]
pub fn decode_message(frame: &NinebotEsFrame) -> Option<NinebotEsMessage> {
    if frame.cmd != 0x04 {
        return None;
    }
    let p = &frame.payload;
    match (frame.src, frame.reg) {
        (ES_ADDR_ESC, 0xb0) if p.len() >= 26 => {
            let battery_pct = u8::try_from(wire::le_u16(p, 10)?)
                .ok()
                .filter(|&v| v <= 100);
            let speed_milli_kph = i32::from(wire::le_i16(p, 12)?);
            let odometer_metres = wire::le_u32(p, 16)?;
            let trip_metres = u32::from(wire::le_u16(p, 20)?).saturating_mul(10);
            let controller_temp_mc = i32::from(wire::le_i16(p, 24)?).saturating_mul(100);
            Some(NinebotEsMessage::EscLive {
                battery_pct,
                speed_milli_kph,
                odometer_metres,
                trip_metres,
                controller_temp_mc,
            })
        }
        (ES_ADDR_BMS, 0x31) if p.len() >= 10 => {
            let soc_pct = u8::try_from(wire::le_u16(p, 2)?).ok().filter(|&v| v <= 100);
            let current_ma = i32::from(wire::le_i16(p, 4)?).saturating_mul(10);
            let voltage_mv = i32::from(wire::le_u16(p, 6)?).saturating_mul(10);
            let t1_c = i32::from(*p.get(8)?) - 20;
            let t2_c = i32::from(*p.get(9)?) - 20;
            Some(NinebotEsMessage::BmsStatus {
                soc_pct,
                current_ma,
                voltage_mv,
                battery_temp_mc: t1_c.max(t2_c).saturating_mul(1_000),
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
        for frame in self.decoder.push(bytes) {
            let Some(message) = decode_message(&frame) else {
                continue;
            };
            let mut delta = TelemetryDelta::empty(monotonic_ms);
            match message {
                NinebotEsMessage::EscLive {
                    battery_pct,
                    speed_milli_kph,
                    odometer_metres,
                    trip_metres,
                    controller_temp_mc,
                } => {
                    if let Some(pct) = battery_pct.and_then(BatteryLevel::try_from_percent) {
                        delta.battery_level_reported = Some(source_verified(pct));
                    }
                    delta.speed = Some(source_verified(Speed::from_milli_kmh(speed_milli_kph)));
                    delta.distance = Some(source_verified(Distance::from_millimetres(
                        u64::from(odometer_metres).saturating_mul(1_000),
                    )));
                    delta.trip_distance = Some(source_verified(Distance::from_millimetres(
                        u64::from(trip_metres).saturating_mul(1_000),
                    )));
                    delta.controller_temperature = Some(source_verified(
                        Temperature::from_millicelsius(controller_temp_mc),
                    ));
                }
                NinebotEsMessage::BmsStatus {
                    soc_pct,
                    current_ma,
                    voltage_mv,
                    battery_temp_mc,
                } => {
                    delta.voltage = Some(source_verified(Voltage::from_millivolts(voltage_mv)));
                    delta.battery_current = Some(source_verified(if current_ma >= 0 {
                        BatteryCurrent::current_in(current_ma.unsigned_abs())
                    } else {
                        BatteryCurrent::current_out(current_ma.unsigned_abs())
                    }));
                    if let Some(pct) = soc_pct.and_then(BatteryLevel::try_from_percent) {
                        delta.battery_level_reported = Some(source_verified(pct));
                    }
                    delta.battery_temperature = Some(source_verified(
                        Temperature::from_millicelsius(battery_temp_mc),
                    ));
                }
            }
            output.push(SessionOutput::Event(DeviceEvent::Telemetry(delta)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocols::ninebot_z::NinebotZFrame;
    use crate::test_support::assert_streaming_codec_matrix;

    #[test]
    fn ninebot_es_passes_streaming_matrix() {
        let mut payload = vec![0_u8; 26];
        payload[10..12].copy_from_slice(&68_u16.to_le_bytes());
        payload[12..14].copy_from_slice(&25_000_i16.to_le_bytes());
        payload[16..20].copy_from_slice(&51_200_u32.to_le_bytes());
        payload[20..22].copy_from_slice(&420_u16.to_le_bytes());
        payload[24..26].copy_from_slice(&330_i16.to_le_bytes());
        let valid = NinebotEsFrame {
            src: ES_ADDR_ESC,
            dst: 0x3e,
            cmd: 0x04,
            reg: 0xb0,
            payload,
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
        let z_frame = NinebotZFrame {
            src: ES_ADDR_ESC,
            dst: 0x3e,
            cmd: 0x04,
            reg: 0xb0,
            payload: vec![0x01_u8; 26],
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
