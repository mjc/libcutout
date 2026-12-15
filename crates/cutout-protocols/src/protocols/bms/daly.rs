//! Clean-room read-only Daly standalone Smart BMS BLE protocol (D2 and X81 Modbus variants).
//!
//! Framing:
//! - Request (8 bytes): `[device (0xD2 | 0x81), 0x03, reg:u16BE, count:u16BE, crc16_modbus:u16LE]`
//! - Response (`byte_count + 5` bytes): `[resp_id (0xD2 | 0x51), 0x03, byte_count:u8, data[byte_count], crc16_modbus:u16LE]`

use arrayvec::ArrayVec;
use cutout_core::{
    BatteryLevel, Capabilities, CommandKind, GattChannel, MonotonicTimestamp, SessionOutput,
    Temperature, TransportAction, Voltage, WriteMode, WritePayload,
};

use crate::NotificationBufferState;

use crate::gatt::{
    SHARED_FFF0_SERVICE_CHANNEL, SHARED_FFF1_DATA_CHANNEL, SHARED_FFF2_WRITE_CHANNEL,
};
use crate::protocols::bms::{
    MAX_STANDALONE_BMS_CELLS, MAX_STANDALONE_BMS_TEMPERATURES, StandaloneBmsSnapshot,
    current_from_positive_charge_milliamps,
};
use crate::protocols::{ProtocolEndpointRole, ReadOnlyProtocolCodec, source_verified, wire};
use crate::wire_crc::{crc16_modbus, crc16_modbus_le_bytes};

/// Shared `FFF0` service UUID used by Daly BMS (also shared with Greenway BMS).
pub const DALY_SERVICE_CHANNEL: GattChannel = SHARED_FFF0_SERVICE_CHANNEL;

/// Daly BMS notify characteristic UUID (`0000fff1-0000-1000-8000-00805f9b34fb`).
pub const DALY_NOTIFY_CHANNEL: GattChannel = SHARED_FFF1_DATA_CHANNEL;

/// Daly BMS write characteristic UUID (`0000fff2-0000-1000-8000-00805f9b34fb`).
pub const DALY_WRITE_CHANNEL: GattChannel = SHARED_FFF2_WRITE_CHANNEL;

const DALY_SUBSCRIBE_CHANNELS: [GattChannel; 1] = [DALY_NOTIFY_CHANNEL];
const DALY_FUNC_READ: u8 = 0x03;
const DALY_MAX_FRAME_LEN: usize = 260;

/// Supported Daly Modbus protocol variants.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DalyVariant {
    /// Classic D2 variant (`0xD2` request/response, up to 32S).
    D2,
    /// Extended X81 variant (`0x81` request, `0x51` response, up to 48S).
    X81,
}

impl DalyVariant {
    /// Returns the request device address byte.
    #[must_use]
    pub const fn request_address(self) -> u8 {
        match self {
            Self::D2 => 0xd2,
            Self::X81 => 0x81,
        }
    }

    /// Returns the expected response address byte.
    #[must_use]
    pub const fn response_address(self) -> u8 {
        match self {
            Self::D2 => 0xd2,
            Self::X81 => 0x51,
        }
    }
}

/// Encodes a read-only Daly Modbus holding-register query (`func = 0x03`).
#[must_use]
pub fn encode_daly_read_request(variant: DalyVariant, register: u16, word_count: u16) -> [u8; 8] {
    let reg = register.to_be_bytes();
    let cnt = word_count.to_be_bytes();
    let body = [
        variant.request_address(),
        DALY_FUNC_READ,
        reg[0],
        reg[1],
        cnt[0],
        cnt[1],
    ];
    let crc = crc16_modbus_le_bytes(&body);
    [
        body[0], body[1], body[2], body[3], body[4], body[5], crc[0], crc[1],
    ]
}

/// Validated Daly Modbus response frame.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DalyFrame {
    /// Detected Daly protocol variant (`D2` or `X81`).
    pub variant: DalyVariant,
    /// Validated payload bytes (`byte_count` bytes).
    pub payload: ArrayVec<u8, 255>,
}

/// Reassembler error for Daly wire frames.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DalyFrameError {
    /// CRC-16/MODBUS mismatch or invalid frame structure.
    InvalidFrame,
}

/// Streaming byte-by-byte Daly Modbus response reassembler.
#[derive(Clone, Debug, Default)]
pub struct DalyFrameReassembler {
    buffer: ArrayVec<u8, DALY_MAX_FRAME_LEN>,
}

impl DalyFrameReassembler {
    /// Discards any partially buffered bytes.
    pub fn reset(&mut self) {
        self.buffer.clear();
    }

    /// Returns whether partial frame bytes are currently buffered.
    #[must_use]
    pub fn buffer_state(&self) -> NotificationBufferState {
        if self.buffer.is_empty() {
            NotificationBufferState::Empty
        } else {
            NotificationBufferState::Buffered
        }
    }

    /// Feeds one byte and returns a validated [`DalyFrame`] when complete.
    ///
    /// # Errors
    ///
    /// Returns [`DalyFrameError::InvalidFrame`] if a completed frame fails length or CRC-16/MODBUS validation.
    pub fn feed_byte(&mut self, byte: u8) -> Result<Option<DalyFrame>, DalyFrameError> {
        if self.buffer.is_empty() {
            if byte == 0xd2 || byte == 0x51 {
                let _ = self.buffer.try_push(byte);
            }
            return Ok(None);
        }

        if self.buffer.len() == 1 {
            if byte == DALY_FUNC_READ {
                let _ = self.buffer.try_push(byte);
            } else {
                self.buffer.clear();
                if byte == 0xd2 || byte == 0x51 {
                    let _ = self.buffer.try_push(byte);
                }
            }
            return Ok(None);
        }

        let _ = self.buffer.try_push(byte);

        let Some(&byte_count) = self.buffer.get(2) else {
            return Ok(None);
        };
        let expected_len = 5_usize.saturating_add(usize::from(byte_count));
        if expected_len > DALY_MAX_FRAME_LEN {
            self.buffer.clear();
            return Err(DalyFrameError::InvalidFrame);
        }
        if self.buffer.len() < expected_len {
            return Ok(None);
        }

        let parsed = parse_complete_daly_frame(self.buffer.as_slice(), expected_len);
        self.buffer.clear();
        match parsed {
            Some(frame) => Ok(Some(frame)),
            None => Err(DalyFrameError::InvalidFrame),
        }
    }
}

fn parse_complete_daly_frame(bytes: &[u8], expected_len: usize) -> Option<DalyFrame> {
    if bytes.len() != expected_len || expected_len < 5 {
        return None;
    }
    let variant = match *bytes.first()? {
        0xd2 => DalyVariant::D2,
        0x51 => DalyVariant::X81,
        _ => return None,
    };
    if *bytes.get(1)? != DALY_FUNC_READ {
        return None;
    }
    let byte_count = usize::from(*bytes.get(2)?);
    let payload_end = 3_usize.checked_add(byte_count)?;
    if payload_end.checked_add(2)? != expected_len {
        return None;
    }
    let stored_crc = wire::le_u16(bytes, payload_end)?;
    if crc16_modbus(bytes.get(..payload_end)?) != stored_crc {
        return None;
    }
    let mut payload = ArrayVec::new();
    payload
        .try_extend_from_slice(bytes.get(3..payload_end)?)
        .ok()?;
    Some(DalyFrame { variant, payload })
}

/// Decodes a Daly D2 62-word (124-byte) live telemetry frame into a [`StandaloneBmsSnapshot`].
#[must_use]
pub fn decode_daly_d2_live(frame: &DalyFrame) -> Option<StandaloneBmsSnapshot> {
    if frame.variant != DalyVariant::D2 || frame.payload.len() < 124 {
        return None;
    }
    let p = frame.payload.as_slice();
    let voltage_mv = i32::from(wire::be_u16(p, 80)?).saturating_mul(100);
    let current_ma = (i32::from(wire::be_u16(p, 82)?) - 30_000).saturating_mul(100);
    let soc_tenths = wire::be_u16(p, 84)?;
    let soc = u8::try_from(soc_tenths / 10)
        .ok()
        .and_then(BatteryLevel::try_from_percent);
    let remaining_mah = u32::from(wire::be_u16(p, 96)?).saturating_mul(100);
    let declared_cells = usize::from(wire::be_u16(p, 98)?);
    let cell_count = declared_cells.min(32).min(MAX_STANDALONE_BMS_CELLS);
    let temp_count = usize::from(wire::be_u16(p, 100)?)
        .min(8)
        .min(MAX_STANDALONE_BMS_TEMPERATURES);
    let cycles = u32::from(wire::be_u16(p, 102)?);
    let balancer = wire::be_u16(p, 104)? != 0;
    let chg_mos = wire::be_u16(p, 106)? != 0;
    let dsg_mos = wire::be_u16(p, 108)? != 0;
    let fault_hi = u64::from(wire::be_u32(p, 116)?);
    let fault_lo = u64::from(wire::be_u32(p, 120)?);

    let mut snap = StandaloneBmsSnapshot {
        reported_series_cells: super::reported_series(declared_cells),
        pack_voltage: Some(Voltage::from_millivolts(voltage_mv)),
        pack_current: Some(source_verified(current_from_positive_charge_milliamps(
            current_ma,
        ))),
        soc,
        remaining_capacity_mah: Some(remaining_mah),
        cycle_count: Some(cycles),
        charge_mosfet_enabled: Some(chg_mos),
        discharge_mosfet_enabled: Some(dsg_mos),
        balancer_active: Some(balancer),
        fault_flags: Some((fault_hi << 32) | fault_lo),
        ..StandaloneBmsSnapshot::default()
    };

    for idx in 0..cell_count {
        if let Some(mv) = wire::be_u16(p, idx.saturating_mul(2)) {
            snap.push_cell_slot(mv);
        }
    }
    snap.trim_trailing_empty_cell_slots();
    for idx in 0..temp_count {
        let offset = 64_usize.saturating_add(idx.saturating_mul(2));
        if let Some(raw) = wire::be_u16(p, offset) {
            let mc = (i32::from(raw) - 40).saturating_mul(1_000);
            let _ = snap
                .temperatures
                .try_push(Temperature::from_millicelsius(mc));
        }
    }

    Some(snap)
}

/// Decodes a Daly X81 64-word (128-byte) live telemetry frame into a [`StandaloneBmsSnapshot`].
#[must_use]
pub fn decode_daly_x81_live(frame: &DalyFrame) -> Option<StandaloneBmsSnapshot> {
    if frame.variant != DalyVariant::X81 || frame.payload.len() < 128 {
        return None;
    }
    let p = frame.payload.as_slice();
    let voltage_mv = i32::from(wire::be_u16(p, 112)?).saturating_mul(100);
    let current_ma = (i32::from(wire::be_u16(p, 114)?) - 30_000).saturating_mul(100);
    let soc = u8::try_from(wire::be_u16(p, 116)? / 10)
        .ok()
        .and_then(BatteryLevel::try_from_percent);
    let declared_cells = usize::from(wire::be_u16(p, 120)?);
    let cell_count = declared_cells.min(MAX_STANDALONE_BMS_CELLS);
    let temp_count = usize::from(wire::be_u16(p, 122)?)
        .min(8)
        .min(MAX_STANDALONE_BMS_TEMPERATURES);

    let mut snap = StandaloneBmsSnapshot {
        reported_series_cells: super::reported_series(declared_cells),
        pack_voltage: Some(Voltage::from_millivolts(voltage_mv)),
        pack_current: Some(source_verified(current_from_positive_charge_milliamps(
            current_ma,
        ))),
        soc,
        ..StandaloneBmsSnapshot::default()
    };

    for idx in 0..cell_count {
        if let Some(mv) = wire::be_u16(p, idx.saturating_mul(2)) {
            snap.push_cell_slot(mv);
        }
    }
    snap.trim_trailing_empty_cell_slots();
    for idx in 0..temp_count {
        let offset = 96_usize.saturating_add(idx.saturating_mul(2));
        if let Some(raw) = wire::be_u16(p, offset) {
            let mc = (i32::from(raw) - 40).saturating_mul(1_000);
            let _ = snap
                .temperatures
                .try_push(Temperature::from_millicelsius(mc));
        }
    }

    Some(snap)
}

/// Read-only Daly Smart BMS BLE codec.
#[derive(Clone, Debug)]
pub struct DalyBmsCodec {
    initial_variant: DalyVariant,
    variant: DalyVariant,
    reassembler: DalyFrameReassembler,
}

impl Default for DalyBmsCodec {
    fn default() -> Self {
        Self::new(DalyVariant::D2)
    }
}

impl DalyBmsCodec {
    /// Creates a Daly BMS codec configured for an explicit variant (`D2` or `X81`).
    #[must_use]
    pub fn new(variant: DalyVariant) -> Self {
        Self {
            initial_variant: variant,
            variant,
            reassembler: DalyFrameReassembler::default(),
        }
    }
}

impl ReadOnlyProtocolCodec for DalyBmsCodec {
    fn protocol_id(&self) -> &'static str {
        "daly-bms"
    }

    fn display_name(&self) -> &'static str {
        "Daly Smart BMS"
    }

    fn endpoint_role(&self) -> ProtocolEndpointRole {
        ProtocolEndpointRole::StandaloneBms
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities::from_supported_commands([CommandKind::RequestBatteryInfo])
    }

    fn subscribe_channels(&self) -> &'static [GattChannel] {
        &DALY_SUBSCRIBE_CHANNELS
    }

    fn reset(&mut self) {
        self.variant = self.initial_variant;
        self.reassembler.reset();
    }

    fn notification_buffer_state(&self) -> NotificationBufferState {
        self.reassembler.buffer_state()
    }

    fn ingest_notification(
        &mut self,
        channel: GattChannel,
        _service: Option<GattChannel>,
        bytes: &[u8],
        monotonic_ms: MonotonicTimestamp,
        output: &mut Vec<SessionOutput>,
    ) {
        if channel != DALY_NOTIFY_CHANNEL {
            return;
        }
        for &byte in bytes {
            if let Ok(Some(frame)) = self.reassembler.feed_byte(byte) {
                let snap = match frame.variant {
                    DalyVariant::D2 => decode_daly_d2_live(&frame),
                    DalyVariant::X81 => decode_daly_x81_live(&frame),
                };
                if let Some(snap) = snap {
                    self.variant = frame.variant;
                    snap.emit_events(monotonic_ms, output);
                }
            }
        }
    }

    fn poll_interval_ms(&self) -> Option<u64> {
        Some(2_000)
    }

    fn on_tick(&mut self, monotonic_ms: MonotonicTimestamp, output: &mut Vec<SessionOutput>) {
        self.encode_read_command(CommandKind::RequestBatteryInfo, monotonic_ms, output);
    }

    fn encode_read_command(
        &mut self,
        kind: CommandKind,
        _at: MonotonicTimestamp,
        output: &mut Vec<SessionOutput>,
    ) {
        if kind != CommandKind::RequestBatteryInfo {
            return;
        }
        let words = match self.variant {
            DalyVariant::D2 => 62,
            DalyVariant::X81 => 64,
        };
        let req = encode_daly_read_request(self.variant, 0x0000, words);
        if let Ok(bytes) = WritePayload::try_from_slice(&req) {
            output.push(SessionOutput::Transport(TransportAction::Write {
                channel: DALY_WRITE_CHANNEL,
                mode: WriteMode::WithoutResponse,
                bytes,
            }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{assert_streaming_codec_matrix, collect_codec_events};

    fn build_daly_response(resp_id: u8, payload: &[u8]) -> Vec<u8> {
        let mut frame = vec![
            resp_id,
            DALY_FUNC_READ,
            u8::try_from(payload.len()).unwrap(),
        ];
        frame.extend_from_slice(payload);
        let crc = crc16_modbus_le_bytes(&frame);
        frame.extend_from_slice(&crc);
        frame
    }

    fn sample_d2_frame() -> Vec<u8> {
        let mut payload = vec![0_u8; 124];
        for i in 0..16_usize {
            payload[i * 2..i * 2 + 2].copy_from_slice(&3700_u16.to_be_bytes());
        }
        // Temps at offset 64: 25 C (65) and 28 C (68)
        payload[64..66].copy_from_slice(&65_u16.to_be_bytes());
        payload[66..68].copy_from_slice(&68_u16.to_be_bytes());
        // Pack V = 59.2 V (592), I = 0.0 A (30000), SOC = 76.5% (765), rem = 20.0 Ah (200)
        payload[80..82].copy_from_slice(&592_u16.to_be_bytes());
        payload[82..84].copy_from_slice(&30_000_u16.to_be_bytes());
        payload[84..86].copy_from_slice(&765_u16.to_be_bytes());
        payload[96..98].copy_from_slice(&200_u16.to_be_bytes());
        payload[98..100].copy_from_slice(&16_u16.to_be_bytes());
        payload[100..102].copy_from_slice(&2_u16.to_be_bytes());
        payload[106..108].copy_from_slice(&1_u16.to_be_bytes());
        payload[108..110].copy_from_slice(&1_u16.to_be_bytes());
        build_daly_response(0xd2, &payload)
    }

    #[test]
    fn daly_d2_passes_full_streaming_matrix_and_preserves_zero_current() {
        let valid = sample_d2_frame();
        let mut corrupt = valid.clone();
        let last = corrupt.len() - 1;
        corrupt[last] ^= 0xff;
        assert_streaming_codec_matrix::<DalyBmsCodec>(
            DALY_NOTIFY_CHANNEL,
            Some(DALY_SERVICE_CHANNEL),
            &valid,
            &corrupt,
        );

        let mut reassembler = DalyFrameReassembler::default();
        let mut parsed = None;
        for b in valid {
            if let Ok(Some(f)) = reassembler.feed_byte(b) {
                parsed = Some(f);
            }
        }
        let snap = decode_daly_d2_live(&parsed.unwrap()).unwrap();
        assert_eq!(snap.pack_voltage, Some(Voltage::from_millivolts(59_200)));
        assert_eq!(snap.soc, BatteryLevel::try_from_percent(76));
        assert_eq!(snap.cell_voltages.len(), 16);
        assert_eq!(snap.temperatures[0], Temperature::from_millicelsius(25_000));
        assert_eq!(
            snap.pack_current.map(|m| m.value),
            Some(cutout_core::BatteryCurrent::current_in(0))
        );
    }

    #[test]
    fn daly_rejects_greenway_frames_on_shared_fff1() {
        let greenway_frame = hex_literal::hex!("47160109048038010023");
        let events = collect_codec_events(
            &mut DalyBmsCodec::default(),
            DALY_NOTIFY_CHANNEL,
            Some(DALY_SERVICE_CHANNEL),
            &[&greenway_frame],
        );
        assert_eq!(events.len(), 0);
    }

    #[test]
    fn daly_x81_response_switches_catalog_poll_to_x81_64_words() {
        let mut payload = vec![0_u8; 128];
        payload[0..2].copy_from_slice(&3_700_u16.to_be_bytes());
        payload[96..98].copy_from_slice(&65_u16.to_be_bytes());
        payload[112..114].copy_from_slice(&592_u16.to_be_bytes());
        payload[114..116].copy_from_slice(&30_000_u16.to_be_bytes());
        payload[116..118].copy_from_slice(&800_u16.to_be_bytes());
        payload[120..122].copy_from_slice(&1_u16.to_be_bytes());
        payload[122..124].copy_from_slice(&1_u16.to_be_bytes());
        let x81 = build_daly_response(DalyVariant::X81.response_address(), &payload);

        let mut codec = DalyBmsCodec::default();
        let mut out = Vec::new();
        codec.ingest_notification(
            DALY_NOTIFY_CHANNEL,
            Some(DALY_SERVICE_CHANNEL),
            &x81,
            MonotonicTimestamp::new(10),
            &mut out,
        );
        assert_ne!(out, [] as [cutout_core::SessionOutput; 0]);

        out.clear();
        codec.encode_read_command(
            CommandKind::RequestBatteryInfo,
            MonotonicTimestamp::new(20),
            &mut out,
        );
        let expected_poll = encode_daly_read_request(DalyVariant::X81, 0x0000, 64);
        assert!(matches!(
            out.first(),
            Some(SessionOutput::Transport(TransportAction::Write { bytes, .. }))
                if bytes.as_slice() == expected_poll.as_slice()
        ));
    }
}
