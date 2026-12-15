use super::{
    ArrayVec, CommandKind, CommandMetadata, Count, DeviceCommand, DeviceEvent, Duration,
    GattChannel, Information, MonotonicTimestamp, NotificationChunkByte, NotificationPayloadByte,
    ParserBufferByte, ParserDiagnosticEvent, ParserDroppedByte, ParserFrameByte,
    ParserQueuedOutput, PayloadBodyByte, PhantomData, ProtocolFamily, Quantity, SafetyClass,
    SemanticEvent, UnsupportedReason, VerificationStatus, fmt,
};

/// Current command capabilities for a resolved device/session.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Capabilities {
    supported_commands: CommandSet,
}

impl Capabilities {
    /// Creates capabilities from supported command kinds.
    #[must_use]
    pub const fn from_supported_commands<const N: usize>(commands: [CommandKind; N]) -> Self {
        Self {
            supported_commands: CommandSet::from_commands(commands),
        }
    }

    /// Returns whether the command kind is supported.
    #[must_use]
    pub const fn supports_command_kind(self, kind: CommandKind) -> bool {
        self.supported_commands.contains(kind)
    }

    /// Combines two capability sets.
    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self {
            supported_commands: CommandSet(self.supported_commands.0 | other.supported_commands.0),
        }
    }

    /// Checks whether a command is supported and returns metadata for it.
    ///
    /// # Errors
    ///
    /// Returns [`UnsupportedReason::CommandNotSupported`] when the command kind
    /// is absent from this capability set.
    pub const fn check_command(
        self,
        command: DeviceCommand,
    ) -> Result<CommandMetadata, UnsupportedReason> {
        let kind = command.kind();
        if self.supports_command_kind(kind) {
            Ok(command.metadata())
        } else {
            Err(UnsupportedReason::CommandNotSupported(kind))
        }
    }
}

/// Compact command-kind set.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct CommandSet(u64);

impl CommandSet {
    const fn from_commands<const N: usize>(commands: [CommandKind; N]) -> Self {
        let mut set = Self(0);
        let mut index = 0;
        while index < N {
            set = set.insert(commands[index]);
            index += 1;
        }
        set
    }

    const fn insert(self, kind: CommandKind) -> Self {
        Self(self.0 | kind.bit())
    }

    const fn contains(self, kind: CommandKind) -> bool {
        self.0 & kind.bit() != 0
    }
}

impl CommandKind {
    const fn bit(self) -> u64 {
        1u64 << (self as u16)
    }
}

/// Transport-independent parser resource limits.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ParserLimits {
    /// Maximum accepted logical frame length in bytes.
    pub max_frame_len: ParserFrameLen,

    /// Maximum buffered input length in bytes before a parser should shed data.
    pub max_buffered_len: ParserBufferedLen,

    /// Maximum queued outputs a parser should retain before yielding to host code.
    pub max_queued_outputs: ParserQueuedOutputCount,

    /// Parser timeout threshold in host monotonic milliseconds.
    pub timeout_ms: MonotonicTimestamp,
}

impl Default for ParserLimits {
    fn default() -> Self {
        Self {
            max_frame_len: ParserFrameLen::from_bytes(4_096),
            max_buffered_len: ParserBufferedLen::from_bytes(8_192),
            max_queued_outputs: ParserQueuedOutputCount::from_outputs(128),
            timeout_ms: MonotonicTimestamp::new(1_000),
        }
    }
}

impl ParserLimits {
    /// Validates that a claimed frame length is within the configured limit.
    ///
    /// # Errors
    ///
    /// Returns [`ParserError::OversizedFrame`] when `claimed` exceeds
    /// [`Self::max_frame_len`].
    pub const fn validate_frame_len(self, claimed: ParserFrameLen) -> Result<(), ParserError> {
        if claimed.is_at_most(self.max_frame_len) {
            Ok(())
        } else {
            Err(ParserError::OversizedFrame {
                claimed,
                max: self.max_frame_len,
            })
        }
    }
}

enum ProtocolSelectorUnit {}
enum ProtocolTagUnit {}
enum VescControllerIdUnit {}
enum BmsCellValuesPerPageUnit {}
enum BmsTemperatureValuesPerPageUnit {}
enum BmsPackIndexUnit {}
enum BmsHalfIndexUnit {}
enum BmsCellIndexUnit {}
enum BmsObservationIndexUnit {}

macro_rules! typed_protocol_value {
    ($name:ident, $unit:ident, $inner:ty, $doc:literal) => {
        #[doc = $doc]
        #[derive(Clone, Copy, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
        pub struct $name {
            value: $inner,
            _unit: PhantomData<fn() -> $unit>,
        }

        impl $name {
            /// Creates the typed protocol value.
            #[must_use]
            pub const fn new(value: $inner) -> Self {
                Self {
                    value,
                    _unit: PhantomData,
                }
            }

            /// Returns the underlying primitive value for FFI/rendering edges.
            #[must_use]
            pub const fn get(self) -> $inner {
                self.value
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.debug_tuple(stringify!($name)).field(&self.value).finish()
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.value.fmt(f)
            }
        }
    };
}

/// Bytes dropped while recovering from malformed or excessive parser input.
pub type ParserDroppedBytes = Quantity<Information, ParserDroppedByte, u64>;

impl ParserDroppedBytes {
    /// Creates a dropped parser byte count from bytes.
    #[must_use]
    pub const fn from_bytes(value: u64) -> Self {
        Self::from_unit_value(value)
    }

    /// Returns this dropped parser byte count in bytes.
    #[must_use]
    pub const fn as_bytes(self) -> u64 {
        self.unit_value()
    }

    /// Adds dropped bytes, saturating at `u64::MAX`.
    #[must_use]
    pub const fn saturating_add(self, other: Self) -> Self {
        Self::from_bytes(self.as_bytes().saturating_add(other.as_bytes()))
    }
}

/// Saturating count for one class of parser diagnostic event.
pub type ParserDiagnosticCount = Quantity<Count, ParserDiagnosticEvent, u64>;

impl ParserDiagnosticCount {
    /// Creates a parser diagnostic count from event count.
    #[must_use]
    pub const fn from_events(value: u64) -> Self {
        Self::from_unit_value(value)
    }

    /// Returns this parser diagnostic count as event count.
    #[must_use]
    pub const fn as_events(self) -> u64 {
        self.unit_value()
    }

    /// Adds one diagnostic event, saturating at `u64::MAX`.
    #[must_use]
    pub const fn next(self) -> Self {
        Self::from_events(self.as_events().saturating_add(1))
    }

    /// Adds diagnostic events, saturating at `u64::MAX`.
    #[must_use]
    pub const fn saturating_add(self, other: Self) -> Self {
        Self::from_events(self.as_events().saturating_add(other.as_events()))
    }
}

/// Size of one parser frame or claimed parser frame.
pub type ParserFrameLen = Quantity<Information, ParserFrameByte, usize>;

impl ParserFrameLen {
    /// Returns true when this frame length is less than or equal to another.
    #[must_use]
    pub const fn is_at_most(self, other: Self) -> bool {
        self.as_bytes() <= other.as_bytes()
    }
}

/// Maximum buffered parser input size.
pub type ParserBufferedLen = Quantity<Information, ParserBufferByte, usize>;

/// Maximum queued parser output count.
pub type ParserQueuedOutputCount = Quantity<Count, ParserQueuedOutput, usize>;

/// Default maximum outputs retained by whole-capture replay helpers.
pub const DEFAULT_REPLAY_OUTPUT_LIMIT: ParserQueuedOutputCount =
    ParserQueuedOutputCount::from_outputs(16_384);

impl ParserQueuedOutputCount {
    /// Creates a parser queued-output count from output count.
    #[must_use]
    pub const fn from_outputs(value: usize) -> Self {
        Self::from_unit_value(value)
    }

    /// Returns this parser queued-output count as output count.
    #[must_use]
    pub const fn as_outputs(self) -> usize {
        self.unit_value()
    }
}

/// Parser failure reason that can be counted without tying core to a protocol.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ParserError {
    /// A frame claimed or accumulated more bytes than allowed.
    OversizedFrame {
        /// Claimed or observed frame length.
        claimed: ParserFrameLen,

        /// Configured maximum accepted frame length.
        max: ParserFrameLen,
    },

    /// A frame checksum did not match its payload.
    BadChecksum,

    /// Input bytes could not form a valid frame.
    MalformedFrame,

    /// A parser deadline elapsed before the expected data arrived.
    Timeout {
        /// Elapsed monotonic milliseconds.
        elapsed_ms: MonotonicTimestamp,

        /// Timeout threshold in monotonic milliseconds.
        timeout_ms: MonotonicTimestamp,
    },

    /// A reply could not be matched to an in-flight request.
    UnmatchedReply,
}

/// Saturating parser diagnostics counters.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ParserDiagnostics {
    /// Bytes dropped while recovering from malformed or excessive input.
    pub dropped_bytes: ParserDroppedBytes,

    /// Parser resynchronization attempts.
    pub resyncs: ParserDiagnosticCount,

    /// Frames rejected because their checksum did not match.
    pub bad_checksums: ParserDiagnosticCount,

    /// Parser deadlines that elapsed before expected data arrived.
    pub timeouts: ParserDiagnosticCount,

    /// Frames rejected because they exceeded parser limits.
    pub oversized_frames: ParserDiagnosticCount,

    /// Frames rejected because their structure was invalid.
    pub malformed_frames: ParserDiagnosticCount,

    /// Replies that could not be matched to an in-flight request.
    pub unmatched_replies: ParserDiagnosticCount,
}

impl ParserDiagnostics {
    /// Adds dropped bytes using saturating arithmetic.
    pub const fn add_dropped_bytes(&mut self, count: ParserDroppedBytes) {
        self.dropped_bytes = self.dropped_bytes.saturating_add(count);
    }

    /// Records one parser resynchronization attempt.
    pub const fn record_resync(&mut self) {
        self.resyncs = self.resyncs.next();
    }

    /// Records one parser error in the corresponding diagnostics counter.
    pub const fn record_error(&mut self, error: ParserError) {
        match error {
            ParserError::OversizedFrame { .. } => {
                self.oversized_frames = self.oversized_frames.next();
            }
            ParserError::BadChecksum => {
                self.bad_checksums = self.bad_checksums.next();
            }
            ParserError::MalformedFrame => {
                self.malformed_frames = self.malformed_frames.next();
            }
            ParserError::Timeout { .. } => {
                self.timeouts = self.timeouts.next();
            }
            ParserError::UnmatchedReply => {
                self.unmatched_replies = self.unmatched_replies.next();
            }
        }
    }

    /// Merges another diagnostics snapshot using saturating arithmetic.
    pub const fn merge(&mut self, other: Self) {
        self.dropped_bytes = self.dropped_bytes.saturating_add(other.dropped_bytes);
        self.resyncs = self.resyncs.saturating_add(other.resyncs);
        self.bad_checksums = self.bad_checksums.saturating_add(other.bad_checksums);
        self.timeouts = self.timeouts.saturating_add(other.timeouts);
        self.oversized_frames = self.oversized_frames.saturating_add(other.oversized_frames);
        self.malformed_frames = self.malformed_frames.saturating_add(other.malformed_frames);
        self.unmatched_replies = self
            .unmatched_replies
            .saturating_add(other.unmatched_replies);
    }
}

/// Stable host-facing diagnostic counter snapshot.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct DiagnosticSnapshot {
    /// Bytes dropped while recovering from malformed or excessive input.
    pub dropped_bytes: ParserDroppedBytes,

    /// Parser resynchronization attempts.
    pub resyncs: ParserDiagnosticCount,

    /// Frames rejected because their checksum did not match.
    pub bad_checksums: ParserDiagnosticCount,

    /// Parser deadlines that elapsed before expected data arrived.
    pub timeouts: ParserDiagnosticCount,

    /// Frames rejected because they exceeded parser limits.
    pub oversized_frames: ParserDiagnosticCount,

    /// Frames rejected because their structure was invalid.
    pub malformed_frames: ParserDiagnosticCount,

    /// Replies that could not be matched to an in-flight request.
    pub unmatched_replies: ParserDiagnosticCount,
}

impl DiagnosticSnapshot {
    /// Creates a stable host-facing snapshot from parser diagnostics.
    #[must_use]
    pub const fn from_parser_diagnostics(diagnostics: ParserDiagnostics) -> Self {
        Self {
            dropped_bytes: diagnostics.dropped_bytes,
            resyncs: diagnostics.resyncs,
            bad_checksums: diagnostics.bad_checksums,
            timeouts: diagnostics.timeouts,
            oversized_frames: diagnostics.oversized_frames,
            malformed_frames: diagnostics.malformed_frames,
            unmatched_replies: diagnostics.unmatched_replies,
        }
    }

    /// Creates a diagnostic snapshot when the event carries diagnostics.
    #[must_use]
    pub const fn from_device_event(event: &DeviceEvent) -> Option<Self> {
        match event {
            DeviceEvent::Diagnostics(diagnostics) => {
                Some(Self::from_parser_diagnostics(*diagnostics))
            }
            DeviceEvent::LinkUp(_)
            | DeviceEvent::LinkDown
            | DeviceEvent::Tick { .. }
            | DeviceEvent::Telemetry(_)
            | DeviceEvent::ReadOnlyResponse(_)
            | DeviceEvent::ControlRefusal(_)
            | DeviceEvent::DiagnosticError(_) => None,
        }
    }
}

/// Stable host-facing parser error kind.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum DiagnosticErrorKind {
    /// A frame claimed or accumulated more bytes than allowed.
    OversizedFrame,

    /// A frame checksum did not match its payload.
    BadChecksum,

    /// Input bytes could not form a valid frame.
    MalformedFrame,

    /// A parser deadline elapsed before expected data arrived.
    Timeout,

    /// A reply could not be matched to an in-flight request.
    UnmatchedReply,
}

/// Stable host-facing parser error details.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DiagnosticError {
    /// Stable diagnostic error discriminator.
    pub kind: DiagnosticErrorKind,

    /// Claimed or observed frame length for oversized-frame errors.
    pub claimed_len: Option<ParserFrameLen>,

    /// Configured maximum frame length for oversized-frame errors.
    pub max_len: Option<ParserFrameLen>,

    /// Elapsed monotonic milliseconds for timeout errors.
    pub elapsed_ms: Option<MonotonicTimestamp>,

    /// Timeout threshold in monotonic milliseconds for timeout errors.
    pub timeout_ms: Option<MonotonicTimestamp>,
}

impl DiagnosticError {
    /// Creates stable host-facing error details from a parser error.
    #[must_use]
    pub const fn from_parser_error(error: ParserError) -> Self {
        match error {
            ParserError::OversizedFrame { claimed, max } => Self {
                kind: DiagnosticErrorKind::OversizedFrame,
                claimed_len: Some(claimed),
                max_len: Some(max),
                elapsed_ms: None,
                timeout_ms: None,
            },
            ParserError::BadChecksum => Self::without_details(DiagnosticErrorKind::BadChecksum),
            ParserError::MalformedFrame => {
                Self::without_details(DiagnosticErrorKind::MalformedFrame)
            }
            ParserError::Timeout {
                elapsed_ms,
                timeout_ms,
            } => Self {
                kind: DiagnosticErrorKind::Timeout,
                claimed_len: None,
                max_len: None,
                elapsed_ms: Some(elapsed_ms),
                timeout_ms: Some(timeout_ms),
            },
            ParserError::UnmatchedReply => {
                Self::without_details(DiagnosticErrorKind::UnmatchedReply)
            }
        }
    }

    const fn without_details(kind: DiagnosticErrorKind) -> Self {
        Self {
            kind,
            claimed_len: None,
            max_len: None,
            elapsed_ms: None,
            timeout_ms: None,
        }
    }
}

/// Size of one transport notification payload after capture/parser admission.
pub type NotificationByteLen = Quantity<Information, NotificationPayloadByte, usize>;

/// Replay split size for one notification chunk; zero preserves whole-notification replay.
pub type NotificationChunkLen = Quantity<Information, NotificationChunkByte, usize>;

impl NotificationChunkLen {
    /// Returns true when replay should preserve whole notifications.
    #[must_use]
    pub const fn is_whole(self) -> bool {
        self.as_bytes() == 0
    }
}

/// Size of a protocol payload body after selector/tag framing bytes are removed.
pub type PayloadBodyLen = Quantity<Information, PayloadBodyByte, usize>;

/// Number of semantic events emitted from one protocol ingest operation.
pub type SemanticEventCount = Quantity<Count, SemanticEvent, usize>;

typed_protocol_value!(
    ProtocolSelector,
    ProtocolSelectorUnit,
    u8,
    "Protocol selector or page identifier carried by a parsed family payload."
);

typed_protocol_value!(
    ProtocolTag,
    ProtocolTagUnit,
    u16,
    "Protocol tag or opcode carried by a parsed family payload."
);

typed_protocol_value!(
    VescControllerId,
    VescControllerIdUnit,
    u8,
    "VESC CAN controller identifier used for forwarded read-only requests."
);

typed_protocol_value!(
    BmsCellValuesPerPage,
    BmsCellValuesPerPageUnit,
    u8,
    "Cell-voltage value count decoded from a full BMS cell page."
);

typed_protocol_value!(
    BmsTemperatureValuesPerPage,
    BmsTemperatureValuesPerPageUnit,
    u8,
    "Temperature value count decoded from a full BMS temperature page."
);

typed_protocol_value!(
    BmsPackIndex,
    BmsPackIndexUnit,
    u8,
    "Zero-based BMS pack index inferred from protocol page metadata."
);

typed_protocol_value!(
    BmsHalfIndex,
    BmsHalfIndexUnit,
    u8,
    "Zero-based BMS half-pack index inferred from protocol page metadata."
);

typed_protocol_value!(
    BmsCellIndex,
    BmsCellIndexUnit,
    u16,
    "Zero-based BMS cell index represented by a decoded cell page."
);

typed_protocol_value!(
    BmsObservationIndex,
    BmsObservationIndexUnit,
    u16,
    "Zero-based stable BMS observation index assigned by a protocol decoder without asserting pack topology."
);

/// Bounded notification evidence shared by protocol ingest outcomes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NotificationEvidence {
    /// Protocol family that accepted or classified the bytes.
    pub family: ProtocolFamily,

    /// Logical protocol channel used for session ingest.
    pub channel: GattChannel,

    /// Host monotonic receive timestamp.
    pub monotonic_ms: MonotonicTimestamp,

    /// Number of notification bytes observed.
    pub len: NotificationByteLen,
}

impl NotificationEvidence {
    /// Creates notification evidence for outcomes whose semantic variant owns
    /// any retained payload separately.
    #[must_use]
    pub const fn new(
        family: ProtocolFamily,
        channel: GattChannel,
        len: NotificationByteLen,
        monotonic_ms: MonotonicTimestamp,
    ) -> Self {
        Self {
            family,
            channel,
            monotonic_ms,
            len,
        }
    }
}

/// Maximum raw notification bytes retained for unknown or partially understood
/// protocol evidence.
pub const MAX_RETAINED_NOTIFICATION_PAYLOAD_BYTES: usize = 4_096;

const INLINE_RETAINED_NOTIFICATION_PAYLOAD_BYTES: usize = 36;

/// Small retained payload storage for parser paths that should not allocate.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InlineRetainedNotificationPayload {
    len: u8,
    bytes: [u8; INLINE_RETAINED_NOTIFICATION_PAYLOAD_BYTES],
}

impl InlineRetainedNotificationPayload {
    fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let mut retained = Self {
            len: u8::try_from(bytes.len()).ok()?,
            bytes: [0; INLINE_RETAINED_NOTIFICATION_PAYLOAD_BYTES],
        };
        retained.bytes[..bytes.len()].copy_from_slice(bytes);
        Some(retained)
    }

    fn as_slice(&self) -> &[u8] {
        &self.bytes[..usize::from(self.len)]
    }
}

/// Bounded raw payload retained when protocol bytes are not fully understood.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RetainedNotificationPayload {
    /// No raw payload was available to retain.
    Empty,

    /// Small bounded raw payload retained inline on hot parser paths.
    Inline(InlineRetainedNotificationPayload),

    /// Bounded raw payload retained for later investigation.
    Bytes(Box<ArrayVec<u8, MAX_RETAINED_NOTIFICATION_PAYLOAD_BYTES>>),
}

impl RetainedNotificationPayload {
    /// Creates an empty retained payload.
    #[must_use]
    pub fn empty() -> Self {
        Self::Empty
    }

    /// Copies bounded raw payload bytes for later protocol investigation.
    #[must_use]
    pub fn from_bytes(bytes: &[u8]) -> Self {
        if bytes.is_empty() {
            return Self::Empty;
        }

        if bytes.len() <= INLINE_RETAINED_NOTIFICATION_PAYLOAD_BYTES
            && let Some(retained) = InlineRetainedNotificationPayload::from_bytes(bytes)
        {
            return Self::Inline(retained);
        }

        Self::Bytes(Box::new(
            bytes
                .iter()
                .copied()
                .take(MAX_RETAINED_NOTIFICATION_PAYLOAD_BYTES)
                .collect(),
        ))
    }

    /// Returns the retained payload bytes.
    #[must_use]
    pub fn as_slice(&self) -> &[u8] {
        match self {
            Self::Empty => &[],
            Self::Inline(bytes) => bytes.as_slice(),
            Self::Bytes(bytes) => bytes.as_slice(),
        }
    }

    /// Returns the number of raw bytes retained.
    #[must_use]
    pub fn len(&self) -> usize {
        self.as_slice().len()
    }

    /// Returns whether no raw bytes were retained.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.as_slice().is_empty()
    }
}

impl Default for RetainedNotificationPayload {
    fn default() -> Self {
        Self::empty()
    }
}

/// Reason a notification did not enter a family-owned decoder path.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IgnoredNotificationReason {
    /// Notification arrived on a channel the selected protocol does not consume.
    WrongChannel,

    /// Notification could not be associated with a supported protocol family.
    UnsupportedFamily,

    /// Notification was classified to a family but not to a supported channel.
    UnsupportedChannel,

    /// Notification was accepted by a known family but no semantic mapping exists yet.
    AcceptedButUnmapped,

    /// Notification advanced frame-boundary search without completing a frame.
    SeekingFrameBoundary,

    /// Notification was classified and intentionally dropped by policy.
    IntentionallyDropped,
}

/// Bounded evidence for notifications that were explicitly ignored.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IgnoredNotificationEvidence {
    /// Protocol family when classification got that far.
    pub family: Option<ProtocolFamily>,

    /// Logical protocol channel used for session ingest.
    pub channel: GattChannel,

    /// Host monotonic receive timestamp.
    pub monotonic_ms: MonotonicTimestamp,

    /// Number of notification bytes observed.
    pub len: NotificationByteLen,

    /// Bounded raw payload retained to identify ignored bytes in captures.
    pub retained_payload: RetainedNotificationPayload,
}

impl IgnoredNotificationEvidence {
    /// Creates ignored-notification evidence when the caller only has a
    /// previously measured byte length.
    #[must_use]
    pub fn new(
        family: Option<ProtocolFamily>,
        channel: GattChannel,
        len: NotificationByteLen,
        monotonic_ms: MonotonicTimestamp,
    ) -> Self {
        Self {
            family,
            channel,
            monotonic_ms,
            len,
            retained_payload: RetainedNotificationPayload::empty(),
        }
    }

    /// Creates bounded ignored-notification evidence with retained raw bytes.
    #[must_use]
    pub fn with_retained_payload(
        family: Option<ProtocolFamily>,
        channel: GattChannel,
        bytes: &[u8],
        monotonic_ms: MonotonicTimestamp,
    ) -> Self {
        Self {
            family,
            channel,
            monotonic_ms,
            len: NotificationByteLen::from_bytes(bytes.len()),
            retained_payload: RetainedNotificationPayload::from_bytes(bytes),
        }
    }
}

/// Bounded evidence for protocol payloads that are known but intentionally not
/// decoded as stable telemetry yet.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PayloadClassifier {
    /// Protocol selector/page id.
    Selector(ProtocolSelector),

    /// Protocol tag/opcode.
    Tag(ProtocolTag),
}

impl PayloadClassifier {
    /// Creates selector-based payload evidence.
    #[must_use]
    pub const fn selector(selector: ProtocolSelector) -> Self {
        Self::Selector(selector)
    }

    /// Creates tag-based payload evidence.
    #[must_use]
    pub const fn tag(tag: ProtocolTag) -> Self {
        Self::Tag(tag)
    }

    /// Returns the selector value when this evidence is selector-based.
    #[must_use]
    pub const fn selector_value(self) -> Option<ProtocolSelector> {
        match self {
            Self::Selector(selector) => Some(selector),
            Self::Tag(_) => None,
        }
    }

    /// Returns the tag value when this evidence is tag-based.
    #[must_use]
    pub const fn tag_value(self) -> Option<ProtocolTag> {
        match self {
            Self::Selector(_) => None,
            Self::Tag(tag) => Some(tag),
        }
    }
}

/// Bounded evidence for protocol payloads that are known but intentionally not
/// decoded as stable telemetry yet.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReservedPayloadEvidence {
    /// Typed payload classifier for the family.
    pub classifier: PayloadClassifier,

    /// Length of the classified body.
    pub body_len: PayloadBodyLen,

    /// Bounded raw payload bytes retained for later semantic mapping.
    pub retained_payload: RetainedNotificationPayload,

    /// Verification status for this reserved-payload classification.
    pub verification: VerificationStatus,
}

/// Bounded evidence for a known-family payload that still has no stable parser
/// mapping.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ParserGapEvidence {
    /// Typed payload classifier for the family.
    pub classifier: PayloadClassifier,

    /// Length of the unparsed body.
    pub body_len: PayloadBodyLen,

    /// Bounded raw payload bytes retained for later semantic mapping.
    pub retained_payload: RetainedNotificationPayload,
}

/// Typed result of feeding one transport notification into a protocol decoder.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum NotificationIngestOutcome {
    /// The notification produced one or more semantic session events.
    SemanticEvents {
        /// Bounded notification evidence.
        notification: NotificationEvidence,

        /// Number of semantic events produced by this ingest step.
        event_count: SemanticEventCount,
    },

    /// The protocol accepted the bytes but is still waiting for a complete
    /// frame/message.
    BufferedFragment(NotificationEvidence),

    /// The protocol produced parser diagnostics for the notification.
    ParserDiagnostic {
        /// Bounded notification evidence.
        notification: NotificationEvidence,

        /// Parser error emitted for this ingest step.
        error: ParserError,
    },

    /// The protocol recognized the payload as known/reserved evidence.
    KnownReserved {
        /// Bounded notification evidence.
        notification: NotificationEvidence,

        /// Reserved payload evidence with any retained bytes needed for later mapping.
        payload: ReservedPayloadEvidence,
    },

    /// The protocol family accepted the notification but lacks a stable mapping
    /// for the payload.
    ParserGap {
        /// Bounded notification evidence.
        notification: NotificationEvidence,

        /// Parser-gap evidence with retained bytes needed for later mapping.
        gap: ParserGapEvidence,
    },

    /// The session explicitly ignored the notification.
    Ignored {
        /// Bounded ignored-notification evidence.
        evidence: IgnoredNotificationEvidence,

        /// Reason the notification did not enter a decoder path.
        reason: IgnoredNotificationReason,
    },
}

impl NotificationIngestOutcome {
    /// Creates a semantic-events outcome.
    #[must_use]
    pub const fn semantic_events(
        family: ProtocolFamily,
        channel: GattChannel,
        len: NotificationByteLen,
        monotonic_ms: MonotonicTimestamp,
        event_count: SemanticEventCount,
    ) -> Self {
        Self::SemanticEvents {
            notification: NotificationEvidence::new(family, channel, len, monotonic_ms),
            event_count,
        }
    }

    /// Creates an accepted buffered-fragment outcome.
    #[must_use]
    pub const fn buffered_fragment(
        family: ProtocolFamily,
        channel: GattChannel,
        len: NotificationByteLen,
        monotonic_ms: MonotonicTimestamp,
    ) -> Self {
        Self::BufferedFragment(NotificationEvidence::new(
            family,
            channel,
            len,
            monotonic_ms,
        ))
    }

    /// Creates a parser-diagnostic outcome.
    #[must_use]
    pub const fn parser_diagnostic(
        family: ProtocolFamily,
        channel: GattChannel,
        len: NotificationByteLen,
        monotonic_ms: MonotonicTimestamp,
        error: ParserError,
    ) -> Self {
        Self::ParserDiagnostic {
            notification: NotificationEvidence::new(family, channel, len, monotonic_ms),
            error,
        }
    }

    /// Creates a known-reserved payload outcome.
    #[must_use]
    pub const fn known_reserved(
        family: ProtocolFamily,
        channel: GattChannel,
        len: NotificationByteLen,
        monotonic_ms: MonotonicTimestamp,
        payload: ReservedPayloadEvidence,
    ) -> Self {
        Self::KnownReserved {
            notification: NotificationEvidence::new(family, channel, len, monotonic_ms),
            payload,
        }
    }

    /// Creates a parser-gap outcome.
    #[must_use]
    pub const fn parser_gap(
        family: ProtocolFamily,
        channel: GattChannel,
        len: NotificationByteLen,
        monotonic_ms: MonotonicTimestamp,
        gap: ParserGapEvidence,
    ) -> Self {
        Self::ParserGap {
            notification: NotificationEvidence::new(family, channel, len, monotonic_ms),
            gap,
        }
    }

    /// Creates an ignored wrong-channel notification outcome.
    #[must_use]
    pub fn ignored_wrong_channel(
        channel: GattChannel,
        len: NotificationByteLen,
        monotonic_ms: MonotonicTimestamp,
    ) -> Self {
        Self::Ignored {
            evidence: IgnoredNotificationEvidence::new(None, channel, len, monotonic_ms),
            reason: IgnoredNotificationReason::WrongChannel,
        }
    }

    /// Creates an ignored wrong-channel notification outcome for a known family.
    #[must_use]
    pub fn wrong_channel_for_family(
        family: ProtocolFamily,
        channel: GattChannel,
        len: NotificationByteLen,
        monotonic_ms: MonotonicTimestamp,
    ) -> Self {
        Self::Ignored {
            evidence: IgnoredNotificationEvidence::new(Some(family), channel, len, monotonic_ms),
            reason: IgnoredNotificationReason::WrongChannel,
        }
    }

    /// Creates a known-family wrong-channel outcome with retained raw bytes.
    #[must_use]
    pub fn wrong_channel_for_family_bytes(
        family: ProtocolFamily,
        channel: GattChannel,
        bytes: &[u8],
        monotonic_ms: MonotonicTimestamp,
    ) -> Self {
        Self::Ignored {
            evidence: IgnoredNotificationEvidence::with_retained_payload(
                Some(family),
                channel,
                bytes,
                monotonic_ms,
            ),
            reason: IgnoredNotificationReason::WrongChannel,
        }
    }

    /// Creates an ignored unsupported-family notification outcome.
    #[must_use]
    pub fn unsupported_family(
        channel: GattChannel,
        len: NotificationByteLen,
        monotonic_ms: MonotonicTimestamp,
    ) -> Self {
        Self::Ignored {
            evidence: IgnoredNotificationEvidence::new(None, channel, len, monotonic_ms),
            reason: IgnoredNotificationReason::UnsupportedFamily,
        }
    }

    /// Creates an ignored unsupported-channel notification outcome.
    #[must_use]
    pub fn unsupported_channel(
        family: ProtocolFamily,
        channel: GattChannel,
        len: NotificationByteLen,
        monotonic_ms: MonotonicTimestamp,
    ) -> Self {
        Self::Ignored {
            evidence: IgnoredNotificationEvidence::new(Some(family), channel, len, monotonic_ms),
            reason: IgnoredNotificationReason::UnsupportedChannel,
        }
    }

    /// Creates an accepted-but-unmapped notification outcome.
    #[must_use]
    pub fn accepted_but_unmapped(
        family: ProtocolFamily,
        channel: GattChannel,
        len: NotificationByteLen,
        monotonic_ms: MonotonicTimestamp,
    ) -> Self {
        Self::Ignored {
            evidence: IgnoredNotificationEvidence::new(Some(family), channel, len, monotonic_ms),
            reason: IgnoredNotificationReason::AcceptedButUnmapped,
        }
    }

    /// Creates an accepted-but-unmapped outcome with retained raw bytes.
    #[must_use]
    pub fn accepted_but_unmapped_bytes(
        family: ProtocolFamily,
        channel: GattChannel,
        bytes: &[u8],
        monotonic_ms: MonotonicTimestamp,
    ) -> Self {
        Self::Ignored {
            evidence: IgnoredNotificationEvidence::with_retained_payload(
                Some(family),
                channel,
                bytes,
                monotonic_ms,
            ),
            reason: IgnoredNotificationReason::AcceptedButUnmapped,
        }
    }

    /// Creates a frame-boundary-search outcome with retained raw bytes.
    #[must_use]
    pub fn seeking_frame_boundary(
        family: ProtocolFamily,
        channel: GattChannel,
        bytes: &[u8],
        monotonic_ms: MonotonicTimestamp,
    ) -> Self {
        Self::Ignored {
            evidence: IgnoredNotificationEvidence::with_retained_payload(
                Some(family),
                channel,
                bytes,
                monotonic_ms,
            ),
            reason: IgnoredNotificationReason::SeekingFrameBoundary,
        }
    }

    /// Creates an intentionally dropped notification outcome.
    #[must_use]
    pub fn intentionally_dropped(
        family: ProtocolFamily,
        channel: GattChannel,
        len: NotificationByteLen,
        monotonic_ms: MonotonicTimestamp,
    ) -> Self {
        Self::Ignored {
            evidence: IgnoredNotificationEvidence::new(Some(family), channel, len, monotonic_ms),
            reason: IgnoredNotificationReason::IntentionallyDropped,
        }
    }
}

/// Transport-independent request target used for correlation.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum RequestTarget {
    /// Direct request to the connected controller/device.
    #[default]
    Local,

    /// Request forwarded to a VESC CAN controller id.
    VescCanController {
        /// VESC CAN controller id.
        controller_id: VescControllerId,
    },
}

/// Transport-independent key used to correlate a scheduled request.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct RequestKey {
    /// Command kind represented by this request.
    pub command: CommandKind,

    /// Transport-independent target represented by this request.
    pub target: RequestTarget,
}

impl RequestKey {
    /// Creates a request key from a command kind.
    #[must_use]
    pub const fn new(command: CommandKind) -> Self {
        Self::for_target(command, RequestTarget::Local)
    }

    /// Creates a request key from a command kind and explicit target.
    #[must_use]
    pub const fn for_target(command: CommandKind, target: RequestTarget) -> Self {
        Self { command, target }
    }
}

/// Retry, timeout, and pacing policy for one scheduled request.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RequestPolicy {
    /// Deadline duration for one attempt.
    pub timeout: Duration,

    /// Maximum retries after the first attempt.
    pub max_retries: u8,

    /// Minimum interval between starts for the same key.
    pub min_interval: Duration,
}

impl Default for RequestPolicy {
    fn default() -> Self {
        Self {
            timeout: Duration::from_milliseconds(1_000),
            max_retries: 0,
            min_interval: Duration::from_milliseconds(0),
        }
    }
}

/// Active scheduled request state.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ScheduledRequest {
    /// Request correlation key.
    pub key: RequestKey,

    /// Request scheduling policy.
    pub policy: RequestPolicy,

    /// Monotonic start time for the current attempt.
    pub started_at_ms: MonotonicTimestamp,

    /// Zero-based retry count for the current attempt.
    pub retries: u8,
}

impl ScheduledRequest {
    const fn attempts(self) -> u8 {
        self.retries.saturating_add(1)
    }
}

/// Reason a request could not be started.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RequestStartError {
    /// Another ambiguous request is already awaiting a reply.
    Busy {
        /// Key for the active request.
        key: RequestKey,
    },

    /// The request key is still inside its pacing interval.
    Pacing {
        /// Earliest monotonic time when the request can be started.
        ready_at_ms: MonotonicTimestamp,
    },

    /// No active request can be retried.
    NoActiveRequest,
}

/// Decision returned when advancing request time.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RequestTick {
    /// No request is currently active.
    Idle,

    /// The active request has not reached its deadline.
    Waiting,

    /// The active request reached its deadline and may be retried.
    Retry {
        /// Request key eligible for retry.
        key: RequestKey,

        /// One-based retry attempt number.
        attempt: u8,
    },

    /// The active request reached its deadline and has no retries remaining.
    TimedOut {
        /// Request key that timed out.
        key: RequestKey,

        /// Total attempts including the initial attempt.
        attempts: u8,
    },
}

/// Result of correlating a reply with the active request.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CorrelationResult {
    /// Reply matched the active request and cleared the slot.
    Matched {
        /// Matched request key.
        key: RequestKey,

        /// Total attempts including the initial attempt.
        attempts: u8,
    },

    /// Reply did not match the active request, or no request was active.
    Unmatched {
        /// Reply key that could not be matched.
        key: RequestKey,
    },
}

/// One-slot request tracker for ambiguous protocol replies.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RequestTracker {
    in_flight: Option<ScheduledRequest>,
    last_started: Option<(RequestKey, MonotonicTimestamp)>,
}

impl RequestTracker {
    /// Returns the active in-flight request, if any.
    #[must_use]
    pub const fn in_flight(self) -> Option<ScheduledRequest> {
        self.in_flight
    }

    /// Starts a request if no ambiguous request is active and pacing allows it.
    ///
    /// # Errors
    ///
    /// Returns [`RequestStartError::Busy`] when an earlier request is still
    /// active, or [`RequestStartError::Pacing`] when the key is inside its
    /// minimum start interval.
    pub fn start(
        &mut self,
        key: RequestKey,
        policy: RequestPolicy,
        now_ms: MonotonicTimestamp,
    ) -> Result<(), RequestStartError> {
        if let Some(active) = self.in_flight {
            return Err(RequestStartError::Busy { key: active.key });
        }

        if let Some((last_key, started_at_ms)) = self.last_started {
            let ready_at_ms = started_at_ms.saturating_add_duration(policy.min_interval);
            if last_key == key && now_ms < ready_at_ms {
                return Err(RequestStartError::Pacing { ready_at_ms });
            }
        }

        self.in_flight = Some(ScheduledRequest {
            key,
            policy,
            started_at_ms: now_ms,
            retries: 0,
        });
        self.last_started = Some((key, now_ms));
        Ok(())
    }

    /// Advances scheduler time and reports timeout or retry eligibility.
    #[must_use]
    pub const fn on_tick(self, now_ms: MonotonicTimestamp) -> RequestTick {
        let Some(active) = self.in_flight else {
            return RequestTick::Idle;
        };
        let deadline_ms = active
            .started_at_ms
            .saturating_add_duration(active.policy.timeout);
        if now_ms.get() < deadline_ms.get() {
            RequestTick::Waiting
        } else if active.retries < active.policy.max_retries {
            RequestTick::Retry {
                key: active.key,
                attempt: active.retries.saturating_add(1),
            }
        } else {
            RequestTick::TimedOut {
                key: active.key,
                attempts: active.attempts(),
            }
        }
    }

    /// Marks the active request retry as started at `now_ms`.
    ///
    /// # Errors
    ///
    /// Returns [`RequestStartError::NoActiveRequest`] when no request is
    /// active, or [`RequestStartError::Busy`] when no retries remain.
    pub const fn retry_started(
        &mut self,
        now_ms: MonotonicTimestamp,
    ) -> Result<(), RequestStartError> {
        let Some(mut active) = self.in_flight else {
            return Err(RequestStartError::NoActiveRequest);
        };
        if active.retries >= active.policy.max_retries {
            return Err(RequestStartError::Busy { key: active.key });
        }
        active.retries = active.retries.saturating_add(1);
        active.started_at_ms = now_ms;
        self.last_started = Some((active.key, now_ms));
        self.in_flight = Some(active);
        Ok(())
    }

    /// Correlates a reply key with the active request and updates diagnostics.
    pub fn correlate_reply(
        &mut self,
        key: RequestKey,
        diagnostics: &mut ParserDiagnostics,
    ) -> CorrelationResult {
        let Some(active) = self.in_flight else {
            diagnostics.record_error(ParserError::UnmatchedReply);
            return CorrelationResult::Unmatched { key };
        };

        if active.key == key {
            self.in_flight = None;
            CorrelationResult::Matched {
                key,
                attempts: active.attempts(),
            }
        } else {
            diagnostics.record_error(ParserError::UnmatchedReply);
            CorrelationResult::Unmatched { key }
        }
    }
}

/// Relative scheduling urgency for queued read-only requests.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum RequestUrgency {
    /// Routine polling work such as regular telemetry refreshes.
    Routine,

    /// Higher-value probes such as identity or capability refreshes.
    High,

    /// Critical read-only probes that should be sent before other queued work.
    Critical,
}

/// Number of higher-priority pops allowed before older queued work can age ahead.
pub const REQUEST_STARVATION_SKIP_THRESHOLD: u8 = 2;

/// Request staged in a bounded scheduler queue.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct QueuedRequest {
    /// Request correlation key.
    pub key: RequestKey,

    /// Request scheduling policy.
    pub policy: RequestPolicy,

    /// Relative scheduling urgency.
    pub urgency: RequestUrgency,
}

impl QueuedRequest {
    /// Creates a queued request with routine urgency.
    #[must_use]
    pub const fn new(key: RequestKey, policy: RequestPolicy) -> Self {
        Self::with_urgency(key, policy, RequestUrgency::Routine)
    }

    /// Creates a queued request with explicit urgency.
    #[must_use]
    pub const fn with_urgency(
        key: RequestKey,
        policy: RequestPolicy,
        urgency: RequestUrgency,
    ) -> Self {
        Self {
            key,
            policy,
            urgency,
        }
    }
}

/// Reason a request could not be queued.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RequestQueueError {
    /// The queue has no free slots.
    Full {
        /// Queue capacity in requests.
        capacity: usize,
    },

    /// A request with the same key is already queued.
    DuplicateKey {
        /// Duplicate request key.
        key: RequestKey,
    },
}

/// Per-urgency scheduler counters.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RequestUrgencyCounters {
    /// Routine request count.
    pub routine: u64,

    /// High-priority request count.
    pub high: u64,

    /// Critical request count.
    pub critical: u64,
}

impl RequestUrgencyCounters {
    fn increment(&mut self, urgency: RequestUrgency) {
        match urgency {
            RequestUrgency::Routine => self.routine = self.routine.saturating_add(1),
            RequestUrgency::High => self.high = self.high.saturating_add(1),
            RequestUrgency::Critical => self.critical = self.critical.saturating_add(1),
        }
    }
}

/// Structured scheduler diagnostics for bounded request queues.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RequestSchedulerDiagnostics {
    /// Requests refused because a matching key was already queued.
    pub duplicate_refusals: u64,

    /// Requests refused because the queue was full.
    pub overflow_refusals: u64,

    /// Requests accepted by urgency.
    pub enqueued: RequestUrgencyCounters,

    /// Requests popped by urgency.
    pub dequeued: RequestUrgencyCounters,

    /// Starvation-aging promotions or interventions.
    pub starvation_aging_events: u64,
}

/// Fixed-capacity FIFO request queue.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RequestQueue<const N: usize> {
    entries: [Option<QueuedRequest>; N],
    len: usize,
}

impl<const N: usize> Default for RequestQueue<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> RequestQueue<N> {
    /// Creates an empty request queue.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            entries: [None; N],
            len: 0,
        }
    }

    /// Returns the queue capacity.
    #[must_use]
    pub const fn capacity(self) -> usize {
        N
    }

    /// Returns the number of queued requests.
    #[must_use]
    pub const fn len(self) -> usize {
        self.len
    }

    /// Returns whether the queue is empty.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.len == 0
    }

    /// Returns whether a request key is already queued.
    #[must_use]
    pub fn contains_key(self, key: RequestKey) -> bool {
        let mut index = 0;
        while index < self.len {
            if let Some(request) = self.entries[index]
                && request.key == key
            {
                return true;
            }
            index += 1;
        }
        false
    }

    /// Enqueues a request at the back of the queue.
    ///
    /// # Errors
    ///
    /// Returns [`RequestQueueError::DuplicateKey`] when the same key is already
    /// queued, or [`RequestQueueError::Full`] when the fixed capacity is
    /// exhausted.
    pub fn enqueue(&mut self, request: QueuedRequest) -> Result<(), RequestQueueError> {
        if self.contains_key(request.key) {
            return Err(RequestQueueError::DuplicateKey { key: request.key });
        }

        if self.len == N {
            return Err(RequestQueueError::Full { capacity: N });
        }

        self.entries[self.len] = Some(request);
        self.len += 1;
        Ok(())
    }

    /// Enqueues a request ahead of lower-urgency work.
    ///
    /// Requests with the same urgency retain FIFO order.
    ///
    /// # Errors
    ///
    /// Returns [`RequestQueueError::DuplicateKey`] when the same key is already
    /// queued, or [`RequestQueueError::Full`] when the fixed capacity is
    /// exhausted.
    pub fn enqueue_by_urgency(&mut self, request: QueuedRequest) -> Result<(), RequestQueueError> {
        self.enqueue_by_urgency_with_index(request).map(|_| ())
    }

    fn enqueue_by_urgency_with_index(
        &mut self,
        request: QueuedRequest,
    ) -> Result<usize, RequestQueueError> {
        if self.contains_key(request.key) {
            return Err(RequestQueueError::DuplicateKey { key: request.key });
        }

        if self.len == N {
            return Err(RequestQueueError::Full { capacity: N });
        }

        let insert_at = self
            .entries
            .iter()
            .take(self.len)
            .position(|entry| entry.is_some_and(|queued| request.urgency > queued.urgency))
            .unwrap_or(self.len);

        let mut move_from = self.len;
        while move_from > insert_at {
            self.entries[move_from] = self.entries[move_from - 1];
            move_from -= 1;
        }
        self.entries[insert_at] = Some(request);
        self.len += 1;
        Ok(insert_at)
    }

    /// Removes and returns the front request.
    pub const fn pop_next(&mut self) -> Option<QueuedRequest> {
        if self.len == 0 {
            return None;
        }

        let next = self.entries[0];
        let mut index = 1;
        while index < self.len {
            self.entries[index - 1] = self.entries[index];
            index += 1;
        }
        self.len -= 1;
        self.entries[self.len] = None;
        next
    }
}

/// Fixed-capacity request scheduler with observable diagnostics.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RequestScheduler<const N: usize> {
    queue: RequestQueue<N>,
    skip_counts: [u8; N],
    diagnostics: RequestSchedulerDiagnostics,
}

impl<const N: usize> Default for RequestScheduler<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> RequestScheduler<N> {
    /// Creates an empty request scheduler.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            queue: RequestQueue::new(),
            skip_counts: [0; N],
            diagnostics: RequestSchedulerDiagnostics {
                duplicate_refusals: 0,
                overflow_refusals: 0,
                enqueued: RequestUrgencyCounters {
                    routine: 0,
                    high: 0,
                    critical: 0,
                },
                dequeued: RequestUrgencyCounters {
                    routine: 0,
                    high: 0,
                    critical: 0,
                },
                starvation_aging_events: 0,
            },
        }
    }

    /// Returns scheduler diagnostics accumulated so far.
    #[must_use]
    pub const fn diagnostics(self) -> RequestSchedulerDiagnostics {
        self.diagnostics
    }

    /// Returns the number of queued requests.
    #[must_use]
    pub const fn len(self) -> usize {
        self.queue.len()
    }

    /// Returns whether the scheduler queue is empty.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.queue.is_empty()
    }

    /// Enqueues a request at FIFO priority while updating diagnostics.
    ///
    /// # Errors
    ///
    /// Returns the same refusal reason as [`RequestQueue::enqueue`].
    pub fn enqueue(&mut self, request: QueuedRequest) -> Result<(), RequestQueueError> {
        let previous_len = self.queue.len();
        let result = self.queue.enqueue(request);
        if result.is_ok() {
            self.skip_counts[previous_len] = 0;
        }
        self.record_enqueue_result(request, result)
    }

    /// Enqueues by urgency while updating diagnostics.
    ///
    /// # Errors
    ///
    /// Returns the same refusal reason as [`RequestQueue::enqueue_by_urgency`].
    pub fn enqueue_by_urgency(&mut self, request: QueuedRequest) -> Result<(), RequestQueueError> {
        let result = self.queue.enqueue_by_urgency_with_index(request);
        if let Ok(insert_at) = result {
            self.insert_skip_count(insert_at);
        }
        self.record_enqueue_result(request, result.map(|_| ()))
    }

    /// Removes and returns the next request while updating diagnostics.
    pub fn pop_next(&mut self) -> Option<QueuedRequest> {
        let selected = self.aged_pop_index()?;
        let request = self.remove_at(selected)?;
        if selected > 0 {
            self.diagnostics.starvation_aging_events =
                self.diagnostics.starvation_aging_events.saturating_add(1);
        }
        self.age_skipped_after_pop(selected);
        self.diagnostics.dequeued.increment(request.urgency);
        Some(request)
    }

    fn insert_skip_count(&mut self, insert_at: usize) {
        let mut move_from = self.queue.len().saturating_sub(1);
        while move_from > insert_at {
            self.skip_counts[move_from] = self.skip_counts[move_from - 1];
            move_from -= 1;
        }
        self.skip_counts[insert_at] = 0;
    }

    fn aged_pop_index(&self) -> Option<usize> {
        if self.queue.is_empty() {
            return None;
        }
        let mut index = 1;
        while index < self.queue.len() {
            if self.skip_counts[index] >= REQUEST_STARVATION_SKIP_THRESHOLD {
                return Some(index);
            }
            index += 1;
        }
        Some(0)
    }

    fn remove_at(&mut self, selected: usize) -> Option<QueuedRequest> {
        let request = self.queue.entries[selected]?;
        let mut index = selected + 1;
        while index < self.queue.len() {
            self.queue.entries[index - 1] = self.queue.entries[index];
            self.skip_counts[index - 1] = self.skip_counts[index];
            index += 1;
        }
        self.queue.len -= 1;
        self.queue.entries[self.queue.len] = None;
        self.skip_counts[self.queue.len] = 0;
        Some(request)
    }

    fn age_skipped_after_pop(&mut self, selected: usize) {
        for (index, skip_count) in self
            .skip_counts
            .iter_mut()
            .take(self.queue.len())
            .enumerate()
        {
            if index >= selected {
                *skip_count = skip_count.saturating_add(1);
            }
        }
    }

    fn record_enqueue_result(
        &mut self,
        request: QueuedRequest,
        result: Result<(), RequestQueueError>,
    ) -> Result<(), RequestQueueError> {
        match result {
            Ok(()) => {
                self.diagnostics.enqueued.increment(request.urgency);
                Ok(())
            }
            Err(RequestQueueError::DuplicateKey { key }) => {
                self.diagnostics.duplicate_refusals =
                    self.diagnostics.duplicate_refusals.saturating_add(1);
                Err(RequestQueueError::DuplicateKey { key })
            }
            Err(RequestQueueError::Full { capacity }) => {
                self.diagnostics.overflow_refusals =
                    self.diagnostics.overflow_refusals.saturating_add(1);
                Err(RequestQueueError::Full { capacity })
            }
        }
    }
}

/// One read-only request entry in a protocol polling plan.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PollRequest {
    /// Command kind to request.
    pub kind: CommandKind,

    /// Request scheduling policy.
    pub policy: RequestPolicy,

    /// Relative scheduling urgency.
    pub urgency: RequestUrgency,
}

impl PollRequest {
    /// Creates a poll request entry.
    #[must_use]
    pub const fn new(kind: CommandKind, policy: RequestPolicy, urgency: RequestUrgency) -> Self {
        Self {
            kind,
            policy,
            urgency,
        }
    }

    /// Converts this poll entry to a queued request.
    ///
    /// # Errors
    ///
    /// Returns [`PollingPlanError::UnsupportedCommand`] when the command is not
    /// read-only.
    pub const fn to_queued_request(self) -> Result<QueuedRequest, PollingPlanError> {
        let safety_class = self.kind.safety_class();
        if match safety_class {
            SafetyClass::ReadOnly => true,
            _ => false,
        } {
            Ok(QueuedRequest::with_urgency(
                RequestKey::new(self.kind),
                self.policy,
                self.urgency,
            ))
        } else {
            Err(PollingPlanError::UnsupportedCommand {
                kind: self.kind,
                safety_class,
            })
        }
    }
}

/// Reason a polling plan could not be enqueued.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PollingPlanError {
    /// Polling plans may only contain read-only commands.
    UnsupportedCommand {
        /// Rejected command kind.
        kind: CommandKind,

        /// Safety class that made the command unsupported for polling.
        safety_class: SafetyClass,
    },

    /// The destination queue refused a request.
    Queue(RequestQueueError),
}

/// Fixed protocol polling plan.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PollingPlan<const N: usize> {
    items: [PollRequest; N],
}

impl<const N: usize> PollingPlan<N> {
    /// Creates a polling plan from fixed poll entries.
    #[must_use]
    pub const fn new(items: [PollRequest; N]) -> Self {
        Self { items }
    }

    /// Returns the plan entries.
    #[must_use]
    pub const fn items(self) -> [PollRequest; N] {
        self.items
    }

    /// Enqueues the plan into a bounded request queue.
    ///
    /// # Errors
    ///
    /// Returns [`PollingPlanError::UnsupportedCommand`] for non-read-only plan
    /// entries, or [`PollingPlanError::Queue`] when the destination queue
    /// refuses a converted request.
    pub fn enqueue_into<const Q: usize>(
        self,
        queue: &mut RequestQueue<Q>,
    ) -> Result<(), PollingPlanError> {
        for item in self.items {
            queue
                .enqueue_by_urgency(item.to_queued_request()?)
                .map_err(PollingPlanError::Queue)?;
        }
        Ok(())
    }
}

/// Transport write behavior requested by a protocol session.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WriteMode {
    /// Write with transport-level acknowledgement.
    WithResponse,

    /// Write without transport-level acknowledgement.
    WithoutResponse,
}

/// Where a measured value came from.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ValueSource {
    /// Value was reported directly by the device.
    Reported,

    /// Value was calculated by Cutout from other known values.
    Calculated,

    /// Value was estimated by Cutout from incomplete evidence.
    Estimated,
}

/// Confidence or usability of a measured value.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ValueQuality {
    /// Value is directly supported by observed protocol data.
    Known,

    /// Value is inferred from partial, model-specific, or less direct evidence.
    Inferred,
}

/// A value with source and quality metadata.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Measured<T> {
    /// Fixed-unit value.
    pub value: T,

    /// Source of the value.
    pub source: ValueSource,

    /// Quality of the value.
    pub quality: ValueQuality,

    /// Verification state for the decoded value.
    pub verification: VerificationStatus,
}

impl<T> Measured<T> {
    /// Creates a known value reported directly by the device.
    #[must_use]
    pub const fn reported(value: T) -> Self {
        Self {
            value,
            source: ValueSource::Reported,
            quality: ValueQuality::Known,
            verification: VerificationStatus::HardwareVerified,
        }
    }

    /// Creates a value calculated from other known values.
    #[must_use]
    pub const fn calculated(value: T) -> Self {
        Self {
            value,
            source: ValueSource::Calculated,
            quality: ValueQuality::Known,
            verification: VerificationStatus::Inferred,
        }
    }

    /// Creates a value estimated from incomplete evidence.
    #[must_use]
    pub const fn estimated(value: T) -> Self {
        Self {
            value,
            source: ValueSource::Estimated,
            quality: ValueQuality::Inferred,
            verification: VerificationStatus::Inferred,
        }
    }

    /// Transforms the underlying value while keeping provenance metadata.
    #[must_use]
    pub fn map_value<U>(self, f: impl FnOnce(T) -> U) -> Measured<U> {
        Measured {
            value: f(self.value),
            source: self.source,
            quality: self.quality,
            verification: self.verification,
        }
    }
}
