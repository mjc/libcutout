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

use arrayvec::ArrayVec;
use cutout_core::{
    BatteryCurrent, BatteryLevel, Capabilities, DeviceEvent, Distance, GattChannel,
    MonotonicTimestamp, SessionOutput, Speed, TelemetryDelta, Temperature, VehicleKind, Voltage,
};

use crate::NotificationBufferState;

use crate::gatt::{NORDIC_UART_NOTIFY_CHANNEL, NORDIC_UART_SERVICE_CHANNEL};
use crate::protocols::stream::{BoundedStreamBuffer, FrameScan};
use crate::protocols::{
    ProtocolEndpointRole, ReadOnlyProtocolCodec, current_from_positive_discharge_ma,
    source_verified, wire,
};
use crate::wire_crc::complemented_sum16;

/// Nordic UART Service UUID used by `XBOT` Variant 3 controllers (one of several documented profiles).
pub const XBOT_SERVICE_CHANNEL: GattChannel = NORDIC_UART_SERVICE_CHANNEL;

/// Nordic UART notify characteristic UUID used by `XBOT` Variant 3 controllers.
pub const XBOT_NOTIFY_CHANNEL: GattChannel = NORDIC_UART_NOTIFY_CHANNEL;

/// `XBOT` Variant 3 destination address (`0x20`).
pub const XBOT_VARIANT3_DEST: u8 = 0x20;
/// `XBOT` Variant 3 read command (`0x61`).
pub const XBOT_VARIANT3_READ_CMD: u8 = 0x61;
/// `XBOT` Variant 3 whole-frame XOR key (`0x34`).
pub const XBOT_VARIANT3_XOR_KEY: u8 = 0x34;

/// Maximum payload length in an `XBOT` `55 AA` frame (`L - 2`, where `L <= 240`).
pub const XBOT_MAX_PAYLOAD_LEN: usize = 238;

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

/// Validated `XBOT` Variant 3 wire frame (in unmasked form, stack-allocated payload).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct XbotFrame {
    /// Destination address byte.
    pub dst: u8,
    /// Command byte (`0x61` for Variant 3 reads/replies).
    pub cmd: u8,
    /// Register index.
    pub reg: u8,
    /// Payload bytes (`len == L - 2`).
    pub payload: ArrayVec<u8, XBOT_MAX_PAYLOAD_LEN>,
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
        let mut payload = ArrayVec::new();
        payload
            .try_extend_from_slice(bytes.get(6..crc_offset)?)
            .ok()?;
        Some(Self {
            dst: *bytes.get(3)?,
            cmd: *bytes.get(4)?,
            reg: *bytes.get(5)?,
            payload,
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

/// Zero-allocation streaming reassembler for `XBOT` Variant 3 frames with explicit [`XbotWireMode`].
#[derive(Clone, Debug, Default)]
pub struct XbotFrameDecoder {
    mode: XbotWireMode,
    buffer: BoundedStreamBuffer<MAX_BUFFER_LEN>,
}

impl XbotFrameDecoder {
    /// Creates a decoder configured for an explicit wire mode.
    #[must_use]
    pub const fn new(mode: XbotWireMode) -> Self {
        Self {
            mode,
            buffer: BoundedStreamBuffer::new(),
        }
    }

    /// Discards buffered partial bytes.
    pub fn reset(&mut self) {
        self.buffer.reset();
    }

    /// Returns whether partial notification bytes are currently buffered.
    #[must_use]
    pub fn buffer_state(&self) -> NotificationBufferState {
        self.buffer.buffer_state()
    }

    /// Feeds raw notification bytes (applying the explicit XOR key) and invokes `on_frame` without allocating.
    pub fn feed_bytes(&mut self, bytes: &[u8], mut on_frame: impl FnMut(XbotFrame)) {
        let key = self.mode.key();
        if key == 0 {
            self.feed_unmasked(bytes, &mut on_frame);
            return;
        }
        let mut scratch = [0_u8; 64];
        for chunk in bytes.chunks(scratch.len()) {
            let Some(dst) = scratch.get_mut(..chunk.len()) else {
                break;
            };
            for (slot, &b) in dst.iter_mut().zip(chunk.iter()) {
                *slot = b ^ key;
            }
            self.feed_unmasked(dst, &mut on_frame);
        }
    }

    fn feed_unmasked(&mut self, unmasked: &[u8], on_frame: &mut impl FnMut(XbotFrame)) {
        self.buffer.feed_with_magic(
            unmasked,
            &MAGIC,
            |buf| {
                let Some(&len_raw) = buf.get(2) else {
                    return FrameScan::NeedMore;
                };
                let len_byte = usize::from(len_raw);
                if !(2..=MAX_LEN_BYTE).contains(&len_byte) {
                    return FrameScan::Invalid;
                }
                let total_len = len_byte.saturating_add(6);
                if buf.len() < total_len {
                    return FrameScan::NeedMore;
                }
                let Some(candidate) = buf.get(..total_len) else {
                    return FrameScan::Invalid;
                };
                match XbotFrame::decode_unmasked(candidate) {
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
    pub fn push(&mut self, bytes: &[u8]) -> Vec<XbotFrame> {
        let mut out = Vec::new();
        self.feed_bytes(bytes, |frame| out.push(frame));
        out
    }
}

/// Decoded `XBOT` Variant 3 register response (`dst == 0x20, cmd == 0x61`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum XbotRegisterUpdate {
    /// Vehicle speed (reg `0x04`).
    Speed(Speed),
    /// Battery state of charge (reg `0x05`).
    BatteryLevel(BatteryLevel),
    /// Pack voltage (reg `0x06`).
    Voltage(Voltage),
    /// Pack current (reg `0x07`, positive wire value = discharge).
    Current(BatteryCurrent),
    /// Controller temperature (reg `0x08`).
    Temperature(Temperature),
    /// Trip distance (reg `0x09`).
    TripDistance(Distance),
    /// Total odometer (reg `0x0A`).
    Odometer(Distance),
    /// Raw fault bitmask (reg `0x0B`).
    FaultBits(u16),
}

/// Decodes a validated [`XbotFrame`] strictly requiring `dst == 0x20` and `cmd == 0x61`.
#[must_use]
pub fn decode_register(frame: &XbotFrame) -> Option<XbotRegisterUpdate> {
    if frame.dst != XBOT_VARIANT3_DEST || frame.cmd != XBOT_VARIANT3_READ_CMD {
        return None;
    }
    let p = frame.payload.as_slice();
    match frame.reg {
        0x04 if p.len() == 2 => Some(XbotRegisterUpdate::Speed(Speed::from_deci_kmh(i32::from(
            wire::le_i16(p, 0)?,
        )))),
        0x05 if p.len() == 2 => {
            let pct = u8::try_from(wire::le_u16(p, 0)?).ok()?;
            Some(XbotRegisterUpdate::BatteryLevel(
                BatteryLevel::try_from_percent(pct)?,
            ))
        }
        0x06 if p.len() == 2 => Some(XbotRegisterUpdate::Voltage(Voltage::from_millivolts(
            i32::from(wire::le_u16(p, 0)?).saturating_mul(10),
        ))),
        0x07 if p.len() == 2 => Some(XbotRegisterUpdate::Current(
            current_from_positive_discharge_ma(i32::from(wire::le_i16(p, 0)?).saturating_mul(10)),
        )),
        0x08 if p.len() == 2 => Some(XbotRegisterUpdate::Temperature(
            Temperature::from_millicelsius(i32::from(wire::le_i16(p, 0)?).saturating_mul(100)),
        )),
        0x09 if p.len() == 2 => Some(XbotRegisterUpdate::TripDistance(
            Distance::from_millimetres(u64::from(wire::le_u16(p, 0)?).saturating_mul(100_000)),
        )),
        0x0a if p.len() == 4 => Some(XbotRegisterUpdate::Odometer(Distance::from_millimetres(
            u64::from(wire::le_u32(p, 0)?).saturating_mul(100_000),
        ))),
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
        if channel != XBOT_NOTIFY_CHANNEL || service.is_some_and(|svc| svc != XBOT_SERVICE_CHANNEL)
        {
            return;
        }
        let last_fault_bits = &mut self.last_fault_bits;
        self.decoder.feed_bytes(bytes, |frame| {
            let Some(update) = decode_register(&frame) else {
                return;
            };
            let mut delta = TelemetryDelta::empty(monotonic_ms);
            match update {
                XbotRegisterUpdate::Speed(speed) => {
                    delta.speed = Some(source_verified(speed));
                }
                XbotRegisterUpdate::BatteryLevel(level) => {
                    delta.battery_level_reported = Some(source_verified(level));
                }
                XbotRegisterUpdate::Voltage(voltage) => {
                    delta.voltage = Some(source_verified(voltage));
                }
                XbotRegisterUpdate::Current(current) => {
                    delta.battery_current = Some(source_verified(current));
                }
                XbotRegisterUpdate::Temperature(temp) => {
                    delta.controller_temperature = Some(source_verified(temp));
                }
                XbotRegisterUpdate::TripDistance(trip) => {
                    delta.trip_distance = Some(source_verified(trip));
                }
                XbotRegisterUpdate::Odometer(odo) => {
                    delta.distance = Some(source_verified(odo));
                }
                XbotRegisterUpdate::FaultBits(bits) => {
                    *last_fault_bits = Some(bits);
                    return;
                }
            }
            output.push(SessionOutput::Event(DeviceEvent::Telemetry(delta)));
        });
    }
}

/// Catalog codec wrapper defaulting [`XbotCodec`] to Variant 3 whole-frame XOR (`0x34`).
#[derive(Clone, Debug)]
pub struct XbotVariant3Codec(XbotCodec);

impl Default for XbotVariant3Codec {
    fn default() -> Self {
        Self(XbotCodec::with_mode(XbotWireMode::XorKey(
            XBOT_VARIANT3_XOR_KEY,
        )))
    }
}

impl ReadOnlyProtocolCodec for XbotVariant3Codec {
    fn protocol_id(&self) -> &'static str {
        self.0.protocol_id()
    }

    fn display_name(&self) -> &'static str {
        self.0.display_name()
    }

    fn endpoint_role(&self) -> ProtocolEndpointRole {
        self.0.endpoint_role()
    }

    fn inherent_vehicle_kind(&self) -> Option<VehicleKind> {
        self.0.inherent_vehicle_kind()
    }

    fn capabilities(&self) -> Capabilities {
        self.0.capabilities()
    }

    fn subscribe_channels(&self) -> &'static [GattChannel] {
        self.0.subscribe_channels()
    }

    fn reset(&mut self) {
        self.0.reset();
    }

    fn notification_buffer_state(&self) -> NotificationBufferState {
        self.0.notification_buffer_state()
    }

    fn ingest_notification(
        &mut self,
        channel: GattChannel,
        service: Option<GattChannel>,
        bytes: &[u8],
        monotonic_ms: MonotonicTimestamp,
        output: &mut Vec<SessionOutput>,
    ) {
        self.0
            .ingest_notification(channel, service, bytes, monotonic_ms, output);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::assert_streaming_codec_matrix;

    fn payload_from(slice: &[u8]) -> ArrayVec<u8, XBOT_MAX_PAYLOAD_LEN> {
        let mut out = ArrayVec::new();
        out.try_extend_from_slice(slice).expect("fits XBOT payload");
        out
    }

    #[test]
    fn xbot_plaintext_passes_streaming_matrix_and_xor_mode_is_explicit() {
        let valid_plain = XbotFrame {
            dst: XBOT_VARIANT3_DEST,
            cmd: XBOT_VARIANT3_READ_CMD,
            reg: 0x06,
            payload: payload_from(&4120_u16.to_le_bytes()),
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
            payload: payload_from(&4120_u16.to_le_bytes()),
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
            payload: payload_from(&[0_u8; 4]),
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
