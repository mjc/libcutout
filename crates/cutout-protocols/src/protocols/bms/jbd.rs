//! Clean-room read-only JBD / Jiabaida / Xiaoxiang / LLT Smart BMS BLE protocol.
//!
//! Framing:
//! - Request: `DD A5 cmd:u8 len:u8 data[len] checksum:u16BE 77`
//! - Response: `DD cmd:u8 status:u8 len:u8 data[len] checksum:u16BE 77`
//! - Checksum: two's-complement 16-bit sum over `[cmd, len, data..]` (request) or
//!   `[status, len, data..]` (response).

use arrayvec::ArrayVec;
use cutout_core::{
    BatteryLevel, Capabilities, CommandKind, GattChannel, MonotonicTimestamp, SessionOutput,
    Temperature, TransportAction, Voltage, WriteMode, WritePayload,
};

use crate::NotificationBufferState;

use crate::gatt::bluetooth_base_uuid;
use crate::protocols::bms::{
    MAX_STANDALONE_BMS_CELLS, MAX_STANDALONE_BMS_TEMPERATURES, StandaloneBmsSnapshot,
    current_from_positive_charge_milliamps,
};
use crate::protocols::{ProtocolEndpointRole, ReadOnlyProtocolCodec, source_verified, wire};
use crate::wire_crc::twos_complement_sum16;

/// JBD BMS BLE service UUID (`0000ff00-0000-1000-8000-00805f9b34fb`).
pub const JBD_SERVICE_CHANNEL: GattChannel = bluetooth_base_uuid(0xff00);

/// JBD BMS notify characteristic UUID (`0000ff01-0000-1000-8000-00805f9b34fb`).
pub const JBD_NOTIFY_CHANNEL: GattChannel = bluetooth_base_uuid(0xff01);

/// JBD BMS write characteristic UUID (`0000ff02-0000-1000-8000-00805f9b34fb`).
pub const JBD_WRITE_CHANNEL: GattChannel = bluetooth_base_uuid(0xff02);

const JBD_SUBSCRIBE_CHANNELS: [GattChannel; 1] = [JBD_NOTIFY_CHANNEL];

/// Maximum JBD response frame length (`7 + 255 = 262` bytes).
pub const JBD_MAX_FRAME_LEN: usize = 262;
const JBD_MIN_FRAME_LEN: usize = 7;
const JBD_HEAD: u8 = 0xdd;
const JBD_TAIL: u8 = 0x77;

/// Read basic pack telemetry (`0x03`).
pub const JBD_CMD_BASIC_INFO: u8 = 0x03;
/// Read per-cell voltages (`0x04`).
pub const JBD_CMD_CELL_VOLTAGES: u8 = 0x04;
/// Read hardware version string (`0x05`).
pub const JBD_CMD_HARDWARE_VERSION: u8 = 0x05;

/// Encodes a read-only JBD query frame (`DD A5 cmd 00 checksumBE 77`).
#[must_use]
pub fn encode_jbd_read_request(cmd: u8) -> [u8; 7] {
    let crc = twos_complement_sum16(&[cmd, 0x00]).to_be_bytes();
    [JBD_HEAD, 0xa5, cmd, 0x00, crc[0], crc[1], JBD_TAIL]
}

/// Validated JBD response frame.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct JbdFrame {
    /// Command code echoed by the BMS (`0x03`, `0x04`, `0x05`).
    pub command: u8,
    /// Status byte (`0x00` means OK; bit 7 indicates error).
    pub status: u8,
    /// Validated payload bytes.
    pub payload: ArrayVec<u8, 255>,
}

/// Reassembler error for JBD wire frames.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum JbdFrameError {
    /// Frame tail was not `0x77` or checksum did not match.
    InvalidFrame,
}

/// Streaming byte-by-byte JBD response frame reassembler.
#[derive(Clone, Debug, Default)]
pub struct JbdFrameReassembler {
    buffer: ArrayVec<u8, JBD_MAX_FRAME_LEN>,
}

impl JbdFrameReassembler {
    /// Resets any partially buffered frame bytes.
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

    /// Feeds one byte and returns a complete validated frame or a recoverable error.
    ///
    /// # Errors
    ///
    /// Returns [`JbdFrameError::InvalidFrame`] if a completed frame fails tail or checksum validation.
    pub fn feed_byte(&mut self, byte: u8) -> Result<Option<JbdFrame>, JbdFrameError> {
        if self.buffer.is_empty() {
            if byte == JBD_HEAD {
                let _ = self.buffer.try_push(byte);
            }
            return Ok(None);
        }

        if self.buffer.len() == 1 {
            if byte == JBD_CMD_BASIC_INFO
                || byte == JBD_CMD_CELL_VOLTAGES
                || byte == JBD_CMD_HARDWARE_VERSION
            {
                let _ = self.buffer.try_push(byte);
            } else {
                self.buffer.clear();
                if byte == JBD_HEAD {
                    let _ = self.buffer.try_push(byte);
                }
            }
            return Ok(None);
        }

        if self.buffer.len() == 2 {
            if byte == 0x00 || byte == 0x80 {
                let _ = self.buffer.try_push(byte);
            } else {
                self.buffer.clear();
                if byte == JBD_HEAD {
                    let _ = self.buffer.try_push(byte);
                }
            }
            return Ok(None);
        }

        let _ = self.buffer.try_push(byte);

        let Some(&payload_len_byte) = self.buffer.get(3) else {
            return Ok(None);
        };
        let expected_len = JBD_MIN_FRAME_LEN.saturating_add(usize::from(payload_len_byte));
        if self.buffer.len() < expected_len {
            return Ok(None);
        }

        let result = parse_complete_jbd_frame(self.buffer.as_slice(), expected_len);
        self.buffer.clear();
        match result {
            Some(frame) => Ok(Some(frame)),
            None => Err(JbdFrameError::InvalidFrame),
        }
    }
}

fn parse_complete_jbd_frame(bytes: &[u8], expected_len: usize) -> Option<JbdFrame> {
    if bytes.len() != expected_len || expected_len < JBD_MIN_FRAME_LEN {
        return None;
    }
    if bytes.first().copied() != Some(JBD_HEAD) || bytes.last().copied() != Some(JBD_TAIL) {
        return None;
    }
    let command = *bytes.get(1)?;
    let status = *bytes.get(2)?;
    let payload_len = usize::from(*bytes.get(3)?);
    let payload_end = 4_usize.checked_add(payload_len)?;
    let crc_bytes = bytes.get(2..payload_end)?;
    let expected_crc = wire::be_u16(bytes, payload_end)?;
    if twos_complement_sum16(crc_bytes) != expected_crc {
        return None;
    }
    let mut payload = ArrayVec::new();
    payload
        .try_extend_from_slice(bytes.get(4..payload_end)?)
        .ok()?;
    Some(JbdFrame {
        command,
        status,
        payload,
    })
}

/// Decodes a validated JBD `0x03` basic-info frame into a [`StandaloneBmsSnapshot`].
#[must_use]
pub fn decode_jbd_basic_info(frame: &JbdFrame) -> Option<StandaloneBmsSnapshot> {
    if frame.command != JBD_CMD_BASIC_INFO || frame.status != 0x00 || frame.payload.len() < 23 {
        return None;
    }
    let p = frame.payload.as_slice();
    let voltage_mv = i32::from(wire::be_u16(p, 0)?).saturating_mul(10);
    let current_ma = i32::from(wire::be_i16(p, 2)?).saturating_mul(10);
    let remaining_mah = u32::from(wire::be_u16(p, 4)?).saturating_mul(10);
    let design_mah = u32::from(wire::be_u16(p, 6)?).saturating_mul(10);
    let cycles = u32::from(wire::be_u16(p, 8)?);
    let balancer_low = wire::be_u16(p, 12)?;
    let balancer_high = wire::be_u16(p, 14)?;
    let problem_code = u64::from(wire::be_u16(p, 16)?);
    let soc_pct = *p.get(19)?;
    let mosfet_byte = *p.get(20)?;
    let temp_count = usize::from(*p.get(22)?).min(MAX_STANDALONE_BMS_TEMPERATURES);

    let mut snapshot = StandaloneBmsSnapshot {
        reported_series_cells: super::reported_series(usize::from(*p.get(21)?)),
        pack_voltage: Some(Voltage::from_millivolts(voltage_mv)),
        pack_current: Some(source_verified(current_from_positive_charge_milliamps(
            current_ma,
        ))),
        soc: BatteryLevel::try_from_percent(soc_pct),
        remaining_capacity_mah: Some(remaining_mah),
        design_capacity_mah: Some(design_mah),
        cycle_count: Some(cycles),
        charge_mosfet_enabled: Some(mosfet_byte & 0x01 != 0),
        discharge_mosfet_enabled: Some(mosfet_byte & 0x02 != 0),
        balancer_active: Some((balancer_low | balancer_high) != 0),
        fault_flags: Some(problem_code),
        ..StandaloneBmsSnapshot::default()
    };

    for idx in 0..temp_count {
        let offset = 23_usize.saturating_add(idx.saturating_mul(2));
        if let Some(raw_dk) = wire::be_u16(p, offset) {
            let millicelsius = (i32::from(raw_dk) - 2_731).saturating_mul(100);
            let _ = snapshot
                .temperatures
                .try_push(Temperature::from_millicelsius(millicelsius));
        }
    }

    Some(snapshot)
}

/// Decodes a validated JBD `0x04` cell-voltages frame into a [`StandaloneBmsSnapshot`].
#[must_use]
pub fn decode_jbd_cell_voltages(frame: &JbdFrame) -> Option<StandaloneBmsSnapshot> {
    if frame.command != JBD_CMD_CELL_VOLTAGES || frame.status != 0x00 || frame.payload.len() < 2 {
        return None;
    }
    let cell_count = (frame.payload.len() / 2).min(MAX_STANDALONE_BMS_CELLS);
    let mut snapshot = StandaloneBmsSnapshot::default();
    for idx in 0..cell_count {
        if let Some(mv) = wire::be_u16(frame.payload.as_slice(), idx.saturating_mul(2)) {
            snapshot.push_cell_slot(mv);
        }
    }
    snapshot.trim_trailing_empty_cell_slots();
    Some(snapshot)
}

/// Read-only JBD Smart BMS BLE codec.
#[derive(Clone, Debug, Default)]
pub struct JbdBmsCodec {
    reassembler: JbdFrameReassembler,
}

impl ReadOnlyProtocolCodec for JbdBmsCodec {
    fn protocol_id(&self) -> &'static str {
        "jbd-bms"
    }

    fn display_name(&self) -> &'static str {
        "JBD / Xiaoxiang Smart BMS"
    }

    fn endpoint_role(&self) -> ProtocolEndpointRole {
        ProtocolEndpointRole::StandaloneBms
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities::from_supported_commands([CommandKind::RequestBatteryInfo])
    }

    fn subscribe_channels(&self) -> &'static [GattChannel] {
        &JBD_SUBSCRIBE_CHANNELS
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
        if channel != JBD_NOTIFY_CHANNEL {
            return;
        }
        for &byte in bytes {
            if let Ok(Some(frame)) = self.reassembler.feed_byte(byte) {
                let snapshot = match frame.command {
                    JBD_CMD_BASIC_INFO => decode_jbd_basic_info(&frame),
                    JBD_CMD_CELL_VOLTAGES => decode_jbd_cell_voltages(&frame),
                    _ => None,
                };
                if let Some(snapshot) = snapshot {
                    snapshot.emit_events(monotonic_ms, output);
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
        let cmds: &[u8] = match kind {
            CommandKind::RequestBatteryInfo => &[JBD_CMD_BASIC_INFO, JBD_CMD_CELL_VOLTAGES],
            _ => &[],
        };
        for &cmd in cmds {
            let raw = encode_jbd_read_request(cmd);
            if let Ok(bytes) = WritePayload::try_from_slice(&raw) {
                output.push(SessionOutput::Transport(TransportAction::Write {
                    channel: JBD_WRITE_CHANNEL,
                    mode: WriteMode::WithoutResponse,
                    bytes,
                }));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::assert_streaming_codec_matrix;

    fn build_jbd_response(cmd: u8, status: u8, payload: &[u8]) -> Vec<u8> {
        let mut frame = vec![JBD_HEAD, cmd, status, u8::try_from(payload.len()).unwrap()];
        frame.extend_from_slice(payload);
        let crc = twos_complement_sum16(&frame[2..]).to_be_bytes();
        frame.extend_from_slice(&crc);
        frame.push(JBD_TAIL);
        frame
    }

    fn sample_basic_info_frame() -> Vec<u8> {
        // 50.40 V (5040 = 0x13B0), -12.34 A (-1234 = 0xFB2E), 10.00 Ah, 15.00 Ah, 42 cycles,
        // date 0, balancer 0x0001_0000, problem 0, sw 0x24, soc 85%, mosfet 0x03, 14 cells, 2 temps (25.0C, 27.5C).
        let mut payload = vec![0_u8; 27];
        payload[0..2].copy_from_slice(&5040_u16.to_be_bytes());
        payload[2..4].copy_from_slice(&(-1234_i16).to_be_bytes());
        payload[4..6].copy_from_slice(&1000_u16.to_be_bytes());
        payload[6..8].copy_from_slice(&1500_u16.to_be_bytes());
        payload[8..10].copy_from_slice(&42_u16.to_be_bytes());
        payload[12..14].copy_from_slice(&1_u16.to_be_bytes());
        payload[19] = 85;
        payload[20] = 0x03;
        payload[21] = 14;
        payload[22] = 2;
        payload[23..25].copy_from_slice(&2981_u16.to_be_bytes()); // 25.0 C
        payload[25..27].copy_from_slice(&3006_u16.to_be_bytes()); // 27.5 C
        build_jbd_response(JBD_CMD_BASIC_INFO, 0x00, &payload)
    }

    #[test]
    fn encodes_exact_read_only_requests() {
        assert_eq!(
            encode_jbd_read_request(JBD_CMD_BASIC_INFO),
            hex_literal::hex!("dda50300fffd77")
        );
        assert_eq!(
            encode_jbd_read_request(JBD_CMD_CELL_VOLTAGES),
            hex_literal::hex!("dda50400fffc77")
        );
        assert_eq!(
            encode_jbd_read_request(JBD_CMD_HARDWARE_VERSION),
            hex_literal::hex!("dda50500fffb77")
        );
    }

    #[test]
    fn jbd_basic_info_and_cells_pass_full_streaming_matrix() {
        let valid = sample_basic_info_frame();
        let mut corrupt = valid.clone();
        let last_crc = corrupt.len() - 2;
        corrupt[last_crc] ^= 0xff;
        assert_streaming_codec_matrix::<JbdBmsCodec>(
            JBD_NOTIFY_CHANNEL,
            Some(JBD_SERVICE_CHANNEL),
            &valid,
            &corrupt,
        );

        let mut cells_payload = Vec::new();
        for mv in [
            3600_u16, 3605, 3610, 3615, 3620, 3625, 3630, 3635, 3640, 3645, 3650, 3655,
        ] {
            cells_payload.extend_from_slice(&mv.to_be_bytes());
        }
        let cells_frame = build_jbd_response(JBD_CMD_CELL_VOLTAGES, 0x00, &cells_payload);
        let mut bad_cells = cells_frame.clone();
        bad_cells.pop();
        bad_cells.push(0x00);
        assert_streaming_codec_matrix::<JbdBmsCodec>(
            JBD_NOTIFY_CHANNEL,
            Some(JBD_SERVICE_CHANNEL),
            &cells_frame,
            &bad_cells,
        );
    }

    #[test]
    fn jbd_rejects_error_status_and_decodes_exact_values() {
        let err_frame = build_jbd_response(JBD_CMD_BASIC_INFO, 0x80, &[0_u8; 23]);
        let mut reassembler = JbdFrameReassembler::default();
        let mut parsed = None;
        for b in err_frame {
            if let Ok(Some(f)) = reassembler.feed_byte(b) {
                parsed = Some(f);
            }
        }
        let frame = parsed.expect("error frame parses syntactically");
        assert!(decode_jbd_basic_info(&frame).is_none());

        let valid = sample_basic_info_frame();
        let mut parsed_ok = None;
        for b in valid {
            if let Ok(Some(f)) = reassembler.feed_byte(b) {
                parsed_ok = Some(f);
            }
        }
        let mut frame = parsed_ok.unwrap();
        let snap = decode_jbd_basic_info(&frame).unwrap();
        assert_eq!(
            snap.reported_series_cells,
            Some(cutout_core::SeriesCount::new(14))
        );
        for invalid in [0, 255] {
            frame.payload[21] = invalid;
            assert_eq!(
                decode_jbd_basic_info(&frame).unwrap().reported_series_cells,
                None
            );
        }
        assert_eq!(snap.pack_voltage, Some(Voltage::from_millivolts(50_400)));
        assert_eq!(snap.soc, BatteryLevel::try_from_percent(85));
        assert_eq!(snap.temperatures.len(), 2);
        assert_eq!(snap.temperatures[0], Temperature::from_millicelsius(25_000));
        assert_eq!(snap.temperatures[1], Temperature::from_millicelsius(27_500));
        assert_eq!(snap.charge_mosfet_enabled, Some(true));
        assert_eq!(snap.discharge_mosfet_enabled, Some(true));
        assert_eq!(snap.balancer_active, Some(true));
    }
}
