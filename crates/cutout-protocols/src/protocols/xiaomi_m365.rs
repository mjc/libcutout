//! Clean-room, read-only classic Xiaomi M365 plaintext scooter protocol (`55 AA`).
//!
//! Wire contract:
//! - Channel: Nordic UART Service (`6e400001-...`, write `...0002`, notify `...0003`).
//! - Envelope: `55 AA L:u8 addr:u8 cmd:u8 reg:u8 payload[L-2] checksum:u16LE`, total `L + 6`
//!   bytes (`2 <= L <= 240`).
//! - Integrity: `complemented_sum16` (`(!sum) & 0xFFFF`, LE) over `[2 .. L + 4)` (includes `L`).
//!   Golden serial-read vector: `55 AA 03 20 01 10 0E BD FF`.
//! - Module addressing: requests `0x20` (ESC), `0x21` (BLE), `0x22` (BMS); replies `0x23` (ESC),
//!   `0x24` (BLE), `0x25` (BMS). ESC vs BMS readings are kept strictly distinct.
//! - Read-only legacy unencrypted firmware only; MiAuth/security-chip models remain separate.

use arrayvec::{ArrayString, ArrayVec};
use cutout_core::{
    BatteryCellVoltages, BatteryCurrent, BatteryInfo, BatteryLevel, BatteryPageMetadata,
    BatteryPagePayload, BatteryReadback, BmsCellIndex, BmsObservationIndex, BmsPackIndex,
    Capabilities, DeviceEvent, Distance, GattChannel, MonotonicTimestamp, ProtocolSelector,
    ReadOnlyResponse, SessionOutput, Speed, TelemetryDelta, Temperature, VehicleKind,
    VerificationStatus, Voltage,
};

use crate::NotificationBufferState;

use crate::gatt::{
    NORDIC_UART_NOTIFY_CHANNEL, NORDIC_UART_SERVICE_CHANNEL, NORDIC_UART_WRITE_CHANNEL,
};
use crate::protocols::stream::{BoundedStreamBuffer, FrameScan};
use crate::protocols::{
    ProtocolEndpointRole, ReadOnlyProtocolCodec, bounded_array_string,
    current_from_positive_charge_ma, source_verified, wire,
};
use crate::wire_crc::complemented_sum16;

/// Nordic UART Service UUID used by classic Xiaomi M365 scooters.
pub const M365_SERVICE_CHANNEL: GattChannel = NORDIC_UART_SERVICE_CHANNEL;

/// Nordic UART notify characteristic UUID used by classic Xiaomi M365 scooters.
pub const M365_NOTIFY_CHANNEL: GattChannel = NORDIC_UART_NOTIFY_CHANNEL;

/// Nordic UART write characteristic UUID used by classic Xiaomi M365 scooters.
pub const M365_WRITE_CHANNEL: GattChannel = NORDIC_UART_WRITE_CHANNEL;

/// Request target addresses for M365 modules.
pub const M365_REQ_ESC: u8 = 0x20;
/// Request target address for the BLE dashboard module.
pub const M365_REQ_BLE: u8 = 0x21;
/// Request target address for the BMS module.
pub const M365_REQ_BMS: u8 = 0x22;

/// Reply source addresses for M365 modules.
pub const M365_REPLY_ESC: u8 = 0x23;
/// Reply source address for the BLE dashboard module.
pub const M365_REPLY_BLE: u8 = 0x24;
/// Reply source address for the BMS module.
pub const M365_REPLY_BMS: u8 = 0x25;

/// Maximum payload length in an M365 `55 AA` frame (`L - 2`, where `L <= 240`).
pub const M365_MAX_PAYLOAD_LEN: usize = 238;

const SUBSCRIBE_CHANNELS: &[GattChannel] = &[M365_NOTIFY_CHANNEL];
const MAGIC: [u8; 2] = [0x55, 0xaa];
const MAX_LEN_BYTE: usize = 240;
const MAX_BUFFER_LEN: usize = 512;
const MAX_CELLS: usize = 24;

/// Logical M365 source module keeping ESC, BLE, and BMS readings separate.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum M365Module {
    /// Motor controller / ESC (`0x23`).
    Esc,
    /// Dashboard / BLE module (`0x24`).
    Ble,
    /// Battery Management System (`0x25`).
    Bms,
}

impl M365Module {
    #[must_use]
    const fn from_reply_addr(addr: u8) -> Option<Self> {
        match addr {
            M365_REPLY_ESC => Some(Self::Esc),
            M365_REPLY_BLE => Some(Self::Ble),
            M365_REPLY_BMS => Some(Self::Bms),
            _ => None,
        }
    }
}

/// Validated classic Xiaomi M365 `55 AA` wire frame (stack-allocated payload).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct M365Frame {
    /// Module address (`0x20..=0x22` request, `0x23..=0x25` reply).
    pub addr: u8,
    /// Command byte (`0x01` read, `0x03` write).
    pub cmd: u8,
    /// Register index.
    pub reg: u8,
    /// Payload bytes (`len == L - 2`).
    pub payload: ArrayVec<u8, M365_MAX_PAYLOAD_LEN>,
}

impl M365Frame {
    /// Parses one complete `55 AA` M365 frame with `complemented_sum16` over `[2..L+4)`.
    #[must_use]
    pub fn decode(bytes: &[u8]) -> Option<Self> {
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
            addr: *bytes.get(3)?,
            cmd: *bytes.get(4)?,
            reg: *bytes.get(5)?,
            payload,
        })
    }

    /// Encodes a read-only M365 register request frame (`cmd = 0x01`, `payload = [byte_count]`).
    #[must_use]
    pub fn encode_read_request(target_addr: u8, reg: u8, byte_count: u8) -> [u8; 9] {
        let body = [0x03, target_addr, 0x01, reg, byte_count];
        let [crc_lo, crc_hi] = complemented_sum16(&body).to_le_bytes();
        [
            0x55, 0xaa, body[0], body[1], body[2], body[3], body[4], crc_lo, crc_hi,
        ]
    }

    /// Encodes a reply frame (used for tests and fixture generation).
    #[must_use]
    pub fn encode(&self) -> Option<Vec<u8>> {
        let len_usize = self.payload.len().checked_add(2)?;
        if len_usize > MAX_LEN_BYTE {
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

/// Zero-allocation streaming reassembler for classic Xiaomi M365 `55 AA` frames.
#[derive(Clone, Debug, Default)]
pub struct M365FrameDecoder {
    buffer: BoundedStreamBuffer<MAX_BUFFER_LEN>,
}

impl M365FrameDecoder {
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
    pub fn feed_bytes(&mut self, bytes: &[u8], on_frame: impl FnMut(M365Frame)) {
        self.buffer.feed_with_magic(
            bytes,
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
                match M365Frame::decode(candidate) {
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
    pub fn push(&mut self, bytes: &[u8]) -> Vec<M365Frame> {
        let mut out = Vec::new();
        self.feed_bytes(bytes, |frame| out.push(frame));
        out
    }
}

/// Decoded classic Xiaomi M365 semantic message with module provenance preserved.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum M365Message {
    /// Serial number register (`0x10`, 14 ASCII bytes).
    Serial {
        /// Reporting module (ESC or BMS).
        module: M365Module,
        /// Trimmed ASCII serial.
        serial: ArrayString<14>,
    },
    /// Firmware revision register (`0x1A`).
    Firmware {
        /// Reporting module.
        module: M365Module,
        /// Raw version word.
        version_raw: u16,
    },
    /// ESC live telemetry block (`addr = 0x23`, `reg = 0xB0`, >= 26 bytes).
    EscLive {
        /// Battery level (`0..=100`%).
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
    /// BMS live status block (`addr = 0x25`, `reg = 0x31`, >= 10 bytes).
    BmsStatus {
        /// Remaining capacity in mAh.
        remaining_mah: u16,
        /// State of charge (`0..=100`%).
        soc: Option<BatteryLevel>,
        /// Pack current (positive wire value = charging, negative = discharging).
        current: BatteryCurrent,
        /// Pack voltage.
        voltage: Voltage,
        /// Highest battery sensor temperature.
        battery_temperature: Temperature,
    },
    /// BMS cell voltage block (`addr = 0x25`, `reg = 0x40`).
    BmsCells {
        /// Individual cell voltages.
        cells: ArrayVec<Voltage, MAX_CELLS>,
    },
}

/// Decodes a validated [`M365Frame`] keeping ESC (`0x23`) and BMS (`0x25`) strictly separate.
#[must_use]
pub fn decode_message(frame: &M365Frame) -> Option<M365Message> {
    // Reject XBOT (cmd 0x61), Ninebot One (addr 0x09), and outbound requests (0x20..=0x22).
    if frame.cmd != 0x01 {
        return None;
    }
    let module = M365Module::from_reply_addr(frame.addr)?;
    let p = frame.payload.as_slice();
    match (module, frame.reg) {
        (_, 0x10) if p.len() >= 14 => Some(M365Message::Serial {
            module,
            serial: bounded_array_string(wire::ascii_trimmed(p.get(..14)?)?),
        }),
        (_, 0x1a) if p.len() >= 2 => Some(M365Message::Firmware {
            module,
            version_raw: wire::le_u16(p, 0)?,
        }),
        (M365Module::Esc, 0xb0) if p.len() >= 26 => {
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
            Some(M365Message::EscLive {
                battery_level,
                speed,
                odometer,
                trip_distance,
                controller_temperature,
            })
        }
        (M365Module::Bms, 0x31) if p.len() >= 10 => {
            let remaining_mah = wire::le_u16(p, 0)?;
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
            Some(M365Message::BmsStatus {
                remaining_mah,
                soc,
                current,
                voltage,
                battery_temperature,
            })
        }
        (M365Module::Bms, 0x40) if p.len() >= 2 && p.len().is_multiple_of(2) => {
            let mut raw_mvs: ArrayVec<u16, 15> = ArrayVec::new();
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
            let mut cells = ArrayVec::new();
            for mv in raw_mvs {
                let _ = cells.try_push(Voltage::from_millivolts(i32::from(mv)));
            }
            (!cells.is_empty()).then_some(M365Message::BmsCells { cells })
        }
        _ => None,
    }
}

/// Read-only classic Xiaomi M365 scooter protocol codec.
#[derive(Clone, Debug, Default)]
pub struct XiaomiM365Codec {
    decoder: M365FrameDecoder,
    esc_serial: Option<ArrayString<14>>,
    bms_serial: Option<ArrayString<14>>,
}

impl XiaomiM365Codec {
    /// Returns the most recently observed ESC serial string, if any.
    #[must_use]
    pub fn esc_serial(&self) -> Option<&str> {
        self.esc_serial.as_deref()
    }

    /// Returns the most recently observed BMS serial string, if any.
    #[must_use]
    pub fn bms_serial(&self) -> Option<&str> {
        self.bms_serial.as_deref()
    }
}

impl ReadOnlyProtocolCodec for XiaomiM365Codec {
    fn protocol_id(&self) -> &'static str {
        "xiaomi-m365"
    }

    fn display_name(&self) -> &'static str {
        "Xiaomi M365 Classic Scooter"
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
        self.esc_serial = None;
        self.bms_serial = None;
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
        if channel != M365_NOTIFY_CHANNEL {
            return;
        }
        let esc_serial = &mut self.esc_serial;
        let bms_serial = &mut self.bms_serial;
        self.decoder.feed_bytes(bytes, |frame| {
            let Some(message) = decode_message(&frame) else {
                return;
            };
            match message {
                M365Message::Serial { module, serial } => match module {
                    M365Module::Esc => *esc_serial = Some(serial),
                    M365Module::Bms => *bms_serial = Some(serial),
                    M365Module::Ble => {}
                },
                M365Message::Firmware { .. } => {}
                M365Message::EscLive {
                    battery_level,
                    speed,
                    odometer,
                    trip_distance,
                    controller_temperature,
                } => {
                    let mut delta = TelemetryDelta::empty(monotonic_ms);
                    delta.battery_level_reported = battery_level.map(source_verified);
                    delta.speed = Some(source_verified(speed));
                    delta.distance = Some(source_verified(odometer));
                    delta.trip_distance = Some(source_verified(trip_distance));
                    delta.controller_temperature = Some(source_verified(controller_temperature));
                    output.push(SessionOutput::Event(DeviceEvent::Telemetry(delta)));
                }
                M365Message::BmsStatus {
                    soc,
                    current,
                    voltage,
                    battery_temperature,
                    ..
                } => {
                    let mut delta = TelemetryDelta::empty(monotonic_ms);
                    delta.voltage = Some(source_verified(voltage));
                    delta.battery_current = Some(source_verified(current));
                    delta.battery_level_reported = soc.map(source_verified);
                    delta.battery_temperature = Some(source_verified(battery_temperature));
                    output.push(SessionOutput::Event(DeviceEvent::Telemetry(delta)));
                }
                M365Message::BmsCells { cells } => {
                    emit_m365_bms_cells(&cells, output);
                }
            }
        });
    }
}

fn emit_m365_bms_cells(cell_voltages: &[Voltage], output: &mut Vec<SessionOutput>) {
    let mut cells = BatteryCellVoltages::new();
    for &voltage in cell_voltages {
        if cells.try_push(voltage).is_err() {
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
        ProtocolSelector::new(1),
        VerificationStatus::SourceVerified,
    );
    let readback = BatteryReadback::available(BatteryPagePayload::cell_voltage(meta, info, cells))
        .with_first_observation_index(BmsObservationIndex::new(0))
        .with_observation_pack(BmsPackIndex::new(0), BmsCellIndex::new(0));
    output.push(SessionOutput::Event(DeviceEvent::ReadOnlyResponse(
        ReadOnlyResponse::Battery(readback),
    )));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::assert_streaming_codec_matrix;

    fn payload_from(slice: &[u8]) -> ArrayVec<u8, M365_MAX_PAYLOAD_LEN> {
        let mut out = ArrayVec::new();
        out.try_extend_from_slice(slice).expect("fits M365 payload");
        out
    }

    #[test]
    fn m365_verifies_golden_serial_read_vector() {
        let golden = [0x55, 0xaa, 0x03, 0x20, 0x01, 0x10, 0x0e, 0xbd, 0xff];
        assert_eq!(
            M365Frame::encode_read_request(M365_REQ_ESC, 0x10, 0x0e),
            golden
        );
        let decoded = M365Frame::decode(&golden).expect("golden vector must decode");
        assert_eq!(decoded.addr, M365_REQ_ESC);
        assert_eq!(decoded.cmd, 0x01);
        assert_eq!(decoded.reg, 0x10);
        assert_eq!(decoded.payload.as_slice(), &[0x0e]);
    }

    #[test]
    fn m365_esc_and_bms_pass_streaming_matrix_and_stay_distinct() {
        let mut esc_payload = [0_u8; 26];
        esc_payload[10..12].copy_from_slice(&74_u16.to_le_bytes());
        esc_payload[12..14].copy_from_slice(&21_500_i16.to_le_bytes());
        esc_payload[16..20].copy_from_slice(&88_200_u32.to_le_bytes());
        esc_payload[20..22].copy_from_slice(&350_u16.to_le_bytes());
        esc_payload[24..26].copy_from_slice(&340_i16.to_le_bytes());
        let esc_frame = M365Frame {
            addr: M365_REPLY_ESC,
            cmd: 0x01,
            reg: 0xb0,
            payload: payload_from(&esc_payload),
        }
        .encode()
        .expect("encode esc");
        let mut corrupt = esc_frame.clone();
        if let Some(last) = corrupt.last_mut() {
            *last ^= 0x01;
        }
        let events = assert_streaming_codec_matrix::<XiaomiM365Codec>(
            M365_NOTIFY_CHANNEL,
            Some(M365_SERVICE_CHANNEL),
            &esc_frame,
            &corrupt,
        );
        let Some(DeviceEvent::Telemetry(delta)) = events.first() else {
            panic!("expected ESC telemetry");
        };
        assert_eq!(
            delta
                .controller_temperature
                .map(|t| t.value.as_millicelsius()),
            Some(34_000)
        );
        assert_eq!(delta.battery_temperature, None);

        // BMS status reports battery temperature + pack voltage without clobbering controller temp.
        let mut bms_payload = [0_u8; 10];
        bms_payload[0..2].copy_from_slice(&6500_u16.to_le_bytes());
        bms_payload[2..4].copy_from_slice(&82_u16.to_le_bytes());
        bms_payload[4..6].copy_from_slice(&(-450_i16).to_le_bytes());
        bms_payload[6..8].copy_from_slice(&3980_u16.to_le_bytes());
        bms_payload[8] = 45; // 25 C
        bms_payload[9] = 47; // 27 C
        let bms_frame = M365Frame {
            addr: M365_REPLY_BMS,
            cmd: 0x01,
            reg: 0x31,
            payload: payload_from(&bms_payload),
        }
        .encode()
        .expect("encode bms");
        let mut codec = XiaomiM365Codec::default();
        let mut out = Vec::new();
        codec.ingest_notification(
            M365_NOTIFY_CHANNEL,
            Some(M365_SERVICE_CHANNEL),
            &bms_frame,
            MonotonicTimestamp::new(50),
            &mut out,
        );
        assert!(matches!(
            out.first(),
            Some(SessionOutput::Event(DeviceEvent::Telemetry(d)))
                if d.voltage.map(|v| v.value.as_millivolts()) == Some(39_800)
                    && d.battery_temperature.map(|t| t.value.as_millicelsius()) == Some(27_000)
                    && d.controller_temperature.is_none()
        ));
    }

    #[test]
    fn m365_rejects_begode_and_xbot_frames() {
        let mut begode = [0_u8; 24];
        begode[0] = 0x55;
        begode[1] = 0xaa;
        begode[20..24].copy_from_slice(&[0x5a, 0x5a, 0x5a, 0x5a]);

        let xbot = M365Frame {
            addr: 0x20,
            cmd: 0x61,
            reg: 0xb0,
            payload: payload_from(&[0_u8; 26]),
        }
        .encode()
        .expect("encode xbot");

        let mut codec = XiaomiM365Codec::default();
        let mut out = Vec::new();
        for foreign in [&begode[..], &xbot[..]] {
            codec.ingest_notification(
                M365_NOTIFY_CHANNEL,
                Some(M365_SERVICE_CHANNEL),
                foreign,
                MonotonicTimestamp::new(10),
                &mut out,
            );
        }
        assert_eq!(out.len(), 0);
    }
}
