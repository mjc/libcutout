//! Clean-room read-only Greenway standalone Smart BMS BLE protocol.
//!
//! Greenway BMS units appear in Talaria and ebike battery packs. Recognizing a
//! Greenway BMS establishes standalone BMS identity ONLY — never a vehicle model
//! or `VehicleKind`.
//!
//! Framing:
//! - Request (6 bytes): `46 16 01 reg:u8 len:u8 sum8:u8`
//! - Response (`len + 6` bytes): `47 16 01 reg:u8 len:u8 data[len] sum8:u8`

use arrayvec::ArrayVec;
use cutout_core::{
    BatteryLevel, Capabilities, CommandKind, GattChannel, MonotonicTimestamp, SessionOutput,
    Temperature, TransportAction, Voltage, WriteMode, WritePayload,
};

use crate::NotificationBufferState;

use crate::gatt::{SHARED_FFF0_SERVICE_CHANNEL, SHARED_FFF1_DATA_CHANNEL};
use crate::protocols::bms::{StandaloneBmsSnapshot, current_from_positive_charge_milliamps};
use crate::protocols::{ProtocolEndpointRole, ReadOnlyProtocolCodec, source_verified, wire};
use crate::wire_crc::sum8;

/// Shared `FFF0` service UUID used by Greenway BMS (also shared with Daly BMS).
pub const GREENWAY_SERVICE_CHANNEL: GattChannel = SHARED_FFF0_SERVICE_CHANNEL;

/// Shared `FFF1` bidirectional characteristic UUID used by Greenway BMS.
pub const GREENWAY_DATA_CHANNEL: GattChannel = SHARED_FFF1_DATA_CHANNEL;

const GREENWAY_SUBSCRIBE_CHANNELS: [GattChannel; 1] = [GREENWAY_DATA_CHANNEL];
const GREENWAY_CMD_HEAD: [u8; 3] = [0x46, 0x16, 0x01];
const GREENWAY_RSP_HEAD: [u8; 3] = [0x47, 0x16, 0x01];
const GREENWAY_MIN_LEN: usize = 6;
const GREENWAY_MAX_LEN: usize = 261;

/// Greenway temperature register (`0x08`).
pub const GREENWAY_REG_TEMP: u8 = 0x08;
/// Greenway pack voltage register in millivolts (`0x09`).
pub const GREENWAY_REG_VOLTAGE: u8 = 0x09;
/// Greenway pack current register in milliamps (`0x0A`).
pub const GREENWAY_REG_CURRENT: u8 = 0x0a;
/// Greenway SOC % register (`0x0D`).
pub const GREENWAY_REG_SOC: u8 = 0x0d;
/// Greenway SOH % register (`0x0E`).
pub const GREENWAY_REG_SOH: u8 = 0x0e;
/// Greenway remaining capacity register in mAh (`0x0F`).
pub const GREENWAY_REG_CYCLE_CHARGE: u8 = 0x0f;
/// Greenway cycle count register (`0x17`).
pub const GREENWAY_REG_CYCLES: u8 = 0x17;
/// Greenway design capacity register in mAh (`0x18`).
pub const GREENWAY_REG_DESIGN_CAP: u8 = 0x18;
/// Greenway manufacturer string register (`0x20`).
pub const GREENWAY_REG_MANUFACTURER: u8 = 0x20;
/// Greenway cell voltages page 1 (`0x24`, 16 cells u16LE mV).
pub const GREENWAY_REG_CELLS_1: u8 = 0x24;
/// Greenway cell voltages page 2 (`0x25`, 16 cells u16LE mV).
pub const GREENWAY_REG_CELLS_2: u8 = 0x25;

/// Encodes a 6-byte Greenway read request (`46 16 01 reg len sum8`).
#[must_use]
pub fn encode_greenway_read_request(reg: u8, len: u8) -> [u8; 6] {
    let body = [
        GREENWAY_CMD_HEAD[0],
        GREENWAY_CMD_HEAD[1],
        GREENWAY_CMD_HEAD[2],
        reg,
        len,
    ];
    [body[0], body[1], body[2], body[3], body[4], sum8(&body)]
}

/// Validated Greenway response frame.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GreenwayFrame {
    /// Register address echoed at offset 3.
    pub register: u8,
    /// Validated payload bytes.
    pub payload: ArrayVec<u8, 255>,
}

/// Reassembler error for Greenway wire frames.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GreenwayFrameError {
    /// Wrapping `sum8` checksum mismatch.
    BadChecksum,
}

/// Streaming byte-by-byte Greenway response reassembler.
#[derive(Clone, Debug, Default)]
pub struct GreenwayFrameReassembler {
    buffer: ArrayVec<u8, GREENWAY_MAX_LEN>,
}

impl GreenwayFrameReassembler {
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

    /// Feeds one byte and returns a validated [`GreenwayFrame`] when complete.
    ///
    /// # Errors
    ///
    /// Returns [`GreenwayFrameError::BadChecksum`] if the trailing `sum8` byte does not match.
    pub fn feed_byte(&mut self, byte: u8) -> Result<Option<GreenwayFrame>, GreenwayFrameError> {
        let len = self.buffer.len();
        if len < GREENWAY_RSP_HEAD.len() {
            if GREENWAY_RSP_HEAD.get(len).copied() == Some(byte) {
                let _ = self.buffer.try_push(byte);
            } else {
                self.buffer.clear();
                if byte == GREENWAY_RSP_HEAD[0] {
                    let _ = self.buffer.try_push(byte);
                }
            }
            return Ok(None);
        }

        let _ = self.buffer.try_push(byte);
        let Some(&payload_len) = self.buffer.get(4) else {
            return Ok(None);
        };
        let expected_len = GREENWAY_MIN_LEN.saturating_add(usize::from(payload_len));
        if self.buffer.len() < expected_len {
            return Ok(None);
        }

        let parsed = parse_complete_greenway_frame(self.buffer.as_slice(), expected_len);
        self.buffer.clear();
        match parsed {
            Some(frame) => Ok(Some(frame)),
            None => Err(GreenwayFrameError::BadChecksum),
        }
    }
}

fn parse_complete_greenway_frame(bytes: &[u8], expected_len: usize) -> Option<GreenwayFrame> {
    if bytes.len() != expected_len || expected_len < GREENWAY_MIN_LEN {
        return None;
    }
    let last_idx = expected_len.checked_sub(1)?;
    if sum8(bytes.get(..last_idx)?) != *bytes.get(last_idx)? {
        return None;
    }
    let register = *bytes.get(3)?;
    let mut payload = ArrayVec::new();
    payload
        .try_extend_from_slice(bytes.get(5..last_idx)?)
        .ok()?;
    Some(GreenwayFrame { register, payload })
}

/// Decodes a validated Greenway register frame into a [`StandaloneBmsSnapshot`].
#[must_use]
pub fn decode_greenway_frame(frame: &GreenwayFrame) -> Option<StandaloneBmsSnapshot> {
    let p = frame.payload.as_slice();
    let mut snap = StandaloneBmsSnapshot::default();
    match frame.register {
        GREENWAY_REG_VOLTAGE => {
            let mv = i32::try_from(wire::le_u32(p, 0)?).ok()?;
            snap.pack_voltage = Some(Voltage::from_millivolts(mv));
        }
        GREENWAY_REG_CURRENT => {
            let ma = wire::le_i32(p, 0)?;
            snap.pack_current = Some(source_verified(current_from_positive_charge_milliamps(ma)));
        }
        GREENWAY_REG_SOC => {
            let pct = u8::try_from(wire::le_u32(p, 0)?).ok()?;
            snap.soc = BatteryLevel::try_from_percent(pct);
        }
        GREENWAY_REG_SOH => {
            snap.soh_percent = u8::try_from(wire::le_u32(p, 0)?).ok();
        }
        GREENWAY_REG_CYCLE_CHARGE => {
            snap.remaining_capacity_mah = wire::le_u32(p, 0);
        }
        GREENWAY_REG_CYCLES => {
            snap.cycle_count = wire::le_u32(p, 0);
        }
        GREENWAY_REG_DESIGN_CAP => {
            snap.design_capacity_mah = wire::le_u32(p, 0);
        }
        GREENWAY_REG_TEMP => {
            for &raw_c in p.iter().take(7) {
                let c = i8::from_be_bytes([raw_c]);
                let _ = snap.temperatures.try_push(Temperature::from_millicelsius(
                    i32::from(c).saturating_mul(1_000),
                ));
            }
        }
        GREENWAY_REG_CELLS_1 | GREENWAY_REG_CELLS_2 => {
            if frame.register == GREENWAY_REG_CELLS_2 {
                snap.cell_voltage_offset = 16;
            }
            for idx in 0..(p.len() / 2).min(16) {
                if let Some(mv) = wire::le_u16(p, idx.saturating_mul(2)) {
                    snap.push_cell_slot(mv);
                }
            }
            snap.trim_trailing_empty_cell_slots();
        }
        _ => return None,
    }
    snap.raw_page_selector = frame.register;
    snap.has_any_measurement().then_some(snap)
}

/// Read-only Greenway Smart BMS BLE codec.
#[derive(Clone, Debug, Default)]
pub struct GreenwayBmsCodec {
    reassembler: GreenwayFrameReassembler,
}

impl ReadOnlyProtocolCodec for GreenwayBmsCodec {
    fn protocol_id(&self) -> &'static str {
        "greenway-bms"
    }

    fn display_name(&self) -> &'static str {
        "Greenway Smart BMS"
    }

    fn endpoint_role(&self) -> ProtocolEndpointRole {
        ProtocolEndpointRole::StandaloneBms
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities::from_supported_commands([CommandKind::RequestBatteryInfo])
    }

    fn subscribe_channels(&self) -> &'static [GattChannel] {
        &GREENWAY_SUBSCRIBE_CHANNELS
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
        if channel != GREENWAY_DATA_CHANNEL {
            return;
        }
        for &byte in bytes {
            if let Ok(Some(frame)) = self.reassembler.feed_byte(byte)
                && let Some(snap) = decode_greenway_frame(&frame)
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
        let requests: &[(u8, u8)] = match kind {
            CommandKind::RequestBatteryInfo => &[
                (GREENWAY_REG_VOLTAGE, 4),
                (GREENWAY_REG_CURRENT, 4),
                (GREENWAY_REG_SOC, 4),
                (GREENWAY_REG_TEMP, 32),
                (GREENWAY_REG_CELLS_1, 32),
            ],
            _ => &[],
        };
        for &(reg, len) in requests {
            let req = encode_greenway_read_request(reg, len);
            if let Ok(bytes) = WritePayload::try_from_slice(&req) {
                output.push(SessionOutput::Transport(TransportAction::Write {
                    channel: GREENWAY_DATA_CHANNEL,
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
    use crate::test_support::{assert_streaming_codec_matrix, collect_codec_events};

    fn build_greenway_response(reg: u8, payload: &[u8]) -> Vec<u8> {
        let mut frame = vec![
            GREENWAY_RSP_HEAD[0],
            GREENWAY_RSP_HEAD[1],
            GREENWAY_RSP_HEAD[2],
            reg,
            u8::try_from(payload.len()).unwrap(),
        ];
        frame.extend_from_slice(payload);
        frame.push(sum8(&frame));
        frame
    }

    #[test]
    fn encodes_exact_manufacturer_golden_request() {
        assert_eq!(
            encode_greenway_read_request(GREENWAY_REG_MANUFACTURER, 16),
            hex_literal::hex!("46160120108d")
        );
    }

    #[test]
    fn greenway_voltage_passes_streaming_matrix_and_rejects_daly() {
        let valid = build_greenway_response(GREENWAY_REG_VOLTAGE, &67_200_u32.to_le_bytes());
        let mut corrupt = valid.clone();
        let last = corrupt.len() - 1;
        corrupt[last] ^= 0xff;
        assert_streaming_codec_matrix::<GreenwayBmsCodec>(
            GREENWAY_DATA_CHANNEL,
            Some(GREENWAY_SERVICE_CHANNEL),
            &valid,
            &corrupt,
        );

        let daly_frame = hex_literal::hex!("d203020102aabb");
        let events = collect_codec_events(
            &mut GreenwayBmsCodec::default(),
            GREENWAY_DATA_CHANNEL,
            Some(GREENWAY_SERVICE_CHANNEL),
            &[&daly_frame],
        );
        assert_eq!(events.len(), 0);
        assert_eq!(GreenwayBmsCodec::default().inherent_vehicle_kind(), None);
    }

    #[test]
    fn greenway_cells_page2_carries_16_cell_index_offset() {
        let mut payload = Vec::new();
        payload.extend_from_slice(&3850_u16.to_le_bytes());
        payload.extend_from_slice(&3860_u16.to_le_bytes());
        let frame_bytes = build_greenway_response(GREENWAY_REG_CELLS_2, &payload);
        let mut reassembler = GreenwayFrameReassembler::default();
        let mut parsed = None;
        for byte in frame_bytes {
            parsed = reassembler.feed_byte(byte).expect("valid frame byte");
        }
        let frame = parsed.expect("cells page 2 frame");
        let snap = decode_greenway_frame(&frame).expect("cells page 2 snapshot");
        assert_eq!(snap.cell_voltage_offset, 16);
        assert_eq!(snap.cell_voltages.len(), 2);
    }

    #[test]
    fn greenway_partial_register_replies_preserve_current_when_soc_arrives() {
        let current_frame =
            build_greenway_response(GREENWAY_REG_CURRENT, &(-12_500_i32).to_le_bytes());
        let soc_frame = build_greenway_response(GREENWAY_REG_SOC, &[88, 0, 0, 0]);
        let mut host = cutout_core::HostSession::new(crate::protocols::GenericReadOnlySession::<
            GreenwayBmsCodec,
        >::default());
        host.ingest(cutout_core::SessionInput::Notification {
            channel: GREENWAY_DATA_CHANNEL,
            service: Some(GREENWAY_SERVICE_CHANNEL),
            bytes: &current_frame,
            monotonic_ms: MonotonicTimestamp::new(10),
        });
        host.ingest(cutout_core::SessionInput::Notification {
            channel: GREENWAY_DATA_CHANNEL,
            service: Some(GREENWAY_SERVICE_CHANNEL),
            bytes: &soc_frame,
            monotonic_ms: MonotonicTimestamp::new(20),
        });
        let current_summary = host.session_state().telemetry().bms.current_summary();
        assert!(current_summary.current.is_some());
        let snapshot = host.current_snapshot();
        assert_eq!(
            snapshot
                .battery_level_reported
                .map(|b| b.value.as_percent()),
            Some(88)
        );
    }

    #[test]
    fn greenway_32s_banks_preserve_cell_15_and_all_second_bank_cells_without_eviction() {
        let mut bank1 = Vec::new();
        for i in 0..16_u16 {
            bank1.extend_from_slice(&(3_800 + i).to_le_bytes());
        }
        let mut bank2 = Vec::new();
        for i in 0..16_u16 {
            bank2.extend_from_slice(&(3_900 + i).to_le_bytes());
        }
        let f1 = build_greenway_response(GREENWAY_REG_CELLS_1, &bank1);
        let f2 = build_greenway_response(GREENWAY_REG_CELLS_2, &bank2);

        let mut host = cutout_core::HostSession::new(crate::protocols::GenericReadOnlySession::<
            GreenwayBmsCodec,
        >::default());
        host.ingest(cutout_core::SessionInput::Notification {
            channel: GREENWAY_DATA_CHANNEL,
            service: Some(GREENWAY_SERVICE_CHANNEL),
            bytes: &f1,
            monotonic_ms: MonotonicTimestamp::new(10),
        });
        host.ingest(cutout_core::SessionInput::Notification {
            channel: GREENWAY_DATA_CHANNEL,
            service: Some(GREENWAY_SERVICE_CHANNEL),
            bytes: &f2,
            monotonic_ms: MonotonicTimestamp::new(20),
        });

        let summary = host.session_state().telemetry().bms.observation_summary();
        assert_eq!(summary.observations.len(), 32);
        for (i, obs) in summary.observations.iter().take(16).enumerate() {
            assert_eq!(
                obs.voltage.as_millivolts(),
                3_800 + i32::try_from(i).unwrap()
            );
        }
        for (i, obs) in summary.observations.iter().skip(16).enumerate() {
            assert_eq!(
                obs.voltage.as_millivolts(),
                3_900 + i32::try_from(i).unwrap()
            );
        }
    }

    #[test]
    fn greenway_optional_health_and_capacity_registers_emit_snapshot() {
        for (reg, value) in [
            (GREENWAY_REG_SOH, 97_u32),
            (GREENWAY_REG_CYCLE_CHARGE, 12_500_u32),
            (GREENWAY_REG_CYCLES, 48_u32),
            (GREENWAY_REG_DESIGN_CAP, 15_000_u32),
        ] {
            let raw = build_greenway_response(reg, &value.to_le_bytes());
            let mut reassembler = GreenwayFrameReassembler::default();
            let mut frame = None;
            for &b in &raw {
                if let Ok(Some(parsed)) = reassembler.feed_byte(b) {
                    frame = Some(parsed);
                }
            }
            let snap = decode_greenway_frame(&frame.expect("valid greenway frame"))
                .expect("optional register should emit snapshot");
            assert_eq!(snap.raw_page_selector, reg);
        }
    }
}
