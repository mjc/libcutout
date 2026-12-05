//! Clean-room, read-only `Ninebot` One Z (Z6 / Z8 / Z10) EUC protocol (`5A A5`).
//!
//! Wire contract:
//! - Channel: Nordic UART Service (`6e400001-...`, write `...0002`, notify `...0003`).
//! - Envelope: `5A A5 L:u8 src:u8 dst:u8 cmd:u8 reg:u8 payload[L] checksum:u16LE`,
//!   total `L + 9` bytes (`L <= 240`).
//! - Integrity (critical distinction from Ninebot ES scooter): `complemented_sum16`
//!   covers bytes `[2 .. L + 7)` which **INCLUDES `L`**. Old Ninebot ES scooter `5A A5`
//!   frames exclude `L` and are strictly rejected here.
//! - Dual-pack BMS: BMS1 (`src == 0x11`) and BMS2 (`src == 0x12`) are emitted as
//!   distinct logical packs (`BmsPackIndex::new(0)` vs `BmsPackIndex::new(1)`) and
//!   never merged silently.
//! - `GetKey` (`0x5B`) / gamma XOR handshake remains intentionally gated/unimplemented
//!   pending key-origin review.

use cutout_core::{
    Angle, BatteryCellVoltages, BatteryCurrent, BatteryInfo, BatteryLevel, BatteryPageMetadata,
    BatteryPagePayload, BatteryReadback, BmsCellIndex, BmsObservationIndex, BmsPackIndex,
    Capabilities, DeviceEvent, Distance, GattChannel, MonotonicTimestamp, ProtocolSelector,
    ReadOnlyResponse, SessionOutput, Speed, TelemetryDelta, Temperature, VehicleKind,
    VerificationStatus, Voltage,
};

use crate::protocols::{ProtocolEndpointRole, ReadOnlyProtocolCodec, source_verified, wire};
use crate::wire_crc::complemented_sum16;

/// Nordic UART service UUID used by `Ninebot` One Z wheels.
pub const NINEBOT_Z_SERVICE_CHANNEL: GattChannel = GattChannel::from_bytes([
    0x6e, 0x40, 0x00, 0x01, 0xb5, 0xa3, 0xf3, 0x93, 0xe0, 0xa9, 0xe5, 0x0e, 0x24, 0xdc, 0xca, 0x9e,
]);

/// Nordic UART notify characteristic UUID used by `Ninebot` One Z wheels.
pub const NINEBOT_Z_NOTIFY_CHANNEL: GattChannel = GattChannel::from_bytes([
    0x6e, 0x40, 0x00, 0x03, 0xb5, 0xa3, 0xf3, 0x93, 0xe0, 0xa9, 0xe5, 0x0e, 0x24, 0xdc, 0xca, 0x9e,
]);

/// Nordic UART write characteristic UUID used by `Ninebot` One Z wheels.
pub const NINEBOT_Z_WRITE_CHANNEL: GattChannel = GattChannel::from_bytes([
    0x6e, 0x40, 0x00, 0x02, 0xb5, 0xa3, 0xf3, 0x93, 0xe0, 0xa9, 0xe5, 0x0e, 0x24, 0xdc, 0xca, 0x9e,
]);

/// Source address for the main controller on `Ninebot` One Z.
pub const ADDR_CONTROLLER: u8 = 0x14;
/// Source address for Battery Pack 1 (BMS1).
pub const ADDR_BMS1: u8 = 0x11;
/// Source address for Battery Pack 2 (BMS2).
pub const ADDR_BMS2: u8 = 0x12;

const SUBSCRIBE_CHANNELS: &[GattChannel] = &[NINEBOT_Z_NOTIFY_CHANNEL];
const MAGIC: [u8; 2] = [0x5a, 0xa5];
const MAX_PAYLOAD_LEN: usize = 240;
const MAX_BUFFER_LEN: usize = 512;

/// Validated `5A A5` `Ninebot` One Z wire frame (checksum INCLUDES `L`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NinebotZFrame {
    /// Source bus address (`0x14` controller, `0x11` BMS1, `0x12` BMS2).
    pub src: u8,
    /// Destination bus address.
    pub dst: u8,
    /// Command byte (`0x04` read reply).
    pub cmd: u8,
    /// Register index.
    pub reg: u8,
    /// Payload bytes (`len == L`).
    pub payload: Vec<u8>,
}

impl NinebotZFrame {
    /// Parses one complete `5A A5` One Z frame, requiring `complemented_sum16` over `[2..L+7)`
    /// (including `L`).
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
        let checksum_offset = total_len.checked_sub(2)?;
        let expected = wire::le_u16(bytes, checksum_offset)?;
        // Critical: Ninebot One Z includes the length byte at offset 2 in the checksum.
        let computed = complemented_sum16(bytes.get(2..checksum_offset)?);
        if computed != expected {
            return None;
        }
        Some(Self {
            src: *bytes.get(3)?,
            dst: *bytes.get(4)?,
            cmd: *bytes.get(5)?,
            reg: *bytes.get(6)?,
            payload: bytes.get(7..checksum_offset)?.to_vec(),
        })
    }

    /// Encodes a `Ninebot` One Z frame with checksum including `L`.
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
        let checksum = complemented_sum16(frame.get(2..)?);
        frame.extend_from_slice(&checksum.to_le_bytes());
        Some(frame)
    }
}

/// Bounded streaming reassembler for `5A A5` `Ninebot` One Z frames.
#[derive(Clone, Debug, Default)]
pub struct NinebotZFrameDecoder {
    buffer: Vec<u8>,
}

impl NinebotZFrameDecoder {
    /// Discards any buffered partial bytes.
    pub fn reset(&mut self) {
        self.buffer.clear();
    }

    /// Feeds raw notification bytes and returns all validated frames.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<NinebotZFrame> {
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
                && let Some(frame) = NinebotZFrame::decode(candidate)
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

/// Distinct logical battery pack identity on `Ninebot` One Z (BMS1 vs BMS2).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NinebotZBmsPack {
    /// Pack 1 (`src == 0x11`).
    Bms1,
    /// Pack 2 (`src == 0x12`).
    Bms2,
}

impl NinebotZBmsPack {
    #[must_use]
    const fn pack_index(self) -> BmsPackIndex {
        match self {
            Self::Bms1 => BmsPackIndex::new(0),
            Self::Bms2 => BmsPackIndex::new(1),
        }
    }

    #[must_use]
    const fn selector_base(self) -> u8 {
        match self {
            Self::Bms1 => 1,
            Self::Bms2 => 2,
        }
    }
}

/// Decoded `Ninebot` One Z semantic message.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum NinebotZMessage {
    /// Controller live telemetry (`src == 0x14, cmd == 0x04, reg == 0xB0`).
    Live {
        /// Battery percentage `0..=100`, if valid.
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
    /// Dual-pack BMS status (`src == 0x11` or `0x12`, `reg == 0x30`).
    BmsStatus {
        /// Logical pack identifier (BMS1 or BMS2).
        pack: NinebotZBmsPack,
        /// Pack voltage in millivolts.
        voltage_mv: i32,
        /// Pack current in milliamps (positive = charging, negative = discharging).
        current_ma: i32,
        /// Pack state of charge (`0..=100`%).
        soc_pct: Option<u8>,
        /// Pack temperature in millicelsius.
        temperature_mc: i32,
    },
    /// Dual-pack BMS cell voltages (`src == 0x11` or `0x12`, `reg == 0x40`, up to 14S).
    BmsCells {
        /// Logical pack identifier (BMS1 or BMS2).
        pack: NinebotZBmsPack,
        /// Cell voltages in millivolts.
        cell_millivolts: Vec<u16>,
    },
}

/// Decodes a validated [`NinebotZFrame`] into a typed [`NinebotZMessage`].
#[must_use]
pub fn decode_message(frame: &NinebotZFrame) -> Option<NinebotZMessage> {
    if frame.cmd != 0x04 {
        return None;
    }
    let p = &frame.payload;
    match frame.src {
        ADDR_CONTROLLER if frame.reg == 0xb0 => {
            if p.len() < 32 {
                return None;
            }
            let battery_pct = u8::try_from(wire::le_u16(p, 10)?)
                .ok()
                .filter(|&v| v <= 100);
            let speed_milli_kph = i32::from(wire::le_i16(p, 12)?).saturating_mul(10);
            let odometer_metres = wire::le_u32(p, 16)?;
            let temperature_mc = i32::from(wire::le_i16(p, 22)?).saturating_mul(100);
            let voltage_mv = i32::from(wire::le_u16(p, 24)?).saturating_mul(10);
            let current_ma = i32::from(wire::le_i16(p, 26)?).saturating_mul(10);
            let pitch_mdeg = i32::from(wire::le_i16(p, 28)?).saturating_mul(10);
            let roll_mdeg = i32::from(wire::le_i16(p, 30)?).saturating_mul(10);
            Some(NinebotZMessage::Live {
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
        ADDR_BMS1 | ADDR_BMS2 => {
            let pack = if frame.src == ADDR_BMS1 {
                NinebotZBmsPack::Bms1
            } else {
                NinebotZBmsPack::Bms2
            };
            match frame.reg {
                0x30 => {
                    // Status block: [0..2] status, [2..4] remaining_mah, [4..6] soc %,
                    // [6..8] current (0.01 A, +charge/-discharge), [8..10] voltage (0.01 V),
                    // [10] temp1 (+20 C offset), [11] temp2 (+20 C offset).
                    if p.len() < 12 {
                        return None;
                    }
                    let soc_pct = u8::try_from(wire::le_u16(p, 4)?).ok().filter(|&v| v <= 100);
                    let current_ma = i32::from(wire::le_i16(p, 6)?).saturating_mul(10);
                    let voltage_mv = i32::from(wire::le_u16(p, 8)?).saturating_mul(10);
                    let t1_c = i32::from(*p.get(10)?) - 20;
                    let t2_c = i32::from(*p.get(11)?) - 20;
                    let temperature_mc = t1_c.max(t2_c).saturating_mul(1_000);
                    Some(NinebotZMessage::BmsStatus {
                        pack,
                        voltage_mv,
                        current_ma,
                        soc_pct,
                        temperature_mc,
                    })
                }
                0x40 => {
                    if p.len() < 2 || !p.len().is_multiple_of(2) {
                        return None;
                    }
                    let mut cells = Vec::with_capacity(p.len() / 2);
                    for &[lo, hi] in p.as_chunks::<2>().0 {
                        let mv = u16::from_le_bytes([lo, hi]);
                        if mv > 0 {
                            cells.push(mv);
                        }
                    }
                    (!cells.is_empty()).then_some(NinebotZMessage::BmsCells {
                        pack,
                        cell_millivolts: cells,
                    })
                }
                _ => None,
            }
        }
        _ => None,
    }
}

/// Read-only `Ninebot` One Z protocol codec (pure `5A A5` frame + dual BMS1/BMS2 decoder).
#[derive(Clone, Debug, Default)]
pub struct NinebotZCodec {
    decoder: NinebotZFrameDecoder,
}

impl ReadOnlyProtocolCodec for NinebotZCodec {
    fn protocol_id(&self) -> &'static str {
        "ninebot-z"
    }

    fn display_name(&self) -> &'static str {
        "Ninebot One Z EUC"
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
        if channel != NINEBOT_Z_NOTIFY_CHANNEL {
            return;
        }
        for frame in self.decoder.push(bytes) {
            if let Some(message) = decode_message(&frame) {
                emit_ninebot_z_message(message, monotonic_ms, output);
            }
        }
    }
}

fn emit_ninebot_z_message(
    message: NinebotZMessage,
    monotonic_ms: MonotonicTimestamp,
    output: &mut Vec<SessionOutput>,
) {
    match message {
        NinebotZMessage::Live {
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
            delta.controller_temperature = Some(source_verified(Temperature::from_millicelsius(
                temperature_mc,
            )));
            delta.distance = Some(source_verified(Distance::from_millimetres(
                u64::from(odometer_metres).saturating_mul(1_000),
            )));
            delta.pitch = Some(source_verified(Angle::from_millidegrees(pitch_mdeg)));
            delta.roll = Some(source_verified(Angle::from_millidegrees(roll_mdeg)));
            output.push(SessionOutput::Event(DeviceEvent::Telemetry(delta)));
        }
        NinebotZMessage::BmsStatus {
            pack,
            voltage_mv,
            current_ma,
            soc_pct,
            temperature_mc,
        } => {
            let current = if current_ma >= 0 {
                BatteryCurrent::current_in(current_ma.unsigned_abs())
            } else {
                BatteryCurrent::current_out(current_ma.unsigned_abs())
            };
            let info = BatteryInfo {
                voltage: Some(source_verified(Voltage::from_millivolts(voltage_mv))),
                current: Some(source_verified(current)),
                level_reported: soc_pct
                    .and_then(BatteryLevel::try_from_percent)
                    .map(source_verified),
                level_estimated: None,
                temperature: Some(source_verified(Temperature::from_millicelsius(
                    temperature_mc,
                ))),
                raw_state: None,
            };
            let meta = BatteryPageMetadata::raw(
                ProtocolSelector::new(pack.selector_base()),
                VerificationStatus::SourceVerified,
            );
            let readback = BatteryReadback::available(BatteryPagePayload::raw(meta, info))
                .with_observation_pack(pack.pack_index(), BmsCellIndex::new(0));
            output.push(SessionOutput::Event(DeviceEvent::ReadOnlyResponse(
                ReadOnlyResponse::Battery(readback),
            )));
        }
        NinebotZMessage::BmsCells {
            pack,
            cell_millivolts,
        } => emit_ninebot_z_bms_cells(pack, cell_millivolts, output),
    }
}

fn emit_ninebot_z_bms_cells(
    pack: NinebotZBmsPack,
    cell_millivolts: Vec<u16>,
    output: &mut Vec<SessionOutput>,
) {
    let mut cells = BatteryCellVoltages::new();
    for mv in cell_millivolts {
        if cells
            .try_push(Voltage::from_millivolts(i32::from(mv)))
            .is_err()
        {
            break;
        }
    }
    if cells.is_empty() {
        return;
    }
    let info = BatteryInfo {
        voltage: None,
        current: None,
        level_reported: None,
        level_estimated: None,
        temperature: None,
        raw_state: None,
    };
    let meta = BatteryPageMetadata::cell_voltage(
        ProtocolSelector::new(pack.selector_base().saturating_add(10)),
        VerificationStatus::SourceVerified,
    );
    let readback = BatteryReadback::available(BatteryPagePayload::cell_voltage(meta, info, cells))
        .with_first_observation_index(BmsObservationIndex::new(0))
        .with_observation_pack(pack.pack_index(), BmsCellIndex::new(0));
    output.push(SessionOutput::Event(DeviceEvent::ReadOnlyResponse(
        ReadOnlyResponse::Battery(readback),
    )));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::assert_streaming_codec_matrix;

    fn live_z_frame() -> Vec<u8> {
        let mut payload = vec![0_u8; 32];
        payload[10..12].copy_from_slice(&91_u16.to_le_bytes());
        payload[12..14].copy_from_slice(&3500_i16.to_le_bytes());
        payload[16..20].copy_from_slice(&123_456_u32.to_le_bytes());
        payload[22..24].copy_from_slice(&370_i16.to_le_bytes());
        payload[24..26].copy_from_slice(&5720_u16.to_le_bytes());
        payload[26..28].copy_from_slice(&1500_i16.to_le_bytes());
        NinebotZFrame {
            src: ADDR_CONTROLLER,
            dst: 0x3e,
            cmd: 0x04,
            reg: 0xb0,
            payload,
        }
        .encode()
        .expect("encode live z")
    }

    #[test]
    fn ninebot_z_passes_full_streaming_matrix() {
        let valid = live_z_frame();
        let mut corrupt = valid.clone();
        if let Some(last) = corrupt.last_mut() {
            *last ^= 0x01;
        }
        let events = assert_streaming_codec_matrix::<NinebotZCodec>(
            NINEBOT_Z_NOTIFY_CHANNEL,
            Some(NINEBOT_Z_SERVICE_CHANNEL),
            &valid,
            &corrupt,
        );
        let Some(DeviceEvent::Telemetry(delta)) = events.first() else {
            panic!("expected telemetry delta");
        };
        assert_eq!(delta.voltage.map(|v| v.value.as_millivolts()), Some(57_200));
    }

    #[test]
    fn ninebot_z_rejects_old_ninebot_es_checksum_excluding_length() {
        // Construct a Ninebot ES-style 5A A5 frame whose checksum EXCLUDES the length byte L.
        let payload = vec![0x10_u8; 4];
        let mut es_frame = vec![0x5a, 0xa5, 0x04, ADDR_CONTROLLER, 0x3e, 0x04, 0xb0];
        es_frame.extend_from_slice(&payload);
        // ES excludes index 2 (L), summing only from index 3 (src) onwards.
        let es_checksum = complemented_sum16(&es_frame[3..]);
        es_frame.extend_from_slice(&es_checksum.to_le_bytes());

        assert_eq!(
            NinebotZFrame::decode(&es_frame),
            None,
            "Ninebot ES checksum (excluding L) MUST be rejected by Ninebot One Z"
        );
    }

    #[test]
    fn ninebot_z_keeps_bms1_and_bms2_separate() {
        let mut cells1 = Vec::new();
        for _ in 0..14 {
            cells1.extend_from_slice(&4050_u16.to_le_bytes());
        }
        let mut cells2 = Vec::new();
        for _ in 0..14 {
            cells2.extend_from_slice(&4010_u16.to_le_bytes());
        }
        let f1 = NinebotZFrame {
            src: ADDR_BMS1,
            dst: 0x3e,
            cmd: 0x04,
            reg: 0x40,
            payload: cells1,
        }
        .encode()
        .expect("encode bms1");
        let f2 = NinebotZFrame {
            src: ADDR_BMS2,
            dst: 0x3e,
            cmd: 0x04,
            reg: 0x40,
            payload: cells2,
        }
        .encode()
        .expect("encode bms2");

        let mut codec = NinebotZCodec::default();
        let mut out = Vec::new();
        codec.ingest_notification(
            NINEBOT_Z_NOTIFY_CHANNEL,
            Some(NINEBOT_Z_SERVICE_CHANNEL),
            &f1,
            MonotonicTimestamp::new(10),
            &mut out,
        );
        codec.ingest_notification(
            NINEBOT_Z_NOTIFY_CHANNEL,
            Some(NINEBOT_Z_SERVICE_CHANNEL),
            &f2,
            MonotonicTimestamp::new(20),
            &mut out,
        );
        assert_eq!(out.len(), 2);
        let packs: Vec<Option<BmsPackIndex>> = out
            .iter()
            .map(|item| match item {
                SessionOutput::Event(DeviceEvent::ReadOnlyResponse(ReadOnlyResponse::Battery(
                    rb,
                ))) => rb.observation_pack_index(),
                _ => None,
            })
            .collect();
        assert_eq!(
            packs,
            vec![Some(BmsPackIndex::new(0)), Some(BmsPackIndex::new(1))]
        );
    }
}
