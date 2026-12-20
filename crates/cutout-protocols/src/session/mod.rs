use arrayvec::{ArrayString, ArrayVec};
use core::{fmt, marker::PhantomData};
use cutout_core::{
    BATTERY_TEMPERATURE_VALUES_PER_PAGE, BatteryCurrent, BatteryCurrentPolarity, BatteryInfo,
    BatteryPageKind, BatteryPageMetadata, BatteryPagePayload, BatteryReadback, BatterySpec,
    Capabilities, CommandKind, ControlRefusal, ControlRefusalReason, Count, DeviceCommand,
    DeviceEvent, DiagnosticDetail, DiagnosticReadback, DiagnosticSeverity, FirmwareInfo,
    GattChannel, GattFingerprint, GattRoles, LightCommandState, Measured, ModelRegistryEntry,
    MonotonicTimestamp, NotificationByteLen, NotificationIngestOutcome, ParserDiagnostics,
    ParserError, ParserGapEvidence, PayloadBodyLen, PayloadClassifier, Power, ProtocolFamily,
    ProtocolSelector, ProtocolSession, Quantity, RawFieldValue, RawTelemetryReadback,
    ReadOnlyResponse, ReportedBatteryCurrent, RequestedLightState, ReservedPayloadEvidence,
    RetainedNotificationPayload, SafetyClass, SemanticEventCount, SeriesCount, SessionInput,
    SessionOutput, Temperature, TransportAction, Unit, ValueQuality, VerificationStatus,
    VerifiedValue, Voltage, WriteMode, WritePayload,
};

use crate::{
    AeroProbe, AeroRequestEncoder, BEGODE_DATA_CHANNEL, BEGODE_SERVICE_CHANNEL, BegodeFrame,
    BegodeFrameError, BegodeFrameParseResult, BegodeFrameReassembler, BegodeLiveATelemetry,
    BegodeLiveBTelemetry, BegodePackVoltageProfile, BegodeTelemetryContext, BegodeTelemetryError,
    EncodedControlStep, EncodedRequest, FalconDialect, FalconProbe, FalconRequestEncoder,
    NosfetDialect, RefloatCodecError, RefloatReadOnlyRequest, RefloatReply, RefloatStreamDecoder,
    RefloatStreamResult, RequestDisposition, VESC_COMM_CUSTOM_APP_DATA, VESC_MAX_FRAME_LEN,
    VESC_NOTIFY_CHANNEL, VESC_WRITE_CHANNEL, VETERAN_DATA_CHANNEL, VETERAN_SERVICE_CHANNEL,
    VescBoardProfile, VescCodecError, VescReadOnlyCodec, VescReadOnlyReply, VescReadOnlyRequest,
    VescReadOnlyStreamDecoder, VescReadOnlyStreamResult, VescRequestEncoder, VescStatsMask,
    VescStatsTelemetry, VescValuesMask, VescValuesTelemetry, VeteranBmsCellPage,
    VeteranBmsMetadataPage, VeteranBmsPageEvidence, VeteranBmsTemperaturePage, VeteranCommandMode,
    VeteranCommandModeDetector, VeteranFrame, VeteranFrameParseResult, VeteranFrameReassembler,
    VeteranReassemblyError, VeteranTelemetry, VeteranTelemetryError,
    begode_falcon_target_voltage_profile, decode_veteran_bms_page, util::u64_to_i64_saturating,
};

pub(crate) const MAX_VESC_NOTIFICATION_BATCH_BYTES: usize = VESC_MAX_FRAME_LEN * 16;
const MAX_VESC_NOTIFICATION_DISPATCHES: usize = MAX_VESC_NOTIFICATION_BATCH_BYTES;

#[derive(Clone, Copy)]
struct NotificationMetadata {
    family: ProtocolFamily,
    channel: GattChannel,
    monotonic_ms: MonotonicTimestamp,
}

struct PendingVescNotification<'a> {
    borrowed: Option<&'a [u8]>,
    owned: ArrayVec<u8, VESC_MAX_FRAME_LEN>,
}

impl<'a> PendingVescNotification<'a> {
    fn borrowed(bytes: &'a [u8]) -> Self {
        Self {
            borrowed: Some(bytes),
            owned: ArrayVec::new(),
        }
    }

    fn owned(bytes: &[u8]) -> Option<Self> {
        let mut owned = ArrayVec::new();
        owned.try_extend_from_slice(bytes).ok()?;
        Some(Self::from_owned(owned))
    }

    fn from_owned(owned: ArrayVec<u8, VESC_MAX_FRAME_LEN>) -> Self {
        Self {
            borrowed: None,
            owned,
        }
    }

    fn as_bytes(&self) -> &[u8] {
        self.borrowed.unwrap_or(&self.owned)
    }
}

/// Raw VESC electrical RPM telemetry field id.
pub const VESC_RAW_ERPM_FIELD_ID: u16 = 0x8001;

/// Raw VESC relative tachometer telemetry field id.
pub const VESC_RAW_TACHOMETER_FIELD_ID: u16 = 0x8002;

/// Raw VESC controller id telemetry field id.
pub const VESC_RAW_CONTROLLER_ID_FIELD_ID: u16 = 0x8003;

/// Raw VESC current fault-code telemetry field id.
pub const VESC_RAW_CURRENT_FAULT_CODE_FIELD_ID: u16 = 0x8004;

/// Raw VESC absolute tachometer telemetry field id.
pub const VESC_RAW_ABSOLUTE_TACHOMETER_FIELD_ID: u16 = 0x8005;

/// Raw VESC controller status field id.
pub const VESC_RAW_STATUS_FIELD_ID: u16 = 0x8006;

/// Raw VESC average speed statistics field id.
pub const VESC_RAW_STATS_SPEED_AVG_FIELD_ID: u16 = 0x8101;

/// Raw VESC average power statistics field id.
pub const VESC_RAW_STATS_POWER_AVG_FIELD_ID: u16 = 0x8102;

/// Raw VESC average current statistics field id.
pub const VESC_RAW_STATS_CURRENT_AVG_FIELD_ID: u16 = 0x8103;

/// Raw VESC statistics count-time field id.
pub const VESC_RAW_STATS_COUNT_TIME_FIELD_ID: u16 = 0x8104;

/// Static protocol model contract.
pub trait ProtocolModelSpec {
    /// Device manufacturer key shared with `cutout-core`.
    const MANUFACTURER: cutout_core::ManufacturerKey;

    /// Protocol family used by this model.
    const PROTOCOL: ProtocolFamily;

    /// Stable model name.
    const MODEL: &'static str;
}

/// Model spec that owns its compile-time registry metadata.
pub trait RegisteredModelSpec: ProtocolModelSpec {
    /// Registry entry exported by this model type.
    const REGISTRY_ENTRY: ModelRegistryEntry;
}

/// Type-level operation class marker.
pub trait ProtocolOperation: Sized {
    /// Safety class for this operation class.
    const SAFETY_CLASS: SafetyClass;

    /// Returns the operation safety class.
    #[must_use]
    fn safety_class(self) -> SafetyClass {
        Self::SAFETY_CLASS
    }
}

/// Read-only request operation.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ReadOnlyOperation;

impl ProtocolOperation for ReadOnlyOperation {
    const SAFETY_CLASS: SafetyClass = SafetyClass::ReadOnly;
}

/// Settings writes that require stationary-state validation.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct SettingsWriteOperation;

impl ProtocolOperation for SettingsWriteOperation {
    const SAFETY_CLASS: SafetyClass = SafetyClass::StationaryOnly;
}

/// Benign controls such as lights or horn.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct BenignControlOperation;

impl ProtocolOperation for BenignControlOperation {
    const SAFETY_CLASS: SafetyClass = SafetyClass::BenignControl;
}

/// Dangerous actuation or motion-affecting controls.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct DangerousActuationOperation;

impl ProtocolOperation for DangerousActuationOperation {
    const SAFETY_CLASS: SafetyClass = SafetyClass::Actuation;
}

/// Type-level read-only request capability.
pub trait SupportsReadRequests: ProtocolModelSpec {
    /// Family-specific read probe enum.
    type Probe;

    /// Operation marker for read requests.
    const READ_OPERATION: ReadOnlyOperation = ReadOnlyOperation;

    /// Commands this read-only model session can schedule.
    const READ_CAPABILITIES: Capabilities;

    /// GATT characteristic to write read-only request frames to.
    const WRITE_CHANNEL: GattChannel;

    /// GATT characteristic to subscribe to after link-up.
    const SUBSCRIBE_CHANNEL: GattChannel;

    /// Stateful decoder for accepted notifications from this model.
    type NotificationDecoder: ReadOnlyNotificationDecoder + Default;

    /// Encodes a supported read-only command for this model family.
    fn encode_read_command(kind: CommandKind) -> Option<RequestDisposition<Self::Probe>>;
}

/// Whether a decoder retains bytes belonging to an unfinished wire frame.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum NotificationBufferState {
    /// The adapter does not expose a complete framing proof.
    #[default]
    Unknown,
    /// No partial frame bytes are retained.
    Empty,
    /// A later notification may complete a frame started by an earlier input.
    Buffered,
}

/// Decoder hook for read-only model notification streams.
pub trait ReadOnlyNotificationDecoder {
    /// Updates command-encoding time without polling or emitting transport effects.
    fn observe_host_time(&mut self, _at: MonotonicTimestamp) {}

    /// Checks the current application query's native submission admission.
    fn application_query_is_current(
        &self,
        _id: cutout_core::ApplicationQueryId,
        _at: MonotonicTimestamp,
    ) -> bool {
        false
    }

    /// Retains native fragment evidence at the protocol owner.
    fn record_application_query_transport(
        &mut self,
        _id: cutout_core::ApplicationQueryId,
        _index: u16,
        _count: u16,
        _status: cutout_core::ApplicationQueryTransportStatus,
        _at: MonotonicTimestamp,
    ) -> bool {
        false
    }

    /// Conservative framing evidence; unsupported adapters retain every observation.
    fn notification_buffer_state(&self) -> NotificationBufferState {
        NotificationBufferState::Unknown
    }

    /// Resets model-specific parser state.
    fn reset(&mut self);

    /// Latest validated raw pages retained by this decoder in the current session.
    fn raw_settings_pages(&self) -> &[crate::RawSettingsPage] {
        &[]
    }

    /// Gives a decoder a chance to issue a bounded periodic read request.
    fn on_tick(&mut self, _monotonic_ms: MonotonicTimestamp, _output: &mut Vec<SessionOutput>) {}

    /// Next model-owned periodic request; passive notification decoders remain idle.
    fn next_tick_at(&self) -> Option<MonotonicTimestamp> {
        None
    }

    /// Handles a read whose scheduling is owned by the model, returning whether it was handled.
    fn on_read_command(&mut self, _kind: CommandKind, _output: &mut Vec<SessionOutput>) -> bool {
        false
    }

    /// Returns connection-scoped evidence needed to encode controls.
    fn control_encoding_context(&self) -> ControlEncodingContext {
        ControlEncodingContext::default()
    }

    /// Handles an accepted notification payload.
    fn handle_notification(
        &mut self,
        family: ProtocolFamily,
        channel: GattChannel,
        bytes: &[u8],
        monotonic_ms: MonotonicTimestamp,
        output: &mut Vec<SessionOutput>,
    );
}

/// Protocol-specific wire representation selected from connection evidence.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ControlEncodingContext {
    /// No protocol-specific representation is required.
    #[default]
    Default,
    /// NOSFET command representation selected from complete telemetry packets.
    Veteran(VeteranCommandMode),
}

/// No-op notification decoder for models without typed notification decoding yet.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct NoopNotificationDecoder;

impl ReadOnlyNotificationDecoder for NoopNotificationDecoder {
    fn reset(&mut self) {}

    fn handle_notification(
        &mut self,
        family: ProtocolFamily,
        channel: GattChannel,
        bytes: &[u8],
        monotonic_ms: MonotonicTimestamp,
        output: &mut Vec<SessionOutput>,
    ) {
        output.push(SessionOutput::NotificationIngest(
            NotificationIngestOutcome::accepted_but_unmapped_bytes(
                family,
                channel,
                bytes,
                monotonic_ms,
            ),
        ));
    }
}

/// Veteran/LeaperKim/NOSFET notification decoder for NOSFET Aero telemetry.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct VeteranNotificationDecoder {
    reassembler: VeteranFrameReassembler,
    command_mode: VeteranCommandModeDetector,
    raw_settings: Option<Box<crate::raw_settings::RawSettingsPages>>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct CompletedFrame;

impl Unit for CompletedFrame {
    type Dimension = Count;
}

type CompletedFrames = Quantity<Count, CompletedFrame, usize>;

impl ReadOnlyNotificationDecoder for VeteranNotificationDecoder {
    fn notification_buffer_state(&self) -> NotificationBufferState {
        if self.reassembler.has_pending_bytes() {
            NotificationBufferState::Buffered
        } else {
            NotificationBufferState::Empty
        }
    }

    fn reset(&mut self) {
        self.reassembler.reset();
        self.command_mode.reset();
        self.raw_settings = None;
    }

    fn raw_settings_pages(&self) -> &[crate::RawSettingsPage] {
        self.raw_settings
            .as_deref()
            .map_or(&[], crate::raw_settings::RawSettingsPages::pages)
    }

    fn control_encoding_context(&self) -> ControlEncodingContext {
        ControlEncodingContext::Veteran(self.command_mode.mode())
    }

    fn handle_notification(
        &mut self,
        family: ProtocolFamily,
        channel: GattChannel,
        bytes: &[u8],
        monotonic_ms: MonotonicTimestamp,
        output: &mut Vec<SessionOutput>,
    ) {
        let mut completed_frames = CompletedFrames::default();
        let mut buffered = false;
        for byte in bytes {
            match self.reassembler.feed_byte_result(*byte) {
                Ok(VeteranFrameParseResult::Complete(frame)) => {
                    // Selector 8 is the settings page. Telemetry/BMS pages are
                    // decoded on every connection and must stay allocation-free;
                    // their typed semantic readback is retained separately.
                    if frame.as_slice().get(46) == Some(&8) {
                        self.raw_settings
                            .get_or_insert_with(Box::default)
                            .observe_veteran(&frame, monotonic_ms);
                    }
                    completed_frames = completed_frames.next();
                    buffered = false;
                    self.command_mode
                        .observe_complete_packet_len(frame.as_slice().len());
                    let event_count = push_veteran_frame(&frame, monotonic_ms, output);
                    push_veteran_ingest_outcome_for_frame(
                        &frame,
                        family,
                        channel,
                        monotonic_ms,
                        event_count,
                        output,
                    );
                }
                Ok(VeteranFrameParseResult::Buffered) => {
                    buffered = true;
                }
                Ok(VeteranFrameParseResult::Seeking) => {
                    buffered = false;
                }
                Err(VeteranReassemblyError::CrcMismatch) => {
                    push_parser_error(ParserError::BadChecksum, output);
                    output.push(SessionOutput::NotificationIngest(
                        NotificationIngestOutcome::parser_diagnostic(
                            family,
                            channel,
                            NotificationByteLen::from_bytes(bytes.len()),
                            monotonic_ms,
                            ParserError::BadChecksum,
                        ),
                    ));
                    return;
                }
                Err(VeteranReassemblyError::OversizedFrame { claimed, max }) => {
                    let error = ParserError::OversizedFrame { claimed, max };
                    push_parser_error(error, output);
                    output.push(SessionOutput::NotificationIngest(
                        NotificationIngestOutcome::parser_diagnostic(
                            family,
                            channel,
                            NotificationByteLen::from_bytes(bytes.len()),
                            monotonic_ms,
                            error,
                        ),
                    ));
                    return;
                }
                Err(VeteranReassemblyError::InvalidFrame) => {
                    push_parser_error(ParserError::MalformedFrame, output);
                    output.push(SessionOutput::NotificationIngest(
                        NotificationIngestOutcome::parser_diagnostic(
                            family,
                            channel,
                            NotificationByteLen::from_bytes(bytes.len()),
                            monotonic_ms,
                            ParserError::MalformedFrame,
                        ),
                    ));
                    return;
                }
            }
        }

        if completed_frames.has_no_events() {
            output.push(SessionOutput::NotificationIngest(if buffered {
                NotificationIngestOutcome::buffered_fragment(
                    family,
                    channel,
                    NotificationByteLen::from_bytes(bytes.len()),
                    monotonic_ms,
                )
            } else {
                NotificationIngestOutcome::seeking_frame_boundary(
                    family,
                    channel,
                    bytes,
                    monotonic_ms,
                )
            }));
        }
    }
}

fn push_veteran_ingest_outcome_for_frame(
    frame: &VeteranFrame,
    family: ProtocolFamily,
    channel: GattChannel,
    monotonic_ms: MonotonicTimestamp,
    event_count: SemanticEventCount,
    output: &mut Vec<SessionOutput>,
) {
    let frame_len = NotificationByteLen::from_bytes(frame.as_slice().len());
    if let Some(evidence) = VeteranBmsPageEvidence::from_frame(frame) {
        if evidence.kind != BatteryPageKind::Raw {
            output.push(SessionOutput::NotificationIngest(
                NotificationIngestOutcome::semantic_events(
                    family,
                    channel,
                    frame_len,
                    monotonic_ms,
                    event_count,
                ),
            ));
            output.push(SessionOutput::NotificationIngest(
                NotificationIngestOutcome::parser_gap(
                    family,
                    channel,
                    frame_len,
                    monotonic_ms,
                    ParserGapEvidence {
                        classifier: PayloadClassifier::selector(evidence.selector),
                        body_len: PayloadBodyLen::from_bytes(evidence.body.len()),
                        retained_payload: RetainedNotificationPayload::from_bytes(evidence.body),
                    },
                ),
            ));
            return;
        }

        if evidence.selector == ProtocolSelector::new(8) {
            output.push(SessionOutput::NotificationIngest(
                NotificationIngestOutcome::known_reserved(
                    family,
                    channel,
                    frame_len,
                    monotonic_ms,
                    ReservedPayloadEvidence {
                        classifier: PayloadClassifier::selector(evidence.selector),
                        body_len: PayloadBodyLen::from_bytes(evidence.body.len()),
                        retained_payload: RetainedNotificationPayload::from_bytes(evidence.body),
                        verification: VerificationStatus::HardwareVerified,
                    },
                ),
            ));
        } else {
            output.push(SessionOutput::NotificationIngest(
                NotificationIngestOutcome::parser_gap(
                    family,
                    channel,
                    frame_len,
                    monotonic_ms,
                    ParserGapEvidence {
                        classifier: PayloadClassifier::selector(evidence.selector),
                        body_len: PayloadBodyLen::from_bytes(evidence.body.len()),
                        retained_payload: RetainedNotificationPayload::from_bytes(evidence.body),
                    },
                ),
            ));
        }
        return;
    }

    output.push(SessionOutput::NotificationIngest(
        NotificationIngestOutcome::semantic_events(
            family,
            channel,
            frame_len,
            monotonic_ms,
            event_count,
        ),
    ));
}

/// Begode/Gotway notification decoder for Falcon read-only telemetry.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BegodeNotificationDecoder {
    reassembler: BegodeFrameReassembler,
    state: Box<BegodeDecoderState>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct BegodeDecoderState {
    context: BegodeTelemetryContext,
    pack_voltage_profile: BegodePackVoltageProfile,
}

impl Default for BegodeNotificationDecoder {
    fn default() -> Self {
        Self::with_pack_voltage_profile(begode_falcon_target_voltage_profile())
    }
}

impl BegodeNotificationDecoder {
    /// Creates a Begode decoder with an explicit pack-voltage profile.
    #[must_use]
    pub fn with_pack_voltage_profile(profile: BegodePackVoltageProfile) -> Self {
        Self {
            reassembler: BegodeFrameReassembler::default(),
            state: Box::new(BegodeDecoderState {
                context: BegodeTelemetryContext::default(),
                pack_voltage_profile: profile,
            }),
        }
    }

    /// Returns the pack-voltage profile used for Live A scaling.
    #[must_use]
    pub fn pack_voltage_profile(&self) -> BegodePackVoltageProfile {
        self.state.pack_voltage_profile
    }
}

impl ReadOnlyNotificationDecoder for BegodeNotificationDecoder {
    fn next_tick_at(&self) -> Option<MonotonicTimestamp> {
        self.state.context.next_charging_tick_at()
    }

    fn on_tick(&mut self, at: MonotonicTimestamp, output: &mut Vec<SessionOutput>) {
        if let Some(delta) = self.state.context.charging_tick(at) {
            output.push(SessionOutput::Event(DeviceEvent::Telemetry(delta)));
        }
    }

    fn reset(&mut self) {
        self.reassembler.reset();
        self.state.context.reset();
    }

    fn handle_notification(
        &mut self,
        family: ProtocolFamily,
        channel: GattChannel,
        bytes: &[u8],
        monotonic_ms: MonotonicTimestamp,
        output: &mut Vec<SessionOutput>,
    ) {
        let mut event_count = SemanticEventCount::default();
        let mut completed_frame = false;
        for byte in bytes {
            match self.reassembler.feed_byte_result_at(*byte, monotonic_ms) {
                Ok(BegodeFrameParseResult::Complete(frame)) => {
                    completed_frame = true;
                    event_count = event_count.saturating_add(push_begode_frame(
                        family,
                        channel,
                        &mut self.state.context,
                        self.state.pack_voltage_profile,
                        &frame,
                        monotonic_ms,
                        output,
                    ));
                }
                Ok(BegodeFrameParseResult::Seeking | BegodeFrameParseResult::Buffered) => {}
                Err(BegodeFrameError::InvalidFrame) => {
                    push_parser_error(ParserError::MalformedFrame, output);
                    output.push(SessionOutput::NotificationIngest(
                        NotificationIngestOutcome::parser_diagnostic(
                            family,
                            channel,
                            NotificationByteLen::from_bytes(bytes.len()),
                            monotonic_ms,
                            ParserError::MalformedFrame,
                        ),
                    ));
                    return;
                }
            }
        }

        // Complete unsupported frames already emitted their retained evidence;
        // they are not waiting for another notification to finish a frame.
        if completed_frame && event_count.as_events() == 0 {
            return;
        }
        output.push(SessionOutput::NotificationIngest(
            if event_count.as_events() > 0 {
                NotificationIngestOutcome::semantic_events(
                    family,
                    channel,
                    NotificationByteLen::from_bytes(bytes.len()),
                    monotonic_ms,
                    event_count,
                )
            } else {
                NotificationIngestOutcome::buffered_fragment(
                    family,
                    channel,
                    NotificationByteLen::from_bytes(bytes.len()),
                    monotonic_ms,
                )
            },
        ));
    }
}

/// Application discovery independent of VESC protocol and physical vehicle type.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum VescApplicationDiscovery {
    /// A bounded Refloat query has not completed.
    #[default]
    Pending,
    /// A validated Refloat INFO response identified the installed application.
    Refloat,
    /// Valid non-Refloat INFO, or no response after a fully submitted query's response interval.
    Absent,
}

const REFLOAT_DISCOVERY_TIMEOUT_MS: u64 = 2_000;
const REFLOAT_QUERY_ADMISSION_TIMEOUT_MS: u64 = 5_000;
const MAX_APPLICATION_QUERY_FRAGMENTS: usize = 32;
const MOTOR_CONFIG_POLL_INTERVAL_MS: u64 = 2_000;
const MAX_MOTOR_CONFIG_ATTEMPTS: u8 = 4;
const REFLOAT_MASKED_FALLBACK_POLLS: u8 = 5;

/// Transport evidence retained independently from installed-application evidence.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VescApplicationQueryState {
    /// No application query has been emitted for this protocol owner.
    NotRequested,
    /// Native submission is still permitted before the exclusive deadline.
    Queued {
        /// Attempt-local query identity.
        query_id: u64,
        /// Exclusive native submission deadline.
        submit_before_ms: u64,
    },
    /// All fragments were submitted; the response interval starts at the final receipt.
    AwaitingResponse {
        /// Attempt-local query identity.
        query_id: u64,
        /// Actual native submission time of the final fragment.
        submitted_at_ms: u64,
        /// Inclusive response expiration boundary.
        response_deadline_ms: u64,
    },
    /// No fragment was submitted before cancellation, rejection, or admission expiry.
    KnownUnsent {
        /// Retired query identity.
        query_id: u64,
    },
    /// Some bytes may have reached the controller; reconnect is required for recovery.
    PartialUncertain {
        /// Retired query identity.
        query_id: u64,
    },
    /// A fully submitted query received no response before its deadline; the tombstone remains.
    ResponseExpired {
        /// Submitted query identity retained until link reset.
        query_id: u64,
    },
    /// A validated response settled the current fully submitted query.
    Resolved,
}

#[derive(Clone, Debug)]
struct QueuedApplicationQuery {
    write: cutout_core::ApplicationQueryWrite,
    emitted_at_ms: u64,
    fragment_count: Option<usize>,
    submitted: [bool; MAX_APPLICATION_QUERY_FRAGMENTS],
}

impl QueuedApplicationQuery {
    fn has_submission(&self) -> bool {
        self.submitted.iter().any(|submitted| *submitted)
    }

    fn failed_state(&self) -> ApplicationQueryProgress {
        if self.has_submission() {
            ApplicationQueryProgress::PartialUncertain {
                query_id: self.write.id.get(),
            }
        } else {
            ApplicationQueryProgress::KnownUnsent {
                query_id: self.write.id.get(),
            }
        }
    }
}

#[derive(Clone, Debug, Default)]
enum ApplicationQueryProgress {
    #[default]
    NotRequested,
    Queued(QueuedApplicationQuery),
    Awaiting {
        query_id: u64,
        submitted_at_ms: u64,
        deadline_ms: u64,
    },
    ResponseExpired {
        query_id: u64,
    },
    Resolved {
        query_id: u64,
    },
    KnownUnsent {
        query_id: u64,
    },
    PartialUncertain {
        query_id: u64,
    },
}

/// Passive application observations and native query lifecycle are independent facts.
#[derive(Clone, Debug, Default)]
struct RefloatDiscovery {
    observed: Option<VescApplicationDiscovery>,
    query: ApplicationQueryProgress,
}

impl RefloatDiscovery {
    const fn application(&self) -> VescApplicationDiscovery {
        if let Some(observed) = self.observed {
            return observed;
        }
        match self.query {
            ApplicationQueryProgress::ResponseExpired { .. } => VescApplicationDiscovery::Absent,
            _ => VescApplicationDiscovery::Pending,
        }
    }

    const fn query_state(&self) -> VescApplicationQueryState {
        match &self.query {
            ApplicationQueryProgress::NotRequested => VescApplicationQueryState::NotRequested,
            ApplicationQueryProgress::Queued(query) => VescApplicationQueryState::Queued {
                query_id: query.write.id.get(),
                submit_before_ms: query.write.submit_before.get(),
            },
            ApplicationQueryProgress::Awaiting {
                query_id,
                submitted_at_ms,
                deadline_ms,
            } => VescApplicationQueryState::AwaitingResponse {
                query_id: *query_id,
                submitted_at_ms: *submitted_at_ms,
                response_deadline_ms: *deadline_ms,
            },
            ApplicationQueryProgress::ResponseExpired { query_id } => {
                VescApplicationQueryState::ResponseExpired {
                    query_id: *query_id,
                }
            }
            ApplicationQueryProgress::KnownUnsent { query_id } => {
                VescApplicationQueryState::KnownUnsent {
                    query_id: *query_id,
                }
            }
            ApplicationQueryProgress::PartialUncertain { query_id } => {
                VescApplicationQueryState::PartialUncertain {
                    query_id: *query_id,
                }
            }
            ApplicationQueryProgress::Resolved { .. } => VescApplicationQueryState::Resolved,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum VescUserDrivetrain {
    Live(cutout_core::VescDrivetrain),
    #[cfg(feature = "capture-replay")]
    Replay(cutout_core::VescDrivetrain),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct VescFirmwareVersion {
    major: u8,
    minor: u8,
}

impl VescFirmwareVersion {
    const fn as_tuple(self) -> (u8, u8) {
        (self.major, self.minor)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum FirmwareBuildEvidence<T> {
    NotReported,
    Reported(T),
}

impl<T: PartialEq> FirmwareBuildEvidence<T> {
    fn conflicts_with(&self, incoming: &Self) -> bool {
        match (self, incoming) {
            (Self::Reported(previous), Self::Reported(next)) => previous != next,
            (Self::NotReported, Self::NotReported)
            | (Self::NotReported, Self::Reported(_))
            | (Self::Reported(_), Self::NotReported) => false,
        }
    }
}

impl<T: Clone> FirmwareBuildEvidence<T> {
    fn incorporate(&mut self, incoming: &Self) {
        if let Self::Reported(value) = incoming {
            *self = Self::Reported(value.clone());
        }
    }
}

/// Firmware identity retains optional build facts without treating omitted fields as changes.
#[derive(Clone, Debug, Eq, PartialEq)]
struct VescFirmwareIdentity {
    version: VescFirmwareVersion,
    test_version: FirmwareBuildEvidence<u8>,
    commit_hash: FirmwareBuildEvidence<ArrayString<{ crate::VESC_MAX_HASH_LEN }>>,
    user_commit_hash: FirmwareBuildEvidence<ArrayString<{ crate::VESC_MAX_HASH_LEN }>>,
}

impl VescFirmwareIdentity {
    fn reported_hash(
        value: Option<&str>,
    ) -> FirmwareBuildEvidence<ArrayString<{ crate::VESC_MAX_HASH_LEN }>> {
        value.map_or(FirmwareBuildEvidence::NotReported, |value| {
            let mut hash = ArrayString::new();
            hash.try_push_str(value)
                .expect("firmware hash evidence is already bounded");
            FirmwareBuildEvidence::Reported(hash)
        })
    }

    fn from_reply(reply: &VescReadOnlyReply) -> Option<Self> {
        let VescReadOnlyReply::FirmwareInfo {
            major,
            minor,
            build,
        } = reply
        else {
            return None;
        };

        // Preserve each field's wire presence: an omitted value cannot replace this identity,
        // while an explicitly reported zero or empty hash remains comparable evidence.
        Some(Self {
            version: VescFirmwareVersion {
                major: *major,
                minor: *minor,
            },
            test_version: build.test_version_number().map_or(
                FirmwareBuildEvidence::NotReported,
                FirmwareBuildEvidence::Reported,
            ),
            commit_hash: Self::reported_hash(build.commit_hash()),
            user_commit_hash: Self::reported_hash(build.user_commit_hash()),
        })
    }

    fn conflicts_with(&self, incoming: &Self) -> bool {
        self.version != incoming.version
            || self.test_version.conflicts_with(&incoming.test_version)
            || self.commit_hash.conflicts_with(&incoming.commit_hash)
            || self
                .user_commit_hash
                .conflicts_with(&incoming.user_commit_hash)
    }

    fn incorporate(&mut self, incoming: &Self) {
        self.test_version.incorporate(&incoming.test_version);
        self.commit_hash.incorporate(&incoming.commit_hash);
        self.user_commit_hash
            .incorporate(&incoming.user_commit_hash);
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum VescIdentityTransition {
    NotObserved,
    FirstObservation,
    SameIdentity,
    Replacement,
}

impl VescIdentityTransition {
    const fn replaces_current(self) -> bool {
        match self {
            Self::Replacement => true,
            Self::NotObserved | Self::FirstObservation | Self::SameIdentity => false,
        }
    }
}

/// Generic VESC notification decoder for read-only UART replies.
#[allow(
    clippy::struct_excessive_bools,
    reason = "These flags represent independent decoder streams and observations."
)]
#[derive(Clone, Debug, Default)]
pub struct VescNotificationDecoder {
    stream: VescReadOnlyStreamDecoder,
    refloat_stream: RefloatStreamDecoder,
    configured_board_profile: Option<VescBoardProfile>,
    user_drivetrain: Option<VescUserDrivetrain>,
    learned_board_profile: Option<VescBoardProfile>,
    motor_configuration: Option<crate::VescMotorConfiguration>,
    motor_config_polling_paused: bool,
    application_resolved_at_ms: Option<u64>,
    #[cfg(feature = "capture-replay")]
    last_calculated_speed_geometry: Option<cutout_core::VescSpeedGeometry>,
    last_poll_ms: Option<u64>,
    last_motor_config_poll_ms: Option<u64>,
    motor_config_attempts: u8,
    now_ms: u64,
    polling: bool,
    motor_config_received: bool,
    refloat_discovery: RefloatDiscovery,
    last_application_query_id: u64,
    refloat_package: Option<crate::RefloatInfo>,
    refloat_package_is_compatible: Option<bool>,
    refloat_masked_replies: u32,
    refloat_masked_polls_without_reply: u8,
    refloat_config: Option<(crate::refloat_settings::RefloatSettings, MonotonicTimestamp)>,
    refloat_config_generation: u64,
    motor_settings: Option<(
        crate::vesc_configuration::VescConfiguration,
        MonotonicTimestamp,
    )>,
    app_settings: Option<(
        crate::vesc_configuration::VescConfiguration,
        MonotonicTimestamp,
    )>,
    motor_settings_generation: u64,
    app_settings_generation: u64,
    firmware_identity: Option<VescFirmwareIdentity>,
    controller_id: Option<u8>,
    refloat_stream_pending: bool,
    refloat_provisional_active: bool,
    generic_stream_pending: bool,
    generic_prefix: ArrayVec<u8, 4>,
}

impl VescNotificationDecoder {
    fn battery_estimation_profile(&self) -> Option<crate::vesc_codec::VescBatteryProfile> {
        self.board_profile()
            .and_then(|profile| profile.battery_profile)
            .filter(|profile| profile.series_cells.get() > 0)
    }

    fn board_profile(&self) -> Option<VescBoardProfile> {
        let reported = self.configured_board_profile.or(self.learned_board_profile);
        match (self.refloat_discovery.application(), self.user_drivetrain) {
            (VescApplicationDiscovery::Absent, Some(VescUserDrivetrain::Live(value))) => Some(
                reported
                    .unwrap_or_else(VescBoardProfile::without_geometry)
                    .with_speed_geometry(value.geometry()),
            ),
            #[cfg(feature = "capture-replay")]
            (
                VescApplicationDiscovery::Pending | VescApplicationDiscovery::Absent,
                Some(VescUserDrivetrain::Replay(value)),
            ) => Some(
                reported
                    .unwrap_or_else(VescBoardProfile::without_geometry)
                    .with_speed_geometry(value.geometry()),
            ),
            _ => reported,
        }
    }

    /// Creates a VESC decoder that can calculate speed from explicit board geometry.
    #[must_use]
    pub fn with_board_profile(board_profile: VescBoardProfile) -> Self {
        Self {
            stream: VescReadOnlyStreamDecoder::new(),
            refloat_stream: RefloatStreamDecoder::new(),
            configured_board_profile: Some(board_profile),
            user_drivetrain: None,
            learned_board_profile: None,
            motor_configuration: None,
            motor_config_polling_paused: false,
            application_resolved_at_ms: None,
            #[cfg(feature = "capture-replay")]
            last_calculated_speed_geometry: None,
            last_poll_ms: None,
            last_motor_config_poll_ms: None,
            motor_config_attempts: 0,
            now_ms: 0,
            polling: false,
            motor_config_received: false,
            refloat_discovery: RefloatDiscovery::default(),
            last_application_query_id: 0,
            refloat_package: None,
            refloat_package_is_compatible: None,
            refloat_masked_replies: 0,
            refloat_masked_polls_without_reply: 0,
            refloat_config: None,
            refloat_config_generation: 0,
            motor_settings: None,
            app_settings: None,
            motor_settings_generation: 0,
            app_settings_generation: 0,
            firmware_identity: None,
            controller_id: None,
            refloat_stream_pending: false,
            refloat_provisional_active: false,
            generic_stream_pending: false,
            generic_prefix: ArrayVec::new_const(),
        }
    }

    fn handle_refloat_notification(
        &mut self,
        family: ProtocolFamily,
        channel: GattChannel,
        bytes: &[u8],
        monotonic_ms: MonotonicTimestamp,
        output: &mut Vec<SessionOutput>,
    ) -> bool {
        let reports_battery_current = self
            .board_profile()
            .is_some_and(|profile| profile.reports_battery_current);
        let mut package = None;
        let mut masked_replies = 0_u32;
        let mut previously_observed_package = self.refloat_package.clone();
        let mut package_is_compatible = self.refloat_package_is_compatible;
        let mut provisional_refloat_active = self.refloat_provisional_active;
        let mut identity_reset_count = 0_usize;
        let mut emitted_semantic_events = 0_usize;
        let result = self.refloat_stream.feed_result(bytes, |reply| {
            match reply {
                RefloatReply::Info(info) => {
                    let package_is_refloat = info.package_name.eq_ignore_ascii_case("Refloat");
                    package_is_compatible = Some(package_is_refloat);
                    let package_identity_changed = previously_observed_package
                        .as_ref()
                        .is_some_and(|previous| !previous.same_package_identity(info));
                    let incompatible_info_resolves_provisional_stream = previously_observed_package
                        .is_none()
                        && !package_is_refloat
                        && provisional_refloat_active;
                    if package_identity_changed || incompatible_info_resolves_provisional_stream {
                        output.push(SessionOutput::Event(DeviceEvent::Telemetry(
                            cutout_core::TelemetryDelta {
                                refloat_warning: Some(cutout_core::RideWarning::None),
                                refloat_fault_code: cutout_core::TelemetryFieldUpdate::Invalid,
                                ride_stop_reason: Some(cutout_core::RideStopReason::None),
                                ..cutout_core::TelemetryDelta::empty(monotonic_ms)
                            },
                        )));
                        identity_reset_count = identity_reset_count.saturating_add(1);
                        emitted_semantic_events = emitted_semantic_events.saturating_add(1);
                    }
                    provisional_refloat_active = false;
                    previously_observed_package = Some(info.clone());
                    package = Some(info.clone());
                }
                RefloatReply::RealtimeDataMasked(_) => {
                    if package_is_compatible.unwrap_or(true) {
                        masked_replies = masked_replies.saturating_add(1);
                        provisional_refloat_active = true;
                    }
                }
                RefloatReply::RealtimeData(_) | RefloatReply::AllData(_) => {
                    if package_is_compatible.unwrap_or(true) {
                        provisional_refloat_active = true;
                    }
                }
                RefloatReply::RealtimeFieldIds(_) => {}
            }
            if package_is_compatible.unwrap_or(true) {
                let output_start = output.len();
                push_refloat_reply(reply, monotonic_ms, reports_battery_current, output);
                let emitted_telemetry = output
                    .get(output_start..)
                    .unwrap_or_default()
                    .iter()
                    .filter(|item| matches!(item, SessionOutput::Event(DeviceEvent::Telemetry(_))))
                    .count();
                emitted_semantic_events = emitted_semantic_events.saturating_add(emitted_telemetry);
            }
        });
        if masked_replies > 0 {
            self.refloat_masked_replies =
                self.refloat_masked_replies.saturating_add(masked_replies);
            self.refloat_masked_polls_without_reply = 0;
        }
        self.refloat_package_is_compatible = package_is_compatible;
        self.refloat_provisional_active = provisional_refloat_active;
        if let Some(package) = package {
            self.advance_application_query_deadlines(monotonic_ms);
            self.refloat_discovery.observed =
                Some(if package.package_name.eq_ignore_ascii_case("Refloat") {
                    VescApplicationDiscovery::Refloat
                } else {
                    VescApplicationDiscovery::Absent
                });
            self.application_resolved_at_ms = (self.refloat_discovery.observed
                == Some(VescApplicationDiscovery::Absent))
            .then_some(monotonic_ms.get());
            if let ApplicationQueryProgress::Awaiting {
                query_id,
                submitted_at_ms,
                ..
            } = self.refloat_discovery.query
                && monotonic_ms.get() >= submitted_at_ms
            {
                self.refloat_discovery.query = ApplicationQueryProgress::Resolved { query_id };
            }
            if identity_reset_count > 0
                || self
                    .refloat_package
                    .as_ref()
                    .is_none_or(|previous| !previous.same_package_identity(&package))
            {
                self.refloat_config = None;
                self.refloat_masked_replies = 0;
                self.refloat_masked_polls_without_reply = 0;
            }
            self.refloat_package = Some(package);
        }

        match result {
            Ok(RefloatStreamResult::Replies {
                malformed_frames, ..
            }) => {
                self.refloat_stream_pending = false;
                if malformed_frames {
                    push_parser_error(ParserError::MalformedFrame, output);
                }
                output.push(SessionOutput::NotificationIngest(
                    NotificationIngestOutcome::semantic_events(
                        family,
                        channel,
                        NotificationByteLen::from_bytes(bytes.len()),
                        monotonic_ms,
                        SemanticEventCount::from_events(emitted_semantic_events),
                    ),
                ));
                true
            }
            Ok(RefloatStreamResult::Buffered) => {
                self.refloat_stream_pending = true;
                false
            }
            Err(
                RefloatCodecError::UnexpectedVescCommand
                | RefloatCodecError::UnexpectedPackageInterface
                | RefloatCodecError::UnsupportedCommand,
            ) => {
                self.refloat_stream_pending = false;
                false
            }
            Err(_) => {
                self.refloat_stream_pending = false;
                push_parser_error(ParserError::MalformedFrame, output);
                output.push(SessionOutput::NotificationIngest(
                    NotificationIngestOutcome::parser_diagnostic(
                        family,
                        channel,
                        NotificationByteLen::from_bytes(bytes.len()),
                        monotonic_ms,
                        ParserError::MalformedFrame,
                    ),
                ));
                true
            }
        }
    }
}

impl ReadOnlyNotificationDecoder for VescNotificationDecoder {
    fn observe_host_time(&mut self, at: MonotonicTimestamp) {
        self.now_ms = at.as_milliseconds();
        self.advance_application_query_deadlines(at);
    }

    fn application_query_is_current(
        &self,
        id: cutout_core::ApplicationQueryId,
        at: MonotonicTimestamp,
    ) -> bool {
        Self::application_query_is_current(self, id, at)
    }

    fn record_application_query_transport(
        &mut self,
        id: cutout_core::ApplicationQueryId,
        index: u16,
        count: u16,
        status: cutout_core::ApplicationQueryTransportStatus,
        at: MonotonicTimestamp,
    ) -> bool {
        Self::record_application_query_transport(self, id, index, count, status, at)
    }

    fn next_tick_at(&self) -> Option<MonotonicTimestamp> {
        self.polling.then(|| {
            MonotonicTimestamp::new(self.last_poll_ms.unwrap_or(self.now_ms).saturating_add(100))
        })
    }

    fn reset(&mut self) {
        self.stream = VescReadOnlyStreamDecoder::new();
        self.refloat_stream = RefloatStreamDecoder::new();
        #[cfg(feature = "capture-replay")]
        {
            self.last_calculated_speed_geometry = None;
        }
        self.last_poll_ms = None;
        self.last_motor_config_poll_ms = None;
        self.motor_config_attempts = 0;
        self.now_ms = 0;
        self.polling = false;
        self.motor_config_received = false;
        self.refloat_discovery = RefloatDiscovery::default();
        self.refloat_package = None;
        self.refloat_package_is_compatible = None;
        self.refloat_masked_replies = 0;
        self.refloat_masked_polls_without_reply = 0;
        self.refloat_config = None;
        self.refloat_config_generation = 0;
        self.motor_settings = None;
        self.app_settings = None;
        self.motor_settings_generation = 0;
        self.app_settings_generation = 0;
        self.firmware_identity = None;
        self.controller_id = None;
        self.refloat_provisional_active = false;
        self.learned_board_profile = None;
        self.motor_configuration = None;
        self.motor_config_polling_paused = false;
        self.application_resolved_at_ms = None;
        self.refloat_stream_pending = false;
        self.generic_stream_pending = false;
        self.generic_prefix.clear();
    }

    fn on_tick(&mut self, monotonic_ms: MonotonicTimestamp, output: &mut Vec<SessionOutput>) {
        self.observe_host_time(monotonic_ms);
        if self.polling {
            self.poll_if_due(output);
        }
    }

    fn on_read_command(&mut self, kind: CommandKind, output: &mut Vec<SessionOutput>) -> bool {
        if kind != CommandKind::RequestTelemetry {
            return false;
        }
        self.polling = true;
        self.poll_if_due(output);
        true
    }

    fn handle_notification(
        &mut self,
        family: ProtocolFamily,
        channel: GattChannel,
        bytes: &[u8],
        monotonic_ms: MonotonicTimestamp,
        output: &mut Vec<SessionOutput>,
    ) {
        if bytes.len() > MAX_VESC_NOTIFICATION_BATCH_BYTES {
            self.reject_oversized_notification(output);
            return;
        }
        let mut pending = ArrayVec::<PendingVescNotification<'_>, 2>::new();
        if pending
            .try_push(PendingVescNotification::borrowed(bytes))
            .is_err()
        {
            self.reject_oversized_notification(output);
            return;
        }
        let metadata = NotificationMetadata {
            family,
            channel,
            monotonic_ms,
        };
        let mut dispatches = 0;
        while let Some(notification) = pending.pop() {
            dispatches += 1;
            if dispatches > MAX_VESC_NOTIFICATION_DISPATCHES {
                self.reject_oversized_notification(output);
                return;
            }
            self.dispatch_notification(&notification, metadata, output, &mut pending);
        }
    }
}

impl VescNotificationDecoder {
    fn enqueue_notification_tail<'a>(
        &mut self,
        pending: &mut ArrayVec<PendingVescNotification<'a>, 2>,
        bytes: &[u8],
        borrowed_source: Option<&'a [u8]>,
        start: usize,
        output: &mut Vec<SessionOutput>,
    ) -> bool {
        let Some(tail) = bytes.get(start..) else {
            self.reject_oversized_notification(output);
            pending.clear();
            return false;
        };
        let notification = if let Some(source) = borrowed_source {
            let Some(tail) = source.get(start..) else {
                self.reject_oversized_notification(output);
                pending.clear();
                return false;
            };
            PendingVescNotification::borrowed(tail)
        } else {
            let Some(tail_copy) = PendingVescNotification::owned(tail) else {
                self.reject_oversized_notification(output);
                pending.clear();
                return false;
            };
            tail_copy
        };
        if pending.try_push(notification).is_err() {
            self.reject_oversized_notification(output);
            pending.clear();
            return false;
        }
        true
    }

    fn dispatch_notification<'a>(
        &mut self,
        notification: &PendingVescNotification<'a>,
        metadata: NotificationMetadata,
        output: &mut Vec<SessionOutput>,
        pending: &mut ArrayVec<PendingVescNotification<'a>, 2>,
    ) {
        self.dispatch_notification_slice(
            metadata,
            notification.as_bytes(),
            notification.borrowed,
            output,
            pending,
        );
    }

    fn dispatch_notification_slice<'a>(
        &mut self,
        metadata: NotificationMetadata,
        bytes: &[u8],
        borrowed_source: Option<&'a [u8]>,
        output: &mut Vec<SessionOutput>,
        pending: &mut ArrayVec<PendingVescNotification<'a>, 2>,
    ) {
        if (self.refloat_stream_pending && complete_vesc_frame_len(bytes).is_none())
            || self.generic_stream_pending
            || !self.generic_prefix.is_empty()
        {
            self.handle_notification_chunk(metadata, bytes, borrowed_source, output, pending);
            return;
        }
        if !(match bytes.first() {
            Some(2 | 3) => true,
            _ => false,
        }) && let Some(start) = bytes.iter().position(|byte| *byte == 2 || *byte == 3)
        {
            let Some(candidate) = bytes.get(start..) else {
                return;
            };
            let candidate_source = borrowed_source.and_then(|source| source.get(start..));
            if let Some(frame_len) = complete_vesc_frame_len(candidate) {
                let Some(frame) = candidate.get(..frame_len) else {
                    return;
                };
                if frame_len < candidate.len()
                    && !self.enqueue_notification_tail(
                        pending,
                        candidate,
                        candidate_source,
                        frame_len,
                        output,
                    )
                {
                    return;
                }
                self.handle_notification_chunk(
                    metadata,
                    frame,
                    candidate_source.and_then(|source| source.get(..frame_len)),
                    output,
                    pending,
                );
                return;
            }
            self.handle_notification_chunk(metadata, candidate, candidate_source, output, pending);
            return;
        }
        if let Some(frame_len) = complete_vesc_frame_len(bytes) {
            let Some(frame) = bytes.get(..frame_len) else {
                return;
            };
            if frame_len < bytes.len()
                && !self.enqueue_notification_tail(
                    pending,
                    bytes,
                    borrowed_source,
                    frame_len,
                    output,
                )
            {
                return;
            }
            self.handle_notification_chunk(
                metadata,
                frame,
                borrowed_source.and_then(|source| source.get(..frame_len)),
                output,
                pending,
            );
            return;
        }
        self.handle_notification_chunk(metadata, bytes, borrowed_source, output, pending);
    }
}

impl VescNotificationDecoder {
    fn application_query_state(&self) -> VescApplicationQueryState {
        self.refloat_discovery.query_state()
    }

    fn application_query_deadline(&self) -> Option<MonotonicTimestamp> {
        match &self.refloat_discovery.query {
            ApplicationQueryProgress::Queued(query) => Some(query.write.submit_before),
            ApplicationQueryProgress::Awaiting { deadline_ms, .. } => {
                Some(MonotonicTimestamp::new(*deadline_ms))
            }
            _ => None,
        }
    }

    fn advance_application_query_deadlines(&mut self, at: MonotonicTimestamp) {
        match &self.refloat_discovery.query {
            ApplicationQueryProgress::Queued(query)
                if at.get() >= query.write.submit_before.get() =>
            {
                self.refloat_discovery.query = query.failed_state();
            }
            ApplicationQueryProgress::Awaiting {
                query_id,
                deadline_ms,
                ..
            } if at.get() >= *deadline_ms => {
                self.application_resolved_at_ms = Some(at.get());
                self.refloat_discovery.query = ApplicationQueryProgress::ResponseExpired {
                    query_id: *query_id,
                };
            }
            _ => {}
        }
    }

    fn application_query_is_current(
        &self,
        id: cutout_core::ApplicationQueryId,
        at: MonotonicTimestamp,
    ) -> bool {
        match &self.refloat_discovery.query {
            ApplicationQueryProgress::Queued(query) => {
                query.write.id == id
                    && at.get() >= query.emitted_at_ms
                    && at.get() < query.write.submit_before.get()
            }
            _ => false,
        }
    }

    fn record_application_query_transport(
        &mut self,
        id: cutout_core::ApplicationQueryId,
        fragment_index: u16,
        fragment_count: u16,
        status: cutout_core::ApplicationQueryTransportStatus,
        at: MonotonicTimestamp,
    ) -> bool {
        use cutout_core::ApplicationQueryTransportStatus;
        if let ApplicationQueryProgress::KnownUnsent { query_id } = self.refloat_discovery.query
            && query_id == id.get()
            && (status == ApplicationQueryTransportStatus::Submitted
                || status == ApplicationQueryTransportStatus::SubmissionUnknown)
        {
            // A native receipt is evidence even when submission authorization already expired.
            // Retain uncertainty without reopening either submission or response admission.
            self.refloat_discovery.query = ApplicationQueryProgress::PartialUncertain { query_id };
            return true;
        }
        let ApplicationQueryProgress::Queued(query) = &mut self.refloat_discovery.query else {
            return false;
        };
        if query.write.id != id || at.get() < query.emitted_at_ms {
            return false;
        }
        if status == ApplicationQueryTransportStatus::SubmissionUnknown {
            self.refloat_discovery.query =
                ApplicationQueryProgress::PartialUncertain { query_id: id.get() };
            return true;
        }
        let index = usize::from(fragment_index);
        let count = usize::from(fragment_count);
        if count == 0
            || count > MAX_APPLICATION_QUERY_FRAGMENTS
            || index >= count
            || query
                .fragment_count
                .is_some_and(|expected| expected != count)
        {
            self.refloat_discovery.query =
                if status == ApplicationQueryTransportStatus::Submitted || query.has_submission() {
                    ApplicationQueryProgress::PartialUncertain { query_id: id.get() }
                } else {
                    ApplicationQueryProgress::KnownUnsent { query_id: id.get() }
                };
            return false;
        }
        query.fragment_count = Some(count);
        if query.submitted.get(index).copied().unwrap_or(false) {
            return false;
        }
        if status == ApplicationQueryTransportStatus::Submitted
            && let Some(fragment) = query.submitted.get_mut(index)
        {
            *fragment = true;
        }
        if at.get() >= query.write.submit_before.get() {
            self.refloat_discovery.query = query.failed_state();
            return false;
        }
        match status {
            ApplicationQueryTransportStatus::Queued => {}
            ApplicationQueryTransportStatus::Submitted => {
                if query
                    .submitted
                    .get(..count)
                    .is_some_and(|fragments| fragments.iter().all(|submitted| *submitted))
                {
                    self.refloat_discovery.query = ApplicationQueryProgress::Awaiting {
                        query_id: id.get(),
                        submitted_at_ms: at.get(),
                        deadline_ms: at.get().saturating_add(REFLOAT_DISCOVERY_TIMEOUT_MS),
                    };
                }
            }
            ApplicationQueryTransportStatus::Rejected
            | ApplicationQueryTransportStatus::Cancelled => {
                self.refloat_discovery.query = query.failed_state();
            }
            ApplicationQueryTransportStatus::SubmissionUnknown => {
                unreachable!("handled before fragment accounting")
            }
        }
        true
    }

    fn refloat_supports_masked_realtime(&self) -> bool {
        self.refloat_package
            .as_ref()
            .is_some_and(|pkg| (pkg.package_major, pkg.package_minor) >= (1, 3))
            && (self.refloat_masked_replies > 0
                || self.refloat_masked_polls_without_reply < REFLOAT_MASKED_FALLBACK_POLLS)
    }

    fn next_motor_config_request(&mut self) -> Option<VescReadOnlyRequest> {
        if self.motor_config_received || self.motor_config_attempts >= MAX_MOTOR_CONFIG_ATTEMPTS {
            return None;
        }
        if self
            .last_motor_config_poll_ms
            .is_some_and(|last| self.now_ms.saturating_sub(last) < MOTOR_CONFIG_POLL_INTERVAL_MS)
        {
            return None;
        }
        self.last_motor_config_poll_ms = Some(self.now_ms);
        let attempt = self.motor_config_attempts;
        self.motor_config_attempts = self.motor_config_attempts.saturating_add(1);
        Some(if attempt < 2 {
            VescReadOnlyRequest::MotorConfig
        } else {
            VescReadOnlyRequest::MotorSetupConfig
        })
    }

    fn poll_if_due(&mut self, output: &mut Vec<SessionOutput>) {
        if self
            .last_poll_ms
            .is_some_and(|last| self.now_ms.saturating_sub(last) < 100)
        {
            return;
        }
        self.last_poll_ms = Some(self.now_ms);
        let application_was_pending =
            self.refloat_discovery.application() == VescApplicationDiscovery::Pending;
        self.advance_application_query_deadlines(MonotonicTimestamp::new(self.now_ms));
        if self.refloat_discovery.application() == VescApplicationDiscovery::Refloat {
            let request = if self.refloat_stream.field_ids().is_some() {
                RefloatReadOnlyRequest::RealtimeData
            } else if self.refloat_supports_masked_realtime() {
                if self.refloat_masked_replies == 0 {
                    self.refloat_masked_polls_without_reply =
                        self.refloat_masked_polls_without_reply.saturating_add(1);
                }
                RefloatReadOnlyRequest::RealtimeDataMasked
            } else {
                RefloatReadOnlyRequest::AllData
            };
            push_vesc_read_request(VescReadOnlyRequest::Refloat(request), output);
        } else if self.refloat_discovery.observed.is_none()
            && let ApplicationQueryProgress::NotRequested = self.refloat_discovery.query
        {
            let Some(id) = self.last_application_query_id.checked_add(1) else {
                return;
            };
            self.last_application_query_id = id;
            let query = cutout_core::ApplicationQueryWrite {
                id: cutout_core::ApplicationQueryId::new(id),
                submit_before: MonotonicTimestamp::new(
                    self.now_ms
                        .saturating_add(REFLOAT_QUERY_ADMISSION_TIMEOUT_MS),
                ),
            };
            self.refloat_discovery.query =
                ApplicationQueryProgress::Queued(QueuedApplicationQuery {
                    write: query,
                    emitted_at_ms: self.now_ms,
                    fragment_count: None,
                    submitted: [false; MAX_APPLICATION_QUERY_FRAGMENTS],
                });
            let start = output.len();
            push_vesc_read_request(
                VescReadOnlyRequest::Refloat(RefloatReadOnlyRequest::Info),
                output,
            );
            if let Some(SessionOutput::Transport(TransportAction::Write { bytes, .. })) =
                output.get_mut(start)
            {
                bytes.set_application_query(query);
            }
        }
        if !application_was_pending
            && !self.motor_config_polling_paused
            && self
                .application_resolved_at_ms
                .is_none_or(|resolved_at| self.now_ms.saturating_sub(resolved_at) >= 100)
            && self.refloat_discovery.application() != VescApplicationDiscovery::Pending
            && let Some(config_request) = self.next_motor_config_request()
        {
            push_vesc_read_request(config_request, output);
        }
        push_vesc_read_request(VescReadOnlyRequest::Values, output);
    }

    #[allow(
        clippy::too_many_lines,
        reason = "This parser keeps stream state in one transaction."
    )]
    fn handle_notification_chunk<'a>(
        &mut self,
        metadata: NotificationMetadata,
        bytes: &[u8],
        borrowed_source: Option<&'a [u8]>,
        output: &mut Vec<SessionOutput>,
        pending: &mut ArrayVec<PendingVescNotification<'a>, 2>,
    ) {
        self.now_ms = metadata.monotonic_ms.as_milliseconds();
        if self.refloat_stream_pending
            && !self.generic_stream_pending
            && self.generic_prefix.is_empty()
        {
            if let Some(refloat_bytes) = self.refloat_stream.pending_frame_bytes()
                && bytes.len() > refloat_bytes
            {
                let Some(refloat_chunk) = bytes.get(..refloat_bytes) else {
                    return;
                };
                let refloat_handled = self.handle_refloat_notification(
                    metadata.family,
                    metadata.channel,
                    refloat_chunk,
                    metadata.monotonic_ms,
                    output,
                );
                if (refloat_handled || !self.refloat_stream_pending)
                    && !self.enqueue_notification_tail(
                        pending,
                        bytes,
                        borrowed_source,
                        refloat_bytes,
                        output,
                    )
                {
                    return;
                }
                return;
            }
            let refloat_handled = self.handle_refloat_notification(
                metadata.family,
                metadata.channel,
                bytes,
                metadata.monotonic_ms,
                output,
            );
            if refloat_handled || self.refloat_stream_pending {
                return;
            }
        }
        let mut refloat_handled = false;
        let mut refloat_buffered = false;
        let mut generic_bytes = ArrayVec::<u8, VESC_MAX_FRAME_LEN>::new();
        let mut source_len = bytes.len();
        let feed_generic = if self.generic_stream_pending {
            // A BLE notification can finish a values/config frame and begin INFO.
            // Only the bytes belonging to the pending frame go to the generic decoder.
            let bytes = if let Some(remaining) = self.stream.pending_frame_bytes()
                && let Some((head, tail)) = bytes.split_at_checked(remaining)
                && !tail.is_empty()
            {
                if !self.enqueue_notification_tail(
                    pending,
                    bytes,
                    borrowed_source,
                    remaining,
                    output,
                ) {
                    return;
                }
                source_len = remaining;
                head
            } else {
                bytes
            };
            if generic_bytes.try_extend_from_slice(bytes).is_err() {
                self.reject_oversized_notification(output);
                return;
            }
            true
        } else if !self.generic_prefix.is_empty() {
            let prefix_len = self.generic_prefix.len();
            let take_len = bytes
                .len()
                .min(VESC_MAX_FRAME_LEN.saturating_sub(prefix_len));
            let Some(head_bytes) = bytes.get(..take_len) else {
                return;
            };
            if generic_bytes
                .try_extend_from_slice(&self.generic_prefix)
                .and_then(|()| generic_bytes.try_extend_from_slice(head_bytes))
                .is_err()
            {
                self.reject_oversized_notification(output);
                return;
            }
            #[allow(
                clippy::single_match_else,
                reason = "The None branch buffers an incomplete frame prefix."
            )]
            match generic_frame_kind(&generic_bytes) {
                Some(is_generic) => {
                    self.generic_prefix.clear();
                    if let Some(frame_len) = complete_vesc_frame_len(&generic_bytes) {
                        let Some(consumed) = frame_len.checked_sub(prefix_len) else {
                            self.reject_oversized_notification(output);
                            return;
                        };
                        generic_bytes.truncate(frame_len);
                        source_len = consumed;
                        if consumed < bytes.len()
                            && !self.enqueue_notification_tail(
                                pending,
                                bytes,
                                borrowed_source,
                                consumed,
                                output,
                            )
                        {
                            return;
                        }
                    } else if take_len < bytes.len() {
                        self.reject_oversized_notification(output);
                        return;
                    }
                    if !is_generic {
                        refloat_handled = self.handle_refloat_notification(
                            metadata.family,
                            metadata.channel,
                            &generic_bytes,
                            metadata.monotonic_ms,
                            output,
                        );
                        refloat_buffered = !refloat_handled;
                    }
                    is_generic
                }
                None => {
                    self.generic_prefix.clear();
                    if self
                        .generic_prefix
                        .try_extend_from_slice(&generic_bytes)
                        .is_err()
                    {
                        self.reject_oversized_notification(output);
                        return;
                    }
                    false
                }
            }
        } else {
            match generic_frame_kind(bytes) {
                Some(is_generic) => {
                    if generic_bytes.try_extend_from_slice(bytes).is_err() {
                        self.reject_oversized_notification(output);
                        return;
                    }
                    if !is_generic {
                        refloat_handled = self.handle_refloat_notification(
                            metadata.family,
                            metadata.channel,
                            bytes,
                            metadata.monotonic_ms,
                            output,
                        );
                        refloat_buffered = !refloat_handled;
                    }
                    is_generic
                }
                None if (match bytes.first() {
                    Some(2 | 3) => true,
                    _ => false,
                }) =>
                {
                    if self.generic_prefix.try_extend_from_slice(bytes).is_err() {
                        self.reject_oversized_notification(output);
                        return;
                    }
                    false
                }
                None => {
                    if generic_bytes.try_extend_from_slice(bytes).is_err() {
                        self.reject_oversized_notification(output);
                        return;
                    }
                    true
                }
            }
        };
        if feed_generic {
            let (replied, buffered) = self.handle_vesc_notification(
                metadata.family,
                metadata.channel,
                &generic_bytes,
                metadata.monotonic_ms,
                output,
                NotificationByteLen::from_bytes(source_len),
                !refloat_handled,
                !refloat_handled,
            );
            self.generic_stream_pending = buffered && !replied;
        } else if refloat_buffered || !self.generic_prefix.is_empty() {
            output.push(SessionOutput::NotificationIngest(
                NotificationIngestOutcome::buffered_fragment(
                    metadata.family,
                    metadata.channel,
                    NotificationByteLen::from_bytes(bytes.len()),
                    metadata.monotonic_ms,
                ),
            ));
        }
    }

    fn reject_oversized_notification(&mut self, output: &mut Vec<SessionOutput>) {
        self.stream = VescReadOnlyStreamDecoder::new();
        self.refloat_stream.reset_stream_preserving_info();
        self.refloat_stream_pending = false;
        self.generic_prefix.clear();
        self.generic_stream_pending = false;
        push_parser_error(ParserError::MalformedFrame, output);
    }

    fn retire_application_query_for_identity_replacement(&mut self) {
        self.refloat_stream = RefloatStreamDecoder::new();
        self.refloat_stream_pending = false;
        self.refloat_package_is_compatible = None;
        self.refloat_provisional_active = false;
        self.refloat_discovery.observed = None;
        self.application_resolved_at_ms = None;
        self.refloat_discovery.query = match &self.refloat_discovery.query {
            ApplicationQueryProgress::PartialUncertain { query_id }
            | ApplicationQueryProgress::Awaiting { query_id, .. }
            | ApplicationQueryProgress::ResponseExpired { query_id }
            | ApplicationQueryProgress::Resolved { query_id } => {
                ApplicationQueryProgress::PartialUncertain {
                    query_id: *query_id,
                }
            }
            ApplicationQueryProgress::Queued(query) if query.has_submission() => {
                ApplicationQueryProgress::PartialUncertain {
                    query_id: query.write.id.get(),
                }
            }
            _ => ApplicationQueryProgress::NotRequested,
        };
    }

    fn identity_transition(&self, reply: &VescReadOnlyReply) -> VescIdentityTransition {
        match reply {
            VescReadOnlyReply::FirmwareInfo { .. } => {
                let Some(incoming) = VescFirmwareIdentity::from_reply(reply) else {
                    return VescIdentityTransition::NotObserved;
                };
                self.firmware_identity.as_ref().map_or(
                    VescIdentityTransition::FirstObservation,
                    |previous| {
                        if previous.conflicts_with(&incoming) {
                            VescIdentityTransition::Replacement
                        } else {
                            VescIdentityTransition::SameIdentity
                        }
                    },
                )
            }
            VescReadOnlyReply::Values(values)
                if values
                    .present_fields
                    .contains(VescValuesMask::CONTROLLER_ID) =>
            {
                self.controller_id
                    .map_or(VescIdentityTransition::FirstObservation, |previous| {
                        if previous != values.controller_id.get() {
                            VescIdentityTransition::Replacement
                        } else {
                            VescIdentityTransition::SameIdentity
                        }
                    })
            }
            VescReadOnlyReply::Values(_)
            | VescReadOnlyReply::MotorConfig(_)
            | VescReadOnlyReply::UnsupportedMotorConfig { .. }
            | VescReadOnlyReply::MotorSetupConfig(_)
            | VescReadOnlyReply::Stats(_)
            | VescReadOnlyReply::AppConfig(_)
            | VescReadOnlyReply::CustomConfig { .. }
            | VescReadOnlyReply::ConfigurationStored
            | VescReadOnlyReply::CustomConfigDispatched => VescIdentityTransition::NotObserved,
        }
    }

    fn observe_vesc_reply(
        &mut self,
        reply: &VescReadOnlyReply,
        monotonic_ms: MonotonicTimestamp,
    ) -> VescIdentityTransition {
        let identity_transition = self.identity_transition(reply);
        match reply {
            VescReadOnlyReply::MotorConfig(config) => {
                self.motor_configuration = Some(config.configuration());
                self.motor_settings_generation = self.motor_settings_generation.saturating_add(1);
                self.motor_settings = crate::vesc_configuration::VescConfiguration::decode(
                    crate::vesc_configuration::VescConfigurationKind::Motor,
                    &config.serialized,
                )
                .ok()
                .map(|image| (image, monotonic_ms));
                self.motor_config_received = true;
                if self.configured_board_profile.is_none() {
                    self.learned_board_profile = Some(VescBoardProfile::from_motor_config(config));
                }
            }
            VescReadOnlyReply::UnsupportedMotorConfig { .. } => {
                self.motor_settings_generation = self.motor_settings_generation.saturating_add(1);
                self.motor_configuration = None;
                self.motor_settings = None;
                self.learned_board_profile = self
                    .learned_board_profile
                    .and_then(VescBoardProfile::speed_geometry)
                    .map(VescBoardProfile::from_speed_geometry);
                self.motor_config_received = true;
            }
            VescReadOnlyReply::MotorSetupConfig(geometry) => {
                self.motor_config_received = true;
                if self.configured_board_profile.is_none() {
                    self.learned_board_profile =
                        Some(VescBoardProfile::from_speed_geometry(*geometry));
                }
            }
            VescReadOnlyReply::FirmwareInfo { .. } => {
                if identity_transition.replaces_current() {
                    self.refloat_package = None;
                    self.refloat_package_is_compatible = None;
                    self.refloat_config = None;
                    self.refloat_masked_replies = 0;
                    self.refloat_masked_polls_without_reply = 0;
                    self.motor_settings = None;
                    self.app_settings = None;
                    self.learned_board_profile = None;
                    self.motor_configuration = None;
                    self.motor_config_received = false;
                    self.last_motor_config_poll_ms = None;
                    self.motor_config_attempts = 0;
                    self.retire_application_query_for_identity_replacement();
                    // A firmware change may be the first identity evidence for a replacement
                    // controller. Retire its old ID baseline so a later ID reply cannot clear
                    // telemetry already received from this controller.
                    self.controller_id = None;
                }
                if let Some(incoming) = VescFirmwareIdentity::from_reply(reply) {
                    if identity_transition == VescIdentityTransition::SameIdentity {
                        if let Some(previous) = &mut self.firmware_identity {
                            previous.incorporate(&incoming);
                        } else {
                            self.firmware_identity = Some(incoming);
                        }
                    } else {
                        self.firmware_identity = Some(incoming);
                    }
                }
            }
            VescReadOnlyReply::Values(values) => {
                if values
                    .present_fields
                    .contains(VescValuesMask::CONTROLLER_ID)
                {
                    let id = values.controller_id.get();
                    if identity_transition.replaces_current() {
                        self.refloat_package = None;
                        self.refloat_config = None;
                        self.refloat_masked_replies = 0;
                        self.refloat_masked_polls_without_reply = 0;
                        self.motor_settings = None;
                        self.app_settings = None;
                        self.learned_board_profile = None;
                        self.motor_configuration = None;
                        self.motor_config_received = false;
                        self.last_motor_config_poll_ms = None;
                        self.motor_config_attempts = 0;
                        self.retire_application_query_for_identity_replacement();
                        // The next firmware reply belongs to this replacement. Do not compare
                        // it with the previous controller's firmware baseline.
                        self.firmware_identity = None;
                    }
                    self.controller_id = Some(id);
                }
            }
            VescReadOnlyReply::AppConfig(bytes) => {
                self.app_settings_generation = self.app_settings_generation.saturating_add(1);
                self.app_settings = crate::vesc_configuration::VescConfiguration::decode(
                    crate::vesc_configuration::VescConfigurationKind::App,
                    bytes,
                )
                .ok()
                .map(|image| (image, monotonic_ms));
            }
            VescReadOnlyReply::CustomConfig { index: 0, bytes } => {
                self.refloat_config_generation = self.refloat_config_generation.saturating_add(1);
                self.refloat_config = crate::refloat_settings::RefloatSettings::decode(bytes)
                    .ok()
                    .map(|config| (config, monotonic_ms));
            }
            VescReadOnlyReply::CustomConfig { .. }
            | VescReadOnlyReply::ConfigurationStored
            | VescReadOnlyReply::CustomConfigDispatched
            | VescReadOnlyReply::Stats(_) => {}
        }
        identity_transition
    }

    #[allow(
        clippy::too_many_arguments,
        clippy::too_many_lines,
        reason = "One bounded notification transaction owns parsing, state updates, and diagnostics."
    )]
    fn handle_vesc_notification(
        &mut self,
        family: ProtocolFamily,
        channel: GattChannel,
        bytes: &[u8],
        monotonic_ms: MonotonicTimestamp,
        output: &mut Vec<SessionOutput>,
        source_len: NotificationByteLen,
        report_errors: bool,
        emit_ingest: bool,
    ) -> (bool, bool) {
        match self.stream.feed_result(bytes) {
            Ok(VescReadOnlyStreamResult::Replies {
                replies,
                malformed_frames,
            }) => {
                if malformed_frames && report_errors {
                    push_parser_error(ParserError::MalformedFrame, output);
                }
                let mut event_count = replies
                    .iter()
                    .fold(SemanticEventCount::default(), |count, reply| {
                        count.saturating_add(vesc_reply_event_count(reply))
                    });
                for reply in &replies {
                    let battery_profile = self.battery_estimation_profile();
                    let identity_transition = self.observe_vesc_reply(reply, monotonic_ms);
                    if identity_transition.replaces_current() {
                        output.push(SessionOutput::Event(DeviceEvent::Telemetry(
                            cutout_core::TelemetryDelta {
                                ride_warning: Some(cutout_core::RideWarning::None),
                                vesc_fault: cutout_core::TelemetryFieldUpdate::Invalid,
                                refloat_warning: Some(cutout_core::RideWarning::None),
                                refloat_fault_code: cutout_core::TelemetryFieldUpdate::Invalid,
                                ride_stop_reason: Some(cutout_core::RideStopReason::None),
                                ..cutout_core::TelemetryDelta::empty(monotonic_ms)
                            },
                        )));
                        event_count =
                            event_count.saturating_add(SemanticEventCount::from_events(1));
                    }
                    if battery_profile != self.battery_estimation_profile() {
                        output.push(SessionOutput::Event(DeviceEvent::Telemetry(
                            cutout_core::TelemetryDelta {
                                battery_level_estimated: cutout_core::TelemetryFieldUpdate::Invalid,
                                ..cutout_core::TelemetryDelta::empty(monotonic_ms)
                            },
                        )));
                        event_count =
                            event_count.saturating_add(SemanticEventCount::from_events(1));
                    }
                    let geometry = push_vesc_reply(
                        reply,
                        monotonic_ms,
                        self.board_profile(),
                        self.configured_board_profile.is_none(),
                        output,
                    );
                    #[cfg(feature = "capture-replay")]
                    if let Some(geometry) = geometry {
                        self.last_calculated_speed_geometry = Some(geometry);
                    }
                    #[cfg(not(feature = "capture-replay"))]
                    let _ = geometry;
                }
                if emit_ingest {
                    output.push(SessionOutput::NotificationIngest(
                        NotificationIngestOutcome::semantic_events(
                            family,
                            channel,
                            source_len,
                            monotonic_ms,
                            event_count,
                        ),
                    ));
                }
                (true, false)
            }
            Err(VescCodecError::UnsupportedReply) if report_errors => {
                push_parser_error(ParserError::UnmatchedReply, output);
                if emit_ingest {
                    output.push(SessionOutput::NotificationIngest(
                        NotificationIngestOutcome::parser_diagnostic(
                            family,
                            channel,
                            source_len,
                            monotonic_ms,
                            ParserError::UnmatchedReply,
                        ),
                    ));
                }
                (false, false)
            }
            Err(
                VescCodecError::DecodeFailed
                | VescCodecError::EncodedFrameTooLong
                | VescCodecError::EncodeFailed,
            ) if report_errors => {
                push_parser_error(ParserError::MalformedFrame, output);
                if emit_ingest {
                    output.push(SessionOutput::NotificationIngest(
                        NotificationIngestOutcome::parser_diagnostic(
                            family,
                            channel,
                            source_len,
                            monotonic_ms,
                            ParserError::MalformedFrame,
                        ),
                    ));
                }
                (false, false)
            }
            Ok(VescReadOnlyStreamResult::Buffered) if report_errors => {
                if emit_ingest {
                    output.push(SessionOutput::NotificationIngest(
                        NotificationIngestOutcome::buffered_fragment(
                            family,
                            channel,
                            source_len,
                            monotonic_ms,
                        ),
                    ));
                }
                (false, true)
            }
            Err(_) | Ok(VescReadOnlyStreamResult::Buffered) => (false, false),
        }
    }
}

fn complete_vesc_frame_len(bytes: &[u8]) -> Option<usize> {
    let total_len = crate::vesc_codec::uart_frame_len(bytes)?;
    (bytes.len() >= total_len && bytes.get(total_len - 1) == Some(&3)).then_some(total_len)
}

fn generic_frame_kind(bytes: &[u8]) -> Option<bool> {
    let command_index = match bytes.first().copied()? {
        2 => 2,
        3 => 3,
        _ => return None,
    };
    Some(bytes.get(command_index).copied()? != VESC_COMM_CUSTOM_APP_DATA)
}

const fn vesc_reply_event_count(reply: &VescReadOnlyReply) -> SemanticEventCount {
    match reply {
        VescReadOnlyReply::FirmwareInfo { .. } | VescReadOnlyReply::Stats(_) => {
            SemanticEventCount::from_events(1)
        }
        VescReadOnlyReply::MotorConfig(_)
        | VescReadOnlyReply::UnsupportedMotorConfig { .. }
        | VescReadOnlyReply::MotorSetupConfig(_)
        | VescReadOnlyReply::CustomConfig { .. }
        | VescReadOnlyReply::CustomConfigDispatched
        | VescReadOnlyReply::AppConfig(_)
        | VescReadOnlyReply::ConfigurationStored => SemanticEventCount::from_events(0),
        VescReadOnlyReply::Values(_) => SemanticEventCount::from_events(2),
    }
}

fn push_vesc_reply(
    reply: &VescReadOnlyReply,
    monotonic_ms: MonotonicTimestamp,
    board_profile: Option<VescBoardProfile>,
    learned_profile: bool,
    output: &mut Vec<SessionOutput>,
) -> Option<cutout_core::VescSpeedGeometry> {
    let mut calculated_geometry = None;
    match reply {
        VescReadOnlyReply::FirmwareInfo {
            major,
            minor,
            build,
            ..
        } => output.push(SessionOutput::Event(DeviceEvent::read_only_response(
            ReadOnlyResponse::Firmware(FirmwareInfo {
                firmware_major: Some(Measured::reported(u16::from(*major))),
                firmware_minor: Some(Measured::reported(u16::from(*minor))),
                firmware_patch: build
                    .test_version_number()
                    .map(|patch| Measured::reported(u16::from(patch))),
                ..FirmwareInfo::default()
            }),
        ))),
        VescReadOnlyReply::Values(values) => {
            let delta = vesc_values_to_delta(values, monotonic_ms, board_profile, learned_profile);
            calculated_geometry = delta
                .speed
                .and_then(|_| board_profile.and_then(VescBoardProfile::speed_geometry));
            output.push(SessionOutput::Event(DeviceEvent::Telemetry(delta)));
            output.push(SessionOutput::Event(DeviceEvent::read_only_response(
                ReadOnlyResponse::RawTelemetry(vesc_values_to_raw_telemetry(values)),
            )));
        }
        VescReadOnlyReply::Stats(stats) => {
            output.push(SessionOutput::Event(DeviceEvent::read_only_response(
                ReadOnlyResponse::Diagnostics(vesc_stats_to_diagnostics(*stats)),
            )));
        }
        VescReadOnlyReply::MotorConfig(_)
        | VescReadOnlyReply::UnsupportedMotorConfig { .. }
        | VescReadOnlyReply::MotorSetupConfig(_)
        | VescReadOnlyReply::CustomConfig { .. }
        | VescReadOnlyReply::CustomConfigDispatched
        | VescReadOnlyReply::AppConfig(_)
        | VescReadOnlyReply::ConfigurationStored => {}
    }
    calculated_geometry
}

fn push_refloat_reply(
    reply: RefloatReply<'_>,
    monotonic_ms: MonotonicTimestamp,
    reports_battery_current: bool,
    output: &mut Vec<SessionOutput>,
) {
    match reply {
        RefloatReply::RealtimeData(data) => {
            output.push(SessionOutput::Event(DeviceEvent::Telemetry(
                data.to_delta(monotonic_ms, reports_battery_current),
            )));
        }
        RefloatReply::RealtimeDataMasked(data) => {
            output.push(SessionOutput::Event(DeviceEvent::Telemetry(
                data.to_delta(monotonic_ms, reports_battery_current),
            )));
        }
        RefloatReply::AllData(data) => {
            output.push(SessionOutput::Event(DeviceEvent::Telemetry(
                data.to_delta(monotonic_ms, reports_battery_current),
            )));
        }
        RefloatReply::RealtimeFieldIds(_) | RefloatReply::Info(_) => {}
    }
}

fn push_vesc_read_request(request: VescReadOnlyRequest, output: &mut Vec<SessionOutput>) {
    let mut payload = ArrayVec::new();
    if VescReadOnlyCodec::encode_request(request, &mut payload).is_ok() {
        let Ok(bytes) = WritePayload::try_from_slice(payload.as_slice()) else {
            return;
        };
        output.push(SessionOutput::Transport(TransportAction::Write {
            channel: VESC_WRITE_CHANNEL,
            bytes,
            mode: WriteMode::WithoutResponse,
        }));
    }
}

fn vesc_values_to_delta(
    values: &VescValuesTelemetry,
    monotonic_ms: MonotonicTimestamp,
    board_profile: Option<VescBoardProfile>,
    learned_profile: bool,
) -> cutout_core::TelemetryDelta {
    cutout_core::TelemetryDelta {
        speed: values
            .present_fields
            .contains(VescValuesMask::RPM)
            .then_some(values.rpm)
            .and_then(|rpm| board_profile.and_then(|profile| profile.speed_from_erpm(rpm)))
            .map(Measured::calculated),
        voltage: values
            .present_fields
            .contains(VescValuesMask::VOLTAGE_IN)
            .then_some(Measured::reported(values.voltage)),
        battery_level_estimated: if values.present_fields.contains(VescValuesMask::VOLTAGE_IN) {
            board_profile
                .filter(|profile| {
                    !learned_profile
                        || profile
                            .battery_profile
                            .is_none_or(|battery| battery.voltage_is_plausible(values.voltage))
                })
                .and_then(|profile| profile.battery_level_from_voltage(values.voltage))
                .map_or(cutout_core::TelemetryFieldUpdate::Invalid, |value| {
                    cutout_core::TelemetryFieldUpdate::Set(Measured::estimated(value))
                })
        } else {
            cutout_core::TelemetryFieldUpdate::Unchanged
        },
        battery_current: values
            .present_fields
            .contains(VescValuesMask::AVG_CURRENT_INPUT)
            .then_some(Measured::reported(
                values
                    .input_current
                    .normalize(BatteryCurrentPolarity::PositiveIsOut),
            )),
        motor_current: values
            .present_fields
            .contains(VescValuesMask::AVG_CURRENT_MOTOR)
            .then_some(Measured::reported(values.motor_current)),
        controller_temperature: values
            .present_fields
            .contains(VescValuesMask::TEMP_MOSFET)
            .then_some(Measured::reported(values.controller_temperature)),
        motor_temperature: values
            .present_fields
            .contains(VescValuesMask::TEMP_MOTOR)
            .then_some(Measured::reported(values.motor_temperature)),
        vesc_fault: if values.present_fields.contains(VescValuesMask::FAULT_CODE) {
            cutout_core::TelemetryFieldUpdate::Set(cutout_core::VescControllerFaultState {
                raw_code: values.fault_code.as_raw(),
                warning: match values.fault_code {
                    crate::VescFaultCode::None => None,
                    crate::VescFaultCode::AbsOverCurrent => Some(cutout_core::RideWarning::Error),
                    crate::VescFaultCode::Other(_) => Some(cutout_core::RideWarning::Unknown),
                },
            })
        } else {
            cutout_core::TelemetryFieldUpdate::Unchanged
        },
        pwm: values
            .present_fields
            .contains(VescValuesMask::DUTY_CYCLE)
            .then_some(Measured::reported(values.duty_cycle))
            .into(),
        ..cutout_core::TelemetryDelta::empty(monotonic_ms)
    }
}

fn vesc_values_to_raw_telemetry(values: &VescValuesTelemetry) -> RawTelemetryReadback {
    RawTelemetryReadback {
        fields: [
            (
                VescValuesMask::RPM,
                RawFieldValue::new(VESC_RAW_ERPM_FIELD_ID, i64::from(values.rpm.as_erpm())),
            ),
            (
                VescValuesMask::TACHOMETER,
                RawFieldValue::new(
                    VESC_RAW_TACHOMETER_FIELD_ID,
                    i64::from(values.tachometer.as_counts()),
                ),
            ),
            (
                VescValuesMask::CONTROLLER_ID,
                RawFieldValue::new(
                    VESC_RAW_CONTROLLER_ID_FIELD_ID,
                    i64::from(values.controller_id.get()),
                ),
            ),
            (
                VescValuesMask::FAULT_CODE,
                RawFieldValue::new(
                    VESC_RAW_CURRENT_FAULT_CODE_FIELD_ID,
                    i64::from(values.fault_code.as_raw()),
                ),
            ),
            (
                VescValuesMask::TACHOMETER_ABS,
                RawFieldValue::new(
                    VESC_RAW_ABSOLUTE_TACHOMETER_FIELD_ID,
                    i64::from(values.tachometer_absolute.as_counts()),
                ),
            ),
            (
                VescValuesMask::STATUS,
                RawFieldValue::new(VESC_RAW_STATUS_FIELD_ID, i64::from(values.status.as_u8())),
            ),
        ]
        .into_iter()
        .filter_map(|(field, value)| values.present_fields.contains(field).then_some(value))
        .collect(),
        float_fields: ArrayVec::new(),
    }
}

fn vesc_stats_to_diagnostics(stats: VescStatsTelemetry) -> DiagnosticReadback {
    DiagnosticReadback {
        details: [
            stats
                .present_fields
                .contains(VescStatsMask::SPEED_AVG)
                .then_some(vesc_diagnostic_detail(
                    VESC_RAW_STATS_SPEED_AVG_FIELD_ID,
                    i64::from(stats.speed_avg.as_millimetres_per_second()),
                )),
            stats
                .present_fields
                .contains(VescStatsMask::POWER_AVG)
                .then_some(vesc_diagnostic_detail(
                    VESC_RAW_STATS_POWER_AVG_FIELD_ID,
                    stats.power_avg.as_milliwatts(),
                )),
            stats
                .present_fields
                .contains(VescStatsMask::CURRENT_AVG)
                .then_some(vesc_diagnostic_detail(
                    VESC_RAW_STATS_CURRENT_AVG_FIELD_ID,
                    i64::from(stats.current_avg.as_milliamps()),
                )),
            stats
                .present_fields
                .contains(VescStatsMask::COUNT_TIME)
                .then_some(vesc_diagnostic_detail(
                    VESC_RAW_STATS_COUNT_TIME_FIELD_ID,
                    u64_to_i64_saturating(stats.count_time.as_milliseconds()),
                )),
        ],
    }
}

const fn vesc_diagnostic_detail(id: u16, value: i64) -> DiagnosticDetail {
    DiagnosticDetail {
        field: RawFieldValue::new(id, value),
        severity: DiagnosticSeverity::Info,
        quality: ValueQuality::Known,
        verification: VerificationStatus::Inferred,
    }
}

fn push_begode_frame(
    family: ProtocolFamily,
    channel: GattChannel,
    context: &mut BegodeTelemetryContext,
    pack_voltage_profile: BegodePackVoltageProfile,
    frame: &BegodeFrame,
    monotonic_ms: MonotonicTimestamp,
    output: &mut Vec<SessionOutput>,
) -> SemanticEventCount {
    let retain_known_frame = |output: &mut Vec<SessionOutput>| {
        output.push(SessionOutput::NotificationIngest(
            NotificationIngestOutcome::parser_gap(
                family,
                channel,
                NotificationByteLen::from_bytes(frame.as_slice().len()),
                monotonic_ms,
                ParserGapEvidence {
                    classifier: PayloadClassifier::tag(frame.tag()),
                    body_len: PayloadBodyLen::from_bytes(frame.as_slice().len()),
                    retained_payload: RetainedNotificationPayload::from_bytes(frame.as_slice()),
                },
            ),
        ));
    };
    match frame.tag().get() {
        0x00 => match BegodeLiveATelemetry::decode(frame, pack_voltage_profile) {
            Ok(telemetry) => {
                output.push(SessionOutput::Event(DeviceEvent::Telemetry({
                    let delta = context.live_a_to_delta(telemetry, monotonic_ms);
                    context.charging_delta(frame, delta, monotonic_ms)
                })));
                output.push(SessionOutput::Event(DeviceEvent::read_only_response(
                    telemetry.to_settings_response(),
                )));
                retain_known_frame(output);
                SemanticEventCount::from_events(2)
            }
            Err(error) => push_begode_telemetry_error(error, output),
        },
        0x01..=0x03 => {
            // Standard Falcon has no smart BMS, but emits these frame tags
            // with placeholder data. Keep the bytes, not battery measurements.
            // The standalone BMS codecs remain available for supported models.
            retain_known_frame(output);
            if let Some(delta) = context.bms_charging_delta(frame, monotonic_ms) {
                output.push(SessionOutput::Event(DeviceEvent::Telemetry(delta)));
                SemanticEventCount::from_events(1)
            } else {
                SemanticEventCount::default()
            }
        }
        0x04 => match BegodeLiveBTelemetry::decode(frame) {
            Ok(telemetry) => {
                context.observe_live_b(telemetry);
                output.push(SessionOutput::Event(DeviceEvent::Telemetry({
                    let delta = context.live_b_to_delta(telemetry, monotonic_ms);
                    context.charging_delta(frame, delta, monotonic_ms)
                })));
                output.push(SessionOutput::Event(DeviceEvent::read_only_response(
                    context.live_b_to_settings_response(telemetry),
                )));
                output.push(SessionOutput::Event(DeviceEvent::read_only_response(
                    telemetry.to_diagnostics_response(),
                )));
                retain_known_frame(output);
                SemanticEventCount::from_events(3)
            }
            Err(error) => push_begode_telemetry_error(error, output),
        },
        0x07 => match crate::BegodeExtraTelemetry::decode(frame) {
            Ok(telemetry) => {
                output.push(SessionOutput::Event(DeviceEvent::Telemetry(
                    context.charging_delta(frame, telemetry.to_delta(monotonic_ms), monotonic_ms),
                )));
                retain_known_frame(output);
                SemanticEventCount::from_events(1)
            }
            Err(error) => push_begode_telemetry_error(error, output),
        },
        _ => {
            push_parser_error(ParserError::MalformedFrame, output);
            SemanticEventCount::from_events(2)
        }
    }
}

fn push_begode_telemetry_error(
    error: BegodeTelemetryError,
    output: &mut Vec<SessionOutput>,
) -> SemanticEventCount {
    match error {
        BegodeTelemetryError::UnexpectedFrameTag { .. } => {
            push_parser_error(ParserError::MalformedFrame, output);
            SemanticEventCount::from_events(2)
        }
    }
}

fn push_veteran_frame(
    frame: &VeteranFrame,
    monotonic_ms: MonotonicTimestamp,
    output: &mut Vec<SessionOutput>,
) -> SemanticEventCount {
    match VeteranTelemetry::decode(frame) {
        Ok(telemetry) => {
            let settings_responses = telemetry.to_settings_responses();
            let aero_settings = telemetry.to_aero_settings_page_response(frame);
            let settings_count = SemanticEventCount::from_events(
                settings_responses.len() + usize::from(aero_settings.is_some()),
            );
            let mut delta = telemetry.to_delta(monotonic_ms);
            let bms_evidence = VeteranBmsPageEvidence::from_frame(frame);
            if let Some(evidence) = bms_evidence {
                let metadata_current = if evidence.kind == BatteryPageKind::Metadata {
                    VeteranBmsMetadataPage::from_body(evidence.selector, evidence.body)
                        .ok()
                        .map(veteran_bms_combined_pack_current)
                } else {
                    None
                };
                if let Some(combined_pack_current) = metadata_current {
                    delta.battery_current = Some(Measured::reported(combined_pack_current));
                    delta.power =
                        Power::from_pack_voltage_current(telemetry.voltage, combined_pack_current)
                            .map(Measured::calculated);
                    if delta.power.is_some() {
                        delta.power_domain = cutout_core::PowerMeasurementDomain::BatteryPack;
                    }
                } else {
                    delta.battery_current = None;
                    delta.power = None;
                }
            }
            output.push(SessionOutput::Event(DeviceEvent::Telemetry(delta)));
            output.push(SessionOutput::Event(DeviceEvent::read_only_response(
                telemetry.to_firmware_response(),
            )));
            for response in settings_responses.into_iter().chain(aero_settings) {
                output.push(SessionOutput::Event(DeviceEvent::read_only_response(
                    response,
                )));
            }
            if let Some(evidence) = bms_evidence
                && evidence.kind != BatteryPageKind::Raw
                && let Some(readback) = veteran_bms_readback(evidence)
            {
                output.push(SessionOutput::Event(DeviceEvent::read_only_response(
                    ReadOnlyResponse::Battery(readback),
                )));
                return SemanticEventCount::from_events(3).saturating_add(settings_count);
            }
            SemanticEventCount::from_events(2).saturating_add(settings_count)
        }
        Err(VeteranTelemetryError::FrameTooShort) => {
            push_parser_error(ParserError::MalformedFrame, output);
            SemanticEventCount::from_events(2)
        }
    }
}

fn veteran_bms_readback(evidence: VeteranBmsPageEvidence<'_>) -> Option<BatteryReadback> {
    if evidence.kind == BatteryPageKind::Temperature {
        return VeteranBmsTemperaturePage::from_body(evidence.selector, evidence.body)
            .ok()
            .map(veteran_bms_temperature_payload)
            .map(BatteryReadback::available);
    }
    if evidence.kind == BatteryPageKind::Metadata {
        return VeteranBmsMetadataPage::from_body(evidence.selector, evidence.body)
            .ok()
            .map(veteran_bms_metadata_payload)
            .map(BatteryReadback::available);
    }

    VeteranBmsCellPage::from_body(evidence.selector, evidence.body)
        .ok()
        .and_then(veteran_bms_cell_payload)
}

fn veteran_bms_cell_payload(page: VeteranBmsCellPage) -> Option<BatteryReadback> {
    let cell_voltages = page.cell_voltage.into_iter().collect();
    decode_veteran_bms_page(
        page.selector,
        cell_voltages,
        BatteryInfo::default(),
        VerificationStatus::HardwareVerified,
    )
    .ok()
}

fn veteran_bms_temperature_payload(page: VeteranBmsTemperaturePage) -> BatteryPagePayload {
    let first_temperature = page
        .temperatures
        .first()
        .copied()
        .unwrap_or(Temperature::from_millicelsius(0));
    let mut temperatures = [None; BATTERY_TEMPERATURE_VALUES_PER_PAGE];
    for (slot, temperature) in temperatures.iter_mut().zip(page.temperatures) {
        *slot = Some(Measured::reported(temperature));
    }
    let battery = BatteryInfo {
        temperature: Some(Measured::reported(first_temperature)),
        ..BatteryInfo::default()
    };
    BatteryPagePayload::temperature_values(
        BatteryPageMetadata::temperature(page.selector, VerificationStatus::HardwareVerified),
        battery,
        temperatures,
    )
}

fn veteran_bms_combined_pack_current(page: VeteranBmsMetadataPage) -> BatteryCurrent {
    let total_milliamps = page.currents[0]
        .as_milliamps()
        .saturating_add(page.currents[1].as_milliamps());
    ReportedBatteryCurrent::from_milliamps(total_milliamps)
        .normalize(BatteryCurrentPolarity::PositiveIsOut)
}

fn veteran_bms_metadata_payload(page: VeteranBmsMetadataPage) -> BatteryPagePayload {
    let currents = cutout_core::BmsPackCurrents::reported(
        page.currents[0].normalize(BatteryCurrentPolarity::PositiveIsOut),
        page.currents[1].normalize(BatteryCurrentPolarity::PositiveIsOut),
    );
    BatteryPagePayload::raw(
        BatteryPageMetadata::metadata(page.selector, VerificationStatus::HardwareVerified),
        BatteryInfo::default(),
    )
    .with_bms_pack_currents(currents)
}

fn diagnostics_for(error: ParserError) -> ParserDiagnostics {
    let mut diagnostics = ParserDiagnostics::default();
    diagnostics.record_error(error);
    diagnostics
}

fn push_parser_error(error: ParserError, output: &mut Vec<SessionOutput>) {
    output.push(SessionOutput::Event(DeviceEvent::DiagnosticError(
        cutout_core::DiagnosticError::from_parser_error(error),
    )));
    output.push(SessionOutput::Event(DeviceEvent::Diagnostics(
        diagnostics_for(error),
    )));
}

/// Type-level settings-write capability.
pub trait SupportsSettingsWrites: ProtocolModelSpec + crate::control_wire::Model {
    /// Commands this model can write after stationary-state validation.
    const WRITE_CAPABILITIES: Capabilities;

    /// Optional sub-one-mph settings-write window for models that document it.
    const MAX_SETTINGS_SPEED: Option<cutout_core::Speed> = None;

    /// Issues a short-lived settings arm from current ride-state evidence.
    #[must_use]
    fn arm_settings_write(
        state: cutout_core::RideOperatingState,
        speed: Option<cutout_core::Speed>,
        monotonic_ms: MonotonicTimestamp,
    ) -> Option<cutout_core::StationarySettingsArm> {
        let policy = cutout_core::StationarySettingsPolicy {
            model: Self::MODEL,
            arm_duration: cutout_core::Duration::from_milliseconds(5_000),
        };
        policy.arm_with_speed(state, speed, Self::MAX_SETTINGS_SPEED, monotonic_ms)
    }
}

/// Type-level benign-control capability.
pub trait SupportsBenignControls: ProtocolModelSpec + crate::control_wire::Model {
    /// Commands this model can control through benign write paths.
    const CONTROL_CAPABILITIES: Capabilities;
}

/// Type-level dangerous-actuation capability.
pub trait SupportsDangerousActuation: ProtocolModelSpec + crate::control_wire::Model {
    /// Commands this model can use for direct actuation.
    const ACTUATION_CAPABILITIES: Capabilities;
}

/// Type-level read-only model contract.
pub trait ReadOnlyModelSpec: SupportsReadRequests {
    /// Commands this read-only model session can schedule.
    const CAPABILITIES: Capabilities = Self::READ_CAPABILITIES;
}

impl<M: SupportsReadRequests> ReadOnlyModelSpec for M {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ReadOnlyCommandGate {
    SupportedRead(CommandKind),
    Unsupported(CommandKind),
}

fn gate_read_only_command<M: SupportsReadRequests>(command: DeviceCommand) -> ReadOnlyCommandGate {
    let kind = command.kind();
    if kind.safety_class() == SafetyClass::ReadOnly
        && M::READ_CAPABILITIES.supports_command_kind(kind)
    {
        ReadOnlyCommandGate::SupportedRead(kind)
    } else {
        ReadOnlyCommandGate::Unsupported(kind)
    }
}

/// NOSFET Aero read-only model spec.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct NosfetAeroModel;

const NOSFET_AERO_MODEL_GATT: [GattFingerprint; 1] = [GattFingerprint {
    service: VETERAN_SERVICE_CHANNEL,
    characteristic: VETERAN_DATA_CHANNEL,
    roles: GattRoles::empty()
        .with_read()
        .with_write()
        .with_write_without_response()
        .with_notify(),
    verification: VerificationStatus::HardwareVerified,
}];

impl ProtocolModelSpec for NosfetAeroModel {
    const MANUFACTURER: cutout_core::ManufacturerKey = cutout_core::ManufacturerKey::new("NOSFET");
    const MODEL: &'static str = "NOSFET Aero";
    const PROTOCOL: ProtocolFamily = ProtocolFamily::VeteranLeaperkimNosfet;
}

impl RegisteredModelSpec for NosfetAeroModel {
    const REGISTRY_ENTRY: ModelRegistryEntry = ModelRegistryEntry {
        manufacturer: Self::MANUFACTURER,
        model: cutout_core::ModelKey::new(Self::MODEL),
        protocol_family: Self::PROTOCOL,
        advertised_name_hints: &["NF2547", "NF2557", "Aero", "NOSFET"],
        wire_model_id: Some(VerifiedValue {
            value: 43,
            verification: VerificationStatus::HardwareVerified,
        }),
        battery: Some(BatterySpec {
            series_cells: SeriesCount::new(30),
            nominal_capacity: None,
            voltage_range: Voltage::from_millivolts(91_000)..=Voltage::from_millivolts(126_000),
            verification: VerificationStatus::HardwareVerified,
        }),
        bms: None,
        gatt: &NOSFET_AERO_MODEL_GATT,
        capabilities: <Self as SupportsReadRequests>::READ_CAPABILITIES
            .union(<Self as SupportsBenignControls>::CONTROL_CAPABILITIES),
        verification: VerificationStatus::HardwareVerified,
    };
}

impl SupportsReadRequests for NosfetAeroModel {
    type Probe = AeroProbe;

    const READ_CAPABILITIES: Capabilities = Capabilities::from_supported_commands([
        CommandKind::RequestIdentity,
        CommandKind::RequestFirmwareInfo,
        CommandKind::RequestTelemetry,
        CommandKind::RequestBatteryInfo,
        CommandKind::RequestSettings,
    ]);
    const WRITE_CHANNEL: GattChannel = VETERAN_DATA_CHANNEL;
    const SUBSCRIBE_CHANNEL: GattChannel = VETERAN_DATA_CHANNEL;
    type NotificationDecoder = VeteranNotificationDecoder;

    fn encode_read_command(kind: CommandKind) -> Option<RequestDisposition<Self::Probe>> {
        AeroRequestEncoder::encode_command(kind)
    }
}

impl crate::control_wire::Model for NosfetAeroModel {
    type Protocol = crate::VeteranProtocol;
    type WireDialect = NosfetDialect;
}

impl SupportsBenignControls for NosfetAeroModel {
    const CONTROL_CAPABILITIES: Capabilities = Capabilities::from_supported_commands([
        CommandKind::SoundHorn,
        CommandKind::ResetTripMeter,
    ]);
}

impl SupportsSettingsWrites for NosfetAeroModel {
    const WRITE_CAPABILITIES: Capabilities = Capabilities::from_supported_commands([
        CommandKind::SetSetting,
        CommandKind::ResetTripMeter,
        CommandKind::GyroCalibration,
    ]);
    const MAX_SETTINGS_SPEED: Option<cutout_core::Speed> =
        Some(cutout_core::CONNECTED_WHEEL_MOVEMENT_THRESHOLD);
}

/// Begode Falcon read-only model spec.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct BegodeFalconModel;

impl BegodeFalconModel {
    /// Source-verified stock battery configuration, shared by live sessions and replay.
    /// See the model table in `docs/begode-falcon-protocol-evidence.md`.
    pub const PACK_VOLTAGE_PROFILE: BegodePackVoltageProfile =
        BegodePackVoltageProfile::Begode100VFullCharge;
}

const BEGODE_FALCON_MODEL_GATT: [GattFingerprint; 1] = [GattFingerprint {
    service: BEGODE_SERVICE_CHANNEL,
    characteristic: BEGODE_DATA_CHANNEL,
    roles: GattRoles::empty()
        .with_write_without_response()
        .with_notify(),
    verification: VerificationStatus::SourceVerified,
}];

impl ProtocolModelSpec for BegodeFalconModel {
    const MANUFACTURER: cutout_core::ManufacturerKey = cutout_core::ManufacturerKey::new("Begode");
    const MODEL: &'static str = "Falcon";
    const PROTOCOL: ProtocolFamily = ProtocolFamily::BegodeGotway;
}

impl RegisteredModelSpec for BegodeFalconModel {
    const REGISTRY_ENTRY: ModelRegistryEntry = ModelRegistryEntry {
        manufacturer: Self::MANUFACTURER,
        model: cutout_core::ModelKey::new(Self::MODEL),
        protocol_family: Self::PROTOCOL,
        advertised_name_hints: &["Falcon", "Begode", "Gotway"],
        wire_model_id: None,
        battery: Some(BatterySpec {
            series_cells: Self::PACK_VOLTAGE_PROFILE.series_cells(),
            nominal_capacity: Self::PACK_VOLTAGE_PROFILE.nominal_capacity(),
            voltage_range: Self::PACK_VOLTAGE_PROFILE.voltage_range(),
            verification: VerificationStatus::SourceVerified,
        }),
        bms: None,
        gatt: &BEGODE_FALCON_MODEL_GATT,
        capabilities: <Self as SupportsReadRequests>::READ_CAPABILITIES
            .union(<Self as SupportsBenignControls>::CONTROL_CAPABILITIES),
        verification: VerificationStatus::Inferred,
    };
}

impl SupportsReadRequests for BegodeFalconModel {
    type Probe = FalconProbe;

    const READ_CAPABILITIES: Capabilities = Capabilities::from_supported_commands([
        CommandKind::RequestIdentity,
        CommandKind::RequestFirmwareInfo,
        CommandKind::RequestTelemetry,
        CommandKind::RequestBatteryInfo,
    ]);
    const WRITE_CHANNEL: GattChannel = BEGODE_DATA_CHANNEL;
    const SUBSCRIBE_CHANNEL: GattChannel = BEGODE_DATA_CHANNEL;
    type NotificationDecoder = BegodeNotificationDecoder;

    fn encode_read_command(kind: CommandKind) -> Option<RequestDisposition<Self::Probe>> {
        FalconRequestEncoder::encode_command(kind)
    }
}

impl crate::control_wire::Model for BegodeFalconModel {
    type Protocol = crate::BegodeProtocol;
    type WireDialect = FalconDialect;
}

impl SupportsBenignControls for BegodeFalconModel {
    const CONTROL_CAPABILITIES: Capabilities =
        Capabilities::from_supported_commands([CommandKind::SetLights]);
}

impl SupportsSettingsWrites for BegodeFalconModel {
    const WRITE_CAPABILITIES: Capabilities =
        Capabilities::from_supported_commands([CommandKind::SetSetting]);
}

/// Generic VESC read-only model spec.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct VescGenericModel;

impl ProtocolModelSpec for VescGenericModel {
    const MANUFACTURER: cutout_core::ManufacturerKey = cutout_core::ManufacturerKey::new("VESC");
    const MODEL: &'static str = "Generic VESC";
    const PROTOCOL: ProtocolFamily = ProtocolFamily::Vesc;
}

impl SupportsReadRequests for VescGenericModel {
    type Probe = VescReadOnlyRequest;

    const READ_CAPABILITIES: Capabilities = Capabilities::from_supported_commands([
        CommandKind::RequestFirmwareInfo,
        CommandKind::RequestTelemetry,
        CommandKind::RequestDiagnostics,
    ]);
    const WRITE_CHANNEL: GattChannel = VESC_WRITE_CHANNEL;
    const SUBSCRIBE_CHANNEL: GattChannel = VESC_NOTIFY_CHANNEL;
    type NotificationDecoder = VescNotificationDecoder;

    fn encode_read_command(kind: CommandKind) -> Option<RequestDisposition<Self::Probe>> {
        VescRequestEncoder::encode_command(kind)
    }
}

fn handle_read_only_session<M: ReadOnlyModelSpec>(
    connected: &mut bool,
    decoder: &mut M::NotificationDecoder,
    input: SessionInput<'_>,
    output: &mut Vec<SessionOutput>,
) {
    match input {
        SessionInput::LinkUp(info) => {
            *connected = true;
            decoder.reset();
            decoder.on_tick(info.monotonic_ms, output);
            output.push(SessionOutput::Event(DeviceEvent::LinkUp(info)));
            output.push(SessionOutput::Transport(TransportAction::Subscribe {
                channel: M::SUBSCRIBE_CHANNEL,
            }));
        }
        SessionInput::LinkDown => {
            *connected = false;
            decoder.reset();
            output.push(SessionOutput::Event(DeviceEvent::LinkDown));
        }
        SessionInput::Tick { monotonic_ms } => {
            if *connected {
                decoder.on_tick(monotonic_ms, output);
            }
            output.push(SessionOutput::Event(DeviceEvent::Tick { monotonic_ms }));
        }
        SessionInput::Notification {
            service: _,
            channel,
            bytes,
            monotonic_ms,
        } => {
            if *connected {
                // The selected model owns one protocol notification channel.
                if channel == M::SUBSCRIBE_CHANNEL {
                    decoder.handle_notification(M::PROTOCOL, channel, bytes, monotonic_ms, output);
                } else {
                    output.push(SessionOutput::NotificationIngest(
                        NotificationIngestOutcome::wrong_channel_for_family_bytes(
                            M::PROTOCOL,
                            channel,
                            bytes,
                            monotonic_ms,
                        ),
                    ));
                }
            }
        }
        SessionInput::Command(command) => match gate_read_only_command::<M>(command) {
            ReadOnlyCommandGate::SupportedRead(kind) => {
                if (*connected || M::PROTOCOL != ProtocolFamily::Vesc)
                    && !decoder.on_read_command(kind, output)
                {
                    push_read_request::<M>(kind, output);
                }
            }
            ReadOnlyCommandGate::Unsupported(CommandKind::RequestSettings) => {
                output.push(SessionOutput::Event(DeviceEvent::read_only_response(
                    ReadOnlyResponse::Settings(cutout_core::SettingsReadback::unsupported()),
                )));
            }
            ReadOnlyCommandGate::Unsupported(CommandKind::RequestFaultHistory) => {
                output.push(SessionOutput::Event(DeviceEvent::read_only_response(
                    ReadOnlyResponse::FaultHistory(cutout_core::FaultHistoryReadback::unsupported()),
                )));
            }
            ReadOnlyCommandGate::Unsupported(CommandKind::RequestBatteryInfo) => {
                output.push(SessionOutput::Event(DeviceEvent::read_only_response(
                    ReadOnlyResponse::Battery(BatteryReadback::unsupported()),
                )));
            }
            ReadOnlyCommandGate::Unsupported(_) => {}
        },
    }
}

fn unavailable_readback_response(kind: CommandKind) -> Option<ReadOnlyResponse> {
    match kind {
        CommandKind::RequestBatteryInfo => {
            Some(ReadOnlyResponse::Battery(BatteryReadback::unavailable()))
        }
        CommandKind::RequestFaultHistory => Some(ReadOnlyResponse::FaultHistory(
            cutout_core::FaultHistoryReadback::unavailable(),
        )),
        CommandKind::RequestSettings => Some(ReadOnlyResponse::Settings(
            cutout_core::SettingsReadback::unavailable(),
        )),
        CommandKind::RequestIdentity
        | CommandKind::RequestFirmwareInfo
        | CommandKind::RequestTelemetry
        | CommandKind::RequestDiagnostics
        | CommandKind::ResetTripMeter
        | CommandKind::GyroCalibration
        | CommandKind::SetSetting
        | CommandKind::SetLights
        | CommandKind::SetTaillight
        | CommandKind::SoundHorn
        | CommandKind::SetRawMotorCurrent => None,
    }
}

fn push_read_request<M: SupportsReadRequests>(kind: CommandKind, output: &mut Vec<SessionOutput>) {
    match M::encode_read_command(kind) {
        Some(RequestDisposition::Write(request)) => {
            push_encoded_read_request::<M>(request, output);
        }
        Some(RequestDisposition::Writes(requests)) => {
            for request in requests {
                push_encoded_read_request::<M>(request, output);
            }
        }
        Some(RequestDisposition::Passive { command, .. }) => output.extend(
            unavailable_readback_response(command)
                .map(DeviceEvent::read_only_response)
                .map(SessionOutput::Event),
        ),
        None => output.extend(
            unavailable_readback_response(kind)
                .map(DeviceEvent::read_only_response)
                .map(SessionOutput::Event),
        ),
    }
}

fn push_encoded_read_request<M: SupportsReadRequests>(
    request: EncodedRequest<M::Probe>,
    output: &mut Vec<SessionOutput>,
) {
    output.push(SessionOutput::Transport(TransportAction::Write {
        channel: M::WRITE_CHANNEL,
        bytes: request.payload,
        mode: request.mode,
    }));
}

/// Generic read-only session shell for one statically-known model.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReadOnlySession<M: ReadOnlyModelSpec> {
    connected: bool,
    decoder: M::NotificationDecoder,
    model: PhantomData<fn() -> M>,
}

impl<M: ReadOnlyModelSpec> Default for ReadOnlySession<M> {
    fn default() -> Self {
        Self::with_decoder(M::NotificationDecoder::default())
    }
}

impl<M: ReadOnlyModelSpec> ReadOnlySession<M> {
    pub(crate) fn next_tick_at(&self) -> Option<MonotonicTimestamp> {
        self.connected
            .then(|| self.decoder.next_tick_at())
            .flatten()
    }

    pub(crate) fn notification_buffer_state(&self) -> NotificationBufferState {
        self.decoder.notification_buffer_state()
    }

    /// Creates a read-only session with an explicitly configured notification decoder.
    #[must_use]
    pub const fn with_decoder(decoder: M::NotificationDecoder) -> Self {
        Self {
            connected: false,
            decoder,
            model: PhantomData,
        }
    }

    /// Returns the commands this session shell can schedule.
    #[must_use]
    pub const fn capabilities() -> Capabilities {
        M::CAPABILITIES
    }

    /// Returns this session's manufacturer.
    #[must_use]
    pub const fn manufacturer() -> cutout_core::ManufacturerKey {
        M::MANUFACTURER
    }

    /// Returns this session's protocol family.
    #[must_use]
    pub const fn protocol() -> ProtocolFamily {
        M::PROTOCOL
    }

    /// Returns this session's stable model name.
    #[must_use]
    pub const fn model() -> &'static str {
        M::MODEL
    }
}

impl<M: ReadOnlyModelSpec> ProtocolSession for ReadOnlySession<M> {
    fn observe_host_time(&mut self, at: MonotonicTimestamp) {
        self.decoder.observe_host_time(at);
    }

    fn handle(&mut self, input: SessionInput<'_>, output: &mut Vec<SessionOutput>) {
        handle_read_only_session::<M>(&mut self.connected, &mut self.decoder, input, output);
    }

    fn application_query_is_current(
        &self,
        id: cutout_core::ApplicationQueryId,
        at: MonotonicTimestamp,
    ) -> bool {
        self.decoder.application_query_is_current(id, at)
    }

    fn record_application_query_transport(
        &mut self,
        id: cutout_core::ApplicationQueryId,
        index: u16,
        count: u16,
        status: cutout_core::ApplicationQueryTransportStatus,
        at: MonotonicTimestamp,
    ) -> bool {
        self.decoder
            .record_application_query_transport(id, index, count, status, at)
    }
}

impl ReadOnlySession<VescGenericModel> {
    pub(crate) fn user_drivetrain_is_active(&self) -> bool {
        self.decoder.user_drivetrain.is_some()
            && self.decoder.refloat_discovery.application() == VescApplicationDiscovery::Absent
    }

    pub(crate) fn configure_user_drivetrain(&mut self, value: cutout_core::VescDrivetrain) {
        self.decoder.user_drivetrain = Some(VescUserDrivetrain::Live(value));
    }

    #[cfg(feature = "capture-replay")]
    pub(crate) fn configure_replay_drivetrain(
        &mut self,
        value: Option<cutout_core::VescDrivetrain>,
    ) {
        self.decoder.user_drivetrain = value.map(VescUserDrivetrain::Replay);
    }

    #[cfg(feature = "capture-replay")]
    pub(crate) fn replay_is_connected(&self) -> bool {
        self.connected
    }

    #[cfg(feature = "capture-replay")]
    pub(crate) fn replay_device_geometry(&self) -> Option<cutout_core::VescSpeedGeometry> {
        self.decoder
            .learned_board_profile
            .and_then(VescBoardProfile::speed_geometry)
    }

    #[cfg(feature = "capture-replay")]
    pub(crate) fn replay_calculated_speed_geometry(
        &self,
    ) -> Option<cutout_core::VescSpeedGeometry> {
        self.decoder.last_calculated_speed_geometry
    }

    /// Current connection's query progress, separate from passive application evidence.
    #[must_use]
    pub fn application_query_state(&self) -> crate::VescApplicationQueryState {
        self.decoder.application_query_state()
    }
    pub(crate) fn application_query_deadline(&self) -> Option<MonotonicTimestamp> {
        self.decoder.application_query_deadline()
    }
    pub(crate) fn advance_application_query_deadlines(&mut self, at: MonotonicTimestamp) {
        self.decoder.advance_application_query_deadlines(at);
    }
    /// Current application evidence from this connection, independent of its model.
    #[must_use]
    pub fn application_discovery(&self) -> VescApplicationDiscovery {
        self.decoder.refloat_discovery.application()
    }

    /// Current controller motor setup facts retained from a read-only MCCONF reply.
    #[must_use]
    pub fn motor_configuration(&self) -> Option<crate::VescMotorConfiguration> {
        self.decoder.motor_configuration
    }

    pub(crate) fn set_motor_config_polling_paused(&mut self, paused: bool) {
        self.decoder.motor_config_polling_paused = paused;
    }

    pub(crate) const fn motor_config_polling_paused(&self) -> bool {
        self.decoder.motor_config_polling_paused
    }

    pub(crate) fn settings_evidence(&self) -> crate::vesc_settings_session::VescSettingsEvidence {
        crate::vesc_settings_session::VescSettingsEvidence {
            package: self.decoder.refloat_package.clone(),
            config: self.decoder.refloat_config.clone(),
            config_generation: self.decoder.refloat_config_generation,
            motor_config: self.decoder.motor_settings.clone(),
            app_config: self.decoder.app_settings.clone(),
            motor_generation: self.decoder.motor_settings_generation,
            app_generation: self.decoder.app_settings_generation,
            firmware: self
                .decoder
                .firmware_identity
                .as_ref()
                .map(|identity| identity.version.as_tuple()),
            controller_id: self.decoder.controller_id,
        }
    }
}

/// Session shell that preserves model read behavior and admits allow-listed benign controls.
pub struct BenignControlSession<M: ReadOnlyModelSpec + SupportsBenignControls> {
    read_only: ReadOnlySession<M>,
    light_command_state: LightCommandState,
}

fn handle_benign_control<M: ReadOnlyModelSpec + SupportsBenignControls>(
    command: DeviceCommand,
    context: ControlEncodingContext,
    output: &mut Vec<SessionOutput>,
) {
    let kind = command.kind();
    if M::CONTROL_CAPABILITIES.supports_command_kind(kind)
        && let Some(encoded) =
            <M::WireDialect as crate::control_wire::Dialect>::select(command, context)
                .and_then(|selection| selection.single(command))
    {
        output.push(SessionOutput::Transport(TransportAction::Write {
            channel: M::WRITE_CHANNEL,
            bytes: encoded.payload,
            mode: encoded.mode,
        }));
        return;
    }

    output.push(SessionOutput::Event(DeviceEvent::ControlRefusal(
        ControlRefusal {
            command: kind,
            safety_class: command.safety_class(),
            reason: ControlRefusalReason::UnsupportedCommand,
        },
    )));
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct PendingSettingsSequence {
    remaining: ArrayVec<EncodedControlStep, 4>,
    next_at: MonotonicTimestamp,
    expires_at: MonotonicTimestamp,
}

/// Original authorization retained across native backpressure and later rearming.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SettingWriteAuthorization {
    pub(crate) arm: cutout_core::StationarySettingsArm,
    pub(crate) cancellation_generation: u64,
}
impl<M: ReadOnlyModelSpec + SupportsBenignControls> fmt::Debug for BenignControlSession<M> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("BenignControlSession")
            .finish_non_exhaustive()
    }
}

impl<M: ReadOnlyModelSpec + SupportsBenignControls> Clone for BenignControlSession<M>
where
    ReadOnlySession<M>: Clone,
{
    fn clone(&self) -> Self {
        Self {
            read_only: self.read_only.clone(),
            light_command_state: self.light_command_state,
        }
    }
}

impl<M: ReadOnlyModelSpec + SupportsBenignControls> Default for BenignControlSession<M> {
    fn default() -> Self {
        Self {
            read_only: ReadOnlySession::default(),
            light_command_state: LightCommandState::Unknown,
        }
    }
}

impl<M: ReadOnlyModelSpec + SupportsBenignControls> BenignControlSession<M> {
    /// Creates a benign-control session with an explicitly configured notification decoder.
    #[must_use]
    pub const fn with_decoder(decoder: M::NotificationDecoder) -> Self {
        Self {
            read_only: ReadOnlySession::with_decoder(decoder),
            light_command_state: LightCommandState::Unknown,
        }
    }

    /// Returns the read and benign-control commands this session can schedule.
    #[must_use]
    pub const fn capabilities() -> Capabilities {
        M::READ_CAPABILITIES.union(M::CONTROL_CAPABILITIES)
    }

    /// Returns the last accepted light request for the current transport link.
    #[must_use]
    pub const fn light_command_state(&self) -> LightCommandState {
        self.light_command_state
    }
}

impl<M: ReadOnlyModelSpec + SupportsBenignControls> ProtocolSession for BenignControlSession<M> {
    fn handle(&mut self, input: SessionInput<'_>, output: &mut Vec<SessionOutput>) {
        if match input {
            SessionInput::LinkUp(_) | SessionInput::LinkDown => true,
            _ => false,
        } {
            self.light_command_state = LightCommandState::Unknown;
        }
        let SessionInput::Command(command) = input else {
            self.read_only.handle(input, output);
            return;
        };
        if command.safety_class() == SafetyClass::ReadOnly {
            self.read_only.handle(input, output);
            return;
        }

        let kind = command.kind();
        if command.safety_class() == SafetyClass::BenignControl
            && M::CONTROL_CAPABILITIES.supports_command_kind(kind)
        {
            let context = self.read_only.decoder.control_encoding_context();
            if let Some(encoded) =
                <M::WireDialect as crate::control_wire::Dialect>::select(command, context)
                    .and_then(|selection| selection.single(command))
            {
                if let DeviceCommand::SetLights(state) = command {
                    self.light_command_state =
                        LightCommandState::Requested(RequestedLightState::new(state));
                }
                output.push(SessionOutput::Transport(TransportAction::Write {
                    channel: M::WRITE_CHANNEL,
                    bytes: encoded.payload,
                    mode: encoded.mode,
                }));
                return;
            }
        }

        output.push(SessionOutput::Event(DeviceEvent::ControlRefusal(
            ControlRefusal {
                command: kind,
                safety_class: command.safety_class(),
                reason: ControlRefusalReason::UnsupportedCommand,
            },
        )));
    }
}

/// Session shell for settings writes that require an explicit stationary arm.
pub struct StationarySettingsWriteSession<
    M: ReadOnlyModelSpec + SupportsSettingsWrites + SupportsBenignControls,
> {
    read_only: ReadOnlySession<M>,
    arm: Option<cutout_core::StationarySettingsArm>,
    monotonic_ms: MonotonicTimestamp,
    pending_sequence: Option<PendingSettingsSequence>,
    latest_settings_speed: Option<(cutout_core::Speed, MonotonicTimestamp)>,
    latest_settings_charge_mode: Option<(cutout_core::ChargeMode, MonotonicTimestamp)>,
    settings_cancellation_generation: u64,
}

impl<M: ReadOnlyModelSpec + SupportsSettingsWrites + SupportsBenignControls> fmt::Debug
    for StationarySettingsWriteSession<M>
{
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("StationarySettingsWriteSession")
            .finish_non_exhaustive()
    }
}

impl<M: ReadOnlyModelSpec + SupportsSettingsWrites + SupportsBenignControls> Clone
    for StationarySettingsWriteSession<M>
where
    ReadOnlySession<M>: Clone,
{
    fn clone(&self) -> Self {
        Self {
            read_only: self.read_only.clone(),
            arm: self.arm,
            monotonic_ms: self.monotonic_ms,
            pending_sequence: self.pending_sequence.clone(),
            latest_settings_speed: self.latest_settings_speed,
            latest_settings_charge_mode: self.latest_settings_charge_mode,
            settings_cancellation_generation: self.settings_cancellation_generation,
        }
    }
}

impl<M: ReadOnlyModelSpec + SupportsSettingsWrites + SupportsBenignControls> Default
    for StationarySettingsWriteSession<M>
{
    fn default() -> Self {
        Self {
            read_only: ReadOnlySession::default(),
            arm: None,
            monotonic_ms: MonotonicTimestamp::new(0),
            pending_sequence: None,
            latest_settings_speed: None,
            latest_settings_charge_mode: None,
            settings_cancellation_generation: 0,
        }
    }
}

impl<M: ReadOnlyModelSpec + SupportsSettingsWrites + SupportsBenignControls>
    StationarySettingsWriteSession<M>
{
    pub(crate) fn next_tick_at(&self) -> Option<MonotonicTimestamp> {
        [
            self.read_only.next_tick_at(),
            self.pending_sequence
                .as_ref()
                .map(|pending| pending.next_at),
        ]
        .into_iter()
        .flatten()
        .min()
    }

    pub(crate) fn setting_authorization_expires_at(
        &self,
        authorization: SettingWriteAuthorization,
    ) -> MonotonicTimestamp {
        let freshness = [
            self.latest_settings_speed.map(|(_, at)| at),
            self.latest_settings_charge_mode
                .filter(|(mode, _)| mode.is_active())
                .map(|(_, at)| at),
        ]
        .into_iter()
        .flatten()
        .max()
        .map(|at| at.saturating_add_duration(cutout_core::Duration::from_milliseconds(2_001)));
        let expiry = authorization
            .arm
            .expires_at_ms()
            .saturating_add_duration(cutout_core::Duration::from_milliseconds(1));
        freshness.map_or(expiry, |freshness| expiry.min(freshness))
    }

    /// Creates a settings-write session with an explicitly configured decoder.
    #[must_use]
    pub const fn with_decoder(decoder: M::NotificationDecoder) -> Self {
        Self {
            read_only: ReadOnlySession::with_decoder(decoder),
            arm: None,
            monotonic_ms: MonotonicTimestamp::new(0),
            pending_sequence: None,
            latest_settings_speed: None,
            latest_settings_charge_mode: None,
            settings_cancellation_generation: 0,
        }
    }

    pub(crate) fn notification_buffer_state(&self) -> NotificationBufferState {
        self.read_only.notification_buffer_state()
    }

    /// Latest raw settings pages from the validated notification decoder.
    #[must_use]
    pub fn raw_settings_pages(&self) -> &[crate::RawSettingsPage] {
        self.read_only.decoder.raw_settings_pages()
    }

    /// Returns the read and stationary-settings commands this session can schedule.
    #[must_use]
    pub const fn capabilities() -> Capabilities {
        M::READ_CAPABILITIES
            .union(M::WRITE_CAPABILITIES)
            .union(M::CONTROL_CAPABILITIES)
    }

    /// Installs a short-lived authorization issued from stationary evidence.
    pub fn arm(&mut self, arm: cutout_core::StationarySettingsArm) {
        self.monotonic_ms = arm.issued_at_ms();
        if self
            .pending_sequence
            .as_ref()
            .is_some_and(|pending| self.monotonic_ms > pending.expires_at)
        {
            self.pending_sequence = None;
        }
        self.arm = Some(arm);
    }

    /// Updates the host timestamp used for command sequencing and arm expiry.
    pub const fn set_monotonic(&mut self, monotonic_ms: MonotonicTimestamp) {
        self.monotonic_ms = monotonic_ms;
    }

    /// Clears the current stationary-settings authorization.
    pub fn clear_arm(&mut self) {
        self.arm = None;
        self.pending_sequence = None;
        self.settings_cancellation_generation =
            self.settings_cancellation_generation.saturating_add(1);
    }

    pub(crate) fn bind_setting_operation(
        &mut self,
        operation_id: cutout_core::TransportOperationId,
    ) -> (Option<SettingWriteAuthorization>, usize) {
        let remaining = self.pending_sequence.as_mut().map_or(0, |pending| {
            for step in &mut pending.remaining {
                step.payload.set_operation_id(operation_id);
            }
            pending.remaining.len()
        });
        (
            self.arm.map(|arm| SettingWriteAuthorization {
                arm,
                cancellation_generation: self.settings_cancellation_generation,
            }),
            remaining,
        )
    }

    pub(crate) fn setting_write_is_current(
        &self,
        authorization: SettingWriteAuthorization,
        at: MonotonicTimestamp,
    ) -> bool {
        let speed = self.fresh_settings_speed(at);
        let maximum = M::MAX_SETTINGS_SPEED.map_or(0, |maximum| {
            maximum.as_millimetres_per_second().unsigned_abs()
        });
        authorization.cancellation_generation == self.settings_cancellation_generation
            && self.arm.is_some()
            && at >= authorization.arm.issued_at_ms()
            && authorization.arm.is_valid_for(M::MODEL, at)
            && speed.is_none_or(|speed| speed.as_millimetres_per_second().unsigned_abs() <= maximum)
            && (speed.is_some() || self.fresh_settings_charging(at))
    }

    pub(crate) fn fresh_settings_speed(
        &self,
        now: MonotonicTimestamp,
    ) -> Option<cutout_core::Speed> {
        let (speed, observed_at) = self.latest_settings_speed?;
        (now >= observed_at
            && now.saturating_duration_since(observed_at) <= cutout_core::Duration::from_seconds(2))
        .then_some(speed)
    }

    pub(crate) fn fresh_settings_charging(&self, now: MonotonicTimestamp) -> bool {
        self.latest_settings_charge_mode
            .is_some_and(|(mode, observed_at)| {
                mode.is_active()
                    && now >= observed_at
                    && now.saturating_duration_since(observed_at)
                        <= cutout_core::Duration::from_seconds(2)
            })
    }

    fn observe_settings_telemetry(&mut self, outputs: &[SessionOutput]) {
        for output in outputs {
            let SessionOutput::Event(DeviceEvent::Telemetry(delta)) = output else {
                continue;
            };
            if let Some(speed) = delta.speed
                && self
                    .latest_settings_speed
                    .is_none_or(|(_, at)| delta.at_ms >= at)
            {
                self.latest_settings_speed = Some((speed.value, delta.at_ms));
                let maximum =
                    M::MAX_SETTINGS_SPEED.map_or(0, cutout_core::Speed::as_millimetres_per_second);
                if speed.value.as_millimetres_per_second().unsigned_abs() > maximum.unsigned_abs() {
                    self.clear_arm();
                }
            }
            if let Some(mode) = delta.charge_mode
                && self
                    .latest_settings_charge_mode
                    .is_none_or(|(_, at)| delta.at_ms >= at)
            {
                let was_charging = self
                    .latest_settings_charge_mode
                    .is_some_and(|(previous, _)| previous.is_active());
                self.latest_settings_charge_mode = Some((mode.value, delta.at_ms));
                if was_charging && !mode.value.is_active() {
                    self.clear_arm();
                }
            }
        }
    }

    fn handle_tick(&mut self, monotonic_ms: MonotonicTimestamp, output: &mut Vec<SessionOutput>) {
        self.monotonic_ms = monotonic_ms;
        if (self.latest_settings_speed.is_some() || self.latest_settings_charge_mode.is_some())
            && self.fresh_settings_speed(monotonic_ms).is_none()
            && !self.fresh_settings_charging(monotonic_ms)
        {
            self.clear_arm();
        }
        self.read_only
            .handle(SessionInput::Tick { monotonic_ms }, output);
        let due = self
            .pending_sequence
            .as_ref()
            .is_some_and(|pending| monotonic_ms >= pending.next_at);
        if !due {
            return;
        }
        if self
            .arm
            .is_none_or(|arm| !arm.is_valid_for(M::MODEL, monotonic_ms))
            || self
                .pending_sequence
                .as_ref()
                .is_some_and(|pending| monotonic_ms > pending.expires_at)
        {
            self.pending_sequence = None;
            return;
        }

        let step = self
            .pending_sequence
            .as_mut()
            .and_then(|pending| pending.remaining.first().cloned());
        let Some(step) = step else { return };
        let _ = self
            .pending_sequence
            .as_mut()
            .map(|pending| pending.remaining.remove(0));
        let next_delay = self
            .pending_sequence
            .as_ref()
            .and_then(|pending| pending.remaining.first())
            .map(|next| next.delay_ms);
        if let Some(next_delay) = next_delay {
            if let Some(pending) = self.pending_sequence.as_mut() {
                pending.next_at = monotonic_ms
                    .saturating_add_duration(cutout_core::Duration::from_milliseconds(next_delay));
            }
        } else {
            self.pending_sequence = None;
        }
        output.push(SessionOutput::Transport(TransportAction::Write {
            channel: M::WRITE_CHANNEL,
            bytes: step.payload,
            mode: step.mode,
        }));
    }

    fn handle_stationary_command(
        &mut self,
        command: DeviceCommand,
        output: &mut Vec<SessionOutput>,
    ) {
        let kind = command.kind();
        let reason = if M::WRITE_CAPABILITIES.supports_command_kind(kind) {
            if self.pending_sequence.is_some() {
                Some(ControlRefusalReason::Busy)
            } else {
                match self.arm {
                    None => Some(ControlRefusalReason::MissingArm),
                    Some(arm) if arm.model() != M::MODEL => Some(ControlRefusalReason::WrongModel),
                    Some(arm) if !arm.is_valid_for(M::MODEL, self.monotonic_ms) => {
                        Some(ControlRefusalReason::ExpiredArm)
                    }
                    Some(_) => None,
                }
            }
        } else {
            Some(ControlRefusalReason::UnsupportedCommand)
        };

        if let Some(reason) = reason {
            output.push(SessionOutput::Event(DeviceEvent::ControlRefusal(
                ControlRefusal {
                    command: kind,
                    safety_class: command.safety_class(),
                    reason,
                },
            )));
            return;
        }

        let context = self.read_only.decoder.control_encoding_context();
        if let Some(sequence) =
            <M::WireDialect as crate::control_wire::Dialect>::select(command, context)
                .and_then(|selection| selection.sequence(command))
        {
            let mut steps = sequence.steps.into_iter();
            let Some(first) = steps.next() else {
                output.push(SessionOutput::Event(DeviceEvent::ControlRefusal(
                    ControlRefusal {
                        command: kind,
                        safety_class: command.safety_class(),
                        reason: ControlRefusalReason::UnsupportedCommand,
                    },
                )));
                return;
            };
            let mut remaining = ArrayVec::new();
            remaining.extend(steps);
            let next_delay = remaining.first().map(|next| next.delay_ms);
            self.pending_sequence =
                next_delay
                    .zip(self.arm)
                    .map(|(next_delay, arm)| PendingSettingsSequence {
                        remaining,
                        next_at: self.monotonic_ms.saturating_add_duration(
                            cutout_core::Duration::from_milliseconds(next_delay),
                        ),
                        expires_at: arm.expires_at_ms(),
                    });
            output.push(SessionOutput::Transport(TransportAction::Write {
                channel: M::WRITE_CHANNEL,
                bytes: first.payload,
                mode: first.mode,
            }));
            return;
        }

        if let Some(encoded) =
            <M::WireDialect as crate::control_wire::Dialect>::select(command, context)
                .and_then(|selection| selection.single(command))
        {
            output.push(SessionOutput::Transport(TransportAction::Write {
                channel: M::WRITE_CHANNEL,
                bytes: encoded.payload,
                mode: encoded.mode,
            }));
            return;
        }

        output.push(SessionOutput::Event(DeviceEvent::ControlRefusal(
            ControlRefusal {
                command: kind,
                safety_class: command.safety_class(),
                reason: ControlRefusalReason::UnsupportedCommand,
            },
        )));
    }

    fn handle_benign_setting(&mut self, command: DeviceCommand, output: &mut Vec<SessionOutput>) {
        let kind = command.kind();
        if !M::WRITE_CAPABILITIES.supports_command_kind(kind) || self.pending_sequence.is_some() {
            output.push(SessionOutput::Event(DeviceEvent::ControlRefusal(
                ControlRefusal {
                    command: kind,
                    safety_class: command.safety_class(),
                    reason: if self.pending_sequence.is_some() {
                        ControlRefusalReason::Busy
                    } else {
                        ControlRefusalReason::UnsupportedCommand
                    },
                },
            )));
            return;
        }
        let context = self.read_only.decoder.control_encoding_context();
        let encoded = <M::WireDialect as crate::control_wire::Dialect>::select(command, context)
            .and_then(|selection| selection.single(command));
        if let Some(encoded) = encoded {
            output.push(SessionOutput::Transport(TransportAction::Write {
                channel: M::WRITE_CHANNEL,
                bytes: encoded.payload,
                mode: encoded.mode,
            }));
        } else {
            output.push(SessionOutput::Event(DeviceEvent::ControlRefusal(
                ControlRefusal {
                    command: kind,
                    safety_class: command.safety_class(),
                    reason: ControlRefusalReason::UnsupportedCommand,
                },
            )));
        }
    }
}

impl<M: ReadOnlyModelSpec + SupportsSettingsWrites + SupportsBenignControls> ProtocolSession
    for StationarySettingsWriteSession<M>
{
    fn handle(&mut self, input: SessionInput<'_>, output: &mut Vec<SessionOutput>) {
        match input {
            SessionInput::Tick { monotonic_ms } => {
                self.handle_tick(monotonic_ms, output);
            }
            SessionInput::LinkDown | SessionInput::LinkUp(_) => {
                self.clear_arm();
                self.latest_settings_speed = None;
                self.latest_settings_charge_mode = None;
                self.read_only.handle(input, output);
            }
            SessionInput::Command(command)
                if command.safety_class() == SafetyClass::StationaryOnly =>
            {
                self.handle_stationary_command(command, output);
            }
            SessionInput::Command(command @ DeviceCommand::SetSetting { .. })
                if command.safety_class() == SafetyClass::BenignControl =>
            {
                self.handle_benign_setting(command, output);
            }
            SessionInput::Command(command)
                if command.safety_class() == SafetyClass::BenignControl =>
            {
                let context = self.read_only.decoder.control_encoding_context();
                handle_benign_control::<M>(command, context, output);
            }
            input => {
                let start = output.len();
                self.read_only.handle(input, output);
                self.observe_settings_telemetry(output.get(start..).unwrap_or_default());
            }
        }
    }
}

/// Feature-gated dangerous-control shell.
#[cfg(feature = "dangerous-controls")]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DangerousControlSession<M: SupportsDangerousActuation> {
    policy: cutout_core::DangerousActuationPolicy,
    arm: Option<cutout_core::DangerousActuationArm>,
    monotonic_ms: MonotonicTimestamp,
    model: PhantomData<fn() -> M>,
}

#[cfg(feature = "dangerous-controls")]
impl<M: SupportsDangerousActuation> DangerousControlSession<M> {
    /// Creates a dangerous-control shell with a model-specific policy.
    #[must_use]
    pub const fn new(policy: cutout_core::DangerousActuationPolicy) -> Self {
        Self {
            policy,
            arm: None,
            monotonic_ms: MonotonicTimestamp::new(0),
            model: PhantomData,
        }
    }

    /// Installs an explicit arming token.
    pub const fn arm(&mut self, arm: cutout_core::DangerousActuationArm) {
        self.arm = Some(arm);
    }

    fn push_refusal(
        output: &mut Vec<SessionOutput>,
        command: CommandKind,
        safety_class: SafetyClass,
        reason: ControlRefusalReason,
    ) {
        output.push(SessionOutput::Event(DeviceEvent::ControlRefusal(
            ControlRefusal {
                command,
                safety_class,
                reason,
            },
        )));
    }
}

#[cfg(feature = "dangerous-controls")]
impl<M: SupportsDangerousActuation> ProtocolSession for DangerousControlSession<M> {
    fn handle(&mut self, input: SessionInput<'_>, output: &mut Vec<SessionOutput>) {
        match input {
            SessionInput::Tick { monotonic_ms } => {
                self.monotonic_ms = monotonic_ms;
            }
            SessionInput::Command(command) => {
                let kind = command.kind();
                let safety_class = command.safety_class();
                if !M::ACTUATION_CAPABILITIES.supports_command_kind(kind) {
                    Self::push_refusal(
                        output,
                        kind,
                        safety_class,
                        ControlRefusalReason::UnsupportedCommand,
                    );
                    return;
                }

                match self.policy.authorize(command, self.monotonic_ms, self.arm) {
                    Ok(metadata) => Self::push_refusal(
                        output,
                        metadata.kind,
                        metadata.safety_class,
                        ControlRefusalReason::UnsupportedCommand,
                    ),
                    Err(reason) => Self::push_refusal(
                        output,
                        kind,
                        safety_class,
                        ControlRefusalReason::from(reason),
                    ),
                }
            }
            SessionInput::LinkUp(_)
            | SessionInput::LinkDown
            | SessionInput::Notification { .. } => {}
        }
    }
}

#[cfg(test)]
mod tests;
