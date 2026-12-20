#![cfg_attr(test, allow(clippy::disallowed_macros))]
#![forbid(unsafe_code)]
#![deny(rustdoc::broken_intra_doc_links)]
#![warn(missing_docs)]
#![cfg_attr(
    not(test),
    deny(clippy::expect_used, clippy::panic, clippy::unwrap_used)
)]
#![cfg_attr(not(test), deny(clippy::indexing_slicing))]
// Existing protocol adapters qualify imported core types to make the ownership
// boundary explicit; retain that readability without failing the warning gate.
#![allow(unused_qualifications)]

//! Protocol-family scaffolding for Cutout.

mod gatt;
pub use gatt::*;
mod backfire;
pub mod protocols;
pub use protocols::{
    CatalogProtocolReactor, CatalogProtocolSession, GenericReadOnlySession, PROTOCOL_DESCRIPTORS,
    ProtocolDescriptor, ProtocolEndpointRole, ProtocolId, ReadOnlyProtocolCodec, WireFrameError,
    current_from_positive_charge_ma, current_from_positive_discharge_ma, find_protocol_descriptor,
    protocols_by_role, protocols_for_notify_channel, protocols_for_service,
};
#[cfg(test)]
pub(crate) mod test_support;
pub use backfire::{
    BACKFIRE_SERVICE_CHANNEL, BACKFIRE_TELEMETRY_CHANNEL, BACKFIRE_WRITE_CHANNEL,
    capture_subscription_permitted, discovery_read_permitted, discovery_subscription_channels,
    passive_observation_channels, preferred_subscription_service, subscription_requires_notify,
};
#[cfg(feature = "capture-replay")]
mod vesc_capture_replay;
#[cfg(feature = "capture-replay")]
pub use vesc_capture_replay::*;
mod begode_frame;
pub use begode_frame::{
    BEGODE_FRAME_LEN, BegodeFrame, BegodeFrameError, BegodeFrameParseResult, BegodeFrameReassembler,
};
mod begode_bms;
pub use begode_bms::{
    BEGODE_BMS_CELL_VALUES_PER_PAGE, BegodeBmsCellPage, BegodeBmsPageError, BegodeBmsSummary,
};
mod begode_banner;
pub use begode_banner::{
    BegodeBanner, BegodeBannerParse, BegodeFirmwarePrefix, BegodeImuKind,
    classify_begode_ascii_banner, parse_begode_ascii_banner,
};
mod begode_charging;
mod begode_telemetry;
pub use begode_telemetry::{
    BEGODE_FALCON_TARGET_VOLTAGE_PROFILE, BEGODE_FIELD_ALERT_FLAGS, BEGODE_FIELD_BEEPER_VOLUME,
    BEGODE_FIELD_FIRMWARE_WORD, BEGODE_FIELD_LED_AND_LIGHT_MODE,
    BEGODE_FIELD_POWER_OFF_TIMER_MINUTES, BEGODE_FIELD_SETTINGS_BITS,
    BEGODE_FIELD_TILTBACK_SPEED_KMH, BegodeAlertFlags, BegodeCapacityEvidence,
    BegodeCapacitySelection, BegodeCellModel, BegodeExtraTelemetry, BegodeFalconBatteryVariant,
    BegodeFalconBatteryVariantSelection, BegodeLedMode, BegodeLightMode, BegodeLiveATelemetry,
    BegodeLiveBTelemetry, BegodePackEvidenceConsistency, BegodePackLayoutEvidence,
    BegodePackLayoutSelection, BegodePackVoltageProfile, BegodeSettingsBits,
    BegodeTelemetryContext, BegodeTelemetryError, BegodeUnitMode, BegodeVoltageEvidence,
    BegodeVoltageProfileSelection, begode_falcon_target_voltage_profile,
    estimate_begode_battery_level, select_begode_falcon_battery_variant,
    select_begode_pack_capacity_from_annotations, select_begode_pack_layout_from_annotations,
    select_begode_pack_voltage_profile, select_begode_pack_voltage_profile_from_annotations,
    validate_begode_pack_evidence,
};
mod bms_group_projection;
pub use bms_group_projection::{
    BmsGroupProjection, bms_groups_from_cell_voltages, bms_groups_from_observations,
};
mod battery_profile;
pub use battery_profile::{
    BatteryVoltagePoint, BatteryVoltageProfile, SAMSUNG_50S_CELL_POINTS, SAMSUNG_50S_PROFILE,
};
mod stock_pack_specs;
pub use stock_pack_specs::{
    BATTERY_CELL_REFERENCES, BatteryCellReference, BatterySpecSource, BatteryTopologyEvidence,
    PackVoltage, STOCK_PACK_VARIANTS, StockPackResolution, StockPackVariant, VoltageBasis,
    inmotion_v2_stock_pack_capacity_wh, resolve_stock_pack, resolve_stock_pack_chemistry,
    stock_pack_capacity_wh, stock_pack_capacity_wh_for_identity, stock_pack_variants_for_model,
    veteran_stock_pack_capacity_wh,
};
mod family;
pub use family::*;
mod ffi;
pub mod settings_wire;
pub use ffi::*;
mod device_session;
pub use device_session::*;
mod capture_evidence;
pub use capture_evidence::*;
mod raw_settings;
pub use raw_settings::{RawSettingsPage, RawSettingsPageKey, RawSettingsSnapshot};
mod device_connection;
pub use device_connection::*;
mod fixture;
pub use fixture::*;
mod identification;
pub use identification::{
    AdvertisedName, DeviceDetectionEvent, DeviceDetectionResolution, DeviceDetectionSession,
    FirmwareBanner, IdentificationProbePlan, IdentityBannerEvidence, IdentityConfidence,
    IdentityEvidence, ImuBanner, ModelBanner, ParsedModelBanner, PendingProbe, ProtocolFamilyState,
    ProtocolModelIdentity, ProtocolModelIdentityEvidence, StagedIdentityInput,
    StagedIdentityOutcome, StagedIdentityResolution, begode_probe_for_request_payload,
    closest_known_model, identify_known_model, identify_model, parse_model_banner,
};
mod melk_lighting;
pub use melk_lighting::{
    MELK_FRAME_LEN, MELK_NOTIFY_CHANNEL, MELK_SERVICE_CHANNEL, MELK_WRITE_CHANNEL,
    MelkGattEvidence, MelkLightingProfile, MelkPatternDescriptor, MelkWritePolicy,
};
mod novatek;
pub use novatek::{
    NOVATEK_MAX_MEDIA_RESPONSE_BYTES, NOVATEK_MAX_RESPONSE_BYTES,
    NOVATEK_VERIFIED_R3_PRO_FIRMWARE_PREFIX, NovatekCapabilityError, NovatekCommandId,
    NovatekCommandOutcome, NovatekCommandStatus, NovatekConfiguration, NovatekConfigurationError,
    NovatekFirmwareVersion, NovatekHttpOrigin, NovatekLiveViewLinks,
    NovatekMediaDownloadAuthorization, NovatekMediaDownloadAuthorizationError,
    NovatekMediaDownloadEntry, NovatekMediaDownloadOperationId, NovatekMediaDownloadOperations,
    NovatekMediaDownloadTarget, NovatekMediaEntry, NovatekMediaList, NovatekMediaPathError,
    NovatekMediaThumbnailCapability, NovatekMediaThumbnailError, NovatekMediaThumbnailTarget,
    NovatekOriginError, NovatekProfileError, NovatekR3V1Profile, NovatekR3V1Session,
    NovatekReadCommand, NovatekReadOnlySnapshot, NovatekRecordingCapability,
    NovatekRecordingCommand, NovatekResponseError, NovatekRtspUri, NovatekSessionError,
    NovatekStatusCode, NovatekStillCaptureCapability, NovatekStillCaptureCommand,
    NovatekStoragePresence, is_r3_pro_firmware, media_download_target, media_thumbnail_target,
    parse_command_response, parse_command_response_for_id, parse_configuration_response,
    parse_connection_snapshot, parse_firmware_response, parse_live_view_response,
    parse_media_list_response, parse_read_only_snapshot, parse_storage_response,
};
mod rtsp;
pub use rtsp::{
    H264FileSink, RtspError, RtspPreviewSession, VideoClockRate, VideoCodec, VideoConfiguration,
    VideoConfigurationError, VideoDimensions, VideoFrame, VideoFrameError,
    parse_avcc_parameter_sets,
};
mod probe;
pub use probe::{AeroProbe, FalconProbe, ProtocolProbe};
mod parser;
mod refloat_codec;
mod refloat_settings;
mod registry;
mod vesc_configuration;
mod vesc_settings_image;
mod vesc_settings_session;
mod wire_crc;
pub use registry::{
    BEGODE_FALCON_REGISTRY_ENTRY, BEGODE_FALCON_SESSION_KEY, BEGODE_PARSER_KEY,
    CloneableProtocolSession, MODEL_CATALOG, MODEL_REGISTRY, NOSFET_AERO_REGISTRY_ENTRY,
    NOSFET_AERO_SESSION_KEY, RegisteredModelDefinition, RegisteredProtocolSession,
    SESSION_REGISTRATIONS, SessionRegistration, VETERAN_PARSER_KEY,
    begode_falcon_session_with_voltage_profile, find_session_registration,
};
pub use wire_crc::{crc16_xmodem, crc32_ieee};
mod control_wire;
pub use control_wire::{BegodeProtocol, VescProtocol, VeteranProtocol};
mod device_actions;
mod device_settings;
mod request_encoder;
mod session;
pub use device_actions::*;
pub use device_settings::*;
mod simulator;
pub use simulator::{AeroSettingsReadback, AeroSettingsSimulator, AeroSimulatorWrite};
mod util;
mod vesc_codec;
mod veteran_bms;
mod veteran_frame;
mod veteran_telemetry;
pub use refloat_codec::{
    REFLOAT_COMMAND_GET_ALLDATA, REFLOAT_COMMAND_INFO, REFLOAT_COMMAND_REALTIME_DATA,
    REFLOAT_COMMAND_REALTIME_DATA_IDS, REFLOAT_COMMAND_REALTIME_DATA_MASKED,
    REFLOAT_MAX_FIELD_ID_LEN, REFLOAT_MAX_REALTIME_FIELDS, REFLOAT_PACKAGE_INTERFACE_ID,
    REFLOAT_RT_CONTROL_FLOAT32, REFLOAT_RT_DEFAULT_MASK1, REFLOAT_RT_DEFAULT_MASK2,
    REFLOAT_RT_MASK1_ADC_LEFT, REFLOAT_RT_MASK1_ADC_RIGHT, REFLOAT_RT_MASK1_BALANCE_PITCH,
    REFLOAT_RT_MASK1_BATTERY_CURRENT, REFLOAT_RT_MASK1_BATTERY_SOC,
    REFLOAT_RT_MASK1_BATTERY_VOLTAGE, REFLOAT_RT_MASK1_CURRENT, REFLOAT_RT_MASK1_DIR_CURRENT,
    REFLOAT_RT_MASK1_DUTY_CYCLE, REFLOAT_RT_MASK1_ERPM, REFLOAT_RT_MASK1_EXTRA_FLAGS,
    REFLOAT_RT_MASK1_FILT_CURRENT, REFLOAT_RT_MASK1_MOSFET_TEMP, REFLOAT_RT_MASK1_MOTOR_TEMP,
    REFLOAT_RT_MASK1_PITCH, REFLOAT_RT_MASK1_ROLL, REFLOAT_RT_MASK1_SPEED,
    REFLOAT_RT_MASK1_STATE_FLAGS, REFLOAT_RT_MASK2_DISTANCE_ABS, REFLOAT_RT_MASK2_ODOMETER,
    RefloatAllData, RefloatCodecError, RefloatInfo, RefloatMaskedRealtimeData,
    RefloatReadOnlyRequest, RefloatRealtimeData, RefloatRealtimeFieldIds, RefloatRealtimeValue,
    RefloatReply, RefloatStreamDecoder, RefloatStreamResult, VESC_COMM_CUSTOM_APP_DATA,
    encode_refloat_request,
};
pub use request_encoder::{
    AeroRequestEncoder, EncodedControl, EncodedControlSequence, EncodedControlStep,
    EncodedIdentificationProbe, EncodedRequest, FalconDialect, FalconRequestEncoder, NosfetDialect,
    RequestDisposition, VescCanTarget, VescRequestEncoder, VeteranCommandMode,
    VeteranCommandModeDetector, begode_identification_probes,
};
#[cfg(feature = "dangerous-controls")]
pub use session::DangerousControlSession;
pub use session::{
    BegodeFalconModel, BegodeNotificationDecoder, BenignControlOperation, BenignControlSession,
    DangerousActuationOperation, NoopNotificationDecoder, NosfetAeroModel, NotificationBufferState,
    ProtocolModelSpec, ProtocolOperation, ReadOnlyModelSpec, ReadOnlyNotificationDecoder,
    ReadOnlyOperation, ReadOnlySession, RegisteredModelSpec, SettingsWriteOperation,
    StationarySettingsWriteSession, SupportsBenignControls, SupportsDangerousActuation,
    SupportsReadRequests, SupportsSettingsWrites, VESC_RAW_ABSOLUTE_TACHOMETER_FIELD_ID,
    VESC_RAW_CONTROLLER_ID_FIELD_ID, VESC_RAW_CURRENT_FAULT_CODE_FIELD_ID, VESC_RAW_ERPM_FIELD_ID,
    VESC_RAW_STATS_COUNT_TIME_FIELD_ID, VESC_RAW_STATS_CURRENT_AVG_FIELD_ID,
    VESC_RAW_STATS_POWER_AVG_FIELD_ID, VESC_RAW_STATS_SPEED_AVG_FIELD_ID, VESC_RAW_STATUS_FIELD_ID,
    VESC_RAW_TACHOMETER_FIELD_ID, VescApplicationDiscovery, VescApplicationQueryState,
    VescGenericModel, VescNotificationDecoder, VeteranNotificationDecoder,
};
pub use vesc_codec::{
    GearRatioDenominator, MotorPolePairs, MotorPosition, TransferredCharge, TransferredEnergy,
    VESC_MAX_FRAME_LEN, VESC_MAX_HASH_LEN, VESC_MAX_STREAM_REPLIES, VescBatteryCurve,
    VescBatteryProfile, VescBatteryType, VescBoardProfile, VescCanReadOnlyRequest, VescCodecError,
    VescFaultCode, VescFirmwareBuildEvidence, VescHardwareIdentity, VescMotorConfig,
    VescMotorConfiguration, VescReadOnlyCodec, VescReadOnlyReply, VescReadOnlyRequest,
    VescReadOnlyStreamDecoder, VescReadOnlyStreamResult, VescSpeedGeometry, VescStatsMask,
    VescStatsTelemetry, VescStatus, VescValuesMask, VescValuesTelemetry,
    decode_fw_version_hardware_identity, sony_vtc6_nominal_pack_energy,
};
pub use veteran_bms::{
    VETERAN_BMS_CELL_VALUES_OFFSET, VETERAN_BMS_CELL_VALUES_PER_PAGE,
    VETERAN_BMS_PACK_CURRENT_VALUES_OFFSET, VETERAN_BMS_TEMPERATURE_VALUES_OFFSET,
    VETERAN_BMS_TEMPERATURE_VALUES_PER_PAGE, VeteranBmsCellPage, VeteranBmsMetadataPage,
    VeteranBmsPageError, VeteranBmsPageEvidence, VeteranBmsTemperaturePage,
    classify_veteran_bms_selector, decode_veteran_bms_page,
};
pub use veteran_frame::{
    MAX_VETERAN_FRAME_LEN, VeteranFrame, VeteranFrameParseResult, VeteranFrameReassembler,
    VeteranReassemblyError,
};
pub use veteran_telemetry::{
    AERO_FIELD_BEEPER_VOLUME_PERCENT, AERO_FIELD_BRAKE_OVERPRESSURE_ALARM_PERCENT,
    AERO_FIELD_DISPLAY_BACKLIGHT_PERCENT, AERO_FIELD_DYNAMIC_ASSIST_PERCENT,
    AERO_FIELD_GYRO_CALIBRATION_STATE, AERO_FIELD_HIGH_SPEED_MODE,
    AERO_FIELD_LATERAL_TILT_LIMIT_DEGREES, AERO_FIELD_LOW_BATTERY_MODE,
    AERO_FIELD_MAX_CHARGE_VOLTAGE_RAW, AERO_FIELD_PEDAL_DIP_COMPENSATION_PERCENT,
    AERO_FIELD_PEDAL_HARDNESS_PERCENT, AERO_FIELD_PWM_PERCENT, AERO_FIELD_TRANSPORT_MODE,
    AERO_FIELD_VOLTAGE_CORRECTION_TENTHS_PERCENT, AERO_FIELD_WHEEL_UNITS, NOSFET_AERO_MAX_VOLTAGE,
    NOSFET_AERO_MIN_VOLTAGE, VETERAN_FIELD_AUTO_SHUTDOWN_TIME_REMAINING_SECONDS,
    VETERAN_FIELD_CHARGE_MODE, VETERAN_FIELD_FIRMWARE_VERSION, VETERAN_FIELD_PEDALS_MODE,
    VETERAN_FIELD_SPEED_ALERT_DECI_KMH, VETERAN_FIELD_SPEED_TILTBACK_DECI_KMH,
    VeteranFirmwareVersion, VeteranFirmwareVersionWord, VeteranModelCapabilities, VeteranModelId,
    VeteranModelProfile, VeteranPedalsMode, VeteranTelemetry, VeteranTelemetryError,
    estimate_nosfet_aero_battery_level, estimate_veteran_battery_level,
};

/// Returns the crate name used by setup smoke tests.
#[must_use]
pub const fn crate_name() -> &'static str {
    "cutout-protocols"
}

#[cfg(test)]
mod tests {
    const fn ms(value: u64) -> cutout_core::MonotonicTimestamp {
        cutout_core::MonotonicTimestamp::new(value)
    }

    const fn write_len(value: u16) -> cutout_core::TransportWriteLimit {
        cutout_core::TransportWriteLimit::from_bytes(value)
    }

    use super::crate_name;
    use cutout_core::{
        Capabilities, CommandKind, LinkInfo, ProtocolSession, SessionInput, SessionOutput,
        TransportAction, WriteMode,
    };

    #[test]
    fn exposes_the_expected_name() {
        assert_eq!(crate_name(), "cutout-protocols");
    }

    #[test]
    fn nosfet_aero_model_session_exposes_read_only_capabilities() {
        let capabilities = crate::ReadOnlySession::<crate::NosfetAeroModel>::capabilities();

        assert_eq!(
            capabilities,
            Capabilities::from_supported_commands([
                CommandKind::RequestIdentity,
                CommandKind::RequestFirmwareInfo,
                CommandKind::RequestTelemetry,
                CommandKind::RequestBatteryInfo,
                CommandKind::RequestSettings,
            ])
        );
    }

    #[test]
    fn nosfet_aero_model_session_requests_subscription_on_link_up() {
        let mut session = crate::ReadOnlySession::<crate::NosfetAeroModel>::default();
        let mut output = Vec::new();

        session.handle(
            SessionInput::LinkUp(LinkInfo {
                monotonic_ms: ms(1),
                max_write_len: Some(write_len(185)),
            }),
            &mut output,
        );

        assert!(output.iter().any(|item| matches!(
            item,
            SessionOutput::Transport(TransportAction::Subscribe {
                channel: crate::VETERAN_DATA_CHANNEL
            })
        )));
    }

    #[test]
    fn begode_falcon_model_session_requests_subscription_on_link_up() {
        let mut session = crate::ReadOnlySession::<crate::BegodeFalconModel>::default();
        let mut output = Vec::new();

        session.handle(
            SessionInput::LinkUp(LinkInfo {
                monotonic_ms: ms(1),
                max_write_len: Some(write_len(185)),
            }),
            &mut output,
        );

        assert!(output.iter().any(|item| matches!(
            item,
            SessionOutput::Transport(TransportAction::Subscribe {
                channel: crate::BEGODE_DATA_CHANNEL
            })
        )));
    }

    #[test]
    fn aero_request_fixture_rejects_oversized_payload() {
        let bytes = [0; cutout_core::MAX_TRANSPORT_WRITE_LEN + 1];

        assert!(matches!(
            crate::RequestFixture::new(
                cutout_core::ProtocolFamily::VeteranLeaperkimNosfet,
                crate::ProtocolProbe::Aero(crate::AeroProbe::Telemetry),
                WriteMode::WithResponse,
                &bytes,
                crate::FixtureChannels::default(),
                crate::FixtureProvenance::VendorDocumentation,
                crate::HardwareVerification::Unverified,
            ),
            Err(crate::RequestFixtureError::PayloadTooLong(_))
        ));
    }
}
