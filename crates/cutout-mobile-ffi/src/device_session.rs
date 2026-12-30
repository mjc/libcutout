//! Generic device-session projection; protocol selection stays below the FFI boundary.

use cutout_protocols::{DeviceConnectionSnapshot, DeviceConnectionStep, VehicleKind};

use crate::{
    CutoutSessionStateHandle, DeviceDetectionEvent, DeviceDetectionResolutionRecord,
    MobileConnectionAttemptSnapshotDto, MobileConnectionAttemptTokenDto, MobileGattFingerprintDto,
    MobileParserDiagnosticsDto, MobileProtocolFamilyDto, MobileSessionInputDto,
    MobileSessionStepResultDto, MobileTelemetrySnapshotDto,
};

/// Native drivetrain form; Rust owns parsing and conversion.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileVescDrivetrainDraft {
    /// Wheel diameter in millimetres.
    pub wheel_diameter_mm: String,
    /// Positive whole motor pole-pair count.
    pub motor_pole_pairs: String,
    /// Motor revolutions per wheel revolution.
    pub motor_to_wheel_ratio: String,
}
impl From<cutout_core::VescDrivetrain> for MobileVescDrivetrainDraft {
    fn from(value: cutout_core::VescDrivetrain) -> Self {
        Self {
            wheel_diameter_mm: value.diameter_text(),
            motor_pole_pairs: value.pole_pairs_text(),
            motor_to_wheel_ratio: value.reduction_text(),
        }
    }
}
impl From<cutout_core::VescDrivetrainProfile> for MobileVescDrivetrainDraft {
    fn from(value: cutout_core::VescDrivetrainProfile) -> Self {
        value.value().into()
    }
}

/// Controller-reported VESC setup. These fields are independent of saved rider overrides.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileVescMotorConfigurationDto {
    /// Battery chemistry selected in motor configuration.
    pub battery_type: crate::VescBatteryType,
    /// Series groups configured on the controller, when known.
    pub series_cells: Option<u8>,
    /// Configured pack capacity, in milliamp-hours.
    pub configured_capacity_mah: Option<u32>,
    /// Voltage basis for the energy estimate, in millivolts.
    pub nominal_pack_voltage_mv: Option<u32>,
    /// Rated energy derived from controller settings. Ride can reject a conflicting pack.
    pub rated_pack_energy_wh: Option<u32>,
    /// Configured tire diameter, preserving thousandths of a millimetre.
    pub wheel_diameter_micrometres: Option<u32>,
    /// Original motor pole count before conversion to pole pairs.
    pub motor_poles: Option<u8>,
    /// Motor revolutions per wheel revolution in thousandths.
    pub gear_ratio_milli: Option<u32>,
    /// Unsaved suggestions. Unavailable fields are empty, never zero-filled.
    pub drivetrain_draft: Option<MobileVescDrivetrainDraft>,
}

impl From<cutout_protocols::VescMotorConfiguration> for MobileVescMotorConfigurationDto {
    fn from(config: cutout_protocols::VescMotorConfiguration) -> Self {
        use crate::{CoreVescBatteryType, VescBatteryType};
        let diameter = config.wheel_diameter_micrometres;
        let pairs = config
            .motor_poles
            .and_then(cutout_core::MotorPolePairs::from_motor_poles);
        let ratio = config.gear_ratio_milli;
        let drivetrain_draft =
            (diameter.is_some() || pairs.is_some() || ratio.is_some()).then(|| {
                MobileVescDrivetrainDraft {
                    wheel_diameter_mm: diameter
                        .map_or_default(cutout_core::vesc_drivetrain_decimal_text),
                    motor_pole_pairs: pairs.map_or_default(|count| count.get().to_string()),
                    motor_to_wheel_ratio: ratio
                        .map_or_default(cutout_core::vesc_drivetrain_decimal_text),
                }
            });
        Self {
            battery_type: match config.battery_type {
                CoreVescBatteryType::LiIon => VescBatteryType::LiIon,
                CoreVescBatteryType::LiIron => VescBatteryType::LiIron,
                CoreVescBatteryType::LeadAcid => VescBatteryType::LeadAcid,
                CoreVescBatteryType::Other(_) => VescBatteryType::Other,
            },
            series_cells: config.series_cells.map(cutout_core::SeriesCount::get),
            configured_capacity_mah: config
                .configured_capacity
                .map(cutout_core::Capacity::as_milliamp_hours),
            nominal_pack_voltage_mv: config
                .nominal_pack_voltage
                .and_then(|v| u32::try_from(v.as_millivolts()).ok()),
            rated_pack_energy_wh: config
                .rated_pack_energy
                .map(cutout_core::Energy::as_watt_hours),
            wheel_diameter_micrometres: diameter,
            motor_poles: config.motor_poles,
            gear_ratio_milli: ratio,
            drivetrain_draft,
        }
    }
}

/// Explicit geometry association. It does not attest to an observed CAN controller.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Enum, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MobileVescDrivetrainTargetDto {
    /// The connected device's existing local profile.
    Local,
    /// A controller address plus its separately established hardware association.
    Can {
        /// Unicast CAN controller address.
        controller_id: u8,
        /// Twelve-byte VESC firmware-version UUID; never inferred from the address.
        controller_uuid: Vec<u8>,
    },
}
impl TryFrom<MobileVescDrivetrainTargetDto> for cutout_core::VescDrivetrainTarget {
    type Error = MobileVescDrivetrainError;
    fn try_from(value: MobileVescDrivetrainTargetDto) -> Result<Self, Self::Error> {
        match value {
            MobileVescDrivetrainTargetDto::Local => Ok(Self::LOCAL),
            MobileVescDrivetrainTargetDto::Can {
                controller_id,
                controller_uuid,
            } => {
                let uuid = controller_uuid
                    .try_into()
                    .map_err(|_| MobileVescDrivetrainError::InvalidControllerTarget)?;
                Self::can(cutout_core::VescControllerId::new(controller_id), uuid)
                    .ok_or(MobileVescDrivetrainError::InvalidControllerTarget)
            }
        }
    }
}
impl From<cutout_core::VescDrivetrainTarget> for MobileVescDrivetrainTargetDto {
    fn from(value: cutout_core::VescDrivetrainTarget) -> Self {
        match value.request_target() {
            cutout_core::RequestTarget::Local => Self::Local,
            cutout_core::RequestTarget::VescCanController { controller_id } => Self::Can {
                controller_id: controller_id.get(),
                controller_uuid: value.controller_uuid().map_or_default(Vec::from),
            },
        }
    }
}

/// Origin of a local calculation profile, independent of hardware verification.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MobileVescDrivetrainSourceDto {
    /// The rider explicitly supplied local geometry.
    UserConfigured,
}

/// Immutable geometry configuration associated with one connection step.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record, serde::Serialize)]
pub struct MobileVescDrivetrainContextDto {
    /// Explicit target association; does not establish a live CAN telemetry source.
    pub target: MobileVescDrivetrainTargetDto,
    /// Attempt that produced this context; association is scoped to its installed device.
    pub connection_attempt: MobileConnectionAttemptTokenDto,
    /// Committed, nonzero revision for this device and controller target.
    pub revision: u64,
    /// User input is not a controller readback or a capability grant.
    pub source: MobileVescDrivetrainSourceDto,
    /// Entered wheel diameter in micrometres.
    pub wheel_diameter_micrometres: u32,
    /// Effective circumference used by the decoder, in millimetres.
    pub wheel_circumference_mm: u64,
    /// Motor pole pairs, distinct from pole count.
    pub motor_pole_pairs: u8,
    /// Motor revolutions per wheel revolution, in thousandths.
    pub motor_to_wheel_ratio_milli: u32,
}

impl MobileVescDrivetrainContextDto {
    fn from_profile(
        profile: cutout_core::VescDrivetrainProfile,
        token: &cutout_core::ConnectionAttemptToken,
    ) -> Self {
        let value = profile.value();
        let geometry = value.geometry();
        Self {
            connection_attempt: token.into(),
            target: profile.target().into(),
            revision: profile.revision().get(),
            source: match profile.source() {
                cutout_core::VescDrivetrainSource::UserConfigured => {
                    MobileVescDrivetrainSourceDto::UserConfigured
                }
            },
            wheel_diameter_micrometres: value.diameter_micrometres(),
            wheel_circumference_mm: geometry.wheel_circumference.as_millimetres(),
            motor_pole_pairs: geometry.motor_pole_pairs.get(),
            motor_to_wheel_ratio_milli: geometry.gear_ratio_denominator.as_milli(),
        }
    }
}
/// Failure of a local geometry operation; no controller write is performed.
#[derive(Debug, PartialEq, thiserror::Error, uniffi::Error)]
pub enum MobileVescDrivetrainError {
    /// Broadcast, missing/zero hardware association or wrong UUID length.
    #[error("invalid or unassociated controller target")]
    InvalidControllerTarget,
    /// Invalid diameter text or representability.
    #[error("invalid wheel diameter")]
    InvalidWheelDiameter,
    /// Pole pairs must be a whole number from 1 through 255.
    #[error("invalid motor pole pairs")]
    InvalidMotorPolePairs,
    /// Invalid positive thousandths reduction.
    #[error("invalid reduction")]
    InvalidReduction,
    /// Attempt was replaced or disconnected.
    #[error("connection unavailable")]
    ConnectionUnavailable,
    /// Only standard VESC accepts user drivetrain configuration.
    #[error("unsupported device")]
    UnsupportedDevice,
    /// No durable database was configured.
    #[error("persistence unavailable")]
    PersistenceUnavailable,
    /// Database did not commit or load the requested geometry.
    #[error("drivetrain persistence failed: {error}")]
    Persistence {
        /// Storage failure.
        error: crate::MobileRideDatabaseError,
    },
}

impl From<cutout_core::VescDrivetrainError> for MobileVescDrivetrainError {
    fn from(value: cutout_core::VescDrivetrainError) -> Self {
        match value {
            cutout_core::VescDrivetrainError::WheelDiameter => Self::InvalidWheelDiameter,
            cutout_core::VescDrivetrainError::MotorPolePairs => Self::InvalidMotorPolePairs,
            cutout_core::VescDrivetrainError::Reduction => Self::InvalidReduction,
        }
    }
}

/// Native layout category, independent from the controller protocol.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileVehicleKindDto {
    /// Physical vehicle kind has not been established.
    Unknown,
    /// Electric unicycle.
    ElectricUnicycle,
    /// Single-wheel self-balancing board.
    Onewheel,
    /// Scooter.
    Scooter,
    /// Electric skateboard.
    Eskate,
    /// Electric bicycle.
    Ebike,
    /// Electric motorcycle.
    Emoto,
}

mirror_unit_enum_bi!(
    VehicleKind,
    MobileVehicleKindDto {
        Unknown,
        ElectricUnicycle,
        Onewheel,
        Scooter,
        Eskate,
        Ebike,
        Emoto
    }
);

/// Evidence behind the device's physical type; this does not identify its model.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileVehicleClassificationProvenanceDto {
    /// Physical type is unknown.
    Unknown,
    /// Validated protocol semantics establish the type.
    Protocol,
    /// User selection saved for this device.
    UserProvided,
}

/// Rust-owned physical-type admission for the native Ride presentation.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileVehicleClassificationRequirementDto {
    /// Application discovery is in progress.
    Pending,
    /// This device requires a user choice before showing Ride.
    UserSelectionRequired,
    /// The physical vehicle presentation is resolved.
    Resolved,
}

/// Result of the bounded VESC application discovery, independent from vehicle type.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileVescApplicationDiscoveryDto {
    /// The bounded application query is still in progress.
    Pending,
    /// A validated Refloat response established the application.
    Refloat,
    /// A validated Float package response established the application.
    Float,
    /// Non-balance INFO or no response within a fully submitted query's response interval.
    Absent,
}

/// Typed native submission admission carried with one application query write.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileApplicationQueryWriteDto {
    /// Query identity scoped by the containing connection attempt.
    pub query_id: u64,
    /// Exclusive deadline for actual native submission.
    pub submit_before_ms: u64,
}

impl From<cutout_core::ApplicationQueryWrite> for MobileApplicationQueryWriteDto {
    fn from(value: cutout_core::ApplicationQueryWrite) -> Self {
        Self {
            query_id: value.id.get(),
            submit_before_ms: value.submit_before.get(),
        }
    }
}

/// Native effect receipt for an indexed application-query fragment.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileApplicationQueryTransportStatusDto {
    /// Queued without native submission.
    Queued,
    /// Submitted to the native peripheral API.
    Submitted,
    /// Rejected before native submission.
    Rejected,
    /// Cancelled before native submission.
    Cancelled,
}

mirror_unit_enum!(MobileApplicationQueryTransportStatusDto => cutout_core::ApplicationQueryTransportStatus { Queued, Submitted, Rejected, Cancelled });

/// Query delivery evidence independent from installed-application evidence.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileVescApplicationQueryStateDto {
    /// No query has been emitted.
    NotRequested,
    /// Waiting for native submission within a finite admission interval.
    Queued {
        /// Attempt-local query identity.
        query_id: u64,
        /// Exclusive native submission deadline.
        submit_before_ms: u64,
    },
    /// All fragments submitted; waiting for a validated response.
    AwaitingResponse {
        /// Attempt-local query identity.
        query_id: u64,
        /// Native submission time of the final fragment.
        submitted_at_ms: u64,
        /// Response expiration boundary.
        response_deadline_ms: u64,
    },
    /// No bytes were submitted; reconnect is required to restart discovery.
    KnownUnsent {
        /// Retired query identity.
        query_id: u64,
    },
    /// Some bytes may have reached the controller; reconnect is required.
    PartialUncertain {
        /// Retired query identity.
        query_id: u64,
    },
    /// A fully submitted query's response interval elapsed; its tombstone is retained.
    ResponseExpired {
        /// Submitted query identity retained until link reset.
        query_id: u64,
    },
    /// A validated response settled the current fully submitted query.
    Resolved,
}

mirror_enum!(cutout_protocols::VescApplicationQueryState => MobileVescApplicationQueryStateDto {
    NotRequested,
    Queued { query_id, submit_before_ms },
    AwaitingResponse { query_id, submitted_at_ms, response_deadline_ms },
    KnownUnsent { query_id },
    PartialUncertain { query_id },
    ResponseExpired { query_id },
    Resolved,
});

/// Failure to durably attach a physical type to the intended VESC connection.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error, uniffi::Error)]
pub enum MobileVehicleSelectionError {
    /// The attempt, physical type or application-discovery state does not permit a choice.
    #[error("connection does not permit vehicle type selection")]
    ConnectionUnavailable,
    /// This session has no existing database owner.
    #[error("device persistence is unavailable")]
    PersistenceUnavailable,
    /// The existing database rejected the update; classification remains unchanged.
    #[error("vehicle type persistence failed: {error}")]
    Persistence {
        /// Typed database failure.
        error: crate::MobileRideDatabaseError,
    },
}

mirror_unit_enum!(cutout_protocols::VescApplicationDiscovery => MobileVescApplicationDiscoveryDto { Pending, Refloat, Float, Absent });

mirror_unit_enum!(cutout_core::VehicleClassificationProvenance => MobileVehicleClassificationProvenanceDto { Unknown, Protocol, UserProvided });

mirror_unit_enum!(cutout_core::VehicleClassificationRequirement => MobileVehicleClassificationRequirementDto { Pending, UserSelectionRequired, Resolved });

/// Canonical physical types that may be selected for a specific device.
#[uniffi::export]
#[must_use]
pub fn user_selectable_vehicle_kinds() -> Vec<MobileVehicleKindDto> {
    VehicleKind::USER_SELECTABLE
        .into_iter()
        .map(Into::into)
        .collect()
}

/// Verified protocol and independently known model/kind.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileDeviceIdentityDto {
    /// Wire protocol established by the detector.
    pub protocol: MobileProtocolFamilyDto,
    /// Stable lowercase catalog protocol identifier when `protocol` is `Catalog`.
    #[uniffi(default = None)]
    pub catalog_protocol_id: Option<String>,
    /// Native presentation template.
    pub vehicle_kind: MobileVehicleKindDto,
    /// Evidence behind the physical type.
    pub classification_provenance: MobileVehicleClassificationProvenanceDto,
    /// Whether application discovery or a per-device user choice remains outstanding.
    pub classification_requirement: MobileVehicleClassificationRequirementDto,
    /// Application proof kept separate from the physical type and model.
    pub vesc_application: Option<MobileVescApplicationDiscoveryDto>,
    /// Native query progress, deadlines and failures for snapshot equality/publication.
    pub vesc_application_query: Option<MobileVescApplicationQueryStateDto>,
    /// Exact model label, absent when only the protocol is verified.
    pub model: Option<String>,
}

/// Observation from the native transport for one attempt.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileDetectionEventDto {
    /// The detector has received fresh input.
    Evidence,
    /// A probe window closed. Passive devices may still answer.
    ProbeFinished,
    /// The native whole-attempt timer fired.
    Deadline,
}

/// One effect authorized by the connection owner for the supplied token.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileDetectionActionDto {
    /// Obsolete attempt or previously delivered result.
    Ignored,
    /// Continue collecting evidence.
    Pending,
    /// Attach the verified protocol transport.
    Verified,
    /// Recover the retained selection.
    Retry,
    /// No decoder was admitted for this first-use attempt.
    RecordOnly,
}

/// Decision and session read under the same session lock.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileDetectionOutcomeDto {
    /// Apply once, only to the initiating transport.
    pub action: MobileDetectionActionDto,
    /// Identity and attempt from this transition.
    pub session: MobileDeviceSessionSnapshotDto,
}

/// Identity and connection admission observed together.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileDeviceSessionSnapshotDto {
    /// Immutable attempt state.
    pub connection: MobileConnectionAttemptSnapshotDto,
    /// Verified identity, absent for pending and capture-only attempts.
    pub identity: Option<MobileDeviceIdentityDto>,
    /// Changes only when the attempt's controller setup changes. Fetch details by token.
    #[uniffi(default = 0)]
    pub vesc_motor_configuration_revision: u64,
}

/// Capture admission evidence established by the Rust decoder and connection owner.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, uniffi::Enum)]
pub enum MobileCaptureNotificationEvidenceDto {
    /// The notification must retain its complete observation evidence.
    #[default]
    Unclassified,
    /// One complete telemetry frame supplied fresh stationary wheel speed.
    StationaryTelemetry,
}

/// Decoded result paired with the exact connection that produced it.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct MobileDeviceSessionStepDto {
    /// Identity and admission captured under the same lock as decoding.
    pub session: MobileDeviceSessionSnapshotDto,
    /// Ordered protocol outputs and a typed failure, if any.
    pub result: MobileSessionStepResultDto,
    /// Current normalized telemetry.
    pub telemetry: MobileTelemetrySnapshotDto,
    /// Current parser diagnostics.
    pub diagnostics: MobileParserDiagnosticsDto,
    /// Rust-established admission evidence for this exact notification.
    pub capture_notification_evidence: MobileCaptureNotificationEvidenceDto,
}

impl From<DeviceConnectionSnapshot> for MobileDeviceSessionSnapshotDto {
    fn from(value: DeviceConnectionSnapshot) -> Self {
        MobileDeviceSessionSnapshotDto {
            connection: (&value.connection).into(),
            vesc_motor_configuration_revision: value.vesc_motor_configuration_revision,
            identity: value.identity.map(|identity| MobileDeviceIdentityDto {
                protocol: identity.protocol.into(),
                catalog_protocol_id: identity
                    .protocol
                    .catalog_id()
                    .map(|id| id.as_str().to_owned()),
                vehicle_kind: identity.vehicle_kind().into(),
                classification_provenance: identity.classification.provenance().into(),
                classification_requirement: identity.classification_requirement.into(),
                vesc_application: identity.vesc_application.map(Into::into),
                vesc_application_query: identity.vesc_application_query.map(Into::into),
                model: identity.model.map(|model| model.model.to_string()),
            }),
        }
    }
}

impl From<DeviceConnectionStep> for MobileDeviceSessionStepDto {
    fn from(value: DeviceConnectionStep) -> Self {
        let context = value
            .vesc_drivetrain_context
            .zip(value.session.connection.token.as_ref())
            .map(|(profile, token)| MobileVescDrivetrainContextDto::from_profile(profile, token));
        let mut telemetry: MobileTelemetrySnapshotDto = value.telemetry.into();
        telemetry.pack_capacity_wh = value.pack_energy.map(cutout_core::Energy::as_watt_hours);
        telemetry.vesc_drivetrain_context = context;
        telemetry.configured_vesc_drivetrains = value
            .session
            .connection
            .token
            .as_ref()
            .map_or_default(|token| {
                value
                    .configured_vesc_drivetrains
                    .iter()
                    .map(|profile| MobileVescDrivetrainContextDto::from_profile(*profile, token))
                    .collect()
            });
        let mut result = MobileSessionStepResultDto::from_device_step(value.result);
        if let Some(series) = value.reported_series_cells {
            for bms in result
                .outputs
                .iter_mut()
                .filter_map(|output| output.bms_snapshot.as_mut())
            {
                if bms.availability == crate::MobileReadbackAvailabilityDto::Available {
                    bms.topology.series_group_count = Some(u16::from(series.get()));
                }
            }
        }
        Self {
            session: value.session.into(),
            result,
            telemetry,
            diagnostics: value.diagnostics.into(),
            capture_notification_evidence: MobileCaptureNotificationEvidenceDto::Unclassified,
        }
    }
}

#[uniffi::export]
#[allow(clippy::needless_pass_by_value)]
impl CutoutSessionStateHandle {
    /// Revalidates an application-query fragment immediately before native submission.
    pub fn application_query_transport_is_current(
        &self,
        token: MobileConnectionAttemptTokenDto,
        query_id: u64,
        monotonic_ms: u64,
    ) -> bool {
        self.lock_inner().application_query_transport_is_current(
            &token.into(),
            query_id,
            cutout_core::MonotonicTimestamp::new(monotonic_ms),
        )
    }

    /// Records a native fragment receipt; only final complete submission starts response time.
    pub fn mark_application_query_transport(
        &self,
        token: MobileConnectionAttemptTokenDto,
        query_id: u64,
        fragment_index: u16,
        fragment_count: u16,
        status: MobileApplicationQueryTransportStatusDto,
        monotonic_ms: u64,
    ) -> bool {
        self.lock_inner().mark_application_query_transport(
            &token.into(),
            query_id,
            fragment_index,
            fragment_count,
            status.into(),
            cutout_core::MonotonicTimestamp::new(monotonic_ms),
        )
    }

    /// Advances discovery deadlines without producing native writes under backpressure.
    pub fn tick_application_query_transport(
        &self,
        token: MobileConnectionAttemptTokenDto,
        monotonic_ms: u64,
    ) -> bool {
        self.lock_inner().tick_application_query_transport(
            &token.into(),
            cutout_core::MonotonicTimestamp::new(monotonic_ms),
        )
    }

    /// Observes bytes only for the attempt that owned the native callback.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI exports own byte buffers."
    )]
    pub fn observe_connection_notification(
        &self,
        token: MobileConnectionAttemptTokenDto,
        bytes: Vec<u8>,
    ) -> Option<DeviceDetectionResolutionRecord> {
        self.observe_connection_event(token, DeviceDetectionEvent::Notification { bytes: &bytes })
    }

    /// Observes one notification together with the service and characteristic that produced it.
    ///
    /// A channel that is not 16 bytes falls through to the channel-less detector.
    /// A service that is not 16 bytes is absent, and an absent service cannot admit Backfire.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI exports own byte buffers."
    )]
    pub fn observe_connection_notification_on_channel(
        &self,
        token: MobileConnectionAttemptTokenDto,
        channel: Vec<u8>,
        service: Vec<u8>,
        bytes: Vec<u8>,
    ) -> Option<DeviceDetectionResolutionRecord> {
        let Ok(channel) = <[u8; 16]>::try_from(channel) else {
            return self.observe_connection_notification(token, bytes);
        };
        let service = <[u8; 16]>::try_from(service)
            .ok()
            .map(cutout_core::GattChannel::from_bytes);
        self.observe_connection_event(
            token,
            DeviceDetectionEvent::NotificationOnChannel {
                channel: cutout_core::GattChannel::from_bytes(channel),
                service,
                bytes: &bytes,
            },
        )
    }

    /// Feeds one complete GATT inventory to the authoritative detector.
    pub fn observe_connection_gatt(
        &self,
        token: MobileConnectionAttemptTokenDto,
        fingerprints: Vec<MobileGattFingerprintDto>,
    ) -> Option<DeviceDetectionResolutionRecord> {
        let fingerprints = fingerprints.into_iter().map(Into::into).collect::<Vec<_>>();
        self.observe_connection_event(
            token,
            DeviceDetectionEvent::Gatt {
                gatt: &fingerprints,
            },
        )
    }

    /// Retains the selected advertisement as a hint scoped to its attempt.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI exports own optional byte buffers."
    )]
    pub fn observe_connection_advertisement(
        &self,
        token: MobileConnectionAttemptTokenDto,
        name: Option<Vec<u8>>,
    ) -> Option<DeviceDetectionResolutionRecord> {
        self.observe_connection_event(
            token,
            DeviceDetectionEvent::Advertisement {
                name: name.as_deref(),
            },
        )
    }

    /// Saves local geometry and applies it only to the same standard VESC attempt.
    ///
    /// Future telemetry uses the saved geometry; historical distance is not reconstructed.
    ///
    /// # Errors
    /// Returns field validation, connection admission or durable storage failure.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI receives owned form strings"
    )]
    pub fn save_connection_vesc_drivetrain(
        &self,
        token: MobileConnectionAttemptTokenDto,
        draft: MobileVescDrivetrainDraft,
        updated_at_ms: u64,
    ) -> Result<MobileVescDrivetrainDraft, MobileVescDrivetrainError> {
        self.save_connection_vesc_controller_drivetrain(
            token,
            MobileVescDrivetrainTargetDto::Local,
            draft,
            updated_at_ms,
        )
    }

    /// Saves one controller's geometry; association is configuration, not live identity proof.
    ///
    /// # Errors
    /// Returns target/field validation, stale attempt or durable storage failure.
    pub fn save_connection_vesc_controller_drivetrain(
        &self,
        token: MobileConnectionAttemptTokenDto,
        target: MobileVescDrivetrainTargetDto,
        draft: MobileVescDrivetrainDraft,
        updated_at_ms: u64,
    ) -> Result<MobileVescDrivetrainDraft, MobileVescDrivetrainError> {
        let target = target.try_into()?;
        let value = cutout_core::VescDrivetrain::parse(
            &draft.wheel_diameter_mm,
            &draft.motor_pole_pairs,
            &draft.motor_to_wheel_ratio,
        )
        .map_err(MobileVescDrivetrainError::from)?;
        self.save_controller_drivetrain_with_persistence(token, target, value, |selection| {
            if let Some(database) = self.diagnostic_database.as_ref() {
                database
                    .save_user_vesc_controller_drivetrain(
                        selection.platform_identifier(),
                        selection.target(),
                        selection.drivetrain(),
                        updated_at_ms,
                    )
                    .map_err(|error| MobileVescDrivetrainError::Persistence {
                        error: crate::map_ride_database_error(error),
                    })
            } else if let Some(demo_store) = self.demo_in_memory.as_ref() {
                let mut store = demo_store
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                let key = (
                    selection.platform_identifier().to_owned(),
                    selection.target(),
                );
                if let Some(existing) = store.vesc_drivetrains.get(&key)
                    && existing.value() == selection.drivetrain()
                {
                    return Ok(*existing);
                }
                let next_revision = store
                    .vesc_drivetrains
                    .get(&key)
                    .map_or(1, |existing| existing.revision().get().saturating_add(1));
                let revision = cutout_core::VescDrivetrainRevision::new(next_revision)
                    .ok_or(MobileVescDrivetrainError::InvalidControllerTarget)?;
                let profile = cutout_core::VescDrivetrainProfile::for_target(
                    selection.target(),
                    selection.drivetrain(),
                    revision,
                );
                store.vesc_drivetrains.insert(key, profile);
                Ok(profile)
            } else {
                Err(MobileVescDrivetrainError::PersistenceUnavailable)
            }
        })
    }

    /// Copies canonical telemetry for this exact selected connection without observing a sample.
    #[must_use]
    pub fn connection_telemetry_snapshot(
        &self,
        token: MobileConnectionAttemptTokenDto,
    ) -> Option<MobileTelemetrySnapshotDto> {
        let inner = self.lock_inner();
        let token = token.into();
        if inner.snapshot().connection.token.as_ref() != Some(&token) {
            return None;
        }
        let mut snapshot: MobileTelemetrySnapshotDto = inner.telemetry_snapshot()?.into();
        snapshot.pack_capacity_wh = inner
            .ride_pack_energy()
            .map(cutout_core::Energy::as_watt_hours);
        snapshot.configured_vesc_drivetrains = inner
            .configured_vesc_drivetrains(&token)
            .iter()
            .map(|profile| MobileVescDrivetrainContextDto::from_profile(*profile, &token))
            .collect();
        snapshot.vesc_drivetrain_context = inner
            .vesc_drivetrain_context(&token)
            .map(|profile| MobileVescDrivetrainContextDto::from_profile(profile, &token));
        Some(snapshot)
    }

    /// Reads the selected controller's setup without saving it as a user override.
    #[must_use]
    pub fn connection_vesc_motor_configuration(
        &self,
        token: MobileConnectionAttemptTokenDto,
    ) -> Option<MobileVescMotorConfigurationDto> {
        self.lock_inner()
            .vesc_motor_configuration(&token.into())
            .map(Into::into)
    }

    /// Returns this attempt's editable user geometry.
    #[must_use]
    pub fn connection_vesc_drivetrain(
        &self,
        token: MobileConnectionAttemptTokenDto,
    ) -> Option<MobileVescDrivetrainDraft> {
        self.lock_inner()
            .user_vesc_drivetrain(&token.into())
            .map(Into::into)
    }

    /// Loads saved local geometry without overwriting an edit made during the load.
    ///
    /// # Errors
    /// Returns stale connection, unsupported device or storage failure.
    pub fn restore_connection_vesc_drivetrain(
        &self,
        token: MobileConnectionAttemptTokenDto,
    ) -> Result<Option<MobileVescDrivetrainDraft>, MobileVescDrivetrainError> {
        self.restore_connection_vesc_controller_drivetrain(
            token,
            MobileVescDrivetrainTargetDto::Local,
        )
    }

    /// Explicitly restores only the requested association; never guesses a secondary from CAN ID.
    ///
    /// # Errors
    /// Returns unassociated target, stale attempt, unsupported device or storage failure.
    pub fn restore_connection_vesc_controller_drivetrain(
        &self,
        token: MobileConnectionAttemptTokenDto,
        target: MobileVescDrivetrainTargetDto,
    ) -> Result<Option<MobileVescDrivetrainDraft>, MobileVescDrivetrainError> {
        let target = target.try_into()?;
        self.restore_controller_drivetrain_with_load(token, target, |identifier| {
            if let Some(database) = self.diagnostic_database.as_ref() {
                database
                    .user_vesc_controller_drivetrain(identifier, target)
                    .map_err(|error| MobileVescDrivetrainError::Persistence {
                        error: crate::map_ride_database_error(error),
                    })
            } else if let Some(demo_store) = self.demo_in_memory.as_ref() {
                let store = demo_store
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                Ok(store
                    .vesc_drivetrains
                    .get(&(identifier.to_owned(), target))
                    .copied())
            } else {
                Err(MobileVescDrivetrainError::PersistenceUnavailable)
            }
        })
    }

    /// Attaches saved controller geometry to the pending attempt without asserting identity.
    pub fn configure_connection_vesc_profile(
        &self,
        token: MobileConnectionAttemptTokenDto,
        profile: crate::VescBoardProfile,
    ) -> bool {
        let configured = self
            .lock_inner()
            .configure_vesc_board_profile(&token.into(), profile.into());
        if configured {
            self.signal_battery_estimator_projection_changed();
        }
        configured
    }

    /// Associates a physical type with this attempt without asserting a model or authorizing writes.
    pub fn configure_connection_vehicle_kind(
        &self,
        token: MobileConnectionAttemptTokenDto,
        kind: MobileVehicleKindDto,
    ) -> bool {
        self.lock_inner()
            .configure_vehicle_kind(&token.into(), kind.into())
    }

    /// Applies a delayed saved association only if this attempt has no newer choice.
    pub fn restore_connection_vehicle_kind(
        &self,
        token: MobileConnectionAttemptTokenDto,
        kind: MobileVehicleKindDto,
    ) -> bool {
        self.lock_inner()
            .restore_vehicle_kind(&token.into(), kind.into())
    }

    /// Persists and applies a user choice for the captured connection attempt.
    ///
    /// # Errors
    /// Returns a typed refusal or persistence failure without changing classification.
    pub fn select_connection_vehicle_kind(
        &self,
        token: MobileConnectionAttemptTokenDto,
        kind: MobileVehicleKindDto,
        updated_at_ms: u64,
    ) -> Result<MobileDeviceSessionSnapshotDto, MobileVehicleSelectionError> {
        self.select_vehicle_kind_with_persistence(token, kind, |selection| {
            if let Some(database) = self.diagnostic_database.as_ref() {
                database
                    .save_user_vehicle_kind(
                        selection.platform_identifier(),
                        selection.kind(),
                        updated_at_ms,
                    )
                    .map_err(|error| MobileVehicleSelectionError::Persistence {
                        error: crate::map_ride_database_error(error),
                    })
            } else if let Some(demo_store) = self.demo_in_memory.as_ref() {
                demo_store
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .vehicle_kinds
                    .insert(selection.platform_identifier().to_owned(), selection.kind());
                Ok(())
            } else {
                Err(MobileVehicleSelectionError::PersistenceUnavailable)
            }
        })
    }

    /// Returns the protocol-selected session without exposing a model constructor.
    #[must_use]
    pub fn device_session_snapshot(&self) -> MobileDeviceSessionSnapshotDto {
        self.lock_inner().snapshot().into()
    }

    /// Applies one transport observation and projects its matching session.
    pub fn advance_connection_detection(
        &self,
        token: MobileConnectionAttemptTokenDto,
        event: MobileDetectionEventDto,
        now_ms: u64,
    ) -> MobileDetectionOutcomeDto {
        use cutout_core::{ConnectionDetectionAction as Action, ConnectionDetectionEvent as Event};
        let event = match event {
            MobileDetectionEventDto::Evidence => Event::Evidence,
            MobileDetectionEventDto::ProbeFinished => Event::ProbeFinished,
            MobileDetectionEventDto::Deadline => Event::Deadline,
        };
        let outcome = {
            let mut inner = self.lock_inner();
            let action = match inner.advance_detection(
                &token.into(),
                event,
                crate::MonotonicTimestamp::new(now_ms),
            ) {
                Action::Ignored => MobileDetectionActionDto::Ignored,
                Action::Pending => MobileDetectionActionDto::Pending,
                Action::Verified => MobileDetectionActionDto::Verified,
                Action::Retry => MobileDetectionActionDto::Retry,
                Action::RecordOnly => MobileDetectionActionDto::RecordOnly,
            };
            MobileDetectionOutcomeDto {
                action,
                session: inner.snapshot().into(),
            }
        };
        if outcome.action != MobileDetectionActionDto::Ignored {
            self.signal_battery_estimator_projection_changed();
        }
        outcome
    }

    /// Completes detection from retained Rust evidence; terminal attempts cannot promote.
    pub fn resolve_device_session(
        &self,
        token: MobileConnectionAttemptTokenDto,
        identification_complete: bool,
        now_ms: u64,
    ) -> MobileDeviceSessionSnapshotDto {
        let snapshot = {
            let mut inner = self.lock_inner();
            inner.resolve(
                &token.into(),
                identification_complete,
                crate::MonotonicTimestamp::new(now_ms),
            );
            inner.snapshot().into()
        };
        self.signal_battery_estimator_projection_changed();
        snapshot
    }

    /// Computes the complete Rust-owned admission candidate from retained evidence.
    /// Swift consumes this projection; it does not reconstruct route or model policy.
    pub fn connection_admission_candidate(
        &self,
        platform_identifier: String,
        display_name: String,
        allow_closest_match: bool,
    ) -> crate::DiscoveryCandidate {
        let inner = self.lock_inner();
        let resolution: DeviceDetectionResolutionRecord = inner.detector_resolution().into();
        if allow_closest_match {
            crate::mobile_discovery_candidate_from_closest_detection_resolution(
                platform_identifier,
                display_name,
                resolution,
            )
        } else {
            crate::mobile_discovery_candidate_from_detection_resolution(
                platform_identifier,
                display_name,
                resolution,
            )
        }
    }

    /// Decodes only for the currently verified attempt and pairs the resulting identity.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI exports an owned input DTO."
    )]
    pub fn ingest_device_session(
        &self,
        token: MobileConnectionAttemptTokenDto,
        input: MobileSessionInputDto,
    ) -> Option<MobileDeviceSessionStepDto> {
        let token = token.into();
        let core_input = cutout_core::OwnedSessionInput::from(&input);
        let (projected, telemetry, battery_projection_changed) = {
            let mut inner = self.lock_inner();
            let step = inner.ingest(&token, &core_input);
            // Only wake a waiting estimator observer when its revisions actually advanced.
            let changed = step.is_some()
                && self.battery_estimator_projection_changes.receiver_count() > 0
                && self
                    .battery_estimator_projection_snapshot_locked(
                        &inner,
                        input.monotonic_ms.milliseconds,
                    )
                    .2;
            let (projected, telemetry) = match step {
                Some(step) => {
                    let telemetry = step.telemetry;
                    let evidence = capture_notification_evidence(&input, &step);
                    let mut projected = MobileDeviceSessionStepDto::from(step);
                    projected.capture_notification_evidence = evidence;
                    self.record_bms_snapshot_from_step(&projected);
                    (Some(projected), Some(telemetry))
                }
                None => (None, None),
            };
            (projected, telemetry, changed)
        };
        if battery_projection_changed {
            self.signal_battery_estimator_projection_changed();
        }
        if let Some(telemetry) = &telemetry {
            self.apply_phone_alarm_step(&input, telemetry, true);
        }
        projected
    }

    /// Projects the active device session's rolling headroom trace.
    pub fn device_cockpit_headroom_trace(
        &self,
        now_ms: u64,
        stale_after_ms: u64,
        alarm_threshold_permille: u16,
    ) -> crate::MobileHeadroomTraceProjectionDto {
        self.lock_inner()
            .cockpit_headroom_trace(
                cutout_core::MonotonicTimestamp::new(now_ms),
                stale_after_ms,
                alarm_threshold_permille,
            )
            .into()
    }

    /// Projects the headroom summary without the rolling point window.
    ///
    /// Consumers that only render the latest headroom, trend, and staleness avoid marshalling
    /// up to 128 trace points per frame.
    pub fn device_cockpit_headroom_summary(
        &self,
        now_ms: u64,
        stale_after_ms: u64,
        alarm_threshold_permille: u16,
    ) -> crate::MobileHeadroomTraceProjectionDto {
        let projection: crate::MobileHeadroomTraceProjectionDto = self
            .lock_inner()
            .cockpit_headroom_trace(
                cutout_core::MonotonicTimestamp::new(now_ms),
                stale_after_ms,
                alarm_threshold_permille,
            )
            .into();
        crate::MobileHeadroomTraceProjectionDto {
            points: Vec::new(),
            ..projection
        }
    }

    /// Returns peaks accumulated during the active device connection attempt.
    pub fn device_cockpit_session_peaks(&self) -> crate::MobileRideSessionPeaksDto {
        self.lock_inner().cockpit_session_peaks().into()
    }

    /// Clears the active device session's cockpit history.
    pub fn reset_device_cockpit(&self) {
        self.lock_inner().reset_cockpit();
    }
}

/// Startup reads for a VESC that has not yet produced a notification.
///
/// The bytes match a verified VESC session's link-up writes. Detection
/// transmits them and leaves capture link-up to the verified session.
#[uniffi::export]
#[must_use]
pub fn vesc_identification_requests(
    monotonic_ms: crate::MobileMonotonicMillisDto,
    max_write_len: Option<crate::MobileTransportWriteLimitDto>,
) -> Vec<crate::MobileSessionOutputDto> {
    cutout_protocols::vesc_identification_requests(
        monotonic_ms.into_core(),
        max_write_len.map(crate::MobileTransportWriteLimitDto::into_core),
    )
    .outputs
    .into_iter()
    .map(crate::MobileSessionOutputDto::from)
    .collect()
}

impl CutoutSessionStateHandle {
    #[cfg(test)]
    fn save_drivetrain_with_persistence(
        &self,
        token: MobileConnectionAttemptTokenDto,
        value: cutout_core::VescDrivetrain,
        persist: impl FnOnce(
            &cutout_protocols::VescDrivetrainSelection,
        )
            -> Result<cutout_core::VescDrivetrainProfile, MobileVescDrivetrainError>,
    ) -> Result<MobileVescDrivetrainDraft, MobileVescDrivetrainError> {
        self.save_controller_drivetrain_with_persistence(
            token,
            cutout_core::VescDrivetrainTarget::LOCAL,
            value,
            persist,
        )
    }
    #[cfg(test)]
    fn restore_drivetrain_with_load(
        &self,
        token: MobileConnectionAttemptTokenDto,
        load: impl FnOnce(
            &str,
        ) -> Result<
            Option<cutout_core::VescDrivetrainProfile>,
            MobileVescDrivetrainError,
        >,
    ) -> Result<Option<MobileVescDrivetrainDraft>, MobileVescDrivetrainError> {
        self.restore_controller_drivetrain_with_load(
            token,
            cutout_core::VescDrivetrainTarget::LOCAL,
            load,
        )
    }
    fn save_controller_drivetrain_with_persistence(
        &self,
        token: MobileConnectionAttemptTokenDto,
        target: cutout_core::VescDrivetrainTarget,
        value: cutout_core::VescDrivetrain,
        persist: impl FnOnce(
            &cutout_protocols::VescDrivetrainSelection,
        )
            -> Result<cutout_core::VescDrivetrainProfile, MobileVescDrivetrainError>,
    ) -> Result<MobileVescDrivetrainDraft, MobileVescDrivetrainError> {
        // Reuse the durable device-selection ordering lock; snapshots never acquire it.
        let _selection = self
            .configuration_updates
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let token: cutout_core::ConnectionAttemptToken = token.into();
        let selection = {
            let inner = self.lock_inner();
            if inner.snapshot().connection.token.as_ref() != Some(&token) {
                return Err(MobileVescDrivetrainError::ConnectionUnavailable);
            }
            inner
                .prepare_vesc_controller_drivetrain_selection(&token, target, value)
                .ok_or(MobileVescDrivetrainError::UnsupportedDevice)?
        };
        let profile = persist(&selection)?;
        if !self
            .lock_inner()
            .apply_vesc_drivetrain_selection(selection, profile)
        {
            return Err(MobileVescDrivetrainError::ConnectionUnavailable);
        }
        Ok(value.into())
    }

    fn restore_controller_drivetrain_with_load(
        &self,
        token: MobileConnectionAttemptTokenDto,
        target: cutout_core::VescDrivetrainTarget,
        load: impl FnOnce(
            &str,
        ) -> Result<
            Option<cutout_core::VescDrivetrainProfile>,
            MobileVescDrivetrainError,
        >,
    ) -> Result<Option<MobileVescDrivetrainDraft>, MobileVescDrivetrainError> {
        let token: cutout_core::ConnectionAttemptToken = token.into();
        {
            let inner = self.lock_inner();
            if inner.snapshot().connection.token.as_ref() != Some(&token) {
                return Err(MobileVescDrivetrainError::ConnectionUnavailable);
            }
            if let Some(value) = inner.user_vesc_controller_drivetrain(&token, target) {
                return Ok(Some(value.into()));
            }
        }
        let loaded = load(token.platform_identifier())?;
        let mut inner = self.lock_inner();
        if inner.snapshot().connection.token.as_ref() != Some(&token) {
            return Err(MobileVescDrivetrainError::ConnectionUnavailable);
        }
        if loaded.is_some_and(|profile| profile.target() != target) {
            return Err(MobileVescDrivetrainError::InvalidControllerTarget);
        }
        if let Some(value) = loaded
            && !inner.restore_vesc_controller_drivetrain(&token, value)
            && inner
                .user_vesc_controller_drivetrain(&token, target)
                .is_none()
        {
            return Err(MobileVescDrivetrainError::UnsupportedDevice);
        }
        Ok(inner
            .user_vesc_controller_drivetrain(&token, target)
            .map(Into::into))
    }

    fn select_vehicle_kind_with_persistence(
        &self,
        token: MobileConnectionAttemptTokenDto,
        kind: MobileVehicleKindDto,
        persist: impl FnOnce(
            &cutout_protocols::VehicleKindSelection,
        ) -> Result<(), MobileVehicleSelectionError>,
    ) -> Result<MobileDeviceSessionSnapshotDto, MobileVehicleSelectionError> {
        // Serialize durable selections without blocking telemetry or snapshot readers on storage.
        let _selection = self
            .configuration_updates
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let selection = self
            .lock_inner()
            .prepare_vehicle_kind_selection(&token.into(), kind.into())
            .ok_or(MobileVehicleSelectionError::ConnectionUnavailable)?;
        persist(&selection)?;
        let mut inner = self.lock_inner();
        if !inner.apply_vehicle_kind_selection(selection) {
            return Err(MobileVehicleSelectionError::ConnectionUnavailable);
        }
        Ok(inner.snapshot().into())
    }

    fn observe_connection_event(
        &self,
        token: MobileConnectionAttemptTokenDto,
        event: DeviceDetectionEvent<'_>,
    ) -> Option<DeviceDetectionResolutionRecord> {
        self.lock_inner()
            .observe_for_attempt(&token.into(), event)
            .map(Into::into)
    }
}

fn capture_notification_evidence(
    input: &MobileSessionInputDto,
    step: &DeviceConnectionStep,
) -> MobileCaptureNotificationEvidenceDto {
    match cutout_protocols::capture_notification_evidence(
        input.kind == crate::MobileSessionInputKindDto::Notification,
        &input.channel,
        &input.bytes,
        input.monotonic_ms.milliseconds,
        step,
    ) {
        cutout_protocols::NotificationCaptureEvidence::Unclassified => {
            MobileCaptureNotificationEvidenceDto::Unclassified
        }
        cutout_protocols::NotificationCaptureEvidence::StationaryTelemetry => {
            MobileCaptureNotificationEvidenceDto::StationaryTelemetry
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VESC_REPLY: &[u8] = &[
        2, 20, 157, 7, 1, 2, 97, 98, 99, 49, 50, 51, 0, 117, 115, 101, 114, 104, 97, 115, 104, 0,
        38, 208, 3,
    ];

    #[test]
    fn device_cockpit_projection_is_session_owned_and_cleared_on_replacement() {
        let temp_db = crate::test_support::TempRideDb::new("cutout-device-cockpit");
        let database = temp_db.handle();
        let handle = CutoutSessionStateHandle::with_database(database.clone());
        let token = absent_vesc_application(&handle, "cockpit-a");
        handle
            .save_connection_vesc_drivetrain(token.clone(), drivetrain_draft(), 1)
            .unwrap();
        let _telemetry = drivetrain_erpm(&handle, token.clone(), false, 3_001);
        assert!(
            handle
                .device_cockpit_session_peaks()
                .max_speed_mm_per_s
                .is_some()
        );

        let core_token: cutout_core::ConnectionAttemptToken = token.clone().into();
        handle.lock_inner().observe_cockpit_snapshot(
            &core_token,
            &cutout_core::TelemetrySnapshot {
                at_ms: Some(cutout_core::MonotonicTimestamp::new(3_002)),
                pwm_observed_at_ms: Some(cutout_core::MonotonicTimestamp::new(3_002)),
                pwm: Some(cutout_core::Measured::reported(
                    cutout_core::DutyCycle::from_permille(700),
                )),
                ..cutout_core::TelemetrySnapshot::default()
            },
            cutout_core::MonotonicTimestamp::new(3_002),
        );
        assert_eq!(
            handle
                .device_cockpit_headroom_trace(3_002, 1_000, 250)
                .latest_headroom_permille,
            Some(300)
        );
        handle.reset_device_cockpit();
        assert_eq!(
            handle.device_cockpit_session_peaks(),
            crate::MobileRideSessionPeaksDto::default()
        );

        handle.begin_connection_attempt("cockpit-b".to_owned(), 4_000);
        assert_eq!(
            handle.device_cockpit_session_peaks(),
            crate::MobileRideSessionPeaksDto::default()
        );
        assert_eq!(
            handle
                .device_cockpit_headroom_trace(4_000, 1_000, 250)
                .points,
            Vec::new()
        );

        let replacement = absent_vesc_application(&handle, "cockpit-c");
        let replacement_core: cutout_core::ConnectionAttemptToken = replacement.into();
        handle.lock_inner().observe_cockpit_snapshot(
            &replacement_core,
            &cutout_core::TelemetrySnapshot {
                at_ms: Some(cutout_core::MonotonicTimestamp::new(4_001)),
                pwm_observed_at_ms: Some(cutout_core::MonotonicTimestamp::new(4_001)),
                pwm: Some(cutout_core::Measured::reported(
                    cutout_core::DutyCycle::from_permille(600),
                )),
                ..cutout_core::TelemetrySnapshot::default()
            },
            cutout_core::MonotonicTimestamp::new(4_001),
        );
        handle.disconnect_connection_attempt();
        assert_eq!(
            handle.device_cockpit_session_peaks(),
            crate::MobileRideSessionPeaksDto::default()
        );
        assert_eq!(
            handle
                .device_cockpit_headroom_trace(4_001, 1_000, 250)
                .points,
            Vec::new()
        );
    }

    fn absent_vesc_application(
        handle: &CutoutSessionStateHandle,
        identifier: &str,
    ) -> MobileConnectionAttemptTokenDto {
        let token = handle
            .begin_connection_attempt(identifier.to_owned(), 0)
            .token
            .unwrap();
        standard_vesc_on_attempt(handle, token)
    }

    fn standard_vesc_on_attempt(
        handle: &CutoutSessionStateHandle,
        token: MobileConnectionAttemptTokenDto,
    ) -> MobileConnectionAttemptTokenDto {
        handle.connection_link_established(token.clone());
        handle.observe_connection_notification(token.clone(), VESC_REPLY.to_vec());
        handle.resolve_device_session(token.clone(), false, 1);
        for (kind, milliseconds) in [
            (crate::MobileSessionInputKindDto::LinkUp, 1),
            (crate::MobileSessionInputKindDto::Tick, 3_000),
        ] {
            let step = handle
                .ingest_device_session(
                    token.clone(),
                    MobileSessionInputDto {
                        service: Vec::new(),
                        kind,
                        monotonic_ms: crate::MobileMonotonicMillisDto { milliseconds },
                        max_write_len: None,
                        channel: Vec::new(),
                        bytes: Vec::new(),
                    },
                )
                .unwrap();
            if kind == crate::MobileSessionInputKindDto::LinkUp {
                let query = step
                    .result
                    .outputs
                    .into_iter()
                    .find_map(|output| output.application_query)
                    .expect("startup owns the bounded application query");
                assert!(handle.mark_application_query_transport(
                    token.clone(),
                    query.query_id,
                    0,
                    1,
                    MobileApplicationQueryTransportStatusDto::Submitted,
                    milliseconds
                ));
            }
        }
        assert_eq!(
            handle
                .device_session_snapshot()
                .identity
                .unwrap()
                .classification_requirement,
            MobileVehicleClassificationRequirementDto::UserSelectionRequired
        );
        token
    }

    fn drivetrain_erpm(
        handle: &CutoutSessionStateHandle,
        token: MobileConnectionAttemptTokenDto,
        reverse: bool,
        at: u64,
    ) -> MobileDeviceSessionStepDto {
        let bytes = if reverse {
            vec![2, 9, 50, 0, 0, 0, 128, 255, 255, 232, 144, 142, 215, 3]
        } else {
            vec![2, 9, 50, 0, 0, 0, 128, 0, 0, 23, 112, 244, 198, 3]
        };
        handle
            .ingest_device_session(
                token,
                MobileSessionInputDto {
                    service: Vec::new(),
                    kind: crate::MobileSessionInputKindDto::Notification,
                    monotonic_ms: crate::MobileMonotonicMillisDto { milliseconds: at },
                    max_write_len: None,
                    channel: cutout_protocols::VESC_NOTIFY_CHANNEL.as_bytes().to_vec(),
                    bytes,
                },
            )
            .unwrap()
    }

    fn drivetrain_draft() -> MobileVescDrivetrainDraft {
        MobileVescDrivetrainDraft {
            wheel_diameter_mm: "90".to_owned(),
            motor_pole_pairs: "7".to_owned(),
            motor_to_wheel_ratio: "2.5".to_owned(),
        }
    }

    fn saved_drivetrain(
        value: cutout_core::VescDrivetrain,
        revision: u64,
    ) -> cutout_core::VescDrivetrainProfile {
        cutout_core::VescDrivetrainProfile::user_configured(
            value,
            cutout_core::VescDrivetrainRevision::new(revision).unwrap(),
        )
    }

    #[test]
    fn captured_drivetrain_context_preserves_each_saved_revision() {
        let _guard = crate::test_support::lock_ride_database();
        let path = std::env::temp_dir().join(format!(
            "cutout-drivetrain-context-{}.sqlite",
            uuid::Uuid::new_v4()
        ));
        let database = crate::open_ride_database(path.to_string_lossy().into_owned()).unwrap();
        let handle = CutoutSessionStateHandle::with_database(database.clone());
        let token = absent_vesc_application(&handle, "controller-a");
        let unknown = drivetrain_erpm(&handle, token.clone(), false, 3_001);
        let unknown_json = serde_json::to_value(&unknown.telemetry).unwrap();
        assert!(unknown_json["vesc_drivetrain_context"].is_null());
        handle
            .save_connection_vesc_drivetrain(token.clone(), drivetrain_draft(), 1)
            .unwrap();
        let first = drivetrain_erpm(&handle, token.clone(), false, 3_002);
        let original_json = serde_json::to_value(&first.telemetry).unwrap();
        assert_eq!(original_json["vesc_drivetrain_context"]["revision"], 1);
        assert_eq!(
            original_json["vesc_drivetrain_context"]["source"],
            "user_configured"
        );
        assert_eq!(
            original_json["vesc_drivetrain_context"]["wheel_diameter_micrometres"],
            90_000
        );
        assert_eq!(
            original_json["vesc_drivetrain_context"]["wheel_circumference_mm"],
            283
        );
        assert_eq!(
            original_json["vesc_drivetrain_context"]["motor_pole_pairs"],
            7
        );
        assert_eq!(
            original_json["vesc_drivetrain_context"]["motor_to_wheel_ratio_milli"],
            2_500
        );
        assert_eq!(
            original_json["vesc_drivetrain_context"]["connection_attempt"]["platform_identifier"],
            "controller-a"
        );
        assert_eq!(
            original_json["vesc_drivetrain_context"]["connection_attempt"]["generation"],
            first.session.connection.token.as_ref().unwrap().generation
        );
        let before_noop = handle.connection_telemetry_snapshot(token.clone()).unwrap();
        handle
            .save_connection_vesc_drivetrain(
                token.clone(),
                MobileVescDrivetrainDraft {
                    wheel_diameter_mm: "90.000".to_owned(),
                    motor_to_wheel_ratio: "2.5000".to_owned(),
                    ..drivetrain_draft()
                },
                2,
            )
            .unwrap();
        assert_eq!(
            handle.connection_telemetry_snapshot(token.clone()).unwrap(),
            before_noop,
            "saving the same geometry must preserve its revision and observation timestamp"
        );
        handle
            .save_connection_vesc_drivetrain(
                token.clone(),
                MobileVescDrivetrainDraft {
                    wheel_diameter_mm: "100".to_owned(),
                    ..drivetrain_draft()
                },
                3,
            )
            .unwrap();
        let changed = drivetrain_erpm(&handle, token, false, 3_003);
        let changed_json = serde_json::to_value(&changed.telemetry).unwrap();
        assert_eq!(changed_json["vesc_drivetrain_context"]["revision"], 2);
        assert_eq!(
            changed_json["vesc_drivetrain_context"]["wheel_diameter_micrometres"],
            100_000
        );
        assert_eq!(original_json["vesc_drivetrain_context"]["revision"], 1);
        assert_eq!(first.telemetry.speed.unwrap().value.value, 1_617);
        assert_eq!(changed.telemetry.speed.unwrap().value.value, 1_794);
        assert_drivetrain_capture_roundtrip(
            &path,
            [unknown.telemetry, first.telemetry, changed.telemetry],
        );
        database.shutdown().unwrap();
        let _ = std::fs::remove_file(path);
    }

    fn assert_drivetrain_capture_roundtrip(
        path: &std::path::Path,
        snapshots: [MobileTelemetrySnapshotDto; 3],
    ) {
        let capture_path = path.with_extension("jsonl");
        let builder = crate::MobilePevcapCaptureBuilder::new(
            crate::MobileWallClockUnixMillisDto {
                milliseconds: 1_700_000_000_000,
            },
            "ios-corebluetooth".to_owned(),
            None,
        );
        assert!(builder.set_capture_start_monotonic_ms(3_000));
        assert!(builder.start_writer(capture_path.to_string_lossy().into_owned()));
        for (at, snapshot) in [3_001, 3_002, 3_003].into_iter().zip(snapshots) {
            assert_eq!(
                builder.record_notification_with_context_and_semantic_telemetry(
                    crate::MobileMonotonicMillisDto { milliseconds: at },
                    cutout_protocols::VESC_NOTIFY_CHANNEL.as_bytes().to_vec(),
                    Vec::new(),
                    vec![2, 9, 50, 0, 0, 0, 128, 0, 0, 23, 112, 244, 198, 3],
                    None,
                    Some(snapshot),
                    None,
                ),
                crate::MobileCaptureWriteOutcomeDto::Accepted
            );
        }
        assert!(builder.finish_writer());
        let captured = cutout_core::PevcapCapture::decode(
            &std::fs::read(&capture_path).unwrap(),
            cutout_core::PevcapEncoding::Jsonl,
        )
        .unwrap();
        let binary = captured
            .encode(cutout_core::PevcapEncoding::Binary)
            .unwrap();
        let restored =
            cutout_core::PevcapCapture::decode(&binary, cutout_core::PevcapEncoding::Binary)
                .unwrap();
        for capture in [&captured, &restored] {
            assert_eq!(capture.records.len(), 3);
            for (record, (expected_revision, expected_speed)) in capture.records.iter().zip([
                (None, None),
                (Some(1), Some(1_617)),
                (Some(2), Some(1_794)),
            ]) {
                let semantic = record.semantic_telemetry.as_ref().unwrap();
                assert_eq!(
                    semantic.provenance,
                    cutout_core::PevcapTelemetryProvenance::LiveSession
                );
                assert_eq!(semantic.snapshot_schema_version, 2);
                assert_eq!(semantic.observed_at_ms, Some(record.monotonic_ms));
                let json: serde_json::Value =
                    serde_json::from_str(&semantic.snapshot_json).unwrap();
                assert_eq!(
                    json["vesc_drivetrain_context"]["revision"].as_u64(),
                    expected_revision
                );
                assert_eq!(json["speed"]["value"]["value"].as_i64(), expected_speed);
                assert!(
                    json["trip_distance"].is_null(),
                    "new geometry must not backfill distance"
                );
            }
        }
        let _ = std::fs::remove_file(capture_path);
    }

    #[test]
    fn controller_drivetrain_ffi_keeps_targets_revisions_and_original_step_context() {
        let temp_db = crate::test_support::TempRideDb::new("cutout-controller-drivetrain");
        let database = temp_db.handle();
        let handle = CutoutSessionStateHandle::with_database(database.clone());
        let token = absent_vesc_application(&handle, "scooter");
        let can = MobileVescDrivetrainTargetDto::Can {
            controller_id: 7,
            controller_uuid: vec![1; 12],
        };
        let replacement = MobileVescDrivetrainTargetDto::Can {
            controller_id: 7,
            controller_uuid: vec![2; 12],
        };
        handle
            .save_connection_vesc_drivetrain(token.clone(), drivetrain_draft(), 1)
            .unwrap();
        let measured = drivetrain_erpm(&handle, token.clone(), false, 3_001);
        let secondary = MobileVescDrivetrainDraft {
            wheel_diameter_mm: "250".into(),
            motor_pole_pairs: "15".into(),
            motor_to_wheel_ratio: "1.5".into(),
        };
        handle
            .save_connection_vesc_controller_drivetrain(
                token.clone(),
                can.clone(),
                secondary.clone(),
                2,
            )
            .unwrap();
        let before = handle.connection_telemetry_snapshot(token.clone()).unwrap();
        assert_eq!(before.speed, measured.telemetry.speed);
        assert_eq!(
            before.speed_observed_at_ms,
            measured.telemetry.speed_observed_at_ms
        );
        assert_eq!(before.configured_vesc_drivetrains.len(), 2);
        assert_eq!(
            before.vesc_drivetrain_context.as_ref().unwrap().target,
            MobileVescDrivetrainTargetDto::Local
        );
        assert_eq!(before.configured_vesc_drivetrains[1].target, can);
        assert_eq!(before.configured_vesc_drivetrains[1].revision, 1);
        assert_eq!(before.configured_vesc_drivetrains[1].motor_pole_pairs, 15);
        assert_eq!(
            before.configured_vesc_drivetrains[1].motor_to_wheel_ratio_milli,
            1500
        );
        assert!(before.trip_distance.is_none());
        let original_json = serde_json::to_value(&before).unwrap();
        handle
            .save_connection_vesc_controller_drivetrain(token.clone(), can.clone(), secondary, 3)
            .unwrap();
        assert_eq!(
            handle.connection_telemetry_snapshot(token.clone()).unwrap(),
            before
        );
        handle
            .save_connection_vesc_controller_drivetrain(
                token.clone(),
                can.clone(),
                drivetrain_draft(),
                4,
            )
            .unwrap();
        let after = handle.connection_telemetry_snapshot(token.clone()).unwrap();
        assert_eq!(after.configured_vesc_drivetrains[1].revision, 2);
        assert_eq!(after.speed, before.speed);
        assert_eq!(serde_json::to_value(&before).unwrap(), original_json);
        assert_eq!(
            original_json["configured_vesc_drivetrains"][1]["target"]["can"]["controller_id"],
            7
        );
        assert_eq!(
            original_json["configured_vesc_drivetrains"][1]["source"],
            "user_configured"
        );
        assert_controller_drivetrain_reconnect(&handle, token, can, replacement);
        database.shutdown().unwrap();
    }

    fn assert_controller_drivetrain_reconnect(
        handle: &CutoutSessionStateHandle,
        token: MobileConnectionAttemptTokenDto,
        can: MobileVescDrivetrainTargetDto,
        replacement: MobileVescDrivetrainTargetDto,
    ) {
        let next = handle
            .begin_connection_attempt("scooter".into(), 0)
            .token
            .unwrap();
        assert_eq!(
            handle
                .restore_connection_vesc_controller_drivetrain(next.clone(), replacement)
                .unwrap(),
            None
        );
        assert_eq!(
            handle
                .restore_connection_vesc_controller_drivetrain(next.clone(), can)
                .unwrap(),
            Some(drivetrain_draft())
        );
        assert_eq!(
            handle.restore_connection_vesc_drivetrain(next).unwrap(),
            Some(drivetrain_draft())
        );
        assert_eq!(
            handle.save_connection_vesc_controller_drivetrain(
                token,
                MobileVescDrivetrainTargetDto::Local,
                drivetrain_draft(),
                5
            ),
            Err(MobileVescDrivetrainError::ConnectionUnavailable)
        );
    }

    #[test]
    fn controller_drivetrain_ffi_rejects_unassociated_targets_before_storage() {
        let handle = CutoutSessionStateHandle::new();
        let token = absent_vesc_application(&handle, "scooter");
        for (id, bytes) in [
            (255, vec![1; 12]),
            (7, vec![0; 12]),
            (7, vec![1; 11]),
            (7, Vec::new()),
        ] {
            let target = MobileVescDrivetrainTargetDto::Can {
                controller_id: id,
                controller_uuid: bytes,
            };
            assert_eq!(
                handle.save_connection_vesc_controller_drivetrain(
                    token.clone(),
                    target,
                    drivetrain_draft(),
                    1
                ),
                Err(MobileVescDrivetrainError::InvalidControllerTarget)
            );
        }
    }

    #[test]
    fn controller_drivetrain_restore_rejects_foreign_durable_receipt() {
        let handle = CutoutSessionStateHandle::new();
        let token = absent_vesc_application(&handle, "scooter");
        let target =
            cutout_core::VescDrivetrainTarget::can(cutout_core::VescControllerId::new(7), [1; 12])
                .unwrap();
        assert_eq!(
            handle.restore_controller_drivetrain_with_load(token, target, |_| Ok(Some(
                saved_drivetrain(
                    cutout_core::VescDrivetrain::parse("90", "7", "2.5").unwrap(),
                    1
                )
            ))),
            Err(MobileVescDrivetrainError::InvalidControllerTarget)
        );
    }

    #[test]
    fn user_drivetrain_save_applies_live_and_restores_only_same_device() {
        let temp_db = crate::test_support::TempRideDb::new("cutout-drivetrain");
        let database = temp_db.handle();
        let handle = CutoutSessionStateHandle::with_database(database.clone());
        let token = absent_vesc_application(&handle, "controller-a");
        let identity = handle.device_session_snapshot().identity;
        let before = drivetrain_erpm(&handle, token.clone(), false, 3_001);
        assert_eq!(before.telemetry.speed, None);
        assert_eq!(
            handle
                .save_connection_vesc_drivetrain(token.clone(), drivetrain_draft(), 1)
                .unwrap(),
            drivetrain_draft()
        );
        assert_eq!(
            handle.connection_vesc_drivetrain(token.clone()),
            Some(drivetrain_draft())
        );
        assert_eq!(handle.device_session_snapshot().identity, identity);
        let forward = drivetrain_erpm(&handle, token.clone(), false, 3_002);
        assert_eq!(forward.telemetry.speed.unwrap().value.value, 1_617);
        assert_eq!(
            forward.telemetry.speed_observed_at_ms.unwrap().milliseconds,
            3_002
        );
        assert_eq!(forward.telemetry.distance, None);
        assert_eq!(forward.telemetry.trip_distance, None);
        let reverse = drivetrain_erpm(&handle, token.clone(), true, 3_003);
        assert_eq!(reverse.telemetry.speed.unwrap().value.value, -1_617);
        assert!(matches!(
            handle.save_connection_vesc_drivetrain(
                token.clone(),
                MobileVescDrivetrainDraft {
                    motor_to_wheel_ratio: "1".to_owned(),
                    ..drivetrain_draft()
                },
                u64::MAX
            ),
            Err(MobileVescDrivetrainError::Persistence { .. })
        ));
        assert_eq!(
            handle.connection_vesc_drivetrain(token.clone()),
            Some(drivetrain_draft())
        );
        let replacement = handle
            .begin_connection_attempt("controller-b".to_owned(), 4_000)
            .token
            .unwrap();
        assert_eq!(
            handle
                .restore_connection_vesc_drivetrain(replacement)
                .unwrap(),
            None
        );
        let reconnected = handle
            .begin_connection_attempt("controller-a".to_owned(), 0)
            .token
            .unwrap();
        assert_eq!(
            handle
                .restore_connection_vesc_drivetrain(reconnected.clone())
                .unwrap(),
            Some(drivetrain_draft())
        );
        assert_eq!(handle.connection_vesc_drivetrain(token), None);
        let reconnected = standard_vesc_on_attempt(&handle, reconnected);
        assert_eq!(
            drivetrain_erpm(&handle, reconnected, false, 7_001)
                .telemetry
                .speed
                .unwrap()
                .value
                .value,
            1_617
        );
        database.shutdown().unwrap();
    }

    #[test]
    fn user_drivetrain_storage_does_not_lock_session_or_apply_to_replacement() {
        let handle = CutoutSessionStateHandle::new();
        let token = absent_vesc_application(&handle, "controller-a");
        let geometry = cutout_core::VescDrivetrain::parse("90", "7", "2.5").unwrap();
        let result = handle.save_drivetrain_with_persistence(token, geometry, |_| {
            assert!(
                handle.inner.try_lock().is_ok(),
                "storage must not hold session mutex"
            );
            handle.begin_connection_attempt("controller-b".to_owned(), 4_000);
            Ok(saved_drivetrain(geometry, 1))
        });
        assert_eq!(
            result,
            Err(MobileVescDrivetrainError::ConnectionUnavailable)
        );
        let replacement = handle.device_session_snapshot().connection.token.unwrap();
        assert_eq!(handle.connection_vesc_drivetrain(replacement), None);
    }

    #[test]
    fn user_drivetrain_save_accepts_its_receipt_installed_by_concurrent_restore() {
        let handle = CutoutSessionStateHandle::new();
        let token = absent_vesc_application(&handle, "controller-a");
        let geometry = cutout_core::VescDrivetrain::parse("90", "7", "2.5").unwrap();
        let profile = saved_drivetrain(geometry, 1);
        let result = handle.save_drivetrain_with_persistence(token.clone(), geometry, |_| {
            assert_eq!(
                handle.restore_drivetrain_with_load(token.clone(), |_| Ok(Some(profile)))?,
                Some(geometry.into())
            );
            Ok(profile)
        });
        assert_eq!(result, Ok(geometry.into()));
        assert_eq!(
            handle
                .connection_telemetry_snapshot(token)
                .unwrap()
                .vesc_drivetrain_context
                .unwrap()
                .revision,
            1
        );
    }

    #[test]
    fn user_drivetrain_newer_save_supersedes_an_older_restore_during_persistence() {
        let handle = CutoutSessionStateHandle::new();
        let token = absent_vesc_application(&handle, "controller-a");
        let older = cutout_core::VescDrivetrain::parse("90", "7", "2.5").unwrap();
        let edited = cutout_core::VescDrivetrain::parse("100", "7", "2.5").unwrap();
        let result = handle.save_drivetrain_with_persistence(token.clone(), edited, |_| {
            assert_eq!(
                handle.restore_drivetrain_with_load(token.clone(), |_| Ok(Some(
                    saved_drivetrain(older, 1)
                )))?,
                Some(older.into())
            );
            Ok(saved_drivetrain(edited, 2))
        });
        assert_eq!(result, Ok(edited.into()));
        let observed = drivetrain_erpm(&handle, token.clone(), false, 3_001);
        assert_eq!(observed.telemetry.speed.unwrap().value.value, 1_794);
        assert_eq!(
            handle
                .connection_telemetry_snapshot(token)
                .unwrap()
                .vesc_drivetrain_context
                .unwrap()
                .revision,
            2
        );
    }

    #[test]
    fn user_drivetrain_edit_invalidates_existing_speed_until_a_new_measurement() {
        let handle = CutoutSessionStateHandle::new();
        let token = absent_vesc_application(&handle, "controller-a");
        let original = cutout_core::VescDrivetrain::parse("90", "7", "2.5").unwrap();
        handle
            .save_drivetrain_with_persistence(token.clone(), original, |_| {
                Ok(saved_drivetrain(original, 1))
            })
            .unwrap();
        drivetrain_erpm(&handle, token.clone(), false, 3_001);
        handle
            .ingest_device_session(
                token.clone(),
                MobileSessionInputDto {
                    service: Vec::new(),
                    kind: crate::MobileSessionInputKindDto::Notification,
                    monotonic_ms: crate::MobileMonotonicMillisDto {
                        milliseconds: 3_001,
                    },
                    max_write_len: None,
                    channel: cutout_protocols::VESC_NOTIFY_CHANNEL.as_bytes().to_vec(),
                    bytes: vec![2, 11, 50, 0, 0, 1, 8, 0, 0, 4, 216, 1, 244, 17, 228, 3],
                },
            )
            .unwrap();
        let before = handle.connection_telemetry_snapshot(token.clone()).unwrap();
        assert_eq!(before.speed.unwrap().value.value, 1_617);
        assert_eq!(before.voltage.unwrap().value.value, 50_000);
        assert!(before.battery_current.is_some());
        let identity = handle.device_session_snapshot();
        let edited = cutout_core::VescDrivetrain::parse("100", "7", "2.5").unwrap();
        handle
            .save_drivetrain_with_persistence(token.clone(), edited, |_| {
                Ok(saved_drivetrain(edited, 2))
            })
            .unwrap();
        let cleared = handle.connection_telemetry_snapshot(token.clone()).unwrap();
        assert_eq!(cleared.speed, None);
        assert_eq!(cleared.speed_observed_at_ms, None);
        assert_eq!(cleared.at_ms, before.at_ms);
        assert_eq!(cleared.voltage, before.voltage);
        assert_eq!(cleared.battery_current, before.battery_current);
        assert_eq!(handle.device_session_snapshot(), identity);
        let next = drivetrain_erpm(&handle, token.clone(), false, 3_002);
        assert_eq!(next.telemetry.speed.unwrap().value.value, 1_794);
        assert_eq!(
            next.telemetry.speed_observed_at_ms.unwrap().milliseconds,
            3_002
        );
        handle.begin_connection_attempt("replacement".to_owned(), 4_000);
        assert_eq!(handle.connection_telemetry_snapshot(token), None);
    }

    #[test]
    fn user_drivetrain_new_edit_wins_over_delayed_restore() {
        let handle = CutoutSessionStateHandle::new();
        let token = absent_vesc_application(&handle, "controller-a");
        let old = cutout_core::VescDrivetrain::parse("90", "7", "2.5").unwrap();
        let new = cutout_core::VescDrivetrain::parse("100", "7", "2.5").unwrap();
        let restored = handle
            .restore_drivetrain_with_load(token.clone(), |_| {
                handle.save_drivetrain_with_persistence(token.clone(), new, |_| {
                    Ok(saved_drivetrain(new, 2))
                })?;
                Ok(Some(saved_drivetrain(old, 1)))
            })
            .unwrap();
        assert_eq!(restored, Some(new.into()));
        assert_eq!(handle.connection_vesc_drivetrain(token), Some(new.into()));
    }

    #[test]
    fn user_drivetrain_late_refloat_proof_invalidates_prior_local_speed() {
        let handle = CutoutSessionStateHandle::new();
        let token = absent_vesc_application(&handle, "controller-a");
        let value = cutout_core::VescDrivetrain::parse("90", "7", "2.5").unwrap();
        handle
            .save_drivetrain_with_persistence(token.clone(), value, |_| {
                Ok(saved_drivetrain(value, 1))
            })
            .unwrap();
        drivetrain_erpm(&handle, token.clone(), false, 3_001);
        let at = handle
            .connection_telemetry_snapshot(token.clone())
            .unwrap()
            .at_ms;
        let step = handle
            .ingest_device_session(
                token.clone(),
                MobileSessionInputDto {
                    service: Vec::new(),
                    kind: crate::MobileSessionInputKindDto::Notification,
                    monotonic_ms: crate::MobileMonotonicMillisDto {
                        milliseconds: 3_002,
                    },
                    max_write_len: None,
                    channel: cutout_protocols::VESC_NOTIFY_CHANNEL.as_bytes().to_vec(),
                    bytes: vec![
                        2, 61, 36, 101, 0, 2, 0, 82, 101, 102, 108, 111, 97, 116, 0, 0, 0, 0, 0, 0,
                        0, 0, 0, 0, 0, 0, 0, 1, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
                        0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 3, 232, 0, 0, 0, 0, 0, 89, 106, 3,
                    ],
                },
            )
            .unwrap();
        assert_eq!(step.telemetry.speed, None);
        assert_eq!(step.telemetry.speed_observed_at_ms, None);
        assert_eq!(step.telemetry.at_ms, at);
        assert_eq!(
            handle
                .connection_telemetry_snapshot(token.clone())
                .unwrap()
                .speed,
            None
        );
        assert_eq!(
            drivetrain_erpm(&handle, token.clone(), false, 3_003)
                .telemetry
                .speed,
            None,
            "Refloat ignores local user geometry"
        );
        for (at, bytes) in [
            (
                3_004,
                vec![
                    2, 17, 36, 101, 32, 1, 11, 109, 111, 116, 111, 114, 46, 115, 112, 101, 101,
                    100, 0, 201, 182, 3,
                ],
            ),
            (
                3_005,
                vec![
                    2, 24, 36, 101, 31, 4, 0, 0, 0, 0, 42, 19, 193, 0, 6, 60, 0, 0, 0, 0, 0, 0, 0,
                    0, 0, 0, 51, 168, 3,
                ],
            ),
        ] {
            handle
                .ingest_device_session(
                    token.clone(),
                    MobileSessionInputDto {
                        service: Vec::new(),
                        kind: crate::MobileSessionInputKindDto::Notification,
                        monotonic_ms: crate::MobileMonotonicMillisDto { milliseconds: at },
                        max_write_len: None,
                        channel: cutout_protocols::VESC_NOTIFY_CHANNEL.as_bytes().to_vec(),
                        bytes,
                    },
                )
                .unwrap();
        }
        let reported = handle.connection_telemetry_snapshot(token).unwrap();
        assert_eq!(
            reported.speed.unwrap().source,
            crate::MobileValueSourceDto::Reported
        );
        assert_eq!(reported.speed.unwrap().value.value, 278);
        assert_eq!(reported.speed_observed_at_ms.unwrap().milliseconds, 3_005);
    }

    #[test]
    fn user_drivetrain_refloat_evidence_rejects_save_and_restore() {
        let handle = CutoutSessionStateHandle::new();
        let token = absent_vesc_application(&handle, "controller-a");
        handle
            .ingest_device_session(
                token.clone(),
                MobileSessionInputDto {
                    service: Vec::new(),
                    kind: crate::MobileSessionInputKindDto::Notification,
                    monotonic_ms: crate::MobileMonotonicMillisDto {
                        milliseconds: 3_001,
                    },
                    max_write_len: None,
                    channel: cutout_protocols::VESC_NOTIFY_CHANNEL.as_bytes().to_vec(),
                    bytes: vec![
                        2, 61, 36, 101, 0, 2, 0, 82, 101, 102, 108, 111, 97, 116, 0, 0, 0, 0, 0, 0,
                        0, 0, 0, 0, 0, 0, 0, 1, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
                        0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 3, 232, 0, 0, 0, 0, 0, 89, 106, 3,
                    ],
                },
            )
            .unwrap();
        assert_eq!(
            handle
                .device_session_snapshot()
                .identity
                .unwrap()
                .vesc_application,
            Some(MobileVescApplicationDiscoveryDto::Refloat)
        );
        let value = cutout_core::VescDrivetrain::parse("90", "7", "2.5").unwrap();
        assert_eq!(
            handle.save_drivetrain_with_persistence(token.clone(), value, |_| panic!(
                "Refloat must never enter local save"
            )),
            Err(MobileVescDrivetrainError::UnsupportedDevice)
        );
        assert_eq!(
            handle.restore_drivetrain_with_load(token.clone(), |_| Ok(Some(saved_drivetrain(
                value, 1
            )))),
            Err(MobileVescDrivetrainError::UnsupportedDevice)
        );
        assert_eq!(handle.connection_vesc_drivetrain(token), None);
    }

    #[test]
    fn user_drivetrain_restore_completion_does_not_modify_a_replacement_attempt() {
        let handle = CutoutSessionStateHandle::new();
        let token = absent_vesc_application(&handle, "controller-a");
        let value = cutout_core::VescDrivetrain::parse("90", "7", "2.5").unwrap();
        let result = handle.restore_drivetrain_with_load(token, |_| {
            handle.begin_connection_attempt("controller-b".to_owned(), 4_000);
            Ok(Some(saved_drivetrain(value, 1)))
        });
        assert_eq!(
            result,
            Err(MobileVescDrivetrainError::ConnectionUnavailable)
        );
        let replacement = handle.device_session_snapshot().connection.token.unwrap();
        assert_eq!(handle.connection_vesc_drivetrain(replacement), None);
    }

    #[test]
    fn user_drivetrain_invalid_draft_never_enters_storage() {
        let handle = CutoutSessionStateHandle::new();
        let token = absent_vesc_application(&handle, "controller-a");
        assert_eq!(
            handle.save_connection_vesc_drivetrain(
                token.clone(),
                MobileVescDrivetrainDraft {
                    motor_to_wheel_ratio: "2.5001".to_owned(),
                    ..drivetrain_draft()
                },
                1
            ),
            Err(MobileVescDrivetrainError::InvalidReduction)
        );
        assert_eq!(
            handle.save_connection_vesc_drivetrain(token.clone(), drivetrain_draft(), 1),
            Err(MobileVescDrivetrainError::PersistenceUnavailable)
        );
        assert_eq!(handle.connection_vesc_drivetrain(token), None);
    }

    #[test]
    fn vehicle_selection_storage_wait_keeps_session_available_and_rejects_stale_completion() {
        let handle = CutoutSessionStateHandle::new();
        let token = absent_vesc_application(&handle, "controller-a");
        let (entered, waiting) = std::sync::mpsc::sync_channel(0);
        let (release, resume) = std::sync::mpsc::sync_channel(0);
        let worker_handle = handle.clone();
        let worker = std::thread::spawn(move || {
            worker_handle.select_vehicle_kind_with_persistence(
                token,
                MobileVehicleKindDto::Eskate,
                |selection| {
                    assert_eq!(selection.platform_identifier(), "controller-a");
                    assert_eq!(selection.kind(), VehicleKind::Eskate);
                    entered.send(()).unwrap();
                    resume.recv().unwrap();
                    Ok(())
                },
            )
        });
        waiting
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        let session_available = handle.inner.try_lock().is_ok();
        if session_available {
            handle.begin_connection_attempt("controller-b".to_owned(), 4_000);
        }
        release.send(()).unwrap();
        let result = worker.join().unwrap();
        assert!(
            session_available,
            "storage latency must not hold the session mutex used by synchronous snapshot readers"
        );
        assert_eq!(
            result,
            Err(MobileVehicleSelectionError::ConnectionUnavailable)
        );
        let current = handle.device_session_snapshot();
        assert_eq!(
            current.connection.token.unwrap().platform_identifier,
            "controller-b"
        );
        assert_eq!(current.identity, None);
    }

    #[test]
    fn concurrent_vehicle_selections_keep_durable_and_active_choices_in_order() {
        let handle = CutoutSessionStateHandle::new();
        let token = absent_vesc_application(&handle, "controller-a");
        let durable = std::sync::Arc::new(std::sync::Mutex::new(VehicleKind::Unknown));
        let (entered, waiting) = std::sync::mpsc::channel();
        let (release, resume) = std::sync::mpsc::channel();
        let first_handle = handle.clone();
        let first_token = token.clone();
        let first_durable = durable.clone();
        let first = std::thread::spawn(move || {
            first_handle.select_vehicle_kind_with_persistence(
                first_token,
                MobileVehicleKindDto::Eskate,
                |selection| {
                    *first_durable.lock().unwrap() = selection.kind();
                    entered.send(()).unwrap();
                    resume.recv().unwrap();
                    Ok(())
                },
            )
        });
        waiting
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        let (started, start) = std::sync::mpsc::channel();
        let (completed, completion) = std::sync::mpsc::channel();
        let second_handle = handle.clone();
        let second_durable = durable.clone();
        let second = std::thread::spawn(move || {
            started.send(()).unwrap();
            let result = second_handle.select_vehicle_kind_with_persistence(
                token,
                MobileVehicleKindDto::Scooter,
                |selection| {
                    *second_durable.lock().unwrap() = selection.kind();
                    Ok(())
                },
            );
            completed.send(()).unwrap();
            result
        });
        start
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        // An unserialized second save can finish before the first operation applies its older choice.
        let _ = completion.recv_timeout(std::time::Duration::from_millis(100));
        release.send(()).unwrap();
        first.join().unwrap().unwrap();
        second.join().unwrap().unwrap();
        let active = handle
            .device_session_snapshot()
            .identity
            .unwrap()
            .vehicle_kind;
        assert_eq!(active, MobileVehicleKindDto::Scooter);
        assert_eq!(VehicleKind::from(active), *durable.lock().unwrap());
    }

    #[test]
    fn vehicle_selection_without_persistence_leaves_classification_required() {
        let handle = CutoutSessionStateHandle::new();
        let token = absent_vesc_application(&handle, "controller-a");
        let before = handle.device_session_snapshot();
        assert_eq!(
            handle.select_connection_vehicle_kind(token, MobileVehicleKindDto::Eskate, 1),
            Err(MobileVehicleSelectionError::PersistenceUnavailable)
        );
        assert_eq!(handle.device_session_snapshot(), before);
    }

    #[test]
    fn vehicle_selection_commits_before_admission_and_rejects_stale_or_unknown_choices() {
        let temp_db = crate::test_support::TempRideDb::new("cutout-vehicle-choice");
        let database = temp_db.handle();
        let handle = CutoutSessionStateHandle::with_database(database.clone());
        let token = absent_vesc_application(&handle, "controller-a");
        let before = handle.device_session_snapshot();
        assert!(matches!(
            handle.select_connection_vehicle_kind(
                token.clone(),
                MobileVehicleKindDto::Eskate,
                u64::MAX
            ),
            Err(MobileVehicleSelectionError::Persistence { .. })
        ));
        assert_eq!(handle.device_session_snapshot(), before);
        assert_eq!(
            database
                .user_vehicle_kind("controller-a".to_owned())
                .unwrap(),
            None
        );
        assert_eq!(
            handle.select_connection_vehicle_kind(token.clone(), MobileVehicleKindDto::Unknown, 1),
            Err(MobileVehicleSelectionError::ConnectionUnavailable)
        );
        let selected = handle
            .select_connection_vehicle_kind(token.clone(), MobileVehicleKindDto::Eskate, 1)
            .unwrap();
        let identity = selected.identity.unwrap();
        assert_eq!(identity.vehicle_kind, MobileVehicleKindDto::Eskate);
        assert_eq!(
            identity.classification_requirement,
            MobileVehicleClassificationRequirementDto::Resolved
        );
        assert_eq!(
            identity.classification_provenance,
            MobileVehicleClassificationProvenanceDto::UserProvided
        );
        assert_eq!(identity.model, None);
        assert_eq!(
            database
                .user_vehicle_kind("controller-a".to_owned())
                .unwrap(),
            Some(MobileVehicleKindDto::Eskate)
        );
        handle.begin_connection_attempt("controller-b".to_owned(), 4_000);
        assert_eq!(
            handle.select_connection_vehicle_kind(token, MobileVehicleKindDto::Emoto, 2),
            Err(MobileVehicleSelectionError::ConnectionUnavailable)
        );
        assert_eq!(
            database
                .user_vehicle_kind("controller-a".to_owned())
                .unwrap(),
            Some(MobileVehicleKindDto::Eskate)
        );
        assert_eq!(
            database
                .user_vehicle_kind("controller-b".to_owned())
                .unwrap(),
            None
        );
        database.shutdown().unwrap();
    }

    fn veteran_frame_with_model_id(model_id: u16) -> Vec<u8> {
        let mut frame = vec![0_u8; 42];
        frame[..4].copy_from_slice(&[0xdc, 0x5a, 0x5c, 38]);
        frame[28..30].copy_from_slice(&(model_id * 1_000).to_be_bytes());
        frame
    }

    fn connected_capture_session() -> (
        std::sync::Arc<CutoutSessionStateHandle>,
        MobileConnectionAttemptTokenDto,
        Vec<u8>,
    ) {
        let handle = CutoutSessionStateHandle::new();
        let token = handle
            .begin_connection_attempt("NF2557".into(), 0)
            .token
            .unwrap();
        handle.connection_link_established(token.clone());
        let frame = veteran_frame_with_model_id(43);
        handle.observe_connection_notification(token.clone(), frame.clone());
        handle.resolve_device_session(token.clone(), true, 1);
        let linked = handle
            .ingest_device_session(
                token.clone(),
                MobileSessionInputDto {
                    service: Vec::new(),
                    kind: crate::MobileSessionInputKindDto::LinkUp,
                    monotonic_ms: crate::MobileMonotonicMillisDto { milliseconds: 1 },
                    max_write_len: None,
                    channel: Vec::new(),
                    bytes: Vec::new(),
                },
            )
            .expect("resolved decoder receives native link-up before notifications");
        assert!(linked.result.error.is_none());
        (handle, token, frame)
    }

    fn battery_frame(
        handle: &CutoutSessionStateHandle,
        token: &MobileConnectionAttemptTokenDto,
        speed: i16,
        at: u64,
    ) -> MobileDeviceSessionStepDto {
        let mut frame = veteran_frame_with_model_id(43);
        frame[6..8].copy_from_slice(&speed.to_be_bytes());
        handle
            .ingest_device_session(
                token.clone(),
                MobileSessionInputDto {
                    service: Vec::new(),
                    kind: crate::MobileSessionInputKindDto::Notification,
                    monotonic_ms: crate::MobileMonotonicMillisDto { milliseconds: at },
                    max_write_len: None,
                    channel: cutout_protocols::VETERAN_DATA_CHANNEL.as_bytes().to_vec(),
                    bytes: frame,
                },
            )
            .unwrap()
    }

    fn connect_battery(
        handle: &CutoutSessionStateHandle,
        id: &str,
    ) -> MobileConnectionAttemptTokenDto {
        let token = handle
            .begin_connection_attempt(id.to_owned(), 0)
            .token
            .unwrap();
        handle.connection_link_established(token.clone());
        handle.observe_connection_notification(token.clone(), veteran_frame_with_model_id(43));
        handle.resolve_device_session(token.clone(), true, 1);
        handle
            .ingest_device_session(
                token.clone(),
                MobileSessionInputDto {
                    service: Vec::new(),
                    kind: crate::MobileSessionInputKindDto::LinkUp,
                    monotonic_ms: crate::MobileMonotonicMillisDto { milliseconds: 1 },
                    max_write_len: None,
                    channel: Vec::new(),
                    bytes: Vec::new(),
                },
            )
            .unwrap();
        battery_frame(handle, &token, 0, 100);
        token
    }

    fn battery_draft(revision: u64) -> crate::MobileBatteryDraftDto {
        crate::MobileBatteryDraftDto {
            expected_revision: revision,
            watt_hours: String::new(),
            amp_hours: "10,5".to_owned(),
            nominal_volts: "74".to_owned(),
            variant_id: None,
            confirm_conflict: false,
        }
    }

    #[test]
    fn battery_restore_tracks_the_attempt_and_releases_failed_reads() {
        let handle = CutoutSessionStateHandle::new_demo_in_memory();
        let pending = handle
            .begin_connection_attempt("board".to_owned(), 0)
            .token
            .unwrap();
        assert!(
            handle
                .plan_battery_setup(pending, true)
                .restore_id
                .is_none()
        );
        let first = connect_battery(&handle, "board");
        let observe = || handle.plan_battery_setup(first.clone(), true);
        assert!(
            handle
                .plan_battery_setup(first.clone(), false)
                .restore_id
                .is_none()
        );
        let read = observe();
        assert!(!read.restored);
        let failed = read.restore_id.unwrap();
        assert!(observe().restore_id.is_none());
        handle.finish_battery_restore(first.clone(), failed);
        let retry = observe().restore_id.unwrap();
        handle.finish_battery_restore(first.clone(), failed);
        assert!(observe().restore_id.is_none());
        let next = connect_battery(&handle, "board");
        let read = handle
            .plan_battery_setup(next.clone(), true)
            .restore_id
            .unwrap();
        handle.finish_battery_restore(first.clone(), retry);
        handle.finish_battery_restore(first.clone(), read);
        assert!(observe().setup.is_none());
        assert!(
            handle
                .plan_battery_setup(next.clone(), true)
                .restore_id
                .is_none()
        );
        handle
            .restore_connection_battery_setup(next.clone())
            .unwrap();
        handle.finish_battery_restore(next.clone(), read);
        let loaded = handle.plan_battery_setup(next.clone(), true);
        assert!(loaded.restored);
        assert_eq!(loaded.setup.unwrap().pack_revision, 0);
        assert!(loaded.restore_id.is_none());
        handle
            .save_connection_battery_setup(next.clone(), battery_draft(0))
            .unwrap();
        let edited = handle.plan_battery_setup(next, true);
        assert!(edited.restored);
        assert_eq!(edited.setup.unwrap().saved_wh, Some(777));
        assert!(edited.restore_id.is_none());
    }

    #[test]
    fn battery_setup_reconnect_replacement_and_same_model_isolation() {
        use crate::MobileBatterySetupError as Error;
        let _guard = crate::test_support::lock_ride_database();
        let path = std::env::temp_dir().join(format!("battery-{}.sqlite", uuid::Uuid::new_v4()));
        let open = || crate::open_ride_database(path.to_string_lossy().into_owned()).unwrap();
        let db = open();
        for id in ["wheel-a", "wheel-b"] {
            db.upsert_garage_vehicle(crate::MobileGarageVehicleUpsertDto {
                platform_identifier: id.to_owned(),
                display_name: "Aero".to_owned(),
                nickname: None,
                vehicle_kind: MobileVehicleKindDto::ElectricUnicycle,
                last_connected_at_ms: 1,
                last_battery_percent: None,
                last_voltage_mv: None,
                last_odometer_mm: None,
                battery_observed_at_ms: None,
            })
            .unwrap();
        }
        let handle = CutoutSessionStateHandle::with_database(db.clone());
        let token = connect_battery(&handle, "wheel-a");
        let initial = handle
            .restore_connection_battery_setup(token.clone())
            .unwrap();
        assert_eq!(initial.capacity_wh, Some(1110));
        assert!(initial.can_edit);
        let saved = handle
            .save_connection_battery_setup(token.clone(), battery_draft(0))
            .unwrap();
        assert_eq!(saved.capacity_wh, Some(777));
        assert_eq!(saved.automatic_wh, Some(1110));
        assert_eq!(
            handle
                .connection_telemetry_snapshot(token.clone())
                .unwrap()
                .pack_capacity_wh,
            Some(777)
        );
        assert_eq!(
            battery_frame(&handle, &token, -100, 150)
                .telemetry
                .pack_capacity_wh,
            Some(777)
        );
        assert_eq!(
            handle.reset_connection_battery_setup(token.clone(), saved.revision),
            Err(Error::Moving)
        );
        battery_frame(&handle, &token, 0, 200);
        assert_eq!(
            handle.save_connection_battery_setup(token.clone(), battery_draft(0)),
            Err(Error::Stale)
        );
        let replaced = handle
            .save_connection_battery_setup(token.clone(), battery_draft(saved.revision))
            .unwrap();
        assert!(replaced.pack_revision > saved.pack_revision);
        let other = connect_battery(&handle, "wheel-b");
        assert_eq!(
            handle
                .restore_connection_battery_setup(other.clone())
                .unwrap()
                .capacity_wh,
            Some(1110)
        );
        assert_eq!(
            handle.restore_connection_battery_setup(token.clone()),
            Err(Error::Stale)
        );
        assert_eq!(
            handle.reset_connection_battery_setup(token, replaced.revision),
            Err(Error::Stale)
        );
        assert_eq!(
            handle.connection_battery_setup(other).unwrap().saved_wh,
            None
        );
        db.shutdown().unwrap();
        let reopened = open();
        let next = CutoutSessionStateHandle::with_database(reopened.clone());
        let attempt = connect_battery(&next, "wheel-a");
        assert_eq!(
            next.restore_connection_battery_setup(attempt.clone())
                .unwrap(),
            replaced
        );
        let reset = next
            .reset_connection_battery_setup(attempt.clone(), replaced.revision)
            .unwrap();
        assert_eq!(reset.saved_wh, None);
        assert_eq!(
            battery_frame(&next, &attempt, 0, 201)
                .telemetry
                .pack_capacity_wh,
            Some(1110)
        );
        reopened.shutdown().unwrap();
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn battery_setup_without_vesc_geometry_uses_fresh_zero_motor_speed() {
        let handle = CutoutSessionStateHandle::new_demo_in_memory();
        let token = absent_vesc_application(&handle, "unconfigured");
        let can_edit = || {
            handle
                .connection_battery_setup(token.clone())
                .unwrap()
                .can_edit
        };
        assert!(!can_edit());
        let stopped = || MobileSessionInputDto {
            service: Vec::new(),
            kind: crate::MobileSessionInputKindDto::Notification,
            monotonic_ms: crate::MobileMonotonicMillisDto { milliseconds: 3001 },
            max_write_len: None,
            channel: cutout_protocols::VESC_NOTIFY_CHANNEL.as_bytes().to_vec(),
            bytes: vec![2, 9, 50, 0, 0, 0, 128, 0, 0, 0, 0, 16, 181, 3],
        };
        handle
            .ingest_device_session(token.clone(), stopped())
            .unwrap();
        assert!(can_edit());
        let result = handle
            .save_connection_battery_setup(token.clone(), battery_draft(0))
            .unwrap();
        assert_eq!(result.capacity_wh, Some(777));
        let tick = MobileSessionInputDto {
            service: Vec::new(),
            kind: crate::MobileSessionInputKindDto::Tick,
            monotonic_ms: crate::MobileMonotonicMillisDto { milliseconds: 6002 },
            max_write_len: None,
            channel: Vec::new(),
            bytes: Vec::new(),
        };
        handle.ingest_device_session(token.clone(), tick).unwrap();
        assert!(!can_edit());
        let mut next = stopped();
        next.monotonic_ms.milliseconds = 6003;
        handle.ingest_device_session(token.clone(), next).unwrap();
        assert!(can_edit());
        let step = drivetrain_erpm(&handle, token.clone(), false, 6004);
        assert_eq!(step.telemetry.pack_capacity_wh, Some(777));
        assert!(!can_edit());
    }

    #[test]
    fn battery_setup_accepts_only_catalog_variants_and_one_input_basis() {
        use crate::MobileBatterySetupError as Error;
        let handle = CutoutSessionStateHandle::new_demo_in_memory();
        let token = connect_battery(&handle, "demo");
        let mut draft = battery_draft(0);
        draft.watt_hours = "800".to_owned();
        assert_eq!(
            handle.save_connection_battery_setup(token.clone(), draft.clone()),
            Err(Error::InvalidInput)
        );
        draft.amp_hours.clear();
        draft.nominal_volts.clear();
        let saved = handle
            .save_connection_battery_setup(token.clone(), draft.clone())
            .unwrap();
        assert_eq!(saved.capacity_wh, Some(800));
        draft.expected_revision = saved.revision;
        draft.watt_hours.clear();
        draft.variant_id = Some("unrelated".to_owned());
        assert_eq!(
            handle.save_connection_battery_setup(token.clone(), draft.clone()),
            Err(Error::InvalidInput)
        );
        draft.variant_id = Some(saved.candidates.first().unwrap().id.clone());
        let chosen = handle
            .save_connection_battery_setup(token.clone(), draft.clone())
            .unwrap();
        assert_eq!(chosen.selected_variant_id, draft.variant_id);
        assert_eq!(
            chosen.source,
            crate::MobileBatteryCapacitySourceDto::Variant
        );
        let real = CutoutSessionStateHandle::new();
        let same = connect_battery(&real, "demo");
        assert_eq!(
            real.save_connection_battery_setup(same.clone(), battery_draft(0)),
            Err(Error::Storage)
        );
        assert_eq!(real.connection_battery_setup(same).unwrap().saved_wh, None);
    }

    #[test]
    fn rated_capacity_reaches_live_and_reloaded_telemetry_only_for_the_same_attempt() {
        let (handle, token, frame) = connected_capture_session();
        let step = handle
            .ingest_device_session(
                token.clone(),
                MobileSessionInputDto {
                    service: Vec::new(),
                    kind: crate::MobileSessionInputKindDto::Notification,
                    monotonic_ms: crate::MobileMonotonicMillisDto { milliseconds: 100 },
                    max_write_len: None,
                    channel: cutout_protocols::VETERAN_DATA_CHANNEL.as_bytes().to_vec(),
                    bytes: frame,
                },
            )
            .unwrap();
        assert_eq!(step.telemetry.pack_capacity_wh, Some(1_110));
        assert_eq!(
            handle
                .connection_telemetry_snapshot(token.clone())
                .unwrap()
                .pack_capacity_wh,
            Some(1_110)
        );
        let _ = handle.begin_connection_attempt("another-device".into(), 101);
        assert!(handle.connection_telemetry_snapshot(token).is_none());
    }

    #[test]
    fn capture_admission_requires_current_complete_stationary_telemetry() {
        let (handle, token, frame) = connected_capture_session();
        let step = handle
            .ingest_device_session(
                token,
                MobileSessionInputDto {
                    service: Vec::new(),
                    kind: crate::MobileSessionInputKindDto::Notification,
                    monotonic_ms: crate::MobileMonotonicMillisDto { milliseconds: 100 },
                    max_write_len: None,
                    channel: cutout_protocols::VETERAN_DATA_CHANNEL.as_bytes().to_vec(),
                    bytes: frame,
                },
            )
            .expect("current notification is admitted");
        assert_eq!(
            step.capture_notification_evidence,
            MobileCaptureNotificationEvidenceDto::StationaryTelemetry,
        );
    }

    #[test]
    fn capture_admission_uses_signed_shared_threshold_on_each_current_frame() {
        let (handle, token, frame) = connected_capture_session();
        for (index, deci_kmh) in [-19_i16, -18, -17, 0, 17, 18, 19].into_iter().enumerate() {
            let mut bytes = frame.clone();
            bytes[6..8].copy_from_slice(&deci_kmh.to_be_bytes());
            let input = MobileSessionInputDto {
                service: Vec::new(),
                kind: crate::MobileSessionInputKindDto::Notification,
                monotonic_ms: crate::MobileMonotonicMillisDto {
                    milliseconds: 100 + index as u64,
                },
                max_write_len: None,
                channel: cutout_protocols::VETERAN_DATA_CHANNEL.as_bytes().to_vec(),
                bytes,
            };
            let step = handle.ingest_device_session(token.clone(), input).unwrap();
            assert_eq!(
                step.telemetry.speed.as_ref().unwrap().value.value,
                cutout_core::Speed::from_deci_kmh(i32::from(deci_kmh)).as_millimetres_per_second()
            );
            let expected = if cutout_core::Speed::from_deci_kmh(i32::from(deci_kmh)).is_moving() {
                MobileCaptureNotificationEvidenceDto::Unclassified
            } else {
                MobileCaptureNotificationEvidenceDto::StationaryTelemetry
            };
            assert_eq!(
                step.capture_notification_evidence, expected,
                "speed {deci_kmh}"
            );
        }
    }

    #[test]
    fn capture_admission_rejects_stale_disconnected_or_ambiguous_evidence() {
        let (handle, token, frame) = connected_capture_session();
        let input = MobileSessionInputDto {
            service: Vec::new(),
            kind: crate::MobileSessionInputKindDto::Notification,
            monotonic_ms: crate::MobileMonotonicMillisDto { milliseconds: 100 },
            max_write_len: None,
            channel: cutout_protocols::VETERAN_DATA_CHANNEL.as_bytes().to_vec(),
            bytes: frame,
        };
        let step = handle
            .lock_inner()
            .ingest(&token.into(), &input.clone().into())
            .unwrap();
        assert_eq!(
            step.notification_framing,
            cutout_protocols::NotificationFramingEvidence::EmptyBoundaries
        );
        assert_eq!(
            capture_notification_evidence(&input, &step),
            MobileCaptureNotificationEvidenceDto::StationaryTelemetry,
            "{step:#?}"
        );
        let mut stale = step.clone();
        stale.telemetry.speed_observed_at_ms = Some(cutout_core::MonotonicTimestamp::new(99));
        let mut missing = step.clone();
        missing.telemetry.speed = None;
        let mut inferred = step.clone();
        inferred.telemetry.speed.as_mut().unwrap().quality = cutout_core::ValueQuality::Inferred;
        let mut estimated = step.clone();
        estimated.telemetry.speed.as_mut().unwrap().source = cutout_core::ValueSource::Estimated;
        let mut disconnected = step.clone();
        disconnected.session.connection.transport =
            cutout_core::ConnectionTransportState::Disconnected;
        let mut unverified = step.clone();
        unverified.session.connection.readiness = cutout_core::ConnectionReadiness::Pending;
        let mut no_token = step.clone();
        no_token.session.connection.token = None;
        let mut unknown_framing = step.clone();
        unknown_framing.notification_framing =
            cutout_protocols::NotificationFramingEvidence::Unclassified;
        let mut ambiguous = step.clone();
        ambiguous.result.outputs.extend(step.result.outputs.clone());
        for rejected in [
            stale,
            missing,
            inferred,
            estimated,
            disconnected,
            unverified,
            no_token,
            unknown_framing,
            ambiguous,
        ] {
            assert_eq!(
                capture_notification_evidence(&input, &rejected),
                MobileCaptureNotificationEvidenceDto::Unclassified
            );
        }
    }

    #[test]
    fn capture_admission_keeps_notifications_with_pending_parser_bytes() {
        let (handle, token, frame) = connected_capture_session();
        let notification = |at, bytes| MobileSessionInputDto {
            service: Vec::new(),
            kind: crate::MobileSessionInputKindDto::Notification,
            monotonic_ms: crate::MobileMonotonicMillisDto { milliseconds: at },
            max_write_len: None,
            channel: cutout_protocols::VETERAN_DATA_CHANNEL.as_bytes().to_vec(),
            bytes,
        };
        let fragment = handle
            .ingest_device_session(token.clone(), notification(100, frame[..4].to_vec()))
            .unwrap();
        assert_eq!(
            fragment.capture_notification_evidence,
            MobileCaptureNotificationEvidenceDto::Unclassified
        );
        let after_fragment = handle
            .ingest_device_session(token.clone(), notification(101, frame.clone()))
            .unwrap();
        assert!(after_fragment.telemetry.speed.is_some());
        assert_eq!(
            after_fragment.capture_notification_evidence,
            MobileCaptureNotificationEvidenceDto::Unclassified
        );
        let mut frame_and_partial = frame.clone();
        frame_and_partial.extend_from_slice(&frame[..4]);
        let trailing = handle
            .ingest_device_session(token.clone(), notification(102, frame_and_partial))
            .unwrap();
        assert!(trailing.telemetry.speed.is_some());
        assert_eq!(
            trailing.capture_notification_evidence,
            MobileCaptureNotificationEvidenceDto::Unclassified
        );
        let after_trailing = handle
            .ingest_device_session(token, notification(103, frame))
            .unwrap();
        assert_eq!(
            after_trailing.capture_notification_evidence,
            MobileCaptureNotificationEvidenceDto::Unclassified
        );
    }

    #[test]
    fn falcon_detection_admits_reported_model_with_its_settings_profile() {
        let handle = CutoutSessionStateHandle::new();
        let token = handle
            .begin_connection_attempt("falcon-a".into(), 0)
            .token
            .unwrap();
        handle.connection_link_established(token.clone());
        handle.observe_connection_advertisement(token.clone(), Some(b"GotWay_002441".to_vec()));
        // Fragment boundaries from the physical Falcon's connection capture.
        let notifications: &[&[u8]] = &[
            &[
                90, 90, 90, 90, 85, 170, 0, 75, 0, 0, 3, 214, 0, 0, 0, 0, 19, 136, 0, 0,
            ],
            &[
                0, 0, 1, 3, 90, 90, 90, 90, 85, 170, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
            ],
            &[
                0, 0, 0, 0, 0, 0, 3, 3, 90, 90, 90, 90, 85, 170, 0, 0, 0, 0, 73, 1,
            ],
            &[
                24, 223, 0, 45, 0, 0, 0, 0, 0, 18, 4, 24, 90, 90, 90, 90, 85, 170, 255, 219,
            ],
            &[
                0, 147, 0, 30, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 7, 24, 90, 90, 90, 90,
            ],
        ];
        for bytes in notifications {
            handle.observe_connection_notification(token.clone(), bytes.to_vec());
            let pending = handle.resolve_device_session(token.clone(), false, 1_500);
            assert_eq!(
                pending.connection.readiness,
                crate::MobileConnectionReadinessDto::Pending
            );
        }
        handle.observe_begode_name_probe_for_attempt_at(token.clone(), 1_500);
        let still_detecting = handle.resolve_device_session(token.clone(), true, 2_000);
        assert_eq!(
            still_detecting.connection.readiness,
            crate::MobileConnectionReadinessDto::Pending,
            "a native completion callback cannot bypass an outstanding model query"
        );
        handle.observe_connection_notification(token.clone(), b"NAME:Falcon\r\n".to_vec());
        let candidate =
            handle.connection_admission_candidate("falcon-a".into(), "GotWay_002441".into(), false);
        assert_eq!(
            candidate.support,
            crate::DiscoveryCandidateSupport::Supported
        );
        let resolved = handle.resolve_device_session(token, true, 2_333);
        assert_eq!(resolved.identity.unwrap().model.as_deref(), Some("Falcon"));
        assert!(handle.settings().default_charge_profile.is_some());
        assert_ne!(handle.settings().setting_descriptors.len(), 0);
    }

    #[test]
    fn discovery_retains_each_detected_falcon_across_disconnect_and_advertisement_refresh() {
        let handle = CutoutSessionStateHandle::new();
        for (id, name) in [("A", "GotWay_002441"), ("B", "GotWay_002442")] {
            let observation = crate::DiscoveryObservation {
                platform_identifier: id.into(),
                advertised_name: Some(name.as_bytes().to_vec()),
                advertised_service_uuids: vec![],
                manufacturer_data: vec![],
                rssi_dbm: Some(-60),
            };
            handle.observe_discovery(observation.clone());
            let token = handle.begin_connection_attempt(id.into(), 0).token.unwrap();
            handle.connection_link_established(token.clone());
            let mut frame = vec![0; 24];
            frame[..2].copy_from_slice(&[0x55, 0xaa]);
            frame[18..].copy_from_slice(&[0, 0x18, 0x5a, 0x5a, 0x5a, 0x5a]);
            handle.observe_connection_notification(token.clone(), frame);
            handle.observe_connection_notification(token, b"NAME:Falcon\r\n".to_vec());
            handle.disconnect_connection_attempt();
            handle.observe_discovery(observation);
        }
        let snapshot = handle.discovery_snapshot();
        assert_eq!(snapshot.picker_candidates.len(), 2);
        for (id, name) in [("A", "GotWay_002441"), ("B", "GotWay_002442")] {
            let row = snapshot
                .picker_candidates
                .iter()
                .find(|row| row.platform_identifier == id)
                .unwrap();
            assert_eq!(row.display_name, "Begode Falcon");
            assert!(row.detail.contains(name));
            assert_eq!(
                row.electric_unicycle_model,
                Some(crate::DiscoveryElectricUnicycleModel::Falcon)
            );
        }
        // Retained discovery evidence is not admission evidence for a new connection.
        let token = handle
            .begin_connection_attempt("A".into(), 1)
            .token
            .unwrap();
        let pending = handle.resolve_device_session(token, false, 2);
        assert!(pending.identity.is_none());
    }

    #[test]
    fn picker_selection_cannot_reassign_another_connections_detected_identity() {
        let handle = CutoutSessionStateHandle::new();
        for id in ["A", "B"] {
            handle.observe_discovery(crate::DiscoveryObservation {
                platform_identifier: id.into(),
                advertised_name: Some(id.as_bytes().to_vec()),
                advertised_service_uuids: vec![],
                manufacturer_data: vec![],
                rssi_dbm: None,
            });
        }
        let token = handle
            .begin_connection_attempt("A".into(), 0)
            .token
            .unwrap();
        handle.observe_connection_notification(token, b"NAME:Falcon\r\n".to_vec());
        handle.select_discovered_platform("B".into());
        let snapshot = handle.discovery_snapshot();
        assert_eq!(snapshot.picker_candidates.len(), 1);
        assert_eq!(snapshot.picker_candidates[0].platform_identifier, "A");
        handle.begin_connection_attempt("B".into(), 1);
        assert_eq!(
            handle.discovery_snapshot().picker_candidates[0].platform_identifier,
            "A"
        );
    }

    #[test]
    fn discovery_preserves_detection_when_transport_ends_or_conflicts() {
        for conflicting_reply in [None, Some(VESC_REPLY)] {
            let handle = CutoutSessionStateHandle::new();
            handle.observe_discovery(crate::DiscoveryObservation {
                platform_identifier: "A".into(),
                advertised_name: Some(b"GotWay_002441".to_vec()),
                advertised_service_uuids: vec![],
                manufacturer_data: vec![],
                rssi_dbm: None,
            });
            let token = handle
                .begin_connection_attempt("A".into(), 0)
                .token
                .unwrap();
            handle.connection_link_established(token.clone());
            let mut frame = vec![0; 24];
            frame[..2].copy_from_slice(&[0x55, 0xaa]);
            frame[18..].copy_from_slice(&[0, 0x18, 0x5a, 0x5a, 0x5a, 0x5a]);
            handle.observe_connection_notification(token.clone(), frame);
            handle.observe_connection_notification(token.clone(), b"NAME:Falcon\r\n".to_vec());
            handle.resolve_device_session(token.clone(), false, 1);
            let expected = if let Some(bytes) = conflicting_reply {
                handle.observe_connection_notification(token, bytes.to_vec());
                crate::DiscoveryCandidateSupport::Conflicting
            } else {
                handle.connection_link_down(token);
                crate::DiscoveryCandidateSupport::Supported
            };
            let candidates = handle.discovery_snapshot().picker_candidates;
            assert_eq!(candidates.len(), 1);
            assert_eq!(candidates[0].support, expected);
            assert!(handle.device_session_snapshot().identity.is_none());
        }
    }

    #[test]
    fn detection_event_passive_silence_and_early_timer_keep_vesc_eligible() {
        use MobileDetectionActionDto as Action;
        use MobileDetectionEventDto as Event;
        let handle = CutoutSessionStateHandle::new();
        let token = handle
            .begin_connection_attempt("board".into(), 0)
            .token
            .unwrap();
        handle.connection_link_established(token.clone());
        for event in [Event::ProbeFinished, Event::Deadline] {
            let outcome = handle.advance_connection_detection(token.clone(), event, 10);
            assert_eq!(outcome.action, Action::Pending);
            assert!(outcome.session.identity.is_none());
        }
        handle.observe_connection_notification(token.clone(), VESC_REPLY.to_vec());
        let verified = handle.advance_connection_detection(token.clone(), Event::Evidence, 30);
        assert_eq!(verified.action, Action::Verified);
        assert_eq!(
            verified.session.identity.as_ref().unwrap().protocol,
            MobileProtocolFamilyDto::Vesc
        );
        let late = handle.advance_connection_detection(token, Event::Deadline, 60_000);
        assert_eq!(late.action, Action::Ignored);
        assert_eq!(late.session, verified.session);
    }

    #[test]
    fn detection_event_old_generation_cannot_expire_or_admit_replacement() {
        use MobileDetectionEventDto as Event;
        let handle = CutoutSessionStateHandle::new();
        let old = handle
            .begin_connection_attempt("board".into(), 0)
            .token
            .unwrap();
        let next = handle.begin_connection_attempt("board".into(), 100);
        for event in [Event::Evidence, Event::ProbeFinished, Event::Deadline] {
            let ignored = handle.advance_connection_detection(old.clone(), event, 60_000);
            assert_eq!(ignored.action, MobileDetectionActionDto::Ignored);
            assert_eq!(ignored.session.connection, next);
        }
    }

    #[test]
    fn detection_event_capture_verifies_the_decoder_without_opening_ride() {
        let handle = CutoutSessionStateHandle::new();
        handle.set_device_connection_intent(crate::DeviceConnectionIntentDto::RecordOnly);
        let token = handle
            .begin_connection_attempt("board".into(), 0)
            .token
            .unwrap();
        handle.connection_link_established(token.clone());
        handle.observe_connection_notification(token.clone(), VESC_REPLY.to_vec());
        let outcome =
            handle.advance_connection_detection(token, MobileDetectionEventDto::Evidence, 1);
        assert_eq!(outcome.action, MobileDetectionActionDto::Verified);
        assert_eq!(
            outcome.session.identity.unwrap().protocol,
            MobileProtocolFamilyDto::Vesc
        );
        let view = handle.link_view();
        assert_eq!(view.stage, crate::MobileLinkStageDto::Capturing);
        assert!(!view.can_auto_pair);
        assert!(handle.is_record_only_connection());
        let captured = handle.apply_link_event(crate::MobileLinkEventDto::Progress {
            connection: view.session.connection,
            stage: crate::MobileLinkStageDto::Capturing,
        });
        assert!(captured.accepted);
        assert!(!captured.disconnect_unidentified);
        let _ = handle.disconnect_connection_attempt();
        assert!(!handle.is_record_only_connection());
    }

    #[test]
    fn detection_event_timeout_issues_one_effect_for_the_original_intent() {
        use crate::DeviceConnectionIntentDto as Intent;
        use MobileDetectionActionDto as Action;
        use MobileDetectionEventDto as Event;
        for (intent, expected) in [
            (Intent::Use, Action::RecordOnly),
            (Intent::Reconnect, Action::Retry),
        ] {
            let handle = CutoutSessionStateHandle::new();
            handle.set_device_connection_intent(intent);
            let attempt = handle.begin_connection_attempt("board".into(), 0);
            let token = attempt.token.unwrap();
            handle.connection_link_established(token.clone());
            let deadline = attempt.deadline_ms.unwrap();
            let first =
                handle.advance_connection_detection(token.clone(), Event::Deadline, deadline);
            assert_eq!(first.action, expected);
            handle.observe_connection_notification(token.clone(), VESC_REPLY.to_vec());
            for event in [Event::Deadline, Event::Evidence] {
                let late = handle.advance_connection_detection(token.clone(), event, deadline + 1);
                assert_eq!(late.action, Action::Ignored);
                assert_eq!(late.session, first.session);
            }
        }
    }

    #[test]
    fn expired_attempt_cannot_promote_from_late_protocol_reply() {
        let handle = CutoutSessionStateHandle::new();
        let attempt = handle
            .begin_connection_attempt("A".into(), 0)
            .token
            .unwrap();
        handle.expire_connection_attempt(attempt.clone(), 15_000);
        handle.observe_connection_notification(attempt.clone(), VESC_REPLY.to_vec());
        let snapshot = handle.resolve_device_session(attempt.clone(), true, 15_000);
        assert_eq!(
            snapshot.connection.readiness,
            crate::MobileConnectionReadinessDto::RecordOnly
        );
        assert!(snapshot.identity.is_none());
        assert!(!handle.verified_connection_attempt_is_current(attempt));
    }

    #[test]
    fn verified_session_identity_is_retired_when_same_peripheral_is_retried() {
        let handle = CutoutSessionStateHandle::new();
        let old = handle
            .begin_connection_attempt("A".into(), 0)
            .token
            .unwrap();
        handle.connection_link_established(old.clone());
        handle.observe_connection_notification(old.clone(), VESC_REPLY.to_vec());
        let verified = handle.resolve_device_session(old.clone(), false, 0);
        assert_eq!(
            verified.identity.unwrap().vehicle_kind,
            MobileVehicleKindDto::Unknown
        );
        assert!(handle.verified_connection_attempt_is_current(old.clone()));
        let next = handle.begin_connection_attempt("A".into(), 1);
        assert!(handle.device_session_snapshot().identity.is_none());
        let late = handle.resolve_device_session(old, true, 1);
        assert_eq!(late.connection, next);
        assert!(late.identity.is_none());
    }

    #[test]
    fn old_native_notification_cannot_supply_replacement_protocol_identity() {
        let handle = CutoutSessionStateHandle::new();
        let old = handle
            .begin_connection_attempt("A".into(), 0)
            .token
            .unwrap();
        let current = handle
            .begin_connection_attempt("B".into(), 1)
            .token
            .unwrap();
        assert!(
            handle
                .observe_connection_notification(old, VESC_REPLY.to_vec())
                .is_none()
        );
        let snapshot = handle.resolve_device_session(current, false, 1);
        assert!(snapshot.identity.is_none());
        assert_eq!(
            snapshot.connection.readiness,
            crate::MobileConnectionReadinessDto::Pending
        );
    }

    #[test]
    fn delayed_timer_delivery_does_not_extend_identification_deadline() {
        let handle = CutoutSessionStateHandle::new();
        let token = handle
            .begin_connection_attempt("A".into(), 0)
            .token
            .unwrap();
        handle.observe_connection_notification(token.clone(), VESC_REPLY.to_vec());
        let snapshot = handle.resolve_device_session(token, true, 15_000);
        assert_eq!(
            snapshot.connection.readiness,
            crate::MobileConnectionReadinessDto::RecordOnly
        );
        assert!(snapshot.identity.is_none());
    }

    #[test]
    fn supported_veteran_model_can_admit_a_pending_attempt_from_detection_evidence() {
        let handle = CutoutSessionStateHandle::new();
        let token = handle
            .begin_connection_attempt("NF2557".into(), 0)
            .token
            .unwrap();
        handle.connection_link_established(token.clone());
        handle.observe_connection_notification(token.clone(), veteran_frame_with_model_id(43));

        let candidate =
            handle.connection_admission_candidate("NF2557".into(), "NF2557".into(), false);
        assert_eq!(
            candidate.support,
            crate::DiscoveryCandidateSupport::Supported
        );
        assert_eq!(
            candidate.electric_unicycle_model,
            Some(crate::DiscoveryElectricUnicycleModel::Aero)
        );

        let snapshot = handle.resolve_device_session(token.clone(), true, 1);
        assert_eq!(
            snapshot.connection.readiness,
            crate::MobileConnectionReadinessDto::Verified
        );
        assert_eq!(
            snapshot.identity.unwrap().model.as_deref(),
            Some("NOSFET Aero")
        );
        assert!(handle.verified_connection_attempt_is_current(token));
    }

    #[test]
    fn veteran_unknown_wire_model_does_not_inherit_aero_identity() {
        let handle = CutoutSessionStateHandle::new();
        let token = handle
            .begin_connection_attempt("unknown-veteran".into(), 0)
            .token
            .unwrap();
        handle.connection_link_established(token.clone());
        handle.observe_connection_notification(token.clone(), veteran_frame_with_model_id(41));

        let candidate = handle.connection_admission_candidate(
            "unknown-veteran".into(),
            "unknown-veteran".into(),
            false,
        );
        assert_eq!(
            candidate.support,
            crate::DiscoveryCandidateSupport::ProbeRecommended
        );
        assert_eq!(candidate.electric_unicycle_model, None);

        let snapshot = handle.resolve_device_session(token.clone(), true, 1);
        let identity = snapshot.identity.expect("validated Veteran protocol");
        assert_eq!(
            identity.protocol,
            MobileProtocolFamilyDto::VeteranLeaperkimNosfet
        );
        assert_eq!(
            identity.vehicle_kind,
            MobileVehicleKindDto::ElectricUnicycle
        );
        assert_eq!(identity.model, None);
        let setup = handle.connection_battery_setup(token).unwrap();
        assert_eq!(setup.capacity_wh, None);
        assert_eq!(setup.candidates, []);
    }

    #[test]
    fn veteran_model_identity_waits_for_a_complete_reassembled_frame() {
        let handle = CutoutSessionStateHandle::new();
        let token = handle
            .begin_connection_attempt("fragmented-veteran".into(), 0)
            .token
            .unwrap();
        handle.connection_link_established(token.clone());
        let frame = veteran_frame_with_model_id(43);
        handle.observe_connection_notification(token.clone(), frame[..8].to_vec());

        let partial = handle.resolve_device_session(token.clone(), false, 1);
        assert!(partial.identity.is_none());
        assert!(handle.connection_battery_setup(token.clone()).is_none());
        assert_eq!(
            handle
                .connection_admission_candidate(
                    "fragmented-veteran".into(),
                    "fragmented-veteran".into(),
                    false,
                )
                .electric_unicycle_model,
            None
        );

        handle.observe_connection_notification(token.clone(), frame[8..].to_vec());
        let complete = handle.resolve_device_session(token.clone(), true, 2);
        assert_eq!(
            complete.identity.unwrap().model.as_deref(),
            Some("NOSFET Aero")
        );
        assert_eq!(
            handle.connection_battery_setup(token).unwrap().capacity_wh,
            Some(1_110)
        );
    }

    fn assert_stale_ingest_loses_to_clear(
        clear_op: impl FnOnce(&CutoutSessionStateHandle) + Send + 'static,
    ) {
        let (handle, token, bms_input) = crate::demo_device::verified_euc_bms_fixture();
        handle.clear_bms_snapshot();
        assert_eq!(handle.bms_snapshot(), None);

        let (paused_tx, paused_rx) = std::sync::mpsc::channel();
        let (resume_tx, resume_rx) = std::sync::mpsc::channel();

        let ingest_handle = std::sync::Arc::clone(&handle);
        let ingest_thread = std::thread::spawn(move || {
            crate::bms_snapshot_test_hooks::set_before_record(Box::new(move || {
                paused_tx.send(()).expect("signal ingest paused");
                resume_rx.recv().expect("wait for ingest resume");
            }));
            ingest_handle.ingest_device_session(token, bms_input)
        });

        paused_rx.recv().expect("ingest thread reached BMS write");

        // While the ingest thread is paused at the BMS write boundary:
        // - If `inner` was released (bug), clear runs immediately and finishes before ingest
        //   resumes, so the resumed ingest deterministically overwrites the cleared snapshot.
        // - If `inner` is still held (fix), signal resume before calling clear so clear blocks
        //   until ingest finishes writing and releases `inner`, avoiding deadlock.
        let inner_unlocked = handle.inner.try_lock().is_ok();
        let clear_handle = std::sync::Arc::clone(&handle);
        let clear_thread = std::thread::spawn(move || {
            if inner_unlocked {
                clear_op(&clear_handle);
                resume_tx.send(()).expect("resume ingest after clear");
            } else {
                resume_tx.send(()).expect("resume ingest before clear");
                clear_op(&clear_handle);
            }
        });

        let step = ingest_thread.join().expect("ingest thread join");
        clear_thread.join().expect("clear thread join");

        assert!(step.is_some(), "expected old ingest step to decode");
        assert_eq!(
            handle.bms_snapshot(),
            None,
            "stale ingest must not restore BMS snapshot after attempt change"
        );
        assert!(
            !inner_unlocked,
            "ingest_device_session must hold inner while recording latest_bms_snapshot"
        );
    }

    fn assert_clear_blocks_stale_ingest(
        clear_op: impl FnOnce(&CutoutSessionStateHandle) + Send + 'static,
    ) {
        let (handle, old_token, bms_input) = crate::demo_device::verified_euc_bms_fixture();
        assert!(
            handle.bms_snapshot().is_some(),
            "fixture should start with a populated BMS snapshot"
        );

        let (paused_tx, paused_rx) = std::sync::mpsc::channel();
        let (resume_tx, resume_rx) = std::sync::mpsc::channel();

        let clear_handle = std::sync::Arc::clone(&handle);
        let clear_thread = std::thread::spawn(move || {
            crate::bms_snapshot_test_hooks::set_after_clear(Box::new(move || {
                paused_tx.send(()).expect("signal clear paused");
                resume_rx.recv().expect("wait for clear resume");
            }));
            clear_op(&clear_handle);
        });

        paused_rx.recv().expect("clear thread cleared BMS snapshot");

        // While the clear thread is paused right after clearing latest_bms_snapshot:
        // - If `inner` is not yet held (bug), old-token ingest runs immediately and writes
        //   the old device's BMS snapshot back before the attempt changes.
        // - If `inner` is held (fix), signal resume before calling ingest so ingest blocks
        //   until the attempt change completes and then rejects the old token.
        let inner_unlocked = handle.inner.try_lock().is_ok();
        let ingest_handle = std::sync::Arc::clone(&handle);
        let ingest_thread = std::thread::spawn(move || {
            if inner_unlocked {
                let step = ingest_handle.ingest_device_session(old_token, bms_input);
                resume_tx.send(()).expect("resume clear after ingest");
                step
            } else {
                resume_tx.send(()).expect("resume clear before ingest");
                ingest_handle.ingest_device_session(old_token, bms_input)
            }
        });

        clear_thread.join().expect("clear thread join");
        let old_step = ingest_thread.join().expect("ingest thread join");

        assert_eq!(
            handle.bms_snapshot(),
            None,
            "old-token ingest must not repopulate BMS snapshot during clear"
        );
        assert!(
            old_step.is_none(),
            "old-token ingest must be rejected after clear finishes"
        );
        assert!(
            !inner_unlocked,
            "clear operation must hold inner while clearing latest_bms_snapshot"
        );
    }

    #[test]
    fn bms_snapshot_ingest_stores_current_attempt_and_rejects_old_token() {
        let (handle, old_token, bms_input) = crate::demo_device::verified_euc_bms_fixture();
        handle.clear_bms_snapshot();
        assert_eq!(handle.bms_snapshot(), None);

        let step = handle
            .ingest_device_session(old_token.clone(), bms_input.clone())
            .expect("current-attempt BMS ingest should decode");
        let expected = step
            .result
            .outputs
            .iter()
            .rev()
            .find_map(|output| output.bms_snapshot.clone())
            .expect("EUC selector-1 frame should carry a BMS snapshot");
        assert_eq!(handle.bms_snapshot(), Some(expected));

        let _ = handle.begin_connection_attempt("other-device".to_owned(), 30_000);
        assert_eq!(handle.bms_snapshot(), None);

        assert!(
            handle.ingest_device_session(old_token, bms_input).is_none(),
            "old-token ingest must be rejected"
        );
        assert_eq!(handle.bms_snapshot(), None);
    }

    #[test]
    fn bms_snapshot_stale_ingest_does_not_overwrite_after_begin_connection_attempt() {
        assert_stale_ingest_loses_to_clear(|handle| {
            let _ = handle.begin_connection_attempt("other-device".to_owned(), 30_000);
        });
    }

    #[test]
    fn bms_snapshot_stale_ingest_does_not_overwrite_after_disconnect_connection_attempt() {
        assert_stale_ingest_loses_to_clear(|handle| {
            let _ = handle.disconnect_connection_attempt();
        });
    }

    #[test]
    fn bms_snapshot_stale_ingest_does_not_overwrite_after_finish_transport_drain() {
        assert_stale_ingest_loses_to_clear(|handle| {
            let _ = handle.finish_transport_drain();
        });
    }

    #[test]
    fn bms_snapshot_begin_connection_attempt_clear_blocks_old_ingest() {
        assert_clear_blocks_stale_ingest(|handle| {
            let _ = handle.begin_connection_attempt("other-device".to_owned(), 30_000);
        });
    }

    #[test]
    fn bms_snapshot_disconnect_connection_attempt_clear_blocks_old_ingest() {
        assert_clear_blocks_stale_ingest(|handle| {
            let _ = handle.disconnect_connection_attempt();
        });
    }

    #[test]
    fn bms_snapshot_finish_transport_drain_clear_blocks_old_ingest() {
        assert_clear_blocks_stale_ingest(|handle| {
            let _ = handle.finish_transport_drain();
        });
    }
}
