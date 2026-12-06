//! Clean-room read-only JK / Jikong standalone Smart BMS BLE protocol (`JK02` 24S and 32S).
//!
//! Framing:
//! - TX command (20 bytes): `AA 55 90 EB cmd:u8 len:u8 data+zero_pad[13] sum8:u8`
//! - RX response (300 bytes): `55 AA EB 90 frame_type:u8 ... sum8:u8`
//! - Stray `AT\r\n` prefixes from the BLE UART module are stripped before reassembly.

use arrayvec::ArrayVec;
use cutout_core::{
    BatteryLevel, Capabilities, CommandKind, DeviceEvent, FirmwareInfo, GattChannel, Measured,
    MonotonicTimestamp, ReadOnlyResponse, SessionOutput, Temperature, TransportAction, Voltage,
    WriteMode, WritePayload,
};

use crate::NotificationBufferState;

use crate::gatt::{SHARED_FFE0_SERVICE_CHANNEL, SHARED_FFE1_DATA_CHANNEL};
use crate::protocols::bms::{
    MAX_STANDALONE_BMS_CELLS, StandaloneBmsSnapshot, current_from_positive_charge_milliamps,
};
use crate::protocols::{ProtocolEndpointRole, ReadOnlyProtocolCodec, source_verified, wire};
use crate::wire_crc::sum8;

/// Shared `FFE0` service UUID used by JK BMS.
pub const JIKONG_SERVICE_CHANNEL: GattChannel = SHARED_FFE0_SERVICE_CHANNEL;
/// Shared `FFE1` data characteristic UUID used by JK BMS.
pub const JIKONG_DATA_CHANNEL: GattChannel = SHARED_FFE1_DATA_CHANNEL;

const JIKONG_SUBSCRIBE_CHANNELS: [GattChannel; 1] = [JIKONG_DATA_CHANNEL];

/// Fixed JK02 response frame length in bytes.
pub const JIKONG_RX_FRAME_LEN: usize = 300;
const JIKONG_RX_HEADER: [u8; 4] = [0x55, 0xaa, 0xeb, 0x90];
const JIKONG_TX_HEADER: [u8; 4] = [0xaa, 0x55, 0x90, 0xeb];

/// Command to request cell/pack status (`0x96`).
pub const JIKONG_CMD_CELL_INFO: u8 = 0x96;
/// Command to request device info (`0x97`).
pub const JIKONG_CMD_DEVICE_INFO: u8 = 0x97;

/// Frame type for settings/configuration frames (`0x01`).
pub const JIKONG_FRAME_SETTINGS: u8 = 0x01;
/// Frame type for cell/pack status (`0x02`).
pub const JIKONG_FRAME_CELL_STATUS: u8 = 0x02;
/// Frame type for device info (`0x03`).
pub const JIKONG_FRAME_DEVICE_INFO: u8 = 0x03;

/// Explicit JK02 register layout version (`24S` for SW < 11 vs `32S` for SW >= 11).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Jk02Layout {
    /// 32S layout (`SW >= 11`, base offsets).
    #[default]
    Cells32S,
    /// 24S layout (`SW < 11`, status fields shifted by `-32`).
    Cells24S,
}

impl Jk02Layout {
    const fn field_offset(self, base_32s: usize) -> usize {
        match self {
            Self::Cells32S => base_32s,
            Self::Cells24S => base_32s.saturating_sub(32),
        }
    }

    const fn max_cells(self) -> usize {
        match self {
            Self::Cells32S => 32,
            Self::Cells24S => 24,
        }
    }
}

/// Encodes a 20-byte read-only JK02 query frame (`AA 55 90 EB cmd 00 ... sum8`).
#[must_use]
pub fn encode_jikong_read_request(cmd: u8) -> [u8; 20] {
    let mut frame = [0_u8; 20];
    frame[0] = JIKONG_TX_HEADER[0];
    frame[1] = JIKONG_TX_HEADER[1];
    frame[2] = JIKONG_TX_HEADER[2];
    frame[3] = JIKONG_TX_HEADER[3];
    frame[4] = cmd;
    frame[19] = sum8(&frame[..19]);
    frame
}

/// Validated 300-byte JK02 RX frame.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct JikongFrame {
    /// Frame type byte at offset 4 (`0x01`, `0x02`, `0x03`).
    pub frame_type: u8,
    /// Complete validated 300-byte frame.
    pub raw: [u8; JIKONG_RX_FRAME_LEN],
}

/// Reassembler error for JK02 RX frames.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum JikongFrameError {
    /// Checksum (`sum8` over first 299 bytes) did not match byte 299.
    BadChecksum,
}

/// Streaming byte-by-byte JK02 300-byte frame reassembler.
#[derive(Clone, Debug, Default)]
pub struct JikongFrameReassembler {
    buffer: ArrayVec<u8, JIKONG_RX_FRAME_LEN>,
}

impl JikongFrameReassembler {
    /// Creates an empty JK02 frame reassembler.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            buffer: ArrayVec::new_const(),
        }
    }

    /// Clears buffered partial bytes.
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

    /// Feeds one byte and returns a validated 300-byte [`JikongFrame`] when complete.
    ///
    /// # Errors
    ///
    /// Returns [`JikongFrameError::BadChecksum`] if byte 299 does not match `sum8(&raw[..299])`.
    pub fn feed_byte(&mut self, byte: u8) -> Result<Option<JikongFrame>, JikongFrameError> {
        let len = self.buffer.len();
        if len < JIKONG_RX_HEADER.len() {
            if JIKONG_RX_HEADER.get(len).copied() == Some(byte) {
                let _ = self.buffer.try_push(byte);
            } else {
                self.buffer.clear();
                if byte == JIKONG_RX_HEADER[0] {
                    let _ = self.buffer.try_push(byte);
                }
            }
            return Ok(None);
        }

        let _ = self.buffer.try_push(byte);
        if self.buffer.len() < JIKONG_RX_FRAME_LEN {
            return Ok(None);
        }

        let mut raw = [0_u8; JIKONG_RX_FRAME_LEN];
        raw.copy_from_slice(self.buffer.as_slice());
        self.buffer.clear();

        if sum8(&raw[..JIKONG_RX_FRAME_LEN - 1]) != raw[JIKONG_RX_FRAME_LEN - 1] {
            return Err(JikongFrameError::BadChecksum);
        }
        Ok(Some(JikongFrame {
            frame_type: raw[4],
            raw,
        }))
    }
}

fn parse_jk02_sw_version(frame: &JikongFrame) -> Option<(u32, Option<u32>, Option<u32>)> {
    if frame.frame_type != JIKONG_FRAME_DEVICE_INFO {
        return None;
    }
    let sw = wire::ascii_trimmed(frame.raw.get(30..38)?)?;
    let mut parts = sw
        .trim_start_matches(|c: char| !c.is_ascii_digit())
        .split('.');
    let major = parts.next()?.parse::<u32>().ok()?;
    let minor = parts
        .next()
        .and_then(|s| s.get(..s.bytes().take_while(u8::is_ascii_digit).count()))
        .and_then(|s| s.parse::<u32>().ok());
    let patch = parts
        .next()
        .and_then(|s| s.get(..s.bytes().take_while(u8::is_ascii_digit).count()))
        .and_then(|s| s.parse::<u32>().ok());
    Some((major, minor, patch))
}

/// Parsed major software version from a JK02 `0x03` device-info frame.
#[must_use]
pub fn detect_jk02_layout_from_device_info(frame: &JikongFrame) -> Option<Jk02Layout> {
    let (major, _, _) = parse_jk02_sw_version(frame)?;
    Some(if major < 11 {
        Jk02Layout::Cells24S
    } else {
        Jk02Layout::Cells32S
    })
}

/// Decodes a validated JK02 `0x02` cell-status frame into a [`StandaloneBmsSnapshot`].
#[must_use]
pub fn decode_jikong_cell_status(
    frame: &JikongFrame,
    layout: Jk02Layout,
) -> Option<StandaloneBmsSnapshot> {
    if frame.frame_type != JIKONG_FRAME_CELL_STATUS {
        return None;
    }
    let raw = &frame.raw;
    let voltage_mv = i32::try_from(wire::le_u32(raw, layout.field_offset(150))?).ok()?;
    let current_ma = wire::le_i32(raw, layout.field_offset(158))?;
    let fault_flags = match layout {
        Jk02Layout::Cells32S => u64::from(wire::le_u32(raw, 166)?),
        Jk02Layout::Cells24S => u64::from(wire::le_u16(raw, 136)?),
    };
    let balancer = *raw.get(layout.field_offset(172))? != 0;
    let soc_pct = *raw.get(layout.field_offset(173))?;
    let remaining_mah = wire::le_u32(raw, layout.field_offset(174))?;
    let design_mah = wire::le_u32(raw, layout.field_offset(178))?;
    let cycles = wire::le_u32(raw, layout.field_offset(182))?;
    let health_pct = *raw.get(layout.field_offset(190))?;
    let chg_mos = *raw.get(layout.field_offset(198))? != 0;
    let dsg_mos = *raw.get(layout.field_offset(199))? != 0;

    let mut snap = StandaloneBmsSnapshot {
        pack_voltage: Some(Voltage::from_millivolts(voltage_mv)),
        pack_current: Some(source_verified(current_from_positive_charge_milliamps(
            current_ma,
        ))),
        soc: BatteryLevel::try_from_percent(soc_pct),
        soh_percent: Some(health_pct),
        remaining_capacity_mah: Some(remaining_mah),
        design_capacity_mah: Some(design_mah),
        cycle_count: Some(cycles),
        charge_mosfet_enabled: Some(chg_mos),
        discharge_mosfet_enabled: Some(dsg_mos),
        balancer_active: Some(balancer),
        fault_flags: Some(fault_flags),
        ..StandaloneBmsSnapshot::default()
    };

    // Cell voltages start at offset 6 (u16LE mV); zero entries indicate unpopulated slots.
    for idx in 0..layout.max_cells().min(MAX_STANDALONE_BMS_CELLS) {
        let offset = 6_usize.saturating_add(idx.saturating_mul(2));
        if let Some(mv) = wire::le_u16(raw, offset) {
            snap.push_cell_slot(mv);
        }
    }
    snap.trim_trailing_empty_cell_slots();

    let temp_offsets: &[usize] = match layout {
        Jk02Layout::Cells32S => &[144, 162, 164],
        Jk02Layout::Cells24S => &[130, 132, 134],
    };
    for &offset in temp_offsets {
        if let Some(raw_dt) = wire::le_i16(raw, offset)
            && raw_dt != -2_000
        {
            let _ = snap.temperatures.try_push(Temperature::from_millicelsius(
                i32::from(raw_dt).saturating_mul(100),
            ));
        }
    }

    Some(snap)
}

/// Read-only JK / Jikong Smart BMS BLE codec.
#[derive(Clone, Debug, Default)]
pub struct JikongBmsCodec {
    initial_layout: Option<Jk02Layout>,
    layout: Option<Jk02Layout>,
    requested_device_info: bool,
    validated_frame_count: u64,
    reassembler: JikongFrameReassembler,
}

impl JikongBmsCodec {
    /// Creates a JK02 codec pre-configured for an explicit layout (`24S` or `32S`).
    #[must_use]
    pub const fn with_layout(layout: Jk02Layout) -> Self {
        Self {
            initial_layout: Some(layout),
            layout: Some(layout),
            requested_device_info: false,
            validated_frame_count: 0,
            reassembler: JikongFrameReassembler::new(),
        }
    }

    /// Returns the detected or explicitly configured JK02 register layout, if known.
    #[must_use]
    pub const fn layout(&self) -> Option<Jk02Layout> {
        self.layout
    }
}

impl ReadOnlyProtocolCodec for JikongBmsCodec {
    fn protocol_id(&self) -> &'static str {
        "jikong-bms"
    }

    fn display_name(&self) -> &'static str {
        "JK / Jikong Smart BMS (JK02)"
    }

    fn endpoint_role(&self) -> ProtocolEndpointRole {
        ProtocolEndpointRole::StandaloneBms
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities::from_supported_commands([
            CommandKind::RequestBatteryInfo,
            CommandKind::RequestFirmwareInfo,
        ])
    }

    fn subscribe_channels(&self) -> &'static [GattChannel] {
        &JIKONG_SUBSCRIBE_CHANNELS
    }

    fn reset(&mut self) {
        self.layout = self.initial_layout;
        self.requested_device_info = false;
        self.validated_frame_count = 0;
        self.reassembler.reset();
    }

    fn notification_buffer_state(&self) -> NotificationBufferState {
        self.reassembler.buffer_state()
    }

    fn silent_detection_evidence_count(&self) -> u64 {
        self.validated_frame_count
    }

    fn ingest_notification(
        &mut self,
        channel: GattChannel,
        _service: Option<GattChannel>,
        bytes: &[u8],
        monotonic_ms: MonotonicTimestamp,
        output: &mut Vec<SessionOutput>,
    ) {
        if channel != JIKONG_DATA_CHANNEL {
            return;
        }
        // Strip stray AT\r\n BLE module prefix only when starting a fresh frame.
        let payload = if self.reassembler.buffer_state() == NotificationBufferState::Empty {
            bytes.strip_prefix(b"AT\r\n").unwrap_or(bytes)
        } else {
            bytes
        };
        for &byte in payload {
            if let Ok(Some(frame)) = self.reassembler.feed_byte(byte) {
                if frame.frame_type == JIKONG_FRAME_DEVICE_INFO {
                    if let Some((major, minor, patch)) = parse_jk02_sw_version(&frame) {
                        self.validated_frame_count = self.validated_frame_count.saturating_add(1);
                        self.layout = Some(if major < 11 {
                            Jk02Layout::Cells24S
                        } else {
                            Jk02Layout::Cells32S
                        });
                        output.push(SessionOutput::Event(DeviceEvent::read_only_response(
                            ReadOnlyResponse::Firmware(FirmwareInfo {
                                firmware_major: u16::try_from(major).ok().map(Measured::reported),
                                firmware_minor: minor
                                    .and_then(|v| u16::try_from(v).ok())
                                    .map(Measured::reported),
                                firmware_patch: patch
                                    .and_then(|v| u16::try_from(v).ok())
                                    .map(Measured::reported),
                                ..FirmwareInfo::default()
                            }),
                        )));
                    }
                } else if let Some(layout) = self.layout {
                    self.validated_frame_count = self.validated_frame_count.saturating_add(1);
                    if let Some(snap) = decode_jikong_cell_status(&frame, layout) {
                        snap.emit_events(monotonic_ms, output);
                    }
                } else {
                    if frame.frame_type == JIKONG_FRAME_CELL_STATUS
                        || frame.frame_type == JIKONG_FRAME_SETTINGS
                    {
                        self.validated_frame_count = self.validated_frame_count.saturating_add(1);
                    }
                    if !self.requested_device_info {
                        self.requested_device_info = true;
                        let req = encode_jikong_read_request(JIKONG_CMD_DEVICE_INFO);
                        if let Ok(req_bytes) = WritePayload::try_from_slice(&req) {
                            output.push(SessionOutput::Transport(TransportAction::Write {
                                channel: JIKONG_DATA_CHANNEL,
                                mode: WriteMode::WithoutResponse,
                                bytes: req_bytes,
                            }));
                        }
                    }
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
            CommandKind::RequestFirmwareInfo => {
                self.requested_device_info = true;
                &[JIKONG_CMD_DEVICE_INFO]
            }
            CommandKind::RequestBatteryInfo if self.layout.is_none() => {
                self.requested_device_info = true;
                &[JIKONG_CMD_DEVICE_INFO, JIKONG_CMD_CELL_INFO]
            }
            CommandKind::RequestBatteryInfo => &[JIKONG_CMD_CELL_INFO],
            _ => &[],
        };
        for &cmd in cmds {
            let req = encode_jikong_read_request(cmd);
            if let Ok(bytes) = WritePayload::try_from_slice(&req) {
                output.push(SessionOutput::Transport(TransportAction::Write {
                    channel: JIKONG_DATA_CHANNEL,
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
    use crate::test_support::collect_codec_events;

    fn sample_jk02_32s_status_frame() -> [u8; JIKONG_RX_FRAME_LEN] {
        let mut frame = [0_u8; JIKONG_RX_FRAME_LEN];
        frame[0..4].copy_from_slice(&JIKONG_RX_HEADER);
        frame[4] = JIKONG_FRAME_CELL_STATUS;
        for i in 0..20_usize {
            let mv = 3710_u16 + u16::try_from(i).unwrap();
            frame[6 + i * 2..8 + i * 2].copy_from_slice(&mv.to_le_bytes());
        }
        frame[144..146].copy_from_slice(&310_i16.to_le_bytes()); // 31.0 C MOS
        frame[150..154].copy_from_slice(&74_400_u32.to_le_bytes()); // 74.4 V
        frame[158..162].copy_from_slice(&(-8_500_i32).to_le_bytes()); // -8.5 A
        frame[162..164].copy_from_slice(&265_i16.to_le_bytes()); // 26.5 C T1
        frame[164..166].copy_from_slice(&(-2_000_i16).to_le_bytes()); // absent T2 sentinel
        frame[172] = 1;
        frame[173] = 88;
        frame[190] = 99;
        frame[198] = 1;
        frame[199] = 1;
        frame[299] = sum8(&frame[..299]);
        frame
    }

    fn sample_jk02_device_info_frame(sw: &[u8]) -> [u8; JIKONG_RX_FRAME_LEN] {
        let mut frame = [0_u8; JIKONG_RX_FRAME_LEN];
        frame[0..4].copy_from_slice(&JIKONG_RX_HEADER);
        frame[4] = JIKONG_FRAME_DEVICE_INFO;
        let len = sw.len().min(8);
        frame[30..30 + len].copy_from_slice(&sw[..len]);
        frame[299] = sum8(&frame[..299]);
        frame
    }

    #[test]
    fn jikong_300_byte_frame_passes_15_chunk_streaming_matrix_and_at_prefix() {
        let info = sample_jk02_device_info_frame(b"V11.24");
        let valid = sample_jk02_32s_status_frame();
        let mut corrupt = valid;
        corrupt[299] ^= 0xff;
        let whole = collect_codec_events(
            &mut JikongBmsCodec::with_layout(Jk02Layout::Cells32S),
            JIKONG_DATA_CHANNEL,
            Some(JIKONG_SERVICE_CHANNEL),
            &[&valid],
        );
        assert_ne!(whole.len(), 0);
        let chunks: Vec<&[u8]> = valid.chunks(20).collect();
        let chunked = collect_codec_events(
            &mut JikongBmsCodec::with_layout(Jk02Layout::Cells32S),
            JIKONG_DATA_CHANNEL,
            Some(JIKONG_SERVICE_CHANNEL),
            &chunks,
        );
        assert_eq!(chunked, whole);

        let mut noisy = vec![0xff, 0x00, 0x13];
        noisy.extend_from_slice(&corrupt);
        noisy.extend_from_slice(&valid);
        let recovered = collect_codec_events(
            &mut JikongBmsCodec::with_layout(Jk02Layout::Cells32S),
            JIKONG_DATA_CHANNEL,
            Some(JIKONG_SERVICE_CHANNEL),
            &[&noisy],
        );
        assert_eq!(recovered, whole);

        // Fresh default codec learns layout + firmware from 0x03 device info before decoding status.
        let mut fresh = JikongBmsCodec::default();
        let mut pre_out = Vec::new();
        fresh.ingest_notification(
            JIKONG_DATA_CHANNEL,
            Some(JIKONG_SERVICE_CHANNEL),
            &valid,
            MonotonicTimestamp::new(5),
            &mut pre_out,
        );
        assert_eq!(fresh.layout(), None);
        assert!(matches!(
            pre_out.first(),
            Some(SessionOutput::Transport(TransportAction::Write { .. }))
        ));

        let mut info_with_at = b"AT\r\n".to_vec();
        info_with_at.extend_from_slice(&info);
        let mut out = Vec::new();
        fresh.ingest_notification(
            JIKONG_DATA_CHANNEL,
            Some(JIKONG_SERVICE_CHANNEL),
            &info_with_at,
            MonotonicTimestamp::new(10),
            &mut out,
        );
        assert_eq!(fresh.layout(), Some(Jk02Layout::Cells32S));
        assert!(matches!(
            out.first(),
            Some(SessionOutput::Event(DeviceEvent::ReadOnlyResponse(
                ReadOnlyResponse::Firmware(fw)
            ))) if fw.firmware_major.map(|v| v.value) == Some(11)
                && fw.firmware_minor.map(|v| v.value) == Some(24)
        ));

        out.clear();
        let (head, tail) = valid.split_at(100);
        fresh.ingest_notification(
            JIKONG_DATA_CHANNEL,
            Some(JIKONG_SERVICE_CHANNEL),
            head,
            MonotonicTimestamp::new(15),
            &mut out,
        );
        fresh.ingest_notification(
            JIKONG_DATA_CHANNEL,
            Some(JIKONG_SERVICE_CHANNEL),
            tail,
            MonotonicTimestamp::new(20),
            &mut out,
        );
        assert_ne!(out.len(), 0);
    }

    #[test]
    fn jikong_rejects_begode_55aa_frames_on_shared_ffe1() {
        let mut begode = [0_u8; 24];
        begode[0] = 0x55;
        begode[1] = 0xaa;
        begode[20..24].copy_from_slice(&[0x5a, 0x5a, 0x5a, 0x5a]);
        let events = collect_codec_events(
            &mut JikongBmsCodec::default(),
            JIKONG_DATA_CHANNEL,
            Some(JIKONG_SERVICE_CHANNEL),
            &[&begode],
        );
        assert_eq!(events.len(), 0);
    }

    #[test]
    fn jikong_reset_clears_learned_layout() {
        let info = sample_jk02_device_info_frame(b"V11.24");
        let mut learned = JikongBmsCodec::default();
        let mut out = Vec::new();
        learned.ingest_notification(
            JIKONG_DATA_CHANNEL,
            Some(JIKONG_SERVICE_CHANNEL),
            &info,
            MonotonicTimestamp::new(5),
            &mut out,
        );
        assert_eq!(learned.layout(), Some(Jk02Layout::Cells32S));
        learned.reset();
        assert_eq!(learned.layout(), None);

        let mut configured = JikongBmsCodec::with_layout(Jk02Layout::Cells24S);
        configured.reset();
        assert_eq!(configured.layout(), Some(Jk02Layout::Cells24S));
    }

    #[test]
    fn jikong_at_prefix_mid_frame_is_preserved_in_reassembly() {
        let info = sample_jk02_device_info_frame(b"V11.24");
        let mut valid = sample_jk02_32s_status_frame();
        // Embed literal "AT\r\n" inside payload and split chunk directly at that boundary.
        valid[100..104].copy_from_slice(b"AT\r\n");
        valid[299] = sum8(&valid[..299]);

        let mut codec = JikongBmsCodec::with_layout(Jk02Layout::Cells32S);
        let mut out = Vec::new();
        codec.ingest_notification(
            JIKONG_DATA_CHANNEL,
            Some(JIKONG_SERVICE_CHANNEL),
            &info,
            MonotonicTimestamp::new(5),
            &mut out,
        );
        out.clear();
        codec.ingest_notification(
            JIKONG_DATA_CHANNEL,
            Some(JIKONG_SERVICE_CHANNEL),
            &valid[..100],
            MonotonicTimestamp::new(10),
            &mut out,
        );
        codec.ingest_notification(
            JIKONG_DATA_CHANNEL,
            Some(JIKONG_SERVICE_CHANNEL),
            &valid[100..],
            MonotonicTimestamp::new(15),
            &mut out,
        );
        assert_ne!(out.len(), 0);
    }

    #[test]
    fn jikong_24s_layout_keeps_mos_temp_134_disjoint_from_alarms_136() {
        let mut raw = [0_u8; JIKONG_RX_FRAME_LEN];
        raw[0..4].copy_from_slice(&JIKONG_RX_HEADER);
        raw[4] = JIKONG_FRAME_CELL_STATUS;
        raw[118..122].copy_from_slice(&50_400_u32.to_le_bytes()); // 150 - 32
        raw[126..130].copy_from_slice(&(-4_000_i32).to_le_bytes()); // 158 - 32
        raw[130..132].copy_from_slice(&240_i16.to_le_bytes()); // 24.0 C T1
        raw[132..134].copy_from_slice(&250_i16.to_le_bytes()); // 25.0 C T2
        raw[134..136].copy_from_slice(&310_i16.to_le_bytes()); // 31.0 C MOS (must not set faults)
        raw[136..138].copy_from_slice(&0x0402_u16.to_le_bytes()); // u16 alarms at 136..138
        raw[299] = sum8(&raw[..299]);
        let frame = JikongFrame {
            frame_type: JIKONG_FRAME_CELL_STATUS,
            raw,
        };
        let snap = decode_jikong_cell_status(&frame, Jk02Layout::Cells24S)
            .expect("decode 24S cell status");
        assert_eq!(snap.fault_flags, Some(0x0402));
        assert_eq!(
            snap.temperatures
                .iter()
                .map(|t| t.as_millicelsius())
                .collect::<Vec<_>>(),
            vec![24_000, 25_000, 31_000]
        );
    }
}
