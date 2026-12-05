//! Clean-room, read-only `Ninebot` One Classic / E+ / P / S2 / A1 EUC protocol (`55 AA`).
//!
//! Wire contract:
//! - Channel: `FFE0`/`FFE1` or Nordic UART variant.
//! - Envelope: `55 AA L:u8 a:u8 b:u8 c:u8 payload[L-2] checksum:u16LE`, total `L + 6` bytes
//!   (`L >= 2`, bounded max length).
//! - Integrity: `complemented_sum16` (`(!sum) & 0xFFFF`, LE) over `[2 .. L + 4)` (includes `L`,
//!   excludes `55 AA` magic and trailing checksum).
//! - Collision rule: shares the outer `55 AA / L + 6` envelope with classic M365 and XBOT
//!   scooters. Semantic decoding requires `Ninebot` One EUC register responses (`0xB0` live
//!   block and EUC addresses) so foreign scooter frames never decode as EUC telemetry.

use cutout_core::{
    Angle, BatteryCurrent, BatteryLevel, Capabilities, DeviceEvent, Distance, GattChannel,
    MonotonicTimestamp, SessionOutput, Speed, TelemetryDelta, Temperature, VehicleKind, Voltage,
};

use crate::protocols::{ProtocolEndpointRole, ReadOnlyProtocolCodec, source_verified, wire};
use crate::wire_crc::complemented_sum16;

/// Shared `FFE0` service UUID used by `Ninebot` One wheels.
pub const NINEBOT_ONE_SERVICE_CHANNEL: GattChannel = GattChannel::from_bytes([
    0x00, 0x00, 0xff, 0xe0, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0x80, 0x5f, 0x9b, 0x34, 0xfb,
]);

/// Shared `FFE1` data characteristic UUID used by `Ninebot` One wheels.
pub const NINEBOT_ONE_DATA_CHANNEL: GattChannel = GattChannel::from_bytes([
    0x00, 0x00, 0xff, 0xe1, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0x80, 0x5f, 0x9b, 0x34, 0xfb,
]);

const SUBSCRIBE_CHANNELS: &[GattChannel] = &[NINEBOT_ONE_DATA_CHANNEL];
const MAGIC: [u8; 2] = [0x55, 0xaa];
const MAX_LENGTH_BYTE: usize = 240;
const MAX_BUFFER_LEN: usize = 512;

/// `Ninebot` One EUC reply direction / command markers.
const EUC_REPLY_ADDR: u8 = 0x09;
const EUC_REPLY_CMD: u8 = 0x04;

/// Validated `55 AA` `Ninebot` One wire frame.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NinebotOneFrame {
    /// Address / routing byte `a`.
    pub addr: u8,
    /// Command byte `b`.
    pub cmd: u8,
    /// Register index `c`.
    pub reg: u8,
    /// Payload bytes (`len == L - 2`).
    pub payload: Vec<u8>,
}

impl NinebotOneFrame {
    /// Parses one complete `55 AA` frame and checks `complemented_sum16` including `L`.
    #[must_use]
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < 8 || bytes.get(0..2) != Some(&MAGIC[..]) {
            return None;
        }
        let len_byte = usize::from(*bytes.get(2)?);
        if !(2..=MAX_LENGTH_BYTE).contains(&len_byte) {
            return None;
        }
        let total_len = len_byte.checked_add(6)?;
        if bytes.len() != total_len {
            return None;
        }
        let checksum_offset = total_len.checked_sub(2)?;
        let expected = wire::le_u16(bytes, checksum_offset)?;
        let computed = complemented_sum16(bytes.get(2..checksum_offset)?);
        if computed != expected {
            return None;
        }
        Some(Self {
            addr: *bytes.get(3)?,
            cmd: *bytes.get(4)?,
            reg: *bytes.get(5)?,
            payload: bytes.get(6..checksum_offset)?.to_vec(),
        })
    }

    /// Encodes a `Ninebot` One frame onto the wire.
    #[must_use]
    pub fn encode(&self) -> Option<Vec<u8>> {
        let len_usize = self.payload.len().checked_add(2)?;
        if len_usize > MAX_LENGTH_BYTE {
            return None;
        }
        let len_byte = u8::try_from(len_usize).ok()?;
        let mut frame = Vec::with_capacity(len_usize.saturating_add(6));
        frame.extend_from_slice(&MAGIC);
        frame.push(len_byte);
        frame.push(self.addr);
        frame.push(self.cmd);
        frame.push(self.reg);
        frame.extend_from_slice(&self.payload);
        let checksum = complemented_sum16(frame.get(2..)?);
        frame.extend_from_slice(&checksum.to_le_bytes());
        Some(frame)
    }
}

/// Bounded streaming reassembler for `55 AA` `Ninebot` One frames.
#[derive(Clone, Debug, Default)]
pub struct NinebotOneFrameDecoder {
    buffer: Vec<u8>,
}

impl NinebotOneFrameDecoder {
    /// Discards any buffered partial bytes.
    pub fn reset(&mut self) {
        self.buffer.clear();
    }

    /// Feeds raw notification bytes and returns all validated frames.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<NinebotOneFrame> {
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
            let len_byte = usize::from(self.buffer.get(2).copied().unwrap_or(0));
            if !(2..=MAX_LENGTH_BYTE).contains(&len_byte) {
                self.buffer.drain(..1);
                continue;
            }
            let total_len = len_byte.saturating_add(6);
            if self.buffer.len() < total_len {
                break;
            }
            if let Some(candidate) = self.buffer.get(..total_len)
                && let Some(frame) = NinebotOneFrame::decode(candidate)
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

/// Decoded `Ninebot` One semantic message.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum NinebotOneMessage {
    /// Live telemetry block (`reg == 0xB0`, 32 bytes).
    Live {
        /// Battery percentage `0..=100`, when in range.
        battery_pct: Option<u8>,
        /// Speed in milli-km/h.
        speed_milli_kph: i32,
        /// Pack voltage in millivolts.
        voltage_mv: i32,
        /// Battery current in milliamps (positive = discharge).
        current_ma: i32,
        /// Controller temperature in millicelsius.
        temperature_mc: i32,
        /// Total mileage in metres.
        odometer_metres: u32,
        /// Pitch angle in millidegrees.
        pitch_mdeg: i32,
        /// Roll angle in millidegrees.
        roll_mdeg: i32,
    },
    /// Serial number register (`reg == 0x10`, 14 ASCII bytes).
    Serial(String),
    /// Firmware revision register (`reg == 0x1A`).
    Firmware(u16),
    /// Additional unverified EUC pages (`0xB3`/`0xB6`/`0xB9`/`0xBC`/`0xBF`) kept as raw evidence.
    RawPage {
        /// Register index.
        reg: u8,
        /// Raw register payload bytes.
        payload: Vec<u8>,
    },
}

/// Decodes a validated [`NinebotOneFrame`] only when it carries `Ninebot` One EUC reply semantics.
#[must_use]
pub fn decode_message(frame: &NinebotOneFrame) -> Option<NinebotOneMessage> {
    // Reject M365 scooter replies (addr 0x23/0x24/0x25) and XBOT (addr 0x20, cmd 0x61).
    if frame.addr != EUC_REPLY_ADDR || frame.cmd != EUC_REPLY_CMD {
        return None;
    }
    let p = &frame.payload;
    match frame.reg {
        0xb0 => {
            if p.len() < 32 {
                return None;
            }
            let battery_raw = wire::le_u16(p, 10)?;
            let battery_pct = u8::try_from(battery_raw).ok().filter(|&v| v <= 100);
            let speed_milli_kph = i32::from(wire::le_i16(p, 12)?).saturating_mul(10);
            let odometer_metres = wire::le_u32(p, 16)?;
            let temperature_mc = i32::from(wire::le_i16(p, 22)?).saturating_mul(100);
            let voltage_mv = i32::from(wire::le_u16(p, 24)?).saturating_mul(10);
            let current_ma = i32::from(wire::le_i16(p, 26)?).saturating_mul(10);
            let pitch_mdeg = i32::from(wire::le_i16(p, 28)?).saturating_mul(10);
            let roll_mdeg = i32::from(wire::le_i16(p, 30)?).saturating_mul(10);
            Some(NinebotOneMessage::Live {
                battery_pct,
                speed_milli_kph,
                voltage_mv,
                current_ma,
                temperature_mc,
                odometer_metres,
                pitch_mdeg,
                roll_mdeg,
            })
        }
        0x10 => {
            if p.len() < 14 {
                return None;
            }
            let serial = wire::ascii_trimmed(p.get(..14)?)?;
            Some(NinebotOneMessage::Serial(serial.to_owned()))
        }
        0x1a => Some(NinebotOneMessage::Firmware(wire::le_u16(p, 0)?)),
        0xb3 | 0xb6 | 0xb9 | 0xbc | 0xbf => Some(NinebotOneMessage::RawPage {
            reg: frame.reg,
            payload: frame.payload.clone(),
        }),
        _ => None,
    }
}

/// Read-only `Ninebot` One protocol codec for [`crate::protocols::GenericReadOnlySession`].
#[derive(Clone, Debug, Default)]
pub struct NinebotOneCodec {
    decoder: NinebotOneFrameDecoder,
    last_serial: Option<String>,
    last_firmware: Option<u16>,
}

impl NinebotOneCodec {
    /// Returns the most recently decoded serial string, if any.
    #[must_use]
    pub fn last_serial(&self) -> Option<&str> {
        self.last_serial.as_deref()
    }

    /// Returns the most recently decoded raw firmware version word, if any.
    #[must_use]
    pub const fn last_firmware(&self) -> Option<u16> {
        self.last_firmware
    }
}

impl ReadOnlyProtocolCodec for NinebotOneCodec {
    fn protocol_id(&self) -> &'static str {
        "ninebot-one"
    }

    fn display_name(&self) -> &'static str {
        "Ninebot One EUC"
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
        self.last_serial = None;
        self.last_firmware = None;
    }

    fn ingest_notification(
        &mut self,
        channel: GattChannel,
        _service: Option<GattChannel>,
        bytes: &[u8],
        monotonic_ms: MonotonicTimestamp,
        output: &mut Vec<SessionOutput>,
    ) {
        if channel != NINEBOT_ONE_DATA_CHANNEL {
            return;
        }
        for frame in self.decoder.push(bytes) {
            let Some(message) = decode_message(&frame) else {
                continue;
            };
            match message {
                NinebotOneMessage::Live {
                    battery_pct,
                    speed_milli_kph,
                    voltage_mv,
                    current_ma,
                    temperature_mc,
                    odometer_metres,
                    pitch_mdeg,
                    roll_mdeg,
                } => {
                    let mut delta = TelemetryDelta::empty(monotonic_ms);
                    if let Some(pct) = battery_pct.and_then(BatteryLevel::try_from_percent) {
                        delta.battery_level_reported = Some(source_verified(pct));
                    }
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
                    delta.distance = Some(source_verified(Distance::from_millimetres(
                        u64::from(odometer_metres).saturating_mul(1_000),
                    )));
                    delta.pitch = Some(source_verified(Angle::from_millidegrees(pitch_mdeg)));
                    delta.roll = Some(source_verified(Angle::from_millidegrees(roll_mdeg)));
                    output.push(SessionOutput::Event(DeviceEvent::Telemetry(delta)));
                }
                NinebotOneMessage::Serial(serial) => {
                    self.last_serial = Some(serial);
                }
                NinebotOneMessage::Firmware(fw) => {
                    self.last_firmware = Some(fw);
                }
                NinebotOneMessage::RawPage { .. } => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::assert_streaming_codec_matrix;

    fn live_b0_frame() -> Vec<u8> {
        let mut payload = vec![0_u8; 32];
        // Battery 78%
        payload[10..12].copy_from_slice(&78_u16.to_le_bytes());
        // Speed 19.20 km/h
        payload[12..14].copy_from_slice(&1920_i16.to_le_bytes());
        // Odometer 45_100 m
        payload[16..20].copy_from_slice(&45_100_u32.to_le_bytes());
        // Temp 31.5 C (315 * 0.1 C)
        payload[22..24].copy_from_slice(&315_i16.to_le_bytes());
        // Voltage 58.60 V
        payload[24..26].copy_from_slice(&5860_u16.to_le_bytes());
        // Current 9.40 A
        payload[26..28].copy_from_slice(&940_i16.to_le_bytes());
        // Pitch -1.20 deg, Roll 0.80 deg
        payload[28..30].copy_from_slice(&(-120_i16).to_le_bytes());
        payload[30..32].copy_from_slice(&80_i16.to_le_bytes());

        NinebotOneFrame {
            addr: EUC_REPLY_ADDR,
            cmd: EUC_REPLY_CMD,
            reg: 0xb0,
            payload,
        }
        .encode()
        .expect("encode live b0")
    }

    #[test]
    fn ninebot_one_live_b0_passes_full_streaming_matrix() {
        let valid = live_b0_frame();
        let mut corrupt = valid.clone();
        if let Some(last) = corrupt.last_mut() {
            *last ^= 0x01;
        }
        let events = assert_streaming_codec_matrix::<NinebotOneCodec>(
            NINEBOT_ONE_DATA_CHANNEL,
            Some(NINEBOT_ONE_SERVICE_CHANNEL),
            &valid,
            &corrupt,
        );
        let Some(DeviceEvent::Telemetry(delta)) = events.first() else {
            panic!("expected telemetry delta");
        };
        assert_eq!(delta.voltage.map(|v| v.value.as_millivolts()), Some(58_600));
        assert_eq!(
            delta.battery_level_reported.map(|b| b.value.as_percent()),
            Some(78)
        );
    }

    #[test]
    fn ninebot_one_rejects_begode_m365_and_xbot_55aa_collisions() {
        let mut begode = [0_u8; 24];
        begode[0] = 0x55;
        begode[1] = 0xaa;
        begode[20..24].copy_from_slice(&[0x5a, 0x5a, 0x5a, 0x5a]);

        // Classic M365 serial read vector (addr 0x20, cmd 0x01, reg 0x10)
        let m365_req = [0x55, 0xaa, 0x03, 0x20, 0x01, 0x10, 0x0e, 0xbd, 0xff];
        // M365 ESC reply (addr 0x23, cmd 0x01, reg 0xb0)
        let m365_reply = NinebotOneFrame {
            addr: 0x23,
            cmd: 0x01,
            reg: 0xb0,
            payload: vec![0_u8; 32],
        }
        .encode()
        .expect("encode m365 reply");
        // XBOT frame (dst 0x20, cmd 0x61)
        let xbot = NinebotOneFrame {
            addr: 0x20,
            cmd: 0x61,
            reg: 0xb0,
            payload: vec![0_u8; 32],
        }
        .encode()
        .expect("encode xbot");

        let mut codec = NinebotOneCodec::default();
        let mut out = Vec::new();
        for foreign in [&begode[..], &m365_req[..], &m365_reply[..], &xbot[..]] {
            codec.ingest_notification(
                NINEBOT_ONE_DATA_CHANNEL,
                Some(NINEBOT_ONE_SERVICE_CHANNEL),
                foreign,
                MonotonicTimestamp::new(10),
                &mut out,
            );
        }
        assert_eq!(
            out.len(),
            0,
            "Begode, M365, and XBOT 55 AA frames must not promote to Ninebot One EUC"
        );
    }
}
