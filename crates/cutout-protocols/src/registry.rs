#![allow(unreachable_pub)]

use core::fmt;

use cutout_core::{
    GattChannel, ModelCatalogEntry, ModelRegistryEntry, ModelRuntimeRegistration, ParserKey,
    ProtocolSession, SessionInput, SessionKey, SessionOutput,
};

use crate::{
    BegodeFalconModel, BegodeNotificationDecoder, BegodePackVoltageProfile, BenignControlSession,
    NosfetAeroModel,
};

mod begode_falcon;
mod nosfet_aero;

/// Parser registration key for Veteran/LeaperKim/NOSFET notifications.
pub const VETERAN_PARSER_KEY: ParserKey = ParserKey::new("veteran");

/// Parser registration key for Begode/Gotway notifications.
pub const BEGODE_PARSER_KEY: ParserKey = ParserKey::new("begode");

/// Session registration key for the NOSFET Aero read-only session.
pub const NOSFET_AERO_SESSION_KEY: SessionKey = SessionKey::new("nosfet-aero-read-only");

/// Session registration key for the Begode Falcon read-only session.
pub const BEGODE_FALCON_SESSION_KEY: SessionKey = SessionKey::new("begode-falcon-read-only");

#[allow(unused_imports)]
pub use begode_falcon::BEGODE_FALCON_REGISTRY_ENTRY;
#[allow(unused_imports)]
pub use nosfet_aero::NOSFET_AERO_REGISTRY_ENTRY;

/// Structured source data for a statically registered model.
#[derive(Clone, Copy, Debug)]
pub struct RegisteredModelDefinition {
    /// Registry metadata shared by catalog and runtime registrations.
    pub registry: &'static ModelRegistryEntry,

    /// Parser registration key for the model.
    pub parser_key: ParserKey,

    /// Session registration key for the model.
    pub session_key: SessionKey,

    /// Notification data channel expected by the constructed session.
    pub data_channel: GattChannel,

    pub(crate) construct: fn() -> RegisteredProtocolSession,
}

impl RegisteredModelDefinition {
    /// Builds a structured model definition.
    #[must_use]
    pub const fn new(
        registry: &'static ModelRegistryEntry,
        parser_key: ParserKey,
        session_key: SessionKey,
        data_channel: GattChannel,
        construct: fn() -> RegisteredProtocolSession,
    ) -> Self {
        Self {
            registry,
            parser_key,
            session_key,
            data_channel,
            construct,
        }
    }

    /// Builds the catalog entry for this model definition.
    #[must_use]
    pub const fn catalog_entry(self) -> ModelCatalogEntry {
        ModelCatalogEntry::new(
            self.registry,
            ModelRuntimeRegistration::active(self.parser_key, self.session_key),
        )
    }

    /// Builds the session registration for this model definition.
    #[must_use]
    pub const fn session_registration(self) -> SessionRegistration {
        SessionRegistration {
            key: self.session_key,
            model: self.registry,
            data_channel: self.data_channel,
            construct: self.construct,
        }
    }
}

/// Session constructor registered for a model catalog entry.
#[derive(Clone, Copy, Debug)]
pub struct SessionRegistration {
    /// Stable registration key referenced by the model catalog.
    pub key: SessionKey,

    /// Registry entry this constructor supports.
    pub model: &'static ModelRegistryEntry,

    /// Notification data channel expected by the constructed session.
    pub data_channel: GattChannel,

    construct: fn() -> RegisteredProtocolSession,
}

impl SessionRegistration {
    /// Constructs the registered telemetry session with its allow-listed controls.
    #[must_use]
    pub fn construct(self) -> RegisteredProtocolSession {
        (self.construct)()
    }
}

include!(concat!(env!("OUT_DIR"), "/registry_models.rs"));

/// Sealed marker implemented only for read-only [`ProtocolSession`] types that cannot emit control writes.
mod sealed {
    pub trait Seal {}
}

/// Marker trait restricting [`RegisteredProtocolSession::ReadOnly`] to read-only session types.
pub trait ReadOnlyProtocolSession: ProtocolSession + sealed::Seal {}

impl<C: crate::protocols::ReadOnlyProtocolCodec> sealed::Seal for crate::GenericReadOnlySession<C> {}
impl<C: crate::protocols::ReadOnlyProtocolCodec> ReadOnlyProtocolSession
    for crate::GenericReadOnlySession<C>
{
}

impl<M: crate::ReadOnlyModelSpec> sealed::Seal for crate::ReadOnlySession<M> {}
impl<M: crate::ReadOnlyModelSpec> ReadOnlyProtocolSession for crate::ReadOnlySession<M> {}

#[cfg(feature = "capture-replay")]
impl sealed::Seal for crate::VescCaptureReplaySession {}
#[cfg(feature = "capture-replay")]
impl ReadOnlyProtocolSession for crate::VescCaptureReplaySession {}

impl sealed::Seal for crate::CatalogProtocolReactor {}
impl ReadOnlyProtocolSession for crate::CatalogProtocolReactor {}

/// Object-safe cloneable protocol session used by [`RegisteredProtocolSession::ReadOnly`].
pub trait CloneableProtocolSession: ReadOnlyProtocolSession + fmt::Debug + Send {
    /// Clones this session into a boxed trait object for replay branching.
    fn clone_box(&self) -> Box<dyn CloneableProtocolSession>;
}

impl<T> CloneableProtocolSession for T
where
    T: ReadOnlyProtocolSession + Clone + fmt::Debug + Send + 'static,
{
    fn clone_box(&self) -> Box<dyn CloneableProtocolSession> {
        Box::new(self.clone())
    }
}

/// Vehicle-agnostic registered protocol session sum type.
///
/// Specialized variants retain allocation-free allow-listed benign controls for
/// NOSFET Aero and Begode Falcon, while [`Self::ReadOnly`] hosts any registered
/// read-only [`ProtocolSession`] without adding per-protocol enum arms.
#[allow(clippy::large_enum_variant)]
#[derive(Debug)]
pub enum RegisteredProtocolSession {
    /// NOSFET Aero telemetry session with allow-listed benign controls.
    NosfetAero(BenignControlSession<NosfetAeroModel>),

    /// Begode Falcon telemetry session with allow-listed benign controls.
    BegodeFalcon(BenignControlSession<BegodeFalconModel>),

    /// Generic read-only protocol session backed by any cloneable [`ProtocolSession`].
    ReadOnly(Box<dyn CloneableProtocolSession>),
}

impl Clone for RegisteredProtocolSession {
    fn clone(&self) -> Self {
        match self {
            Self::NosfetAero(session) => Self::NosfetAero(session.clone()),
            Self::BegodeFalcon(session) => Self::BegodeFalcon(session.clone()),
            Self::ReadOnly(session) => Self::ReadOnly(session.clone_box()),
        }
    }
}

impl RegisteredProtocolSession {
    /// Wraps any cloneable read-only [`ProtocolSession`] (including [`crate::GenericReadOnlySession`]).
    #[must_use]
    pub fn read_only<S>(session: S) -> Self
    where
        S: ReadOnlyProtocolSession + Clone + fmt::Debug + Send + 'static,
    {
        Self::ReadOnly(Box::new(session))
    }
}

impl ProtocolSession for RegisteredProtocolSession {
    fn telemetry_retention(&self) -> cutout_core::SessionTelemetryRetention {
        match self {
            Self::NosfetAero(session) => session.telemetry_retention(),
            Self::BegodeFalcon(session) => session.telemetry_retention(),
            Self::ReadOnly(session) => session.telemetry_retention(),
        }
    }

    fn observe_host_time(&mut self, at: cutout_core::MonotonicTimestamp) {
        match self {
            Self::NosfetAero(session) => session.observe_host_time(at),
            Self::BegodeFalcon(session) => session.observe_host_time(at),
            Self::ReadOnly(session) => session.observe_host_time(at),
        }
    }

    fn application_query_is_current(
        &self,
        id: cutout_core::ApplicationQueryId,
        at: cutout_core::MonotonicTimestamp,
    ) -> bool {
        match self {
            Self::NosfetAero(session) => session.application_query_is_current(id, at),
            Self::BegodeFalcon(session) => session.application_query_is_current(id, at),
            Self::ReadOnly(session) => session.application_query_is_current(id, at),
        }
    }

    fn record_application_query_transport(
        &mut self,
        id: cutout_core::ApplicationQueryId,
        index: u16,
        count: u16,
        status: cutout_core::ApplicationQueryTransportStatus,
        at: cutout_core::MonotonicTimestamp,
    ) -> bool {
        match self {
            Self::NosfetAero(session) => {
                session.record_application_query_transport(id, index, count, status, at)
            }
            Self::BegodeFalcon(session) => {
                session.record_application_query_transport(id, index, count, status, at)
            }
            Self::ReadOnly(session) => {
                session.record_application_query_transport(id, index, count, status, at)
            }
        }
    }

    fn handle(&mut self, input: SessionInput<'_>, output: &mut Vec<SessionOutput>) {
        match self {
            Self::NosfetAero(session) => session.handle(input, output),
            Self::BegodeFalcon(session) => session.handle(input, output),
            Self::ReadOnly(session) => session.handle(input, output),
        }
    }
}

pub(super) fn nosfet_aero_session() -> RegisteredProtocolSession {
    RegisteredProtocolSession::NosfetAero(BenignControlSession::<NosfetAeroModel>::default())
}

pub(super) fn begode_falcon_session() -> RegisteredProtocolSession {
    RegisteredProtocolSession::BegodeFalcon(BenignControlSession::<BegodeFalconModel>::default())
}

/// Constructs a registered Begode Falcon telemetry session with explicit pack-voltage evidence.
#[must_use]
pub fn begode_falcon_session_with_voltage_profile(
    profile: BegodePackVoltageProfile,
) -> RegisteredProtocolSession {
    RegisteredProtocolSession::BegodeFalcon(
        BenignControlSession::<BegodeFalconModel>::with_decoder(
            BegodeNotificationDecoder::with_pack_voltage_profile(profile),
        ),
    )
}

/// Finds a session registration by typed key without allocating.
#[must_use]
pub fn find_session_registration(key: SessionKey) -> Option<&'static SessionRegistration> {
    SESSION_REGISTRATIONS
        .iter()
        .find(|registration| registration.key == key)
}

#[cfg(test)]
mod tests {
    use cutout_core::{
        CommandKind, CompleteModelAuthoring, DeviceCommand, GattFingerprint, GattRoles, LightState,
        ManufacturerKey, ModelAuthoring, ModelCatalog, ModelCatalogEntry, ModelKey,
        ModelRegistryEntry, ModelRuntimeRegistration, ParserKey, ProtocolFamily, ProtocolSession,
        RegistryValidationError, SessionInput, SessionKey, SessionOutput, TransportAction,
        VerificationStatus, Voltage,
    };

    use crate::{
        BEGODE_DATA_CHANNEL, BEGODE_FALCON_REGISTRY_ENTRY, BEGODE_FALCON_SESSION_KEY,
        BEGODE_SERVICE_CHANNEL, BegodeFalconModel, BegodePackVoltageProfile, MODEL_CATALOG,
        MODEL_REGISTRY, NOSFET_AERO_REGISTRY_ENTRY, NOSFET_AERO_SESSION_KEY, NosfetAeroModel,
        RegisteredModelSpec, RegisteredProtocolSession, VETERAN_DATA_CHANNEL, VETERAN_PARSER_KEY,
        VETERAN_SERVICE_CHANNEL, begode_falcon_target_voltage_profile, find_session_registration,
    };

    #[test]
    fn catalog_represents_aero_and_falcon_without_btle_model_code() {
        cutout_core::validate_registry_entries(&MODEL_REGISTRY)
            .expect("protocol registry entries are structurally valid");
        cutout_core::validate_model_catalog(&MODEL_CATALOG)
            .expect("protocol catalog entries have runtime registration tokens");

        let catalog = ModelCatalog::new(&MODEL_CATALOG);

        assert_eq!(
            catalog
                .find_model(ManufacturerKey::new("NOSFET"), ModelKey::new("NOSFET Aero"))
                .map(|entry| entry.registry.protocol_family),
            Some(ProtocolFamily::VeteranLeaperkimNosfet)
        );
        assert_eq!(
            catalog
                .find_model(ManufacturerKey::new("Begode"), ModelKey::new("Falcon"))
                .map(|entry| entry.registry.protocol_family),
            Some(ProtocolFamily::BegodeGotway)
        );
    }

    #[test]
    fn catalog_does_not_advertise_unproven_fault_history() {
        assert!(MODEL_CATALOG.iter().all(|entry| {
            !entry
                .registry
                .capabilities
                .supports_command_kind(CommandKind::RequestFaultHistory)
        }));
    }

    #[test]
    fn session_registration_constructs_model_sessions_by_typed_key() {
        let aero = find_session_registration(NOSFET_AERO_SESSION_KEY)
            .expect("Aero session registration exists");
        let falcon = find_session_registration(BEGODE_FALCON_SESSION_KEY)
            .expect("Falcon session registration exists");

        assert_eq!(aero.model.model, "NOSFET Aero");
        assert_eq!(aero.data_channel, VETERAN_DATA_CHANNEL);
        assert!(matches!(
            aero.construct(),
            RegisteredProtocolSession::NosfetAero(_)
        ));
        assert_eq!(falcon.model.model, "Falcon");
        assert_eq!(falcon.data_channel, BEGODE_DATA_CHANNEL);
        assert!(matches!(
            falcon.construct(),
            RegisteredProtocolSession::BegodeFalcon(_)
        ));
        assert!(find_session_registration(SessionKey::new("missing")).is_none());
    }

    #[test]
    fn registered_protocol_session_hosts_and_clones_generic_read_only_codecs() {
        let mut session = RegisteredProtocolSession::read_only(crate::GenericReadOnlySession::<
            crate::protocols::zydtech::ZydtechCodec,
        >::default());
        let golden: [u8; 25] = [
            0xaf, 0x00, 0x19, 0x01, 0x02, 0x30, 0x00, 0x00, 0x00, 0x00, 0x01, 0x70, 0x00, 0x00,
            0x18, 0x00, 0x01, 0x10, 0x00, 0x01, 0x10, 0x0c, 0x02, 0x06, 0x0c,
        ];
        let (head, tail) = golden.split_at(10);
        let mut out_a = Vec::new();
        let mut out_b = Vec::new();
        session.handle(
            SessionInput::Notification {
                channel: crate::protocols::zydtech::ZYDTECH_NOTIFY_CHANNEL,
                service: Some(crate::protocols::zydtech::ZYDTECH_SERVICE_CHANNEL),
                bytes: head,
                monotonic_ms: cutout_core::MonotonicTimestamp::new(10),
            },
            &mut out_a,
        );
        assert_eq!(out_a.len(), 0);
        let mut cloned = session.clone();
        let tail_input = SessionInput::Notification {
            channel: crate::protocols::zydtech::ZYDTECH_NOTIFY_CHANNEL,
            service: Some(crate::protocols::zydtech::ZYDTECH_SERVICE_CHANNEL),
            bytes: tail,
            monotonic_ms: cutout_core::MonotonicTimestamp::new(20),
        };
        session.handle(tail_input, &mut out_a);
        assert_eq!(out_a.len(), 1);
        assert!(matches!(
            out_a[0],
            SessionOutput::Event(cutout_core::DeviceEvent::Telemetry(_))
        ));

        cloned.handle(tail_input, &mut out_b);
        assert_eq!(out_b.len(), 1);
        assert!(matches!(
            out_b[0],
            SessionOutput::Event(cutout_core::DeviceEvent::Telemetry(_))
        ));
    }

    #[test]
    fn registered_falcon_session_schedules_source_backed_light_writes() {
        let mut falcon = find_session_registration(BEGODE_FALCON_SESSION_KEY)
            .expect("Falcon model session registration exists")
            .construct();
        let mut falcon_output = Vec::new();
        falcon.handle(
            SessionInput::Command(DeviceCommand::SetLights(LightState::Off)),
            &mut falcon_output,
        );
        assert!(falcon_output.iter().any(|item| matches!(
            item,
            SessionOutput::Transport(TransportAction::Write { bytes, .. })
                if bytes.as_slice() == b"E"
        )));
    }

    #[test]
    fn model_authoring_workflow_registers_fake_and_real_models() {
        const FAKE_PARSER_KEY: ParserKey = ParserKey::new("fake-parser");
        const FAKE_SESSION_KEY: SessionKey = SessionKey::new("fake-read-only");
        const FAKE_GATT: [GattFingerprint; 1] = [GattFingerprint {
            service: BEGODE_SERVICE_CHANNEL,
            characteristic: BEGODE_DATA_CHANNEL,
            roles: GattRoles::empty()
                .with_write_without_response()
                .with_notify(),
            verification: VerificationStatus::Inferred,
        }];
        static FAKE_MODEL: ModelRegistryEntry = ModelRegistryEntry {
            manufacturer: ManufacturerKey::new("FakeCo"),
            model: ModelKey::new("Fixture Wheel"),
            protocol_family: ProtocolFamily::BegodeGotway,
            advertised_name_hints: &["FixtureWheel"],
            wire_model_id: None,
            battery: None,
            bms: None,
            gatt: &FAKE_GATT,
            capabilities: cutout_core::Capabilities::from_supported_commands([
                CommandKind::RequestIdentity,
                CommandKind::RequestTelemetry,
            ]),
            verification: VerificationStatus::Inferred,
        };
        let catalog = [
            MODEL_CATALOG[0],
            MODEL_CATALOG[1],
            ModelCatalogEntry::new(
                &FAKE_MODEL,
                ModelRuntimeRegistration::active(FAKE_PARSER_KEY, FAKE_SESSION_KEY),
            ),
        ];
        let registry = [
            MODEL_CATALOG[0].registry,
            MODEL_CATALOG[1].registry,
            &FAKE_MODEL,
        ];

        assert_eq!(cutout_core::validate_registry_entries(&registry), Ok(()));
        assert_eq!(cutout_core::validate_model_catalog(&catalog), Ok(()));
        let catalog = ModelCatalog::new(&catalog);
        assert_eq!(
            catalog
                .find_model(
                    ManufacturerKey::new("FakeCo"),
                    ModelKey::new("Fixture Wheel")
                )
                .map(|entry| entry.registration.session),
            Some(Some(FAKE_SESSION_KEY))
        );
        assert_eq!(
            catalog
                .find_parser(FAKE_PARSER_KEY)
                .map(|entry| entry.registry.model),
            Some(ModelKey::new("Fixture Wheel"))
        );
        assert!(matches!(
            catalog.resolve_advertised_name("FixtureWheel BLE"),
            cutout_core::CatalogModelResolution::Matched(entry)
                if entry.registry.model == "Fixture Wheel"
        ));
        assert_eq!(
            catalog
                .find_model(ManufacturerKey::new("NOSFET"), ModelKey::new("NOSFET Aero"))
                .map(|entry| entry.registration.session),
            Some(Some(NOSFET_AERO_SESSION_KEY))
        );
    }

    #[test]
    fn typed_model_authoring_builds_catalog_without_raw_field_literals() {
        const FAKE_PARSER_KEY: ParserKey = ParserKey::new("typed-fake-parser");
        const FAKE_SESSION_KEY: SessionKey = SessionKey::new("typed-fake-read-only");
        const FAKE_GATT: [GattFingerprint; 1] = [GattFingerprint {
            service: BEGODE_SERVICE_CHANNEL,
            characteristic: BEGODE_DATA_CHANNEL,
            roles: GattRoles::empty()
                .with_write_without_response()
                .with_notify(),
            verification: VerificationStatus::Inferred,
        }];
        const FAKE_AUTHORING: CompleteModelAuthoring = ModelAuthoring::new()
            .manufacturer(ManufacturerKey::new("TypedFakeCo"))
            .model(ModelKey::new("Typed Fixture Wheel"))
            .family(cutout_core::FamilyKey::new(ProtocolFamily::BegodeGotway))
            .advertised_name_hints(&["TypedFixture"])
            .gatt(&FAKE_GATT)
            .capabilities(cutout_core::Capabilities::from_supported_commands([
                CommandKind::RequestIdentity,
                CommandKind::RequestTelemetry,
            ]))
            .verification(VerificationStatus::Inferred)
            .active_runtime(FAKE_PARSER_KEY, FAKE_SESSION_KEY);
        static FAKE_MODEL: ModelRegistryEntry = FAKE_AUTHORING.registry_entry();
        const FAKE_CATALOG_ENTRY: ModelCatalogEntry = FAKE_AUTHORING.catalog_entry(&FAKE_MODEL);
        let catalog = [MODEL_CATALOG[0], MODEL_CATALOG[1], FAKE_CATALOG_ENTRY];

        assert_eq!(cutout_core::validate_model_catalog(&catalog), Ok(()));
        assert_eq!(
            ModelCatalog::new(&catalog)
                .find_session(FAKE_SESSION_KEY)
                .map(|entry| entry.registry.model),
            Some(ModelKey::new("Typed Fixture Wheel"))
        );
    }

    #[test]
    fn model_authoring_validation_errors_name_missing_registration() {
        let missing_parser = ModelCatalogEntry::new(
            &NOSFET_AERO_REGISTRY_ENTRY,
            ModelRuntimeRegistration {
                parser: None,
                session: Some(NOSFET_AERO_SESSION_KEY),
            },
        );
        let missing_session = ModelCatalogEntry::new(
            &NOSFET_AERO_REGISTRY_ENTRY,
            ModelRuntimeRegistration {
                parser: Some(VETERAN_PARSER_KEY),
                session: None,
            },
        );

        assert_eq!(
            cutout_core::validate_model_catalog(&[missing_parser]),
            Err(RegistryValidationError::MissingParserRegistration { index: 0 })
        );
        assert_eq!(
            cutout_core::validate_model_catalog(&[missing_session]),
            Err(RegistryValidationError::MissingSessionRegistration { index: 0 })
        );
    }

    #[test]
    fn nosfet_aero_registry_entry_uses_veteran_family_gatt_fingerprint() {
        assert_eq!(
            NOSFET_AERO_REGISTRY_ENTRY,
            <NosfetAeroModel as RegisteredModelSpec>::REGISTRY_ENTRY
        );
        let [fingerprint] = NOSFET_AERO_REGISTRY_ENTRY.gatt else {
            panic!("Aero should have exactly one hardware-backed GATT fingerprint");
        };

        assert_eq!(fingerprint.service, VETERAN_SERVICE_CHANNEL);
        assert_eq!(fingerprint.characteristic, VETERAN_DATA_CHANNEL);
        assert!(fingerprint.roles.supports_read());
        assert!(fingerprint.roles.supports_write());
        assert!(fingerprint.roles.supports_write_without_response());
        assert!(fingerprint.roles.supports_notify());
        assert_eq!(
            fingerprint.verification,
            VerificationStatus::HardwareVerified
        );
    }

    #[test]
    fn nosfet_aero_registry_entry_does_not_advertise_unproven_fault_history() {
        let capabilities = NOSFET_AERO_REGISTRY_ENTRY.capabilities;

        assert!(capabilities.supports_command_kind(CommandKind::RequestIdentity));
        assert!(capabilities.supports_command_kind(CommandKind::RequestFirmwareInfo));
        assert!(capabilities.supports_command_kind(CommandKind::RequestTelemetry));
        assert!(capabilities.supports_command_kind(CommandKind::RequestBatteryInfo));
        assert!(capabilities.supports_command_kind(CommandKind::RequestSettings));
        assert!(!capabilities.supports_command_kind(CommandKind::SetLights));
        assert!(!capabilities.supports_command_kind(CommandKind::RequestFaultHistory));
    }

    #[test]
    fn begode_falcon_registry_entry_owns_source_verified_battery_configuration() {
        let battery = BEGODE_FALCON_REGISTRY_ENTRY.battery.as_ref().unwrap();
        assert_eq!(battery.series_cells, cutout_core::SeriesCount::new(24));
        assert_eq!(
            battery.voltage_range,
            Voltage::from_millivolts(72_000)..=Voltage::from_millivolts(100_800)
        );
        assert_eq!(battery.verification, VerificationStatus::SourceVerified);
        assert_eq!(BEGODE_FALCON_REGISTRY_ENTRY.bms, None);
        assert_eq!(
            BEGODE_FALCON_REGISTRY_ENTRY,
            <BegodeFalconModel as RegisteredModelSpec>::REGISTRY_ENTRY
        );
    }

    #[test]
    fn begode_falcon_100v_profile_remains_available_for_confirmed_variant() {
        let profile = begode_falcon_target_voltage_profile();

        assert_eq!(profile, BegodePackVoltageProfile::Begode100VFullCharge);
        assert_eq!(profile.series_cells(), cutout_core::SeriesCount::new(24));
        assert_eq!(
            profile.voltage_range(),
            Voltage::from_millivolts(72_000)..=Voltage::from_millivolts(100_800)
        );
        assert_eq!(profile.nominal_capacity(), None);
    }

    #[test]
    fn begode_falcon_registry_entry_uses_begode_family_gatt_fingerprint() {
        let [fingerprint] = BEGODE_FALCON_REGISTRY_ENTRY.gatt else {
            panic!("Falcon should have exactly one source-backed GATT fingerprint");
        };

        assert_eq!(fingerprint.service, BEGODE_SERVICE_CHANNEL);
        assert_eq!(fingerprint.characteristic, BEGODE_DATA_CHANNEL);
        assert!(fingerprint.roles.supports_write_without_response());
        assert!(fingerprint.roles.supports_notify());
        assert_eq!(fingerprint.verification, VerificationStatus::SourceVerified);
    }

    #[test]
    fn begode_falcon_registry_entry_keeps_model_hints_separate_from_family_evidence() {
        assert_eq!(
            BEGODE_FALCON_REGISTRY_ENTRY.protocol_family,
            ProtocolFamily::BegodeGotway
        );
        assert!(
            BEGODE_FALCON_REGISTRY_ENTRY
                .advertised_name_hints
                .contains(&"Falcon")
        );
        assert_eq!(BEGODE_FALCON_REGISTRY_ENTRY.wire_model_id, None);
        assert_eq!(
            BEGODE_FALCON_REGISTRY_ENTRY.verification,
            VerificationStatus::Inferred
        );
    }

    #[test]
    fn begode_falcon_registry_entry_exposes_reads_and_source_backed_controls() {
        let capabilities = BEGODE_FALCON_REGISTRY_ENTRY.capabilities;

        assert!(capabilities.supports_command_kind(CommandKind::RequestIdentity));
        assert!(capabilities.supports_command_kind(CommandKind::RequestFirmwareInfo));
        assert!(capabilities.supports_command_kind(CommandKind::RequestTelemetry));
        assert!(capabilities.supports_command_kind(CommandKind::RequestBatteryInfo));
        assert!(!capabilities.supports_command_kind(CommandKind::RequestDiagnostics));
        assert!(!capabilities.supports_command_kind(CommandKind::RequestFaultHistory));
        assert!(capabilities.supports_command_kind(CommandKind::SetLights));
    }

    #[test]
    fn begode_falcon_registry_entry_passes_core_validation() {
        cutout_core::validate_registry_entries(&[&BEGODE_FALCON_REGISTRY_ENTRY])
            .expect("Falcon registry entry is structurally valid");
    }
}
