//! Allocation-free bounded byte stream reassembly buffer shared across PEV codecs.
//!
//! Replaces per-protocol `Vec<u8>` buffers and `Vec<Frame>` return allocations with a
//! fixed-capacity inline [`ArrayVec`] and callback-driven frame scanning, matching the
//! zero-allocation hot path used by Veteran, Begode, VESC, and Refloat decoders.

use arrayvec::ArrayVec;

use crate::NotificationBufferState;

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
}

/// Advances a fixed-capacity header-synced, length-terminated byte-by-byte frame buffer.
///
/// While `buffer.len() < prefix_len`, each byte is validated via `matches_prefix(index, byte)`;
/// on mismatch the buffer clears and restarts if `matches_prefix(0, byte)` holds. Once the
/// prefix is buffered, `expected_len(buffer)` supplies the total frame length (returning
/// `Err(invalid_error)` if it exceeds `CAP`). When `buffer.len() >= len`, `parse(buffer, len)`
/// runs and the buffer is cleared.
pub(crate) fn feed_prefix_frame_byte<const CAP: usize, T, E>(
    buffer: &mut ArrayVec<u8, CAP>,
    byte: u8,
    prefix_len: usize,
    invalid_error: E,
    matches_prefix: impl Fn(usize, u8) -> bool,
    expected_len: impl Fn(&[u8]) -> Option<usize>,
    parse: impl FnOnce(&[u8], usize) -> Option<T>,
) -> Result<Option<T>, E> {
    let len = buffer.len();
    if len < prefix_len {
        if matches_prefix(len, byte) {
            let _ = buffer.try_push(byte);
        } else {
            buffer.clear();
            if matches_prefix(0, byte) {
                let _ = buffer.try_push(byte);
            }
        }
        return Ok(None);
    }

    let _ = buffer.try_push(byte);
    let Some(target_len) = expected_len(buffer.as_slice()) else {
        return Ok(None);
    };
    if target_len > CAP {
        buffer.clear();
        return Err(invalid_error);
    }
    if buffer.len() < target_len {
        return Ok(None);
    }

    let parsed = parse(buffer.as_slice(), target_len);
    buffer.clear();
    match parsed {
        Some(frame) => Ok(Some(frame)),
        None => Err(invalid_error),
    }
}
