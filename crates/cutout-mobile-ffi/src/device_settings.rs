//! Native settings records and conversions; validation and lifecycle live in Rust owners.

use cutout_core::{
    DeviceSettingSnapshot, DeviceSettingValue, SettingCommandStatus, SettingId,
    SettingTransportStatus,
};
use cutout_protocols::{
    DeviceSettingRequestError, DeviceSettingsSnapshot, SettingAccess, SettingApplyEffect,
    SettingCompletionStrategy, SettingControl, SettingDescriptor, SettingGroup, SettingUnit,
    SettingsRequestError, setting_number_format_fixed, setting_number_kph_to_mm_per_s,
    setting_number_parse_fixed, setting_number_slider_maximum, setting_number_slider_progress,
    setting_number_slider_value, setting_number_step,
};

use crate::{
    CutoutSessionStateHandle, MobileConnectionAttemptSnapshotDto, MobileConnectionAttemptTokenDto,
    MobileControlRefusalReasonDto, MobileDeviceSessionStepDto, MobileSettingValueSourceDto,
    MobileValueQualityDto, MobileValueSourceDto, MobileVerificationStatusDto,
};

macro_rules! setting_enum {
    ($mobile:ident, $core:ident, $description:literal, [$($variant:ident),+ $(,)?]) => {
        #[doc = $description]
        #[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
        pub enum $mobile { $(#[doc = "Corresponding shared domain variant."] $variant),+ }
        impl From<$core> for $mobile {
            // Keep the exhaustive FFI mapping visible so added variants remain reviewable.
            #[allow(clippy::too_many_lines)]
            fn from(value: $core) -> Self { match value { $($core::$variant => Self::$variant),+ } }
        }
        impl From<$mobile> for $core {
            // Keep the exhaustive FFI mapping visible so added variants remain reviewable.
            #[allow(clippy::too_many_lines)]
            fn from(value: $mobile) -> Self { match value { $($mobile::$variant => Self::$variant),+ } }
        }
    };
}

pub(super) use setting_enum;

setting_enum!(
    MobileSettingIdDto,
    SettingId,
    "Stable semantic setting identity.",
    [
        Headlight,
        HighBeam,
        TiltbackSpeed,
        PwmTiltback,
        PedalHardness,
        DisplayBrightness,
        DisplayUnits,
        BeeperVolumePercent,
        DynamicAssist,
        PedalDipCompensation,
        LateralTiltLimit,
        VoltageCorrection,
        ChargeLimitDiagnostic,
        HighSpeedMode,
        LowBatteryMode,
        TransportMode,
        SpeedAlarmThreshold,
        PedalAngle,
        RidingPreset,
        BrakeOverpressureAlarm,
        PedalMode,
        RollAngleMode,
        SpeedAlarmMode,
        MaximumSpeed,
        BeeperVolumeLevel,
        LightingPattern,
        AccelerationAssist,
        Taillight,
        AutoShutdownRemaining,
        ChargeMode,
        PowerOffDelay,
        PushbackDutyAngle,
        PushbackDutySpeed,
        PushbackReturnSpeed,
        PushbackDutyBeepEnabled,
        PushbackPersistentFatalError,
        PushbackHighVoltageAngle,
        PushbackHighVoltageSpeed,
        PushbackLowVoltageAngle,
        PushbackLowVoltageSpeed,
        HapticsDutyFrequency,
        HapticsDutyStrength,
        HapticsErrorFrequency,
        HapticsErrorStrength,
        HapticsVibrateFrequency,
        HapticsVibrateStrength,
        HapticsDutySolidOffset,
        HapticsCurrentThreshold,
        HapticsMinStrength,
        HapticsMaxStrengthSpeed,
        HapticsStrengthCurvature,
        RemoteReceiverType,
        RemoteInputDeadband,
        LightingOn,
        LightingHeadlightsOn,
        LightingHeadlightsTransition,
        LightingDirectionTransition,
        LightingLightsOffWhenLifted,
        LightingStatusOnFrontWhenLifted,
        LightingFrontMode,
        LightingFrontBrightness,
        LightingFrontColor1,
        LightingFrontColor2,
        LightingFrontSpeed,
        LightingRearMode,
        LightingRearBrightness,
        LightingRearColor1,
        LightingRearColor2,
        LightingRearSpeed,
        LightingHeadlightsMode,
        LightingHeadlightsBrightness,
        LightingHeadlightsColor1,
        LightingHeadlightsColor2,
        LightingHeadlightsSpeed,
        LightingTaillightsMode,
        LightingTaillightsBrightness,
        LightingTaillightsColor1,
        LightingTaillightsColor2,
        LightingTaillightsSpeed,
        LightingStatusBrightnessHeadlightsOff,
        LightingStatusBrightnessHeadlightsOn,
        LightingStatusShowSensorsWhileRunning,
        LightingStatusMotorUtilizationThreshold,
        LightingStatusRedBarPercentage,
        LightingStatusIdleTimeout,
        LightingStatusIdleMode,
        LightingStatusIdleBrightness,
        LightingStatusIdleColor1,
        LightingStatusIdleColor2,
        LightingStatusIdleSpeed,
        PackageDisabled,
        PushbackHv,
        PushbackLv,
        SensorsAdcchannel1,
        SensorsAdcchannel2,
        SensorsSwapFootpadAdcs,
        SensorsFootFaultBeepEnabled,
        HardwareBeeperEnabled,
        LightingHardwareMode,
        LightingHardwarePin,
        LightingHardwarePinConfig,
        LightingHardwareStatusOrder,
        LightingHardwareStatusCount,
        LightingHardwareStatusColorOrder,
        LightingHardwareStatusReverse,
        LightingHardwareFrontOrder,
        LightingHardwareFrontCount,
        LightingHardwareFrontColorOrder,
        LightingHardwareFrontReverse,
        LightingHardwareRearOrder,
        LightingHardwareRearCount,
        LightingHardwareRearColorOrder,
        LightingHardwareRearReverse,
        BmsEnabled,
        BmsCellLvThreshold,
        BmsCellHvThreshold,
        BmsCellBalanceThreshold,
        BmsCellHtThreshold,
        BmsCellLtThreshold,
        BmsBmsHtThreshold,
        MotorDriveCurrentLimit,
        MotorBrakingCurrentLimit,
        BatteryCurrentOutLimit,
        BatteryCurrentInLimit,
        AbsoluteMotorCurrentLimit,
        InputVoltageMinimum,
        InputVoltageMaximum,
        BatteryCutbackStart,
        BatteryCutbackEnd,
        RegenerativeBatteryCutbackStart,
        RegenerativeBatteryCutbackEnd,
        FetTemperatureCutbackStart,
        FetTemperatureCutbackEnd,
        MotorTemperatureCutbackStart,
        MotorTemperatureCutbackEnd,
        MotorPowerOutLimit,
        RegenerativeMotorPowerLimit,
        MotorDriveCurrentLimitScale,
        MotorBrakingCurrentLimitScale,
        MotorPoleCount,
        MotorGearRatio,
        WheelDiameter,
        BatteryChemistry,
        BatterySeriesCellCount,
        BatteryCapacity,
        BmsType,
        BmsLimitMode,
        BmsTemperatureLimitingEnabled,
        BmsSocLimitingEnabled,
        BmsMinimumCellVoltageLimitingEnabled,
        BmsMaximumCellVoltageLimitingEnabled,
        BmsTemperatureLimitStart,
        BmsTemperatureLimitEnd,
        BmsSocLimitStart,
        BmsSocLimitEnd,
        BmsCellMinimumVoltageLimitStart,
        BmsCellMinimumVoltageLimitEnd,
        BmsCellMaximumVoltageLimitStart,
        BmsCellMaximumVoltageLimitEnd,
        BmsCanForwardMode,
        ControllerId,
        CommandTimeout,
        CommandTimeoutBrakeCurrent,
        CanStatusRate1,
        CanStatusRate2,
        CanBaudRate,
        CanMode,
        ApplicationToUse,
        KillSwitchMode,
        PpmControlMode,
        PpmHysteresis,
        PpmPulseStart,
        PpmPulseEnd,
        PpmPulseCenter,
        PpmSafeStart,
        PpmRampTimePositive,
        PpmRampTimeNegative,
        AdcControlMode,
        AdcHysteresis,
        AdcVoltageStart,
        AdcVoltageEnd,
        AdcVoltageMinimum,
        AdcVoltageMaximum,
        AdcSafeStart,
        AdcRampTimePositive,
        AdcRampTimeNegative,
        NunchukControlMode,
        NunchukHysteresis,
        NunchukRampTimePositive,
        NunchukRampTimeNegative,
        ImuType,
        ImuMode,
        ImuFilter,
        ImuSampleRate,
        ImuUseMagnetometer,
    ]
);
setting_enum!(
    MobileSettingTransportStatusDto,
    SettingTransportStatus,
    "Host transport evidence for the most recent setting request.",
    [Accepted, Queued, Submitted, Rejected, Cancelled]
);
setting_enum!(
    MobileSettingUnitDto,
    SettingUnit,
    "Physical unit and fixed-point interpretation.",
    [
        Percent,
        PwmDutyPercent,
        KilometresPerHour,
        Degrees,
        Level,
        Seconds,
        Minutes,
        Volts,
        Amperes,
        Hertz,
        DegreesPerSecond,
        Celsius,
        Scalar,
        Watts,
        Milliseconds,
        RevolutionsPerMinute,
        Millimetres,
        AmpHours,
        Raw
    ]
);
setting_enum!(
    MobileSettingGroupDto,
    SettingGroup,
    "Semantic section for native rendering.",
    [
        Limits,
        Riding,
        Interface,
        Modes,
        Diagnostics,
        Haptics,
        Lighting,
        Hardware,
        Remote,
        Battery
    ]
);
setting_enum!(
    MobileSettingApplyEffectDto,
    SettingApplyEffect,
    "Effect required after applying a setting.",
    [Immediate, RestartRequired, Unspecified]
);
setting_enum!(
    MobileSettingAccessDto,
    SettingAccess,
    "Static submission availability resolved by the protocol profile.",
    [Writable, Unverified, ReadOnly]
);
setting_enum!(
    MobileSettingCompletionStrategyDto,
    SettingCompletionStrategy,
    "Typed terminal completion rule for a settings request.",
    [SubmissionOnly, MatchingReadback]
);
setting_enum!(
    MobileSettingStatusDto,
    SettingCommandStatus,
    "Shared settings request lifecycle.",
    [
        Idle,
        WaitingForConfirmation,
        SentWithoutConfirmation,
        TimedOut,
        Confirmed,
        Refused,
        Failed
    ]
);

/// Semantic setting value; absence and explicit disabled state remain distinct.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileSettingValueDto {
    /// Explicit on/off.
    Boolean { value: bool },
    /// Quantity scaled by the descriptor's decimal precision.
    Number { value: i32 },
    /// Opaque semantic option identifier.
    Choice { id: u16 },
    /// Explicitly disabled functionality.
    Disabled,
}

impl From<DeviceSettingValue> for MobileSettingValueDto {
    fn from(value: DeviceSettingValue) -> Self {
        match value {
            DeviceSettingValue::Boolean(value) => Self::Boolean { value },
            DeviceSettingValue::Number(value) => Self::Number { value },
            DeviceSettingValue::Choice(id) => Self::Choice { id },
            DeviceSettingValue::Disabled => Self::Disabled,
        }
    }
}

impl From<MobileSettingValueDto> for DeviceSettingValue {
    fn from(value: MobileSettingValueDto) -> Self {
        match value {
            MobileSettingValueDto::Boolean { value } => Self::Boolean(value),
            MobileSettingValueDto::Number { value } => Self::Number(value),
            MobileSettingValueDto::Choice { id } => Self::Choice(id),
            MobileSettingValueDto::Disabled => Self::Disabled,
        }
    }
}

/// One readable setting option and its write availability.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileSettingChoiceDto {
    /// Stable semantic option identity.
    pub id: u16,
    /// Shared localization key.
    pub label_key: String,
    /// Whether the protocol permits choosing this value.
    pub writable: bool,
}

/// Native-neutral control shape with Rust-owned limits.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileSettingControlDto {
    /// Explicit on/off control.
    Boolean,
    /// Bounded fixed-point quantity.
    Number {
        minimum: i32,
        maximum: i32,
        step: i32,
        editor_step: i32,
        precision: u8,
        unit: MobileSettingUnitDto,
        can_disable: bool,
    },
    /// Closed readable option set.
    Choices {
        choices: Vec<MobileSettingChoiceDto>,
    },
    /// Diagnostic observation with no submission.
    ReadOnly,
}

impl From<SettingControl> for MobileSettingControlDto {
    fn from(value: SettingControl) -> Self {
        match value {
            SettingControl::Boolean => Self::Boolean,
            SettingControl::Number {
                minimum,
                maximum,
                step,
                editor_step,
                precision,
                unit,
                can_disable,
            } => Self::Number {
                minimum,
                maximum,
                step,
                editor_step,
                precision,
                unit: unit.into(),
                can_disable,
            },
            SettingControl::Choices(choices) => Self::Choices {
                choices: choices
                    .into_iter()
                    .map(|choice| MobileSettingChoiceDto {
                        id: choice.id,
                        label_key: choice.label_key.into(),
                        writable: choice.writable,
                    })
                    .collect(),
            },
            SettingControl::ReadOnly => Self::ReadOnly,
        }
    }
}

/// One semantic setting definition for generic mobile rendering.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileSettingDescriptorDto {
    /// Stable setting identity.
    pub id: MobileSettingIdDto,
    /// Shared localization key.
    pub label_key: String,
    /// Optional Rust-selected explanation for this control.
    pub help_key: Option<String>,
    /// Optional Rust-selected explanation of units or value meaning.
    pub value_semantics_key: Option<String>,
    /// Semantic presentation group.
    pub group: MobileSettingGroupDto,
    /// Stable order within the catalog.
    pub order: u16,
    /// Control shape and valid values.
    pub control: MobileSettingControlDto,
    /// Static submission availability.
    pub access: MobileSettingAccessDto,
    /// Write evidence, independent of availability and observed values.
    pub write_verification: MobileVerificationStatusDto,
    /// Typed terminal completion rule for an accepted request.
    pub completion: MobileSettingCompletionStrategyDto,
    /// Device effect after applying the setting.
    pub apply_effect: MobileSettingApplyEffectDto,
}

impl From<SettingDescriptor> for MobileSettingDescriptorDto {
    fn from(value: SettingDescriptor) -> Self {
        Self {
            id: value.id.into(),
            label_key: value.label_key.into(),
            help_key: value.help_key.map(Into::into),
            value_semantics_key: value.value_semantics_key.map(Into::into),
            group: value.group.into(),
            order: value.order,
            control: value.control.into(),
            access: value.access.into(),
            write_verification: value.write_verification.into(),
            completion: value.completion.into(),
            apply_effect: value.apply_effect.into(),
        }
    }
}

/// Original protocol measurement evidence, without upgrading its confidence.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileSettingEvidenceDto {
    /// Measurement source.
    pub source: MobileValueSourceDto,
    /// Measurement quality.
    pub quality: MobileValueQualityDto,
    /// Verification of the reported value.
    pub verification: MobileVerificationStatusDto,
}

/// An observed value and request lifecycle, kept separate.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileSettingSnapshotDto {
    /// Stable setting identity.
    pub id: MobileSettingIdDto,
    /// Current observation, absent when unknown.
    pub current: Option<MobileSettingValueDto>,
    /// Origin of the current observation.
    pub current_source: Option<MobileSettingValueSourceDto>,
    /// Original measured evidence when supplied by the protocol.
    pub evidence: Option<MobileSettingEvidenceDto>,
    /// Most recent protocol submission, distinct from current readback.
    pub requested: Option<MobileSettingValueDto>,
    /// Rust-generated identity required by host transport callbacks.
    pub request_id: Option<u64>,
    /// Shared request lifecycle.
    pub status: MobileSettingStatusDto,
    /// Host transport evidence, independent of wheel readback confirmation.
    pub transport: Option<MobileSettingTransportStatusDto>,
    /// Observation age at the snapshot timestamp.
    pub age_ms: Option<u64>,
    /// Protocol guard refusal, if any.
    pub refusal: Option<MobileControlRefusalReasonDto>,
}

impl From<DeviceSettingSnapshot> for MobileSettingSnapshotDto {
    fn from(value: DeviceSettingSnapshot) -> Self {
        Self {
            id: value.id.into(),
            current: value.current.map(|current| current.value.into()),
            current_source: value.current.map(|current| current.source.into()),
            evidence: value.measured.map(|measured| MobileSettingEvidenceDto {
                source: measured.source.into(),
                quality: measured.quality.into(),
                verification: measured.verification.into(),
            }),
            requested: value.requested.map(Into::into),
            request_id: value.request_id,
            status: value.status.into(),
            transport: value.transport.map(Into::into),
            age_ms: value.age.map(cutout_core::Quantity::as_milliseconds),
            refusal: value
                .refusal
                .map(|reason| cutout_core::ControlRefusalReasonDto::from(reason).into()),
        }
    }
}

/// Descriptor list paired with the connection that selected it.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileSettingsDescriptorSnapshotDto {
    /// Immutable admission and identity token.
    pub connection: MobileConnectionAttemptSnapshotDto,
    /// Whether this attempt authorizes source-backed validation writes.
    pub validation_authorized: bool,
    /// Protocol-selected controls.
    pub descriptors: Vec<MobileSettingDescriptorDto>,
}

/// Atomic settings publication from the shared session owner.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileDeviceSettingsSnapshotDto {
    /// Immutable admission and identity token.
    pub connection: MobileConnectionAttemptSnapshotDto,
    /// Latest accepted monotonic input time.
    pub at_ms: u64,
    /// Shared observed/requested state.
    pub settings: Vec<MobileSettingSnapshotDto>,
}

impl From<DeviceSettingsSnapshot> for MobileDeviceSettingsSnapshotDto {
    fn from(value: DeviceSettingsSnapshot) -> Self {
        Self {
            connection: (&value.connection).into(),
            at_ms: value.at.get(),
            settings: value.settings.into_iter().map(Into::into).collect(),
        }
    }
}

/// Complete generic settings publication from one connection-owner observation.
///
/// This is the UI facade. Protocol-specific descriptors, encodings, and
/// completion policy are projected into this semantic snapshot by the Rust
/// session owner; Swift does not select a protocol or interpret wire fields.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileSettingsDto {
    /// Attempt and readiness associated with every row.
    pub connection: MobileConnectionAttemptSnapshotDto,
    /// Whether this attempt authorizes source-backed validation writes.
    pub validation_authorized: bool,
    /// Owner timestamp used to calculate ages.
    pub at_ms: u64,
    /// Optional protocol-selected battery basis, preserving its original evidence.
    pub default_charge_profile: Option<crate::MobileChargeProfileDto>,
    /// Semantic controls available in this presentation mode.
    pub setting_descriptors: Vec<MobileSettingDescriptorDto>,
    /// Observed and requested setting state.
    pub settings: Vec<MobileSettingSnapshotDto>,
    /// Semantic actions available in this presentation mode.
    pub action_descriptors: Vec<crate::MobileDeviceActionDescriptorDto>,
    /// Procedure and momentary-action lifecycle state.
    pub actions: Vec<crate::MobileDeviceActionSnapshotDto>,
}

/// Semantic submission refusal before protocol execution.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error, uniffi::Error)]
pub enum MobileDeviceSettingRequestError {
    /// Current connection no longer permits this request.
    #[error("connection unavailable")]
    ConnectionUnavailable,
    /// A previous configuration update is still in progress.
    #[error("another setting is being updated")]
    Busy,
    /// A timed-out nonce-free configuration read still owns the reply slot.
    #[error("a configuration read is still pending; reconnect to retry")]
    ConfigurationReadRequiresReconnect,
    /// The selected device has no such control.
    #[error("setting unavailable")]
    Unavailable,
    /// This is a diagnostic observation.
    #[error("setting is read-only")]
    ReadOnly,
    /// This write requires explicit validation mode.
    #[error("setting write is unverified")]
    Unverified,
    /// The descriptor rejected this value.
    #[error("invalid setting value")]
    InvalidValue,
}

impl From<DeviceSettingRequestError> for MobileDeviceSettingRequestError {
    fn from(value: DeviceSettingRequestError) -> Self {
        match value {
            DeviceSettingRequestError::ConnectionUnavailable => Self::ConnectionUnavailable,
            DeviceSettingRequestError::Busy => Self::Busy,
            DeviceSettingRequestError::ConfigurationReadRequiresReconnect => {
                Self::ConfigurationReadRequiresReconnect
            }
            DeviceSettingRequestError::Profile(SettingsRequestError::Unavailable) => {
                Self::Unavailable
            }
            DeviceSettingRequestError::Profile(SettingsRequestError::ReadOnly) => Self::ReadOnly,
            DeviceSettingRequestError::Profile(SettingsRequestError::Unverified) => {
                Self::Unverified
            }
            DeviceSettingRequestError::Profile(SettingsRequestError::InvalidValue) => {
                Self::InvalidValue
            }
        }
    }
}

#[uniffi::export]
impl CutoutSessionStateHandle {
    /// Reads the complete generic settings presentation under the existing session lock.
    #[must_use]
    pub fn settings(&self) -> MobileSettingsDto {
        let inner = self.lock_inner();
        let settings: MobileDeviceSettingsSnapshotDto = inner.settings_snapshot().into();
        let actions = inner.actions_snapshot();
        let default_charge_profile =
            inner
                .default_charge_profile()
                .map(|profile| crate::MobileChargeProfileDto {
                    session_id: settings.connection.generation,
                    profile_id: profile.identity.get(),
                    capacity_milliamp_hours: profile.usable_capacity.as_milliamp_hours(),
                    capacity_source: profile.usable_capacity.source.into(),
                    verification: profile.usable_capacity.verification.into(),
                    charge_flow_verification: profile.charge_flow_verification.into(),
                });
        MobileSettingsDto {
            connection: settings.connection,
            validation_authorized: inner.validation_authorized(),
            default_charge_profile,
            at_ms: settings.at_ms,
            setting_descriptors: inner
                .settings_descriptors()
                .into_iter()
                .map(Into::into)
                .collect(),
            settings: settings.settings,
            action_descriptors: inner
                .action_descriptors()
                .into_iter()
                .map(Into::into)
                .collect(),
            actions: actions.actions.into_iter().map(Into::into).collect(),
        }
    }

    /// Projects semantic controls and their producing connection under one lock.
    #[must_use]
    pub fn settings_descriptors(&self) -> MobileSettingsDescriptorSnapshotDto {
        let inner = self.lock_inner();
        MobileSettingsDescriptorSnapshotDto {
            connection: inner.session_state().connection.snapshot().into(),
            validation_authorized: inner.validation_authorized(),
            descriptors: inner
                .settings_descriptors()
                .into_iter()
                .map(Into::into)
                .collect(),
        }
    }

    /// Projects observed/requested values and their producing connection atomically.
    #[must_use]
    pub fn settings_snapshot(&self) -> MobileDeviceSettingsSnapshotDto {
        self.lock_inner().settings_snapshot().into()
    }

    /// Changes validation authorization for exactly one current connection attempt.
    pub fn authorize_device_controls(&self, token: MobileConnectionAttemptTokenDto) -> bool {
        let token = token.into();
        self.lock_inner().authorize_validation(&token)
    }

    /// Revokes validation authorization for exactly one current connection attempt.
    pub fn revoke_device_controls(&self, token: MobileConnectionAttemptTokenDto) -> bool {
        let token = token.into();
        self.lock_inner().revoke_validation(&token)
    }

    /// Submits one semantic value through the protocol owner.
    ///
    /// # Errors
    ///
    /// Returns [`MobileDeviceSettingRequestError`] when the token or requested setting is not
    /// admitted by the Rust-owned protocol state.
    pub fn submit_setting(
        &self,
        token: MobileConnectionAttemptTokenDto,
        id: MobileSettingIdDto,
        value: MobileSettingValueDto,
        monotonic_ms: u64,
    ) -> Result<MobileDeviceSessionStepDto, MobileDeviceSettingRequestError> {
        let mut inner = self.lock_inner();
        inner
            .submit_setting(
                &token.into(),
                id.into(),
                value.into(),
                cutout_core::MonotonicTimestamp::new(monotonic_ms),
            )
            .map(Into::into)
            .map_err(Into::into)
    }

    /// Rust-owned next wakeup, excluding polling when native transport is backpressured.
    pub fn device_session_next_wakeup_at(
        &self,
        token: MobileConnectionAttemptTokenDto,
        can_poll: bool,
    ) -> Option<u64> {
        self.lock_inner()
            .next_wakeup_at(&token.into(), can_poll)
            .map(cutout_core::MonotonicTimestamp::get)
    }

    /// Advances setting deadlines without generating native polling writes.
    pub fn tick_setting_transport(
        &self,
        token: MobileConnectionAttemptTokenDto,
        monotonic_ms: u64,
    ) -> bool {
        self.lock_inner().tick_setting_transport(
            &token.into(),
            cutout_core::MonotonicTimestamp::new(monotonic_ms),
        )
    }

    /// Revalidates the Rust-owned setting authorization immediately before native submission.
    #[must_use]
    pub fn setting_transport_is_current(
        &self,
        token: MobileConnectionAttemptTokenDto,
        operation_id: u64,
        monotonic_ms: u64,
    ) -> bool {
        self.lock_inner().setting_transport_is_current(
            &token.into(),
            operation_id,
            cutout_core::MonotonicTimestamp::new(monotonic_ms),
        )
    }

    /// Checks that a correlated config read is still queued for this connection.
    #[must_use]
    pub fn setting_read_transport_is_current(
        &self,
        token: MobileConnectionAttemptTokenDto,
        operation_id: u64,
        monotonic_ms: u64,
    ) -> bool {
        self.lock_inner().setting_read_transport_is_current(
            &token.into(),
            operation_id,
            cutout_core::MonotonicTimestamp::new(monotonic_ms),
        )
    }

    /// Records host transport evidence for one accepted setting request.
    pub fn mark_setting_transport(
        &self,
        token: MobileConnectionAttemptTokenDto,
        id: MobileSettingIdDto,
        request_id: u64,
        status: MobileSettingTransportStatusDto,
        monotonic_ms: u64,
    ) -> bool {
        let token = token.into();
        let mut inner = self.lock_inner();
        inner.mark_setting_transport(
            &token,
            id.into(),
            request_id,
            status.into(),
            cutout_core::MonotonicTimestamp::new(monotonic_ms),
        )
    }

    /// Records a native queue/submission/failure receipt for a config read.
    pub fn mark_setting_read_transport(
        &self,
        token: MobileConnectionAttemptTokenDto,
        operation_id: u64,
        status: MobileSettingTransportStatusDto,
        monotonic_ms: u64,
    ) -> bool {
        self.lock_inner().mark_setting_read_transport(
            &token.into(),
            operation_id,
            status.into(),
            cutout_core::MonotonicTimestamp::new(monotonic_ms),
        )
    }
}

/// Formats a fixed-point setting integer as a plain decimal string.
#[uniffi::export]
#[must_use]
pub fn mobile_setting_format_fixed(value: i32, precision: u8) -> String {
    setting_number_format_fixed(value, precision)
}

/// Parses a trimmed fixed-point decimal string into raw `i32` units without floating-point loss.
#[uniffi::export]
#[must_use]
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI string inputs are owned"
)]
pub fn mobile_setting_parse_fixed(text: String, precision: u8) -> Option<i32> {
    setting_number_parse_fixed(&text, precision)
}

/// Returns the bounded `1..=10_000` slider tick maximum for a numeric setting range.
#[uniffi::export]
#[must_use]
pub fn mobile_setting_slider_maximum(minimum: i32, maximum: i32, editor_step: u32) -> u16 {
    setting_number_slider_maximum(minimum, maximum, editor_step)
}

/// Maps a numeric setting value onto the bounded `0..=slider_maximum` slider tick position.
#[uniffi::export]
#[must_use]
pub fn mobile_setting_slider_progress(
    minimum: i32,
    maximum: i32,
    editor_step: u32,
    value: i32,
) -> u16 {
    setting_number_slider_progress(minimum, maximum, editor_step, value)
}

/// Maps a slider tick position back to a bounded numeric setting value.
#[uniffi::export]
#[must_use]
pub fn mobile_setting_slider_value(
    minimum: i32,
    maximum: i32,
    editor_step: u32,
    progress: u16,
) -> i32 {
    setting_number_slider_value(minimum, maximum, editor_step, progress)
}

/// Steps a numeric setting along its wire lattice (`None` current represents Disabled -> minimum).
#[uniffi::export]
#[must_use]
pub fn mobile_setting_step_number(
    minimum: i32,
    maximum: i32,
    step: u32,
    editor_step: u32,
    current: Option<i32>,
    increasing: bool,
) -> i32 {
    setting_number_step(minimum, maximum, step, editor_step, current, increasing)
}

/// Converts a fixed-point `km/h` value (`value * 10^-precision`) to `mm/s` with half-away-from-zero rounding.
#[uniffi::export]
#[must_use]
pub fn mobile_setting_kph_to_mm_per_s(value: i32, precision: u8) -> Option<i32> {
    setting_number_kph_to_mm_per_s(value, precision)
}

#[cfg(test)]
mod tests {
    use super::*;

    const REFLOAT_DEFAULT_CONFIG: &[u8] = include_bytes!(
        "../../cutout-protocols/tests/fixtures/refloat-settings/refloat-1.3.0-default.bin"
    );
    const VESC_MOTOR_DEFAULT_CONFIG: &[u8] = include_bytes!(
        "../../cutout-protocols/tests/fixtures/vesc-settings/vesc-7.00-motor-default.bin"
    );
    const VESC_APP_DEFAULT_CONFIG: &[u8] = include_bytes!(
        "../../cutout-protocols/tests/fixtures/vesc-settings/vesc-7.00-app-default.bin"
    );
    const VESC_IDENTITY_REPLY: &[u8] = &[
        2, 20, 157, 7, 1, 2, 97, 98, 99, 49, 50, 51, 0, 117, 115, 101, 114, 104, 97, 115, 104, 0,
        38, 208, 3,
    ];
    const VESC_VALUES_REPLY: &[u8] = &[
        50, 0, 2, 161, 138, 0, 0, 0, 0, 0, 4, 0, 0, 3, 221, 1, 119, 255, 255, 170, 43, 0, 7,
    ];

    fn vesc_frame(payload: &[u8]) -> Vec<u8> {
        let mut frame = Vec::with_capacity(payload.len() + 6);
        if let Ok(length) = u8::try_from(payload.len()) {
            frame.extend_from_slice(&[2, length]);
        } else {
            frame.push(3);
            frame.extend_from_slice(&u16::try_from(payload.len()).unwrap().to_be_bytes());
        }
        frame.extend_from_slice(payload);
        frame.extend_from_slice(&cutout_protocols::crc16_xmodem(payload).to_be_bytes());
        frame.push(3);
        frame
    }

    fn refloat_info(package: &str, version: [u8; 3]) -> Vec<u8> {
        let mut app = vec![101, 0, 2, 0];
        let mut name = [0_u8; 20];
        name[..package.len()].copy_from_slice(package.as_bytes());
        app.extend_from_slice(&name);
        app.extend_from_slice(&version);
        app.extend_from_slice(&[0; 20]);
        app.extend_from_slice(&0_u32.to_be_bytes());
        app.extend_from_slice(&1_000_u32.to_be_bytes());
        app.extend_from_slice(&0_u32.to_be_bytes());
        app.push(0);
        let mut payload = vec![36];
        payload.extend_from_slice(&app);
        vesc_frame(&payload)
    }

    fn refloat_custom(command: u8, body: &[u8]) -> Vec<u8> {
        let mut payload = vec![36, 101, command];
        payload.extend_from_slice(body);
        vesc_frame(&payload)
    }

    fn parked_refloat_telemetry() -> [Vec<u8>; 2] {
        let ids = [
            2, 11, b'm', b'o', b't', b'o', b'r', b'.', b's', b'p', b'e', b'e', b'd', 9, b'i', b'm',
            b'u', b'.', b'p', b'i', b't', b'c', b'h', 0,
        ];
        let data = [0, 0, 0, 0, 0, 1, 2, 0, 0, 0, 0, 0, 0, 0];
        [refloat_custom(32, &ids), refloat_custom(31, &data)]
    }

    #[test]
    fn parked_refloat_realtime_keeps_footpad_history_without_a_live_alarm() {
        let (handle, token) = refloat_settings_handle(Some(("Refloat", [1, 3, 0])), None);
        for (stop, reason) in [
            (3, crate::MobileVescRideStopReasonDto::SwitchHalf),
            (4, crate::MobileVescRideStopReasonDto::SwitchFull),
        ] {
            // Realtime state 2 (ready), no pad contact, stopped, level board.
            let data = [0, 0, 0, 0, 0, stop, 2, 0, stop, 0, 0, 0, 0, 0];
            ingest(
                &handle,
                &token,
                10 + u64::from(stop),
                &refloat_custom(31, &data),
            );
            let snapshot = handle.connection_telemetry_snapshot(token.clone()).unwrap();
            assert_eq!(snapshot.vesc_stop_reason, Some(reason));
            assert_eq!(snapshot.operating_state, crate::RideOperatingState::Parked);
            assert_eq!(snapshot.footpad.unwrap().state, 0);
            assert!(!crate::mobile_ride_shows_footpad_stop(
                snapshot.operating_state,
                snapshot.speed.map(|speed| speed.value.value)
            ));
        }
    }

    fn frame_payload(frame: &[u8]) -> &[u8] {
        let (start, length) = match frame.first().copied() {
            Some(2) => (2, usize::from(frame[1])),
            Some(3) => (3, usize::from(u16::from_be_bytes([frame[1], frame[2]]))),
            _ => panic!("expected a VESC UART frame"),
        };
        &frame[start..start + length]
    }

    fn input(
        kind: crate::MobileSessionInputKindDto,
        at: u64,
        bytes: Vec<u8>,
    ) -> crate::MobileSessionInputDto {
        crate::MobileSessionInputDto {
            service: Vec::new(),
            kind,
            monotonic_ms: crate::MobileMonotonicMillisDto { milliseconds: at },
            max_write_len: None,
            channel: if kind == crate::MobileSessionInputKindDto::Notification {
                cutout_protocols::VESC_NOTIFY_CHANNEL.as_bytes().to_vec()
            } else {
                Vec::new()
            },
            bytes,
        }
    }

    fn ingest(
        handle: &CutoutSessionStateHandle,
        token: &MobileConnectionAttemptTokenDto,
        at: u64,
        frame: &[u8],
    ) {
        handle
            .ingest_device_session(
                token.clone(),
                input(
                    crate::MobileSessionInputKindDto::Notification,
                    at,
                    frame.to_vec(),
                ),
            )
            .expect("current connection ingests its protocol notification");
    }

    fn is_refloat_setting(id: MobileSettingIdDto) -> bool {
        matches!(
            id,
            MobileSettingIdDto::TiltbackSpeed
                | MobileSettingIdDto::PwmTiltback
                | MobileSettingIdDto::PushbackDutyAngle
                | MobileSettingIdDto::PushbackDutySpeed
                | MobileSettingIdDto::PushbackReturnSpeed
                | MobileSettingIdDto::PushbackDutyBeepEnabled
                | MobileSettingIdDto::PushbackPersistentFatalError
                | MobileSettingIdDto::PushbackHighVoltageAngle
                | MobileSettingIdDto::PushbackHighVoltageSpeed
                | MobileSettingIdDto::PushbackLowVoltageAngle
                | MobileSettingIdDto::PushbackLowVoltageSpeed
                | MobileSettingIdDto::HapticsDutyFrequency
                | MobileSettingIdDto::HapticsDutyStrength
                | MobileSettingIdDto::HapticsErrorFrequency
                | MobileSettingIdDto::HapticsErrorStrength
                | MobileSettingIdDto::HapticsVibrateFrequency
                | MobileSettingIdDto::HapticsVibrateStrength
                | MobileSettingIdDto::HapticsDutySolidOffset
                | MobileSettingIdDto::HapticsCurrentThreshold
                | MobileSettingIdDto::HapticsMinStrength
                | MobileSettingIdDto::HapticsMaxStrengthSpeed
                | MobileSettingIdDto::HapticsStrengthCurvature
                | MobileSettingIdDto::RemoteReceiverType
                | MobileSettingIdDto::RemoteInputDeadband
                | MobileSettingIdDto::LightingOn
                | MobileSettingIdDto::LightingHeadlightsOn
                | MobileSettingIdDto::LightingHeadlightsTransition
                | MobileSettingIdDto::LightingDirectionTransition
                | MobileSettingIdDto::LightingLightsOffWhenLifted
                | MobileSettingIdDto::LightingStatusOnFrontWhenLifted
                | MobileSettingIdDto::LightingFrontMode
                | MobileSettingIdDto::LightingFrontBrightness
                | MobileSettingIdDto::LightingFrontColor1
                | MobileSettingIdDto::LightingFrontColor2
                | MobileSettingIdDto::LightingFrontSpeed
                | MobileSettingIdDto::LightingRearMode
                | MobileSettingIdDto::LightingRearBrightness
                | MobileSettingIdDto::LightingRearColor1
                | MobileSettingIdDto::LightingRearColor2
                | MobileSettingIdDto::LightingRearSpeed
                | MobileSettingIdDto::LightingHeadlightsMode
                | MobileSettingIdDto::LightingHeadlightsBrightness
                | MobileSettingIdDto::LightingHeadlightsColor1
                | MobileSettingIdDto::LightingHeadlightsColor2
                | MobileSettingIdDto::LightingHeadlightsSpeed
                | MobileSettingIdDto::LightingTaillightsMode
                | MobileSettingIdDto::LightingTaillightsBrightness
                | MobileSettingIdDto::LightingTaillightsColor1
                | MobileSettingIdDto::LightingTaillightsColor2
                | MobileSettingIdDto::LightingTaillightsSpeed
                | MobileSettingIdDto::LightingStatusBrightnessHeadlightsOff
                | MobileSettingIdDto::LightingStatusBrightnessHeadlightsOn
                | MobileSettingIdDto::LightingStatusShowSensorsWhileRunning
                | MobileSettingIdDto::LightingStatusMotorUtilizationThreshold
                | MobileSettingIdDto::LightingStatusRedBarPercentage
                | MobileSettingIdDto::LightingStatusIdleTimeout
                | MobileSettingIdDto::LightingStatusIdleMode
                | MobileSettingIdDto::LightingStatusIdleBrightness
                | MobileSettingIdDto::LightingStatusIdleColor1
                | MobileSettingIdDto::LightingStatusIdleColor2
                | MobileSettingIdDto::LightingStatusIdleSpeed
                | MobileSettingIdDto::PackageDisabled
                | MobileSettingIdDto::PushbackHv
                | MobileSettingIdDto::PushbackLv
                | MobileSettingIdDto::SensorsAdcchannel1
                | MobileSettingIdDto::SensorsAdcchannel2
                | MobileSettingIdDto::SensorsSwapFootpadAdcs
                | MobileSettingIdDto::SensorsFootFaultBeepEnabled
                | MobileSettingIdDto::HardwareBeeperEnabled
                | MobileSettingIdDto::LightingHardwareMode
                | MobileSettingIdDto::LightingHardwarePin
                | MobileSettingIdDto::LightingHardwarePinConfig
                | MobileSettingIdDto::LightingHardwareStatusOrder
                | MobileSettingIdDto::LightingHardwareStatusCount
                | MobileSettingIdDto::LightingHardwareStatusColorOrder
                | MobileSettingIdDto::LightingHardwareStatusReverse
                | MobileSettingIdDto::LightingHardwareFrontOrder
                | MobileSettingIdDto::LightingHardwareFrontCount
                | MobileSettingIdDto::LightingHardwareFrontColorOrder
                | MobileSettingIdDto::LightingHardwareFrontReverse
                | MobileSettingIdDto::LightingHardwareRearOrder
                | MobileSettingIdDto::LightingHardwareRearCount
                | MobileSettingIdDto::LightingHardwareRearColorOrder
                | MobileSettingIdDto::LightingHardwareRearReverse
                | MobileSettingIdDto::BmsEnabled
                | MobileSettingIdDto::BmsCellLvThreshold
                | MobileSettingIdDto::BmsCellHvThreshold
                | MobileSettingIdDto::BmsCellBalanceThreshold
                | MobileSettingIdDto::BmsCellHtThreshold
                | MobileSettingIdDto::BmsCellLtThreshold
                | MobileSettingIdDto::BmsBmsHtThreshold
        )
    }
    fn refloat_settings_handle(
        package: Option<(&str, [u8; 3])>,
        config: Option<&[u8]>,
    ) -> (
        std::sync::Arc<CutoutSessionStateHandle>,
        MobileConnectionAttemptTokenDto,
    ) {
        let handle = CutoutSessionStateHandle::new();
        let token = handle
            .begin_connection_attempt("Refloat settings fixture".into(), 0)
            .token
            .unwrap();
        handle.connection_link_established(token.clone());
        handle.observe_connection_notification(token.clone(), VESC_IDENTITY_REPLY.to_vec());
        handle.resolve_device_session(token.clone(), false, 1);
        handle
            .ingest_device_session(
                token.clone(),
                input(crate::MobileSessionInputKindDto::LinkUp, 2, Vec::new()),
            )
            .expect("resolved VESC session accepts link-up");
        let mut firmware = vec![157, 7, 0, 0];
        firmware.extend_from_slice(b"abc123\0userhash\0");
        ingest(&handle, &token, 3, &vesc_frame(&firmware));
        if let Some((name, version)) = package {
            ingest(&handle, &token, 4, &refloat_info(name, version));
        }
        ingest(&handle, &token, 5, &vesc_frame(VESC_VALUES_REPLY));
        for (index, frame) in parked_refloat_telemetry().into_iter().enumerate() {
            ingest(&handle, &token, 6 + u64::try_from(index).unwrap(), &frame);
        }
        if let Some(config) = config {
            let mut response = vec![93, 0];
            response.extend_from_slice(config);
            ingest(&handle, &token, 8, &vesc_frame(&response));
        }
        if config.is_some() {
            let mut motor = vec![14];
            motor.extend_from_slice(VESC_MOTOR_DEFAULT_CONFIG);
            ingest(&handle, &token, 9, &vesc_frame(&motor));
            let mut app = vec![17];
            app.extend_from_slice(VESC_APP_DEFAULT_CONFIG);
            ingest(&handle, &token, 10, &vesc_frame(&app));
        }
        (handle, token)
    }

    fn controller_setup_reply(signature: u32, offset: usize, size: usize, ah: f32) -> Vec<u8> {
        // All offsets are relative to the serialized configuration, excluding command 14.
        let mut response = vec![0; size + 1];
        response[0] = 14;
        let motor = &mut response[1..];
        motor[..4].copy_from_slice(&signature.to_be_bytes());
        motor[offset] = 30;
        motor[offset + 1..offset + 5].copy_from_slice(&1.25_f32.to_be_bytes());
        motor[offset + 5..offset + 9].copy_from_slice(&0.279_125_f32.to_be_bytes());
        motor[offset + 9] = 0;
        motor[offset + 10] = 20;
        motor[offset + 11..offset + 15].copy_from_slice(&ah.to_be_bytes());
        response
    }

    #[test]
    fn stock_vesc_requests_motor_setup_through_native_read_admission() {
        use crate::MobileSessionInputKindDto::{LinkUp, Tick};
        let handle = CutoutSessionStateHandle::new();
        let token = handle
            .begin_connection_attempt("stock VESC".into(), 0)
            .token
            .unwrap();
        handle.connection_link_established(token.clone());
        handle.observe_connection_notification(token.clone(), VESC_IDENTITY_REPLY.to_vec());
        handle.resolve_device_session(token.clone(), false, 1);
        let query = handle
            .ingest_device_session(token.clone(), input(LinkUp, 2, vec![]))
            .unwrap()
            .result
            .outputs
            .into_iter()
            .find_map(|out| out.application_query)
            .unwrap();
        assert!(handle.mark_application_query_transport(
            token.clone(),
            query.query_id,
            0,
            1,
            crate::MobileApplicationQueryTransportStatusDto::Submitted,
            2
        ));
        let (operation_id, at) = (2_100..=4_000)
            .step_by(100)
            .find_map(|at| {
                let step = handle
                    .ingest_device_session(token.clone(), input(Tick, at, vec![]))
                    .unwrap();
                step.result
                    .outputs
                    .into_iter()
                    .find(|out| out.bytes == vesc_frame(&[14]))
                    .map(|out| {
                        (
                            out.operation_id.expect("automatic read has a transport ID"),
                            at,
                        )
                    })
            })
            .expect("stock VESC requests a setup after Refloat discovery");
        assert!(handle.setting_read_transport_is_current(token.clone(), operation_id, at));
        assert!(handle.mark_setting_read_transport(
            token.clone(),
            operation_id,
            MobileSettingTransportStatusDto::Submitted,
            at
        ));
        let response = controller_setup_reply(471_314_414, 456, 492, 10.5);
        ingest(&handle, &token, at + 1, &vesc_frame(&response));
        assert_eq!(
            handle
                .connection_telemetry_snapshot(token.clone())
                .unwrap()
                .pack_capacity_wh,
            Some(777)
        );
        assert_eq!(
            handle
                .connection_vesc_motor_configuration(token.clone())
                .unwrap()
                .drivetrain_draft
                .unwrap()
                .wheel_diameter_mm,
            "279.125"
        );
        assert!(handle.connection_vesc_drivetrain(token.clone()).is_none());
        assert!(!handle.setting_read_transport_is_current(token, operation_id, at + 2));
    }

    #[test]
    fn refloat_keeps_independent_tire_facts_when_energy_is_unavailable() {
        for (chemistry, series, ah) in [
            (0, 20, 0.0),
            (0, 20, -2.0),
            (0, 20, f32::INFINITY),
            (0, 20, f32::NAN),
            (0, 0, 10.5),
            (99, 20, 10.5),
        ] {
            let (handle, token) = refloat_settings_handle(Some(("Refloat", [1, 3, 0])), None);
            let mut response = controller_setup_reply(471_314_414, 456, 492, ah);
            let setup = &mut response[457..];
            setup[0] = 31; // Odd pole count cannot be a whole number of pairs.
            setup[9] = chemistry;
            setup[10] = series;
            ingest(&handle, &token, 10, &vesc_frame(&response));
            let facts = handle
                .connection_vesc_motor_configuration(token.clone())
                .unwrap();
            assert_eq!(facts.rated_pack_energy_wh, None);
            let draft = facts.drivetrain_draft.unwrap();
            assert_eq!(draft.wheel_diameter_mm, "279.125");
            assert_eq!(draft.motor_pole_pairs, "");
            assert_eq!(
                handle
                    .connection_telemetry_snapshot(token)
                    .unwrap()
                    .pack_capacity_wh,
                None
            );
        }
    }

    #[test]
    fn refloat_rejects_unknown_or_incomplete_setup_and_conflicting_pack_voltage() {
        let (handle, token) = refloat_settings_handle(Some(("Refloat", [1, 3, 0])), None);
        let unknown = controller_setup_reply(0x1234_5678, 456, 492, 10.5);
        let valid = controller_setup_reply(471_314_414, 456, 492, 10.5);
        ingest(&handle, &token, 10, &vesc_frame(&unknown));
        ingest(&handle, &token, 11, &vesc_frame(&valid[..471]));
        assert!(
            handle
                .connection_vesc_motor_configuration(token.clone())
                .is_none()
        );
        ingest(&handle, &token, 12, &vesc_frame(&valid));
        // A controller with the factory 3S setting on a 75 V pack cannot inform range.
        let mut default_cells = valid;
        default_cells[467] = 3;
        ingest(&handle, &token, 13, &vesc_frame(&default_cells));
        ingest(&handle, &token, 14, &vesc_frame(&[50, 0, 0, 1, 0, 2, 238]));
        let snapshot = handle.connection_telemetry_snapshot(token).unwrap();
        assert_eq!(snapshot.voltage.unwrap().value.value, 75_000);
        assert_eq!(snapshot.pack_capacity_wh, None);
        assert_eq!(snapshot.battery_level_estimated, None);
    }

    #[test]
    fn refloat_pack_and_tire_readback_reaches_ride_without_a_phone_profile() {
        // Both VESC 7 layouts, including the ADV200 OCV branch's extra four bytes.
        for (signature, offset, size) in
            [(1_470_992_211_u32, 452, 488), (471_314_414_u32, 456, 492)]
        {
            let (handle, token) = refloat_settings_handle(Some(("Refloat", [1, 3, 0])), None);
            assert!(
                handle
                    .connection_vesc_motor_configuration(token.clone())
                    .is_none()
            );
            let mut response = controller_setup_reply(signature, offset, size, 10.5);
            assert_eq!(
                handle
                    .device_session_snapshot()
                    .vesc_motor_configuration_revision,
                0
            );
            for (index, chunk) in vesc_frame(&response).chunks(20).enumerate() {
                ingest(&handle, &token, 10 + u64::try_from(index).unwrap(), chunk);
            }
            let revision = || {
                handle
                    .device_session_snapshot()
                    .vesc_motor_configuration_revision
            };
            assert_eq!(revision(), 1);
            ingest(&handle, &token, 40, &vesc_frame(&response));
            assert_eq!(revision(), 1);
            let setup = handle
                .connection_vesc_motor_configuration(token.clone())
                .unwrap();
            assert_eq!(setup.battery_type, crate::VescBatteryType::LiIon);
            assert_eq!(setup.series_cells, Some(20));
            assert_eq!(setup.configured_capacity_mah, Some(10_500));
            assert_eq!(setup.nominal_pack_voltage_mv, Some(74_000));
            assert_eq!(setup.rated_pack_energy_wh, Some(777));
            assert_eq!(setup.wheel_diameter_micrometres, Some(279_125));
            let draft = setup.drivetrain_draft.unwrap();
            assert_eq!(draft.wheel_diameter_mm, "279.125");
            assert_eq!(draft.motor_pole_pairs, "15");
            assert_eq!(draft.motor_to_wheel_ratio, "1.25");
            assert!(handle.connection_vesc_drivetrain(token.clone()).is_none());

            assert_refloat_range(&handle, &token);
            let current = handle.connection_telemetry_snapshot(token.clone()).unwrap();
            assert_eq!(current.pack_capacity_wh, Some(777));
            assert!(current.vesc_drivetrain_context.is_none());
            assert_eq!(revision(), 1);
            response[offset + 12..offset + 16].copy_from_slice(&12.0_f32.to_be_bytes());
            ingest(&handle, &token, 61_000, &vesc_frame(&response));
            assert_eq!(revision(), 2);
            assert_eq!(
                handle
                    .connection_vesc_motor_configuration(token.clone())
                    .unwrap()
                    .configured_capacity_mah,
                Some(12_000)
            );
            let _ = handle.begin_connection_attempt("different controller".into(), 65_000);
            assert_eq!(revision(), 0);
            assert!(handle.connection_vesc_motor_configuration(token).is_none());
        }
    }

    fn assert_refloat_range(
        handle: &CutoutSessionStateHandle,
        token: &MobileConnectionAttemptTokenDto,
    ) {
        // Selective input current, eRPM and input voltage (10 A, 6000 eRPM, 75 V).
        let mut values = vec![50, 0, 0, 1, 0x88];
        values.extend_from_slice(&1_000_i32.to_be_bytes());
        values.extend_from_slice(&6_000_i32.to_be_bytes());
        values.extend_from_slice(&750_i16.to_be_bytes());
        let tracker = crate::MobileRideEfficiencyTrackerHandle::new();
        for second in 0..=60 {
            let at = 50 + 1_000 * second;
            let telemetry = handle
                .ingest_device_session(
                    token.clone(),
                    input(
                        crate::MobileSessionInputKindDto::Notification,
                        at,
                        vesc_frame(&values),
                    ),
                )
                .unwrap()
                .telemetry;
            let capacity = telemetry.pack_capacity_wh;
            assert_eq!(capacity, Some(777));
            let speed = telemetry.speed.unwrap().value.value.unsigned_abs();
            let battery = telemetry.battery_level_estimated.unwrap().value.value;
            let measured_at = telemetry
                .battery_level_estimated_observed_at_ms
                .unwrap()
                .milliseconds;
            let (power, source) = crate::mobile_rider_dashboard_projection(telemetry.clone())
                .dashboard_metrics
                .into_iter()
                .find_map(|metric| match metric {
                    crate::MobileRiderDashboardMetricDescriptorDto::Power {
                        power: Some(power),
                        source,
                    } => Some((power, source)),
                    _ => None,
                })
                .expect("Ride receives power calculated from pack voltage and current");
            let _ = tracker.observe_horizon(
                crate::MobileHorizonPowerFlowInputDto {
                    power_milliwatts: Some(power.value),
                    power_source: source,
                    power_domain: telemetry.power_domain,
                    power_observed_at_ms: telemetry.power_observed_at_ms.map(|v| v.milliseconds),
                    reported_power_fallback_milliwatts: None,
                    reported_power_fallback_observed_at_ms: None,
                    battery_current: telemetry.battery_current.map(|v| v.value),
                    battery_current_observed_at_ms: telemetry
                        .battery_current_observed_at_ms
                        .map(|v| v.milliseconds),
                    voltage_observed_at_ms: telemetry
                        .voltage_observed_at_ms
                        .map(|v| v.milliseconds),
                    operating_state: telemetry.operating_state,
                    speed_mm_per_s: Some(speed),
                    speed_observed_at_ms: telemetry.speed_observed_at_ms.map(|v| v.milliseconds),
                    now_ms: at,
                },
                crate::MobileRideEfficiencyScopeDto {
                    attempt: Some(token.clone()),
                    vehicle_kind: crate::MobileVehicleKindDto::Onewheel,
                    pack_revision: None,
                    vesc_application: None,
                },
                telemetry.charge_mode.map(|v| v.value),
                Some(battery),
                capacity,
                Some(measured_at),
            );
        }
        let projection = tracker.projection(60_050, false);
        assert!(
            projection
                .estimated_range_meters
                .is_some_and(|metres| metres > 0)
        );
    }

    #[test]
    fn settings_facade_projects_refloat_and_firmware_configuration_controls() {
        let (handle, token) =
            refloat_settings_handle(Some(("Refloat", [1, 3, 0])), Some(REFLOAT_DEFAULT_CONFIG));
        let settings = handle.settings();
        assert_eq!(settings.connection.token, Some(token));
        assert_eq!(settings.setting_descriptors.len(), 166);
        assert_eq!(settings.settings.len(), 166);
        assert!(
            settings
                .setting_descriptors
                .iter()
                .any(|descriptor| { descriptor.id == MobileSettingIdDto::PwmTiltback })
        );
        assert!(
            settings
                .setting_descriptors
                .iter()
                .any(|descriptor| { descriptor.id == MobileSettingIdDto::MotorDriveCurrentLimit })
        );
        assert!(
            settings
                .setting_descriptors
                .iter()
                .any(|descriptor| { descriptor.id == MobileSettingIdDto::ControllerId })
        );
        assert!(
            settings
                .setting_descriptors
                .iter()
                .any(|descriptor| descriptor.id == MobileSettingIdDto::TiltbackSpeed)
        );
        let duty = settings
            .setting_descriptors
            .iter()
            .find(|descriptor| descriptor.id == MobileSettingIdDto::PwmTiltback)
            .unwrap();
        assert_eq!(
            duty.control,
            MobileSettingControlDto::Number {
                minimum: 0,
                maximum: 99,
                step: 1,
                editor_step: 1,
                precision: 0,
                unit: MobileSettingUnitDto::PwmDutyPercent,
                can_disable: true,
            }
        );
        assert_eq!(duty.apply_effect, MobileSettingApplyEffectDto::Immediate);
        let speed = settings
            .setting_descriptors
            .iter()
            .find(|descriptor| descriptor.id == MobileSettingIdDto::TiltbackSpeed)
            .unwrap();
        assert_eq!(
            speed.control,
            MobileSettingControlDto::Number {
                minimum: 50,
                maximum: 1_000,
                step: 10,
                editor_step: 50,
                precision: 1,
                unit: MobileSettingUnitDto::KilometresPerHour,
                can_disable: true,
            }
        );
        assert!(settings.default_charge_profile.is_none());
        assert_eq!(
            settings
                .settings
                .iter()
                .find(|setting| setting.id == MobileSettingIdDto::PwmTiltback)
                .unwrap()
                .current,
            Some(MobileSettingValueDto::Number { value: 80 })
        );
        assert_eq!(
            settings
                .settings
                .iter()
                .find(|setting| setting.id == MobileSettingIdDto::TiltbackSpeed)
                .unwrap()
                .current,
            Some(MobileSettingValueDto::Disabled)
        );
    }

    #[test]
    fn unsupported_refloat_identity_or_config_schema_removes_settings_catalog() {
        let (no_package, _) = refloat_settings_handle(None, None);
        assert_eq!(no_package.settings().setting_descriptors.len(), 0);
        let (other, _) =
            refloat_settings_handle(Some(("Other", [1, 3, 0])), Some(REFLOAT_DEFAULT_CONFIG));
        let other_settings = other.settings();
        assert_eq!(other_settings.setting_descriptors.len(), 75);
        assert_eq!(other_settings.settings.len(), 75);
        assert!(
            other_settings
                .setting_descriptors
                .iter()
                .all(|descriptor| !is_refloat_setting(descriptor.id))
        );
        let (old_version, _) =
            refloat_settings_handle(Some(("Refloat", [1, 2, 3])), Some(REFLOAT_DEFAULT_CONFIG));
        let old_settings = old_version.settings();
        assert_eq!(old_settings.setting_descriptors.len(), 75);
        assert_eq!(old_settings.settings.len(), 75);
        assert!(
            old_settings
                .setting_descriptors
                .iter()
                .all(|descriptor| !is_refloat_setting(descriptor.id))
        );
        let mut bad_signature = REFLOAT_DEFAULT_CONFIG.to_vec();
        bad_signature[0] ^= 1;
        let (unknown_schema, _) =
            refloat_settings_handle(Some(("Refloat", [1, 3, 0])), Some(&bad_signature));
        let unknown_settings = unknown_schema.settings();
        assert_eq!(unknown_settings.setting_descriptors.len(), 75);
        assert_eq!(unknown_settings.settings.len(), 75);
        assert!(
            unknown_settings
                .setting_descriptors
                .iter()
                .all(|descriptor| !is_refloat_setting(descriptor.id))
        );
    }

    #[test]
    fn replacing_connection_clears_refloat_settings_from_generic_facade() {
        let (handle, _) =
            refloat_settings_handle(Some(("Refloat", [1, 3, 0])), Some(REFLOAT_DEFAULT_CONFIG));
        assert_eq!(handle.settings().setting_descriptors.len(), 166);
        let replacement = handle.begin_connection_attempt("replacement".into(), 7);
        let settings = handle.settings();
        assert_eq!(settings.connection, replacement);
        assert_eq!(settings.setting_descriptors.len(), 0);
        assert_eq!(settings.settings.len(), 0);
    }

    #[test]
    fn busy_setting_request_preserves_first_request_and_allows_it_to_continue() {
        let (handle, token) =
            refloat_settings_handle(Some(("Refloat", [1, 3, 0])), Some(REFLOAT_DEFAULT_CONFIG));
        handle
            .submit_setting(
                token.clone(),
                MobileSettingIdDto::PwmTiltback,
                MobileSettingValueDto::Number { value: 81 },
                10,
            )
            .expect("first setting is accepted");
        let before_busy = handle.settings();
        let first = before_busy
            .settings
            .iter()
            .find(|setting| setting.id == MobileSettingIdDto::PwmTiltback)
            .unwrap();
        let first_request_id = first.request_id.unwrap();
        assert_eq!(
            first.requested,
            Some(MobileSettingValueDto::Number { value: 81 })
        );
        assert_eq!(
            handle
                .submit_setting(
                    token.clone(),
                    MobileSettingIdDto::TiltbackSpeed,
                    MobileSettingValueDto::Number { value: 100 },
                    11,
                )
                .unwrap_err(),
            MobileDeviceSettingRequestError::Busy
        );
        let after_busy = handle.settings();
        let retained = after_busy
            .settings
            .iter()
            .find(|setting| setting.id == MobileSettingIdDto::PwmTiltback)
            .unwrap();
        assert_eq!(retained.request_id, Some(first_request_id));
        assert_eq!(
            retained.requested,
            Some(MobileSettingValueDto::Number { value: 81 })
        );
        assert!(
            after_busy
                .settings
                .iter()
                .find(|setting| setting.id == MobileSettingIdDto::TiltbackSpeed)
                .is_none_or(|setting| setting.requested.is_none())
        );
        assert!(handle.mark_setting_transport(
            token.clone(),
            MobileSettingIdDto::PwmTiltback,
            first_request_id,
            MobileSettingTransportStatusDto::Submitted,
            12,
        ));

        let mut preflight = vec![93, 0];
        preflight.extend_from_slice(REFLOAT_DEFAULT_CONFIG);
        let continued = handle
            .ingest_device_session(
                token,
                input(
                    crate::MobileSessionInputKindDto::Notification,
                    13,
                    vesc_frame(&preflight),
                ),
            )
            .expect("the accepted request continues after a rejected competing request");
        assert!(continued.result.outputs.iter().any(|output| {
            output.kind == crate::MobileSessionOutputKindDto::Write
                && frame_payload(&output.bytes).first() == Some(&95)
        }));
    }

    #[test]
    fn transport_callback_requires_verified_connection_even_when_token_is_current() {
        let handle = CutoutSessionStateHandle::new();
        let token = handle
            .begin_connection_attempt("A".into(), 0)
            .token
            .unwrap();
        handle.connection_link_established(token.clone());
        handle.lock_inner().record_setting_submission(
            SettingId::HighBeam,
            DeviceSettingValue::Boolean(true),
            cutout_core::SettingSubmissionOutcome::Accepted,
            SettingCompletionStrategy::SubmissionOnly,
            cutout_core::MonotonicTimestamp::new(1),
        );
        let before = handle.settings_snapshot();
        let request_id = before.settings[0].request_id.unwrap();
        assert!(handle.connection_attempt_is_current(token.clone()));
        assert!(!handle.verified_connection_attempt_is_current(token.clone()));
        assert!(!handle.mark_setting_transport(
            token,
            MobileSettingIdDto::HighBeam,
            request_id,
            MobileSettingTransportStatusDto::Submitted,
            2
        ));
        assert_eq!(handle.settings_snapshot(), before);
    }

    #[test]
    fn generic_charge_profile_follows_verified_protocol_and_attempt() {
        use crate::{
            Distance, MobileChargeCapacitySourceDto, MobileChargeProfileDto,
            MobileVerificationStatusDto, VescBatteryCellModel, VescBatteryType, VescBoardProfile,
        };
        let handle = CutoutSessionStateHandle::new();
        let charge = MobileChargeProfileDto {
            session_id: 999,
            profile_id: 15_002,
            capacity_milliamp_hours: 6_000,
            capacity_source: MobileChargeCapacitySourceDto::ProtocolProfile,
            verification: MobileVerificationStatusDto::SourceVerified,
            charge_flow_verification: MobileVerificationStatusDto::HardwareVerified,
        };
        let profile = VescBoardProfile {
            motor_pole_pairs: 15,
            gear_ratio_milli: 1_000,
            wheel_circumference: Distance { value: 2_100 },
            battery_type: VescBatteryType::LiIon,
            battery_cells: 15,
            battery_parallel_cells: 2,
            battery_cell_model: VescBatteryCellModel::SonyVtc6,
            charge_profile: Some(charge),
            reports_battery_current: true,
        };
        let vesc_reply = vec![
            2, 20, 157, 7, 1, 2, 97, 98, 99, 49, 50, 51, 0, 117, 115, 101, 114, 104, 97, 115, 104,
            0, 38, 208, 3,
        ];
        let first = handle
            .begin_connection_attempt("A".into(), 0)
            .token
            .unwrap();
        assert!(handle.configure_connection_vesc_profile(first.clone(), profile));
        assert!(handle.settings().default_charge_profile.is_none());
        handle.connection_link_established(first.clone());
        handle.observe_connection_notification(first.clone(), vesc_reply.clone());
        handle.resolve_device_session(first.clone(), false, 1);
        let selected = handle.settings().default_charge_profile.unwrap();
        assert_eq!(
            selected,
            MobileChargeProfileDto {
                session_id: first.generation,
                ..charge
            }
        );

        let second = handle
            .begin_connection_attempt("B".into(), 2)
            .token
            .unwrap();
        assert!(handle.configure_connection_vesc_profile(second.clone(), profile));
        handle.connection_link_established(second.clone());
        let mut aero_frame = vec![0_u8; 42];
        aero_frame[..4].copy_from_slice(&[0xdc, 0x5a, 0x5c, 38]);
        aero_frame[28..30].copy_from_slice(&43_000_u16.to_be_bytes());
        handle.observe_connection_notification(second.clone(), aero_frame);
        handle.resolve_device_session(second.clone(), false, 3);
        let selected = handle.settings().default_charge_profile.unwrap();
        assert_eq!(
            selected.profile_id, 43,
            "saved VESC capacity must not overwrite an EUC profile"
        );
        assert_eq!(selected.session_id, second.generation);

        let third = handle
            .begin_connection_attempt("C".into(), 4)
            .token
            .unwrap();
        handle.connection_link_established(third.clone());
        handle.observe_connection_notification(third.clone(), vesc_reply);
        handle.resolve_device_session(third, false, 5);
        assert!(handle.settings().default_charge_profile.is_none());
    }

    #[test]
    fn generic_settings_boundary_keeps_identity_refusals_and_requests_distinct() {
        let (handle, token, descriptors, before, first_request_id) =
            prepared_generic_settings_boundary();
        assert!(!handle.mark_setting_transport(
            token.clone(),
            MobileSettingIdDto::HighBeam,
            first_request_id + 1,
            MobileSettingTransportStatusDto::Submitted,
            2
        ));
        assert!(!handle.mark_setting_transport(
            token.clone(),
            MobileSettingIdDto::HighBeam,
            first_request_id,
            MobileSettingTransportStatusDto::Accepted,
            2
        ));
        assert_eq!(handle.settings_snapshot(), before);
        assert_eq!(
            handle
                .submit_setting(
                    token.clone(),
                    MobileSettingIdDto::HighBeam,
                    MobileSettingValueDto::Number { value: 80 },
                    3
                )
                .unwrap_err(),
            MobileDeviceSettingRequestError::InvalidValue
        );
        assert_eq!(handle.settings_snapshot(), before);
        assert_all_generic_writable_settings(&handle, &token, &descriptors);
        assert!(!handle.settings_descriptors().validation_authorized);
        let before_stale_callback = handle.settings_snapshot();
        assert!(!handle.mark_setting_transport(
            token.clone(),
            MobileSettingIdDto::HighBeam,
            first_request_id,
            MobileSettingTransportStatusDto::Rejected,
            3
        ));
        assert_eq!(handle.settings_snapshot(), before_stale_callback);
        assert!(handle.authorize_device_controls(token.clone()));
        assert!(handle.settings_descriptors().validation_authorized);
        let next = handle.begin_connection_attempt("B".into(), 4);
        assert!(!handle.mark_setting_transport(
            token.clone(),
            MobileSettingIdDto::HighBeam,
            first_request_id,
            MobileSettingTransportStatusDto::Submitted,
            5
        ));
        assert_eq!(
            handle
                .submit_setting(
                    token,
                    MobileSettingIdDto::HighBeam,
                    MobileSettingValueDto::Boolean { value: false },
                    5
                )
                .unwrap_err(),
            MobileDeviceSettingRequestError::ConnectionUnavailable
        );
        assert_eq!(handle.settings_descriptors().connection, next);
        assert!(!handle.settings_descriptors().validation_authorized);
        assert_eq!(handle.settings_descriptors().descriptors.len(), 0);
        assert_eq!(handle.settings_snapshot().settings.len(), 0);
    }

    fn prepared_generic_settings_boundary() -> (
        std::sync::Arc<CutoutSessionStateHandle>,
        MobileConnectionAttemptTokenDto,
        MobileSettingsDescriptorSnapshotDto,
        MobileDeviceSettingsSnapshotDto,
        u64,
    ) {
        let handle = CutoutSessionStateHandle::new();
        let token = handle
            .begin_connection_attempt("A".into(), 0)
            .token
            .unwrap();
        handle.connection_link_established(token.clone());
        let mut frame = vec![0_u8; 42];
        frame[..4].copy_from_slice(&[0xdc, 0x5a, 0x5c, 38]);
        frame[28..30].copy_from_slice(&43_000_u16.to_be_bytes());
        handle.observe_connection_notification(token.clone(), frame.clone());
        handle.resolve_device_session(token.clone(), false, 1);
        let _ = handle.lock_inner().ingest(
            &token.clone().into(),
            &cutout_core::SessionInputDto::LinkUp {
                monotonic_ms: cutout_core::MonotonicMillisDto { milliseconds: 1 },
                max_write_len: None,
            },
        );
        let _ = handle.lock_inner().ingest(
            &token.clone().into(),
            &cutout_core::SessionInputDto::Notification {
                service: None,
                channel: cutout_protocols::VETERAN_DATA_CHANNEL.as_bytes(),
                bytes: frame,
                monotonic_ms: cutout_core::MonotonicMillisDto { milliseconds: 1 },
            },
        );
        let descriptors = handle.settings_descriptors();
        assert_eq!(descriptors.connection.token, Some(token.clone()));
        assert!(!descriptors.validation_authorized);
        assert!(
            descriptors
                .descriptors
                .iter()
                .any(|descriptor| descriptor.id == MobileSettingIdDto::HighBeam)
        );
        handle
            .submit_setting(
                token.clone(),
                MobileSettingIdDto::HighBeam,
                MobileSettingValueDto::Boolean { value: true },
                2,
            )
            .unwrap();
        let before = handle.settings_snapshot();
        let headlight = before
            .settings
            .iter()
            .find(|setting| setting.id == MobileSettingIdDto::HighBeam)
            .unwrap();
        assert_eq!(
            headlight.requested,
            Some(MobileSettingValueDto::Boolean { value: true })
        );
        assert_eq!(headlight.current, None);
        assert_eq!(
            headlight.status,
            MobileSettingStatusDto::WaitingForConfirmation
        );
        let first_request_id = headlight.request_id.unwrap();
        (handle, token, descriptors, before, first_request_id)
    }

    fn assert_all_generic_writable_settings(
        handle: &CutoutSessionStateHandle,
        token: &MobileConnectionAttemptTokenDto,
        descriptors: &MobileSettingsDescriptorSnapshotDto,
    ) {
        let writable: Vec<_> = descriptors
            .descriptors
            .iter()
            .filter(|descriptor| descriptor.access == MobileSettingAccessDto::Writable)
            .collect();
        assert_eq!(writable.len(), 14);
        for unsupported in [
            MobileSettingIdDto::RidingPreset,
            MobileSettingIdDto::HighSpeedMode,
            MobileSettingIdDto::LowBatteryMode,
            MobileSettingIdDto::TransportMode,
        ] {
            assert!(
                writable
                    .iter()
                    .all(|descriptor| descriptor.id != unsupported)
            );
        }
        for descriptor in writable {
            assert_eq!(
                descriptor.write_verification,
                MobileVerificationStatusDto::Unverified
            );
            let value = match &descriptor.control {
                MobileSettingControlDto::Boolean => MobileSettingValueDto::Boolean { value: true },
                MobileSettingControlDto::Number { minimum, .. } => {
                    MobileSettingValueDto::Number { value: *minimum }
                }
                MobileSettingControlDto::Choices { choices } => {
                    MobileSettingValueDto::Choice { id: choices[0].id }
                }
                MobileSettingControlDto::ReadOnly => unreachable!(),
            };
            let step = handle
                .submit_setting(token.clone(), descriptor.id, value, 3)
                .unwrap();
            assert!(step.result.error.is_none(), "{:?}", descriptor.id);
            let setting = handle
                .settings_snapshot()
                .settings
                .into_iter()
                .find(|item| item.id == descriptor.id)
                .unwrap();
            assert_eq!(setting.requested, Some(value));
            assert_eq!(
                setting.status,
                MobileSettingStatusDto::WaitingForConfirmation
            );
            assert!(handle.mark_setting_transport(
                token.clone(),
                descriptor.id,
                setting.request_id.unwrap(),
                MobileSettingTransportStatusDto::Submitted,
                3
            ));
            let submitted = handle
                .settings_snapshot()
                .settings
                .into_iter()
                .find(|item| item.id == descriptor.id)
                .unwrap();
            assert_eq!(
                submitted.status,
                if descriptor.completion == MobileSettingCompletionStrategyDto::MatchingReadback {
                    MobileSettingStatusDto::WaitingForConfirmation
                } else {
                    MobileSettingStatusDto::SentWithoutConfirmation
                }
            );
        }
    }

    #[test]
    fn generic_settings_projection_preserves_disabled_and_measured_evidence() {
        let handle = CutoutSessionStateHandle::new();
        let token = handle
            .begin_connection_attempt("A".into(), 0)
            .token
            .unwrap();
        let mut inner = handle.lock_inner();
        inner.observe_setting_measured(
            SettingId::PwmTiltback,
            cutout_core::Measured {
                value: DeviceSettingValue::Disabled,
                source: cutout_core::ValueSource::Reported,
                quality: cutout_core::ValueQuality::Known,
                verification: cutout_core::VerificationStatus::SourceVerified,
            },
            cutout_core::MonotonicTimestamp::new(0),
        );
        drop(inner);
        let result = handle.settings_snapshot();
        assert_eq!(result.connection.token, Some(token));
        let pwm = result
            .settings
            .iter()
            .find(|setting| setting.id == MobileSettingIdDto::PwmTiltback)
            .unwrap();
        assert_eq!(pwm.current, Some(MobileSettingValueDto::Disabled));
        assert_eq!(
            pwm.current_source,
            Some(MobileSettingValueSourceDto::LiveReadback)
        );
        assert_eq!(pwm.age_ms, Some(0));
        assert_eq!(
            pwm.evidence,
            Some(MobileSettingEvidenceDto {
                source: cutout_core::ValueSource::Reported.into(),
                quality: cutout_core::ValueQuality::Known.into(),
                verification: cutout_core::VerificationStatus::SourceVerified.into(),
            })
        );
    }

    #[test]
    fn pending_configuration_read_requires_reconnect_error_crosses_ffi() {
        assert_eq!(
            MobileDeviceSettingRequestError::from(
                DeviceSettingRequestError::ConfigurationReadRequiresReconnect
            ),
            MobileDeviceSettingRequestError::ConfigurationReadRequiresReconnect,
        );
    }

    #[test]
    fn expanded_setting_metadata_converts_through_the_ffi() {
        assert_eq!(
            MobileSettingIdDto::MotorDriveCurrentLimit,
            SettingId::MotorDriveCurrentLimit.into()
        );
        assert_eq!(
            MobileSettingIdDto::PpmRampTimePositive,
            SettingId::PpmRampTimePositive.into()
        );
        assert_eq!(
            MobileSettingIdDto::HapticsDutyFrequency,
            SettingId::HapticsDutyFrequency.into()
        );
        assert_eq!(
            MobileSettingIdDto::BmsCellBalanceThreshold,
            SettingId::BmsCellBalanceThreshold.into()
        );
        assert_eq!(MobileSettingUnitDto::Volts, SettingUnit::Volts.into());
        assert_eq!(MobileSettingUnitDto::Amperes, SettingUnit::Amperes.into());
        assert_eq!(MobileSettingUnitDto::Hertz, SettingUnit::Hertz.into());
        assert_eq!(
            MobileSettingUnitDto::DegreesPerSecond,
            SettingUnit::DegreesPerSecond.into()
        );
        assert_eq!(MobileSettingUnitDto::Seconds, SettingUnit::Seconds.into());
        assert_eq!(MobileSettingUnitDto::Celsius, SettingUnit::Celsius.into());
        assert_eq!(MobileSettingGroupDto::Battery, SettingGroup::Battery.into());
        assert_eq!(
            MobileSettingApplyEffectDto::RestartRequired,
            SettingApplyEffect::RestartRequired.into()
        );
    }

    #[test]
    fn numeric_setting_math_wrappers_forward_exact_rust_semantics() {
        assert_eq!(mobile_setting_format_fixed(5, 2), "0.05");
        assert_eq!(mobile_setting_format_fixed(-5, 2), "-0.05");
        assert_eq!(mobile_setting_format_fixed(-120, 1), "-12.0");

        assert_eq!(mobile_setting_parse_fixed(" -12.0 ".into(), 1), Some(-120));
        assert_eq!(mobile_setting_parse_fixed("1.25".into(), 1), None);
        assert_eq!(mobile_setting_parse_fixed("bad".into(), 0), None);

        assert_eq!(mobile_setting_slider_maximum(0, 100, 3), 34);
        assert_eq!(mobile_setting_slider_progress(0, 100, 10, 50), 5);
        assert_eq!(mobile_setting_slider_value(0, 100, 10, 5), 50);

        assert_eq!(mobile_setting_step_number(50, 1000, 10, 50, None, true), 50);
        assert_eq!(
            mobile_setting_step_number(0, 100, 10, 3, Some(11), false),
            10
        );
        assert_eq!(
            mobile_setting_step_number(0, 100, 10, 3, Some(18), true),
            20
        );

        assert_eq!(mobile_setting_kph_to_mm_per_s(18, 1), Some(500));
        assert_eq!(mobile_setting_kph_to_mm_per_s(-9, 3), Some(-3));
        assert_eq!(mobile_setting_kph_to_mm_per_s(i32::MAX, 0), None);
    }
}
