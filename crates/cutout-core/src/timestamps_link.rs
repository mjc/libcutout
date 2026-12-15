use super::{Byte, Duration, Information, Quantity, Uuid, fmt};

/// Monotonic timestamp supplied by the host.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct MonotonicTimestamp(u64);

impl MonotonicTimestamp {
    /// Creates a monotonic timestamp from milliseconds.
    #[must_use]
    pub const fn from_milliseconds(value: u64) -> Self {
        Self(value)
    }

    /// Creates a monotonic timestamp from milliseconds.
    #[must_use]
    pub const fn new(value: u64) -> Self {
        Self::from_milliseconds(value)
    }

    /// Returns the timestamp as milliseconds.
    #[must_use]
    pub const fn as_milliseconds(self) -> u64 {
        self.0
    }

    /// Returns the timestamp as milliseconds.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.as_milliseconds()
    }

    /// Adds a duration to this timestamp, saturating at `u64::MAX`.
    #[must_use]
    pub const fn saturating_add_duration(self, duration: Duration) -> Self {
        Self::from_milliseconds(self.0.saturating_add(duration.as_milliseconds()))
    }

    /// Returns the elapsed duration between this timestamp and an earlier one.
    #[must_use]
    pub const fn saturating_duration_since(self, earlier: Self) -> Duration {
        Duration::from_milliseconds(self.0.saturating_sub(earlier.0))
    }
}

impl fmt::Display for MonotonicTimestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// Wall-clock timestamp represented as Unix epoch milliseconds.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct WallClockUnixTimestamp(u64);

impl WallClockUnixTimestamp {
    /// Creates a wall-clock timestamp from Unix epoch milliseconds.
    #[must_use]
    pub const fn from_milliseconds(value: u64) -> Self {
        Self(value)
    }

    /// Creates a wall-clock timestamp from Unix epoch milliseconds.
    #[must_use]
    pub const fn new(value: u64) -> Self {
        Self::from_milliseconds(value)
    }

    /// Returns the timestamp as Unix epoch milliseconds.
    #[must_use]
    pub const fn as_milliseconds(self) -> u64 {
        self.0
    }

    /// Returns the timestamp as Unix epoch milliseconds.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.as_milliseconds()
    }
}

impl fmt::Display for WallClockUnixTimestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// Maximum payload bytes accepted for a single GATT write value.
pub const MAX_TRANSPORT_WRITE_LEN: usize = 512;

/// Payload bytes stored inline before falling back to an explicit large write.
pub const MAX_INLINE_TRANSPORT_WRITE_LEN: usize = 32;

/// Maximum payload accepted by a transport write.
pub type TransportWriteLimit = Quantity<Information, Byte, u16>;

/// Transport-independent identifier for a GATT characteristic or endpoint.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct GattChannel(Uuid);

impl GattChannel {
    /// Creates a channel identifier from its 16-byte representation.
    #[must_use]
    pub const fn from_bytes(bytes: [u8; 16]) -> Self {
        Self(Uuid::from_bytes(bytes))
    }

    /// Creates a channel identifier from a UUID.
    #[must_use]
    pub const fn from_uuid(uuid: Uuid) -> Self {
        Self(uuid)
    }

    /// Returns the channel identifier as raw bytes.
    #[must_use]
    pub const fn as_bytes(self) -> [u8; 16] {
        *self.0.as_bytes()
    }

    /// Returns the channel identifier as a UUID.
    #[must_use]
    pub const fn as_uuid(self) -> Uuid {
        self.0
    }
}

/// Host-observed link details supplied when a transport connects.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LinkInfo {
    /// Host monotonic connection timestamp.
    pub monotonic_ms: MonotonicTimestamp,

    /// Maximum write payload length reported by the host, when known.
    pub max_write_len: Option<TransportWriteLimit>,
}
