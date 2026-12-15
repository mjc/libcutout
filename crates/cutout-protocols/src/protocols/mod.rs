//! Per-protocol family modules for Personal Electric Vehicles (PEVs), standalone Smart BMS units,
//! standard cycling sensors, and BLE telemetry bridges.
//!
//! All codecs share:
//! - [`stream::BoundedStreamBuffer`] for allocation-free inline reassembly matching
//!   Veteran, Begode, VESC, and Refloat hot paths.
//! - [`proto_wire::ProtoWireReader`] for allocation-free, wire-aware protobuf presence decoding.
//! - [`ReadOnlyProtocolCodec`] + [`GenericReadOnlySession`] emitting the same `LinkUp`,
//!   `LinkDown`, `Tick`, readback, and `ControlRefusal` contracts as `ReadOnlySession`.
//! - [`CatalogProtocolSession`] exposing the same `HostSession`-backed `ingest_typed` /
//!   `current_snapshot` / `diagnostics` surface as [`crate::DeviceSession`].

pub mod ble_cycling;
pub mod bms;
pub mod bosch_ldi;
pub mod bridges;
pub mod catalog;
pub mod cowboy;
pub mod fardriver;
pub mod fiido;
pub mod inmotion_v1;
pub mod inmotion_v2;
pub mod kingsong;
pub mod lenzod;
pub mod mahle;
pub mod ninebot_es;
pub mod ninebot_one;
pub mod ninebot_z;
pub mod onewheel_fm;
pub mod proto_wire;
pub mod shimano_steps;
pub mod stark_varg;
pub mod stream;
pub mod tenways;
pub mod tuya_ble;
pub mod vesc_float;
pub mod xbot;
pub mod xiaomi_m365;
pub mod zero_gen3;
pub mod zydtech;

pub use catalog::{
    PROTOCOL_DESCRIPTORS, find_protocol_descriptor, protocols_by_role,
    protocols_for_notify_channel, protocols_for_service,
};

use arrayvec::ArrayString;
use core::fmt;
use cutout_core::{
    BatteryCurrent, BatteryReadback, Capabilities, CommandKind, ControlRefusal,
    ControlRefusalReason, DeviceEvent, FaultHistoryReadback, GattChannel, GattFingerprint,
    HostSession, LinkInfo, Measured, MonotonicTimestamp, ParserDiagnosticsDto, ProtocolSession,
    ReadOnlyResponse, SafetyClass, SessionInput, SessionInputDto, SessionOutput, SettingsReadback,
    TelemetrySnapshotDto, TransportAction, ValueQuality, ValueSource, VehicleKind,
    VerificationStatus,
};
use thiserror::Error;

pub use cutout_core::ProtocolId;

use crate::{ConcreteSessionStepResultDto, DeviceSessionStep, NotificationBufferState};

/// Typed failure emitted when validating or decoding a protocol wire frame.
#[derive(Clone, Copy, Debug, Error, Eq, PartialEq)]
pub enum WireFrameError {
    /// Leading sync/header bytes did not match the protocol envelope.
    #[error("invalid wire frame header")]
    InvalidHeader,
    /// Trailing delimiter/footer bytes did not match the protocol envelope.
    #[error("invalid wire frame footer")]
    InvalidFooter,
    /// Frame checksum or CRC failed verification.
    #[error("wire frame checksum mismatch")]
    ChecksumMismatch,
    /// Declared length violated the protocol envelope bounds.
    #[error("invalid wire frame length")]
    InvalidLength,
    /// Frame exceeded the bounded maximum size.
    #[error("wire frame exceeded maximum length")]
    OversizedFrame,
    /// Input buffer ended before the complete frame arrived.
    #[error("truncated wire frame")]
    Truncated,
}

/// Logical endpoint role of a protocol stream, kept separate from physical [`VehicleKind`].
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum ProtocolEndpointRole {
    /// Whole-vehicle BLE endpoint (for example an EUC, scooter, or ebike main board).
    WholeVehicle,
    /// Generic motor controller that can live in multiple vehicle classes.
    Controller,
    /// Standalone Battery Management System peripheral.
    StandaloneBms,
    /// Standard BLE cycling sensor (CSC, CPS, FTMS, Battery Service).
    CyclingSensor,
    /// External BLE-to-UART / CAN logger or telemetry bridge.
    Bridge,
}

/// Uniform read-only protocol codec contract implemented by every protocol family.
///
/// Wrapping any codec in [`GenericReadOnlySession`] produces a synchronous,
/// transport-independent [`ProtocolSession`] with lifecycle, tick, buffer-state,
/// and readback refusal semantics matching [`crate::ReadOnlySession`].
pub trait ReadOnlyProtocolCodec: fmt::Debug + Send {
    /// Stable lowercase machine identifier for this protocol (for example `"jbd-bms"`).
    fn protocol_id(&self) -> &'static str;

    /// Human-readable protocol name.
    fn display_name(&self) -> &'static str;

    /// Logical endpoint role (kept independent of `VehicleKind`).
    fn endpoint_role(&self) -> ProtocolEndpointRole;

    /// Physical vehicle class implied by validated protocol semantics, if any.
    ///
    /// Generic controllers, standalone BMS units, standard sensors, and bridges return `None`.
    fn inherent_vehicle_kind(&self) -> Option<VehicleKind> {
        None
    }

    /// Rated energy when this codec has identified the stock pack from wire evidence.
    /// A generic protocol or a standalone accessory has no default vehicle battery.
    fn identified_pack_energy(&self, _series_cells: Option<u16>) -> Option<cutout_core::Energy> {
        None
    }

    /// Read-only commands supported by this codec.
    fn capabilities(&self) -> Capabilities;

    /// GATT characteristics to subscribe to when the transport link comes up.
    fn subscribe_channels(&self) -> &'static [GattChannel];

    /// Whether this codec currently retains bytes belonging to an unfinished wire frame.
    fn notification_buffer_state(&self) -> NotificationBufferState {
        NotificationBufferState::Empty
    }

    /// Returns `true` when decoded traffic satisfies any multi-frame protocol corroboration rule.
    fn is_corroborated(&self) -> bool {
        true
    }

    /// Monotonic counter of validated frames that provide detection evidence even without emitting telemetry.
    fn silent_detection_evidence_count(&self) -> u64 {
        0
    }

    /// Clears partial reassembly buffers and transient link state on disconnect.
    fn reset(&mut self);

    /// Gives the codec a chance to emit bounded periodic read work on host ticks.
    fn on_tick(&mut self, _monotonic_ms: MonotonicTimestamp, _output: &mut Vec<SessionOutput>) {}

    /// Returns the post-connection automatic read polling cadence in milliseconds, if this
    /// verified protocol requires active host queries for telemetry or firmware discovery.
    fn poll_interval_ms(&self) -> Option<u64> {
        None
    }

    /// Ingests one BLE notification chunk and appends any resulting typed outputs.
    fn ingest_notification(
        &mut self,
        channel: GattChannel,
        service: Option<GattChannel>,
        bytes: &[u8],
        monotonic_ms: MonotonicTimestamp,
        output: &mut Vec<SessionOutput>,
    );

    /// Schedules bounded, read-only poll writes for a supported read command.
    fn encode_read_command(
        &mut self,
        _kind: CommandKind,
        _at: MonotonicTimestamp,
        _output: &mut Vec<SessionOutput>,
    ) {
    }
}

/// Generic, read-only [`ProtocolSession`] reactor for any [`ReadOnlyProtocolCodec`].
///
/// Emits `DeviceEvent::LinkUp`, `DeviceEvent::LinkDown`, and `DeviceEvent::Tick`,
/// subscribes on link-up, resets partial buffers on link-down, forwards notifications
/// to the codec, and explicitly refuses every write/control/actuation command.
#[derive(Clone, Debug)]
pub struct GenericReadOnlySession<C> {
    codec: C,
    connected: bool,
    last_host_time: MonotonicTimestamp,
    next_poll_at: Option<MonotonicTimestamp>,
}

const READ_ONLY_INITIAL_POLL_DELAY_MS: u64 = 100;

impl<C: Default> Default for GenericReadOnlySession<C> {
    fn default() -> Self {
        Self::new(C::default())
    }
}

impl<C> GenericReadOnlySession<C> {
    /// Wraps a protocol codec in a generic read-only session.
    #[must_use]
    pub const fn new(codec: C) -> Self {
        Self {
            codec,
            connected: false,
            last_host_time: MonotonicTimestamp::new(0),
            next_poll_at: None,
        }
    }

    /// Returns a shared reference to the underlying protocol codec.
    #[must_use]
    pub const fn codec(&self) -> &C {
        &self.codec
    }

    /// Returns a mutable reference to the underlying protocol codec.
    #[must_use]
    pub const fn codec_mut(&mut self) -> &mut C {
        &mut self.codec
    }

    /// Returns whether the transport link is currently marked up.
    #[must_use]
    pub const fn is_connected(&self) -> bool {
        self.connected
    }
}

impl<C: ReadOnlyProtocolCodec> GenericReadOnlySession<C> {
    /// Returns whether the underlying codec currently buffers an incomplete wire frame.
    #[must_use]
    pub fn notification_buffer_state(&self) -> NotificationBufferState {
        self.codec.notification_buffer_state()
    }

    pub(crate) fn identified_pack_energy(
        &self,
        series_cells: Option<u16>,
    ) -> Option<cutout_core::Energy> {
        self.host.session().0.identified_pack_energy(series_cells)
    }

    /// Returns the next host polling tick timestamp requested by the active codec, if any.
    #[must_use]
    pub fn next_tick_at(&self) -> Option<MonotonicTimestamp> {
        (self.connected && self.codec.poll_interval_ms().is_some())
            .then_some(self.next_poll_at)
            .flatten()
    }
}

impl<C: ReadOnlyProtocolCodec> ProtocolSession for GenericReadOnlySession<C> {
    fn observe_host_time(&mut self, at: MonotonicTimestamp) {
        self.last_host_time = at;
    }

    fn handle(&mut self, input: SessionInput<'_>, output: &mut Vec<SessionOutput>) {
        match input {
            SessionInput::LinkUp(info) => {
                self.connected = true;
                self.last_host_time = info.monotonic_ms;
                self.codec.reset();
                self.next_poll_at = self.codec.poll_interval_ms().map(|_| {
                    MonotonicTimestamp::new(
                        info.monotonic_ms
                            .as_milliseconds()
                            .saturating_add(READ_ONLY_INITIAL_POLL_DELAY_MS),
                    )
                });
                output.push(SessionOutput::Event(DeviceEvent::LinkUp(info)));
                for &channel in self.codec.subscribe_channels() {
                    output.push(SessionOutput::Transport(TransportAction::Subscribe {
                        channel,
                    }));
                }
            }
            SessionInput::LinkDown => {
                self.connected = false;
                self.next_poll_at = None;
                self.codec.reset();
                output.push(SessionOutput::Event(DeviceEvent::LinkDown));
            }
            SessionInput::Tick { monotonic_ms } => {
                self.last_host_time = monotonic_ms;
                if self.connected && self.next_poll_at.is_some_and(|due| monotonic_ms >= due) {
                    self.codec.on_tick(monotonic_ms, output);
                    self.next_poll_at = self.codec.poll_interval_ms().map(|interval_ms| {
                        MonotonicTimestamp::new(
                            monotonic_ms.as_milliseconds().saturating_add(interval_ms),
                        )
                    });
                }
                output.push(SessionOutput::Event(DeviceEvent::Tick { monotonic_ms }));
            }
            SessionInput::Notification {
                channel,
                service,
                bytes,
                monotonic_ms,
            } => {
                self.last_host_time = monotonic_ms;
                self.codec
                    .ingest_notification(channel, service, bytes, monotonic_ms, output);
                if self.codec.poll_interval_ms().is_none() {
                    self.next_poll_at = None;
                }
            }
            SessionInput::Command(command) => {
                let kind = command.kind();
                let safety_class = command.safety_class();
                if safety_class == SafetyClass::ReadOnly
                    && self.codec.capabilities().supports_command_kind(kind)
                {
                    self.codec
                        .encode_read_command(kind, self.last_host_time, output);
                } else if safety_class == SafetyClass::ReadOnly {
                    match kind {
                        CommandKind::RequestSettings => {
                            output.push(SessionOutput::Event(DeviceEvent::read_only_response(
                                ReadOnlyResponse::Settings(SettingsReadback::unsupported()),
                            )));
                        }
                        CommandKind::RequestFaultHistory => {
                            output.push(SessionOutput::Event(DeviceEvent::read_only_response(
                                ReadOnlyResponse::FaultHistory(FaultHistoryReadback::unsupported()),
                            )));
                        }
                        CommandKind::RequestBatteryInfo => {
                            output.push(SessionOutput::Event(DeviceEvent::read_only_response(
                                ReadOnlyResponse::Battery(BatteryReadback::unsupported()),
                            )));
                        }
                        _ => {
                            output.push(SessionOutput::Event(DeviceEvent::ControlRefusal(
                                ControlRefusal {
                                    command: kind,
                                    safety_class,
                                    reason: ControlRefusalReason::UnsupportedCommand,
                                },
                            )));
                        }
                    }
                } else {
                    output.push(SessionOutput::Event(DeviceEvent::ControlRefusal(
                        ControlRefusal {
                            command: kind,
                            safety_class,
                            reason: ControlRefusalReason::UnsupportedCommand,
                        },
                    )));
                }
            }
        }
    }
}

/// Internal object-safe session backend enabling [`CatalogProtocolSession`] to host
/// any [`ReadOnlyProtocolCodec`] inside [`HostSession`] without central enum fan-out.
pub(crate) trait CatalogSessionBackend: ProtocolSession + fmt::Debug + Send {
    fn notification_buffer_state(&self) -> NotificationBufferState;
    fn is_corroborated(&self) -> bool;
    fn silent_detection_evidence_count(&self) -> u64;
    fn next_tick_at(&self) -> Option<MonotonicTimestamp>;
    fn identified_pack_energy(&self, series_cells: Option<u16>) -> Option<cutout_core::Energy>;
    fn clone_box(&self) -> Box<dyn CatalogSessionBackend>;
}

impl<C: ReadOnlyProtocolCodec + Clone + 'static> CatalogSessionBackend
    for GenericReadOnlySession<C>
{
    fn notification_buffer_state(&self) -> NotificationBufferState {
        self.codec.notification_buffer_state()
    }

    fn is_corroborated(&self) -> bool {
        self.codec.is_corroborated()
    }

    fn silent_detection_evidence_count(&self) -> u64 {
        self.codec.silent_detection_evidence_count()
    }

    fn next_tick_at(&self) -> Option<MonotonicTimestamp> {
        Self::next_tick_at(self)
    }

    fn identified_pack_energy(&self, series_cells: Option<u16>) -> Option<cutout_core::Energy> {
        self.codec.identified_pack_energy(series_cells)
    }

    fn clone_box(&self) -> Box<dyn CatalogSessionBackend> {
        Box::new(self.clone())
    }
}

#[derive(Debug)]
struct BoxedCatalogReactor(Box<dyn CatalogSessionBackend>);

impl Clone for BoxedCatalogReactor {
    fn clone(&self) -> Self {
        Self(self.0.clone_box())
    }
}

/// Cloneable [`ProtocolSession`] reactor for any statically registered catalog protocol.
#[derive(Clone, Debug)]
pub struct CatalogProtocolReactor(BoxedCatalogReactor);

impl ProtocolSession for CatalogProtocolReactor {
    fn observe_host_time(&mut self, at: MonotonicTimestamp) {
        self.0.observe_host_time(at);
    }

    fn handle(&mut self, input: SessionInput<'_>, output: &mut Vec<SessionOutput>) {
        self.0.handle(input, output);
    }
}

/// Stateful per-descriptor detector probe used by `DeviceDetectionSession`.
#[derive(Clone, Debug)]
pub(crate) struct CatalogDetectorProbe {
    descriptor: &'static ProtocolDescriptor,
    reactor: BoxedCatalogReactor,
    tick_ms: u64,
    outputs_scratch: Vec<SessionOutput>,
}

impl CatalogDetectorProbe {
    fn new(descriptor: &'static ProtocolDescriptor) -> Self {
        let (backend, _) = (descriptor.construct_backend)();
        let mut reactor = BoxedCatalogReactor(backend);
        let mut boot_outputs = Vec::new();
        reactor.handle(
            SessionInput::LinkUp(LinkInfo {
                monotonic_ms: MonotonicTimestamp::new(0),
                max_write_len: None,
            }),
            &mut boot_outputs,
        );
        Self {
            descriptor,
            reactor,
            tick_ms: 0,
            outputs_scratch: Vec::new(),
        }
    }

    pub(crate) fn matches_id(&self, id: ProtocolId) -> bool {
        self.descriptor.id == id
    }

    pub(crate) fn notification_buffer_state(&self) -> NotificationBufferState {
        self.reactor.0.notification_buffer_state()
    }

    pub(crate) fn probe_notification(
        &mut self,
        service: GattChannel,
        channel: GattChannel,
        bytes: &[u8],
    ) -> bool {
        self.tick_ms = self.tick_ms.saturating_add(1);
        let prev_silent = self.reactor.0.silent_detection_evidence_count();
        self.outputs_scratch.clear();
        self.reactor.handle(
            SessionInput::Notification {
                channel,
                service: Some(service),
                bytes,
                monotonic_ms: MonotonicTimestamp::new(self.tick_ms),
            },
            &mut self.outputs_scratch,
        );
        let mut produced_valid = self.reactor.0.silent_detection_evidence_count() > prev_silent;
        let mut had_rejection = false;
        for output in &self.outputs_scratch {
            match output {
                SessionOutput::Event(
                    DeviceEvent::Telemetry(_) | DeviceEvent::ReadOnlyResponse(_),
                ) => {
                    produced_valid = true;
                }
                SessionOutput::Event(DeviceEvent::Diagnostics(diagnostics))
                    if diagnostics.bad_checksums.as_events() > 0
                        || diagnostics.malformed_frames.as_events() > 0
                        || diagnostics.oversized_frames.as_events() > 0 =>
                {
                    had_rejection = true;
                }
                _ => {}
            }
        }
        produced_valid && !had_rejection && self.reactor.0.is_corroborated()
    }
}

impl ProtocolSession for BoxedCatalogReactor {
    fn observe_host_time(&mut self, at: MonotonicTimestamp) {
        self.0.observe_host_time(at);
    }

    fn handle(&mut self, input: SessionInput<'_>, output: &mut Vec<SessionOutput>) {
        self.0.handle(input, output);
    }
}

#[derive(Clone, Copy, Debug)]
struct CatalogSessionMetadata {
    protocol_id: ProtocolId,
    display_name: &'static str,
    endpoint_role: ProtocolEndpointRole,
    inherent_vehicle_kind: Option<VehicleKind>,
    capabilities: Capabilities,
    verification: VerificationStatus,
}

/// First-class `HostSession`-backed read-only session for any cataloged protocol family.
///
/// Matches the `ingest_typed` / `ingest_checked` / `current_snapshot` / `diagnostics`
/// ergonomics of [`crate::DeviceSession`] and `BackfireSession` so callers drive all 30
/// read-only PEV, BMS, sensor, and bridge protocols identically to Veteran, Begode, and VESC.
#[derive(Debug)]
pub struct CatalogProtocolSession {
    host: HostSession<BoxedCatalogReactor>,
    metadata: CatalogSessionMetadata,
}

impl CatalogProtocolSession {
    /// Opens a read-only session by its catalog identifier (for example `"kingsong"` or `"jbd-bms"`).
    #[must_use]
    pub fn by_id(id: &str) -> Option<Self> {
        find_protocol_descriptor(id).map(ProtocolDescriptor::open_session)
    }

    /// Opens a cloneable bare [`ProtocolSession`] reactor by typed catalog [`ProtocolId`].
    #[must_use]
    pub fn open_protocol_session(id: ProtocolId) -> Option<CatalogProtocolReactor> {
        find_protocol_descriptor(id.as_str()).map(|descriptor| {
            let (backend, _) = (descriptor.construct_backend)();
            CatalogProtocolReactor(BoxedCatalogReactor(backend))
        })
    }

    /// Opens a read-only session from a static [`ProtocolDescriptor`].
    #[must_use]
    pub fn from_descriptor(descriptor: &'static ProtocolDescriptor) -> Self {
        let (backend, capabilities) = (descriptor.construct_backend)();
        Self {
            host: HostSession::new(BoxedCatalogReactor(backend)),
            metadata: CatalogSessionMetadata {
                protocol_id: descriptor.id,
                display_name: descriptor.display_name,
                endpoint_role: descriptor.endpoint_role,
                inherent_vehicle_kind: descriptor.inherent_vehicle_kind,
                capabilities,
                verification: descriptor.verification,
            },
        }
    }

    /// Wraps any explicitly configured [`ReadOnlyProtocolCodec`] for a registered catalog ID
    /// with caller-supplied verification provenance (returns `None` for unregistered IDs).
    #[must_use]
    pub fn from_codec<C: ReadOnlyProtocolCodec + Clone + 'static>(
        codec: C,
        verification: VerificationStatus,
    ) -> Option<Self> {
        let protocol_id = ProtocolId::from_known_slug(codec.protocol_id())?;
        let metadata = CatalogSessionMetadata {
            protocol_id,
            display_name: codec.display_name(),
            endpoint_role: codec.endpoint_role(),
            inherent_vehicle_kind: codec.inherent_vehicle_kind(),
            capabilities: codec.capabilities(),
            verification,
        };
        Some(Self {
            host: HostSession::new(BoxedCatalogReactor(Box::new(GenericReadOnlySession::new(
                codec,
            )))),
            metadata,
        })
    }

    /// Returns this session's typed protocol identifier.
    #[must_use]
    pub const fn protocol_id(&self) -> ProtocolId {
        self.metadata.protocol_id
    }

    /// Returns whether this protocol reassembles an arbitrary byte stream across 1-byte chunks.
    #[must_use]
    pub const fn supports_byte_stream_chunking(&self) -> bool {
        catalog::catalog_supports_byte_stream_chunking(self.metadata.protocol_id)
    }

    /// Returns this session's human-readable display name.
    #[must_use]
    pub const fn display_name(&self) -> &'static str {
        self.metadata.display_name
    }

    /// Returns this session's logical endpoint role.
    #[must_use]
    pub const fn endpoint_role(&self) -> ProtocolEndpointRole {
        self.metadata.endpoint_role
    }

    /// Returns the physical vehicle kind implied by the protocol, or `VehicleKind::Unknown`.
    #[must_use]
    pub const fn vehicle_kind(&self) -> VehicleKind {
        match self.metadata.inherent_vehicle_kind {
            Some(kind) => kind,
            None => VehicleKind::Unknown,
        }
    }

    /// Returns this session's verification provenance (`SourceVerified` until hardware proof).
    #[must_use]
    pub const fn verification(&self) -> VerificationStatus {
        self.metadata.verification
    }

    /// Returns the read-only capabilities supported by this session.
    #[must_use]
    pub const fn capabilities(&self) -> Capabilities {
        self.metadata.capabilities
    }

    /// Returns whether the codec currently retains bytes belonging to an unfinished frame.
    #[must_use]
    pub fn notification_buffer_state(&self) -> NotificationBufferState {
        self.host.session().0.notification_buffer_state()
    }

    /// Returns the next host polling tick timestamp requested by the active codec, if any.
    #[must_use]
    pub fn next_tick_at(&self) -> Option<MonotonicTimestamp> {
        self.host.session().0.next_tick_at()
    }

    /// Drives one typed input through `HostSession`, returning outputs, refusal, and BMS summaries.
    #[must_use]
    pub fn ingest_typed(&mut self, input: &SessionInputDto) -> DeviceSessionStep {
        if let SessionInputDto::CommandAt { monotonic_ms, .. } = input {
            self.host
                .session_mut()
                .observe_host_time(MonotonicTimestamp::new(monotonic_ms.milliseconds));
        }
        let capabilities = self.metadata.capabilities;
        self.host.ingest(input.as_session_input());
        DeviceSessionStep::drain(&mut self.host, input, capabilities)
    }

    /// Drives one typed input and projects the step into the FFI-ready result DTO.
    #[must_use]
    pub fn ingest_checked(&mut self, input: &SessionInputDto) -> ConcreteSessionStepResultDto {
        self.ingest_typed(input).into()
    }

    /// Returns the latest projected telemetry snapshot.
    #[must_use]
    pub fn current_snapshot(&self) -> TelemetrySnapshotDto {
        self.host.current_snapshot().into()
    }

    /// Returns parser diagnostics for this session.
    #[must_use]
    pub fn diagnostics(&self) -> ParserDiagnosticsDto {
        self.host.diagnostics().into()
    }
}

/// Static catalog descriptor for a registered PEV protocol family.
#[derive(Clone, Copy, Debug)]
pub struct ProtocolDescriptor {
    /// Stable typed lowercase identifier (for example `ProtocolId::new("jbd-bms")`).
    pub id: ProtocolId,
    /// Human-readable display name.
    pub display_name: &'static str,
    /// Logical endpoint role.
    pub endpoint_role: ProtocolEndpointRole,
    /// Physical vehicle class implied by validated protocol semantics, if any.
    pub inherent_vehicle_kind: Option<VehicleKind>,
    /// Full 128-bit GATT service UUIDs associated with this protocol.
    pub service_channels: &'static [GattChannel],
    /// Full 128-bit GATT notify/read characteristic UUIDs.
    pub notify_channels: &'static [GattChannel],
    /// Full 128-bit GATT write characteristic UUIDs (empty for passive-only protocols).
    pub write_channels: &'static [GattChannel],
    /// Explicit `(service, notify_channel)` bindings when multiple services and notify channels
    /// do not form a simple single-service or 1:1 positional map.
    pub notify_bindings: &'static [(GattChannel, GattChannel)],
    /// Current verification status (`SourceVerified` until hardware capture proves otherwise).
    pub verification: VerificationStatus,
    /// Constructor returning a bare transport-independent read-only [`ProtocolSession`].
    pub construct_session: fn() -> Box<dyn ProtocolSession + Send>,
    /// Constructor returning a `CatalogSessionBackend` and its capabilities for [`CatalogProtocolSession`].
    pub(crate) construct_backend: fn() -> (Box<dyn CatalogSessionBackend>, Capabilities),
}

impl ProtocolDescriptor {
    /// Opens a `HostSession`-backed [`CatalogProtocolSession`] for this protocol descriptor.
    #[must_use]
    pub fn open_session(&'static self) -> CatalogProtocolSession {
        CatalogProtocolSession::from_descriptor(self)
    }

    /// Returns `true` when `(service, channel)` is a declared paired notification binding
    /// rather than an accidental cross-product between separate protocol profiles.
    #[must_use]
    pub fn allows_notify_pair(&self, service: GattChannel, channel: GattChannel) -> bool {
        if !self.notify_bindings.is_empty() {
            return self.notify_bindings.contains(&(service, channel));
        }
        if self.service_channels.len() == 1 {
            return self.service_channels.contains(&service)
                && self.notify_channels.contains(&channel);
        }
        if self.service_channels.len() == self.notify_channels.len() {
            return self
                .service_channels
                .iter()
                .zip(self.notify_channels.iter())
                .any(|(&svc, &ch)| svc == service && ch == channel);
        }
        false
    }

    /// Returns true when `gatt` exposes this protocol's pinned `(service, channel)`
    /// binding with notification capability.
    #[must_use]
    pub fn supports_notify_binding(
        &self,
        gatt: &[GattFingerprint],
        service: Option<GattChannel>,
        channel: GattChannel,
    ) -> bool {
        let Some(service) = service else {
            return false;
        };
        self.allows_notify_pair(service, channel)
            && gatt.iter().any(|fingerprint| {
                fingerprint.service == service
                    && fingerprint.characteristic == channel
                    && fingerprint.roles.supports_notify()
            })
    }

    /// Opens a stateful per-descriptor detector probe for incremental wire admission.
    #[must_use]
    pub(crate) fn open_detector_probe(&'static self) -> CatalogDetectorProbe {
        CatalogDetectorProbe::new(self)
    }
}

/// Converts a signed milliamp reading where positive means discharging (leaving battery)
/// and negative means charging/regen (entering battery).
#[must_use]
pub const fn current_from_positive_discharge_ma(milliamps: i32) -> BatteryCurrent {
    if milliamps >= 0 {
        BatteryCurrent::current_out(milliamps.unsigned_abs())
    } else {
        BatteryCurrent::current_in(milliamps.unsigned_abs())
    }
}

/// Converts a signed milliamp reading where positive means charging (entering battery)
/// and negative means discharging (leaving battery).
#[must_use]
pub const fn current_from_positive_charge_ma(milliamps: i32) -> BatteryCurrent {
    if milliamps >= 0 {
        BatteryCurrent::current_in(milliamps.unsigned_abs())
    } else {
        BatteryCurrent::current_out(milliamps.unsigned_abs())
    }
}

/// Copies a trimmed UTF-8 slice into an inline [`ArrayString`] without heap allocation.
#[must_use]
pub(crate) fn bounded_array_string<const N: usize>(value: &str) -> ArrayString<N> {
    let mut out = ArrayString::new();
    for ch in value.chars() {
        if out.try_push(ch).is_err() {
            break;
        }
    }
    out
}

/// Shared checked wire-byte readers for protocol parsers (zero indexing, zero panics).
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
    pub(crate) fn be_u24(bytes: &[u8], start: usize) -> Option<u32> {
        let end = start.checked_add(3)?;
        let raw: [u8; 3] = bytes.get(start..end)?.try_into().ok()?;
        Some(u32::from_be_bytes([0, raw[0], raw[1], raw[2]]))
    }

    /// Reads a big-endian `u32` at `start..start + 4`.
    #[must_use]
    pub(crate) fn be_u32(bytes: &[u8], start: usize) -> Option<u32> {
        let end = start.checked_add(4)?;
        let raw: [u8; 4] = bytes.get(start..end)?.try_into().ok()?;
        Some(u32::from_be_bytes(raw))
    }

    /// Reads a big-endian `i32` at `start..start + 4`.
    #[must_use]
    pub(crate) fn be_i32(bytes: &[u8], start: usize) -> Option<i32> {
        let end = start.checked_add(4)?;
        let raw: [u8; 4] = bytes.get(start..end)?.try_into().ok()?;
        Some(i32::from_be_bytes(raw))
    }

    /// Reads a little-endian `u32` at `start..start + 4`.
    #[must_use]
    pub(crate) fn le_u32(bytes: &[u8], start: usize) -> Option<u32> {
        let end = start.checked_add(4)?;
        let raw: [u8; 4] = bytes.get(start..end)?.try_into().ok()?;
        Some(u32::from_le_bytes(raw))
    }

    /// Reads a little-endian `i32` at `start..start + 4`.
    #[must_use]
    pub(crate) fn le_i32(bytes: &[u8], start: usize) -> Option<i32> {
        let end = start.checked_add(4)?;
        let raw: [u8; 4] = bytes.get(start..end)?.try_into().ok()?;
        Some(i32::from_le_bytes(raw))
    }

    /// Reads a big-endian finite `f32` at `start..start + 4`.
    #[must_use]
    pub(crate) fn be_f32(bytes: &[u8], start: usize) -> Option<f32> {
        let value = f32::from_bits(be_u32(bytes, start)?);
        value.is_finite().then_some(value)
    }

    /// Trims trailing NUL bytes and ASCII whitespace from a fixed-width wire string field.
    #[must_use]
    pub(crate) fn ascii_trimmed(bytes: &[u8]) -> Option<&str> {
        let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
        let slice = bytes.get(..end)?;
        let text = core::str::from_utf8(slice).ok()?.trim();
        (!text.is_empty()).then_some(text)
    }
}

/// Wraps a source-verified measured value with standard `Measured` provenance.
#[must_use]
pub(crate) const fn source_verified<T>(value: T) -> Measured<T> {
    Measured {
        value,
        source: ValueSource::Reported,
        quality: ValueQuality::Known,
        verification: VerificationStatus::SourceVerified,
    }
}
