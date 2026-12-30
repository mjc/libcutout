//! Allocation-free bounded byte stream reassembly buffer shared across PEV codecs.
//!
//! Replaces per-protocol `Vec<u8>` buffers and `Vec<Frame>` return allocations with a
//! fixed-capacity inline [`ArrayVec`] and callback-driven frame scanning, matching the
//! zero-allocation hot path used by Veteran, Begode, VESC, and Refloat decoders.

use arrayvec::ArrayVec;

use crate::NotificationBufferState;
use crate::protocols::wire;
use crate::wire_crc::complemented_sum16;

/// Outcome returned by a protocol frame scanner inspecting the prefix of a stream buffer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FrameScan<T> {
    /// Need additional bytes before deciding whether the current candidate is valid.
    NeedMore,
    /// Candidate at offset 0 is invalid; skip one byte and resynchronize.
    Invalid,
    /// Candidate decoded a complete frame consuming `consumed` bytes from offset 0.
    Complete {
        /// Decoded frame value.
        frame: T,
        /// Exact wire byte count to remove from the front of the buffer.
        consumed: usize,
    },
}

/// Fixed-capacity, allocation-free stream buffer for BLE notification reassembly.
#[derive(Clone, Debug)]
pub struct BoundedStreamBuffer<const CAP: usize> {
    bytes: ArrayVec<u8, CAP>,
}

impl<const CAP: usize> Default for BoundedStreamBuffer<CAP> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const CAP: usize> BoundedStreamBuffer<CAP> {
    /// Creates an empty bounded stream buffer.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            bytes: ArrayVec::new_const(),
        }
    }

    /// Clears all buffered partial bytes.
    pub fn reset(&mut self) {
        self.bytes.clear();
    }

    /// Returns whether no partial frame bytes are retained.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    /// Returns the `NotificationBufferState` matching `VeteranNotificationDecoder`.
    #[must_use]
    pub fn buffer_state(&self) -> NotificationBufferState {
        if self.bytes.is_empty() {
            NotificationBufferState::Empty
        } else {
            NotificationBufferState::Buffered
        }
    }

    /// Appends `chunk` (splitting cleanly if `chunk` exceeds remaining capacity) and
    /// repeatedly synchronizes to `magic`, invoking `scan` at each aligned header and
    /// delivering completed frames to `on_frame` without heap allocation.
    pub fn feed_with_magic<T>(
        &mut self,
        chunk: &[u8],
        magic: &[u8],
        mut scan: impl FnMut(&[u8]) -> FrameScan<T>,
        mut on_frame: impl FnMut(T),
    ) {
        self.feed_bytes(
            chunk,
            |buf, on_frame| {
                Self::drain_synced_magic(buf, magic, &mut scan, on_frame);
            },
            &mut on_frame,
        );
    }

    /// Appends `chunk` and invokes `drain` whenever new bytes arrive, delivering frames
    /// to `on_frame` without heap allocation.
    pub fn feed_with_predicate<T>(
        &mut self,
        chunk: &[u8],
        is_start: impl Fn(u8) -> bool,
        mut scan: impl FnMut(&[u8]) -> FrameScan<T>,
        mut on_frame: impl FnMut(T),
    ) {
        self.feed_bytes(
            chunk,
            |buf, on_frame| {
                Self::drain_synced_predicate(buf, &is_start, &mut scan, on_frame);
            },
            &mut on_frame,
        );
    }

    fn feed_bytes<T>(
        &mut self,
        chunk: &[u8],
        mut drain: impl FnMut(&mut ArrayVec<u8, CAP>, &mut dyn FnMut(T)),
        on_frame: &mut impl FnMut(T),
    ) {
        let mut offset = 0_usize;
        while offset < chunk.len() {
            let space = CAP.saturating_sub(self.bytes.len());
            if space == 0 {
                // Buffer is full with no complete frame; drop oldest byte to make forward progress.
                self.bytes.drain(..1);
                continue;
            }
            let take = space.min(chunk.len().saturating_sub(offset));
            if let Some(slice) = chunk.get(offset..offset.saturating_add(take)) {
                let _ = self.bytes.try_extend_from_slice(slice);
            }
            offset = offset.saturating_add(take);
            drain(&mut self.bytes, on_frame);
        }
    }

    fn drain_synced_magic<T>(
        buf: &mut ArrayVec<u8, CAP>,
        magic: &[u8],
        scan: &mut impl FnMut(&[u8]) -> FrameScan<T>,
        on_frame: &mut dyn FnMut(T),
    ) {
        let magic_len = magic.len();
        if magic_len == 0 {
            return;
        }
        loop {
            let Some(start) = buf.as_slice().windows(magic_len).position(|w| w == magic) else {
                // Retain only the longest suffix that can start `magic`.
                let max_keep = buf.len().min(magic_len.saturating_sub(1));
                let mut keep = 0_usize;
                for candidate_len in (1..=max_keep).rev() {
                    let start_idx = buf.len().saturating_sub(candidate_len);
                    if let Some(tail) = buf.get(start_idx..)
                        && magic.starts_with(tail)
                    {
                        keep = candidate_len;
                        break;
                    }
                }
                let drop_count = buf.len().saturating_sub(keep);
                if drop_count > 0 {
                    buf.drain(..drop_count);
                }
                break;
            };
            if start > 0 {
                buf.drain(..start);
            }
            match scan(buf.as_slice()) {
                FrameScan::NeedMore => break,
                FrameScan::Invalid => {
                    buf.drain(..1);
                }
                FrameScan::Complete { frame, consumed } => {
                    let drop_count = consumed.min(buf.len()).max(1);
                    buf.drain(..drop_count);
                    on_frame(frame);
                }
            }
        }
    }

    fn drain_synced_predicate<T>(
        buf: &mut ArrayVec<u8, CAP>,
        is_start: &impl Fn(u8) -> bool,
        scan: &mut impl FnMut(&[u8]) -> FrameScan<T>,
        on_frame: &mut dyn FnMut(T),
    ) {
        loop {
            let Some(start) = buf.as_slice().iter().position(|&b| is_start(b)) else {
                buf.clear();
                break;
            };
            if start > 0 {
                buf.drain(..start);
            }
            match scan(buf.as_slice()) {
                FrameScan::NeedMore => break,
                FrameScan::Invalid => {
                    buf.drain(..1);
                }
                FrameScan::Complete { frame, consumed } => {
                    let drop_count = consumed.min(buf.len()).max(1);
                    buf.drain(..drop_count);
                    on_frame(frame);
                }
            }
        }
    }
    /// Advances this header-synced, length-terminated byte-by-byte frame buffer.
    ///
    /// While fewer than `prefix_len` bytes are buffered, each byte is validated via
    /// `matches_prefix(index, byte)`; on mismatch the buffer clears and restarts if
    /// `matches_prefix(0, byte)` holds. Once the prefix is buffered, `expected_len(buffer)`
    /// supplies the total frame length (returning `Err(invalid_error)` if it exceeds `CAP`).
    /// When the buffer holds at least `target_len` bytes, `parse(buffer, target_len)` runs
    /// and the buffer is cleared.
    pub(crate) fn feed_prefix_frame_byte<T, E>(
        &mut self,
        byte: u8,
        prefix_len: usize,
        invalid_error: E,
        matches_prefix: impl Fn(usize, u8) -> bool,
        expected_len: impl Fn(&[u8]) -> Option<usize>,
        parse: impl FnOnce(&[u8], usize) -> Option<T>,
    ) -> Result<Option<T>, E> {
        let len = self.bytes.len();
        if len < prefix_len {
            if matches_prefix(len, byte) {
                let _ = self.bytes.try_push(byte);
            } else {
                self.bytes.clear();
                if matches_prefix(0, byte) {
                    let _ = self.bytes.try_push(byte);
                }
            }
            return Ok(None);
        }

        let _ = self.bytes.try_push(byte);
        let Some(target_len) = expected_len(self.bytes.as_slice()) else {
            return Ok(None);
        };
        if target_len > CAP {
            self.bytes.clear();
            return Err(invalid_error);
        }
        if self.bytes.len() < target_len {
            return Ok(None);
        }

        let parsed = parse(self.bytes.as_slice(), target_len);
        self.bytes.clear();
        match parsed {
            Some(frame) => Ok(Some(frame)),
            None => Err(invalid_error),
        }
    }
}

/// Wire framing spec for `magic[2] L header payload crc16_le` envelopes checked by
/// [`complemented_sum16`].
#[derive(Clone, Copy, Debug)]
pub(crate) struct ComplementedSumFrameSpec {
    magic: [u8; 2],
    min_len_byte: usize,
    max_len_byte: usize,
    length_bias: usize,
    payload_offset: usize,
    crc_start: usize,
}

/// Shared `55 AA L addr cmd reg payload[L-2] crc16_le` framing (checksum includes `L`).
pub(crate) const FRAME_55_AA_SPEC: ComplementedSumFrameSpec = ComplementedSumFrameSpec {
    magic: [0x55, 0xaa],
    min_len_byte: 2,
    max_len_byte: 240,
    length_bias: 6,
    payload_offset: 6,
    crc_start: 2,
};

/// `5A A5 L src dst cmd reg payload[L] crc16_le` framing including `L` (`Ninebot` One Z).
pub(crate) const FRAME_5A_A5_INCLUDE_LEN_SPEC: ComplementedSumFrameSpec =
    ComplementedSumFrameSpec {
        magic: [0x5a, 0xa5],
        min_len_byte: 0,
        max_len_byte: 240,
        length_bias: 9,
        payload_offset: 7,
        crc_start: 2,
    };

/// `5A A5 L src dst cmd reg payload[L] crc16_le` framing excluding `L` (`Ninebot` ES / Max G30).
pub(crate) const FRAME_5A_A5_EXCLUDE_LEN_SPEC: ComplementedSumFrameSpec =
    ComplementedSumFrameSpec {
        crc_start: 3,
        ..FRAME_5A_A5_INCLUDE_LEN_SPEC
    };

impl ComplementedSumFrameSpec {
    fn checked_total_len(&self, len_raw: u8) -> Option<usize> {
        let len_byte = usize::from(len_raw);
        (self.min_len_byte..=self.max_len_byte)
            .contains(&len_byte)
            .then(|| len_byte.checked_add(self.length_bias))
            .flatten()
    }

    /// Validates one complete frame and copies header/payload inline without heap allocation.
    pub(crate) fn decode_frame<const H: usize, const P: usize>(
        &self,
        bytes: &[u8],
    ) -> Option<([u8; H], ArrayVec<u8, P>)> {
        if bytes.get(..2) != Some(&self.magic[..]) {
            return None;
        }
        let total_len = self.checked_total_len(*bytes.get(2)?)?;
        if bytes.len() != total_len {
            return None;
        }
        let crc_offset = total_len.checked_sub(2)?;
        if complemented_sum16(bytes.get(self.crc_start..crc_offset)?)
            != wire::le_u16(bytes, crc_offset)?
        {
            return None;
        }
        let header: [u8; H] = bytes.get(3..self.payload_offset)?.try_into().ok()?;
        let mut payload = ArrayVec::new();
        payload
            .try_extend_from_slice(bytes.get(self.payload_offset..crc_offset)?)
            .ok()?;
        Some((header, payload))
    }

    /// Encodes a header and payload with length byte and trailing LE [`complemented_sum16`].
    pub(crate) fn encode_vec(&self, header: &[u8], payload: &[u8]) -> Option<Vec<u8>> {
        let payload_len_offset = self
            .payload_offset
            .checked_add(2)?
            .checked_sub(self.length_bias)?;
        let len_usize = payload.len().checked_add(payload_len_offset)?;
        if len_usize > self.max_len_byte || self.payload_offset.checked_sub(3)? != header.len() {
            return None;
        }
        let len_byte = u8::try_from(len_usize).ok()?;
        let mut frame = Vec::with_capacity(len_usize.saturating_add(self.length_bias));
        frame.extend_from_slice(&self.magic);
        frame.push(len_byte);
        frame.extend_from_slice(header);
        frame.extend_from_slice(payload);
        let checksum = complemented_sum16(frame.get(self.crc_start..)?);
        frame.extend_from_slice(&checksum.to_le_bytes());
        Some(frame)
    }

    /// Feeds stream bytes into `buffer`, emitting decoded frames without heap allocation.
    pub(crate) fn feed_frame<const CAP: usize, const H: usize, const P: usize, T>(
        &self,
        buffer: &mut BoundedStreamBuffer<CAP>,
        bytes: &[u8],
        mut build: impl FnMut([u8; H], ArrayVec<u8, P>) -> T,
        on_frame: impl FnMut(T),
    ) {
        buffer.feed_with_magic(
            bytes,
            &self.magic,
            |buf| {
                let Some(&len_raw) = buf.get(2) else {
                    return FrameScan::NeedMore;
                };
                let Some(total_len) = self.checked_total_len(len_raw) else {
                    return FrameScan::Invalid;
                };
                if buf.len() < total_len {
                    return FrameScan::NeedMore;
                }
                match buf
                    .get(..total_len)
                    .and_then(|candidate| self.decode_frame(candidate))
                {
                    Some((header, payload)) => FrameScan::Complete {
                        frame: build(header, payload),
                        consumed: total_len,
                    },
                    None => FrameScan::Invalid,
                }
            },
            on_frame,
        );
    }
}
