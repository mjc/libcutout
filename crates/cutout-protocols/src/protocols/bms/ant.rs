//! Clean-room read-only ANT standalone Smart BMS BLE protocol.
//!
//! Framing:
//! - Header `7E A1`, reply command (`0x11` status, `0x12` device info), address (`u16LE`),
//!   length byte at offset 5, payload (`length` bytes), `CRC16/MODBUS` LE over `[1..len-4]`,
//!   tail `AA 55`.

use arrayvec::ArrayVec;
use cutout_core::{
    BatteryLevel, Capabilities, CommandKind, GattChannel, MonotonicTimestamp, SessionOutput,
    Temperature, TransportAction, Voltage, WriteMode, WritePayload,
};

use crate::NotificationBufferState;

use crate::gatt::{SHARED_FFE0_SERVICE_CHANNEL, SHARED_FFE1_DATA_CHANNEL};
use crate::protocols::bms::{
    MAX_STANDALONE_BMS_CELLS, MAX_STANDALONE_BMS_TEMPERATURES, StandaloneBmsSnapshot,
    current_from_positive_charge_milliamps,
};
use crate::protocols::{ProtocolEndpointRole, ReadOnlyProtocolCodec, source_verified, wire};
use crate::wire_crc::{crc16_modbus, crc16_modbus_le_bytes};

/// Shared `FFE0` service UUID used by ANT BMS.
pub const ANT_SERVICE_CHANNEL: GattChannel = SHARED_FFE0_SERVICE_CHANNEL;
/// Shared `FFE1` data characteristic UUID used by ANT BMS.
pub const ANT_DATA_CHANNEL: GattChannel = SHARED_FFE1_DATA_CHANNEL;

const ANT_SUBSCRIBE_CHANNELS: [GattChannel; 1] = [ANT_DATA_CHANNEL];
const ANT_HEAD: [u8; 2] = [0x7e, 0xa1];
const ANT_TAIL: [u8; 2] = [0xaa, 0x55];
const ANT_MIN_LEN: usize = 10;
const ANT_MAX_LEN: usize = 266;

/// Status request opcode (`0x01`, reply `0x11`).
pub const ANT_CMD_STATUS: u8 = 0x01;
/// Device info request opcode (`0x02`, reply `0x12`).
pub const ANT_CMD_DEVICE_INFO: u8 = 0x02;

/// Encodes a read-only ANT BMS command frame (`7E A1 cmd adrLE len crc16_modbusLE AA 55`).
#[must_use]
pub fn encode_ant_read_request(cmd: u8, address: u16, length: u8) -> [u8; 10] {
    let adr = address.to_le_bytes();
    let header_and_body = [ANT_HEAD[0], ANT_HEAD[1], cmd, adr[0], adr[1], length];
    let crc = crc16_modbus_le_bytes(&header_and_body[1..]);
    [
        header_and_body[0],
        header_and_body[1],
        header_and_body[2],
        header_and_body[3],
        header_and_body[4],
        header_and_body[5],
        crc[0],
        crc[1],
        ANT_TAIL[0],
        ANT_TAIL[1],
    ]
}

/// Validated ANT BMS response frame.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AntFrame {
    /// Reply command byte at offset 2 (`0x11` status, `0x12` device info).
    pub reply_cmd: u8,
    /// Full validated frame bytes.
    pub raw: ArrayVec<u8, ANT_MAX_LEN>,
}

/// Reassembler error for ANT BMS wire frames.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AntFrameError {
    /// Invalid tail or CRC-16/MODBUS mismatch.
    InvalidFrame,
}

/// Streaming byte-by-byte ANT BMS frame reassembler.
#[derive(Clone, Debug, Default)]
pub struct AntFrameReassembler {
    buffer: ArrayVec<u8, ANT_MAX_LEN>,
}

impl AntFrameReassembler {
    /// Clears any buffered partial frame.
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

    /// Feeds one byte and returns a validated [`AntFrame`] when complete.
    ///
    /// # Errors
    ///
    /// Returns [`AntFrameError::InvalidFrame`] if a completed frame fails length, tail, or CRC validation.
    pub fn feed_byte(&mut self, byte: u8) -> Result<Option<AntFrame>, AntFrameError> {
        if self.buffer.is_empty() {
            if byte == ANT_HEAD[0] {
                let _ = self.buffer.try_push(byte);
            }
            return Ok(None);
        }

        if self.buffer.len() == 1 {
            if byte == ANT_HEAD[1] {
                let _ = self.buffer.try_push(byte);
            } else {
                self.buffer.clear();
                if byte == ANT_HEAD[0] {
                    let _ = self.buffer.try_push(byte);
                }
            }
            return Ok(None);
        }

        let _ = self.buffer.try_push(byte);
        let Some(&payload_len) = self.buffer.get(5) else {
            return Ok(None);
        };
        let expected_len = ANT_MIN_LEN.saturating_add(usize::from(payload_len));
        if expected_len > ANT_MAX_LEN {
            self.buffer.clear();
            return Err(AntFrameError::InvalidFrame);
        }
        if self.buffer.len() < expected_len {
            return Ok(None);
        }

        let parsed = parse_complete_ant_frame(self.buffer.as_slice(), expected_len);
        self.buffer.clear();
        match parsed {
            Some(frame) => Ok(Some(frame)),
            None => Err(AntFrameError::InvalidFrame),
        }
    }
}

fn parse_complete_ant_frame(bytes: &[u8], expected_len: usize) -> Option<AntFrame> {
    if bytes.len() != expected_len || expected_len < ANT_MIN_LEN {
        return None;
    }
    if bytes.get(..2) != Some(&ANT_HEAD) {
        return None;
    }
    let tail_start = expected_len.checked_sub(2)?;
    let crc_start = expected_len.checked_sub(4)?;
    if bytes.get(tail_start..) != Some(&ANT_TAIL) {
        return None;
    }
    let stored_crc = wire::le_u16(bytes, crc_start)?;
    if crc16_modbus(bytes.get(1..crc_start)?) != stored_crc {
        return None;
    }
    let reply_cmd = *bytes.get(2)?;
    let mut raw = ArrayVec::new();
    raw.try_extend_from_slice(bytes).ok()?;
    Some(AntFrame { reply_cmd, raw })
}

/// Decodes a validated ANT `0x11` status frame into a [`StandaloneBmsSnapshot`].
#[must_use]
pub fn decode_ant_status(frame: &AntFrame) -> Option<StandaloneBmsSnapshot> {
    if frame.reply_cmd != (ANT_CMD_STATUS | 0x10) {
        return None;
    }
    // Exclude trailing 2-byte CRC and 2-byte AA 55 tail so short frames never read trailer bytes.
    let body = frame.raw.get(..frame.raw.len().checked_sub(4)?)?;
    let raw_temp_count = usize::from(*body.get(8)?);
    let raw_cell_count = usize::from(*body.get(9)?);
    let temp_count = raw_temp_count.min(6);
    let cell_count = raw_cell_count.min(32).min(MAX_STANDALONE_BMS_CELLS);
    let dynamic_base = (raw_temp_count.checked_add(raw_cell_count)?).checked_mul(2)?;

    let voltage_mv =
        i32::from(wire::le_u16(body, dynamic_base.checked_add(38)?)?).saturating_mul(10);
    let current_ma =
        i32::from(wire::le_i16(body, dynamic_base.checked_add(40)?)?).saturating_mul(100);
    let soc = u8::try_from(wire::le_u16(body, dynamic_base.checked_add(42)?)?)
        .ok()
        .and_then(BatteryLevel::try_from_percent);
    let health_pct = u8::try_from(wire::le_u16(body, dynamic_base.checked_add(44)?)?)
        .ok()
        .filter(|&pct| pct <= 100);
    let chg_mos = *body.get(dynamic_base.checked_add(46)?)? == 0x01;
    let dsg_mos = *body.get(dynamic_base.checked_add(47)?)? == 0x01;
    let balancer = (*body.get(dynamic_base.checked_add(48)?)? & 0x04) != 0;
    let design_mah = wire::le_u32(body, dynamic_base.checked_add(50)?)? / 1_000;
    let remaining_mah = wire::le_u32(body, dynamic_base.checked_add(54)?)? / 1_000;

    let mut snap = StandaloneBmsSnapshot {
        reported_series_cells: super::reported_series(raw_cell_count),
        pack_voltage: Some(Voltage::from_millivolts(voltage_mv)),
        pack_current: Some(source_verified(current_from_positive_charge_milliamps(
            current_ma,
        ))),
        soc,
        soh_percent: health_pct,
        remaining_capacity_mah: Some(remaining_mah),
        design_capacity_mah: Some(design_mah),
        charge_mosfet_enabled: Some(chg_mos),
        discharge_mosfet_enabled: Some(dsg_mos),
        balancer_active: Some(balancer),
        ..StandaloneBmsSnapshot::default()
    };

    for idx in 0..cell_count {
        let offset = 34_usize.saturating_add(idx.saturating_mul(2));
        if let Some(mv) = wire::le_u16(body, offset) {
            snap.push_cell_slot(mv);
        }
    }
    snap.trim_trailing_empty_cell_slots();

    let temp_start = 34_usize.saturating_add(raw_cell_count.saturating_mul(2));
    for idx in 0..temp_count
        .saturating_add(2)
        .min(MAX_STANDALONE_BMS_TEMPERATURES)
    {
        let offset = temp_start.saturating_add(idx.saturating_mul(2));
        if let Some(deg_c) = wire::le_i16(body, offset) {
            let _ = snap.temperatures.try_push(Temperature::from_millicelsius(
                i32::from(deg_c).saturating_mul(1_000),
            ));
        }
    }

    Some(snap)
}

/// Read-only ANT Smart BMS BLE codec.
#[derive(Clone, Debug, Default)]
pub struct AntBmsCodec {
    reassembler: AntFrameReassembler,
}

impl ReadOnlyProtocolCodec for AntBmsCodec {
    fn protocol_id(&self) -> &'static str {
        "ant-bms"
    }

    fn display_name(&self) -> &'static str {
        "ANT Smart BMS"
    }

    fn endpoint_role(&self) -> ProtocolEndpointRole {
        ProtocolEndpointRole::StandaloneBms
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities::from_supported_commands([CommandKind::RequestBatteryInfo])
    }

    fn subscribe_channels(&self) -> &'static [GattChannel] {
        &ANT_SUBSCRIBE_CHANNELS
    }

    fn reset(&mut self) {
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
        if channel != ANT_DATA_CHANNEL {
            return;
        }
        for &byte in bytes {
            if let Ok(Some(frame)) = self.reassembler.feed_byte(byte)
                && let Some(snap) = decode_ant_status(&frame)
            {
                snap.emit_events(monotonic_ms, output);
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
        let req = match kind {
            CommandKind::RequestBatteryInfo => {
                Some(encode_ant_read_request(ANT_CMD_STATUS, 0, 0xbe))
            }
            _ => None,
        };
        if let Some(req) = req
            && let Ok(bytes) = WritePayload::try_from_slice(&req)
        {
            output.push(SessionOutput::Transport(TransportAction::Write {
                channel: ANT_DATA_CHANNEL,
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

    fn sample_ant_status_frame() -> Vec<u8> {
        let cells = 12_usize;
        let temps = 2_usize;
        let dynamic_base = (cells + temps) * 2;
        let body_len = dynamic_base + 86;
        let payload_len = body_len - 6;
        let mut frame = vec![0_u8; body_len];
        frame[0..2].copy_from_slice(&ANT_HEAD);
        frame[2] = ANT_CMD_STATUS | 0x10;
        frame[5] = u8::try_from(payload_len).unwrap();
        frame[8] = u8::try_from(temps).unwrap();
        frame[9] = u8::try_from(cells).unwrap();
        for i in 0..cells {
            let mv = 3800_u16 + u16::try_from(i).unwrap();
            frame[34 + i * 2..36 + i * 2].copy_from_slice(&mv.to_le_bytes());
        }
        let temp_start = 34 + cells * 2;
        for (i, &t) in [24_i16, 26, 30, 29].iter().enumerate() {
            frame[temp_start + i * 2..temp_start + i * 2 + 2].copy_from_slice(&t.to_le_bytes());
        }
        frame[dynamic_base + 38..dynamic_base + 40].copy_from_slice(&4560_u16.to_le_bytes()); // 45.60 V
        frame[dynamic_base + 40..dynamic_base + 42].copy_from_slice(&(-50_i16).to_le_bytes()); // -5.0 A
        frame[dynamic_base + 42..dynamic_base + 44].copy_from_slice(&79_u16.to_le_bytes()); // 79%
        frame[dynamic_base + 44..dynamic_base + 46].copy_from_slice(&98_u16.to_le_bytes()); // 98% SOH
        frame[dynamic_base + 46] = 0x01;
        frame[dynamic_base + 47] = 0x01;
        frame[dynamic_base + 48] = 0x04;
        let crc = crc16_modbus_le_bytes(&frame[1..]);
        frame.extend_from_slice(&crc);
        frame.extend_from_slice(&ANT_TAIL);
        frame
    }

    #[test]
    fn ant_status_passes_full_streaming_matrix_and_rejects_veteran() {
        let valid = sample_ant_status_frame();
        let mut corrupt = valid.clone();
        let crc_idx = corrupt.len() - 3;
        corrupt[crc_idx] ^= 0xff;
        assert_streaming_codec_matrix::<AntBmsCodec>(
            ANT_DATA_CHANNEL,
            Some(ANT_SERVICE_CHANNEL),
            &valid,
            &corrupt,
        );

        let veteran_prefix = hex_literal::hex!("dc5a5c2001020304");
        let events = collect_codec_events(
            &mut AntBmsCodec::default(),
            ANT_DATA_CHANNEL,
            Some(ANT_SERVICE_CHANNEL),
            &[&veteran_prefix],
        );
        assert_eq!(events.len(), 0);
    }

    #[test]
    fn ant_status_uses_unclamped_dynamic_base_and_preserves_sentinel_soc() {
        let raw_temp_count = 8_usize; // Exceeds MAX 6 temperature storage cap.
        let raw_cell_count = 4_usize;
        let dynamic_base = (raw_temp_count + raw_cell_count) * 2;
        let mut frame = vec![0_u8; 34 + dynamic_base + 58];
        frame[0..2].copy_from_slice(&ANT_HEAD);
        frame[2] = ANT_CMD_STATUS | 0x10;
        frame[8] = u8::try_from(raw_temp_count).unwrap();
        frame[9] = u8::try_from(raw_cell_count).unwrap();
        frame[dynamic_base + 38..dynamic_base + 40].copy_from_slice(&5120_u16.to_le_bytes());
        frame[dynamic_base + 40..dynamic_base + 42].copy_from_slice(&(-12_i16).to_le_bytes());
        frame[dynamic_base + 42..dynamic_base + 44].copy_from_slice(&0xffff_u16.to_le_bytes());
        frame[dynamic_base + 44..dynamic_base + 46].copy_from_slice(&0xffff_u16.to_le_bytes());
        let crc = crc16_modbus_le_bytes(&frame[1..]);
        frame.extend_from_slice(&crc);
        frame.extend_from_slice(&ANT_TAIL);
        let parsed = parse_complete_ant_frame(&frame, frame.len()).expect("valid ANT frame");
        let snap = decode_ant_status(&parsed).expect("sentinel SOC must not drop frame");
        assert_eq!(snap.pack_voltage, Some(Voltage::from_millivolts(51_200)));
        assert_eq!(snap.soc, None);
        assert_eq!(snap.soh_percent, None);
    }
}
