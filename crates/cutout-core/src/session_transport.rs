use super::{
    ArrayVec, ControlRefusal, CutoutSessionState, DEFAULT_REPLAY_OUTPUT_LIMIT, DeviceCommand,
    DiagnosticError, Error, GattChannel, LinkInfo, MAX_INLINE_TRANSPORT_WRITE_LEN,
    MAX_TRANSPORT_WRITE_LEN, MonotonicTimestamp, NotificationChunkLen, NotificationIngestOutcome,
    ParserDiagnostics, ParserQueuedOutputCount, PhoneDriveWrite, ReadOnlyResponse, RequestTarget,
    SemanticEventCount, TelemetryDelta, TelemetrySnapshot, WriteMode,
};

/// Input supplied to a protocol session by the host.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SessionInput<'a> {
    /// The underlying transport link is available.
    LinkUp(LinkInfo),

    /// The underlying transport link is no longer available.
    LinkDown,

    /// Notification bytes received from a transport endpoint.
    Notification {
        /// Transport endpoint that produced the bytes.
        channel: GattChannel,

        /// GATT service that produced the bytes, when the host reported one.
        ///
        /// Protocols that do not bind a service ignore this. Backfire accepts
        /// telemetry only from its own service.
        service: Option<GattChannel>,

        /// Borrowed notification payload for this reactor step.
        bytes: &'a [u8],

        /// Host monotonic receive timestamp.
        monotonic_ms: MonotonicTimestamp,
    },

    /// Timer tick supplied by the host.
    Tick {
        /// Host monotonic tick timestamp.
        monotonic_ms: MonotonicTimestamp,
    },

    /// Command requested by the host application.
    Command(DeviceCommand),
}

/// Owned session input for transport hosts and cross-boundary callers.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum OwnedSessionInput {
    /// The underlying transport link is available.
    LinkUp {
        /// Host monotonic connection timestamp.
        monotonic_ms: MonotonicTimestamp,

        /// Maximum write payload length reported by the host, when known.
        max_write_len: Option<crate::TransportWriteLimit>,
    },

    /// The underlying transport link is no longer available.
    LinkDown,

    /// Notification bytes received from a transport endpoint.
    Notification {
        /// Transport endpoint that produced the bytes.
        channel: GattChannel,

        /// GATT service that produced the bytes, when the host reported one.
        service: Option<GattChannel>,

        /// Owned notification payload.
        bytes: Vec<u8>,

        /// Host monotonic receive timestamp.
        monotonic_ms: MonotonicTimestamp,
    },

    /// Timer tick supplied by the host.
    Tick {
        /// Host monotonic tick timestamp.
        monotonic_ms: MonotonicTimestamp,
    },

    /// Command requested by the host application.
    Command(DeviceCommand),

    /// Command requested by the host application at an explicit host timestamp.
    CommandAt {
        /// Typed command requested by the host application.
        command: DeviceCommand,

        /// Host monotonic command timestamp.
        monotonic_ms: MonotonicTimestamp,
    },
}

impl From<SessionInput<'_>> for OwnedSessionInput {
    fn from(input: SessionInput<'_>) -> Self {
        match input {
            SessionInput::LinkUp(link) => Self::LinkUp {
                monotonic_ms: link.monotonic_ms,
                max_write_len: link.max_write_len,
            },
            SessionInput::LinkDown => Self::LinkDown,
            SessionInput::Notification {
                channel,
                service,
                bytes,
                monotonic_ms,
            } => Self::Notification {
                channel,
                service,
                bytes: bytes.to_vec(),
                monotonic_ms,
            },
            SessionInput::Tick { monotonic_ms } => Self::Tick { monotonic_ms },
            SessionInput::Command(command) => Self::Command(command),
        }
    }
}

impl OwnedSessionInput {
    /// Borrows this owned input as a core session input for immediate reactor use.
    #[must_use]
    pub fn as_session_input(&self) -> SessionInput<'_> {
        match self {
            Self::LinkUp {
                monotonic_ms,
                max_write_len,
            } => SessionInput::LinkUp(LinkInfo {
                monotonic_ms: *monotonic_ms,
                max_write_len: *max_write_len,
            }),
            Self::LinkDown => SessionInput::LinkDown,
            Self::Notification {
                channel,
                service,
                bytes,
                monotonic_ms,
            } => SessionInput::Notification {
                channel: *channel,
                service: *service,
                bytes: bytes.as_slice(),
                monotonic_ms: *monotonic_ms,
            },
            Self::Tick { monotonic_ms } => SessionInput::Tick {
                monotonic_ms: *monotonic_ms,
            },
            Self::Command(command) | Self::CommandAt { command, .. } => {
                SessionInput::Command(*command)
            }
        }
    }

    /// Returns the host monotonic timestamp carried by this input, if any.
    #[must_use]
    pub const fn monotonic_ms(&self) -> Option<MonotonicTimestamp> {
        match self {
            Self::LinkUp { monotonic_ms, .. }
            | Self::Tick { monotonic_ms }
            | Self::Notification { monotonic_ms, .. }
            | Self::CommandAt { monotonic_ms, .. } => Some(*monotonic_ms),
            Self::Command(_) | Self::LinkDown => None,
        }
    }
}

/// Identity of one read-only application-discovery query within a connection attempt.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ApplicationQueryId(u64);

impl ApplicationQueryId {
    /// Creates a query identity allocated by its protocol owner.
    #[must_use]
    pub const fn new(value: u64) -> Self {
        Self(value)
    }
    /// Raw identity for the native receipt boundary.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// Native submission admission attached to every fragment of an application query.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ApplicationQueryWrite {
    /// Attempt-local query identity; the connection token is carried by the transport owner.
    pub id: ApplicationQueryId,
    /// Exclusive monotonic deadline for actual native submission.
    pub submit_before: MonotonicTimestamp,
}

/// Native evidence for one indexed fragment of an application query.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ApplicationQueryTransportStatus {
    /// Retained by the native transport without submitting bytes.
    Queued,
    /// This fragment was submitted to the native peripheral API.
    Submitted,
    /// This fragment was rejected before submission.
    Rejected,
    /// This fragment was cancelled before submission.
    Cancelled,
    /// The native write was invoked but its submission outcome cannot be established.
    SubmissionUnknown,
}

/// Bounded transport write payload.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WritePayload {
    storage: WritePayloadStorage,
    correlation: WritePayloadCorrelation,
}

// Most writes are untracked or carry a small settings ID. Larger discovery and
// drive admission metadata is boxed to preserve the ordinary inline payload size.
#[derive(Clone, Debug, Eq, PartialEq)]
enum WritePayloadCorrelation {
    Untracked,
    Operation(TransportOperationId),
    ApplicationQuery(Box<ApplicationQueryWrite>),
    PhoneDrive(Box<PhoneDriveWrite>),
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum WritePayloadStorage {
    Inline(ArrayVec<u8, MAX_INLINE_TRANSPORT_WRITE_LEN>),
    Large(Box<ArrayVec<u8, MAX_TRANSPORT_WRITE_LEN>>),
}

impl WritePayload {
    /// Creates a bounded write payload by copying bytes from a slice.
    ///
    /// # Errors
    ///
    /// Returns [`WritePayloadTooLong`] when `bytes` exceeds
    /// [`MAX_TRANSPORT_WRITE_LEN`].
    pub fn try_from_slice(bytes: &[u8]) -> Result<Self, WritePayloadTooLong> {
        if bytes.len() > MAX_TRANSPORT_WRITE_LEN {
            return Err(WritePayloadTooLong {
                len: bytes.len(),
                max: MAX_TRANSPORT_WRITE_LEN,
            });
        }

        if bytes.len() <= MAX_INLINE_TRANSPORT_WRITE_LEN {
            return Ok(Self {
                storage: WritePayloadStorage::Inline(
                    ArrayVec::<u8, MAX_INLINE_TRANSPORT_WRITE_LEN>::try_from(bytes).map_err(
                        |_| WritePayloadTooLong {
                            len: bytes.len(),
                            max: MAX_TRANSPORT_WRITE_LEN,
                        },
                    )?,
                ),
                correlation: WritePayloadCorrelation::Untracked,
            });
        }

        Ok(Self {
            storage: WritePayloadStorage::Large(Box::new(
                ArrayVec::<u8, MAX_TRANSPORT_WRITE_LEN>::try_from(bytes).map_err(|_| {
                    WritePayloadTooLong {
                        len: bytes.len(),
                        max: MAX_TRANSPORT_WRITE_LEN,
                    }
                })?,
            )),
            correlation: WritePayloadCorrelation::Untracked,
        })
    }

    /// Returns the write payload as bytes.
    #[must_use]
    pub fn as_slice(&self) -> &[u8] {
        match &self.storage {
            WritePayloadStorage::Inline(bytes) => bytes.as_slice(),
            WritePayloadStorage::Large(bytes) => bytes.as_slice(),
        }
    }

    /// Returns the payload length in bytes.
    #[must_use]
    pub fn len(&self) -> usize {
        self.as_slice().len()
    }

    /// Returns whether the payload is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.as_slice().is_empty()
    }

    /// Returns whether this payload uses the common inline representation.
    #[must_use]
    pub const fn is_inline(&self) -> bool {
        match self.storage {
            WritePayloadStorage::Inline(_) => true,
            WritePayloadStorage::Large(_) => false,
        }
    }

    /// Returns the host correlation identity assigned to this write, if any.
    #[must_use]
    pub const fn operation_id(&self) -> Option<TransportOperationId> {
        match self.correlation {
            WritePayloadCorrelation::Operation(id) => Some(id),
            WritePayloadCorrelation::Untracked
            | WritePayloadCorrelation::ApplicationQuery(_)
            | WritePayloadCorrelation::PhoneDrive(_) => None,
        }
    }

    /// Returns typed application-query submission admission, independent of settings writes.
    #[must_use]
    pub fn application_query(&self) -> Option<ApplicationQueryWrite> {
        match &self.correlation {
            WritePayloadCorrelation::ApplicationQuery(query) => Some(**query),
            WritePayloadCorrelation::Untracked
            | WritePayloadCorrelation::Operation(_)
            | WritePayloadCorrelation::PhoneDrive(_) => None,
        }
    }

    /// Attaches protocol-owned application-query correlation to this payload.
    pub fn set_application_query(&mut self, query: ApplicationQueryWrite) {
        self.correlation = WritePayloadCorrelation::ApplicationQuery(Box::new(query));
    }

    /// Returns bounded live-control submission admission, independent from settings.
    #[must_use]
    pub fn phone_drive(&self) -> Option<PhoneDriveWrite> {
        match &self.correlation {
            WritePayloadCorrelation::PhoneDrive(write) => Some(**write),
            WritePayloadCorrelation::Untracked
            | WritePayloadCorrelation::Operation(_)
            | WritePayloadCorrelation::ApplicationQuery(_) => None,
        }
    }

    /// Attaches the current live-control intent to this payload.
    pub fn set_phone_drive(&mut self, write: PhoneDriveWrite) {
        self.correlation = WritePayloadCorrelation::PhoneDrive(Box::new(write));
    }

    /// Associates this payload with one host transport operation.
    pub fn set_operation_id(&mut self, operation_id: TransportOperationId) {
        self.correlation = WritePayloadCorrelation::Operation(operation_id);
    }
}

/// Error returned when constructing an oversized write payload.
#[derive(Clone, Copy, Debug, Error, Eq, PartialEq)]
#[error("write payload length {len} exceeds maximum {max}")]
pub struct WritePayloadTooLong {
    /// Attempted payload length.
    pub len: usize,

    /// Maximum accepted payload length.
    pub max: usize,
}

/// Stable identity for correlating a semantic write with native transport
/// submission and cancellation receipts.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct TransportOperationId(u64);

impl TransportOperationId {
    /// Creates an operation identity from a nonzero request identity.
    #[must_use]
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    /// Returns the raw operation identity for FFI correlation.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// Action a host transport must perform for a protocol session.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TransportAction {
    /// Subscribe to notifications from a transport endpoint.
    Subscribe {
        /// Transport endpoint to subscribe to.
        channel: GattChannel,
    },

    /// Write bytes to a transport endpoint.
    Write {
        /// Transport endpoint to write to.
        channel: GattChannel,

        /// Bounded bytes to write after this reactor step.
        bytes: WritePayload,

        /// Transport write behavior.
        mode: WriteMode,
    },

    /// Disconnect the underlying transport.
    Disconnect,
}

/// Semantic event emitted by a protocol session.
#[allow(
    clippy::large_enum_variant,
    reason = "semantic events preserve the owned read-only response without another allocation"
)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DeviceEvent {
    /// Link-up event accepted by the session.
    LinkUp(LinkInfo),

    /// Link-down event accepted by the session.
    LinkDown,

    /// Tick event accepted by the session.
    Tick {
        /// Host monotonic tick timestamp.
        monotonic_ms: MonotonicTimestamp,
    },

    /// Telemetry update emitted by a protocol session.
    Telemetry(TelemetryDelta),

    /// Read-only response emitted by a protocol session.
    ReadOnlyResponse(ReadOnlyResponse),

    /// Control command refused before transport writes.
    ControlRefusal(ControlRefusal),

    /// Parser diagnostics emitted by a protocol session.
    Diagnostics(ParserDiagnostics),

    /// Detailed parser diagnostic error emitted by a protocol session.
    DiagnosticError(DiagnosticError),
}

impl DeviceEvent {
    /// Constructs a read-only response event.
    #[must_use]
    pub fn read_only_response(response: ReadOnlyResponse) -> Self {
        Self::ReadOnlyResponse(response)
    }
}

/// Output emitted by a protocol session for the host to drain.
#[allow(
    clippy::large_enum_variant,
    reason = "session outputs preserve the owned semantic event without another allocation"
)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SessionOutput {
    /// Transport action to execute outside the protocol engine.
    Transport(TransportAction),

    /// Semantic event to report to the application.
    Event(DeviceEvent),

    /// Parser-level notification ingest outcome.
    NotificationIngest(NotificationIngestOutcome),
}

/// Error emitted when a session produces more outputs than a checked replay
/// path is willing to retain.
#[derive(Clone, Copy, Debug, Error, Eq, PartialEq)]
pub enum SessionOutputError {
    /// The session produced more outputs than the configured replay limit.
    #[error("session output count {actual:?} exceeds checked replay limit {limit:?}")]
    OutputOverflow {
        /// Configured output limit.
        limit: ParserQueuedOutputCount,

        /// Outputs that would be retained.
        actual: ParserQueuedOutputCount,
    },
}

/// Treatment of link-sensitive values in the shared telemetry projection.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SessionTelemetryRetention {
    /// Live link changes invalidate current charging evidence.
    #[default]
    Live,
    /// Recorded link changes preserve the last historical observation.
    Historical,
}

/// Synchronous protocol reactor.
pub trait ProtocolSession {
    /// Handles one input and appends any resulting outputs.
    fn handle(&mut self, input: SessionInput<'_>, output: &mut Vec<SessionOutput>);

    /// Chooses how link events affect the shared telemetry projection.
    fn telemetry_retention(&self) -> SessionTelemetryRetention {
        SessionTelemetryRetention::Live
    }

    /// Supplies current host time before an untimestamped command, without issuing periodic work.
    fn observe_host_time(&mut self, _at: MonotonicTimestamp) {}

    /// Checks application-query admission immediately before a native fragment write.
    fn application_query_is_current(
        &self,
        _id: ApplicationQueryId,
        _at: MonotonicTimestamp,
    ) -> bool {
        false
    }

    /// Records native fragment evidence without treating host acceptance as a device ACK.
    fn record_application_query_transport(
        &mut self,
        _id: ApplicationQueryId,
        _index: u16,
        _count: u16,
        _status: ApplicationQueryTransportStatus,
        _at: MonotonicTimestamp,
    ) -> bool {
        false
    }
}

/// Host-facing synchronous session facade.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HostSession<S> {
    session: S,
    output: Vec<SessionOutput>,
    pub(crate) state: Box<CutoutSessionState>,
}

impl<S> HostSession<S>
where
    S: ProtocolSession,
{
    /// Creates a host session around a protocol session.
    #[must_use]
    pub fn new(session: S) -> Self {
        Self {
            session,
            output: Vec::with_capacity(4),
            state: Box::default(),
        }
    }

    /// Supplies a link-up event to the protocol session.
    pub fn ingest_link_up(&mut self, link: LinkInfo) {
        self.handle(SessionInput::LinkUp(link));
    }

    /// Supplies a link-down event to the protocol session.
    pub fn ingest_link_down(&mut self) {
        self.handle(SessionInput::LinkDown);
    }

    /// Supplies owned notification bytes to the protocol session.
    pub fn ingest_notification_owned(
        &mut self,
        channel: GattChannel,
        bytes: Vec<u8>,
        monotonic_ms: MonotonicTimestamp,
    ) {
        let bytes = bytes.into_boxed_slice();
        self.handle(SessionInput::Notification {
            channel,
            service: None,
            bytes: &bytes,
            monotonic_ms,
        });
    }

    /// Supplies a host timer tick to the protocol session.
    pub fn tick(&mut self, monotonic_ms: MonotonicTimestamp) {
        self.handle(SessionInput::Tick { monotonic_ms });
    }

    /// Supplies a host command to the protocol session.
    pub fn issue_command(&mut self, command: DeviceCommand) {
        self.handle(SessionInput::Command(command));
    }

    /// Supplies one borrowed host input to the protocol session.
    pub fn ingest(&mut self, input: SessionInput<'_>) {
        self.handle(input);
    }

    /// Returns shared access to the underlying protocol session.
    #[must_use]
    pub const fn session(&self) -> &S {
        &self.session
    }

    /// Returns mutable access to the protocol session for typed host-side setup.
    pub fn session_mut(&mut self) -> &mut S {
        &mut self.session
    }

    /// Drains owned session outputs accumulated so far.
    #[must_use]
    pub fn drain_outputs(&mut self) -> Vec<SessionOutput> {
        core::mem::take(&mut self.output)
    }

    /// Moves accumulated session outputs into an existing buffer.
    pub fn drain_outputs_into(&mut self, output: &mut Vec<SessionOutput>) {
        output.append(&mut self.output);
    }

    /// Moves accumulated outputs into an existing buffer while enforcing a
    /// typed replay output limit.
    ///
    /// # Errors
    ///
    /// Returns [`SessionOutputError::OutputOverflow`] when retaining this drain
    /// would exceed `limit`.
    pub fn drain_outputs_checked_into(
        &mut self,
        output: &mut Vec<SessionOutput>,
        limit: ParserQueuedOutputCount,
    ) -> Result<(), SessionOutputError> {
        let actual = output.len().saturating_add(self.output.len());
        (actual <= limit.as_outputs())
            .then(|| self.drain_outputs_into(output))
            .ok_or_else(|| SessionOutputError::OutputOverflow {
                limit,
                actual: ParserQueuedOutputCount::from_outputs(actual),
            })
    }

    /// Clears calculated speed after its local conversion basis changes, without a sample.
    pub fn invalidate_calculated_speed(&mut self) {
        self.state.telemetry.current.invalidate_calculated_speed();
    }

    /// Returns the latest telemetry snapshot.
    #[must_use]
    pub fn current_snapshot(&self) -> TelemetrySnapshot {
        self.state.current_telemetry()
    }

    /// Returns accumulated parser diagnostics.
    #[must_use]
    pub fn diagnostics(&self) -> ParserDiagnostics {
        self.state.parser_diagnostics()
    }

    /// Returns the borrowed Rust-owned session state.
    #[must_use]
    pub fn session_state(&self) -> &CutoutSessionState {
        self.state.as_ref()
    }

    /// Returns the wrapped protocol session.
    #[must_use]
    pub const fn protocol_session(&self) -> &S {
        &self.session
    }

    /// Returns the protocol owner for correlated native transport receipts.
    pub fn protocol_session_mut(&mut self) -> &mut S {
        &mut self.session
    }

    fn handle(&mut self, input: SessionInput<'_>) {
        let start = self.output.len();
        let observed_at = match input {
            SessionInput::Notification { monotonic_ms, .. }
            | SessionInput::Tick { monotonic_ms } => Some(monotonic_ms),
            SessionInput::LinkUp(_) | SessionInput::LinkDown | SessionInput::Command(_) => None,
        };
        self.session.handle(input, &mut self.output);
        if let Some(observed_at) = observed_at {
            for output in &mut self.output[start..] {
                if let SessionOutput::Event(DeviceEvent::ReadOnlyResponse(response)) = output
                    && let ReadOnlyResponse::Battery(readback) = response
                {
                    *readback = readback.clone().with_observed_at(observed_at);
                    self.state.assign_bms_observation_event_sequence(readback);
                }
            }
        }
        self.state
            .observe_outputs(&self.output[start..], self.session.telemetry_retention());
    }
}

/// Owned host input captured for deterministic replay.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CaptureRecord {
    /// Captured link-up input.
    LinkUp(LinkInfo),

    /// Captured link-down input.
    LinkDown,

    /// Captured notification input with owned bytes.
    Notification {
        /// Transport endpoint that produced the bytes.
        channel: GattChannel,

        /// Owned notification payload.
        bytes: Vec<u8>,

        /// Host monotonic receive timestamp.
        monotonic_ms: MonotonicTimestamp,
    },

    /// Captured timer tick.
    Tick {
        /// Host monotonic tick timestamp.
        monotonic_ms: MonotonicTimestamp,
    },

    /// Captured host command.
    Command(DeviceCommand),

    /// Captured host command with target metadata for correlation.
    TargetedCommand {
        /// Captured command.
        command: DeviceCommand,

        /// Captured request target.
        target: RequestTarget,
    },
}

impl CaptureRecord {
    /// Creates a notification capture record with owned bytes.
    #[must_use]
    pub const fn notification(
        channel: GattChannel,
        bytes: Vec<u8>,
        monotonic_ms: MonotonicTimestamp,
    ) -> Self {
        Self::Notification {
            channel,
            bytes,
            monotonic_ms,
        }
    }

    /// Creates a captured host command with explicit target metadata.
    #[must_use]
    pub const fn targeted_command(command: DeviceCommand, target: RequestTarget) -> Self {
        Self::TargetedCommand { command, target }
    }

    /// Splits a notification record into chunks no larger than `chunk_len`.
    ///
    /// Non-notification records are returned unchanged. A zero `chunk_len`
    /// leaves the record unchanged.
    #[must_use]
    pub fn split_notification_bytes(self, chunk_len: NotificationChunkLen) -> Vec<Self> {
        let Self::Notification {
            channel,
            bytes,
            monotonic_ms,
        } = self
        else {
            return vec![self];
        };

        if chunk_len.is_whole() {
            return vec![Self::notification(channel, bytes, monotonic_ms)];
        }

        bytes
            .chunks(chunk_len.as_bytes())
            .map(|chunk| Self::notification(channel, chunk.to_vec(), monotonic_ms))
            .collect()
    }

    /// Splits a notification record by requested chunk lengths.
    ///
    /// Extra bytes are appended as a final chunk. Non-notification records are
    /// returned unchanged.
    #[must_use]
    pub fn split_notification_by_lengths(self, lengths: &[NotificationChunkLen]) -> Vec<Self> {
        let Self::Notification {
            channel,
            bytes,
            monotonic_ms,
        } = self
        else {
            return vec![self];
        };

        let mut records = Vec::new();
        let mut offset = 0;
        for length in lengths.iter().copied().filter(|length| !length.is_whole()) {
            if offset >= bytes.len() {
                break;
            }
            let end = offset.saturating_add(length.as_bytes()).min(bytes.len());
            records.push(Self::notification(
                channel,
                bytes[offset..end].to_vec(),
                monotonic_ms,
            ));
            offset = end;
        }
        if offset < bytes.len() {
            records.push(Self::notification(
                channel,
                bytes[offset..].to_vec(),
                monotonic_ms,
            ));
        }
        records
    }
}

/// Replays captured host inputs through a host session and returns outputs.
#[must_use]
pub fn replay_capture<S>(host: &mut HostSession<S>, records: &[CaptureRecord]) -> Vec<SessionOutput>
where
    S: ProtocolSession,
{
    let mut outputs = Vec::new();
    replay_capture_into(host, records, &mut outputs);
    outputs
}

/// Replays captured host inputs through a host session and returns outputs,
/// enforcing a typed retained-output limit.
///
/// # Errors
///
/// Returns [`SessionOutputError::OutputOverflow`] when the replay would retain
/// more outputs than `output_limit`.
pub fn replay_capture_checked<S>(
    host: &mut HostSession<S>,
    records: &[CaptureRecord],
    output_limit: ParserQueuedOutputCount,
) -> Result<Vec<SessionOutput>, SessionOutputError>
where
    S: ProtocolSession,
{
    let mut outputs = Vec::new();
    replay_capture_checked_into(host, records, &mut outputs, output_limit)?;
    Ok(outputs)
}

/// Replays captured host inputs through a host session into an existing buffer.
pub fn replay_capture_into<S>(
    host: &mut HostSession<S>,
    records: &[CaptureRecord],
    outputs: &mut Vec<SessionOutput>,
) where
    S: ProtocolSession,
{
    for record in records {
        match record {
            CaptureRecord::LinkUp(link) => host.ingest_link_up(*link),
            CaptureRecord::LinkDown => host.ingest_link_down(),
            CaptureRecord::Notification {
                channel,
                bytes,
                monotonic_ms,
            } => host.ingest(SessionInput::Notification {
                channel: *channel,
                service: None,
                bytes,
                monotonic_ms: *monotonic_ms,
            }),
            CaptureRecord::Tick { monotonic_ms } => host.tick(*monotonic_ms),
            CaptureRecord::Command(command) | CaptureRecord::TargetedCommand { command, .. } => {
                host.issue_command(*command);
            }
        }
        host.drain_outputs_into(outputs);
    }
}

/// Replays captured host inputs through a host session into an existing buffer,
/// enforcing a typed retained-output limit.
///
/// # Errors
///
/// Returns [`SessionOutputError::OutputOverflow`] when a drain would exceed
/// `output_limit`.
pub fn replay_capture_checked_into<S>(
    host: &mut HostSession<S>,
    records: &[CaptureRecord],
    outputs: &mut Vec<SessionOutput>,
    output_limit: ParserQueuedOutputCount,
) -> Result<(), SessionOutputError>
where
    S: ProtocolSession,
{
    for record in records {
        match record {
            CaptureRecord::LinkUp(link) => host.ingest_link_up(*link),
            CaptureRecord::LinkDown => host.ingest_link_down(),
            CaptureRecord::Notification {
                channel,
                bytes,
                monotonic_ms,
            } => host.ingest(SessionInput::Notification {
                channel: *channel,
                service: None,
                bytes,
                monotonic_ms: *monotonic_ms,
            }),
            CaptureRecord::Tick { monotonic_ms } => host.tick(*monotonic_ms),
            CaptureRecord::Command(command) | CaptureRecord::TargetedCommand { command, .. } => {
                host.issue_command(*command);
            }
        }
        host.drain_outputs_checked_into(outputs, output_limit)?;
    }
    Ok(())
}

pub(crate) fn drain_semantic_events_checked<S>(
    host: &mut HostSession<S>,
    outputs: &mut Vec<SessionOutput>,
    events: &mut Vec<DeviceEvent>,
    output_limit: ParserQueuedOutputCount,
) -> Result<(), SessionOutputError>
where
    S: ProtocolSession,
{
    host.drain_outputs_checked_into(outputs, output_limit)?;
    events.extend(outputs.drain(..).filter_map(|output| match output {
        SessionOutput::Event(event) => Some(event),
        SessionOutput::Transport(_) | SessionOutput::NotificationIngest(_) => None,
    }));
    Ok(())
}

/// Summary of deterministic replay equivalence across notification chunking
/// modes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReplayChunkComparison {
    /// Semantic event count from whole-notification replay.
    pub whole_semantic_events: SemanticEventCount,

    /// Semantic event count from one-byte notification replay.
    pub one_byte_semantic_events: SemanticEventCount,

    /// Semantic event count from arbitrary notification chunk replay.
    pub arbitrary_semantic_events: SemanticEventCount,

    /// Whether one-byte replay produced the same semantic events as whole
    /// replay.
    pub one_byte_matches: bool,

    /// Whether arbitrary chunk replay produced the same semantic events as
    /// whole replay.
    pub arbitrary_matches: bool,
}

/// Named replay case for testing parser behavior across notification
/// boundaries.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NotificationBoundaryReplayCase {
    /// Stable case name for assertion diagnostics.
    pub name: &'static str,

    /// Replay records for this notification boundary layout.
    pub records: Vec<CaptureRecord>,
}

/// Named replay case for malformed or lossy notification streams.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NotificationImpairmentReplayCase {
    /// Stable case name for assertion diagnostics.
    pub name: &'static str,

    /// Replay records for this impaired notification stream.
    pub records: Vec<CaptureRecord>,
}

/// Replays a capture and returns semantic events only.
///
/// Typed ingest outcomes are intentionally excluded because notification
/// boundaries differ between chunking modes even when decoded protocol behavior
/// is equivalent.
///
/// # Errors
///
/// Returns [`SessionOutputError`] when replay produces more outputs than the
/// default replay retention limit.
pub fn replay_capture_semantic_events<S>(
    host: &mut HostSession<S>,
    records: &[CaptureRecord],
) -> Result<Vec<DeviceEvent>, SessionOutputError>
where
    S: ProtocolSession,
{
    let mut outputs = Vec::new();
    let mut events = Vec::new();
    for record in records {
        match record {
            CaptureRecord::LinkUp(link) => host.ingest_link_up(*link),
            CaptureRecord::LinkDown => host.ingest_link_down(),
            CaptureRecord::Notification {
                channel,
                bytes,
                monotonic_ms,
            } => host.ingest(SessionInput::Notification {
                channel: *channel,
                service: None,
                bytes,
                monotonic_ms: *monotonic_ms,
            }),
            CaptureRecord::Tick { monotonic_ms } => host.tick(*monotonic_ms),
            CaptureRecord::Command(command) | CaptureRecord::TargetedCommand { command, .. } => {
                host.issue_command(*command);
            }
        }
        drain_semantic_events_checked(
            host,
            &mut outputs,
            &mut events,
            DEFAULT_REPLAY_OUTPUT_LIMIT,
        )?;
    }
    Ok(events)
}

/// Compares whole-notification replay against one-byte and arbitrary
/// notification chunk replay.
///
/// # Errors
///
/// Returns [`SessionOutputError`] when any replay mode produces more outputs
/// than the default replay retention limit.
pub fn compare_replay_capture_chunks<S, F>(
    mut make_session: F,
    records: &[CaptureRecord],
    arbitrary_lengths: &[NotificationChunkLen],
) -> Result<ReplayChunkComparison, SessionOutputError>
where
    S: ProtocolSession,
    F: FnMut() -> S,
{
    let whole = replay_capture_semantic_events(&mut HostSession::new(make_session()), records)?;
    let one_byte_records =
        split_capture_notifications_by_len(records, NotificationChunkLen::from_bytes(1));
    let one_byte =
        replay_capture_semantic_events(&mut HostSession::new(make_session()), &one_byte_records)?;
    let arbitrary_records = split_capture_notifications_by_lengths(records, arbitrary_lengths);
    let arbitrary =
        replay_capture_semantic_events(&mut HostSession::new(make_session()), &arbitrary_records)?;

    Ok(ReplayChunkComparison {
        whole_semantic_events: SemanticEventCount::from_events(whole.len()),
        one_byte_semantic_events: SemanticEventCount::from_events(one_byte.len()),
        arbitrary_semantic_events: SemanticEventCount::from_events(arbitrary.len()),
        one_byte_matches: one_byte == whole,
        arbitrary_matches: arbitrary == whole,
    })
}

/// Builds a deterministic arbitrary notification chunk plan from replay
/// records.
///
/// The plan is sized to split the longest notification in the capture using a
/// repeating 2/3/5 byte pattern. Shorter notifications ignore extra chunk
/// lengths during replay.
#[must_use]
pub fn replay_arbitrary_chunk_lengths(records: &[CaptureRecord]) -> Vec<NotificationChunkLen> {
    let max_notification_len = records
        .iter()
        .filter_map(|record| match record {
            CaptureRecord::Notification { bytes, .. } => Some(bytes.len()),
            CaptureRecord::LinkUp(_)
            | CaptureRecord::LinkDown
            | CaptureRecord::Tick { .. }
            | CaptureRecord::Command(_)
            | CaptureRecord::TargetedCommand { .. } => None,
        })
        .max()
        .unwrap_or(0);

    let mut lengths = Vec::new();
    let mut covered = 0usize;
    for chunk_len in [2usize, 3, 5].into_iter().cycle() {
        if covered >= max_notification_len {
            break;
        }
        let remaining = max_notification_len - covered;
        let next = chunk_len.min(remaining);
        lengths.push(NotificationChunkLen::from_bytes(next));
        covered += next;
    }
    lengths
}

/// Builds reusable replay cases for parser tests from protocol frames.
///
/// The returned cases cover one frame per notification, one byte per
/// notification, caller-supplied arbitrary chunk lengths, and all frames
/// coalesced into one notification. Parser tests can state canonical protocol
/// frames once, then compare expected semantic events across these boundary
/// layouts.
#[must_use]
pub fn notification_boundary_replay_cases(
    channel: GattChannel,
    frames: &[&[u8]],
    monotonic_ms: MonotonicTimestamp,
    arbitrary_lengths: &[NotificationChunkLen],
) -> Vec<NotificationBoundaryReplayCase> {
    let whole_records = notification_records(channel, frames, monotonic_ms);
    let one_byte_records =
        split_capture_notifications_by_len(&whole_records, NotificationChunkLen::from_bytes(1));
    let arbitrary_records =
        split_capture_notifications_by_lengths(&whole_records, arbitrary_lengths);
    let coalesced_records = coalesced_notification_record(channel, frames, monotonic_ms);

    vec![
        NotificationBoundaryReplayCase {
            name: "whole",
            records: whole_records,
        },
        NotificationBoundaryReplayCase {
            name: "one-byte",
            records: one_byte_records,
        },
        NotificationBoundaryReplayCase {
            name: "arbitrary",
            records: arbitrary_records,
        },
        NotificationBoundaryReplayCase {
            name: "coalesced",
            records: coalesced_records,
        },
    ]
}

/// Builds reusable replay cases for parser tests that exercise malformed
/// streams.
///
/// The returned cases include noise bytes before a valid frame, duplicate first
/// chunks, missing final bytes, and a timeout tick after a partial frame.
/// Parser tests should state the expected behavior for each named case because
/// some protocols recover while others intentionally reject or wait.
#[must_use]
pub fn notification_impairment_replay_cases(
    channel: GattChannel,
    frame: &[u8],
    monotonic_ms: MonotonicTimestamp,
    noise_prefix: &[u8],
    timeout_ms: MonotonicTimestamp,
) -> Vec<NotificationImpairmentReplayCase> {
    vec![
        NotificationImpairmentReplayCase {
            name: "noise-prefix",
            records: vec![CaptureRecord::notification(
                channel,
                prefixed_bytes(noise_prefix, frame),
                monotonic_ms,
            )],
        },
        NotificationImpairmentReplayCase {
            name: "duplicate-first-chunk",
            records: duplicate_first_chunk_records(channel, frame, monotonic_ms),
        },
        NotificationImpairmentReplayCase {
            name: "missing-final-byte",
            records: missing_final_byte_record(channel, frame, monotonic_ms),
        },
        NotificationImpairmentReplayCase {
            name: "timeout-after-partial",
            records: timeout_after_partial_records(channel, frame, monotonic_ms, timeout_ms),
        },
    ]
}

fn notification_records(
    channel: GattChannel,
    frames: &[&[u8]],
    monotonic_ms: MonotonicTimestamp,
) -> Vec<CaptureRecord> {
    frames
        .iter()
        .map(|frame| CaptureRecord::notification(channel, (*frame).to_vec(), monotonic_ms))
        .collect()
}

fn coalesced_notification_record(
    channel: GattChannel,
    frames: &[&[u8]],
    monotonic_ms: MonotonicTimestamp,
) -> Vec<CaptureRecord> {
    let len = frames.iter().map(|frame| frame.len()).sum();
    let mut bytes = Vec::with_capacity(len);
    for frame in frames {
        bytes.extend_from_slice(frame);
    }

    if bytes.is_empty() {
        Vec::new()
    } else {
        vec![CaptureRecord::notification(channel, bytes, monotonic_ms)]
    }
}

fn prefixed_bytes(prefix: &[u8], bytes: &[u8]) -> Vec<u8> {
    let mut prefixed = Vec::with_capacity(prefix.len().saturating_add(bytes.len()));
    prefixed.extend_from_slice(prefix);
    prefixed.extend_from_slice(bytes);
    prefixed
}

fn duplicate_first_chunk_records(
    channel: GattChannel,
    frame: &[u8],
    monotonic_ms: MonotonicTimestamp,
) -> Vec<CaptureRecord> {
    if frame.is_empty() {
        return Vec::new();
    }

    let split = frame.len().clamp(1, 4);
    let first = frame[..split].to_vec();
    let mut records = vec![
        CaptureRecord::notification(channel, first.clone(), monotonic_ms),
        CaptureRecord::notification(channel, first, monotonic_ms),
    ];

    if split < frame.len() {
        records.push(CaptureRecord::notification(
            channel,
            frame[split..].to_vec(),
            monotonic_ms,
        ));
    }

    records
}

fn missing_final_byte_record(
    channel: GattChannel,
    frame: &[u8],
    monotonic_ms: MonotonicTimestamp,
) -> Vec<CaptureRecord> {
    let Some(truncated_len) = frame.len().checked_sub(1) else {
        return Vec::new();
    };

    vec![CaptureRecord::notification(
        channel,
        frame[..truncated_len].to_vec(),
        monotonic_ms,
    )]
}

fn timeout_after_partial_records(
    channel: GattChannel,
    frame: &[u8],
    monotonic_ms: MonotonicTimestamp,
    timeout_ms: MonotonicTimestamp,
) -> Vec<CaptureRecord> {
    let split = frame.len().saturating_sub(1);
    vec![
        CaptureRecord::notification(channel, frame[..split].to_vec(), monotonic_ms),
        CaptureRecord::Tick {
            monotonic_ms: timeout_ms,
        },
    ]
}

fn split_capture_notifications_by_len(
    records: &[CaptureRecord],
    chunk_len: NotificationChunkLen,
) -> Vec<CaptureRecord> {
    records
        .iter()
        .cloned()
        .flat_map(|record| record.split_notification_bytes(chunk_len))
        .collect()
}

fn split_capture_notifications_by_lengths(
    records: &[CaptureRecord],
    lengths: &[NotificationChunkLen],
) -> Vec<CaptureRecord> {
    records
        .iter()
        .cloned()
        .flat_map(|record| record.split_notification_by_lengths(lengths))
        .collect()
}
