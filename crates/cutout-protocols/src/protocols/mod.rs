//! Per-protocol family modules for Personal Electric Vehicles (PEVs), standalone Smart BMS units,
//! and BLE telemetry bridges.
//!
//! Each protocol family lives in its own isolated submodule under `protocols/<family>/`
//! (or `protocols/bms/<family>/` and `protocols/bridges/<family>/`) following a consistent layout:
//!
//! - `frame.rs` — bounded, allocation-free wire framing, escaping, and integrity verification
//!   reusing [`crate::wire_crc`].
//! - `telemetry.rs` — pure semantic decoding of accepted frames into typed `cutout_core` quantities
//!   with explicit `VerificationStatus`, `ValueQuality`, and raw-field preservation.
//! - `session.rs` — read-only [`crate::ReadOnlyNotificationDecoder`] / `ProtocolSession` adapter
//!   emitting typed `SessionOutput`s and `NotificationIngestOutcome`s.

use cutout_core::{Measured, ValueQuality, ValueSource, VerificationStatus};

/// Shared checked wire-byte readers for protocol parsers (zero indexing, zero panics).
#[allow(dead_code)]
pub(crate) mod wire {
    /// Reads a big-endian `u16` at `start..start + 2`.
    #[must_use]
    pub(crate) fn be_u16(bytes: &[u8], start: usize) -> Option<u16> {
        let end = start.checked_add(2)?;
        let raw: [u8; 2] = bytes.get(start..end)?.try_into().ok()?;
        Some(u16::from_be_bytes(raw))
    }

    /// Reads a big-endian `i16` at `start..start + 2`.
    #[must_use]
    pub(crate) fn be_i16(bytes: &[u8], start: usize) -> Option<i16> {
        let end = start.checked_add(2)?;
        let raw: [u8; 2] = bytes.get(start..end)?.try_into().ok()?;
        Some(i16::from_be_bytes(raw))
    }

    /// Reads a little-endian `u16` at `start..start + 2`.
    #[must_use]
    pub(crate) fn le_u16(bytes: &[u8], start: usize) -> Option<u16> {
        let end = start.checked_add(2)?;
        let raw: [u8; 2] = bytes.get(start..end)?.try_into().ok()?;
        Some(u16::from_le_bytes(raw))
    }

    /// Reads a little-endian `i16` at `start..start + 2`.
    #[must_use]
    pub(crate) fn le_i16(bytes: &[u8], start: usize) -> Option<i16> {
        let end = start.checked_add(2)?;
        let raw: [u8; 2] = bytes.get(start..end)?.try_into().ok()?;
        Some(i16::from_le_bytes(raw))
    }

    /// Reads an unsigned 24-bit big-endian integer at `start..start + 3`.
    #[must_use]
    #[allow(dead_code)]
    pub(crate) fn be_u24(bytes: &[u8], start: usize) -> Option<u32> {
        let end = start.checked_add(3)?;
        let raw: [u8; 3] = bytes.get(start..end)?.try_into().ok()?;
        Some(u32::from_be_bytes([0, raw[0], raw[1], raw[2]]))
    }

    /// Reads a big-endian `u32` at `start..start + 4`.
    #[must_use]
    #[allow(dead_code)]
    pub(crate) fn be_u32(bytes: &[u8], start: usize) -> Option<u32> {
        let end = start.checked_add(4)?;
        let raw: [u8; 4] = bytes.get(start..end)?.try_into().ok()?;
        Some(u32::from_be_bytes(raw))
    }

    /// Reads a little-endian `u32` at `start..start + 4`.
    #[must_use]
    #[allow(dead_code)]
    pub(crate) fn le_u32(bytes: &[u8], start: usize) -> Option<u32> {
        let end = start.checked_add(4)?;
        let raw: [u8; 4] = bytes.get(start..end)?.try_into().ok()?;
        Some(u32::from_le_bytes(raw))
    }

    /// Reads a little-endian `i32` at `start..start + 4`.
    #[must_use]
    #[allow(dead_code)]
    pub(crate) fn le_i32(bytes: &[u8], start: usize) -> Option<i32> {
        let end = start.checked_add(4)?;
        let raw: [u8; 4] = bytes.get(start..end)?.try_into().ok()?;
        Some(i32::from_le_bytes(raw))
    }

    /// Trims trailing NUL bytes and ASCII whitespace from a fixed-width wire string field.
    #[must_use]
    #[allow(dead_code)]
    pub(crate) fn ascii_trimmed(bytes: &[u8]) -> Option<&str> {
        let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
        let slice = bytes.get(..end)?;
        let text = core::str::from_utf8(slice).ok()?.trim();
        (!text.is_empty()).then_some(text)
    }
}

/// Wraps a source-verified measured value with standard `Measured` provenance.
#[must_use]
#[allow(dead_code)]
pub(crate) const fn source_verified<T>(value: T) -> Measured<T> {
    Measured {
        value,
        source: ValueSource::Reported,
        quality: ValueQuality::Known,
        verification: VerificationStatus::SourceVerified,
    }
}
