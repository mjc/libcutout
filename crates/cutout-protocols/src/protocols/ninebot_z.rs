//! Clean-room, read-only `Ninebot` One Z (Z6 / Z8 / Z10) EUC protocol (`5A A5`).
//!
//! Wire contract:
//! - Envelope: `5A A5 L:u8 src:u8 dst:u8 cmd:u8 reg:u8 payload[L] checksum:u16LE`, total `L + 9`.
//! - Integrity: `complemented_sum16` over `[2 .. L + 7)` (**INCLUDES `L`**).
//! - Dual-pack BMS: BMS1 (`0x11`) and BMS2 (`0x12`) emit distinct `BmsPackIndex(0)` / `BmsPackIndex(1)`.
//! - Allocation-free hot path using [`BoundedStreamBuffer`] and inline [`ArrayVec`].

use arrayvec::ArrayVec;
use cutout_core::{
    Angle, BATTERY_CELL_VOLTAGE_VALUES_MAX, BatteryCellVoltages, BatteryCurrent, BatteryInfo,
    BatteryLevel, BatteryPageMetadata, BatteryPagePayload, BatteryReadback, BmsCellIndex,
    BmsObservationIndex, BmsPackIndex, Capabilities, DeviceEvent, Distance, GattChannel,
    MonotonicTimestamp, ProtocolSelector, ReadOnlyResponse, SessionOutput, Speed, TelemetryDelta,
    Temperature, VehicleKind, VerificationStatus, Voltage,
};

use crate::protocols::{
    ProtocolEndpointRole, ReadOnlyProtocolCodec, current_from_positive_charge_ma,
    current_from_positive_discharge_ma, source_verified,
    stream::{BoundedStreamBuffer, FrameScan},
    wire,
};
use crate::wire_crc::complemented_sum16;
use crate::{
    NORDIC_UART_NOTIFY_CHANNEL, NORDIC_UART_SERVICE_CHANNEL, NORDIC_UART_WRITE_CHANNEL,
    NotificationBufferState,
};

/// Nordic UART service UUID used by `Ninebot` One Z wheels.
pub const NINEBOT_Z_SERVICE_CHANNEL: GattChannel = NORDIC_UART_SERVICE_CHANNEL;
/// Nordic UART notify characteristic UUID used by `Ninebot` One Z wheels.
pub const NINEBOT_Z_NOTIFY_CHANNEL: GattChannel = NORDIC_UART_NOTIFY_CHANNEL;
/// Nordic UART write characteristic UUID used by `Ninebot` One Z wheels.
pub const NINEBOT_Z_WRITE_CHANNEL: GattChannel = NORDIC_UART_WRITE_CHANNEL;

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

/// Validated `5A A5` `Ninebot` One Z wire frame (checksum INCLUDES `L`) stored inline.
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
    /// Payload bytes (`len == L`) stored inline.
    pub payload: ArrayVec<u8, MAX_PAYLOAD_LEN>,
}

impl NinebotZFrame {
    /// Parses one complete `5A A5` One Z frame, verifying `complemented_sum16` over `[2..L+7)`.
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
        if complemented_sum16(bytes.get(2..checksum_offset)?)
            != wire::le_u16(bytes, checksum_offset)?
        {
            return None;
        }
        let mut payload = ArrayVec::new();
        payload
            .try_extend_from_slice(bytes.get(7..checksum_offset)?)
            .ok()?;
        Some(Self {
            src: *bytes.get(3)?,
            dst: *bytes.get(4)?,
            cmd: *bytes.get(5)?,
            reg: *bytes.get(6)?,
            payload,
        })
    }

    /// Encodes a `Ninebot` One Z frame with checksum including `L`.
    #[must_use]
    pub fn encode(&self) -> Option<Vec<u8>> {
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

/// Allocation-free streaming reassembler for `5A A5` `Ninebot` One Z frames.
#[derive(Clone, Debug, Default)]
pub struct NinebotZFrameDecoder {
    buffer: BoundedStreamBuffer<MAX_BUFFER_LEN>,
}

impl NinebotZFrameDecoder {
    /// Discards buffered partial bytes.
    pub fn reset(&mut self) {
        self.buffer.reset();
    }

    /// Returns whether partial bytes remain buffered.
    #[must_use]
    pub fn buffer_state(&self) -> NotificationBufferState {
        self.buffer.buffer_state()
    }

    /// Feeds raw notification bytes and delivers each validated frame without allocating.
    pub fn feed_bytes(&mut self, bytes: &[u8], on_frame: impl FnMut(NinebotZFrame)) {
        self.buffer.feed_with_magic(
            bytes,
            &MAGIC,
            |buf| {
                let Some(&len_u8) = buf.get(2) else {
                    return FrameScan::NeedMore;
                };
                let payload_len = usize::from(len_u8);
                if payload_len > MAX_PAYLOAD_LEN {
                    return FrameScan::Invalid;
                }
                let total_len = payload_len.saturating_add(9);
                if buf.len() < total_len {
                    return FrameScan::NeedMore;
                }
                match buf.get(..total_len).and_then(NinebotZFrame::decode) {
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

    #[must_use]
    #[allow(
        clippy::cast_possible_truncation,
        reason = "BATTERY_CELL_VOLTAGE_VALUES_MAX is 15, fitting trivially in u16"
    )]
    const fn global_observation_offset(self) -> u16 {
        match self {
            Self::Bms1 => 0,
            Self::Bms2 => BATTERY_CELL_VOLTAGE_VALUES_MAX as u16,
        }
    }
}

/// Decoded `Ninebot` One Z semantic message using typed `cutout_core` domain units.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum NinebotZMessage {
    /// Controller live telemetry (`src == 0x14, cmd == 0x04, reg == 0xB0`).
    Live {
        /// Battery level, if valid.
        battery_level: Option<BatteryLevel>,
        /// Wheel speed.
        speed: Speed,
        /// Pack voltage.
        voltage: Voltage,
        /// Battery current with discharge/regen polarity.
        current: BatteryCurrent,
        /// Controller temperature.
        temperature: Temperature,
        /// Total odometer distance.
        odometer: Distance,
        /// Pitch angle.
        pitch: Angle,
        /// Roll angle.
        roll: Angle,
    },
    /// Dual-pack BMS status (`src == 0x11` or `0x12`, `reg == 0x30`).
    BmsStatus {
        /// Logical pack identifier (BMS1 or BMS2).
        pack: NinebotZBmsPack,
        /// Pack voltage.
        voltage: Voltage,
        /// Pack current with charge/discharge polarity.
        current: BatteryCurrent,
        /// Pack state of charge.
        soc: Option<BatteryLevel>,
        /// Pack temperature.
        temperature: Temperature,
    },
    /// Dual-pack BMS cell voltages (`src == 0x11` or `0x12`, `reg == 0x40`, up to 15S inline).
    BmsCells {
        /// Logical pack identifier (BMS1 or BMS2).
        pack: NinebotZBmsPack,
        /// Inline cell voltages.
        cells: BatteryCellVoltages,
    },
}

/// Decodes a validated [`NinebotZFrame`] into a typed [`NinebotZMessage`].
#[must_use]
pub fn decode_message(frame: &NinebotZFrame) -> Option<NinebotZMessage> {
    if frame.cmd != 0x04 {
        return None;
    }
    let p = frame.payload.as_slice();
    match frame.src {
        ADDR_CONTROLLER if frame.reg == 0xb0 && p.len() >= 32 => Some(NinebotZMessage::Live {
            battery_level: u8::try_from(wire::le_u16(p, 10)?)
                .ok()
                .and_then(BatteryLevel::try_from_percent),
            speed: Speed::from_milli_kmh(i32::from(wire::le_i16(p, 12)?).saturating_mul(10)),
            odometer: Distance::from_millimetres(
                u64::from(wire::le_u32(p, 16)?).saturating_mul(1_000),
            ),
            temperature: Temperature::from_millicelsius(
                i32::from(wire::le_i16(p, 22)?).saturating_mul(100),
            ),
            voltage: Voltage::from_millivolts(i32::from(wire::le_u16(p, 24)?).saturating_mul(10)),
            current: current_from_positive_discharge_ma(
                i32::from(wire::le_i16(p, 26)?).saturating_mul(10),
            ),
            pitch: Angle::from_millidegrees(i32::from(wire::le_i16(p, 28)?).saturating_mul(10)),
            roll: Angle::from_millidegrees(i32::from(wire::le_i16(p, 30)?).saturating_mul(10)),
        }),
        ADDR_BMS1 | ADDR_BMS2 => {
            let pack = if frame.src == ADDR_BMS1 {
                NinebotZBmsPack::Bms1
            } else {
                NinebotZBmsPack::Bms2
            };
            match frame.reg {
                0x30 if p.len() >= 12 => {
                    let soc = u8::try_from(wire::le_u16(p, 4)?)
                        .ok()
                        .and_then(BatteryLevel::try_from_percent);
                    let current = current_from_positive_charge_ma(
                        i32::from(wire::le_i16(p, 6)?).saturating_mul(10),
                    );
                    let voltage =
                        Voltage::from_millivolts(i32::from(wire::le_u16(p, 8)?).saturating_mul(10));
                    let t1_c = i32::from(*p.get(10)?) - 20;
                    let t2_c = i32::from(*p.get(11)?) - 20;
                    Some(NinebotZMessage::BmsStatus {
                        pack,
                        voltage,
                        current,
                        soc,
                        temperature: Temperature::from_millicelsius(
                            t1_c.max(t2_c).saturating_mul(1_000),
                        ),
                    })
                }
                0x40 if p.len() >= 2 && p.len().is_multiple_of(2) => {
                    let mut raw_mvs: ArrayVec<u16, BATTERY_CELL_VOLTAGE_VALUES_MAX> =
                        ArrayVec::new();
                    for &[lo, hi] in p.as_chunks::<2>().0 {
                        if raw_mvs.try_push(u16::from_le_bytes([lo, hi])).is_err() {
                            break;
                        }
                    }
                    while raw_mvs.last() == Some(&0) {
                        raw_mvs.pop();
                    }
                    if raw_mvs.is_empty() || raw_mvs.contains(&0) {
                        return None;
                    }
                    let mut cells = BatteryCellVoltages::new();
                    for mv in raw_mvs {
                        let _ = cells.try_push(Voltage::from_millivolts(i32::from(mv)));
                    }
                    (!cells.is_empty()).then_some(NinebotZMessage::BmsCells { pack, cells })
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

    fn notification_buffer_state(&self) -> NotificationBufferState {
        self.decoder.buffer_state()
    }

    fn reset(&mut self) {
        self.decoder.reset();
    }

    fn ingest_notification(
        &mut self,
        channel: GattChannel,
        service: Option<GattChannel>,
        bytes: &[u8],
        monotonic_ms: MonotonicTimestamp,
        output: &mut Vec<SessionOutput>,
    ) {
        if channel != NINEBOT_Z_NOTIFY_CHANNEL
            || service.is_some_and(|svc| svc != NINEBOT_Z_SERVICE_CHANNEL)
        {
            return;
        }
        self.decoder.feed_bytes(bytes, |frame| {
            if let Some(message) = decode_message(&frame) {
                emit_ninebot_z_message(message, monotonic_ms, output);
            }
        });
    }
}

fn emit_ninebot_z_message(
    message: NinebotZMessage,
    monotonic_ms: MonotonicTimestamp,
    output: &mut Vec<SessionOutput>,
) {
    match message {
        NinebotZMessage::Live {
            battery_level,
            speed,
            voltage,
            current,
            temperature,
            odometer,
            pitch,
            roll,
        } => {
            let mut delta = TelemetryDelta::empty(monotonic_ms);
            delta.battery_level_reported = battery_level.map(source_verified);
            delta.speed = Some(source_verified(speed));
            delta.voltage = Some(source_verified(voltage));
            delta.battery_current = Some(source_verified(current));
            delta.controller_temperature = Some(source_verified(temperature));
            delta.distance = Some(source_verified(odometer));
            delta.pitch = Some(source_verified(pitch));
            delta.roll = Some(source_verified(roll));
            output.push(SessionOutput::Event(DeviceEvent::Telemetry(delta)));
        }
        NinebotZMessage::BmsStatus {
            pack,
            voltage,
            current,
            soc,
            temperature,
        } => {
            let info = BatteryInfo {
                voltage: Some(source_verified(voltage)),
                current: Some(source_verified(current)),
                level_reported: soc.map(source_verified),
                level_estimated: None,
                temperature: Some(source_verified(temperature)),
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
        NinebotZMessage::BmsCells { pack, cells } => {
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
            let readback =
                BatteryReadback::available(BatteryPagePayload::cell_voltage(meta, info, cells))
                    .with_first_observation_index(BmsObservationIndex::new(
                        pack.global_observation_offset(),
                    ))
                    .with_observation_pack(pack.pack_index(), BmsCellIndex::new(0));
            output.push(SessionOutput::Event(DeviceEvent::ReadOnlyResponse(
                ReadOnlyResponse::Battery(readback),
            )));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::assert_streaming_codec_matrix;

    fn frame_with(src: u8, dst: u8, cmd: u8, reg: u8, bytes: &[u8]) -> Vec<u8> {
        let mut payload = ArrayVec::new();
        payload.try_extend_from_slice(bytes).unwrap();
        NinebotZFrame {
            src,
            dst,
            cmd,
            reg,
            payload,
        }
        .encode()
        .expect("encode")
    }

    fn live_z_frame() -> Vec<u8> {
        let mut payload = [0_u8; 32];
        payload[10..12].copy_from_slice(&91_u16.to_le_bytes());
        payload[12..14].copy_from_slice(&3500_i16.to_le_bytes());
        payload[16..20].copy_from_slice(&123_456_u32.to_le_bytes());
        payload[22..24].copy_from_slice(&370_i16.to_le_bytes());
        payload[24..26].copy_from_slice(&5720_u16.to_le_bytes());
        payload[26..28].copy_from_slice(&1500_i16.to_le_bytes());
        frame_with(ADDR_CONTROLLER, 0x3e, 0x04, 0xb0, &payload)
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
        let payload = [0x10_u8; 4];
        let mut es_frame = vec![0x5a, 0xa5, 0x04, ADDR_CONTROLLER, 0x3e, 0x04, 0xb0];
        es_frame.extend_from_slice(&payload);
        let es_checksum = complemented_sum16(&es_frame[3..]);
        es_frame.extend_from_slice(&es_checksum.to_le_bytes());

        assert_eq!(NinebotZFrame::decode(&es_frame), None);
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
        let f1 = frame_with(ADDR_BMS1, 0x3e, 0x04, 0x40, &cells1);
        let f2 = frame_with(ADDR_BMS2, 0x3e, 0x04, 0x40, &cells2);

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

        let mut host = cutout_core::HostSession::new(crate::protocols::GenericReadOnlySession::<
            NinebotZCodec,
        >::default());
        host.ingest(cutout_core::SessionInput::Notification {
            channel: NINEBOT_Z_NOTIFY_CHANNEL,
            service: Some(NINEBOT_Z_SERVICE_CHANNEL),
            bytes: &f1,
            monotonic_ms: MonotonicTimestamp::new(10),
        });
        host.ingest(cutout_core::SessionInput::Notification {
            channel: NINEBOT_Z_NOTIFY_CHANNEL,
            service: Some(NINEBOT_Z_SERVICE_CHANNEL),
            bytes: &f2,
            monotonic_ms: MonotonicTimestamp::new(20),
        });
        let summary = host.session_state().telemetry().bms.observation_summary();
        assert_eq!(summary.observations.len(), 28);
        assert!(summary.observations.iter().all(|obs| {
            let expected = if obs.pack_index == Some(BmsPackIndex::new(0)) {
                4_050
            } else {
                4_010
            };
            obs.voltage.as_millivolts() == expected
        }));

        // Interior zero cell reading must be rejected rather than shifting later cell indices.
        let mut gapped = Vec::new();
        for mv in [4050_u16, 0_u16, 4010_u16] {
            gapped.extend_from_slice(&mv.to_le_bytes());
        }
        let gapped_frame = frame_with(ADDR_BMS1, 0x3e, 0x04, 0x40, &gapped);
        assert_eq!(
            decode_message(&NinebotZFrame::decode(&gapped_frame).unwrap()),
            None
        );
    }
}
