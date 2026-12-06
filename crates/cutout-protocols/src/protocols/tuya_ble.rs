//! Clean-room, pure-Rust `Tuya` BLE transport framing, base-128 varint fragment
//! reassembly, outer encrypted-envelope validation, inner header/CRC16 verification,
//! and datapoint (DP) TLV parser.
//!
//! Security & scope invariants:
//! - Contains ZERO embedded Tuya keys, app-signing secrets, or cloud credentials.
//! - Keeps community `FD50` and alternate `A201` GATT profiles strictly distinct.
//! - Keeps `ZeroPad` vs `CountPad` explicit — never guesses padding or trial-decrypts.
//! - Requires mandatory `CRC16/MODBUS` BE verification over decrypted header + data.
//! - Keeps DP meanings unbound until matched to a qualified exact product schema.
//! - Never infers `VehicleKind`, board-vs-remote role, or OEM vehicle model.

use arrayvec::ArrayVec;
use cutout_core::{Capabilities, GattChannel, MonotonicTimestamp, SessionOutput, VehicleKind};

use crate::NotificationBufferState;

use crate::gatt::bluetooth_base_uuid;
use crate::protocols::{ProtocolEndpointRole, ReadOnlyProtocolCodec, wire};
use crate::wire_crc::crc16_modbus;

/// Community `Tuya` BLE `FD50` service UUID (`0000fd50-0000-1000-8000-00805f9b34fb`).
pub const TUYA_FD50_SERVICE_CHANNEL: GattChannel = bluetooth_base_uuid(0xfd50);

/// Community `Tuya` BLE `FD50` write characteristic UUID (`00000001-0000-1001-8001-00805f9b07d0`).
pub const TUYA_FD50_WRITE_CHANNEL: GattChannel = GattChannel::from_bytes([
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x10, 0x01, 0x80, 0x01, 0x00, 0x80, 0x5f, 0x9b, 0x07, 0xd0,
]);

/// Community `Tuya` BLE `FD50` notify characteristic UUID (`00000002-0000-1001-8001-00805f9b07d0`).
pub const TUYA_FD50_NOTIFY_CHANNEL: GattChannel = GattChannel::from_bytes([
    0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x10, 0x01, 0x80, 0x01, 0x00, 0x80, 0x5f, 0x9b, 0x07, 0xd0,
]);

/// Alternate `Tuya` BLE `A201` service UUID (`0000a201-0000-1000-8000-00805f9b34fb`).
pub const TUYA_A201_SERVICE_CHANNEL: GattChannel = bluetooth_base_uuid(0xa201);

/// Alternate `Tuya` BLE `A201` write characteristic UUID (`00002b11-...`).
pub const TUYA_A201_WRITE_CHANNEL: GattChannel = bluetooth_base_uuid(0x2b11);

/// Alternate `Tuya` BLE `A201` notify characteristic UUID (`00002b10-...`).
pub const TUYA_A201_NOTIFY_CHANNEL: GattChannel = bluetooth_base_uuid(0x2b10);

/// Read-only `Tuya` opcodes accepted by this pure codec.
pub const TUYA_OPCODE_DEVICE_INFO: u16 = 0x0000;
/// Read-only status query/report opcode.
pub const TUYA_OPCODE_STATUS: u16 = 0x0003;
/// DP report opcode (v3).
pub const TUYA_OPCODE_DP_REPORT_V3: u16 = 0x8001;
/// DP report opcode (v4/timestamped).
pub const TUYA_OPCODE_DP_REPORT_8006: u16 = 0x8006;
/// DP report opcode (v4 extended).
pub const TUYA_OPCODE_DP_REPORT_8007: u16 = 0x8007;

const SUBSCRIBE_CHANNELS: &[GattChannel] = &[TUYA_FD50_NOTIFY_CHANNEL, TUYA_A201_NOTIFY_CHANNEL];
const MAX_VARINT_BYTES: usize = 4;
const MAX_FRAME_BYTES: usize = 2048;
const MAX_FRAGMENTS: u32 = 128;

/// Explicit outer block-padding convention (never guessed across `Cityroam` vs `TuyaOpen`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TuyaPaddingMode {
    /// Zero-padded to 16-byte AES block boundary (`Cityroam`).
    ZeroPad,
    /// Count-padded non-aligned trailing bytes without an extra block when already aligned (`TuyaOpen`).
    CountPad,
}

/// Complete reassembled `Tuya` transport frame payload before outer decryption.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TuyaReassembledFrame {
    /// Protocol version nibble (`(header >> 4) & 0x0F`).
    pub version: u8,
    /// Frame sequence nibble (`header & 0x0F`).
    pub frame_seq: u8,
    /// Exact reassembled body bytes (`len == total_len`).
    pub body: ArrayVec<u8, MAX_FRAME_BYTES>,
}

/// Decodes a bounded base-128 varint (at most 4 bytes) and returns `(value, bytes_consumed)`.
#[must_use]
pub fn decode_varint(bytes: &[u8]) -> Option<(u32, usize)> {
    let mut value = 0_u32;
    let mut shift = 0_u32;
    for (idx, &byte) in bytes.iter().take(MAX_VARINT_BYTES).enumerate() {
        value |= u32::from(byte & 0x7f).checked_shl(shift)?;
        if (byte & 0x80) == 0 {
            return Some((value, idx.saturating_add(1)));
        }
        shift = shift.saturating_add(7);
    }
    None
}

/// Encodes a `u32` as a base-128 varint into `out`.
pub fn encode_varint(mut value: u32, out: &mut Vec<u8>) {
    loop {
        let mut byte = u8::try_from(value & 0x7f).unwrap_or(0);
        value >>= 7;
        if value != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if value == 0 {
            break;
        }
    }
}

/// Bounded multi-fragment `Tuya` BLE varint reassembler enforcing strict packet index order.
#[derive(Clone, Debug, Default)]
pub struct TuyaFragmentReassembler {
    expected_index: u32,
    expected_len: usize,
    version: u8,
    frame_seq: u8,
    active: bool,
    buffer: ArrayVec<u8, MAX_FRAME_BYTES>,
}

impl TuyaFragmentReassembler {
    /// Discards any in-progress fragmented frame.
    pub fn reset(&mut self) {
        self.expected_index = 0;
        self.expected_len = 0;
        self.version = 0;
        self.frame_seq = 0;
        self.active = false;
        self.buffer.clear();
    }

    /// Returns whether a partial multi-fragment frame is currently buffered.
    #[must_use]
    pub const fn buffer_state(&self) -> NotificationBufferState {
        if self.active {
            NotificationBufferState::Buffered
        } else {
            NotificationBufferState::Empty
        }
    }

    /// Feeds one BLE notification fragment; returns `Some(frame)` when exact `total_len` is reached.
    ///
    /// Rejects and resets on out-of-order packet indices, oversized lengths, truncated varints,
    /// or fragments overflowing the declared `total_len`.
    pub fn push_fragment(&mut self, fragment: &[u8]) -> Option<TuyaReassembledFrame> {
        let Some((packet_index, idx_len)) = decode_varint(fragment) else {
            self.reset();
            return None;
        };
        let Some(rest) = fragment.get(idx_len..) else {
            self.reset();
            return None;
        };

        if packet_index == 0 {
            self.reset();
            let (total_len_u32, len_bytes) = decode_varint(rest)?;
            let total_len = usize::try_from(total_len_u32).ok()?;
            if total_len == 0 || total_len > MAX_FRAME_BYTES {
                return None;
            }
            let after_len = rest.get(len_bytes..)?;
            let ver_seq = *after_len.first()?;
            let data = after_len.get(1..)?;
            if data.len() > total_len {
                return None;
            }
            self.version = (ver_seq >> 4) & 0x0f;
            self.frame_seq = ver_seq & 0x0f;
            self.expected_len = total_len;
            self.expected_index = 1;
            self.active = true;
            self.buffer.clear();
            if self.buffer.try_extend_from_slice(data).is_err() {
                self.reset();
                return None;
            }
        } else {
            if !self.active || packet_index != self.expected_index || packet_index >= MAX_FRAGMENTS
            {
                self.reset();
                return None;
            }
            if self.buffer.len().saturating_add(rest.len()) > self.expected_len {
                self.reset();
                return None;
            }
            if self.buffer.try_extend_from_slice(rest).is_err() {
                self.reset();
                return None;
            }
            self.expected_index = self.expected_index.saturating_add(1);
        }

        if self.buffer.len() == self.expected_len {
            let frame = TuyaReassembledFrame {
                version: self.version,
                frame_seq: self.frame_seq,
                body: core::mem::take(&mut self.buffer),
            };
            self.reset();
            return Some(frame);
        }
        None
    }
}

/// Validated outer `Tuya` encrypted envelope (`security_flag:u8`, `iv[16]`, block-aligned ciphertext).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TuyaEncryptedEnvelope<'a> {
    /// Security flag byte indicating which caller-supplied key slot applies.
    pub security_flag: u8,
    /// 16-byte initialization vector.
    pub iv: [u8; 16],
    /// Block-aligned ciphertext slice (non-empty, multiple of 16 bytes).
    pub ciphertext: &'a [u8],
}

impl<'a> TuyaEncryptedEnvelope<'a> {
    /// Validates outer envelope framing and 16-byte block alignment without decrypting.
    #[must_use]
    pub fn parse(body: &'a [u8]) -> Option<Self> {
        if body.len() < 17 + 16 {
            return None;
        }
        let security_flag = *body.first()?;
        let iv: [u8; 16] = body.get(1..17)?.try_into().ok()?;
        let ciphertext = body.get(17..)?;
        if ciphertext.is_empty() || !ciphertext.len().is_multiple_of(16) {
            return None;
        }
        Some(Self {
            security_flag,
            iv,
            ciphertext,
        })
    }
}

/// Strips explicit outer block padding according to `mode` and validates `CountPad` byte consistency.
#[must_use]
pub fn strip_explicit_padding(plaintext: &[u8], mode: TuyaPaddingMode) -> Option<&[u8]> {
    if plaintext.len() < 14 {
        return None;
    }
    match mode {
        TuyaPaddingMode::ZeroPad => {
            let data_len = usize::from(wire::be_u16(plaintext, 10)?);
            let frame_len = 14_usize.checked_add(data_len)?;
            let padded_len = frame_len.div_ceil(16).checked_mul(16)?;
            if plaintext.len() != padded_len {
                return None;
            }
            let trailing = plaintext.get(frame_len..)?;
            if !trailing.iter().all(|&b| b == 0) {
                return None;
            }
            plaintext.get(..frame_len)
        }
        TuyaPaddingMode::CountPad => {
            let data_len = usize::from(wire::be_u16(plaintext, 10)?);
            let frame_len = 14_usize.checked_add(data_len)?;
            let padded_len = frame_len.div_ceil(16).checked_mul(16)?;
            if plaintext.len() != padded_len {
                return None;
            }
            let pad_len = plaintext.len().saturating_sub(frame_len);
            if pad_len > 0 {
                let pad_byte = u8::try_from(pad_len).ok()?;
                let trailing = plaintext.get(frame_len..)?;
                if !trailing.iter().all(|&b| b == pad_byte) {
                    return None;
                }
            }
            plaintext.get(..frame_len)
        }
    }
}

/// Decrypted and CRC16/MODBUS-verified `Tuya` inner application frame.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TuyaInnerFrame {
    /// Sequence number (BE u32 at offset 0).
    pub seq: u32,
    /// Acknowledgement number (BE u32 at offset 4).
    pub ack: u32,
    /// Application opcode (BE u16 at offset 8).
    pub opcode: u16,
    /// Data payload (`len == data_len`).
    pub data: Vec<u8>,
}

impl TuyaInnerFrame {
    /// Parses a decrypted inner frame, requiring mandatory big-endian `CRC16/MODBUS` over `[0..12+len)`.
    #[must_use]
    pub fn decode(plaintext: &[u8], mode: TuyaPaddingMode) -> Option<Self> {
        let trimmed = strip_explicit_padding(plaintext, mode)?;
        let seq = wire::be_u32(trimmed, 0)?;
        let ack = wire::be_u32(trimmed, 4)?;
        let opcode = wire::be_u16(trimmed, 8)?;
        let data_len = usize::from(wire::be_u16(trimmed, 10)?);
        let crc_pos = 12_usize.checked_add(data_len)?;
        let header_and_data = trimmed.get(..crc_pos)?;
        let stored_crc = wire::be_u16(trimmed, crc_pos)?;
        if crc16_modbus(header_and_data) != stored_crc {
            return None;
        }
        Some(Self {
            seq,
            ack,
            opcode,
            data: trimmed.get(12..crc_pos)?.to_vec(),
        })
    }

    /// Encodes an inner frame with mandatory BE `CRC16/MODBUS` and applies explicit block padding.
    #[must_use]
    pub fn encode_padded(&self, mode: TuyaPaddingMode) -> Option<Vec<u8>> {
        let data_len = u16::try_from(self.data.len()).ok()?;
        let mut buf = Vec::with_capacity(self.data.len().saturating_add(32));
        buf.extend_from_slice(&self.seq.to_be_bytes());
        buf.extend_from_slice(&self.ack.to_be_bytes());
        buf.extend_from_slice(&self.opcode.to_be_bytes());
        buf.extend_from_slice(&data_len.to_be_bytes());
        buf.extend_from_slice(&self.data);
        let crc = crc16_modbus(&buf);
        buf.extend_from_slice(&crc.to_be_bytes());
        let rem = buf.len() % 16;
        if rem != 0 {
            let pad_len = 16 - rem;
            let pad_byte = match mode {
                TuyaPaddingMode::ZeroPad => 0_u8,
                TuyaPaddingMode::CountPad => u8::try_from(pad_len).ok()?,
            };
            buf.resize(buf.len().saturating_add(pad_len), pad_byte);
        }
        Some(buf)
    }
}

/// Typed value of one `Tuya` datapoint (DP) TLV entry (kept unbound from product semantics).
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TuyaDpValue {
    /// Type `0`: opaque raw bytes.
    Raw(Vec<u8>),
    /// Type `1`: boolean (`0x00` or `0x01`, length 1).
    Bool(bool),
    /// Type `2`: big-endian signed 32-bit integer (length 4).
    Value(i32),
    /// Type `3`: UTF-8 string.
    String(String),
    /// Type `4`: enumeration ordinal (1 byte).
    Enum(u8),
}

/// One parsed `Tuya` datapoint TLV record.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TuyaDatapoint {
    /// Product-scoped datapoint ID.
    pub id: u8,
    /// Typed datapoint value.
    pub value: TuyaDpValue,
}

/// Parses a packed sequence of `Tuya` v3 DP TLV entries (`dp_id:u8, dp_type:u8, dp_len:u8, value`).
#[must_use]
pub fn decode_dp_tlv_v3(bytes: &[u8]) -> Option<Vec<TuyaDatapoint>> {
    let mut out = Vec::new();
    let mut pos = 0_usize;
    while pos < bytes.len() {
        let id = *bytes.get(pos)?;
        let dp_type = *bytes.get(pos.checked_add(1)?)?;
        let dp_len = usize::from(*bytes.get(pos.checked_add(2)?)?);
        let val_start = pos.checked_add(3)?;
        let val_end = val_start.checked_add(dp_len)?;
        let val_bytes = bytes.get(val_start..val_end)?;
        let value = match dp_type {
            0 => TuyaDpValue::Raw(val_bytes.to_vec()),
            1 => {
                if val_bytes.len() != 1 {
                    return None;
                }
                match *val_bytes.first()? {
                    0 => TuyaDpValue::Bool(false),
                    1 => TuyaDpValue::Bool(true),
                    _ => return None,
                }
            }
            2 => {
                if val_bytes.len() != 4 {
                    return None;
                }
                let raw: [u8; 4] = val_bytes.try_into().ok()?;
                TuyaDpValue::Value(i32::from_be_bytes(raw))
            }
            3 => TuyaDpValue::String(core::str::from_utf8(val_bytes).ok()?.to_owned()),
            4 => {
                if val_bytes.len() != 1 {
                    return None;
                }
                TuyaDpValue::Enum(*val_bytes.first()?)
            }
            _ => return None,
        };
        out.push(TuyaDatapoint { id, value });
        pos = val_end;
    }
    Some(out)
}

/// Read-only `Tuya` BLE pure transport codec (key-free fragment reassembly & structural framing).
///
/// Decryption requires caller-supplied owner-authorized session keys and exact product
/// schema binding, which remain outside this transport codec.
#[derive(Clone, Debug, Default)]
pub struct TuyaBleTransportCodec {
    fd50_reassembler: TuyaFragmentReassembler,
    a201_reassembler: TuyaFragmentReassembler,
    last_frame: Option<TuyaReassembledFrame>,
    validated_frame_count: u64,
}

impl TuyaBleTransportCodec {
    /// Returns the most recently reassembled transport frame, if any.
    #[must_use]
    pub const fn last_frame(&self) -> Option<&TuyaReassembledFrame> {
        self.last_frame.as_ref()
    }
}

impl ReadOnlyProtocolCodec for TuyaBleTransportCodec {
    fn protocol_id(&self) -> &'static str {
        "tuya-ble-transport"
    }

    fn display_name(&self) -> &'static str {
        "Tuya BLE Generic Transport"
    }

    fn endpoint_role(&self) -> ProtocolEndpointRole {
        ProtocolEndpointRole::Controller
    }

    fn inherent_vehicle_kind(&self) -> Option<VehicleKind> {
        None
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities::default()
    }

    fn subscribe_channels(&self) -> &'static [GattChannel] {
        SUBSCRIBE_CHANNELS
    }

    fn reset(&mut self) {
        self.fd50_reassembler.reset();
        self.a201_reassembler.reset();
        self.last_frame = None;
        self.validated_frame_count = 0;
    }

    fn notification_buffer_state(&self) -> NotificationBufferState {
        if self.fd50_reassembler.buffer_state() == NotificationBufferState::Buffered
            || self.a201_reassembler.buffer_state() == NotificationBufferState::Buffered
        {
            NotificationBufferState::Buffered
        } else {
            NotificationBufferState::Empty
        }
    }

    fn silent_detection_evidence_count(&self) -> u64 {
        self.validated_frame_count
    }

    fn ingest_notification(
        &mut self,
        channel: GattChannel,
        service: Option<GattChannel>,
        bytes: &[u8],
        _monotonic_ms: MonotonicTimestamp,
        _output: &mut Vec<SessionOutput>,
    ) {
        let reassembler = match (channel, service) {
            (TUYA_FD50_NOTIFY_CHANNEL, None | Some(TUYA_FD50_SERVICE_CHANNEL)) => {
                &mut self.fd50_reassembler
            }
            (TUYA_A201_NOTIFY_CHANNEL, None | Some(TUYA_A201_SERVICE_CHANNEL)) => {
                &mut self.a201_reassembler
            }
            _ => return,
        };
        if let Some(frame) = reassembler.push_fragment(bytes) {
            self.last_frame = Some(frame);
            self.validated_frame_count = self.validated_frame_count.saturating_add(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fragment_body(version: u8, frame_seq: u8, body: &[u8], mtu: usize) -> Vec<Vec<u8>> {
        let mut frags = Vec::new();
        let mut offset = 0_usize;
        let mut pkt_idx = 0_u32;
        while offset < body.len() {
            let mut frag = Vec::new();
            encode_varint(pkt_idx, &mut frag);
            if pkt_idx == 0 {
                encode_varint(u32::try_from(body.len()).unwrap(), &mut frag);
                frag.push(((version & 0x0f) << 4) | (frame_seq & 0x0f));
            }
            let take = mtu.saturating_sub(frag.len()).min(body.len() - offset);
            frag.extend_from_slice(&body[offset..offset + take]);
            offset += take;
            pkt_idx += 1;
            frags.push(frag);
        }
        frags
    }

    #[test]
    fn tuya_varint_reassembler_reconstructs_multifragment_and_rejects_out_of_order() {
        let body: Vec<u8> = (0_u8..49).collect();
        let frags = fragment_body(3, 5, &body, 20);
        assert!(frags.len() >= 3);

        let mut reassembler = TuyaFragmentReassembler::default();
        let mut result = None;
        for frag in &frags {
            result = reassembler.push_fragment(frag);
        }
        let frame = result.expect("complete frame after final fragment");
        assert_eq!(frame.version, 3);
        assert_eq!(frame.frame_seq, 5);
        assert_eq!(frame.body.as_slice(), body.as_slice());

        // Out-of-order fragment index (0 then 2) must reset and reject.
        let mut bad = TuyaFragmentReassembler::default();
        assert_eq!(bad.push_fragment(&frags[0]), None);
        assert_eq!(bad.push_fragment(&frags[2]), None);
        assert_eq!(bad.push_fragment(&frags[1]), None);
    }

    #[test]
    fn tuya_inner_frame_verifies_mandatory_crc_and_both_explicit_padding_modes() {
        let inner = TuyaInnerFrame {
            seq: 7,
            ack: 6,
            opcode: TUYA_OPCODE_DP_REPORT_V3,
            data: vec![0x01, 0x01, 0x01, 0x01],
        };

        for mode in [TuyaPaddingMode::ZeroPad, TuyaPaddingMode::CountPad] {
            let padded = inner.encode_padded(mode).expect("encode padded");
            assert_eq!(padded.len() % 16, 0);
            assert_eq!(TuyaInnerFrame::decode(&padded, mode), Some(inner.clone()));

            // Wrong padding mode must fail when non-zero padding is present.
            let other_mode = match mode {
                TuyaPaddingMode::ZeroPad => TuyaPaddingMode::CountPad,
                TuyaPaddingMode::CountPad => TuyaPaddingMode::ZeroPad,
            };
            assert_eq!(TuyaInnerFrame::decode(&padded, other_mode), None);

            // Corrupting CRC must fail unconditionally.
            let mut bad_crc = padded.clone();
            bad_crc[12 + inner.data.len()] ^= 0x01;
            assert_eq!(TuyaInnerFrame::decode(&bad_crc, mode), None);
        }
    }

    #[test]
    fn tuya_dp_tlv_parses_all_five_dp_types_and_envelope_checks_alignment() {
        let mut tlv = Vec::new();
        // DP 1: Raw [0xAA, 0xBB]
        tlv.extend_from_slice(&[1, 0, 2, 0xaa, 0xbb]);
        // DP 2: Bool true
        tlv.extend_from_slice(&[2, 1, 1, 1]);
        // DP 3: Value -42
        tlv.extend_from_slice(&[3, 2, 4]);
        tlv.extend_from_slice(&(-42_i32).to_be_bytes());
        // DP 4: String "eco"
        tlv.extend_from_slice(&[4, 3, 3, b'e', b'c', b'o']);
        // DP 5: Enum 2
        tlv.extend_from_slice(&[5, 4, 1, 2]);

        let dps = decode_dp_tlv_v3(&tlv).expect("decode all 5 DP types");
        assert_eq!(
            dps,
            vec![
                TuyaDatapoint {
                    id: 1,
                    value: TuyaDpValue::Raw(vec![0xaa, 0xbb])
                },
                TuyaDatapoint {
                    id: 2,
                    value: TuyaDpValue::Bool(true)
                },
                TuyaDatapoint {
                    id: 3,
                    value: TuyaDpValue::Value(-42)
                },
                TuyaDatapoint {
                    id: 4,
                    value: TuyaDpValue::String("eco".to_owned())
                },
                TuyaDatapoint {
                    id: 5,
                    value: TuyaDpValue::Enum(2)
                },
            ]
        );

        // Outer encrypted envelope requires 1-byte flag + 16-byte IV + 16-byte-aligned ciphertext.
        let mut valid_env = vec![0x04_u8];
        valid_env.extend_from_slice(&[0x11_u8; 16]);
        valid_env.extend_from_slice(&[0x22_u8; 32]);
        assert!(TuyaEncryptedEnvelope::parse(&valid_env).is_some());

        let mut unaligned = valid_env.clone();
        unaligned.push(0x99);
        assert!(TuyaEncryptedEnvelope::parse(&unaligned).is_none());
    }

    #[test]
    fn tuya_truncated_varint_resets_excess_padding_fails_and_channels_do_not_interleave() {
        let body: Vec<u8> = (0_u8..36).collect();
        let frags = fragment_body(3, 2, &body, 20);
        let mut reassembler = TuyaFragmentReassembler::default();
        assert_eq!(reassembler.push_fragment(&frags[0]), None);
        // Truncated varint (continuation bit set on final byte) must clear stale reassembly state.
        assert_eq!(reassembler.push_fragment(&[0x80]), None);
        assert_eq!(reassembler.push_fragment(&frags[1]), None);

        // Excess trailing 0x00 blocks beyond 16-byte padding rounding must be rejected.
        let inner = TuyaInnerFrame {
            seq: 1,
            ack: 0,
            opcode: TUYA_OPCODE_DP_REPORT_V3,
            data: vec![0x01],
        };
        let mut padded = inner
            .encode_padded(TuyaPaddingMode::ZeroPad)
            .expect("encode");
        padded.extend_from_slice(&[0_u8; 16]);
        assert_eq!(
            TuyaInnerFrame::decode(&padded, TuyaPaddingMode::ZeroPad),
            None
        );

        // Interleaving partial FD50 and A201 fragments on one codec must not cross-contaminate.
        let mut codec = TuyaBleTransportCodec::default();
        let mut out = Vec::new();
        let a201_frags = fragment_body(3, 1, &padded[..16], 16);
        codec.ingest_notification(
            TUYA_FD50_NOTIFY_CHANNEL,
            Some(TUYA_FD50_SERVICE_CHANNEL),
            &frags[0],
            MonotonicTimestamp::new(1),
            &mut out,
        );
        codec.ingest_notification(
            TUYA_A201_NOTIFY_CHANNEL,
            Some(TUYA_A201_SERVICE_CHANNEL),
            &a201_frags[0],
            MonotonicTimestamp::new(2),
            &mut out,
        );
        assert_eq!(
            codec.fd50_reassembler.buffer_state(),
            NotificationBufferState::Buffered
        );
        assert_eq!(
            codec.a201_reassembler.buffer_state(),
            NotificationBufferState::Buffered
        );
    }
}
