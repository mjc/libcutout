//! Allocation-free, wire-aware Protocol Buffers reader shared by `Bosch` LDI and `Cowboy`.
//!
//! Inspects raw wire tags directly so explicitly transmitted zero/false scalar fields
//! remain distinct from omitted fields in partial telemetry updates.

use thiserror::Error;

/// Failure returned while decoding a protobuf wire payload.
#[derive(Clone, Copy, Debug, Error, Eq, PartialEq)]
pub enum ProtoWireError {
    /// Payload was empty or exceeded the configured maximum byte bound.
    #[error("protobuf payload length out of bounds")]
    InvalidLength,
    /// Varint exceeded 10 bytes or ended mid-sequence.
    #[error("malformed or truncated protobuf varint")]
    InvalidVarint,
    /// Tag encoded field number 0 or an unsupported wire type (3, 4, 6, 7).
    #[error("invalid protobuf field tag or wire type")]
    InvalidTag,
    /// Fixed-width or length-delimited field extended past the payload end.
    #[error("truncated protobuf field payload")]
    TruncatedField,
}

/// Borrowed protobuf wire field value.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProtoFieldValue<'a> {
    /// Wire type 0: 64-bit unsigned varint.
    Varint(u64),
    /// Wire type 1: 8-byte fixed little-endian slice.
    Fixed64([u8; 8]),
    /// Wire type 2: length-delimited byte slice.
    Bytes(&'a [u8]),
    /// Wire type 5: 4-byte fixed little-endian slice.
    Fixed32([u8; 4]),
}

/// One decoded protobuf wire field `(field_number, value)`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProtoField<'a> {
    /// Non-zero protobuf field number (`tag >> 3`).
    pub field_number: u64,
    /// Wire-typed field value.
    pub value: ProtoFieldValue<'a>,
}

/// Allocation-free cursor iterating over raw protobuf wire fields.
#[derive(Clone, Copy, Debug)]
pub struct ProtoWireReader<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> ProtoWireReader<'a> {
    /// Creates a bounded protobuf wire reader, rejecting empty or oversized inputs.
    ///
    /// # Errors
    ///
    /// Returns [`ProtoWireError::InvalidLength`] when `bytes` is empty or exceeds `max_bytes`.
    pub fn new(bytes: &'a [u8], max_bytes: usize) -> Result<Self, ProtoWireError> {
        if bytes.is_empty() || bytes.len() > max_bytes {
            return Err(ProtoWireError::InvalidLength);
        }
        Ok(Self { bytes, offset: 0 })
    }

    /// Reads the next wire field, returning `Ok(None)` cleanly at exact end-of-buffer.
    ///
    /// # Errors
    ///
    /// Returns [`ProtoWireError`] if a tag, varint, or field slice is malformed or truncated.
    pub fn next_field(&mut self) -> Result<Option<ProtoField<'a>>, ProtoWireError> {
        if self.offset >= self.bytes.len() {
            return Ok(None);
        }
        let tag = self.read_varint()?;
        let field_number = tag >> 3;
        let wire_type = tag & 0x07;
        if field_number == 0 || field_number > (1 << 29) - 1 {
            return Err(ProtoWireError::InvalidTag);
        }
        let value = match wire_type {
            0 => ProtoFieldValue::Varint(self.read_varint()?),
            1 => {
                let slice = self.take_slice(8)?;
                let raw: [u8; 8] = slice
                    .try_into()
                    .map_err(|_| ProtoWireError::TruncatedField)?;
                ProtoFieldValue::Fixed64(raw)
            }
            2 => {
                let len = usize::try_from(self.read_varint()?)
                    .map_err(|_| ProtoWireError::TruncatedField)?;
                ProtoFieldValue::Bytes(self.take_slice(len)?)
            }
            5 => {
                let slice = self.take_slice(4)?;
                let raw: [u8; 4] = slice
                    .try_into()
                    .map_err(|_| ProtoWireError::TruncatedField)?;
                ProtoFieldValue::Fixed32(raw)
            }
            _ => return Err(ProtoWireError::InvalidTag),
        };
        Ok(Some(ProtoField {
            field_number,
            value,
        }))
    }

    fn read_varint(&mut self) -> Result<u64, ProtoWireError> {
        let mut value = 0_u64;
        let mut shift = 0_u32;
        for idx in 0..10 {
            let byte = *self
                .bytes
                .get(self.offset)
                .ok_or(ProtoWireError::InvalidVarint)?;
            self.offset = self
                .offset
                .checked_add(1)
                .ok_or(ProtoWireError::InvalidVarint)?;
            if idx == 9 && (byte & 0xfe) != 0 {
                return Err(ProtoWireError::InvalidVarint);
            }
            let part = u64::from(byte & 0x7f)
                .checked_shl(shift)
                .ok_or(ProtoWireError::InvalidVarint)?;
            value |= part;
            if (byte & 0x80) == 0 {
                return Ok(value);
            }
            shift = shift.checked_add(7).ok_or(ProtoWireError::InvalidVarint)?;
        }
        Err(ProtoWireError::InvalidVarint)
    }

    fn take_slice(&mut self, len: usize) -> Result<&'a [u8], ProtoWireError> {
        let end = self
            .offset
            .checked_add(len)
            .ok_or(ProtoWireError::TruncatedField)?;
        let slice = self
            .bytes
            .get(self.offset..end)
            .ok_or(ProtoWireError::TruncatedField)?;
        self.offset = end;
        Ok(slice)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_varint_rejects_tenth_byte_overflow_bits() {
        let max_valid = [0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x01];
        let mut ok_reader = ProtoWireReader::new(&max_valid, 32).expect("valid reader");
        assert_eq!(ok_reader.read_varint(), Ok(1_u64 << 63));

        let overflow = [0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x02];
        let mut bad_reader = ProtoWireReader::new(&overflow, 32).expect("valid reader");
        assert_eq!(bad_reader.read_varint(), Err(ProtoWireError::InvalidVarint));
    }
}
