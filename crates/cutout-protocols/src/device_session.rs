//! Protocol-selected mobile session; clients never construct a model-specific reactor.

use cutout_core::{
    Capabilities, ControlRefusal, ControlRefusalReason, DeviceCommand, DeviceEvent, HostSession,
    ModelRegistryEntry, MonotonicTimestamp, ParserDiagnosticsDto, ProtocolFamily, ProtocolSession,
    RideOperatingStateDto, SafetyClass, SessionInputDto, SessionOutput, TelemetrySnapshotDto,
};

use crate::vesc_settings_session::VescSettingsSession;
use crate::{
    ConcreteAeroBenignControlSession, ConcreteFalconBenignControlSession,
    ConcreteSessionStepResultDto, DeviceDetectionResolution, IdentityConfidence,
    ProtocolFamilyState,
};
pub use cutout_core::VehicleKind;
use cutout_core::{VehicleClassification, VehicleClassificationRequirement};

/// Original protocol outputs retained until shared state owners consume their evidence.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeviceSessionStep {
    /// Ordered domain outputs, including measured settings readbacks.
    pub outputs: Vec<SessionOutput>,
    /// First refusal from the protocol or unsupported command capability.
    pub error: Option<ControlRefusal>,
    /// Retained BMS observations after applying this step.
    pub bms_observation_summary: cutout_core::BmsObservationSummary,
    /// Retained BMS temperatures after applying this step.
    pub bms_temperature_summary: cutout_core::BmsTemperatureSummary,
    /// Retained BMS currents after applying this step.
    pub bms_current_summary: cutout_core::BmsCurrentSummary,
}

impl DeviceSessionStep {
    pub(crate) fn drain<S: ProtocolSession>(
        host: &mut HostSession<S>,
        input: &SessionInputDto,
        capabilities: Capabilities,
    ) -> Self {
        let outputs = host.drain_outputs();
        let error = outputs
            .iter()
            .find_map(|output| match output {
                SessionOutput::Event(DeviceEvent::ControlRefusal(refusal)) => Some(*refusal),
                _ => None,
            })
            .or_else(|| {
                let (SessionInputDto::Command(command)
                | SessionInputDto::CommandAt { command, .. }) = input
                else {
                    return None;
                };
                let command = DeviceCommand::from(*command);
                (!capabilities.supports_command_kind(command.kind())).then(|| ControlRefusal {
                    command: command.kind(),
                    safety_class: command.safety_class(),
                    reason: ControlRefusalReason::UnsupportedCommand,
                })
            });
        Self {
            outputs,
            error,
            bms_observation_summary: host.session_state().telemetry().bms.observation_summary(),
            bms_temperature_summary: host.session_state().telemetry().bms.temperature_summary(),
            bms_current_summary: host.session_state().telemetry().bms.current_summary(),
        }
    }
}

/// Verified protocol identity with independently optional model and vehicle kind.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DeviceSessionIdentity {
    /// Protocol established by validated binary evidence.
    pub protocol: ProtocolFamily,
    /// Physical vehicle category established independently from generic UART.
    pub classification: VehicleClassification,
    /// Rust-owned admission to a physical vehicle presentation.
    pub classification_requirement: VehicleClassificationRequirement,
    /// Application discovery for VESC, independent from physical type and exact model.
    pub vesc_application: Option<crate::VescApplicationDiscovery>,
    /// Native query progress and failure evidence, independent from application identity.
    pub vesc_application_query: Option<crate::VescApplicationQueryState>,
    /// Exact registry identity, never a closest-family substitute.
    pub model: Option<&'static ModelRegistryEntry>,
}

impl DeviceSessionIdentity {
    /// Physical type, derived from the classification and its retained provenance.
    #[must_use]
    pub const fn vehicle_kind(self) -> VehicleKind {
        self.classification.kind()
    }
}

fn append_vesc_startup_reads(
    session: &mut VescSettingsSession,
    monotonic_ms: cutout_core::MonotonicMillisDto,
    step: &mut DeviceSessionStep,
) {
    let firmware = session.ingest_typed(&SessionInputDto::CommandAt {
        command: cutout_core::DeviceCommandDto::RequestFirmwareInfo,
        monotonic_ms,
    });
    step.outputs.extend(firmware.outputs);
    step.error = step.error.or(firmware.error);
    let startup = session.ingest_typed(&SessionInputDto::CommandAt {
        command: cutout_core::DeviceCommandDto::RequestTelemetry,
        monotonic_ms,
    });
    step.outputs.extend(startup.outputs);
    step.error = step.error.or(startup.error);
}

/// Startup reads a silent VESC needs before verification.
///
/// The writes match a verified VESC session's link-up. Detection transmits
/// them and leaves capture link-up to the verified session.
#[must_use]
pub fn vesc_identification_requests(
    monotonic_ms: cutout_core::MonotonicMillisDto,
    max_write_len: Option<cutout_core::TransportWriteLimitDto>,
) -> DeviceSessionStep {
    let mut session = VescSettingsSession::new(None);
    let mut step = session.ingest_typed(&SessionInputDto::LinkUp {
        monotonic_ms,
        max_write_len,
    });
    append_vesc_startup_reads(&mut session, monotonic_ms, &mut step);
    let mut fw_version = arrayvec::ArrayVec::<u8, { crate::VESC_MAX_FRAME_LEN }>::new();
    if crate::VescReadOnlyCodec::encode_request(
        crate::VescReadOnlyRequest::FirmwareVersion,
        &mut fw_version,
    )
    .is_ok()
        && let Ok(bytes) = cutout_core::WritePayload::try_from_slice(fw_version.as_slice())
    {
        step.outputs.push(SessionOutput::Transport(
            cutout_core::TransportAction::Write {
                channel: crate::VESC_WRITE_CHANNEL,
                bytes,
                mode: cutout_core::WriteMode::WithoutResponse,
            },
        ));
    }
    step
}

/// One protocol-owned mobile device session.
#[derive(Debug)]
pub struct DeviceSession {
    identity: DeviceSessionIdentity,
    engine: DeviceSessionEngine,
    user_classification: Option<VehicleClassification>,
}

#[derive(Debug)]
enum DeviceSessionEngine {
    Veteran(Box<ConcreteAeroBenignControlSession>),
    Begode(Box<ConcreteFalconBenignControlSession>),
    Vesc(Box<VescSettingsSession>),
    Backfire(Box<crate::backfire::BackfireSession>),
    ReadOnly(Box<crate::CatalogProtocolSession>),
}

impl DeviceSessionEngine {
    fn as_vesc(&self) -> Option<&VescSettingsSession> {
        match self {
            Self::Vesc(session) => Some(session),
            Self::Veteran(_) | Self::Begode(_) | Self::Backfire(_) | Self::ReadOnly(_) => None,
        }
    }

    fn as_vesc_mut(&mut self) -> Option<&mut VescSettingsSession> {
        match self {
            Self::Vesc(session) => Some(session),
            Self::Veteran(_) | Self::Begode(_) | Self::Backfire(_) | Self::ReadOnly(_) => None,
        }
    }

    fn as_veteran(&self) -> Option<&ConcreteAeroBenignControlSession> {
        match self {
            Self::Veteran(session) => Some(session),
            Self::Begode(_) | Self::Vesc(_) | Self::Backfire(_) | Self::ReadOnly(_) => None,
        }
    }
}

impl DeviceSession {
    /// Constructs a read-only [`DeviceSession`] backed by any registered [`crate::CatalogProtocolSession`].
    #[must_use]
    pub fn from_catalog_session(session: crate::CatalogProtocolSession) -> Self {
        let protocol = ProtocolFamily::Catalog(session.protocol_id());
        let vehicle_kind = session.vehicle_kind();
        Self {
            identity: DeviceSessionIdentity {
                protocol,
                classification: VehicleClassification::from_protocol(vehicle_kind),
                classification_requirement: if vehicle_kind == VehicleKind::Unknown {
                    VehicleClassificationRequirement::UserSelectionRequired
                } else {
                    VehicleClassificationRequirement::Resolved
                },
                vesc_application: None,
                vesc_application_query: None,
                model: None,
            },
            engine: DeviceSessionEngine::ReadOnly(Box::new(session)),
            user_classification: None,
        }
    }

    pub(crate) fn catalog_pack_energy(
        &self,
        series_cells: Option<u16>,
    ) -> Option<cutout_core::Energy> {
        if let DeviceSessionEngine::ReadOnly(session) = &self.engine {
            return session.identified_pack_energy(series_cells);
        }
        None
    }

    /// Returns the catalog protocol identifier when this session is backed by [`crate::CatalogProtocolSession`].
    #[must_use]
    pub fn catalog_protocol_id(&self) -> Option<crate::ProtocolId> {
        match &self.engine {
            DeviceSessionEngine::ReadOnly(session) => Some(session.protocol_id()),
            DeviceSessionEngine::Veteran(_)
            | DeviceSessionEngine::Begode(_)
            | DeviceSessionEngine::Vesc(_)
            | DeviceSessionEngine::Backfire(_) => None,
        }
    }

    /// Returns `true` when a catalog session lacks an inherent `VehicleKind` and allows user classification.
    #[must_use]
    pub(crate) fn is_catalog_vehicle_kind_configurable(&self) -> bool {
        match &self.engine {
            DeviceSessionEngine::ReadOnly(session) => {
                session.vehicle_kind() == VehicleKind::Unknown
            }
            DeviceSessionEngine::Veteran(_)
            | DeviceSessionEngine::Begode(_)
            | DeviceSessionEngine::Vesc(_)
            | DeviceSessionEngine::Backfire(_) => false,
        }
    }

    pub(crate) fn phone_drive_step(&self) -> Option<DeviceSessionStep> {
        self.engine.as_vesc().map(VescSettingsSession::current_step)
    }

    pub(crate) fn configure_user_drivetrain(&mut self, value: cutout_core::VescDrivetrain) {
        if let Some(session) = self.engine.as_vesc_mut() {
            session.configure_user_drivetrain(value);
        }
    }
    pub(crate) fn application_query_deadline(&self) -> Option<MonotonicTimestamp> {
        self.engine
            .as_vesc()
            .and_then(VescSettingsSession::application_query_deadline)
    }
    pub(crate) fn advance_application_query_deadlines(&mut self, at: MonotonicTimestamp) {
        if let Some(session) = self.engine.as_vesc_mut() {
            session.advance_application_query_deadlines(at);
        }
    }
    pub(crate) fn application_query_is_current(
        &self,
        id: cutout_core::ApplicationQueryId,
        at: MonotonicTimestamp,
    ) -> bool {
        self.engine
            .as_vesc()
            .is_some_and(|session| session.application_query_is_current(id, at))
    }
    pub(crate) fn record_application_query_transport(
        &mut self,
        id: cutout_core::ApplicationQueryId,
        index: u16,
        count: u16,
        status: cutout_core::ApplicationQueryTransportStatus,
        at: MonotonicTimestamp,
    ) -> bool {
        self.engine.as_vesc_mut().is_some_and(|session| {
            session.record_application_query_transport(id, index, count, status, at)
        })
    }

    pub(crate) fn take_failed_setting_operation(&mut self) -> Option<u64> {
        self.engine
            .as_vesc_mut()
            .and_then(VescSettingsSession::take_failed_setting_operation)
    }
    pub(crate) fn record_setting_transport(
        &mut self,
        operation_id: u64,
        status: cutout_core::SettingTransportStatus,
        at: cutout_core::MonotonicTimestamp,
    ) {
        if let Some(session) = self.engine.as_vesc_mut() {
            session.record_setting_transport(operation_id, status, at);
        }
    }
    pub(crate) fn setting_read_transport_is_current(
        &self,
        operation_id: u64,
        at: cutout_core::MonotonicTimestamp,
    ) -> bool {
        self.engine
            .as_vesc()
            .is_some_and(|session| session.setting_read_transport_is_current(operation_id, at))
    }
    pub(crate) fn record_setting_read_transport(
        &mut self,
        operation_id: u64,
        status: cutout_core::SettingTransportStatus,
        at: cutout_core::MonotonicTimestamp,
    ) -> bool {
        self.engine
            .as_vesc_mut()
            .is_some_and(|session| session.record_setting_read_transport(operation_id, status, at))
    }
    pub(crate) fn setting_mutation_submitted_at(
        &self,
        operation_id: u64,
    ) -> Option<cutout_core::MonotonicTimestamp> {
        self.engine
            .as_vesc()
            .and_then(|session| session.setting_mutation_submitted_at(operation_id))
    }
    pub(crate) fn next_tick_at(&self) -> Option<cutout_core::MonotonicTimestamp> {
        match &self.engine {
            DeviceSessionEngine::Veteran(session) => session.next_tick_at(),
            DeviceSessionEngine::Begode(session) => session.next_tick_at(),
            DeviceSessionEngine::Vesc(session) => session.next_tick_at(),
            DeviceSessionEngine::Backfire(_) => None,
            DeviceSessionEngine::ReadOnly(session) => session.next_tick_at(),
        }
    }

    pub(crate) fn setting_authorization_expires_at(
        &self,
        authorization: crate::session::SettingWriteAuthorization,
    ) -> Option<cutout_core::MonotonicTimestamp> {
        match &self.engine {
            DeviceSessionEngine::Veteran(session) => {
                Some(session.setting_authorization_expires_at(authorization))
            }
            DeviceSessionEngine::Begode(session) => {
                Some(session.setting_authorization_expires_at(authorization))
            }
            DeviceSessionEngine::Vesc(session) => {
                session.setting_authorization_expires_at(authorization)
            }
            DeviceSessionEngine::Backfire(_) | DeviceSessionEngine::ReadOnly(_) => None,
        }
    }

    pub(crate) fn notification_buffer_state(&self) -> crate::NotificationBufferState {
        match &self.engine {
            DeviceSessionEngine::Veteran(session) => session.notification_buffer_state(),
            DeviceSessionEngine::ReadOnly(session) => session.notification_buffer_state(),
            DeviceSessionEngine::Begode(_)
            | DeviceSessionEngine::Vesc(_)
            | DeviceSessionEngine::Backfire(_) => crate::NotificationBufferState::Unknown,
        }
    }

    /// Latest validated raw settings pages exposed without client protocol parsing.
    #[must_use]
    pub fn raw_settings_pages(&self) -> &[crate::RawSettingsPage] {
        self.engine
            .as_veteran()
            .map_or(&[], ConcreteAeroBenignControlSession::raw_settings_pages)
    }

    /// Constructs only from validated protocol evidence retained by the detector.
    #[must_use]
    pub fn from_detection(resolution: &DeviceDetectionResolution) -> Option<Self> {
        Self::from_detection_with_vesc_profile(resolution, None)
    }

    pub(crate) fn from_detection_with_vesc_profile(
        resolution: &DeviceDetectionResolution,
        vesc_board_profile: Option<crate::VescBoardProfile>,
    ) -> Option<Self> {
        let (protocol, vehicle_kind, engine) = match resolution.protocol {
            ProtocolFamilyState::Unknown | ProtocolFamilyState::Conflict => return None,
            ProtocolFamilyState::VeteranLeaperkimNosfet => (
                ProtocolFamily::VeteranLeaperkimNosfet,
                VehicleKind::ElectricUnicycle,
                DeviceSessionEngine::Veteran(Box::default()),
            ),
            ProtocolFamilyState::BegodeGotway => (
                ProtocolFamily::BegodeGotway,
                VehicleKind::ElectricUnicycle,
                DeviceSessionEngine::Begode(Box::default()),
            ),
            ProtocolFamilyState::Vesc => (
                ProtocolFamily::Vesc,
                VehicleKind::Unknown,
                DeviceSessionEngine::Vesc(Box::new(VescSettingsSession::new(vesc_board_profile))),
            ),
            ProtocolFamilyState::Backfire => (
                ProtocolFamily::Backfire,
                VehicleKind::Eskate,
                DeviceSessionEngine::Backfire(Box::new(crate::backfire::BackfireSession::new())),
            ),
            ProtocolFamilyState::Catalog(id) => {
                let session = crate::CatalogProtocolSession::by_id(id.as_str())?;
                let vehicle_kind = session.vehicle_kind();
                (
                    ProtocolFamily::Catalog(id),
                    vehicle_kind,
                    DeviceSessionEngine::ReadOnly(Box::new(session)),
                )
            }
        };
        let model = resolution.staged.model.filter(|model| {
            resolution.staged.confidence == IdentityConfidence::Model
                && model.protocol_family == protocol
        });
        let is_read_only_catalog = match &engine {
            DeviceSessionEngine::ReadOnly(_) => true,
            DeviceSessionEngine::Veteran(_)
            | DeviceSessionEngine::Begode(_)
            | DeviceSessionEngine::Vesc(_)
            | DeviceSessionEngine::Backfire(_) => false,
        };
        Some(Self {
            identity: DeviceSessionIdentity {
                protocol,
                classification: VehicleClassification::from_protocol(vehicle_kind),
                classification_requirement: if vehicle_kind != VehicleKind::Unknown {
                    VehicleClassificationRequirement::Resolved
                } else if is_read_only_catalog {
                    VehicleClassificationRequirement::UserSelectionRequired
                } else {
                    VehicleClassificationRequirement::Pending
                },
                vesc_application: None,
                vesc_application_query: None,
                model,
            },
            engine,
            user_classification: None,
        })
    }

    /// Returns protocol, model and kind without inventing missing identity.
    #[must_use]
    pub fn identity(&self) -> DeviceSessionIdentity {
        let mut identity = self.identity;
        if let DeviceSessionEngine::Vesc(session) = &self.engine {
            let application = session.application_discovery();
            identity.vesc_application = Some(application);
            identity.vesc_application_query = Some(session.application_query_state());
            let (classification, requirement) = match application {
                crate::VescApplicationDiscovery::Pending => (
                    VehicleClassification::UNKNOWN,
                    VehicleClassificationRequirement::Pending,
                ),
                crate::VescApplicationDiscovery::Refloat
                | crate::VescApplicationDiscovery::Float => (
                    VehicleClassification::from_protocol(VehicleKind::Onewheel),
                    VehicleClassificationRequirement::Resolved,
                ),
                crate::VescApplicationDiscovery::Absent => match self.user_classification {
                    Some(classification) => {
                        (classification, VehicleClassificationRequirement::Resolved)
                    }
                    None => (
                        VehicleClassification::UNKNOWN,
                        VehicleClassificationRequirement::UserSelectionRequired,
                    ),
                },
            };
            identity.classification = classification;
            identity.classification_requirement = requirement;
        }
        identity
    }

    /// Attaches a saved user choice without changing protocol, model or command capabilities.
    pub(crate) fn configure_vehicle_kind(&mut self, kind: VehicleKind) -> bool {
        let Some(classification) = VehicleClassification::user_provided(kind) else {
            return false;
        };
        match &self.engine {
            DeviceSessionEngine::Vesc(_) => {
                self.user_classification = Some(classification);
                true
            }
            DeviceSessionEngine::ReadOnly(session)
                if session.vehicle_kind() == VehicleKind::Unknown =>
            {
                self.user_classification = Some(classification);
                self.identity.classification = classification;
                self.identity.classification_requirement =
                    VehicleClassificationRequirement::Resolved;
                true
            }
            DeviceSessionEngine::Veteran(_)
            | DeviceSessionEngine::Begode(_)
            | DeviceSessionEngine::Backfire(_)
            | DeviceSessionEngine::ReadOnly(_) => false,
        }
    }

    /// Selects semantic settings only for an exactly identified supported model.
    #[must_use]
    pub fn control_profile(&self) -> crate::DeviceControlProfile {
        match (&self.engine, self.identity.model) {
            (DeviceSessionEngine::Vesc(session), _) => session.control_profile(),
            (DeviceSessionEngine::Veteran(_), Some(model))
                if model == &crate::NOSFET_AERO_REGISTRY_ENTRY =>
            {
                crate::aero_control_profile()
            }
            (DeviceSessionEngine::Begode(_), Some(model))
                if model == &crate::BEGODE_FALCON_REGISTRY_ENTRY =>
            {
                crate::falcon_control_profile()
            }
            _ => crate::DeviceControlProfile::default(),
        }
    }

    /// Drives a typed input through the selected existing protocol implementation.
    #[must_use]
    pub fn ingest_checked(&mut self, input: &SessionInputDto) -> ConcreteSessionStepResultDto {
        self.ingest_typed(input).into()
    }

    /// Preserves measured domain outputs for the shared device state owner.
    #[must_use]
    pub fn ingest_typed(&mut self, input: &SessionInputDto) -> DeviceSessionStep {
        if self.identity.model.is_none()
            && let SessionInputDto::Command(command) | SessionInputDto::CommandAt { command, .. } =
                input
            && self.control_profile().descriptors(false).is_empty()
        {
            let command = DeviceCommand::from(*command);
            if command.safety_class() != SafetyClass::ReadOnly {
                let refusal = ControlRefusal {
                    command: command.kind(),
                    safety_class: command.safety_class(),
                    reason: ControlRefusalReason::UnsupportedCommand,
                };
                return DeviceSessionStep {
                    outputs: vec![SessionOutput::Event(DeviceEvent::ControlRefusal(refusal))],
                    error: Some(refusal),
                    bms_observation_summary: cutout_core::BmsObservationSummary::default(),
                    bms_temperature_summary: cutout_core::BmsTemperatureSummary::default(),
                    bms_current_summary: cutout_core::BmsCurrentSummary::default(),
                };
            }
        }
        match &mut self.engine {
            DeviceSessionEngine::Veteran(session) => session.ingest_typed(input),
            DeviceSessionEngine::Begode(session) => session.ingest_typed(input),
            DeviceSessionEngine::Vesc(session) => {
                let mut step = session.ingest_typed(input);
                if let SessionInputDto::LinkUp { monotonic_ms, .. } = input {
                    append_vesc_startup_reads(session, *monotonic_ms, &mut step);
                }
                step
            }
            DeviceSessionEngine::Backfire(session) => session.ingest_typed(input),
            DeviceSessionEngine::ReadOnly(session) => session.ingest_typed(input),
        }
    }

    /// Projects normalized telemetry without exposing the protocol implementation.
    #[must_use]
    pub fn current_snapshot(&self) -> TelemetrySnapshotDto {
        match &self.engine {
            DeviceSessionEngine::Veteran(session) => session.current_snapshot(),
            DeviceSessionEngine::Begode(session) => session.current_snapshot(),
            DeviceSessionEngine::Vesc(session) => {
                let mut snapshot = session.current_snapshot();
                // Filter at the shared session boundary before Ride, recording and
                // phone alarms consume a controller's generic telemetry.
                if !cutout_core::ride_supports_footpad(self.identity().vehicle_kind()) {
                    snapshot.footpad = None;
                    snapshot.footpad_contact_observed_at_ms = None;
                    snapshot.footpad_adc1_observed_at_ms = None;
                    snapshot.footpad_adc2_observed_at_ms = None;
                    if matches!(
                        snapshot.ride_stop_reason,
                        Some(
                            cutout_core::RideStopReasonDto::SwitchHalf
                                | cutout_core::RideStopReasonDto::SwitchFull
                        )
                    ) {
                        snapshot.ride_stop_reason = None;
                    }
                }
                snapshot
            }
            DeviceSessionEngine::Backfire(session) => session.current_snapshot(),
            DeviceSessionEngine::ReadOnly(session) => session.current_snapshot(),
        }
    }

    pub(crate) fn vesc_motor_configuration(&self) -> Option<crate::VescMotorConfiguration> {
        match &self.engine {
            DeviceSessionEngine::Vesc(session) => session.motor_configuration(),
            DeviceSessionEngine::Veteran(_)
            | DeviceSessionEngine::Begode(_)
            | DeviceSessionEngine::Backfire(_)
            | DeviceSessionEngine::ReadOnly(_) => None,
        }
    }

    pub(crate) fn set_vesc_motor_config_polling_paused(&mut self, paused: bool) {
        if let DeviceSessionEngine::Vesc(session) = &mut self.engine {
            session.set_motor_config_polling_paused(paused);
        }
    }

    /// Returns parser diagnostics for the active protocol.
    #[must_use]
    pub fn diagnostics(&self) -> ParserDiagnosticsDto {
        match &self.engine {
            DeviceSessionEngine::Veteran(session) => session.diagnostics(),
            DeviceSessionEngine::Begode(session) => session.diagnostics(),
            DeviceSessionEngine::Vesc(session) => session.diagnostics(),
            DeviceSessionEngine::Backfire(session) => session.diagnostics(),
            DeviceSessionEngine::ReadOnly(session) => session.diagnostics(),
        }
    }

    /// Whether a full-configuration operation already owns the device's write slot.
    pub(crate) fn settings_busy(&self) -> bool {
        self.engine
            .as_vesc()
            .is_some_and(VescSettingsSession::settings_busy)
    }

    pub(crate) fn settings_read_requires_reconnect(
        &self,
        at: cutout_core::MonotonicTimestamp,
    ) -> bool {
        self.engine
            .as_vesc()
            .is_some_and(|session| session.settings_read_requires_reconnect(at))
    }

    /// Associates delayed settings stages with their original transport operation.
    pub(crate) fn bind_setting_operation(
        &mut self,
        id: cutout_core::TransportOperationId,
    ) -> (Option<crate::session::SettingWriteAuthorization>, usize) {
        match &mut self.engine {
            DeviceSessionEngine::Veteran(session) => session.bind_setting_operation(id),
            DeviceSessionEngine::Begode(session) => session.bind_setting_operation(id),
            DeviceSessionEngine::Vesc(session) => session.bind_setting_operation(id),
            DeviceSessionEngine::Backfire(_) | DeviceSessionEngine::ReadOnly(_) => (None, 0),
        }
    }

    pub(crate) fn setting_write_is_current(
        &self,
        authorization: crate::session::SettingWriteAuthorization,
        at: cutout_core::MonotonicTimestamp,
    ) -> bool {
        match &self.engine {
            DeviceSessionEngine::Veteran(session) => {
                session.setting_write_is_current(authorization, at)
            }
            DeviceSessionEngine::Begode(session) => {
                session.setting_write_is_current(authorization, at)
            }
            DeviceSessionEngine::Vesc(session) => {
                session.setting_write_is_current(authorization, at)
            }
            DeviceSessionEngine::Backfire(_) | DeviceSessionEngine::ReadOnly(_) => false,
        }
    }

    /// Arms the existing stationary policy only for an exactly identified model.
    pub fn arm_settings_writes(
        &mut self,
        state: RideOperatingStateDto,
        speed: Option<i32>,
        at_ms: u64,
    ) -> bool {
        if self.identity.model.is_none() && self.identity.protocol != ProtocolFamily::Vesc {
            return false;
        }
        match &mut self.engine {
            DeviceSessionEngine::Veteran(session) => {
                session.arm_settings_writes(state, speed, at_ms)
            }
            DeviceSessionEngine::Begode(session) => {
                session.arm_settings_writes(state, speed, at_ms)
            }
            DeviceSessionEngine::Vesc(session) => session.arm_settings_writes(state, speed, at_ms),
            DeviceSessionEngine::Backfire(_) | DeviceSessionEngine::ReadOnly(_) => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use cutout_core::{CutoutSessionState, SessionOutputDto};

    use crate::{DeviceDetectionEvent, DeviceDetectionSession};

    use super::*;

    #[test]
    fn banners_and_advertisements_never_construct_a_live_session() {
        let mut state = CutoutSessionState::default();
        let mut detector = DeviceDetectionSession::default();
        let _ = detector.observe(
            &mut state,
            DeviceDetectionEvent::Advertisement {
                name: Some(b"Falcon"),
            },
        );
        let resolution = detector.observe(
            &mut state,
            DeviceDetectionEvent::Notification {
                bytes: b"NAME=Falcon",
            },
        );
        assert!(DeviceSession::from_detection(&resolution).is_none());
    }

    #[test]
    fn validated_vesc_is_readable_without_inventing_board_or_model() {
        let mut state = CutoutSessionState::default();
        let mut detector = DeviceDetectionSession::default();
        let frame = [
            2, 20, 157, 7, 1, 2, 97, 98, 99, 49, 50, 51, 0, 117, 115, 101, 114, 104, 97, 115, 104,
            0, 38, 208, 3,
        ];
        let resolution = detector.observe(
            &mut state,
            DeviceDetectionEvent::Notification { bytes: &frame },
        );
        let session =
            DeviceSession::from_detection(&resolution).expect("validated VESC is supported");
        assert_eq!(session.identity().protocol, ProtocolFamily::Vesc);
        assert_eq!(session.identity().vehicle_kind(), VehicleKind::Unknown);
        assert_eq!(session.identity().model, None);
        assert_eq!(session.control_profile().descriptors(true).len(), 0);
    }

    #[test]
    fn unknown_veteran_model_keeps_read_only_protocol_without_model_writes() {
        let mut state = CutoutSessionState::default();
        let mut detector = DeviceDetectionSession::default();
        let mut frame = [0_u8; 42];
        frame[..4].copy_from_slice(&[0xdc, 0x5a, 0x5c, 38]);
        frame[28..30].copy_from_slice(&60_000_u16.to_be_bytes());
        let resolution = detector.observe(
            &mut state,
            DeviceDetectionEvent::Notification { bytes: &frame },
        );
        let mut session =
            DeviceSession::from_detection(&resolution).expect("validated family remains readable");
        assert_eq!(session.identity().model, None);
        let result = session.ingest_checked(&SessionInputDto::Command(
            cutout_core::DeviceCommandDto::InvokeAction(cutout_core::DeviceActionRequestDto {
                id: cutout_core::DeviceActionIdDto::ResetTripMeter,
                step: cutout_core::DeviceActionStepDto::Invoke,
            }),
        ));
        assert!(result.error.is_some());
        assert!(
            result
                .outputs
                .iter()
                .all(|output| !matches!(output, SessionOutputDto::Transport(_)))
        );
        assert!(!session.arm_settings_writes(RideOperatingStateDto::Parked, Some(0), 1));
        assert_eq!(session.control_profile().descriptors(true).len(), 0);
    }

    #[test]
    fn exact_veteran_model_identity_is_retained_by_generic_session() {
        let mut state = CutoutSessionState::default();
        let mut detector = DeviceDetectionSession::default();
        let mut frame = [0_u8; 42];
        frame[..4].copy_from_slice(&[0xdc, 0x5a, 0x5c, 38]);
        frame[28..30].copy_from_slice(&43_000_u16.to_be_bytes());
        let resolution = detector.observe(
            &mut state,
            DeviceDetectionEvent::Notification { bytes: &frame },
        );
        let session = DeviceSession::from_detection(&resolution).expect("exact model is supported");
        assert_eq!(
            session.identity().model,
            Some(&crate::NOSFET_AERO_REGISTRY_ENTRY)
        );
        assert_eq!(
            session.identity().vehicle_kind(),
            VehicleKind::ElectricUnicycle
        );
        assert!(
            session
                .control_profile()
                .descriptors(false)
                .iter()
                .any(|descriptor| descriptor.id == cutout_core::SettingId::PwmTiltback)
        );
    }

    #[test]
    fn typed_session_retains_reported_settings_evidence_before_dto_conversion() {
        let mut state = CutoutSessionState::default();
        let mut detector = DeviceDetectionSession::default();
        let mut frame = vec![0_u8; 42];
        frame[..4].copy_from_slice(&[0xdc, 0x5a, 0x5c, 38]);
        frame[28..30].copy_from_slice(&43_000_u16.to_be_bytes());
        let resolution = detector.observe(
            &mut state,
            DeviceDetectionEvent::Notification { bytes: &frame },
        );
        let mut session = DeviceSession::from_detection(&resolution).unwrap();
        let _ = session.ingest_typed(&SessionInputDto::LinkUp {
            monotonic_ms: cutout_core::MonotonicMillisDto { milliseconds: 0 },
            max_write_len: None,
        });
        let _ = session.ingest_typed(&SessionInputDto::Notification {
            service: None,
            channel: crate::VETERAN_DATA_CHANNEL.as_bytes(),
            bytes: frame,
            monotonic_ms: cutout_core::MonotonicMillisDto { milliseconds: 1 },
        });
        let mut settings = vec![0x80; 58];
        settings[..4].copy_from_slice(&[0xdc, 0x5a, 0x5c, 54]);
        settings[28..30].copy_from_slice(&43_000_u16.to_be_bytes());
        settings[46] = 8;
        settings[53] = 20;
        let checksum = crc32fast::hash(&settings[..54]);
        settings[54..].copy_from_slice(&checksum.to_be_bytes());
        let step = session.ingest_typed(&SessionInputDto::Notification {
            service: None,
            channel: crate::VETERAN_DATA_CHANNEL.as_bytes(),
            bytes: settings,
            monotonic_ms: cutout_core::MonotonicMillisDto { milliseconds: 2 },
        });
        let entry = step
            .outputs
            .iter()
            .find_map(|output| {
                let SessionOutput::Event(DeviceEvent::ReadOnlyResponse(response)) = output else {
                    return None;
                };
                let cutout_core::ReadOnlyResponse::Settings(readback) = response else {
                    return None;
                };
                readback
                    .entries()
                    .into_iter()
                    .flatten()
                    .find(|entry| entry.field.id == crate::AERO_FIELD_PWM_PERCENT)
            })
            .expect("original measured PWM setting is retained");
        assert_eq!(entry.field.value, 20);
        assert_eq!(entry.source, cutout_core::ValueSource::Reported);
        assert_eq!(entry.quality, cutout_core::ValueQuality::Known);
        assert_eq!(
            entry.verification,
            cutout_core::VerificationStatus::SourceVerified
        );
    }

    #[test]
    fn silent_vesc_identification_requests_match_verified_link_up() {
        let monotonic_ms = cutout_core::MonotonicMillisDto { milliseconds: 1 };
        let max_write_len = Some(cutout_core::TransportWriteLimitDto { bytes: 20 });
        let identification = vesc_identification_requests(monotonic_ms, max_write_len);
        let mut state = CutoutSessionState::default();
        let mut detector = DeviceDetectionSession::default();
        let frame = [
            2, 20, 157, 7, 1, 2, 97, 98, 99, 49, 50, 51, 0, 117, 115, 101, 114, 104, 97, 115, 104,
            0, 38, 208, 3,
        ];
        let resolution = detector.observe(
            &mut state,
            DeviceDetectionEvent::Notification { bytes: &frame },
        );
        let mut session =
            DeviceSession::from_detection(&resolution).expect("validated VESC is supported");
        let verified = session.ingest_typed(&SessionInputDto::LinkUp {
            monotonic_ms,
            max_write_len,
        });
        let mut expected = write_payloads(&verified);
        expected.push(vec![2, 1, 0, 0, 0, 3]);
        assert_eq!(write_payloads(&identification), expected);
        assert_eq!(
            write_payloads(&identification),
            vec![
                vec![2, 1, 157, 82, 20, 3],
                vec![2, 5, 36, 101, 0, 2, 0, 2, 71, 3],
                vec![2, 1, 4, 64, 132, 3],
                vec![2, 1, 0, 0, 0, 3],
            ]
        );
    }

    fn write_payloads(step: &DeviceSessionStep) -> Vec<Vec<u8>> {
        step.outputs
            .iter()
            .filter_map(|output| match output {
                SessionOutput::Transport(cutout_core::TransportAction::Write { bytes, .. }) => {
                    Some(bytes.as_slice().to_vec())
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn device_session_hosts_catalog_read_only_protocols_without_brand_match_arms() {
        let catalog_session =
            crate::CatalogProtocolSession::by_id("zydtech-epf1").expect("zydtech catalog entry");
        let mut session = DeviceSession::from_catalog_session(catalog_session);
        assert_eq!(
            session.identity().protocol,
            ProtocolFamily::Catalog(crate::ProtocolId::ZYDTECH_EPF1)
        );
        assert_eq!(
            session.catalog_protocol_id(),
            Some(crate::ProtocolId::ZYDTECH_EPF1)
        );
        assert_eq!(session.identity().vehicle_kind(), VehicleKind::Scooter);
        assert_eq!(
            session.notification_buffer_state(),
            crate::NotificationBufferState::Empty
        );

        let link = session.ingest_typed(&SessionInputDto::LinkUp {
            monotonic_ms: cutout_core::MonotonicMillisDto { milliseconds: 10 },
            max_write_len: None,
        });
        assert!(
            link.outputs
                .iter()
                .any(|item| matches!(item, SessionOutput::Event(DeviceEvent::LinkUp(_))))
        );

        let golden: [u8; 25] = [
            0xaf, 0x00, 0x19, 0x01, 0x02, 0x30, 0x00, 0x00, 0x00, 0x00, 0x01, 0x70, 0x00, 0x00,
            0x18, 0x00, 0x01, 0x10, 0x00, 0x01, 0x10, 0x0c, 0x02, 0x06, 0x0c,
        ];
        let step = session.ingest_typed(&SessionInputDto::Notification {
            channel: crate::protocols::zydtech::ZYDTECH_NOTIFY_CHANNEL.as_bytes(),
            service: Some(crate::protocols::zydtech::ZYDTECH_SERVICE_CHANNEL.as_bytes()),
            bytes: golden.to_vec(),
            monotonic_ms: cutout_core::MonotonicMillisDto { milliseconds: 20 },
        });
        assert_eq!(step.error, None);
        assert_eq!(
            session.current_snapshot().voltage.map(|v| v.value),
            Some(36_800)
        );
        assert!(!session.arm_settings_writes(RideOperatingStateDto::Parked, Some(0), 25));
    }
}
