//! Clean-room, read-only `XBOT` / `LebiTEC` Variant 3 scooter telemetry codec (`55 AA`).
//!
//! Wire contract:
//! - Envelope: shared `55 AA L:u8 dst:u8 cmd:u8 reg:u8 payload[L-2] checksum:u16LE`, total `L + 6`
//!   bytes, `complemented_sum16` over `[2 .. L + 4)`.
//! - Dialect semantics: destination `0x20`, read command `0x61`.
//! - Explicit XOR mode: Variant 3 uses byte-wise XOR key `0x34` across the entire wire frame;
//!   [`XbotWireMode`] keeps plaintext vs keyed XOR explicit so this codec NEVER trial-decodes
//!   every `55 AA` stream blindly.
//! - Collision rule: rejects M365 (`cmd = 0x01`), `Ninebot` One (`addr = 0x09, cmd = 0x04`),
//!   and `Begode` (`5A 5A 5A 5A`) frames cleanly.

use cutout_core::{
    BatteryCurrent, BatteryLevel, Capabilities, DeviceEvent, Distance, GattChannel,
    MonotonicTimestamp, SessionOutput, Speed, TelemetryDelta, Temperature, VehicleKind, Voltage,
};

use crate::protocols::{ProtocolEndpointRole, ReadOnlyProtocolCodec, source_verified, wire};
use crate::wire_crc::complemented_sum16;

/// Nordic UART Service UUID used by `XBOT` Variant 3 controllers (one of several documented profiles).
pub const XBOT_SERVICE_CHANNEL: GattChannel = GattChannel::from_bytes([
    0x6e, 0x40, 0x00, 0x01, 0xb5, 0xa3, 0xf3, 0x93, 0xe0, 0xa9, 0xe5, 0x0e, 0x24, 0xdc, 0xca, 0x9e,
]);

/// Nordic UART notify characteristic UUID used by `XBOT` Variant 3 controllers.
pub const XBOT_NOTIFY_CHANNEL: GattChannel = GattChannel::from_bytes([
    0x6e, 0x40, 0x00, 0x03, 0xb5, 0xa3, 0xf3, 0x93, 0xe0, 0xa9, 0xe5, 0x0e, 0x24, 0xdc, 0xca, 0x9e,
]);

/// `XBOT` Variant 3 destination address (`0x20`).
pub const XBOT_VARIANT3_DEST: u8 = 0x20;
/// `XBOT` Variant 3 read command (`0x61`).
pub const XBOT_VARIANT3_READ_CMD: u8 = 0x61;
/// `XBOT` Variant 3 whole-frame XOR key (`0x34`).
pub const XBOT_VARIANT3_XOR_KEY: u8 = 0x34;

const SUBSCRIBE_CHANNELS: &[GattChannel] = &[XBOT_NOTIFY_CHANNEL];
const MAGIC: [u8; 2] = [0x55, 0xaa];
const MAX_LEN_BYTE: usize = 240;
const MAX_BUFFER_LEN: usize = 512;

/// Explicit wire obfuscation mode for `XBOT` frames.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum XbotWireMode {
    /// Cleartext `55 AA` frames (XOR key `0x00`).
    #[default]
    Plaintext,
    /// Whole-frame XOR with an explicitly configured variant key (e.g. `0x34` for Variant 3).
    XorKey(u8),
}

impl XbotWireMode {
    #[must_use]
    const fn key(self) -> u8 {
        match self {
            Self::Plaintext => 0,
            Self::XorKey(k) => k,
        }
    }
}

/// Validated `XBOT` Variant 3 wire frame (in unmasked form).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct XbotFrame {
    /// Destination address byte.
    pub dst: u8,
    /// Command byte (`0x61` for Variant 3 reads/replies).
    pub cmd: u8,
    /// Register index.
    pub reg: u8,
    /// Payload bytes (`len == L - 2`).
    pub payload: Vec<u8>,
}

impl XbotFrame {
    /// Parses one complete unmasked `XBOT` `55 AA` frame verifying `complemented_sum16`.
    #[must_use]
    pub fn decode_unmasked(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < 8 || bytes.get(0..2) != Some(&MAGIC[..]) {
            return None;
        }
        let len_byte = usize::from(*bytes.get(2)?);
        if !(2..=MAX_LEN_BYTE).contains(&len_byte) {
            return None;
        }
        let total_len = len_byte.checked_add(6)?;
        if bytes.len() != total_len {
            return None;
        }
        let crc_offset = total_len.checked_sub(2)?;
        let expected = wire::le_u16(bytes, crc_offset)?;
        if complemented_sum16(bytes.get(2..crc_offset)?) != expected {
            return None;
        }
        Some(Self {
            dst: *bytes.get(3)?,
            cmd: *bytes.get(4)?,
            reg: *bytes.get(5)?,
            payload: bytes.get(6..crc_offset)?.to_vec(),
        })
    }

    /// Encodes an `XBOT` frame onto the wire under the explicit [`XbotWireMode`].
    #[must_use]
    pub fn encode(&self, mode: XbotWireMode) -> Option<Vec<u8>> {
        let len_usize = self.payload.len().checked_add(2)?;
        if len_usize > MAX_LEN_BYTE {
            return None;
        }
        let len_byte = u8::try_from(len_usize).ok()?;
        let mut frame = Vec::with_capacity(len_usize.saturating_add(6));
        frame.extend_from_slice(&MAGIC);
        frame.push(len_byte);
        frame.push(self.dst);
        frame.push(self.cmd);
        frame.push(self.reg);
        frame.extend_from_slice(&self.payload);
        let checksum = complemented_sum16(frame.get(2..)?);
        frame.extend_from_slice(&checksum.to_le_bytes());
        let key = mode.key();
        if key != 0 {
            for b in &mut frame {
                *b ^= key;
            }
        }
        Some(frame)
    }
}

/// Bounded streaming reassembler for `XBOT` Variant 3 frames with explicit [`XbotWireMode`].
#[derive(Clone, Debug, Default)]
pub struct XbotFrameDecoder {
    mode: XbotWireMode,
    buffer: Vec<u8>,
}

impl XbotFrameDecoder {
    /// Creates a decoder configured for an explicit wire mode.
    #[must_use]
    pub const fn new(mode: XbotWireMode) -> Self {
        Self {
            mode,
            buffer: Vec::new(),
        }
    }

    /// Discards buffered partial bytes.
    pub fn reset(&mut self) {
        self.buffer.clear();
    }

    /// Feeds raw notification bytes (applying the configured explicit XOR key) and returns validated frames.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<XbotFrame> {
        if self.buffer.len().saturating_add(bytes.len()) > MAX_BUFFER_LEN {
            self.buffer.clear();
        }
        let key = self.mode.key();
        if key == 0 {
            self.buffer.extend_from_slice(bytes);
        } else {
            self.buffer.extend(bytes.iter().map(|&b| b ^ key));
        }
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
            if !(2..=MAX_LEN_BYTE).contains(&len_byte) {
                self.buffer.drain(..1);
                continue;
            }
            let total_len = len_byte.saturating_add(6);
            if self.buffer.len() < total_len {
                break;
            }
            if let Some(candidate) = self.buffer.get(..total_len)
                && let Some(frame) = XbotFrame::decode_unmasked(candidate)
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

/// Decoded `XBOT` Variant 3 register response (`dst == 0x20, cmd == 0x61`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum XbotRegisterUpdate {
    /// Speed in `0.1 km/h` (reg `0x04`).
    SpeedDeciKph(i16),
    /// Battery SOC in `%` (reg `0x05`).
    BatteryPercent(u8),
    /// Pack voltage in `0.01 V` (reg `0x06`).
    VoltageCentiV(u16),
    /// Pack current in `0.01 A` (reg `0x07`).
    CurrentCentiA(i16),
    /// Controller temperature in `0.1 °C` (reg `0x08`).
    TempDeciC(i16),
    /// Trip distance in `0.1 km` (reg `0x09`).
    TripHectometres(u16),
    /// Odometer in `0.1 km` (reg `0x0A`, u32 LE).
    OdometerHectometres(u32),
    /// Raw fault bitmask (reg `0x0B`).
    FaultBits(u16),
}

/// Decodes a validated [`XbotFrame`] strictly requiring `dst == 0x20` and `cmd == 0x61`.
#[must_use]
pub fn decode_register(frame: &XbotFrame) -> Option<XbotRegisterUpdate> {
    if frame.dst != XBOT_VARIANT3_DEST || frame.cmd != XBOT_VARIANT3_READ_CMD {
        return None;
    }
    let p = &frame.payload;
    match frame.reg {
        0x04 if p.len() == 2 => Some(XbotRegisterUpdate::SpeedDeciKph(wire::le_i16(p, 0)?)),
        0x05 if p.len() == 2 => {
            let pct = u8::try_from(wire::le_u16(p, 0)?).ok()?;
            (pct <= 100).then_some(XbotRegisterUpdate::BatteryPercent(pct))
        }
        0x06 if p.len() == 2 => Some(XbotRegisterUpdate::VoltageCentiV(wire::le_u16(p, 0)?)),
        0x07 if p.len() == 2 => Some(XbotRegisterUpdate::CurrentCentiA(wire::le_i16(p, 0)?)),
        0x08 if p.len() == 2 => Some(XbotRegisterUpdate::TempDeciC(wire::le_i16(p, 0)?)),
        0x09 if p.len() == 2 => Some(XbotRegisterUpdate::TripHectometres(wire::le_u16(p, 0)?)),
        0x0a if p.len() == 4 => Some(XbotRegisterUpdate::OdometerHectometres(wire::le_u32(p, 0)?)),
        0x0b if p.len() == 2 => Some(XbotRegisterUpdate::FaultBits(wire::le_u16(p, 0)?)),
        _ => None,
    }
}

/// Read-only `XBOT` / `LebiTEC` Variant 3 scooter protocol codec.
#[derive(Clone, Debug, Default)]
pub struct XbotCodec {
    decoder: XbotFrameDecoder,
    last_fault_bits: Option<u16>,
}

impl XbotCodec {
    /// Creates an `XBOT` codec with an explicit wire mode (`Plaintext` or `XorKey(0x34)`).
    #[must_use]
    pub const fn with_mode(mode: XbotWireMode) -> Self {
        Self {
            decoder: XbotFrameDecoder::new(mode),
            last_fault_bits: None,
        }
    }

    /// Returns the most recently observed raw fault bitmask, if any.
    #[must_use]
    pub const fn last_fault_bits(&self) -> Option<u16> {
        self.last_fault_bits
    }
}

impl ReadOnlyProtocolCodec for XbotCodec {
    fn protocol_id(&self) -> &'static str {
        "xbot-v3"
    }

    fn display_name(&self) -> &'static str {
        "XBOT / LebiTEC Variant 3 Scooter"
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
        self.last_fault_bits = None;
    }

    fn ingest_notification(
        &mut self,
        channel: GattChannel,
        _service: Option<GattChannel>,
        bytes: &[u8],
        monotonic_ms: MonotonicTimestamp,
        output: &mut Vec<SessionOutput>,
    ) {
        if channel != XBOT_NOTIFY_CHANNEL {
            return;
        }
        for frame in self.decoder.push(bytes) {
            let Some(update) = decode_register(&frame) else {
                continue;
            };
            let mut delta = TelemetryDelta::empty(monotonic_ms);
            match update {
                XbotRegisterUpdate::SpeedDeciKph(dkph) => {
                    delta.speed = Some(source_verified(Speed::from_deci_kmh(i32::from(dkph))));
                }
                XbotRegisterUpdate::BatteryPercent(pct) => {
                    if let Some(level) = BatteryLevel::try_from_percent(pct) {
                        delta.battery_level_reported = Some(source_verified(level));
                    }
                }
                XbotRegisterUpdate::VoltageCentiV(cv) => {
                    delta.voltage = Some(source_verified(Voltage::from_millivolts(
                        i32::from(cv).saturating_mul(10),
                    )));
                }
                XbotRegisterUpdate::CurrentCentiA(ca) => {
                    let ma = i32::from(ca).saturating_mul(10);
                    delta.battery_current = Some(source_verified(if ma >= 0 {
                        BatteryCurrent::current_out(ma.unsigned_abs())
                    } else {
                        BatteryCurrent::current_in(ma.unsigned_abs())
                    }));
                }
                XbotRegisterUpdate::TempDeciC(dc) => {
                    delta.controller_temperature = Some(source_verified(
                        Temperature::from_millicelsius(i32::from(dc).saturating_mul(100)),
                    ));
                }
                XbotRegisterUpdate::TripHectometres(hm) => {
                    delta.trip_distance = Some(source_verified(Distance::from_millimetres(
                        u64::from(hm).saturating_mul(100_000),
                    )));
                }
                XbotRegisterUpdate::OdometerHectometres(hm) => {
                    delta.distance = Some(source_verified(Distance::from_millimetres(
                        u64::from(hm).saturating_mul(100_000),
                    )));
                }
                XbotRegisterUpdate::FaultBits(bits) => {
                    self.last_fault_bits = Some(bits);
                    continue;
                }
            }
            output.push(SessionOutput::Event(DeviceEvent::Telemetry(delta)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::assert_streaming_codec_matrix;

    #[test]
    fn xbot_plaintext_passes_streaming_matrix_and_xor_mode_is_explicit() {
        let valid_plain = XbotFrame {
            dst: XBOT_VARIANT3_DEST,
            cmd: XBOT_VARIANT3_READ_CMD,
            reg: 0x06,
            payload: 4120_u16.to_le_bytes().to_vec(),
        }
        .encode(XbotWireMode::Plaintext)
        .expect("encode plain");
        let mut corrupt = valid_plain.clone();
        if let Some(last) = corrupt.last_mut() {
            *last ^= 0x01;
        }
        let events = assert_streaming_codec_matrix::<XbotCodec>(
            XBOT_NOTIFY_CHANNEL,
            Some(XBOT_SERVICE_CHANNEL),
            &valid_plain,
            &corrupt,
        );
        let Some(DeviceEvent::Telemetry(delta)) = events.first() else {
            panic!("expected voltage delta");
        };
        assert_eq!(delta.voltage.map(|v| v.value.as_millivolts()), Some(41_200));

        // XOR-masked frame (0x34) must NOT decode in Plaintext mode, and MUST decode in XorKey(0x34) mode.
        let xor_frame = XbotFrame {
            dst: XBOT_VARIANT3_DEST,
            cmd: XBOT_VARIANT3_READ_CMD,
            reg: 0x06,
            payload: 4120_u16.to_le_bytes().to_vec(),
        }
        .encode(XbotWireMode::XorKey(XBOT_VARIANT3_XOR_KEY))
        .expect("encode xor");

        let mut plain_codec = XbotCodec::with_mode(XbotWireMode::Plaintext);
        let mut out_plain = Vec::new();
        plain_codec.ingest_notification(
            XBOT_NOTIFY_CHANNEL,
            Some(XBOT_SERVICE_CHANNEL),
            &xor_frame,
            MonotonicTimestamp::new(10),
            &mut out_plain,
        );
        assert_eq!(
            out_plain.len(),
            0,
            "plaintext decoder must not guess or trial-decode XOR frames"
        );

        let mut xor_codec = XbotCodec::with_mode(XbotWireMode::XorKey(XBOT_VARIANT3_XOR_KEY));
        let mut out_xor = Vec::new();
        xor_codec.ingest_notification(
            XBOT_NOTIFY_CHANNEL,
            Some(XBOT_SERVICE_CHANNEL),
            &xor_frame,
            MonotonicTimestamp::new(10),
            &mut out_xor,
        );
        assert_eq!(out_xor.len(), 1);
    }

    #[test]
    fn xbot_rejects_m365_ninebot_one_and_begode_collisions() {
        let m365 = [0x55, 0xaa, 0x03, 0x20, 0x01, 0x10, 0x0e, 0xbd, 0xff];
        let ninebot_one = XbotFrame {
            dst: 0x09,
            cmd: 0x04,
            reg: 0xb0,
            payload: vec![0_u8; 4],
        }
        .encode(XbotWireMode::Plaintext)
        .unwrap();
        let mut begode = [0_u8; 24];
        begode[0] = 0x55;
        begode[1] = 0xaa;
        begode[20..24].copy_from_slice(&[0x5a, 0x5a, 0x5a, 0x5a]);

        let mut codec = XbotCodec::default();
        let mut out = Vec::new();
        for foreign in [&m365[..], &ninebot_one[..], &begode[..]] {
            codec.ingest_notification(
                XBOT_NOTIFY_CHANNEL,
                Some(XBOT_SERVICE_CHANNEL),
                foreign,
                MonotonicTimestamp::new(10),
                &mut out,
            );
        }
        assert_eq!(out.len(), 0);
    }
}
