use crate::{
    AccelerationAssistState, Angle, BatteryCurrent, BatteryInfo, BatteryLevel, BatteryPageKind,
    BatteryPageMetadata, BatteryPagePayload, BatteryReadback, BatteryReadbackAvailability,
    BmsCellIndex, BmsObservationIndex, BmsPackCurrents, BmsPackIndex, ChargeMode, CommandKind,
    ControlRefusal, ControlRefusalReason, DeviceActionId, DeviceActionRequest, DeviceActionStep,
    DeviceCommand, DeviceEvent, DeviceSettingValue, DiagnosticDetail, DiagnosticError,
    DiagnosticErrorKind, DiagnosticReadback, DiagnosticSeverity, Distance, DutyCycle,
    EbikeAssistLevel, FaultCode, FaultHistoryAvailability, FaultHistoryEntry, FaultHistoryReadback,
    FirmwareInfo, FootpadAdcReading, FootpadContactObservation, FootpadContactState,
    FootpadTelemetry, FootpadTelemetryPatch, IgnoredNotificationEvidence,
    IgnoredNotificationReason, LightState, Measured, MonotonicTimestamp, NotificationByteLen,
    NotificationEvidence, NotificationIngestOutcome, ParserDiagnosticCount, ParserDiagnostics,
    ParserDroppedBytes, ParserError, ParserFrameLen, ParserGapEvidence, PayloadBodyLen, PedalMode,
    PhaseCurrent, Power, PowerMeasurementDomain, ProtocolFamily, ProtocolId, ProtocolTag,
    RawFieldValue, RawTelemetryReadback, ReadOnlyResponse, ReservedPayloadEvidence,
    RideOperatingMode, RideOperatingState, RideStopReason, RideWarning, RollAngle, SafetyClass,
    SemanticEventCount, SessionInput, SessionOutput, SettingId, SettingsEntry, SettingsReadback,
    SettingsReadbackAvailability, Speed, SpeedAlarmMode, TelemetryDelta, TelemetryObservationClock,
    TelemetryObservationTimestamps, TelemetrySnapshot, Temperature, TransportAction,
    TransportOperationId, TransportWriteLimit, ValueQuality, ValueSource, VerificationStatus,
    Voltage, WriteMode,
};

/// UniFFI-ready owned read-only output.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadOnlyOutput {
    /// Command kind associated with this response.
    pub command_kind: CommandKindDto,

    /// Owned response payload.
    pub payload: ReadOnlyOutputPayload,
}

impl From<ReadOnlyResponse> for ReadOnlyOutput {
    fn from(response: ReadOnlyResponse) -> Self {
        Self {
            command_kind: response.command_kind().into(),
            payload: response.into(),
        }
    }
}

/// UniFFI-ready monotonic timestamp in milliseconds.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MonotonicMillisDto {
    /// Milliseconds on the host monotonic clock.
    pub milliseconds: u64,
}

impl MonotonicMillisDto {
    fn from_core(value: MonotonicTimestamp) -> Self {
        Self {
            milliseconds: value.get(),
        }
    }

    fn into_core(self) -> MonotonicTimestamp {
        MonotonicTimestamp::new(self.milliseconds)
    }
}

/// UniFFI-ready notification payload length.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NotificationByteLenDto {
    /// Length in bytes.
    pub bytes: usize,
}

impl NotificationByteLenDto {
    fn from_core(value: NotificationByteLen) -> Self {
        Self {
            bytes: value.as_bytes(),
        }
    }
}

/// UniFFI-ready protocol payload body length.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PayloadBodyLenDto {
    /// Length in bytes.
    pub bytes: usize,
}

impl PayloadBodyLenDto {
    fn from_core(value: PayloadBodyLen) -> Self {
        Self {
            bytes: value.as_bytes(),
        }
    }
}

/// UniFFI-ready semantic event count.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SemanticEventCountDto {
    /// Count of emitted semantic events.
    pub count: usize,
}

impl SemanticEventCountDto {
    fn from_core(value: SemanticEventCount) -> Self {
        Self {
            count: value.as_events(),
        }
    }
}

/// UniFFI-ready dropped parser byte count.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ParserDroppedBytesDto {
    /// Count of dropped bytes.
    pub bytes: u64,
}

impl ParserDroppedBytesDto {
    fn from_core(value: ParserDroppedBytes) -> Self {
        Self {
            bytes: value.as_bytes(),
        }
    }
}

/// UniFFI-ready parser diagnostic event count.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ParserDiagnosticCountDto {
    /// Count of parser diagnostic events.
    pub count: u64,
}

impl ParserDiagnosticCountDto {
    fn from_core(value: ParserDiagnosticCount) -> Self {
        Self {
            count: value.as_events(),
        }
    }
}

/// UniFFI-ready maximum transport write payload length.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TransportWriteLimitDto {
    /// Length in bytes.
    pub bytes: u16,
}

impl TransportWriteLimitDto {
    fn from_core(value: TransportWriteLimit) -> Self {
        Self { bytes: value.get() }
    }

    fn into_core(self) -> TransportWriteLimit {
        TransportWriteLimit::from_bytes(self.bytes)
    }
}

/// UniFFI-ready parser frame length.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ParserFrameLenDto {
    /// Length in bytes.
    pub bytes: usize,
}

impl ParserFrameLenDto {
    fn from_core(value: ParserFrameLen) -> Self {
        Self {
            bytes: value.as_bytes(),
        }
    }
}

/// UniFFI-ready owned read-only output payload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReadOnlyOutputPayload {
    /// Firmware or protocol version response.
    Firmware(FirmwareInfoDto),

    /// Battery or BMS response.
    Battery(BatteryReadbackDto),

    /// Settings readback response.
    Settings(SettingsReadbackDto),

    /// Fault-history readback response.
    FaultHistory(FaultHistoryReadbackDto),

    /// Diagnostic readback response.
    Diagnostics(DiagnosticReadbackDto),

    /// Protocol-native raw telemetry response.
    RawTelemetry(RawTelemetryReadbackDto),
}

impl From<ReadOnlyResponse> for ReadOnlyOutputPayload {
    fn from(response: ReadOnlyResponse) -> Self {
        match response {
            ReadOnlyResponse::Firmware(firmware) => Self::Firmware(firmware.into()),
            ReadOnlyResponse::Battery(battery) => Self::Battery(battery.into()),
            ReadOnlyResponse::Settings(settings) => Self::Settings(settings.into()),
            ReadOnlyResponse::FaultHistory(fault_history) => {
                Self::FaultHistory(fault_history.into())
            }
            ReadOnlyResponse::Diagnostics(diagnostics) => Self::Diagnostics(diagnostics.into()),
            ReadOnlyResponse::RawTelemetry(raw) => Self::RawTelemetry(raw.into()),
        }
    }
}

/// UniFFI-ready command kind.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CommandKindDto {
    /// Request protocol or device identity.
    RequestIdentity,

    /// Request a telemetry update.
    RequestTelemetry,

    /// Request firmware or protocol version information.
    RequestFirmwareInfo,

    /// Request battery or BMS information.
    RequestBatteryInfo,

    /// Request device diagnostics.
    RequestDiagnostics,

    /// Request historical fault information.
    RequestFaultHistory,

    /// Request current settings without changing device state.
    RequestSettings,

    /// Reset the device trip meter.
    ResetTripMeter,

    /// Start or finish the gyro-calibration action.
    GyroCalibration,

    /// Submit a semantic settings request.
    SetSetting,

    /// Set the device lights.
    SetLights,

    /// Set the taillight state.
    SetTaillight,

    /// Sound a device horn or alert.
    SoundHorn,

    /// Set raw motor current.
    SetRawMotorCurrent,
}

impl From<CommandKind> for CommandKindDto {
    fn from(kind: CommandKind) -> Self {
        match kind {
            CommandKind::RequestIdentity => Self::RequestIdentity,
            CommandKind::RequestTelemetry => Self::RequestTelemetry,
            CommandKind::RequestFirmwareInfo => Self::RequestFirmwareInfo,
            CommandKind::RequestBatteryInfo => Self::RequestBatteryInfo,
            CommandKind::RequestDiagnostics => Self::RequestDiagnostics,
            CommandKind::RequestFaultHistory => Self::RequestFaultHistory,
            CommandKind::RequestSettings => Self::RequestSettings,
            CommandKind::ResetTripMeter => Self::ResetTripMeter,
            CommandKind::GyroCalibration => Self::GyroCalibration,
            CommandKind::SetSetting => Self::SetSetting,
            CommandKind::SetLights => Self::SetLights,
            CommandKind::SetTaillight => Self::SetTaillight,
            CommandKind::SoundHorn => Self::SoundHorn,
            CommandKind::SetRawMotorCurrent => Self::SetRawMotorCurrent,
        }
    }
}

/// UniFFI-ready semantic setting identifier.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SettingIdDto {
    /// Main headlight state.
    Headlight,
    /// Independently controlled high beam.
    HighBeam,
    /// Speed that triggers tilt-back.
    TiltbackSpeed,
    /// PWM tilt-back threshold.
    PwmTiltback,
    /// Continuous pedal hardness.
    PedalHardness,
    /// Display brightness.
    DisplayBrightness,
    /// Display units.
    DisplayUnits,
    /// Beeper volume percentage.
    BeeperVolumePercent,
    /// Dynamic assist strength.
    DynamicAssist,
    /// Pedal-dip compensation.
    PedalDipCompensation,
    /// Maximum lateral tilt.
    LateralTiltLimit,
    /// Reported-voltage correction.
    VoltageCorrection,
    /// Raw charge-limit diagnostic.
    ChargeLimitDiagnostic,
    /// High-speed operating mode.
    HighSpeedMode,
    /// Low-battery operating mode.
    LowBatteryMode,
    /// Transport operating mode.
    TransportMode,
    /// Audible speed-alarm threshold.
    SpeedAlarmThreshold,
    /// Fore/aft pedal angle.
    PedalAngle,
    /// Riding response preset.
    RidingPreset,
    /// Brake overpressure alarm threshold.
    BrakeOverpressureAlarm,
    /// Discrete pedal mode.
    PedalMode,
    /// Roll-angle policy.
    RollAngleMode,
    /// Speed-alarm policy.
    SpeedAlarmMode,
    /// Wheel maximum speed.
    MaximumSpeed,
    /// Discrete beeper level.
    BeeperVolumeLevel,
    /// Device-defined lighting pattern.
    LightingPattern,
    /// Acceleration-assist enablement.
    AccelerationAssist,
    /// Independently controlled taillight.
    Taillight,
    /// Remaining automatic-shutdown time.
    AutoShutdownRemaining,
    /// Configured power-off delay.
    PowerOffDelay,
    /// Reported charge mode.
    ChargeMode,
    /// Semantic setting identity.
    PushbackDutyAngle,
    /// Semantic setting identity.
    PushbackDutySpeed,
    /// Semantic setting identity.
    PushbackReturnSpeed,
    /// Semantic setting identity.
    PushbackDutyBeepEnabled,
    /// Semantic setting identity.
    PushbackPersistentFatalError,
    /// Semantic setting identity.
    PushbackHighVoltageAngle,
    /// Semantic setting identity.
    PushbackHighVoltageSpeed,
    /// Semantic setting identity.
    PushbackLowVoltageAngle,
    /// Semantic setting identity.
    PushbackLowVoltageSpeed,
    /// Semantic setting identity.
    HapticsDutyFrequency,
    /// Semantic setting identity.
    HapticsDutyStrength,
    /// Semantic setting identity.
    HapticsErrorFrequency,
    /// Semantic setting identity.
    HapticsErrorStrength,
    /// Semantic setting identity.
    HapticsVibrateFrequency,
    /// Semantic setting identity.
    HapticsVibrateStrength,
    /// Semantic setting identity.
    HapticsDutySolidOffset,
    /// Semantic setting identity.
    HapticsCurrentThreshold,
    /// Semantic setting identity.
    HapticsMinStrength,
    /// Semantic setting identity.
    HapticsMaxStrengthSpeed,
    /// Semantic setting identity.
    HapticsStrengthCurvature,
    /// Semantic setting identity.
    RemoteReceiverType,
    /// Semantic setting identity.
    RemoteInputDeadband,
    /// Semantic setting identity.
    LightingOn,
    /// Semantic setting identity.
    LightingHeadlightsOn,
    /// Semantic setting identity.
    LightingHeadlightsTransition,
    /// Semantic setting identity.
    LightingDirectionTransition,
    /// Semantic setting identity.
    LightingLightsOffWhenLifted,
    /// Semantic setting identity.
    LightingStatusOnFrontWhenLifted,
    /// Semantic setting identity.
    LightingFrontMode,
    /// Semantic setting identity.
    LightingFrontBrightness,
    /// Semantic setting identity.
    LightingFrontColor1,
    /// Semantic setting identity.
    LightingFrontColor2,
    /// Semantic setting identity.
    LightingFrontSpeed,
    /// Semantic setting identity.
    LightingRearMode,
    /// Semantic setting identity.
    LightingRearBrightness,
    /// Semantic setting identity.
    LightingRearColor1,
    /// Semantic setting identity.
    LightingRearColor2,
    /// Semantic setting identity.
    LightingRearSpeed,
    /// Semantic setting identity.
    LightingHeadlightsMode,
    /// Semantic setting identity.
    LightingHeadlightsBrightness,
    /// Semantic setting identity.
    LightingHeadlightsColor1,
    /// Semantic setting identity.
    LightingHeadlightsColor2,
    /// Semantic setting identity.
    LightingHeadlightsSpeed,
    /// Semantic setting identity.
    LightingTaillightsMode,
    /// Semantic setting identity.
    LightingTaillightsBrightness,
    /// Semantic setting identity.
    LightingTaillightsColor1,
    /// Semantic setting identity.
    LightingTaillightsColor2,
    /// Semantic setting identity.
    LightingTaillightsSpeed,
    /// Semantic setting identity.
    LightingStatusBrightnessHeadlightsOff,
    /// Semantic setting identity.
    LightingStatusBrightnessHeadlightsOn,
    /// Semantic setting identity.
    LightingStatusShowSensorsWhileRunning,
    /// Semantic setting identity.
    LightingStatusMotorUtilizationThreshold,
    /// Semantic setting identity.
    LightingStatusRedBarPercentage,
    /// Semantic setting identity.
    LightingStatusIdleTimeout,
    /// Semantic setting identity.
    LightingStatusIdleMode,
    /// Semantic setting identity.
    LightingStatusIdleBrightness,
    /// Semantic setting identity.
    LightingStatusIdleColor1,
    /// Semantic setting identity.
    LightingStatusIdleColor2,
    /// Semantic setting identity.
    LightingStatusIdleSpeed,
    /// Semantic setting identity.
    PackageDisabled,
    /// Semantic setting identity.
    PushbackHv,
    /// Semantic setting identity.
    PushbackLv,
    /// Semantic setting identity.
    SensorsAdcchannel1,
    /// Semantic setting identity.
    SensorsAdcchannel2,
    /// Semantic setting identity.
    SensorsSwapFootpadAdcs,
    /// Semantic setting identity.
    SensorsFootFaultBeepEnabled,
    /// Semantic setting identity.
    HardwareBeeperEnabled,
    /// Semantic setting identity.
    LightingHardwareMode,
    /// Semantic setting identity.
    LightingHardwarePin,
    /// Semantic setting identity.
    LightingHardwarePinConfig,
    /// Semantic setting identity.
    LightingHardwareStatusOrder,
    /// Semantic setting identity.
    LightingHardwareStatusCount,
    /// Semantic setting identity.
    LightingHardwareStatusColorOrder,
    /// Semantic setting identity.
    LightingHardwareStatusReverse,
    /// Semantic setting identity.
    LightingHardwareFrontOrder,
    /// Semantic setting identity.
    LightingHardwareFrontCount,
    /// Semantic setting identity.
    LightingHardwareFrontColorOrder,
    /// Semantic setting identity.
    LightingHardwareFrontReverse,
    /// Semantic setting identity.
    LightingHardwareRearOrder,
    /// Semantic setting identity.
    LightingHardwareRearCount,
    /// Semantic setting identity.
    LightingHardwareRearColorOrder,
    /// Semantic setting identity.
    LightingHardwareRearReverse,
    /// Semantic setting identity.
    BmsEnabled,
    /// Semantic setting identity.
    BmsCellLvThreshold,
    /// Semantic setting identity.
    BmsCellHvThreshold,
    /// Semantic setting identity.
    BmsCellBalanceThreshold,
    /// Semantic setting identity.
    BmsCellHtThreshold,
    /// Semantic setting identity.
    BmsCellLtThreshold,
    /// Semantic setting identity.
    BmsBmsHtThreshold,
    /// Semantic setting identity.
    MotorDriveCurrentLimit,
    /// Semantic setting identity.
    MotorBrakingCurrentLimit,
    /// Semantic setting identity.
    BatteryCurrentOutLimit,
    /// Semantic setting identity.
    BatteryCurrentInLimit,
    /// Semantic setting identity.
    AbsoluteMotorCurrentLimit,
    /// Semantic setting identity.
    InputVoltageMinimum,
    /// Semantic setting identity.
    InputVoltageMaximum,
    /// Semantic setting identity.
    BatteryCutbackStart,
    /// Semantic setting identity.
    BatteryCutbackEnd,
    /// Semantic setting identity.
    RegenerativeBatteryCutbackStart,
    /// Semantic setting identity.
    RegenerativeBatteryCutbackEnd,
    /// Semantic setting identity.
    FetTemperatureCutbackStart,
    /// Semantic setting identity.
    FetTemperatureCutbackEnd,
    /// Semantic setting identity.
    MotorTemperatureCutbackStart,
    /// Semantic setting identity.
    MotorTemperatureCutbackEnd,
    /// Semantic setting identity.
    MotorPowerOutLimit,
    /// Semantic setting identity.
    RegenerativeMotorPowerLimit,
    /// Semantic setting identity.
    MotorDriveCurrentLimitScale,
    /// Semantic setting identity.
    MotorBrakingCurrentLimitScale,
    /// Semantic setting identity.
    MotorPoleCount,
    /// Semantic setting identity.
    MotorGearRatio,
    /// Semantic setting identity.
    WheelDiameter,
    /// Semantic setting identity.
    BatteryChemistry,
    /// Semantic setting identity.
    BatterySeriesCellCount,
    /// Semantic setting identity.
    BatteryCapacity,
    /// Semantic setting identity.
    BmsType,
    /// Semantic setting identity.
    BmsLimitMode,
    /// Semantic setting identity.
    BmsTemperatureLimitingEnabled,
    /// Semantic setting identity.
    BmsSocLimitingEnabled,
    /// Semantic setting identity.
    BmsMinimumCellVoltageLimitingEnabled,
    /// Semantic setting identity.
    BmsMaximumCellVoltageLimitingEnabled,
    /// Semantic setting identity.
    BmsTemperatureLimitStart,
    /// Semantic setting identity.
    BmsTemperatureLimitEnd,
    /// Semantic setting identity.
    BmsSocLimitStart,
    /// Semantic setting identity.
    BmsSocLimitEnd,
    /// Semantic setting identity.
    BmsCellMinimumVoltageLimitStart,
    /// Semantic setting identity.
    BmsCellMinimumVoltageLimitEnd,
    /// Semantic setting identity.
    BmsCellMaximumVoltageLimitStart,
    /// Semantic setting identity.
    BmsCellMaximumVoltageLimitEnd,
    /// Semantic setting identity.
    BmsCanForwardMode,
    /// Semantic setting identity.
    ControllerId,
    /// Semantic setting identity.
    CommandTimeout,
    /// Semantic setting identity.
    CommandTimeoutBrakeCurrent,
    /// Semantic setting identity.
    CanStatusRate1,
    /// Semantic setting identity.
    CanStatusRate2,
    /// Semantic setting identity.
    CanBaudRate,
    /// Semantic setting identity.
    CanMode,
    /// Semantic setting identity.
    ApplicationToUse,
    /// Semantic setting identity.
    KillSwitchMode,
    /// Semantic setting identity.
    PpmControlMode,
    /// Semantic setting identity.
    PpmHysteresis,
    /// Semantic setting identity.
    PpmPulseStart,
    /// Semantic setting identity.
    PpmPulseEnd,
    /// Semantic setting identity.
    PpmPulseCenter,
    /// Semantic setting identity.
    PpmSafeStart,
    /// Semantic setting identity.
    PpmRampTimePositive,
    /// Semantic setting identity.
    PpmRampTimeNegative,
    /// Semantic setting identity.
    AdcControlMode,
    /// Semantic setting identity.
    AdcHysteresis,
    /// Semantic setting identity.
    AdcVoltageStart,
    /// Semantic setting identity.
    AdcVoltageEnd,
    /// Semantic setting identity.
    AdcVoltageMinimum,
    /// Semantic setting identity.
    AdcVoltageMaximum,
    /// Semantic setting identity.
    AdcSafeStart,
    /// Semantic setting identity.
    AdcRampTimePositive,
    /// Semantic setting identity.
    AdcRampTimeNegative,
    /// Semantic setting identity.
    NunchukControlMode,
    /// Semantic setting identity.
    NunchukHysteresis,
    /// Semantic setting identity.
    NunchukRampTimePositive,
    /// Semantic setting identity.
    NunchukRampTimeNegative,
    /// Semantic setting identity.
    ImuType,
    /// Semantic setting identity.
    ImuMode,
    /// Semantic setting identity.
    ImuFilter,
    /// Semantic setting identity.
    ImuSampleRate,
    /// Semantic setting identity.
    ImuUseMagnetometer,
}

impl From<SettingId> for SettingIdDto {
    // Keep this exhaustive UniFFI projection beside its inverse so new IDs cannot be omitted.
    #[allow(clippy::too_many_lines)]
    fn from(value: SettingId) -> Self {
        match value {
            SettingId::Headlight => Self::Headlight,
            SettingId::HighBeam => Self::HighBeam,
            SettingId::TiltbackSpeed => Self::TiltbackSpeed,
            SettingId::PwmTiltback => Self::PwmTiltback,
            SettingId::PedalHardness => Self::PedalHardness,
            SettingId::DisplayBrightness => Self::DisplayBrightness,
            SettingId::DisplayUnits => Self::DisplayUnits,
            SettingId::BeeperVolumePercent => Self::BeeperVolumePercent,
            SettingId::DynamicAssist => Self::DynamicAssist,
            SettingId::PedalDipCompensation => Self::PedalDipCompensation,
            SettingId::LateralTiltLimit => Self::LateralTiltLimit,
            SettingId::VoltageCorrection => Self::VoltageCorrection,
            SettingId::ChargeLimitDiagnostic => Self::ChargeLimitDiagnostic,
            SettingId::HighSpeedMode => Self::HighSpeedMode,
            SettingId::LowBatteryMode => Self::LowBatteryMode,
            SettingId::TransportMode => Self::TransportMode,
            SettingId::SpeedAlarmThreshold => Self::SpeedAlarmThreshold,
            SettingId::PedalAngle => Self::PedalAngle,
            SettingId::RidingPreset => Self::RidingPreset,
            SettingId::BrakeOverpressureAlarm => Self::BrakeOverpressureAlarm,
            SettingId::PedalMode => Self::PedalMode,
            SettingId::RollAngleMode => Self::RollAngleMode,
            SettingId::SpeedAlarmMode => Self::SpeedAlarmMode,
            SettingId::MaximumSpeed => Self::MaximumSpeed,
            SettingId::BeeperVolumeLevel => Self::BeeperVolumeLevel,
            SettingId::LightingPattern => Self::LightingPattern,
            SettingId::AccelerationAssist => Self::AccelerationAssist,
            SettingId::Taillight => Self::Taillight,
            SettingId::AutoShutdownRemaining => Self::AutoShutdownRemaining,
            SettingId::PowerOffDelay => Self::PowerOffDelay,
            SettingId::ChargeMode => Self::ChargeMode,
            SettingId::PushbackDutyAngle => Self::PushbackDutyAngle,
            SettingId::PushbackDutySpeed => Self::PushbackDutySpeed,
            SettingId::PushbackReturnSpeed => Self::PushbackReturnSpeed,
            SettingId::PushbackDutyBeepEnabled => Self::PushbackDutyBeepEnabled,
            SettingId::PushbackPersistentFatalError => Self::PushbackPersistentFatalError,
            SettingId::PushbackHighVoltageAngle => Self::PushbackHighVoltageAngle,
            SettingId::PushbackHighVoltageSpeed => Self::PushbackHighVoltageSpeed,
            SettingId::PushbackLowVoltageAngle => Self::PushbackLowVoltageAngle,
            SettingId::PushbackLowVoltageSpeed => Self::PushbackLowVoltageSpeed,
            SettingId::HapticsDutyFrequency => Self::HapticsDutyFrequency,
            SettingId::HapticsDutyStrength => Self::HapticsDutyStrength,
            SettingId::HapticsErrorFrequency => Self::HapticsErrorFrequency,
            SettingId::HapticsErrorStrength => Self::HapticsErrorStrength,
            SettingId::HapticsVibrateFrequency => Self::HapticsVibrateFrequency,
            SettingId::HapticsVibrateStrength => Self::HapticsVibrateStrength,
            SettingId::HapticsDutySolidOffset => Self::HapticsDutySolidOffset,
            SettingId::HapticsCurrentThreshold => Self::HapticsCurrentThreshold,
            SettingId::HapticsMinStrength => Self::HapticsMinStrength,
            SettingId::HapticsMaxStrengthSpeed => Self::HapticsMaxStrengthSpeed,
            SettingId::HapticsStrengthCurvature => Self::HapticsStrengthCurvature,
            SettingId::RemoteReceiverType => Self::RemoteReceiverType,
            SettingId::RemoteInputDeadband => Self::RemoteInputDeadband,
            SettingId::LightingOn => Self::LightingOn,
            SettingId::LightingHeadlightsOn => Self::LightingHeadlightsOn,
            SettingId::LightingHeadlightsTransition => Self::LightingHeadlightsTransition,
            SettingId::LightingDirectionTransition => Self::LightingDirectionTransition,
            SettingId::LightingLightsOffWhenLifted => Self::LightingLightsOffWhenLifted,
            SettingId::LightingStatusOnFrontWhenLifted => Self::LightingStatusOnFrontWhenLifted,
            SettingId::LightingFrontMode => Self::LightingFrontMode,
            SettingId::LightingFrontBrightness => Self::LightingFrontBrightness,
            SettingId::LightingFrontColor1 => Self::LightingFrontColor1,
            SettingId::LightingFrontColor2 => Self::LightingFrontColor2,
            SettingId::LightingFrontSpeed => Self::LightingFrontSpeed,
            SettingId::LightingRearMode => Self::LightingRearMode,
            SettingId::LightingRearBrightness => Self::LightingRearBrightness,
            SettingId::LightingRearColor1 => Self::LightingRearColor1,
            SettingId::LightingRearColor2 => Self::LightingRearColor2,
            SettingId::LightingRearSpeed => Self::LightingRearSpeed,
            SettingId::LightingHeadlightsMode => Self::LightingHeadlightsMode,
            SettingId::LightingHeadlightsBrightness => Self::LightingHeadlightsBrightness,
            SettingId::LightingHeadlightsColor1 => Self::LightingHeadlightsColor1,
            SettingId::LightingHeadlightsColor2 => Self::LightingHeadlightsColor2,
            SettingId::LightingHeadlightsSpeed => Self::LightingHeadlightsSpeed,
            SettingId::LightingTaillightsMode => Self::LightingTaillightsMode,
            SettingId::LightingTaillightsBrightness => Self::LightingTaillightsBrightness,
            SettingId::LightingTaillightsColor1 => Self::LightingTaillightsColor1,
            SettingId::LightingTaillightsColor2 => Self::LightingTaillightsColor2,
            SettingId::LightingTaillightsSpeed => Self::LightingTaillightsSpeed,
            SettingId::LightingStatusBrightnessHeadlightsOff => {
                Self::LightingStatusBrightnessHeadlightsOff
            }
            SettingId::LightingStatusBrightnessHeadlightsOn => {
                Self::LightingStatusBrightnessHeadlightsOn
            }
            SettingId::LightingStatusShowSensorsWhileRunning => {
                Self::LightingStatusShowSensorsWhileRunning
            }
            SettingId::LightingStatusMotorUtilizationThreshold => {
                Self::LightingStatusMotorUtilizationThreshold
            }
            SettingId::LightingStatusRedBarPercentage => Self::LightingStatusRedBarPercentage,
            SettingId::LightingStatusIdleTimeout => Self::LightingStatusIdleTimeout,
            SettingId::LightingStatusIdleMode => Self::LightingStatusIdleMode,
            SettingId::LightingStatusIdleBrightness => Self::LightingStatusIdleBrightness,
            SettingId::LightingStatusIdleColor1 => Self::LightingStatusIdleColor1,
            SettingId::LightingStatusIdleColor2 => Self::LightingStatusIdleColor2,
            SettingId::LightingStatusIdleSpeed => Self::LightingStatusIdleSpeed,
            SettingId::PackageDisabled => Self::PackageDisabled,
            SettingId::PushbackHv => Self::PushbackHv,
            SettingId::PushbackLv => Self::PushbackLv,
            SettingId::SensorsAdcchannel1 => Self::SensorsAdcchannel1,
            SettingId::SensorsAdcchannel2 => Self::SensorsAdcchannel2,
            SettingId::SensorsSwapFootpadAdcs => Self::SensorsSwapFootpadAdcs,
            SettingId::SensorsFootFaultBeepEnabled => Self::SensorsFootFaultBeepEnabled,
            SettingId::HardwareBeeperEnabled => Self::HardwareBeeperEnabled,
            SettingId::LightingHardwareMode => Self::LightingHardwareMode,
            SettingId::LightingHardwarePin => Self::LightingHardwarePin,
            SettingId::LightingHardwarePinConfig => Self::LightingHardwarePinConfig,
            SettingId::LightingHardwareStatusOrder => Self::LightingHardwareStatusOrder,
            SettingId::LightingHardwareStatusCount => Self::LightingHardwareStatusCount,
            SettingId::LightingHardwareStatusColorOrder => Self::LightingHardwareStatusColorOrder,
            SettingId::LightingHardwareStatusReverse => Self::LightingHardwareStatusReverse,
            SettingId::LightingHardwareFrontOrder => Self::LightingHardwareFrontOrder,
            SettingId::LightingHardwareFrontCount => Self::LightingHardwareFrontCount,
            SettingId::LightingHardwareFrontColorOrder => Self::LightingHardwareFrontColorOrder,
            SettingId::LightingHardwareFrontReverse => Self::LightingHardwareFrontReverse,
            SettingId::LightingHardwareRearOrder => Self::LightingHardwareRearOrder,
            SettingId::LightingHardwareRearCount => Self::LightingHardwareRearCount,
            SettingId::LightingHardwareRearColorOrder => Self::LightingHardwareRearColorOrder,
            SettingId::LightingHardwareRearReverse => Self::LightingHardwareRearReverse,
            SettingId::BmsEnabled => Self::BmsEnabled,
            SettingId::BmsCellLvThreshold => Self::BmsCellLvThreshold,
            SettingId::BmsCellHvThreshold => Self::BmsCellHvThreshold,
            SettingId::BmsCellBalanceThreshold => Self::BmsCellBalanceThreshold,
            SettingId::BmsCellHtThreshold => Self::BmsCellHtThreshold,
            SettingId::BmsCellLtThreshold => Self::BmsCellLtThreshold,
            SettingId::BmsBmsHtThreshold => Self::BmsBmsHtThreshold,
            SettingId::MotorDriveCurrentLimit => Self::MotorDriveCurrentLimit,
            SettingId::MotorBrakingCurrentLimit => Self::MotorBrakingCurrentLimit,
            SettingId::BatteryCurrentOutLimit => Self::BatteryCurrentOutLimit,
            SettingId::BatteryCurrentInLimit => Self::BatteryCurrentInLimit,
            SettingId::AbsoluteMotorCurrentLimit => Self::AbsoluteMotorCurrentLimit,
            SettingId::InputVoltageMinimum => Self::InputVoltageMinimum,
            SettingId::InputVoltageMaximum => Self::InputVoltageMaximum,
            SettingId::BatteryCutbackStart => Self::BatteryCutbackStart,
            SettingId::BatteryCutbackEnd => Self::BatteryCutbackEnd,
            SettingId::RegenerativeBatteryCutbackStart => Self::RegenerativeBatteryCutbackStart,
            SettingId::RegenerativeBatteryCutbackEnd => Self::RegenerativeBatteryCutbackEnd,
            SettingId::FetTemperatureCutbackStart => Self::FetTemperatureCutbackStart,
            SettingId::FetTemperatureCutbackEnd => Self::FetTemperatureCutbackEnd,
            SettingId::MotorTemperatureCutbackStart => Self::MotorTemperatureCutbackStart,
            SettingId::MotorTemperatureCutbackEnd => Self::MotorTemperatureCutbackEnd,
            SettingId::MotorPowerOutLimit => Self::MotorPowerOutLimit,
            SettingId::RegenerativeMotorPowerLimit => Self::RegenerativeMotorPowerLimit,
            SettingId::MotorDriveCurrentLimitScale => Self::MotorDriveCurrentLimitScale,
            SettingId::MotorBrakingCurrentLimitScale => Self::MotorBrakingCurrentLimitScale,
            SettingId::MotorPoleCount => Self::MotorPoleCount,
            SettingId::MotorGearRatio => Self::MotorGearRatio,
            SettingId::WheelDiameter => Self::WheelDiameter,
            SettingId::BatteryChemistry => Self::BatteryChemistry,
            SettingId::BatterySeriesCellCount => Self::BatterySeriesCellCount,
            SettingId::BatteryCapacity => Self::BatteryCapacity,
            SettingId::BmsType => Self::BmsType,
            SettingId::BmsLimitMode => Self::BmsLimitMode,
            SettingId::BmsTemperatureLimitingEnabled => Self::BmsTemperatureLimitingEnabled,
            SettingId::BmsSocLimitingEnabled => Self::BmsSocLimitingEnabled,
            SettingId::BmsMinimumCellVoltageLimitingEnabled => {
                Self::BmsMinimumCellVoltageLimitingEnabled
            }
            SettingId::BmsMaximumCellVoltageLimitingEnabled => {
                Self::BmsMaximumCellVoltageLimitingEnabled
            }
            SettingId::BmsTemperatureLimitStart => Self::BmsTemperatureLimitStart,
            SettingId::BmsTemperatureLimitEnd => Self::BmsTemperatureLimitEnd,
            SettingId::BmsSocLimitStart => Self::BmsSocLimitStart,
            SettingId::BmsSocLimitEnd => Self::BmsSocLimitEnd,
            SettingId::BmsCellMinimumVoltageLimitStart => Self::BmsCellMinimumVoltageLimitStart,
            SettingId::BmsCellMinimumVoltageLimitEnd => Self::BmsCellMinimumVoltageLimitEnd,
            SettingId::BmsCellMaximumVoltageLimitStart => Self::BmsCellMaximumVoltageLimitStart,
            SettingId::BmsCellMaximumVoltageLimitEnd => Self::BmsCellMaximumVoltageLimitEnd,
            SettingId::BmsCanForwardMode => Self::BmsCanForwardMode,
            SettingId::ControllerId => Self::ControllerId,
            SettingId::CommandTimeout => Self::CommandTimeout,
            SettingId::CommandTimeoutBrakeCurrent => Self::CommandTimeoutBrakeCurrent,
            SettingId::CanStatusRate1 => Self::CanStatusRate1,
            SettingId::CanStatusRate2 => Self::CanStatusRate2,
            SettingId::CanBaudRate => Self::CanBaudRate,
            SettingId::CanMode => Self::CanMode,
            SettingId::ApplicationToUse => Self::ApplicationToUse,
            SettingId::KillSwitchMode => Self::KillSwitchMode,
            SettingId::PpmControlMode => Self::PpmControlMode,
            SettingId::PpmHysteresis => Self::PpmHysteresis,
            SettingId::PpmPulseStart => Self::PpmPulseStart,
            SettingId::PpmPulseEnd => Self::PpmPulseEnd,
            SettingId::PpmPulseCenter => Self::PpmPulseCenter,
            SettingId::PpmSafeStart => Self::PpmSafeStart,
            SettingId::PpmRampTimePositive => Self::PpmRampTimePositive,
            SettingId::PpmRampTimeNegative => Self::PpmRampTimeNegative,
            SettingId::AdcControlMode => Self::AdcControlMode,
            SettingId::AdcHysteresis => Self::AdcHysteresis,
            SettingId::AdcVoltageStart => Self::AdcVoltageStart,
            SettingId::AdcVoltageEnd => Self::AdcVoltageEnd,
            SettingId::AdcVoltageMinimum => Self::AdcVoltageMinimum,
            SettingId::AdcVoltageMaximum => Self::AdcVoltageMaximum,
            SettingId::AdcSafeStart => Self::AdcSafeStart,
            SettingId::AdcRampTimePositive => Self::AdcRampTimePositive,
            SettingId::AdcRampTimeNegative => Self::AdcRampTimeNegative,
            SettingId::NunchukControlMode => Self::NunchukControlMode,
            SettingId::NunchukHysteresis => Self::NunchukHysteresis,
            SettingId::NunchukRampTimePositive => Self::NunchukRampTimePositive,
            SettingId::NunchukRampTimeNegative => Self::NunchukRampTimeNegative,
            SettingId::ImuType => Self::ImuType,
            SettingId::ImuMode => Self::ImuMode,
            SettingId::ImuFilter => Self::ImuFilter,
            SettingId::ImuSampleRate => Self::ImuSampleRate,
            SettingId::ImuUseMagnetometer => Self::ImuUseMagnetometer,
        }
    }
}

impl From<SettingIdDto> for SettingId {
    // Keep this exhaustive UniFFI projection beside its inverse so new IDs cannot be omitted.
    #[allow(clippy::too_many_lines)]
    fn from(value: SettingIdDto) -> Self {
        match value {
            SettingIdDto::Headlight => Self::Headlight,
            SettingIdDto::HighBeam => Self::HighBeam,
            SettingIdDto::TiltbackSpeed => Self::TiltbackSpeed,
            SettingIdDto::PwmTiltback => Self::PwmTiltback,
            SettingIdDto::PedalHardness => Self::PedalHardness,
            SettingIdDto::DisplayBrightness => Self::DisplayBrightness,
            SettingIdDto::DisplayUnits => Self::DisplayUnits,
            SettingIdDto::BeeperVolumePercent => Self::BeeperVolumePercent,
            SettingIdDto::DynamicAssist => Self::DynamicAssist,
            SettingIdDto::PedalDipCompensation => Self::PedalDipCompensation,
            SettingIdDto::LateralTiltLimit => Self::LateralTiltLimit,
            SettingIdDto::VoltageCorrection => Self::VoltageCorrection,
            SettingIdDto::ChargeLimitDiagnostic => Self::ChargeLimitDiagnostic,
            SettingIdDto::HighSpeedMode => Self::HighSpeedMode,
            SettingIdDto::LowBatteryMode => Self::LowBatteryMode,
            SettingIdDto::TransportMode => Self::TransportMode,
            SettingIdDto::SpeedAlarmThreshold => Self::SpeedAlarmThreshold,
            SettingIdDto::PedalAngle => Self::PedalAngle,
            SettingIdDto::RidingPreset => Self::RidingPreset,
            SettingIdDto::BrakeOverpressureAlarm => Self::BrakeOverpressureAlarm,
            SettingIdDto::PedalMode => Self::PedalMode,
            SettingIdDto::RollAngleMode => Self::RollAngleMode,
            SettingIdDto::SpeedAlarmMode => Self::SpeedAlarmMode,
            SettingIdDto::MaximumSpeed => Self::MaximumSpeed,
            SettingIdDto::BeeperVolumeLevel => Self::BeeperVolumeLevel,
            SettingIdDto::LightingPattern => Self::LightingPattern,
            SettingIdDto::AccelerationAssist => Self::AccelerationAssist,
            SettingIdDto::Taillight => Self::Taillight,
            SettingIdDto::AutoShutdownRemaining => Self::AutoShutdownRemaining,
            SettingIdDto::PowerOffDelay => Self::PowerOffDelay,
            SettingIdDto::ChargeMode => Self::ChargeMode,
            SettingIdDto::PushbackDutyAngle => Self::PushbackDutyAngle,
            SettingIdDto::PushbackDutySpeed => Self::PushbackDutySpeed,
            SettingIdDto::PushbackReturnSpeed => Self::PushbackReturnSpeed,
            SettingIdDto::PushbackDutyBeepEnabled => Self::PushbackDutyBeepEnabled,
            SettingIdDto::PushbackPersistentFatalError => Self::PushbackPersistentFatalError,
            SettingIdDto::PushbackHighVoltageAngle => Self::PushbackHighVoltageAngle,
            SettingIdDto::PushbackHighVoltageSpeed => Self::PushbackHighVoltageSpeed,
            SettingIdDto::PushbackLowVoltageAngle => Self::PushbackLowVoltageAngle,
            SettingIdDto::PushbackLowVoltageSpeed => Self::PushbackLowVoltageSpeed,
            SettingIdDto::HapticsDutyFrequency => Self::HapticsDutyFrequency,
            SettingIdDto::HapticsDutyStrength => Self::HapticsDutyStrength,
            SettingIdDto::HapticsErrorFrequency => Self::HapticsErrorFrequency,
            SettingIdDto::HapticsErrorStrength => Self::HapticsErrorStrength,
            SettingIdDto::HapticsVibrateFrequency => Self::HapticsVibrateFrequency,
            SettingIdDto::HapticsVibrateStrength => Self::HapticsVibrateStrength,
            SettingIdDto::HapticsDutySolidOffset => Self::HapticsDutySolidOffset,
            SettingIdDto::HapticsCurrentThreshold => Self::HapticsCurrentThreshold,
            SettingIdDto::HapticsMinStrength => Self::HapticsMinStrength,
            SettingIdDto::HapticsMaxStrengthSpeed => Self::HapticsMaxStrengthSpeed,
            SettingIdDto::HapticsStrengthCurvature => Self::HapticsStrengthCurvature,
            SettingIdDto::RemoteReceiverType => Self::RemoteReceiverType,
            SettingIdDto::RemoteInputDeadband => Self::RemoteInputDeadband,
            SettingIdDto::LightingOn => Self::LightingOn,
            SettingIdDto::LightingHeadlightsOn => Self::LightingHeadlightsOn,
            SettingIdDto::LightingHeadlightsTransition => Self::LightingHeadlightsTransition,
            SettingIdDto::LightingDirectionTransition => Self::LightingDirectionTransition,
            SettingIdDto::LightingLightsOffWhenLifted => Self::LightingLightsOffWhenLifted,
            SettingIdDto::LightingStatusOnFrontWhenLifted => Self::LightingStatusOnFrontWhenLifted,
            SettingIdDto::LightingFrontMode => Self::LightingFrontMode,
            SettingIdDto::LightingFrontBrightness => Self::LightingFrontBrightness,
            SettingIdDto::LightingFrontColor1 => Self::LightingFrontColor1,
            SettingIdDto::LightingFrontColor2 => Self::LightingFrontColor2,
            SettingIdDto::LightingFrontSpeed => Self::LightingFrontSpeed,
            SettingIdDto::LightingRearMode => Self::LightingRearMode,
            SettingIdDto::LightingRearBrightness => Self::LightingRearBrightness,
            SettingIdDto::LightingRearColor1 => Self::LightingRearColor1,
            SettingIdDto::LightingRearColor2 => Self::LightingRearColor2,
            SettingIdDto::LightingRearSpeed => Self::LightingRearSpeed,
            SettingIdDto::LightingHeadlightsMode => Self::LightingHeadlightsMode,
            SettingIdDto::LightingHeadlightsBrightness => Self::LightingHeadlightsBrightness,
            SettingIdDto::LightingHeadlightsColor1 => Self::LightingHeadlightsColor1,
            SettingIdDto::LightingHeadlightsColor2 => Self::LightingHeadlightsColor2,
            SettingIdDto::LightingHeadlightsSpeed => Self::LightingHeadlightsSpeed,
            SettingIdDto::LightingTaillightsMode => Self::LightingTaillightsMode,
            SettingIdDto::LightingTaillightsBrightness => Self::LightingTaillightsBrightness,
            SettingIdDto::LightingTaillightsColor1 => Self::LightingTaillightsColor1,
            SettingIdDto::LightingTaillightsColor2 => Self::LightingTaillightsColor2,
            SettingIdDto::LightingTaillightsSpeed => Self::LightingTaillightsSpeed,
            SettingIdDto::LightingStatusBrightnessHeadlightsOff => {
                Self::LightingStatusBrightnessHeadlightsOff
            }
            SettingIdDto::LightingStatusBrightnessHeadlightsOn => {
                Self::LightingStatusBrightnessHeadlightsOn
            }
            SettingIdDto::LightingStatusShowSensorsWhileRunning => {
                Self::LightingStatusShowSensorsWhileRunning
            }
            SettingIdDto::LightingStatusMotorUtilizationThreshold => {
                Self::LightingStatusMotorUtilizationThreshold
            }
            SettingIdDto::LightingStatusRedBarPercentage => Self::LightingStatusRedBarPercentage,
            SettingIdDto::LightingStatusIdleTimeout => Self::LightingStatusIdleTimeout,
            SettingIdDto::LightingStatusIdleMode => Self::LightingStatusIdleMode,
            SettingIdDto::LightingStatusIdleBrightness => Self::LightingStatusIdleBrightness,
            SettingIdDto::LightingStatusIdleColor1 => Self::LightingStatusIdleColor1,
            SettingIdDto::LightingStatusIdleColor2 => Self::LightingStatusIdleColor2,
            SettingIdDto::LightingStatusIdleSpeed => Self::LightingStatusIdleSpeed,
            SettingIdDto::PackageDisabled => Self::PackageDisabled,
            SettingIdDto::PushbackHv => Self::PushbackHv,
            SettingIdDto::PushbackLv => Self::PushbackLv,
            SettingIdDto::SensorsAdcchannel1 => Self::SensorsAdcchannel1,
            SettingIdDto::SensorsAdcchannel2 => Self::SensorsAdcchannel2,
            SettingIdDto::SensorsSwapFootpadAdcs => Self::SensorsSwapFootpadAdcs,
            SettingIdDto::SensorsFootFaultBeepEnabled => Self::SensorsFootFaultBeepEnabled,
            SettingIdDto::HardwareBeeperEnabled => Self::HardwareBeeperEnabled,
            SettingIdDto::LightingHardwareMode => Self::LightingHardwareMode,
            SettingIdDto::LightingHardwarePin => Self::LightingHardwarePin,
            SettingIdDto::LightingHardwarePinConfig => Self::LightingHardwarePinConfig,
            SettingIdDto::LightingHardwareStatusOrder => Self::LightingHardwareStatusOrder,
            SettingIdDto::LightingHardwareStatusCount => Self::LightingHardwareStatusCount,
            SettingIdDto::LightingHardwareStatusColorOrder => {
                Self::LightingHardwareStatusColorOrder
            }
            SettingIdDto::LightingHardwareStatusReverse => Self::LightingHardwareStatusReverse,
            SettingIdDto::LightingHardwareFrontOrder => Self::LightingHardwareFrontOrder,
            SettingIdDto::LightingHardwareFrontCount => Self::LightingHardwareFrontCount,
            SettingIdDto::LightingHardwareFrontColorOrder => Self::LightingHardwareFrontColorOrder,
            SettingIdDto::LightingHardwareFrontReverse => Self::LightingHardwareFrontReverse,
            SettingIdDto::LightingHardwareRearOrder => Self::LightingHardwareRearOrder,
            SettingIdDto::LightingHardwareRearCount => Self::LightingHardwareRearCount,
            SettingIdDto::LightingHardwareRearColorOrder => Self::LightingHardwareRearColorOrder,
            SettingIdDto::LightingHardwareRearReverse => Self::LightingHardwareRearReverse,
            SettingIdDto::BmsEnabled => Self::BmsEnabled,
            SettingIdDto::BmsCellLvThreshold => Self::BmsCellLvThreshold,
            SettingIdDto::BmsCellHvThreshold => Self::BmsCellHvThreshold,
            SettingIdDto::BmsCellBalanceThreshold => Self::BmsCellBalanceThreshold,
            SettingIdDto::BmsCellHtThreshold => Self::BmsCellHtThreshold,
            SettingIdDto::BmsCellLtThreshold => Self::BmsCellLtThreshold,
            SettingIdDto::BmsBmsHtThreshold => Self::BmsBmsHtThreshold,
            SettingIdDto::MotorDriveCurrentLimit => Self::MotorDriveCurrentLimit,
            SettingIdDto::MotorBrakingCurrentLimit => Self::MotorBrakingCurrentLimit,
            SettingIdDto::BatteryCurrentOutLimit => Self::BatteryCurrentOutLimit,
            SettingIdDto::BatteryCurrentInLimit => Self::BatteryCurrentInLimit,
            SettingIdDto::AbsoluteMotorCurrentLimit => Self::AbsoluteMotorCurrentLimit,
            SettingIdDto::InputVoltageMinimum => Self::InputVoltageMinimum,
            SettingIdDto::InputVoltageMaximum => Self::InputVoltageMaximum,
            SettingIdDto::BatteryCutbackStart => Self::BatteryCutbackStart,
            SettingIdDto::BatteryCutbackEnd => Self::BatteryCutbackEnd,
            SettingIdDto::RegenerativeBatteryCutbackStart => Self::RegenerativeBatteryCutbackStart,
            SettingIdDto::RegenerativeBatteryCutbackEnd => Self::RegenerativeBatteryCutbackEnd,
            SettingIdDto::FetTemperatureCutbackStart => Self::FetTemperatureCutbackStart,
            SettingIdDto::FetTemperatureCutbackEnd => Self::FetTemperatureCutbackEnd,
            SettingIdDto::MotorTemperatureCutbackStart => Self::MotorTemperatureCutbackStart,
            SettingIdDto::MotorTemperatureCutbackEnd => Self::MotorTemperatureCutbackEnd,
            SettingIdDto::MotorPowerOutLimit => Self::MotorPowerOutLimit,
            SettingIdDto::RegenerativeMotorPowerLimit => Self::RegenerativeMotorPowerLimit,
            SettingIdDto::MotorDriveCurrentLimitScale => Self::MotorDriveCurrentLimitScale,
            SettingIdDto::MotorBrakingCurrentLimitScale => Self::MotorBrakingCurrentLimitScale,
            SettingIdDto::MotorPoleCount => Self::MotorPoleCount,
            SettingIdDto::MotorGearRatio => Self::MotorGearRatio,
            SettingIdDto::WheelDiameter => Self::WheelDiameter,
            SettingIdDto::BatteryChemistry => Self::BatteryChemistry,
            SettingIdDto::BatterySeriesCellCount => Self::BatterySeriesCellCount,
            SettingIdDto::BatteryCapacity => Self::BatteryCapacity,
            SettingIdDto::BmsType => Self::BmsType,
            SettingIdDto::BmsLimitMode => Self::BmsLimitMode,
            SettingIdDto::BmsTemperatureLimitingEnabled => Self::BmsTemperatureLimitingEnabled,
            SettingIdDto::BmsSocLimitingEnabled => Self::BmsSocLimitingEnabled,
            SettingIdDto::BmsMinimumCellVoltageLimitingEnabled => {
                Self::BmsMinimumCellVoltageLimitingEnabled
            }
            SettingIdDto::BmsMaximumCellVoltageLimitingEnabled => {
                Self::BmsMaximumCellVoltageLimitingEnabled
            }
            SettingIdDto::BmsTemperatureLimitStart => Self::BmsTemperatureLimitStart,
            SettingIdDto::BmsTemperatureLimitEnd => Self::BmsTemperatureLimitEnd,
            SettingIdDto::BmsSocLimitStart => Self::BmsSocLimitStart,
            SettingIdDto::BmsSocLimitEnd => Self::BmsSocLimitEnd,
            SettingIdDto::BmsCellMinimumVoltageLimitStart => Self::BmsCellMinimumVoltageLimitStart,
            SettingIdDto::BmsCellMinimumVoltageLimitEnd => Self::BmsCellMinimumVoltageLimitEnd,
            SettingIdDto::BmsCellMaximumVoltageLimitStart => Self::BmsCellMaximumVoltageLimitStart,
            SettingIdDto::BmsCellMaximumVoltageLimitEnd => Self::BmsCellMaximumVoltageLimitEnd,
            SettingIdDto::BmsCanForwardMode => Self::BmsCanForwardMode,
            SettingIdDto::ControllerId => Self::ControllerId,
            SettingIdDto::CommandTimeout => Self::CommandTimeout,
            SettingIdDto::CommandTimeoutBrakeCurrent => Self::CommandTimeoutBrakeCurrent,
            SettingIdDto::CanStatusRate1 => Self::CanStatusRate1,
            SettingIdDto::CanStatusRate2 => Self::CanStatusRate2,
            SettingIdDto::CanBaudRate => Self::CanBaudRate,
            SettingIdDto::CanMode => Self::CanMode,
            SettingIdDto::ApplicationToUse => Self::ApplicationToUse,
            SettingIdDto::KillSwitchMode => Self::KillSwitchMode,
            SettingIdDto::PpmControlMode => Self::PpmControlMode,
            SettingIdDto::PpmHysteresis => Self::PpmHysteresis,
            SettingIdDto::PpmPulseStart => Self::PpmPulseStart,
            SettingIdDto::PpmPulseEnd => Self::PpmPulseEnd,
            SettingIdDto::PpmPulseCenter => Self::PpmPulseCenter,
            SettingIdDto::PpmSafeStart => Self::PpmSafeStart,
            SettingIdDto::PpmRampTimePositive => Self::PpmRampTimePositive,
            SettingIdDto::PpmRampTimeNegative => Self::PpmRampTimeNegative,
            SettingIdDto::AdcControlMode => Self::AdcControlMode,
            SettingIdDto::AdcHysteresis => Self::AdcHysteresis,
            SettingIdDto::AdcVoltageStart => Self::AdcVoltageStart,
            SettingIdDto::AdcVoltageEnd => Self::AdcVoltageEnd,
            SettingIdDto::AdcVoltageMinimum => Self::AdcVoltageMinimum,
            SettingIdDto::AdcVoltageMaximum => Self::AdcVoltageMaximum,
            SettingIdDto::AdcSafeStart => Self::AdcSafeStart,
            SettingIdDto::AdcRampTimePositive => Self::AdcRampTimePositive,
            SettingIdDto::AdcRampTimeNegative => Self::AdcRampTimeNegative,
            SettingIdDto::NunchukControlMode => Self::NunchukControlMode,
            SettingIdDto::NunchukHysteresis => Self::NunchukHysteresis,
            SettingIdDto::NunchukRampTimePositive => Self::NunchukRampTimePositive,
            SettingIdDto::NunchukRampTimeNegative => Self::NunchukRampTimeNegative,
            SettingIdDto::ImuType => Self::ImuType,
            SettingIdDto::ImuMode => Self::ImuMode,
            SettingIdDto::ImuFilter => Self::ImuFilter,
            SettingIdDto::ImuSampleRate => Self::ImuSampleRate,
            SettingIdDto::ImuUseMagnetometer => Self::ImuUseMagnetometer,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
/// UniFFI-ready semantic setting value.
pub enum DeviceSettingValueDto {
    /// Explicit on/off value.
    Boolean(bool),
    /// Fixed-point numeric value in descriptor units.
    Number(i32),
    /// Descriptor option identifier.
    Choice(u16),
    /// Explicitly disabled functionality.
    Disabled,
}

impl From<DeviceSettingValue> for DeviceSettingValueDto {
    fn from(value: DeviceSettingValue) -> Self {
        match value {
            DeviceSettingValue::Boolean(value) => Self::Boolean(value),
            DeviceSettingValue::Number(value) => Self::Number(value),
            DeviceSettingValue::Choice(value) => Self::Choice(value),
            DeviceSettingValue::Disabled => Self::Disabled,
        }
    }
}

impl From<DeviceSettingValueDto> for DeviceSettingValue {
    fn from(value: DeviceSettingValueDto) -> Self {
        match value {
            DeviceSettingValueDto::Boolean(value) => Self::Boolean(value),
            DeviceSettingValueDto::Number(value) => Self::Number(value),
            DeviceSettingValueDto::Choice(value) => Self::Choice(value),
            DeviceSettingValueDto::Disabled => Self::Disabled,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
/// UniFFI-ready semantic action identifier.
pub enum DeviceActionIdDto {
    /// Sound the device horn.
    Horn,
    /// Clear the trip meter.
    ResetTripMeter,
    /// Enter or advance gyro calibration.
    GyroCalibration,
}

impl From<DeviceActionId> for DeviceActionIdDto {
    fn from(value: DeviceActionId) -> Self {
        match value {
            DeviceActionId::Horn => Self::Horn,
            DeviceActionId::ResetTripMeter => Self::ResetTripMeter,
            DeviceActionId::GyroCalibration => Self::GyroCalibration,
        }
    }
}

impl From<DeviceActionIdDto> for DeviceActionId {
    fn from(value: DeviceActionIdDto) -> Self {
        match value {
            DeviceActionIdDto::Horn => Self::Horn,
            DeviceActionIdDto::ResetTripMeter => Self::ResetTripMeter,
            DeviceActionIdDto::GyroCalibration => Self::GyroCalibration,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
/// UniFFI-ready semantic action procedure step.
pub enum DeviceActionStepDto {
    /// Invoke an immediate action.
    Invoke,
    /// Prepare gyro calibration.
    PrepareGyroCalibration,
    /// Start gyro calibration.
    StartGyroCalibration,
}

impl From<DeviceActionStep> for DeviceActionStepDto {
    fn from(value: DeviceActionStep) -> Self {
        match value {
            DeviceActionStep::Invoke => Self::Invoke,
            DeviceActionStep::PrepareGyroCalibration => Self::PrepareGyroCalibration,
            DeviceActionStep::StartGyroCalibration => Self::StartGyroCalibration,
        }
    }
}

impl From<DeviceActionStepDto> for DeviceActionStep {
    fn from(value: DeviceActionStepDto) -> Self {
        match value {
            DeviceActionStepDto::Invoke => Self::Invoke,
            DeviceActionStepDto::PrepareGyroCalibration => Self::PrepareGyroCalibration,
            DeviceActionStepDto::StartGyroCalibration => Self::StartGyroCalibration,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
/// UniFFI-ready semantic action request.
pub struct DeviceActionRequestDto {
    /// Stable action identifier.
    pub id: DeviceActionIdDto,
    /// Procedure step.
    pub step: DeviceActionStepDto,
}

impl From<DeviceActionRequest> for DeviceActionRequestDto {
    fn from(value: DeviceActionRequest) -> Self {
        Self {
            id: value.id.into(),
            step: value.step.into(),
        }
    }
}

impl From<DeviceActionRequestDto> for DeviceActionRequest {
    fn from(value: DeviceActionRequestDto) -> Self {
        Self {
            id: value.id.into(),
            step: value.step.into(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
/// UniFFI-ready device command.
pub enum DeviceCommandDto {
    /// Request protocol or device identity.
    RequestIdentity,

    /// Request a telemetry update.
    RequestTelemetry,

    /// Request firmware or protocol version information.
    RequestFirmwareInfo,

    /// Request battery or BMS information.
    RequestBatteryInfo,

    /// Request device diagnostics.
    RequestDiagnostics,

    /// Request historical fault information.
    RequestFaultHistory,

    /// Request current settings without changing device state.
    RequestSettings,

    /// Reset or otherwise invoke a semantic action.
    InvokeAction(DeviceActionRequestDto),

    /// Submit a semantic settings request.
    SetSetting {
        /// Stable semantic setting identifier.
        id: SettingIdDto,
        /// Descriptor-shaped value in semantic units.
        value: DeviceSettingValueDto,
    },

    /// Set the device lights.
    SetLights(LightStateDto),

    /// Set the taillight state.
    SetTaillight(LightStateDto),

    /// Sound a device horn or alert.
    SoundHorn,

    /// Set raw motor current.
    SetRawMotorCurrent {
        /// Target motor/phase current in milliamps.
        current: i32,
    },
}

impl From<DeviceCommand> for DeviceCommandDto {
    fn from(command: DeviceCommand) -> Self {
        match command {
            DeviceCommand::RequestIdentity => Self::RequestIdentity,
            DeviceCommand::RequestTelemetry => Self::RequestTelemetry,
            DeviceCommand::RequestFirmwareInfo => Self::RequestFirmwareInfo,
            DeviceCommand::RequestBatteryInfo => Self::RequestBatteryInfo,
            DeviceCommand::RequestDiagnostics => Self::RequestDiagnostics,
            DeviceCommand::RequestFaultHistory => Self::RequestFaultHistory,
            DeviceCommand::RequestSettings => Self::RequestSettings,
            DeviceCommand::SetSetting { id, value } => Self::SetSetting {
                id: id.into(),
                value: value.into(),
            },
            DeviceCommand::InvokeAction(request) => Self::InvokeAction(request.into()),
            DeviceCommand::SetLights(state) => Self::SetLights(state.into()),
            DeviceCommand::SetTaillight(state) => Self::SetTaillight(state.into()),
            DeviceCommand::SoundHorn => Self::SoundHorn,
            DeviceCommand::SetRawMotorCurrent { current } => Self::SetRawMotorCurrent {
                current: current.as_milliamps(),
            },
        }
    }
}

impl From<DeviceCommandDto> for DeviceCommand {
    fn from(command: DeviceCommandDto) -> Self {
        match command {
            DeviceCommandDto::RequestIdentity => Self::RequestIdentity,
            DeviceCommandDto::RequestTelemetry => Self::RequestTelemetry,
            DeviceCommandDto::RequestFirmwareInfo => Self::RequestFirmwareInfo,
            DeviceCommandDto::RequestBatteryInfo => Self::RequestBatteryInfo,
            DeviceCommandDto::RequestDiagnostics => Self::RequestDiagnostics,
            DeviceCommandDto::RequestFaultHistory => Self::RequestFaultHistory,
            DeviceCommandDto::RequestSettings => Self::RequestSettings,
            DeviceCommandDto::SetSetting { id, value } => Self::SetSetting {
                id: id.into(),
                value: value.into(),
            },
            DeviceCommandDto::InvokeAction(request) => Self::InvokeAction(request.into()),
            DeviceCommandDto::SetLights(state) => Self::SetLights(state.into()),
            DeviceCommandDto::SetTaillight(state) => Self::SetTaillight(state.into()),
            DeviceCommandDto::SoundHorn => Self::SoundHorn,
            DeviceCommandDto::SetRawMotorCurrent { current } => Self::SetRawMotorCurrent {
                current: PhaseCurrent::from_milliamps(current),
            },
        }
    }
}

/// UniFFI-ready light state.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LightStateDto {
    /// Lights off.
    Off,

    /// Lights on.
    On,

    /// Begode strobe/running-light mode.
    Strobe,
}

/// UniFFI-ready acceleration-assist state.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AccelerationAssistStateDto {
    /// Acceleration assist is disabled.
    Disabled,

    /// Acceleration assist is enabled.
    Enabled,
}

impl From<AccelerationAssistState> for AccelerationAssistStateDto {
    fn from(state: AccelerationAssistState) -> Self {
        match state {
            AccelerationAssistState::Disabled => Self::Disabled,
            AccelerationAssistState::Enabled => Self::Enabled,
        }
    }
}

impl From<AccelerationAssistStateDto> for AccelerationAssistState {
    fn from(state: AccelerationAssistStateDto) -> Self {
        match state {
            AccelerationAssistStateDto::Disabled => Self::Disabled,
            AccelerationAssistStateDto::Enabled => Self::Enabled,
        }
    }
}

/// UniFFI-ready pedal stiffness mode.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PedalModeDto {
    /// Firm pedal response.
    Hard,

    /// Mid-range pedal response.
    Medium,

    /// Soft pedal response.
    Soft,
}

impl From<PedalMode> for PedalModeDto {
    fn from(mode: PedalMode) -> Self {
        match mode {
            PedalMode::Hard => Self::Hard,
            PedalMode::Medium => Self::Medium,
            PedalMode::Soft => Self::Soft,
        }
    }
}

impl From<PedalModeDto> for PedalMode {
    fn from(mode: PedalModeDto) -> Self {
        match mode {
            PedalModeDto::Hard => Self::Hard,
            PedalModeDto::Medium => Self::Medium,
            PedalModeDto::Soft => Self::Soft,
        }
    }
}

/// UniFFI-ready Falcon roll-angle sensitivity.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RollAngleDto {
    /// Low roll-angle sensitivity.
    Low,

    /// Medium roll-angle sensitivity.
    Medium,

    /// High roll-angle sensitivity.
    High,
}

impl From<RollAngle> for RollAngleDto {
    fn from(angle: RollAngle) -> Self {
        match angle {
            RollAngle::Low => Self::Low,
            RollAngle::Medium => Self::Medium,
            RollAngle::High => Self::High,
        }
    }
}

impl From<RollAngleDto> for RollAngle {
    fn from(angle: RollAngleDto) -> Self {
        match angle {
            RollAngleDto::Low => Self::Low,
            RollAngleDto::Medium => Self::Medium,
            RollAngleDto::High => Self::High,
        }
    }
}

/// UniFFI-ready Begode speed-alarm mode.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SpeedAlarmModeDto {
    /// Both speed alarms are enabled.
    Both,
    /// Only the first-stage speed alarm is enabled.
    StageOneOnly,
    /// Speed alarms are disabled.
    Off,
    /// Firmware-controlled PWM tiltback mode.
    PwmTiltback,
}

impl From<SpeedAlarmMode> for SpeedAlarmModeDto {
    fn from(mode: SpeedAlarmMode) -> Self {
        match mode {
            SpeedAlarmMode::Both => Self::Both,
            SpeedAlarmMode::StageOneOnly => Self::StageOneOnly,
            SpeedAlarmMode::Off => Self::Off,
            SpeedAlarmMode::PwmTiltback => Self::PwmTiltback,
        }
    }
}

impl From<SpeedAlarmModeDto> for SpeedAlarmMode {
    fn from(mode: SpeedAlarmModeDto) -> Self {
        match mode {
            SpeedAlarmModeDto::Both => Self::Both,
            SpeedAlarmModeDto::StageOneOnly => Self::StageOneOnly,
            SpeedAlarmModeDto::Off => Self::Off,
            SpeedAlarmModeDto::PwmTiltback => Self::PwmTiltback,
        }
    }
}

impl From<LightState> for LightStateDto {
    fn from(state: LightState) -> Self {
        match state {
            LightState::Off => Self::Off,
            LightState::On => Self::On,
            LightState::Strobe => Self::Strobe,
        }
    }
}

impl From<LightStateDto> for LightState {
    fn from(state: LightStateDto) -> Self {
        match state {
            LightStateDto::Off => Self::Off,
            LightStateDto::On => Self::On,
            LightStateDto::Strobe => Self::Strobe,
        }
    }
}

/// UniFFI-ready safety class.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SafetyClassDto {
    /// Read-only request with no state change expected.
    ReadOnly,

    /// Benign control such as lights or horn.
    BenignControl,

    /// Setting that should only be changed while stationary.
    StationaryOnly,

    /// Direct actuation or motion-affecting control.
    Actuation,

    /// Firmware update or firmware mutation operation.
    Firmware,
}

impl From<SafetyClass> for SafetyClassDto {
    fn from(class: SafetyClass) -> Self {
        match class {
            SafetyClass::ReadOnly => Self::ReadOnly,
            SafetyClass::BenignControl => Self::BenignControl,
            SafetyClass::StationaryOnly => Self::StationaryOnly,
            SafetyClass::Actuation => Self::Actuation,
            SafetyClass::Firmware => Self::Firmware,
        }
    }
}

/// UniFFI-ready battery page kind.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BatteryPageKindDto {
    /// Metadata-only page.
    Metadata,

    /// Typed cell-voltage page.
    CellVoltage,

    /// Typed temperature/status page.
    Temperature,

    /// Raw or reserved page.
    Raw,
}

impl From<BatteryPageKind> for BatteryPageKindDto {
    fn from(kind: BatteryPageKind) -> Self {
        match kind {
            BatteryPageKind::Metadata => Self::Metadata,
            BatteryPageKind::CellVoltage => Self::CellVoltage,
            BatteryPageKind::Temperature => Self::Temperature,
            BatteryPageKind::Raw => Self::Raw,
        }
    }
}

/// UniFFI-ready value source.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ValueSourceDto {
    /// Value was reported directly by the device.
    Reported,

    /// Value was calculated from other values.
    Calculated,

    /// Value was estimated from incomplete evidence.
    Estimated,
}

impl From<ValueSource> for ValueSourceDto {
    fn from(source: ValueSource) -> Self {
        match source {
            ValueSource::Reported => Self::Reported,
            ValueSource::Calculated => Self::Calculated,
            ValueSource::Estimated => Self::Estimated,
        }
    }
}

/// UniFFI-ready value quality.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ValueQualityDto {
    /// Value is directly supported by observed data.
    Known,

    /// Value is inferred from partial or indirect evidence.
    Inferred,
}

impl From<ValueQuality> for ValueQualityDto {
    fn from(quality: ValueQuality) -> Self {
        match quality {
            ValueQuality::Known => Self::Known,
            ValueQuality::Inferred => Self::Inferred,
        }
    }
}

/// UniFFI-ready verification status.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VerificationStatusDto {
    /// Not yet verified.
    Unverified,

    /// Inferred from partial evidence.
    Inferred,

    /// Verified against source-attributed protocol documentation.
    SourceVerified,

    /// Verified against Bluetooth hardware.
    HardwareVerified,

    /// Verified against both source and hardware evidence.
    SourceAndHardwareVerified,
}

impl From<VerificationStatus> for VerificationStatusDto {
    fn from(verification: VerificationStatus) -> Self {
        match verification {
            VerificationStatus::Unverified => Self::Unverified,
            VerificationStatus::Inferred => Self::Inferred,
            VerificationStatus::SourceVerified => Self::SourceVerified,
            VerificationStatus::HardwareVerified => Self::HardwareVerified,
            VerificationStatus::SourceAndHardwareVerified => Self::SourceAndHardwareVerified,
        }
    }
}

impl From<ValueSourceDto> for ValueSource {
    fn from(source: ValueSourceDto) -> Self {
        match source {
            ValueSourceDto::Reported => Self::Reported,
            ValueSourceDto::Calculated => Self::Calculated,
            ValueSourceDto::Estimated => Self::Estimated,
        }
    }
}

impl From<ValueQualityDto> for ValueQuality {
    fn from(quality: ValueQualityDto) -> Self {
        match quality {
            ValueQualityDto::Known => Self::Known,
            ValueQualityDto::Inferred => Self::Inferred,
        }
    }
}

impl From<VerificationStatusDto> for VerificationStatus {
    fn from(verification: VerificationStatusDto) -> Self {
        match verification {
            VerificationStatusDto::Unverified => Self::Unverified,
            VerificationStatusDto::Inferred => Self::Inferred,
            VerificationStatusDto::SourceVerified => Self::SourceVerified,
            VerificationStatusDto::HardwareVerified => Self::HardwareVerified,
            VerificationStatusDto::SourceAndHardwareVerified => Self::SourceAndHardwareVerified,
        }
    }
}

/// UniFFI-ready diagnostic severity.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DiagnosticSeverityDto {
    /// Informational diagnostic.
    Info,

    /// Warning diagnostic.
    Warning,

    /// Error diagnostic.
    Error,
}

impl From<DiagnosticSeverity> for DiagnosticSeverityDto {
    fn from(severity: DiagnosticSeverity) -> Self {
        match severity {
            DiagnosticSeverity::Info => Self::Info,
            DiagnosticSeverity::Warning => Self::Warning,
            DiagnosticSeverity::Error => Self::Error,
        }
    }
}

/// UniFFI-ready charging state.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ChargeModeDto {
    /// Charging state is unknown, collecting evidence, or stale.
    Unknown,
    /// The device reports that charging is active.
    Charging,

    /// The device reports that charging is not active.
    NotCharging,
}

impl From<ChargeMode> for ChargeModeDto {
    fn from(mode: ChargeMode) -> Self {
        match mode {
            ChargeMode::Unknown => Self::Unknown,
            ChargeMode::Charging => Self::Charging,
            ChargeMode::NotCharging => Self::NotCharging,
        }
    }
}

/// UniFFI-ready ride operating state.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RideOperatingStateDto {
    /// No live evidence has established whether the vehicle is parked, riding, or charging.
    Unknown,

    /// Explicit telemetry indicates the vehicle is parked.
    Parked,

    /// Live telemetry indicates the vehicle is stationary without explicit parked/off evidence.
    Standing,

    /// Telemetry indicates the vehicle is moving or balancing under ride context.
    Riding,

    /// Telemetry indicates charger-connected/charging state.
    Charging,
}

impl From<RideOperatingState> for RideOperatingStateDto {
    fn from(state: RideOperatingState) -> Self {
        match state {
            RideOperatingState::Unknown => Self::Unknown,
            RideOperatingState::Parked => Self::Parked,
            RideOperatingState::Standing => Self::Standing,
            RideOperatingState::Riding => Self::Riding,
            RideOperatingState::Charging => Self::Charging,
        }
    }
}

impl From<RideOperatingStateDto> for RideOperatingState {
    fn from(state: RideOperatingStateDto) -> Self {
        match state {
            RideOperatingStateDto::Unknown => Self::Unknown,
            RideOperatingStateDto::Parked => Self::Parked,
            RideOperatingStateDto::Standing => Self::Standing,
            RideOperatingStateDto::Riding => Self::Riding,
            RideOperatingStateDto::Charging => Self::Charging,
        }
    }
}

impl From<ChargeModeDto> for ChargeMode {
    fn from(mode: ChargeModeDto) -> Self {
        match mode {
            ChargeModeDto::Unknown => Self::Unknown,
            ChargeModeDto::Charging => Self::Charging,
            ChargeModeDto::NotCharging => Self::NotCharging,
        }
    }
}

/// UniFFI-ready controller operating mode.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RideOperatingModeDto {
    /// The protocol reported an unsupported mode value.
    Unknown,
    /// Normal upright balancing mode.
    Normal,
    /// Upside-down darkride mode.
    Darkride,
    /// Hand-test mode.
    Handtest,
    /// Flywheel test mode.
    Flywheel,
}

impl From<RideOperatingMode> for RideOperatingModeDto {
    fn from(mode: RideOperatingMode) -> Self {
        match mode {
            RideOperatingMode::Unknown => Self::Unknown,
            RideOperatingMode::Normal => Self::Normal,
            RideOperatingMode::Darkride => Self::Darkride,
            RideOperatingMode::Handtest => Self::Handtest,
            RideOperatingMode::Flywheel => Self::Flywheel,
        }
    }
}

impl From<RideOperatingModeDto> for RideOperatingMode {
    fn from(mode: RideOperatingModeDto) -> Self {
        match mode {
            RideOperatingModeDto::Unknown => Self::Unknown,
            RideOperatingModeDto::Normal => Self::Normal,
            RideOperatingModeDto::Darkride => Self::Darkride,
            RideOperatingModeDto::Handtest => Self::Handtest,
            RideOperatingModeDto::Flywheel => Self::Flywheel,
        }
    }
}

/// UniFFI-ready protocol-decoded ride warning.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RideWarningDto {
    /// No ride warning is active.
    None,

    /// Controller input voltage is below its configured warning threshold.
    LowVoltage,
    /// Controller input voltage is above its configured warning threshold.
    HighVoltage,
    /// Controller MOSFET temperature reached its warning threshold.
    MosfetTemperature,
    /// Motor temperature reached its warning threshold.
    MotorTemperature,
    /// Motor current reached its configured warning threshold.
    Current,

    /// The controller is applying duty-based pushback.
    DutyPushback,
    /// The controller is applying speed-based pushback.
    SpeedPushback,
    /// The controller is applying temperature-based pushback.
    TemperaturePushback,
    /// The controller reports active wheel slip.
    Wheelslip,
    /// The controller reports a sensor warning.
    Sensors,
    /// The package reports a low battery warning.
    LowBattery,
    /// The package reports an error warning.
    Error,
    /// The package cannot communicate with its battery-management system.
    BmsConnection,
    /// The controller reported a warning code this version does not know.
    Unknown,
}

/// UniFFI-ready reason that the controller stopped balancing.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RideStopReasonDto {
    /// No stop condition is active.
    None,
    /// Board pitch exceeded the allowed range.
    Pitch,
    /// Board roll exceeded the allowed range.
    Roll,
    /// One half of the footpad switch caused the stop.
    SwitchHalf,
    /// The full footpad switch caused the stop.
    SwitchFull,
    /// Reverse-stop logic caused the stop.
    Reverse,
    /// Quick-stop logic caused the stop.
    QuickStop,
}

impl From<RideStopReason> for RideStopReasonDto {
    fn from(reason: RideStopReason) -> Self {
        match reason {
            RideStopReason::None => Self::None,
            RideStopReason::Pitch => Self::Pitch,
            RideStopReason::Roll => Self::Roll,
            RideStopReason::SwitchHalf => Self::SwitchHalf,
            RideStopReason::SwitchFull => Self::SwitchFull,
            RideStopReason::Reverse => Self::Reverse,
            RideStopReason::QuickStop => Self::QuickStop,
        }
    }
}

impl From<RideWarning> for RideWarningDto {
    fn from(warning: RideWarning) -> Self {
        match warning {
            RideWarning::None => Self::None,
            RideWarning::LowVoltage => Self::LowVoltage,
            RideWarning::HighVoltage => Self::HighVoltage,
            RideWarning::MosfetTemperature => Self::MosfetTemperature,
            RideWarning::MotorTemperature => Self::MotorTemperature,
            RideWarning::Current => Self::Current,
            RideWarning::DutyPushback => Self::DutyPushback,
            RideWarning::SpeedPushback => Self::SpeedPushback,
            RideWarning::TemperaturePushback => Self::TemperaturePushback,
            RideWarning::Wheelslip => Self::Wheelslip,
            RideWarning::Sensors => Self::Sensors,
            RideWarning::LowBattery => Self::LowBattery,
            RideWarning::Error => Self::Error,
            RideWarning::BmsConnection => Self::BmsConnection,
            RideWarning::Unknown => Self::Unknown,
        }
    }
}

impl From<RideWarningDto> for RideWarning {
    fn from(warning: RideWarningDto) -> Self {
        match warning {
            RideWarningDto::None => Self::None,
            RideWarningDto::LowVoltage => Self::LowVoltage,
            RideWarningDto::HighVoltage => Self::HighVoltage,
            RideWarningDto::MosfetTemperature => Self::MosfetTemperature,
            RideWarningDto::MotorTemperature => Self::MotorTemperature,
            RideWarningDto::Current => Self::Current,
            RideWarningDto::DutyPushback => Self::DutyPushback,
            RideWarningDto::SpeedPushback => Self::SpeedPushback,
            RideWarningDto::TemperaturePushback => Self::TemperaturePushback,
            RideWarningDto::Wheelslip => Self::Wheelslip,
            RideWarningDto::Sensors => Self::Sensors,
            RideWarningDto::LowBattery => Self::LowBattery,
            RideWarningDto::Error => Self::Error,
            RideWarningDto::BmsConnection => Self::BmsConnection,
            RideWarningDto::Unknown => Self::Unknown,
        }
    }
}

impl From<RideStopReasonDto> for RideStopReason {
    fn from(reason: RideStopReasonDto) -> Self {
        match reason {
            RideStopReasonDto::None => Self::None,
            RideStopReasonDto::Pitch => Self::Pitch,
            RideStopReasonDto::Roll => Self::Roll,
            RideStopReasonDto::SwitchHalf => Self::SwitchHalf,
            RideStopReasonDto::SwitchFull => Self::SwitchFull,
            RideStopReasonDto::Reverse => Self::Reverse,
            RideStopReasonDto::QuickStop => Self::QuickStop,
        }
    }
}

macro_rules! measured_reading_dto {
    ($name:ident, $quantity:ty, $raw:ty, $map:expr, $doc:literal) => {
        #[doc = $doc]
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        pub struct $name {
            /// Fixed-unit value.
            pub value: $raw,

            /// Value source.
            pub source: ValueSourceDto,

            /// Value quality.
            pub quality: ValueQualityDto,

            /// Value verification status.
            pub verification: VerificationStatusDto,
        }

        impl From<Measured<$quantity>> for $name {
            fn from(measured: Measured<$quantity>) -> Self {
                let measured = measured.map_value($map);
                Self {
                    value: measured.value,
                    source: measured.source.into(),
                    quality: measured.quality.into(),
                    verification: measured.verification.into(),
                }
            }
        }
    };
}

measured_reading_dto!(
    SpeedReadingDto,
    Speed,
    i32,
    Speed::as_millimetres_per_second,
    "UniFFI-ready speed reading with provenance."
);
measured_reading_dto!(
    VoltageReadingDto,
    Voltage,
    i32,
    Voltage::as_millivolts,
    "UniFFI-ready voltage reading with provenance."
);
/// Physical pack current for language boundaries. Magnitudes are unsigned;
/// zero-valued directed inputs normalize to the distinct zero state on admission.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BatteryCurrentDto {
    /// Measured zero current.
    Zero,
    /// Current entering the battery, in milliamps.
    In {
        /// Nonnegative current magnitude.
        milliamps: u32,
    },
    /// Current leaving the battery, in milliamps.
    Out {
        /// Nonnegative current magnitude.
        milliamps: u32,
    },
    /// Known magnitude with unestablished physical direction.
    Unknown {
        /// Nonnegative current magnitude.
        milliamps: u32,
    },
}

impl From<BatteryCurrent> for BatteryCurrentDto {
    fn from(value: BatteryCurrent) -> Self {
        match value {
            BatteryCurrent::Zero => Self::Zero,
            BatteryCurrent::In(magnitude) => Self::In {
                milliamps: magnitude.as_milliamps(),
            },
            BatteryCurrent::Out(magnitude) => Self::Out {
                milliamps: magnitude.as_milliamps(),
            },
            BatteryCurrent::Unknown(magnitude) => Self::Unknown {
                milliamps: magnitude.as_milliamps(),
            },
        }
    }
}

impl From<BatteryCurrentDto> for BatteryCurrent {
    fn from(value: BatteryCurrentDto) -> Self {
        match value {
            BatteryCurrentDto::Zero => Self::Zero,
            BatteryCurrentDto::In { milliamps } => Self::current_in(milliamps),
            BatteryCurrentDto::Out { milliamps } => Self::current_out(milliamps),
            BatteryCurrentDto::Unknown { milliamps } => Self::unknown(milliamps),
        }
    }
}

measured_reading_dto!(
    BatteryCurrentReadingDto,
    BatteryCurrent,
    BatteryCurrentDto,
    BatteryCurrentDto::from,
    "UniFFI-ready battery current reading with provenance."
);
measured_reading_dto!(
    PhaseCurrentReadingDto,
    PhaseCurrent,
    i32,
    PhaseCurrent::as_milliamps,
    "UniFFI-ready phase current reading with provenance."
);
measured_reading_dto!(
    PowerReadingDto,
    Power,
    i64,
    Power::as_milliwatts,
    "UniFFI-ready power reading with provenance."
);
measured_reading_dto!(
    TemperatureReadingDto,
    Temperature,
    i32,
    Temperature::as_millicelsius,
    "UniFFI-ready temperature reading with provenance."
);
measured_reading_dto!(
    DistanceReadingDto,
    Distance,
    u64,
    Distance::as_millimetres,
    "UniFFI-ready distance reading with provenance."
);
measured_reading_dto!(
    AngleReadingDto,
    Angle,
    i32,
    Angle::as_millidegrees,
    "UniFFI-ready angle reading with provenance."
);
measured_reading_dto!(
    BatteryLevelReadingDto,
    BatteryLevel,
    u8,
    BatteryLevel::as_percent,
    "UniFFI-ready battery level reading with provenance."
);
measured_reading_dto!(
    EbikeAssistLevelReadingDto,
    EbikeAssistLevel,
    u8,
    EbikeAssistLevel::as_level,
    "UniFFI-ready reported e-bike assist level with provenance."
);
measured_reading_dto!(
    DutyCycleReadingDto,
    DutyCycle,
    i16,
    DutyCycle::as_permille,
    "UniFFI-ready duty-cycle reading with provenance."
);

/// UniFFI-ready firmware or protocol version component with provenance.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct VersionComponentDto {
    /// Version component value.
    pub value: u16,

    /// Value source.
    pub source: ValueSourceDto,

    /// Value quality.
    pub quality: ValueQualityDto,

    /// Value verification status.
    pub verification: VerificationStatusDto,
}

impl From<Measured<u16>> for VersionComponentDto {
    fn from(measured: Measured<u16>) -> Self {
        Self {
            value: measured.value,
            source: measured.source.into(),
            quality: measured.quality.into(),
            verification: measured.verification.into(),
        }
    }
}

macro_rules! measured_reading_from_i32 {
    ($name:ident) => {
        impl From<Measured<i32>> for $name {
            fn from(measured: Measured<i32>) -> Self {
                Self {
                    value: measured.value,
                    source: measured.source.into(),
                    quality: measured.quality.into(),
                    verification: measured.verification.into(),
                }
            }
        }
    };
}

macro_rules! measured_reading_from_dto {
    ($name:ident, $quantity:ty, $map:expr) => {
        impl From<$name> for Measured<$quantity> {
            fn from(reading: $name) -> Self {
                Self {
                    value: $map(reading.value),
                    source: reading.source.into(),
                    quality: reading.quality.into(),
                    verification: reading.verification.into(),
                }
            }
        }
    };
}

measured_reading_from_dto!(SpeedReadingDto, Speed, Speed::from_millimetres_per_second);
measured_reading_from_dto!(VoltageReadingDto, Voltage, Voltage::from_millivolts);
measured_reading_from_dto!(
    BatteryCurrentReadingDto,
    BatteryCurrent,
    BatteryCurrent::from
);
measured_reading_from_dto!(
    PhaseCurrentReadingDto,
    PhaseCurrent,
    PhaseCurrent::from_milliamps
);
measured_reading_from_dto!(PowerReadingDto, Power, Power::from_milliwatts);
measured_reading_from_dto!(
    TemperatureReadingDto,
    Temperature,
    Temperature::from_millicelsius
);
measured_reading_from_dto!(DistanceReadingDto, Distance, Distance::from_millimetres);
measured_reading_from_dto!(AngleReadingDto, Angle, Angle::from_millidegrees);
measured_reading_from_dto!(
    BatteryLevelReadingDto,
    BatteryLevel,
    BatteryLevel::from_percent
);
measured_reading_from_dto!(
    EbikeAssistLevelReadingDto,
    EbikeAssistLevel,
    EbikeAssistLevel::from_level
);
measured_reading_from_dto!(DutyCycleReadingDto, DutyCycle, DutyCycle::from_permille);

measured_reading_from_i32!(SpeedReadingDto);
measured_reading_from_i32!(VoltageReadingDto);
measured_reading_from_i32!(PhaseCurrentReadingDto);
measured_reading_from_i32!(TemperatureReadingDto);
measured_reading_from_i32!(AngleReadingDto);

impl From<Measured<i32>> for VersionComponentDto {
    fn from(measured: Measured<i32>) -> Self {
        Self {
            value: u16::try_from(measured.value.clamp(0, i32::from(u16::MAX))).unwrap_or_default(),
            source: measured.source.into(),
            quality: measured.quality.into(),
            verification: measured.verification.into(),
        }
    }
}

/// UniFFI-ready charging-state reading with provenance.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ChargeModeReadingDto {
    /// Charging state value.
    pub value: ChargeModeDto,

    /// Value source.
    pub source: ValueSourceDto,

    /// Value quality.
    pub quality: ValueQualityDto,

    /// Value verification status.
    pub verification: VerificationStatusDto,
}

impl From<Measured<ChargeMode>> for ChargeModeReadingDto {
    fn from(measured: Measured<ChargeMode>) -> Self {
        Self {
            value: measured.value.into(),
            source: measured.source.into(),
            quality: measured.quality.into(),
            verification: measured.verification.into(),
        }
    }
}

impl From<ChargeModeReadingDto> for Measured<ChargeMode> {
    fn from(reading: ChargeModeReadingDto) -> Self {
        Self {
            value: reading.value.into(),
            source: reading.source.into(),
            quality: reading.quality.into(),
            verification: reading.verification.into(),
        }
    }
}

impl BatteryCurrentReadingDto {
    /// Projects one pack current without losing the pair's source and verification.
    #[must_use]
    pub fn from_bms_pack_current(current: BatteryCurrent, currents: BmsPackCurrents) -> Self {
        Self {
            value: current.into(),
            source: currents.source.into(),
            quality: currents.quality.into(),
            verification: currents.verification.into(),
        }
    }
}

/// UniFFI-ready raw field value.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RawFieldValueDto {
    /// Protocol-family field identifier.
    pub id: u16,

    /// Sign-extended raw field value.
    pub value: i64,
}

impl From<RawFieldValue> for RawFieldValueDto {
    fn from(field: RawFieldValue) -> Self {
        Self {
            id: field.id,
            value: field.value,
        }
    }
}

/// UniFFI-ready interpreted BMS status page.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BmsStatusPage {
    /// Source BMS status page id.
    pub id: BmsStatusPageId,

    /// Battery page kind.
    pub kind: BatteryPageKindDto,

    /// Page interpretation verification.
    pub verification: VerificationStatusDto,
}

impl From<BatteryPageMetadata> for BmsStatusPage {
    fn from(page: BatteryPageMetadata) -> Self {
        Self {
            id: page.into(),
            kind: page.kind.into(),
            verification: page.verification.into(),
        }
    }
}

/// UniFFI-ready BMS status page id.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BmsStatusPageId {
    /// Protocol namespace that scopes the selector, when available.
    pub namespace: Option<BmsStatusPageNamespace>,

    /// BMS page selector.
    pub selector: u8,
}

impl From<BatteryPageMetadata> for BmsStatusPageId {
    fn from(page: BatteryPageMetadata) -> Self {
        Self {
            namespace: page.tag.map(BmsStatusPageNamespace::from_core),
            selector: page.selector.get(),
        }
    }
}

/// UniFFI-ready BMS status page namespace.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BmsStatusPageNamespace {
    /// Raw protocol namespace value.
    pub value: u16,
}

impl BmsStatusPageNamespace {
    fn from_core(tag: ProtocolTag) -> Self {
        Self { value: tag.get() }
    }

    /// Converts this status page namespace back into the core protocol tag type.
    #[must_use]
    pub fn into_core(self) -> ProtocolTag {
        ProtocolTag::new(self.value)
    }
}

/// UniFFI-ready battery or BMS readback availability.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BatteryReadbackAvailabilityDto {
    /// Battery or BMS data was reported by the device.
    Available,

    /// Battery or BMS data is expected but was not reported.
    Unavailable,

    /// Battery or BMS data is not supported for this device/profile.
    Unsupported,
}

impl From<BatteryReadbackAvailability> for BatteryReadbackAvailabilityDto {
    fn from(availability: BatteryReadbackAvailability) -> Self {
        match availability {
            BatteryReadbackAvailability::Available => Self::Available,
            BatteryReadbackAvailability::Unavailable => Self::Unavailable,
            BatteryReadbackAvailability::Unsupported => Self::Unsupported,
        }
    }
}

/// UniFFI-ready battery or BMS readback.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BatteryReadbackDto {
    /// Whether battery or BMS data is available for display.
    pub availability: BatteryReadbackAvailabilityDto,

    /// Battery or BMS page, when available.
    pub page: Option<BatteryInfoDto>,
}

impl From<BatteryReadback> for BatteryReadbackDto {
    fn from(readback: BatteryReadback) -> Self {
        let observation_summary =
            crate::BmsObservationSummary::from_readbacks(std::slice::from_ref(&readback));
        let first_observation_index = readback
            .first_observation_index()
            .map(BmsObservationIndex::get);
        let observation_pack_index = readback
            .observation_pack_index()
            .map(BmsPackIndex::get)
            .map(u16::from);
        let first_pack_observation_index = readback
            .first_pack_observation_index()
            .map(BmsCellIndex::get);
        let mut page = readback
            .page()
            .cloned()
            .map(|page| BatteryInfoDto::from_payload(page, first_observation_index));
        if let Some(page) = &mut page {
            page.observation_summary = observation_summary;
            page.observed_at_milliseconds = readback.observed_at().map(MonotonicTimestamp::get);
            page.observation_event_sequence = readback.observation_event_sequence();
            page.observation_pack_index = observation_pack_index;
            page.first_pack_observation_index = first_pack_observation_index;
        }
        Self {
            availability: readback.availability().into(),
            page,
        }
    }
}

/// UniFFI-ready battery or BMS response.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BatteryInfoDto {
    /// Core-owned voltage summary; session projections supply the retained cross-page summary.
    pub observation_summary: crate::BmsObservationSummary,

    /// Page metadata for this battery response.
    pub page: BmsStatusPage,

    /// Pack or input voltage in millivolts.
    pub voltage: Option<VoltageReadingDto>,

    /// Pack or battery current in milliamps.
    pub current: Option<BatteryCurrentReadingDto>,

    /// First page-specific BMS pack current in milliamps.
    pub bms_pack_current_0: Option<BatteryCurrentReadingDto>,

    /// Second page-specific BMS pack current in milliamps.
    pub bms_pack_current_1: Option<BatteryCurrentReadingDto>,

    /// Battery level reported by the device.
    pub level_reported: Option<BatteryLevelReadingDto>,

    /// Battery level estimated by Cutout.
    pub level_estimated: Option<BatteryLevelReadingDto>,

    /// Battery or BMS temperature in millicelsius.
    pub temperature: Option<TemperatureReadingDto>,

    /// Page-specific BMS temperature values in millicelsius.
    pub temperatures: Vec<Option<TemperatureReadingDto>>,

    /// Page-specific cell or cell-group voltage values in millivolts.
    pub cell_voltages: Vec<VoltageReadingDto>,

    /// First stable observation index assigned by the protocol decoder, when known.
    pub first_observation_index: Option<u16>,

    /// Host monotonic receipt time for this decoded page, when available.
    pub observed_at_milliseconds: Option<u64>,

    /// Retry-stable sequence assigned to this decoded cell-page event.
    pub observation_event_sequence: Option<u64>,

    /// Protocol-assigned zero-based pack identity, when known.
    pub observation_pack_index: Option<u16>,

    /// First zero-based observation position within that pack, when known.
    pub first_pack_observation_index: Option<u16>,

    /// Raw battery or BMS state field.
    pub raw_state: Option<RawFieldValueDto>,
}

impl From<BatteryPagePayload> for BatteryInfoDto {
    fn from(payload: BatteryPagePayload) -> Self {
        Self::from_payload(payload, None)
    }
}

impl BatteryInfoDto {
    fn from_payload(payload: BatteryPagePayload, first_observation_index: Option<u16>) -> Self {
        let battery = payload.battery();
        let temperatures = payload
            .temperatures()
            .into_iter()
            .map(|measured| measured.map(Into::into))
            .collect();
        let cell_voltages = match &payload {
            BatteryPagePayload::CellVoltage(page) => page
                .cell_voltages
                .iter()
                .copied()
                .map(Measured::reported)
                .map(Into::into)
                .collect(),
            BatteryPagePayload::Temperature(_) | BatteryPagePayload::Raw(_) => Vec::new(),
        };
        let mut result = Self::from_payload_parts(
            payload.page(),
            battery,
            payload.bms_pack_currents(),
            temperatures,
            cell_voltages,
            first_observation_index,
        );
        let mut readback = BatteryReadback::available(payload);
        if let Some(index) = first_observation_index {
            readback = readback.with_first_observation_index(BmsObservationIndex::new(index));
        }
        result.observation_summary = crate::BmsObservationSummary::from_readbacks(&[readback]);
        result
    }

    fn from_payload_parts(
        page: BatteryPageMetadata,
        battery: BatteryInfo,
        bms_pack_currents: Option<BmsPackCurrents>,
        temperatures: Vec<Option<TemperatureReadingDto>>,
        cell_voltages: Vec<VoltageReadingDto>,
        first_observation_index: Option<u16>,
    ) -> Self {
        Self {
            page: page.into(),
            observation_summary: crate::BmsObservationSummary::default(),
            voltage: battery.voltage.map(Into::into),
            current: battery.current.map(Into::into),
            bms_pack_current_0: bms_pack_currents.map(|currents| {
                BatteryCurrentReadingDto::from_bms_pack_current(currents.current_0(), currents)
            }),
            bms_pack_current_1: bms_pack_currents.map(|currents| {
                BatteryCurrentReadingDto::from_bms_pack_current(currents.current_1(), currents)
            }),
            level_reported: battery.level_reported.map(Into::into),
            level_estimated: battery.level_estimated.map(Into::into),
            temperature: battery.temperature.map(Into::into),
            temperatures,
            cell_voltages,
            first_observation_index,
            observed_at_milliseconds: None,
            observation_event_sequence: None,
            observation_pack_index: None,
            first_pack_observation_index: None,
            raw_state: battery.raw_state.map(Into::into),
        }
    }
}

/// UniFFI-ready firmware or protocol version response.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FirmwareInfoDto {
    /// Protocol version, when reported.
    pub protocol_version: Option<VersionComponentDto>,

    /// Firmware major version, when reported.
    pub firmware_major: Option<VersionComponentDto>,

    /// Firmware minor version, when reported.
    pub firmware_minor: Option<VersionComponentDto>,

    /// Firmware patch version, when reported.
    pub firmware_patch: Option<VersionComponentDto>,

    /// Raw build identifier, when present.
    pub build_id: Option<RawFieldValueDto>,
}

impl From<FirmwareInfo> for FirmwareInfoDto {
    fn from(firmware: FirmwareInfo) -> Self {
        Self {
            protocol_version: firmware.protocol_version.map(Into::into),
            firmware_major: firmware.firmware_major.map(Into::into),
            firmware_minor: firmware.firmware_minor.map(Into::into),
            firmware_patch: firmware.firmware_patch.map(Into::into),
            build_id: firmware.build_id.map(Into::into),
        }
    }
}

/// UniFFI-ready settings readback response.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SettingsReadbackDto {
    /// Whether the requested settings readback is available for display.
    pub availability: SettingsReadbackAvailabilityDto,

    /// Present settings entries.
    pub entries: Vec<SettingsEntryDto>,
}

/// UniFFI-ready settings readback availability.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SettingsReadbackAvailabilityDto {
    /// Settings were reported by the device.
    Available,

    /// Settings are expected for this device/profile but were not reported.
    Unavailable,

    /// Settings are not supported for this device/profile.
    Unsupported,
}

impl From<SettingsReadbackAvailability> for SettingsReadbackAvailabilityDto {
    fn from(availability: SettingsReadbackAvailability) -> Self {
        match availability {
            SettingsReadbackAvailability::Available => Self::Available,
            SettingsReadbackAvailability::Unavailable => Self::Unavailable,
            SettingsReadbackAvailability::Unsupported => Self::Unsupported,
        }
    }
}

impl From<SettingsReadback> for SettingsReadbackDto {
    fn from(settings: SettingsReadback) -> Self {
        Self {
            availability: settings.availability().into(),
            entries: settings
                .entries()
                .into_iter()
                .flatten()
                .map(Into::into)
                .collect(),
        }
    }
}

/// UniFFI-ready fault-history readback.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FaultHistoryReadbackDto {
    /// Whether the requested fault-history readback is available for display.
    pub availability: FaultHistoryAvailabilityDto,

    /// Last reported fault, if any.
    pub last_fault: Option<FaultHistoryEntryDto>,

    /// Distance since the last fault, if reported separately.
    pub since_distance: Option<DistanceReadingDto>,
}

impl From<FaultHistoryReadback> for FaultHistoryReadbackDto {
    fn from(readback: FaultHistoryReadback) -> Self {
        Self {
            availability: readback.availability().into(),
            last_fault: readback.last_fault().map(Into::into),
            since_distance: readback.since_distance().map(Into::into),
        }
    }
}

/// UniFFI-ready fault-history availability.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FaultHistoryAvailabilityDto {
    /// Fault history was reported by the device.
    Available,

    /// Fault history is expected for this device/profile but was not reported.
    Unavailable,

    /// Fault history is not supported for this device/profile.
    Unsupported,
}

impl From<FaultHistoryAvailability> for FaultHistoryAvailabilityDto {
    fn from(availability: FaultHistoryAvailability) -> Self {
        match availability {
            FaultHistoryAvailability::Available => Self::Available,
            FaultHistoryAvailability::Unavailable => Self::Unavailable,
            FaultHistoryAvailability::Unsupported => Self::Unsupported,
        }
    }
}

/// UniFFI-ready last-fault entry.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FaultHistoryEntryDto {
    /// Protocol-specific fault code without proven semantic mapping.
    pub code: FaultCodeDto,

    /// Value source.
    pub source: ValueSourceDto,

    /// Value quality.
    pub quality: ValueQualityDto,

    /// Value verification status.
    pub verification: VerificationStatusDto,
}

impl From<FaultHistoryEntry> for FaultHistoryEntryDto {
    fn from(entry: FaultHistoryEntry) -> Self {
        Self {
            code: entry.code.into(),
            source: entry.source.into(),
            quality: entry.quality.into(),
            verification: entry.verification.into(),
        }
    }
}

/// UniFFI-ready protocol-specific fault code.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FaultCodeDto {
    /// Raw protocol field/value pair for an unknown fault code.
    pub raw: RawFieldValueDto,
}

impl From<FaultCode> for FaultCodeDto {
    fn from(code: FaultCode) -> Self {
        Self {
            raw: code.raw.into(),
        }
    }
}

/// UniFFI-ready settings entry.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SettingsEntryDto {
    /// Raw settings field.
    pub field: RawFieldValueDto,

    /// Value source.
    pub source: ValueSourceDto,

    /// Value quality.
    pub quality: ValueQualityDto,

    /// Value verification status.
    pub verification: VerificationStatusDto,
}

impl From<SettingsEntry> for SettingsEntryDto {
    fn from(entry: SettingsEntry) -> Self {
        Self {
            field: entry.field.into(),
            source: entry.source.into(),
            quality: entry.quality.into(),
            verification: entry.verification.into(),
        }
    }
}

/// UniFFI-ready diagnostic readback response.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DiagnosticReadbackDto {
    /// Present diagnostic details.
    pub details: Vec<DiagnosticDetailDto>,
}

impl From<DiagnosticReadback> for DiagnosticReadbackDto {
    fn from(diagnostics: DiagnosticReadback) -> Self {
        Self {
            details: diagnostics
                .details
                .into_iter()
                .flatten()
                .map(Into::into)
                .collect(),
        }
    }
}

/// UniFFI-ready raw telemetry readback DTO.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawTelemetryReadbackDto {
    /// Present raw telemetry fields.
    pub fields: Vec<RawFieldValueDto>,
    /// Present protocol-native floating fields, stored as exact IEEE-754 bits.
    pub float_fields: Vec<RawFloatFieldValueDto>,
}

/// UniFFI-ready protocol-native floating field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RawFloatFieldValueDto {
    /// Protocol-family field identifier.
    pub id: u16,
    /// Exact IEEE-754 bits.
    pub value_bits: u32,
}

impl From<RawTelemetryReadback> for RawTelemetryReadbackDto {
    fn from(raw: RawTelemetryReadback) -> Self {
        Self {
            fields: raw.fields.into_iter().map(Into::into).collect(),
            float_fields: raw
                .float_fields
                .into_iter()
                .map(|field| RawFloatFieldValueDto {
                    id: field.id,
                    value_bits: field.value_bits,
                })
                .collect(),
        }
    }
}

/// UniFFI-ready diagnostic detail.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DiagnosticDetailDto {
    /// Raw diagnostic field.
    pub field: RawFieldValueDto,

    /// Diagnostic severity.
    pub severity: DiagnosticSeverityDto,

    /// Diagnostic quality.
    pub quality: ValueQualityDto,

    /// Diagnostic verification status.
    pub verification: VerificationStatusDto,
}

impl From<DiagnosticDetail> for DiagnosticDetailDto {
    fn from(detail: DiagnosticDetail) -> Self {
        Self {
            field: detail.field.into(),
            severity: detail.severity.into(),
            quality: detail.quality.into(),
            verification: detail.verification.into(),
        }
    }
}

/// UniFFI-ready session input.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SessionInputDto {
    /// The underlying transport link is available.
    LinkUp {
        /// Host monotonic connection timestamp.
        monotonic_ms: MonotonicMillisDto,

        /// Maximum write payload length reported by the host, when known.
        max_write_len: Option<TransportWriteLimitDto>,
    },

    /// The underlying transport link is no longer available.
    LinkDown,

    /// Notification bytes received from a transport endpoint.
    Notification {
        /// Transport endpoint that produced the bytes.
        channel: [u8; 16],

        /// GATT service that produced the bytes, when the host reported one.
        service: Option<[u8; 16]>,

        /// Owned notification payload.
        bytes: Vec<u8>,

        /// Host monotonic receive timestamp.
        monotonic_ms: MonotonicMillisDto,
    },

    /// Timer tick supplied by the host.
    Tick {
        /// Host monotonic tick timestamp.
        monotonic_ms: MonotonicMillisDto,
    },

    /// Command requested by the host application.
    Command(DeviceCommandDto),

    /// Command requested by the host application at an explicit host timestamp.
    CommandAt {
        /// Typed command requested by the host application.
        command: DeviceCommandDto,

        /// Host monotonic command timestamp.
        monotonic_ms: MonotonicMillisDto,
    },
}

impl From<SessionInput<'_>> for SessionInputDto {
    fn from(input: SessionInput<'_>) -> Self {
        match input {
            SessionInput::LinkUp(link) => Self::LinkUp {
                monotonic_ms: MonotonicMillisDto::from_core(link.monotonic_ms),
                max_write_len: link.max_write_len.map(TransportWriteLimitDto::from_core),
            },
            SessionInput::LinkDown => Self::LinkDown,
            SessionInput::Notification {
                channel,
                service,
                bytes,
                monotonic_ms,
            } => Self::Notification {
                channel: channel.as_bytes(),
                service: service.map(crate::GattChannel::as_bytes),
                bytes: bytes.to_vec(),
                monotonic_ms: MonotonicMillisDto::from_core(monotonic_ms),
            },
            SessionInput::Tick { monotonic_ms } => Self::Tick {
                monotonic_ms: MonotonicMillisDto::from_core(monotonic_ms),
            },
            SessionInput::Command(command) => Self::Command(command.into()),
        }
    }
}

impl SessionInputDto {
    /// Borrows this owned DTO as a core session input for immediate reactor use.
    #[must_use]
    pub fn as_session_input(&self) -> SessionInput<'_> {
        match self {
            Self::LinkUp {
                monotonic_ms,
                max_write_len,
            } => SessionInput::LinkUp(crate::LinkInfo {
                monotonic_ms: (*monotonic_ms).into_core(),
                max_write_len: max_write_len.map(TransportWriteLimitDto::into_core),
            }),
            Self::LinkDown => SessionInput::LinkDown,
            Self::Notification {
                channel,
                service,
                bytes,
                monotonic_ms,
            } => SessionInput::Notification {
                channel: crate::GattChannel::from_bytes(*channel),
                service: service.map(crate::GattChannel::from_bytes),
                bytes: bytes.as_slice(),
                monotonic_ms: (*monotonic_ms).into_core(),
            },
            Self::Tick { monotonic_ms } => SessionInput::Tick {
                monotonic_ms: (*monotonic_ms).into_core(),
            },
            Self::Command(command) | Self::CommandAt { command, .. } => {
                SessionInput::Command((*command).into())
            }
        }
    }
}

/// UniFFI-ready session output.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SessionOutputDto {
    /// Transport action to execute outside the protocol engine.
    Transport(TransportActionDto),

    /// Read-only response emitted by a protocol session.
    ReadOnly(ReadOnlyOutput),

    /// Semantic event to report to the application.
    Event(SessionEventDto),

    /// Parser-level notification ingest outcome.
    NotificationIngest(NotificationIngestOutcomeDto),
}

impl From<SessionOutput> for SessionOutputDto {
    fn from(output: SessionOutput) -> Self {
        match output {
            SessionOutput::Transport(action) => Self::Transport(action.into()),
            SessionOutput::Event(event) => match SessionEventDto::from_event(event) {
                SessionEventProjection::Event(event) => Self::Event(event),
                SessionEventProjection::ReadOnly(response) => Self::ReadOnly(response.into()),
            },
            SessionOutput::NotificationIngest(outcome) => Self::NotificationIngest(outcome.into()),
        }
    }
}

/// UniFFI-ready notification ingest outcome.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum NotificationIngestOutcomeDto {
    /// Notification produced semantic protocol events.
    SemanticEvents {
        /// Notification evidence shared by ingest outcomes.
        notification: NotificationEvidenceDto,

        /// Number of semantic events emitted from this notification.
        event_count: SemanticEventCountDto,
    },

    /// Notification bytes are a valid partial frame.
    BufferedFragment(NotificationEvidenceDto),

    /// Notification was recognized but failed parser validation.
    ParserDiagnostic {
        /// Notification evidence shared by ingest outcomes.
        notification: NotificationEvidenceDto,

        /// Parser error observed while ingesting the notification.
        error: ParserErrorDto,
    },

    /// Notification carried a known reserved/opaque payload.
    KnownReserved {
        /// Notification evidence shared by ingest outcomes.
        notification: NotificationEvidenceDto,

        /// Reserved payload evidence.
        payload: ReservedPayloadEvidenceDto,
    },

    /// Notification reached a known parser gap.
    ParserGap {
        /// Notification evidence shared by ingest outcomes.
        notification: NotificationEvidenceDto,

        /// Parser gap evidence.
        gap: ParserGapEvidenceDto,
    },

    /// Notification was explicitly ignored.
    Ignored {
        /// Ignored-notification evidence.
        evidence: IgnoredNotificationEvidenceDto,

        /// Reason the notification was ignored.
        reason: IgnoredNotificationReasonDto,
    },
}

impl From<NotificationIngestOutcome> for NotificationIngestOutcomeDto {
    fn from(outcome: NotificationIngestOutcome) -> Self {
        match outcome {
            NotificationIngestOutcome::SemanticEvents {
                notification,
                event_count,
            } => Self::SemanticEvents {
                notification: notification.into(),
                event_count: SemanticEventCountDto::from_core(event_count),
            },
            NotificationIngestOutcome::BufferedFragment(notification) => {
                Self::BufferedFragment(notification.into())
            }
            NotificationIngestOutcome::ParserDiagnostic {
                notification,
                error,
            } => Self::ParserDiagnostic {
                notification: notification.into(),
                error: error.into(),
            },
            NotificationIngestOutcome::KnownReserved {
                notification,
                payload,
            } => Self::KnownReserved {
                notification: notification.into(),
                payload: payload.into(),
            },
            NotificationIngestOutcome::ParserGap { notification, gap } => Self::ParserGap {
                notification: notification.into(),
                gap: gap.into(),
            },
            NotificationIngestOutcome::Ignored { evidence, reason } => Self::Ignored {
                evidence: evidence.into(),
                reason: reason.into(),
            },
        }
    }
}

/// UniFFI-ready notification evidence.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NotificationEvidenceDto {
    /// Protocol family that accepted or classified the notification.
    pub family: ProtocolFamilyDto,

    /// GATT channel UUID bytes.
    pub channel: [u8; 16],

    /// Notification payload length.
    pub len: NotificationByteLenDto,

    /// Host monotonic receive timestamp.
    pub monotonic_ms: MonotonicMillisDto,
}

impl From<NotificationEvidence> for NotificationEvidenceDto {
    fn from(evidence: NotificationEvidence) -> Self {
        Self {
            family: evidence.family.into(),
            channel: evidence.channel.as_bytes(),
            len: NotificationByteLenDto::from_core(evidence.len),
            monotonic_ms: MonotonicMillisDto::from_core(evidence.monotonic_ms),
        }
    }
}

/// UniFFI-ready ignored notification evidence.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IgnoredNotificationEvidenceDto {
    /// Protocol family when classification got that far.
    pub family: Option<ProtocolFamilyDto>,

    /// GATT channel UUID bytes.
    pub channel: [u8; 16],

    /// Notification payload length.
    pub len: NotificationByteLenDto,

    /// Host monotonic receive timestamp.
    pub monotonic_ms: MonotonicMillisDto,

    /// Bounded raw payload retained for capture correlation.
    pub retained_payload: Vec<u8>,
}

impl From<IgnoredNotificationEvidence> for IgnoredNotificationEvidenceDto {
    fn from(evidence: IgnoredNotificationEvidence) -> Self {
        Self {
            family: evidence.family.map(Into::into),
            channel: evidence.channel.as_bytes(),
            len: NotificationByteLenDto::from_core(evidence.len),
            monotonic_ms: MonotonicMillisDto::from_core(evidence.monotonic_ms),
            retained_payload: evidence.retained_payload.as_slice().to_vec(),
        }
    }
}

/// UniFFI-ready ignored notification reason.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IgnoredNotificationReasonDto {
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

impl From<IgnoredNotificationReason> for IgnoredNotificationReasonDto {
    fn from(reason: IgnoredNotificationReason) -> Self {
        match reason {
            IgnoredNotificationReason::WrongChannel => Self::WrongChannel,
            IgnoredNotificationReason::UnsupportedFamily => Self::UnsupportedFamily,
            IgnoredNotificationReason::UnsupportedChannel => Self::UnsupportedChannel,
            IgnoredNotificationReason::AcceptedButUnmapped => Self::AcceptedButUnmapped,
            IgnoredNotificationReason::SeekingFrameBoundary => Self::SeekingFrameBoundary,
            IgnoredNotificationReason::IntentionallyDropped => Self::IntentionallyDropped,
        }
    }
}

/// UniFFI-ready protocol family identifier.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProtocolFamilyDto {
    /// Veteran/LeaperKim/NOSFET frame family.
    VeteranLeaperkimNosfet,

    /// Begode/Gotway frame family.
    BegodeGotway,

    /// VESC UART/CAN-derived family.
    Vesc,

    /// Backfire telemetry family.
    Backfire,

    /// Read-only protocol family registered in the static PEV protocol catalog.
    Catalog(ProtocolId),
}

impl From<ProtocolFamily> for ProtocolFamilyDto {
    fn from(family: ProtocolFamily) -> Self {
        match family {
            ProtocolFamily::VeteranLeaperkimNosfet => Self::VeteranLeaperkimNosfet,
            ProtocolFamily::BegodeGotway => Self::BegodeGotway,
            ProtocolFamily::Vesc => Self::Vesc,
            ProtocolFamily::Backfire => Self::Backfire,
            ProtocolFamily::Catalog(id) => Self::Catalog(id),
        }
    }
}

/// UniFFI-ready parser error.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ParserErrorDto {
    /// A frame claimed or accumulated more bytes than allowed.
    OversizedFrame {
        /// Claimed or observed frame length.
        claimed: ParserFrameLenDto,

        /// Configured maximum accepted frame length.
        max: ParserFrameLenDto,
    },

    /// A frame checksum did not match its payload.
    BadChecksum,

    /// Input bytes could not form a valid frame.
    MalformedFrame,

    /// A parser deadline elapsed before the expected data arrived.
    Timeout {
        /// Elapsed monotonic milliseconds.
        elapsed_ms: MonotonicMillisDto,

        /// Timeout threshold in monotonic milliseconds.
        timeout_ms: MonotonicMillisDto,
    },

    /// A reply could not be matched to an in-flight request.
    UnmatchedReply,
}

impl From<ParserError> for ParserErrorDto {
    fn from(error: ParserError) -> Self {
        match error {
            ParserError::OversizedFrame { claimed, max } => Self::OversizedFrame {
                claimed: ParserFrameLenDto::from_core(claimed),
                max: ParserFrameLenDto::from_core(max),
            },
            ParserError::BadChecksum => Self::BadChecksum,
            ParserError::MalformedFrame => Self::MalformedFrame,
            ParserError::Timeout {
                elapsed_ms,
                timeout_ms,
            } => Self::Timeout {
                elapsed_ms: MonotonicMillisDto::from_core(elapsed_ms),
                timeout_ms: MonotonicMillisDto::from_core(timeout_ms),
            },
            ParserError::UnmatchedReply => Self::UnmatchedReply,
        }
    }
}

/// UniFFI-ready reserved payload evidence.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReservedPayloadEvidenceDto {
    /// Selector byte when the family has one.
    pub selector: Option<u8>,

    /// Tag byte when the family has one.
    pub tag: Option<u16>,

    /// Reserved payload body length.
    pub body_len: PayloadBodyLenDto,

    /// Bounded raw payload retained for capture correlation.
    pub retained_payload: Vec<u8>,

    /// Evidence verification status.
    pub verification: VerificationStatusDto,
}

impl From<ReservedPayloadEvidence> for ReservedPayloadEvidenceDto {
    fn from(evidence: ReservedPayloadEvidence) -> Self {
        Self {
            selector: evidence
                .classifier
                .selector_value()
                .map(super::ProtocolSelector::get),
            tag: evidence.classifier.tag_value().map(ProtocolTag::get),
            body_len: PayloadBodyLenDto::from_core(evidence.body_len),
            retained_payload: evidence.retained_payload.as_slice().to_vec(),
            verification: evidence.verification.into(),
        }
    }
}

/// UniFFI-ready parser gap evidence.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ParserGapEvidenceDto {
    /// Selector byte when the family has one.
    pub selector: Option<u8>,

    /// Tag byte when the family has one.
    pub tag: Option<u16>,

    /// Unparsed body length.
    pub body_len: PayloadBodyLenDto,

    /// Bounded raw payload retained for capture correlation.
    pub retained_payload: Vec<u8>,
}

impl From<ParserGapEvidence> for ParserGapEvidenceDto {
    fn from(evidence: ParserGapEvidence) -> Self {
        Self {
            selector: evidence
                .classifier
                .selector_value()
                .map(super::ProtocolSelector::get),
            tag: evidence.classifier.tag_value().map(ProtocolTag::get),
            body_len: PayloadBodyLenDto::from_core(evidence.body_len),
            retained_payload: evidence.retained_payload.as_slice().to_vec(),
        }
    }
}

/// UniFFI-ready transport action.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TransportActionDto {
    /// Subscribe to notifications from a transport endpoint.
    Subscribe {
        /// Transport endpoint to subscribe to.
        channel: [u8; 16],
    },

    /// Write bytes to a transport endpoint.
    Write {
        /// Transport endpoint to write to.
        channel: [u8; 16],

        /// Owned bytes to write.
        bytes: Vec<u8>,

        /// Transport write behavior.
        mode: WriteModeDto,

        /// Rust-owned operation identity for native submission correlation.
        operation_id: Option<u64>,

        /// Typed application-query native admission, separate from settings operations.
        application_query: Option<crate::ApplicationQueryWrite>,
        /// Live-control admission, independent from settings and discovery.
        phone_drive: Option<crate::PhoneDriveWrite>,
    },

    /// Disconnect the underlying transport.
    Disconnect,
}

impl From<TransportAction> for TransportActionDto {
    fn from(action: TransportAction) -> Self {
        match action {
            TransportAction::Subscribe { channel } => Self::Subscribe {
                channel: channel.as_bytes(),
            },
            TransportAction::Write {
                channel,
                bytes,
                mode,
            } => Self::Write {
                channel: channel.as_bytes(),
                bytes: bytes.as_slice().to_vec(),
                mode: mode.into(),
                operation_id: bytes.operation_id().map(TransportOperationId::get),
                application_query: bytes.application_query(),
                phone_drive: bytes.phone_drive(),
            },
            TransportAction::Disconnect => Self::Disconnect,
        }
    }
}

/// UniFFI-ready write mode.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WriteModeDto {
    /// Write with transport-level acknowledgement.
    WithResponse,

    /// Write without transport-level acknowledgement.
    WithoutResponse,
}

impl From<WriteMode> for WriteModeDto {
    fn from(mode: WriteMode) -> Self {
        match mode {
            WriteMode::WithResponse => Self::WithResponse,
            WriteMode::WithoutResponse => Self::WithoutResponse,
        }
    }
}

/// UniFFI-ready semantic session event.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SessionEventDto {
    /// Link-up event accepted by the session.
    LinkUp {
        /// Host monotonic connection timestamp.
        monotonic_ms: MonotonicMillisDto,

        /// Maximum write payload length reported by the host, when known.
        max_write_len: Option<TransportWriteLimitDto>,
    },

    /// Link-down event accepted by the session.
    LinkDown,

    /// Tick event accepted by the session.
    Tick {
        /// Host monotonic tick timestamp.
        monotonic_ms: MonotonicMillisDto,
    },

    /// Telemetry update emitted by a protocol session.
    Telemetry(TelemetryDeltaDto),

    /// Control command refused before transport writes.
    ControlRefusal(ControlRefusalDto),

    /// Parser diagnostics emitted by a protocol session.
    Diagnostics(ParserDiagnosticsDto),

    /// Detailed parser diagnostic error emitted by a protocol session.
    DiagnosticError(DiagnosticErrorDto),
}

#[allow(
    clippy::large_enum_variant,
    reason = "FFI projection preserves the owned read-only response without another allocation"
)]
enum SessionEventProjection {
    Event(SessionEventDto),
    ReadOnly(ReadOnlyResponse),
}

impl SessionEventDto {
    fn from_event(event: DeviceEvent) -> SessionEventProjection {
        match event {
            DeviceEvent::LinkUp(link) => SessionEventProjection::Event(SessionEventDto::LinkUp {
                monotonic_ms: MonotonicMillisDto::from_core(link.monotonic_ms),
                max_write_len: link.max_write_len.map(TransportWriteLimitDto::from_core),
            }),
            DeviceEvent::LinkDown => SessionEventProjection::Event(SessionEventDto::LinkDown),
            DeviceEvent::Tick { monotonic_ms } => {
                SessionEventProjection::Event(SessionEventDto::Tick {
                    monotonic_ms: MonotonicMillisDto::from_core(monotonic_ms),
                })
            }
            DeviceEvent::Telemetry(delta) => {
                SessionEventProjection::Event(SessionEventDto::Telemetry(delta.into()))
            }
            DeviceEvent::ControlRefusal(refusal) => {
                SessionEventProjection::Event(SessionEventDto::ControlRefusal(refusal.into()))
            }
            DeviceEvent::Diagnostics(diagnostics) => {
                SessionEventProjection::Event(SessionEventDto::Diagnostics(diagnostics.into()))
            }
            DeviceEvent::DiagnosticError(error) => {
                SessionEventProjection::Event(SessionEventDto::DiagnosticError(error.into()))
            }
            DeviceEvent::ReadOnlyResponse(response) => SessionEventProjection::ReadOnly(response),
        }
    }
}

/// UniFFI-ready telemetry delta.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TelemetryDeltaDto {
    /// Host monotonic timestamp for this update.
    pub at_ms: MonotonicMillisDto,

    /// Reported or calculated speed in millimeters per second.
    pub speed: Option<SpeedReadingDto>,

    /// Reported or measured input voltage in millivolts.
    pub voltage: Option<VoltageReadingDto>,

    /// Battery/input current in milliamps.
    pub battery_current: Option<BatteryCurrentReadingDto>,

    /// Device charging state decoded from protocol-specific status fields.
    pub charge_mode: Option<ChargeModeReadingDto>,

    /// Ride operating state decoded from protocol-specific status fields.
    pub operating_state: Option<RideOperatingStateDto>,

    /// Controller operating mode decoded from protocol-specific status fields.
    pub operating_mode: Option<RideOperatingModeDto>,

    /// E-bike assist level reported in this telemetry observation.
    pub ebike_assist_level: Option<EbikeAssistLevelReadingDto>,

    /// Motor/phase current in milliamps.
    pub motor_current: Option<PhaseCurrentReadingDto>,

    /// Electrical power in milliwatts.
    pub power: Option<PowerReadingDto>,
    /// Physical domain represented by `power`.
    pub power_domain: PowerMeasurementDomain,

    /// Controller temperature in millicelsius.
    pub controller_temperature: Option<TemperatureReadingDto>,

    /// Observation time of the retained controller temperature.
    pub controller_temperature_observed_at_ms: Option<MonotonicMillisDto>,

    /// Motor temperature in millicelsius.
    pub motor_temperature: Option<TemperatureReadingDto>,

    /// Observation time of the retained motor temperature.
    pub motor_temperature_observed_at_ms: Option<MonotonicMillisDto>,

    /// Battery temperature in millicelsius.
    pub battery_temperature: Option<TemperatureReadingDto>,

    /// Observation time of the retained battery temperature.
    pub battery_temperature_observed_at_ms: Option<MonotonicMillisDto>,

    /// PWM update, preserving explicit invalidation across the projection.
    pub pwm: crate::TelemetryFieldUpdate<DutyCycleReadingDto>,

    /// Total or trip distance in millimeters.
    pub distance: Option<DistanceReadingDto>,

    /// Trip distance in millimeters when the protocol reports it separately.
    pub trip_distance: Option<DistanceReadingDto>,

    /// Pitch in millidegrees.
    pub pitch: Option<AngleReadingDto>,

    /// Balance-loop target angle in millidegrees.
    pub balance_angle: Option<AngleReadingDto>,

    /// Roll in millidegrees.
    pub roll: Option<AngleReadingDto>,

    /// Footpad/sensor state (partial patch; channels are independent).
    pub footpad: Option<FootpadTelemetryPatchDto>,

    /// Battery level reported by the device.
    pub battery_level_reported: Option<BatteryLevelReadingDto>,

    /// Estimated battery update, including invalidation of a previous estimate.
    pub battery_level_estimated: crate::TelemetryFieldUpdate<BatteryLevelReadingDto>,
}

impl From<TelemetryDelta> for TelemetryDeltaDto {
    fn from(delta: TelemetryDelta) -> Self {
        Self {
            at_ms: MonotonicMillisDto::from_core(delta.at_ms),
            speed: delta.speed.map(Into::into),
            voltage: delta.voltage.map(Into::into),
            battery_current: delta.battery_current.map(Into::into),
            charge_mode: delta.charge_mode.map(Into::into),
            operating_state: delta.operating_state.map(Into::into),
            operating_mode: delta.operating_mode.map(Into::into),
            ebike_assist_level: delta.ebike_assist_level.map(Into::into),
            motor_current: delta.motor_current.map(Into::into),
            power: delta.power.map(Into::into),
            power_domain: delta.power_domain,
            controller_temperature: delta.controller_temperature.map(Into::into),
            controller_temperature_observed_at_ms: delta
                .controller_temperature
                .map(|_| MonotonicMillisDto::from_core(delta.at_ms)),
            motor_temperature: delta.motor_temperature.map(Into::into),
            motor_temperature_observed_at_ms: delta
                .motor_temperature
                .map(|_| MonotonicMillisDto::from_core(delta.at_ms)),
            battery_temperature: delta.battery_temperature.map(Into::into),
            battery_temperature_observed_at_ms: delta
                .battery_temperature
                .map(|_| MonotonicMillisDto::from_core(delta.at_ms)),
            pwm: delta.pwm.map(Into::into),
            distance: delta.distance.map(Into::into),
            trip_distance: delta.trip_distance.map(Into::into),
            pitch: delta.pitch.map(Into::into),
            balance_angle: delta.balance_angle.map(Into::into),
            roll: delta.roll.map(Into::into),
            footpad: delta.footpad.map(Into::into),
            battery_level_reported: delta.battery_level_reported.map(Into::into),
            battery_level_estimated: delta.battery_level_estimated.map(Into::into),
        }
    }
}

/// UniFFI-ready footpad telemetry.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FootpadContactStateDto {
    /// Neither footpad contact is active.
    None,

    /// Only the left footpad contact is active.
    Left,

    /// Only the right footpad contact is active.
    Right,

    /// Both footpad contacts are active.
    Both,
}

impl From<FootpadContactState> for FootpadContactStateDto {
    fn from(state: FootpadContactState) -> Self {
        match state {
            FootpadContactState::None => Self::None,
            FootpadContactState::Left => Self::Left,
            FootpadContactState::Right => Self::Right,
            FootpadContactState::Both => Self::Both,
        }
    }
}

impl From<FootpadContactStateDto> for FootpadContactState {
    fn from(state: FootpadContactStateDto) -> Self {
        match state {
            FootpadContactStateDto::None => Self::None,
            FootpadContactStateDto::Left => Self::Left,
            FootpadContactStateDto::Right => Self::Right,
            FootpadContactStateDto::Both => Self::Both,
        }
    }
}

/// UniFFI-ready footpad ADC reading.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FootpadAdcReadingDto {
    /// Protocol-specific ADC reading in source units, scaled by 1000.
    pub milliunits: i32,
    /// Trusted full-scale for normalization in the same milliunits. `None` means untrusted/unknown.
    pub scale_max_milliunits: Option<u16>,
}

impl From<FootpadAdcReading> for FootpadAdcReadingDto {
    fn from(value: FootpadAdcReading) -> Self {
        Self {
            milliunits: value.milliunits,
            scale_max_milliunits: value.scale_max_milliunits,
        }
    }
}

impl From<FootpadAdcReadingDto> for FootpadAdcReading {
    fn from(value: FootpadAdcReadingDto) -> Self {
        Self {
            milliunits: value.milliunits,
            scale_max_milliunits: value.scale_max_milliunits,
        }
    }
}

/// UniFFI-ready footpad telemetry.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FootpadTelemetryDto {
    /// Protocol-specific footpad state bitfield/nibble.
    pub state: u8,

    /// Semantically decoded contact state when the protocol defines one.
    pub contact_state: Option<FootpadContactStateDto>,

    /// First (left) footpad ADC reading.
    pub adc1: Option<FootpadAdcReadingDto>,

    /// Second (right) footpad ADC reading.
    pub adc2: Option<FootpadAdcReadingDto>,
}

impl From<FootpadTelemetry> for FootpadTelemetryDto {
    fn from(footpad: FootpadTelemetry) -> Self {
        Self {
            state: footpad.state,
            contact_state: footpad.contact_state.map(Into::into),
            adc1: footpad.adc1.map(Into::into),
            adc2: footpad.adc2.map(Into::into),
        }
    }
}

impl From<FootpadTelemetryDto> for FootpadTelemetry {
    fn from(footpad: FootpadTelemetryDto) -> Self {
        Self {
            state: footpad.state,
            contact_state: footpad.contact_state.map(Into::into),
            adc1: footpad.adc1.map(Into::into),
            adc2: footpad.adc2.map(Into::into),
        }
    }
}

/// UniFFI-ready decoded footpad contact observation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FootpadContactObservationDto {
    /// Protocol-specific footpad state bitfield/nibble.
    pub state: u8,
    /// Semantically decoded contact state when the protocol defines one.
    pub contact_state: Option<FootpadContactStateDto>,
}

impl From<FootpadContactObservation> for FootpadContactObservationDto {
    fn from(value: FootpadContactObservation) -> Self {
        Self {
            state: value.state,
            contact_state: value.contact_state.map(Into::into),
        }
    }
}

impl From<FootpadContactObservationDto> for FootpadContactObservation {
    fn from(value: FootpadContactObservationDto) -> Self {
        Self {
            state: value.state,
            contact_state: value.contact_state.map(Into::into),
        }
    }
}

/// UniFFI-ready partial footpad update.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FootpadTelemetryPatchDto {
    /// Contact observation reported by this packet.
    pub contact: Option<FootpadContactObservationDto>,
    /// First (left) footpad ADC reading reported by this packet.
    pub adc1: Option<FootpadAdcReadingDto>,
    /// Second (right) footpad ADC reading reported by this packet.
    pub adc2: Option<FootpadAdcReadingDto>,
}

impl From<FootpadTelemetryPatch> for FootpadTelemetryPatchDto {
    fn from(value: FootpadTelemetryPatch) -> Self {
        Self {
            contact: value.contact.map(Into::into),
            adc1: value.adc1.map(Into::into),
            adc2: value.adc2.map(Into::into),
        }
    }
}

impl From<FootpadTelemetryPatchDto> for FootpadTelemetryPatch {
    fn from(value: FootpadTelemetryPatchDto) -> Self {
        Self {
            contact: value.contact.map(Into::into),
            adc1: value.adc1.map(Into::into),
            adc2: value.adc2.map(Into::into),
        }
    }
}

/// UniFFI-ready telemetry snapshot.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TelemetrySnapshotDto {
    /// Host monotonic timestamp for the latest update, when known.
    pub at_ms: Option<MonotonicMillisDto>,

    /// Host monotonic timestamp of the delta that last supplied speed, when known.
    pub speed_observed_at_ms: Option<MonotonicMillisDto>,

    /// Observation time of the retained voltage reading.
    pub voltage_observed_at_ms: Option<MonotonicMillisDto>,

    /// Observation time of the retained battery-current reading.
    pub battery_current_observed_at_ms: Option<MonotonicMillisDto>,

    /// Observation time of the retained PWM duty reading.
    pub pwm_observed_at_ms: Option<MonotonicMillisDto>,

    /// Reported or calculated speed in millimeters per second.
    pub speed: Option<SpeedReadingDto>,

    /// Reported or measured input voltage in millivolts.
    pub voltage: Option<VoltageReadingDto>,

    /// Battery/input current in milliamps.
    pub battery_current: Option<BatteryCurrentReadingDto>,

    /// Device charging state decoded from protocol-specific status fields.
    pub charge_mode: Option<ChargeModeReadingDto>,

    /// Ride operating state decoded from protocol-specific status fields.
    pub operating_state: Option<RideOperatingStateDto>,

    /// Controller operating mode decoded from protocol-specific status fields.
    pub operating_mode: Option<RideOperatingModeDto>,

    /// Latest reported e-bike assist level.
    pub ebike_assist_level: Option<EbikeAssistLevelReadingDto>,

    /// Observation time of the retained e-bike assist level.
    pub ebike_assist_level_observed_at_ms: Option<MonotonicMillisDto>,

    /// Protocol-decoded ride warning.
    pub ride_warning: Option<RideWarningDto>,

    /// Most recently retained standard VESC fault code; `Some(0)` is an explicit clear.
    pub vesc_fault_code: Option<u8>,

    /// Warning mapped from the retained VESC fault code, when the code is nonzero.
    pub vesc_fault_warning: Option<RideWarningDto>,

    /// Most recently retained Refloat package warning, including an explicit clear.
    pub refloat_warning: Option<RideWarningDto>,

    /// Most recently retained raw fault byte from a Refloat telemetry reply.
    pub refloat_fault_code: Option<u8>,

    /// Warning from protocols without a dedicated source field.
    pub reported_ride_warning: Option<RideWarningDto>,

    /// Protocol-decoded reason the controller stopped balancing.
    pub ride_stop_reason: Option<RideStopReasonDto>,

    /// Motor/phase current in milliamps.
    pub motor_current: Option<PhaseCurrentReadingDto>,

    /// Electrical power in milliwatts.
    pub power: Option<PowerReadingDto>,
    /// Physical domain represented by `power`.
    pub power_domain: PowerMeasurementDomain,

    /// Observation time of the retained power reading.
    pub power_observed_at_ms: Option<MonotonicMillisDto>,

    /// Controller temperature in millicelsius.
    pub controller_temperature: Option<TemperatureReadingDto>,

    /// Observation time of the retained controller temperature.
    pub controller_temperature_observed_at_ms: Option<MonotonicMillisDto>,

    /// Motor temperature in millicelsius.
    pub motor_temperature: Option<TemperatureReadingDto>,

    /// Observation time of the retained motor temperature.
    pub motor_temperature_observed_at_ms: Option<MonotonicMillisDto>,

    /// Battery temperature in millicelsius.
    pub battery_temperature: Option<TemperatureReadingDto>,

    /// Observation time of the retained battery temperature.
    pub battery_temperature_observed_at_ms: Option<MonotonicMillisDto>,

    /// PWM duty in permille.
    pub pwm: Option<DutyCycleReadingDto>,

    /// Total or trip distance in millimeters.
    pub distance: Option<DistanceReadingDto>,

    /// Trip distance in millimeters when the protocol reports it separately.
    pub trip_distance: Option<DistanceReadingDto>,

    /// Pitch in millidegrees.
    pub pitch: Option<AngleReadingDto>,

    /// Balance-loop target angle in millidegrees.
    pub balance_angle: Option<AngleReadingDto>,

    /// Roll in millidegrees.
    pub roll: Option<AngleReadingDto>,

    /// Footpad/sensor state.
    pub footpad: Option<FootpadTelemetryDto>,

    /// Observation time of the retained footpad contact observation.
    pub footpad_contact_observed_at_ms: Option<MonotonicMillisDto>,

    /// Observation time of the retained left/ADC1 footpad reading.
    pub footpad_adc1_observed_at_ms: Option<MonotonicMillisDto>,

    /// Observation time of the retained right/ADC2 footpad reading.
    pub footpad_adc2_observed_at_ms: Option<MonotonicMillisDto>,

    /// Battery level reported by the device.
    pub battery_level_reported: Option<BatteryLevelReadingDto>,

    /// Observation time of the retained reported battery level.
    pub battery_level_reported_observed_at_ms: Option<MonotonicMillisDto>,

    /// Battery level estimated by Cutout.
    pub battery_level_estimated: Option<BatteryLevelReadingDto>,

    /// Observation time of the retained estimated battery level.
    pub battery_level_estimated_observed_at_ms: Option<MonotonicMillisDto>,
}

impl From<TelemetrySnapshot> for TelemetrySnapshotDto {
    fn from(snapshot: TelemetrySnapshot) -> Self {
        Self {
            at_ms: snapshot.at_ms.map(MonotonicMillisDto::from_core),
            speed_observed_at_ms: snapshot
                .speed_observed_at_ms
                .map(MonotonicMillisDto::from_core),
            voltage_observed_at_ms: snapshot
                .voltage_observed_at_ms
                .map(MonotonicMillisDto::from_core),
            battery_current_observed_at_ms: snapshot
                .battery_current_observed_at_ms
                .map(MonotonicMillisDto::from_core),
            pwm_observed_at_ms: snapshot
                .pwm_observed_at_ms
                .map(MonotonicMillisDto::from_core),
            speed: snapshot.speed.map(Into::into),
            voltage: snapshot.voltage.map(Into::into),
            battery_current: snapshot.battery_current.map(Into::into),
            charge_mode: snapshot.charge_mode.map(Into::into),
            operating_state: snapshot.operating_state.map(Into::into),
            operating_mode: snapshot.operating_mode.map(Into::into),
            ebike_assist_level: snapshot.ebike_assist_level.map(Into::into),
            ebike_assist_level_observed_at_ms: snapshot
                .ebike_assist_level_observed_at_ms()
                .map(MonotonicMillisDto::from_core),
            ride_warning: snapshot.ride_warning.map(Into::into),
            vesc_fault_code: snapshot.vesc_fault_state().map(|fault| fault.raw_code),
            vesc_fault_warning: snapshot
                .vesc_fault_state()
                .and_then(|fault| fault.warning)
                .map(Into::into),
            refloat_warning: snapshot.refloat_warning_source().map(Into::into),
            refloat_fault_code: snapshot.refloat_fault_code(),
            reported_ride_warning: snapshot.reported_ride_warning_source().map(Into::into),
            ride_stop_reason: snapshot.ride_stop_reason.map(Into::into),
            motor_current: snapshot.motor_current.map(Into::into),
            power: snapshot.power.map(Into::into),
            power_domain: snapshot.power_domain,
            power_observed_at_ms: snapshot
                .power_observed_at_ms()
                .map(MonotonicMillisDto::from_core),
            controller_temperature: snapshot.controller_temperature.map(Into::into),
            controller_temperature_observed_at_ms: snapshot
                .controller_temperature_observed_at_ms()
                .map(MonotonicMillisDto::from_core),
            motor_temperature: snapshot.motor_temperature.map(Into::into),
            motor_temperature_observed_at_ms: snapshot
                .motor_temperature_observed_at_ms()
                .map(MonotonicMillisDto::from_core),
            battery_temperature: snapshot.battery_temperature.map(Into::into),
            battery_temperature_observed_at_ms: snapshot
                .battery_temperature_observed_at_ms()
                .map(MonotonicMillisDto::from_core),
            pwm: snapshot.pwm.map(Into::into),
            distance: snapshot.distance.map(Into::into),
            trip_distance: snapshot.trip_distance.map(Into::into),
            pitch: snapshot.pitch.map(Into::into),
            balance_angle: snapshot.balance_angle.map(Into::into),
            roll: snapshot.roll.map(Into::into),
            footpad: snapshot.footpad.map(Into::into),
            footpad_contact_observed_at_ms: snapshot
                .footpad_contact_observed_at_ms()
                .map(MonotonicMillisDto::from_core),
            footpad_adc1_observed_at_ms: snapshot
                .footpad_adc1_observed_at_ms()
                .map(MonotonicMillisDto::from_core),
            footpad_adc2_observed_at_ms: snapshot
                .footpad_adc2_observed_at_ms()
                .map(MonotonicMillisDto::from_core),
            battery_level_reported: snapshot.battery_level_reported.map(Into::into),
            battery_level_reported_observed_at_ms: snapshot
                .battery_level_reported_observed_at_ms()
                .map(MonotonicMillisDto::from_core),
            battery_level_estimated: snapshot.battery_level_estimated.map(Into::into),
            battery_level_estimated_observed_at_ms: snapshot
                .battery_level_estimated_observed_at_ms()
                .map(MonotonicMillisDto::from_core),
        }
    }
}

impl From<TelemetrySnapshotDto> for TelemetrySnapshot {
    fn from(dto: TelemetrySnapshotDto) -> Self {
        let mut observation_timestamps = TelemetryObservationTimestamps::default();
        observation_timestamps.set(
            TelemetryObservationClock::Power,
            dto.power_observed_at_ms.map(MonotonicMillisDto::into_core),
        );
        observation_timestamps.set(
            TelemetryObservationClock::ControllerTemperature,
            dto.controller_temperature_observed_at_ms
                .map(MonotonicMillisDto::into_core),
        );
        observation_timestamps.set(
            TelemetryObservationClock::MotorTemperature,
            dto.motor_temperature_observed_at_ms
                .map(MonotonicMillisDto::into_core),
        );
        observation_timestamps.set(
            TelemetryObservationClock::BatteryTemperature,
            dto.battery_temperature_observed_at_ms
                .map(MonotonicMillisDto::into_core),
        );
        observation_timestamps.set(
            TelemetryObservationClock::BatteryLevelReported,
            dto.battery_level_reported_observed_at_ms
                .map(MonotonicMillisDto::into_core),
        );
        observation_timestamps.set(
            TelemetryObservationClock::BatteryLevelEstimated,
            dto.battery_level_estimated_observed_at_ms
                .map(MonotonicMillisDto::into_core),
        );
        observation_timestamps.set(
            TelemetryObservationClock::EbikeAssistLevel,
            dto.ebike_assist_level_observed_at_ms
                .map(MonotonicMillisDto::into_core),
        );
        observation_timestamps.set(
            TelemetryObservationClock::FootpadContact,
            dto.footpad_contact_observed_at_ms
                .map(MonotonicMillisDto::into_core),
        );
        observation_timestamps.set(
            TelemetryObservationClock::FootpadAdc1,
            dto.footpad_adc1_observed_at_ms
                .map(MonotonicMillisDto::into_core),
        );
        observation_timestamps.set(
            TelemetryObservationClock::FootpadAdc2,
            dto.footpad_adc2_observed_at_ms
                .map(MonotonicMillisDto::into_core),
        );

        let mut snapshot = Self {
            at_ms: dto.at_ms.map(MonotonicMillisDto::into_core),
            speed_observed_at_ms: dto.speed_observed_at_ms.map(MonotonicMillisDto::into_core),
            voltage_observed_at_ms: dto
                .voltage_observed_at_ms
                .map(MonotonicMillisDto::into_core),
            battery_current_observed_at_ms: dto
                .battery_current_observed_at_ms
                .map(MonotonicMillisDto::into_core),
            pwm_observed_at_ms: dto.pwm_observed_at_ms.map(MonotonicMillisDto::into_core),
            speed: dto.speed.map(Into::into),
            voltage: dto.voltage.map(Into::into),
            battery_current: dto.battery_current.map(Into::into),
            charge_mode: dto.charge_mode.map(Into::into),
            operating_state: dto.operating_state.map(Into::into),
            operating_mode: dto.operating_mode.map(Into::into),
            ebike_assist_level: dto.ebike_assist_level.map(Into::into),
            ride_warning: dto.ride_warning.map(Into::into),
            ride_stop_reason: dto.ride_stop_reason.map(Into::into),
            motor_current: dto.motor_current.map(Into::into),
            power: dto.power.map(Into::into),
            power_domain: dto.power_domain,
            observation_timestamps,
            controller_temperature: dto.controller_temperature.map(Into::into),
            motor_temperature: dto.motor_temperature.map(Into::into),
            battery_temperature: dto.battery_temperature.map(Into::into),
            pwm: dto.pwm.map(Into::into),
            distance: dto.distance.map(Into::into),
            trip_distance: dto.trip_distance.map(Into::into),
            pitch: dto.pitch.map(Into::into),
            balance_angle: dto.balance_angle.map(Into::into),
            roll: dto.roll.map(Into::into),
            footpad: dto.footpad.map(Into::into),
            battery_level_reported: dto.battery_level_reported.map(Into::into),
            battery_level_estimated: dto.battery_level_estimated.map(Into::into),
        };
        snapshot.set_vesc_fault_state(dto.vesc_fault_code.map(|raw_code| {
            crate::VescControllerFaultState {
                raw_code,
                warning: dto.vesc_fault_warning.map(Into::into),
            }
        }));
        snapshot.set_refloat_warning_source(dto.refloat_warning.map(Into::into));
        snapshot.set_refloat_fault_code(dto.refloat_fault_code);
        snapshot.set_reported_ride_warning_source(dto.reported_ride_warning.map(Into::into));
        snapshot
    }
}

/// UniFFI-ready control refusal.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ControlRefusalDto {
    /// Command that was refused.
    pub command: CommandKindDto,

    /// Safety class of the refused command.
    pub safety_class: SafetyClassDto,

    /// Refusal reason.
    pub reason: ControlRefusalReasonDto,
}

impl From<ControlRefusal> for ControlRefusalDto {
    fn from(refusal: ControlRefusal) -> Self {
        Self {
            command: refusal.command.into(),
            safety_class: refusal.safety_class.into(),
            reason: refusal.reason.into(),
        }
    }
}

/// UniFFI-ready control refusal reason.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ControlRefusalReasonDto {
    /// Command is not classified for this control shell.
    WrongSafetyClass,

    /// No required arming token was supplied.
    MissingArm,

    /// Arming token was issued for another model.
    WrongModel,

    /// Arming token has expired.
    ExpiredArm,

    /// Requested value exceeds the configured current limit.
    CurrentLimitExceeded,

    /// Command is not supported by this model/session.
    UnsupportedCommand,

    /// A previous timed settings sequence is still in progress.
    Busy,
}

impl From<ControlRefusalReason> for ControlRefusalReasonDto {
    fn from(reason: ControlRefusalReason) -> Self {
        match reason {
            ControlRefusalReason::WrongSafetyClass => Self::WrongSafetyClass,
            ControlRefusalReason::MissingArm => Self::MissingArm,
            ControlRefusalReason::WrongModel => Self::WrongModel,
            ControlRefusalReason::ExpiredArm => Self::ExpiredArm,
            ControlRefusalReason::CurrentLimitExceeded => Self::CurrentLimitExceeded,
            ControlRefusalReason::UnsupportedCommand => Self::UnsupportedCommand,
            ControlRefusalReason::Busy => Self::Busy,
        }
    }
}

/// UniFFI-ready parser diagnostics counters.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ParserDiagnosticsDto {
    /// Bytes dropped while recovering from malformed or excessive input.
    pub dropped_bytes: ParserDroppedBytesDto,

    /// Parser resynchronization attempts.
    pub resyncs: ParserDiagnosticCountDto,

    /// Frames rejected because their checksum did not match.
    pub bad_checksums: ParserDiagnosticCountDto,

    /// Parser deadlines that elapsed before expected data arrived.
    pub timeouts: ParserDiagnosticCountDto,

    /// Frames rejected because they exceeded parser limits.
    pub oversized_frames: ParserDiagnosticCountDto,

    /// Frames rejected because their structure was invalid.
    pub malformed_frames: ParserDiagnosticCountDto,

    /// Replies that could not be matched to an in-flight request.
    pub unmatched_replies: ParserDiagnosticCountDto,
}

impl From<ParserDiagnostics> for ParserDiagnosticsDto {
    fn from(diagnostics: ParserDiagnostics) -> Self {
        Self {
            dropped_bytes: ParserDroppedBytesDto::from_core(diagnostics.dropped_bytes),
            resyncs: ParserDiagnosticCountDto::from_core(diagnostics.resyncs),
            bad_checksums: ParserDiagnosticCountDto::from_core(diagnostics.bad_checksums),
            timeouts: ParserDiagnosticCountDto::from_core(diagnostics.timeouts),
            oversized_frames: ParserDiagnosticCountDto::from_core(diagnostics.oversized_frames),
            malformed_frames: ParserDiagnosticCountDto::from_core(diagnostics.malformed_frames),
            unmatched_replies: ParserDiagnosticCountDto::from_core(diagnostics.unmatched_replies),
        }
    }
}

/// UniFFI-ready diagnostic error kind.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DiagnosticErrorKindDto {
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

impl From<DiagnosticErrorKind> for DiagnosticErrorKindDto {
    fn from(kind: DiagnosticErrorKind) -> Self {
        match kind {
            DiagnosticErrorKind::OversizedFrame => Self::OversizedFrame,
            DiagnosticErrorKind::BadChecksum => Self::BadChecksum,
            DiagnosticErrorKind::MalformedFrame => Self::MalformedFrame,
            DiagnosticErrorKind::Timeout => Self::Timeout,
            DiagnosticErrorKind::UnmatchedReply => Self::UnmatchedReply,
        }
    }
}

/// UniFFI-ready diagnostic error.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DiagnosticErrorDto {
    /// Stable diagnostic error discriminator.
    pub kind: DiagnosticErrorKindDto,

    /// Claimed or observed frame length for oversized-frame errors.
    pub claimed_len: Option<ParserFrameLenDto>,

    /// Configured maximum frame length for oversized-frame errors.
    pub max_len: Option<ParserFrameLenDto>,

    /// Elapsed monotonic milliseconds for timeout errors.
    pub elapsed_ms: Option<MonotonicMillisDto>,

    /// Timeout threshold in monotonic milliseconds for timeout errors.
    pub timeout_ms: Option<MonotonicMillisDto>,
}

impl From<DiagnosticError> for DiagnosticErrorDto {
    fn from(error: DiagnosticError) -> Self {
        Self {
            kind: error.kind.into(),
            claimed_len: error.claimed_len.map(ParserFrameLenDto::from_core),
            max_len: error.max_len.map(ParserFrameLenDto::from_core),
            elapsed_ms: error.elapsed_ms.map(MonotonicMillisDto::from_core),
            timeout_ms: error.timeout_ms.map(MonotonicMillisDto::from_core),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        BatteryCurrent, BatteryInfo, BatteryLevel, BatteryPageMetadata, BatteryPagePayload,
        BatteryReadback, DeviceCommand, DeviceEvent, DiagnosticDetail, DiagnosticReadback,
        DiagnosticSeverity, Distance, DutyCycle, FirmwareInfo, GattChannel, LinkInfo, Measured,
        ProtocolSelector, RawFieldValue, ReadOnlyResponse, RideOperatingState, SessionInput,
        SessionOutput, SettingsEntry, SettingsReadback, Speed, TelemetrySnapshot, Temperature,
        TransportAction, ValueQuality, ValueSource, VerificationStatus, Voltage, WriteMode,
        WritePayload,
    };

    use super::*;

    const fn ms(value: u64) -> MonotonicMillisDto {
        MonotonicMillisDto {
            milliseconds: value,
        }
    }

    const fn write_len(value: u16) -> TransportWriteLimit {
        TransportWriteLimit::from_bytes(value)
    }

    const fn write_len_dto(value: u16) -> TransportWriteLimitDto {
        TransportWriteLimitDto { bytes: value }
    }

    fn project_read_only_response(response: ReadOnlyResponse) -> ReadOnlyOutput {
        let projected = SessionOutputDto::from(SessionOutput::Event(
            DeviceEvent::ReadOnlyResponse(response.clone()),
        ));
        let SessionOutputDto::ReadOnly(output) = projected else {
            panic!("read-only responses must remain top-level outputs");
        };
        assert_eq!(output, ReadOnlyOutput::from(response));
        output
    }

    #[test]
    fn read_only_battery_output_preserves_page_and_unknown_values() {
        let response = ReadOnlyResponse::Battery(BatteryReadback::available(
            BatteryPagePayload::raw(
                BatteryPageMetadata::raw(
                    ProtocolSelector::new(8),
                    VerificationStatus::SourceVerified,
                ),
                BatteryInfo {
                    voltage: Some(Measured::reported(Voltage::from_millivolts(80_000))),
                    current: None,
                    level_reported: Some(Measured::reported(BatteryLevel::from_percent(72))),
                    level_estimated: None,
                    temperature: Some(Measured::reported(Temperature::from_millicelsius(25_000))),
                    raw_state: Some(RawFieldValue::new(0x0008, 0x55aa)),
                },
            )
            .with_bms_pack_currents(BmsPackCurrents::reported(
                BatteryCurrent::current_in(1_230),
                BatteryCurrent::current_out(450),
            )),
        ));

        let output = project_read_only_response(response);

        assert_eq!(output.command_kind, CommandKindDto::RequestBatteryInfo);
        let ReadOnlyOutputPayload::Battery(readback) = output.payload else {
            panic!("expected battery DTO");
        };
        assert_eq!(
            readback.availability,
            BatteryReadbackAvailabilityDto::Available
        );
        let battery = readback.page.expect("battery page");
        assert_eq!(battery.page.id.selector, 8);
        assert_eq!(battery.page.kind, BatteryPageKindDto::Raw);
        assert_eq!(
            battery.page.verification,
            VerificationStatusDto::SourceVerified
        );
        assert_eq!(battery.voltage.expect("voltage").value, 80_000);
        assert_eq!(battery.current, None);
        assert_eq!(
            battery.bms_pack_current_0.expect("first BMS current").value,
            BatteryCurrentDto::In { milliamps: 1_230 }
        );
        assert_eq!(
            battery
                .bms_pack_current_1
                .expect("second BMS current")
                .value,
            BatteryCurrentDto::Out { milliamps: 450 }
        );
        assert_eq!(battery.level_reported.expect("level").value, 72);
        assert_eq!(battery.level_estimated, None);
        assert_eq!(battery.temperature.expect("temperature").value, 25_000);
        assert_eq!(
            battery.raw_state,
            Some(RawFieldValueDto {
                id: 0x0008,
                value: 0x55aa
            })
        );
    }

    #[test]
    fn read_only_battery_output_preserves_unsupported_availability() {
        let output =
            project_read_only_response(ReadOnlyResponse::Battery(BatteryReadback::unsupported()));

        assert_eq!(output.command_kind, CommandKindDto::RequestBatteryInfo);
        let ReadOnlyOutputPayload::Battery(readback) = output.payload else {
            panic!("expected battery DTO");
        };
        assert_eq!(
            readback.availability,
            BatteryReadbackAvailabilityDto::Unsupported
        );
        assert_eq!(readback.page, None);
    }

    #[test]
    fn read_only_firmware_output_preserves_optional_fields() {
        let response = ReadOnlyResponse::Firmware(FirmwareInfo {
            protocol_version: Some(Measured::reported(2)),
            firmware_major: Some(Measured::reported(43)),
            firmware_minor: None,
            firmware_patch: Some(Measured::reported(7)),
            build_id: Some(RawFieldValue::new(0x002a, 99)),
        });

        let output = project_read_only_response(response);

        assert_eq!(output.command_kind, CommandKindDto::RequestFirmwareInfo);
        let ReadOnlyOutputPayload::Firmware(firmware) = output.payload else {
            panic!("expected firmware DTO");
        };
        assert_eq!(firmware.protocol_version.expect("protocol").value, 2);
        assert_eq!(firmware.firmware_major.expect("major").value, 43);
        assert_eq!(firmware.firmware_minor, None);
        assert_eq!(firmware.firmware_patch.expect("patch").value, 7);
        assert_eq!(
            firmware.build_id,
            Some(RawFieldValueDto {
                id: 0x002a,
                value: 99
            })
        );
    }

    #[test]
    fn read_only_settings_output_owns_present_entries_only() {
        let response = ReadOnlyResponse::Settings(SettingsReadback::available([
            Some(SettingsEntry {
                field: RawFieldValue::new(0x0014, 30),
                source: ValueSource::Reported,
                quality: ValueQuality::Known,
                verification: VerificationStatus::HardwareVerified,
            }),
            None,
            Some(SettingsEntry {
                field: RawFieldValue::new(0x0018, 45),
                source: ValueSource::Estimated,
                quality: ValueQuality::Inferred,
                verification: VerificationStatus::Inferred,
            }),
            None,
        ]));

        let output = project_read_only_response(response);

        assert_eq!(output.command_kind, CommandKindDto::RequestSettings);
        let ReadOnlyOutputPayload::Settings(settings) = output.payload else {
            panic!("expected settings DTO");
        };
        assert_eq!(
            settings.availability,
            SettingsReadbackAvailabilityDto::Available
        );
        assert_eq!(settings.entries.len(), 2);
        assert_eq!(settings.entries[0].field.id, 0x0014);
        assert_eq!(settings.entries[0].source, ValueSourceDto::Reported);
        assert_eq!(settings.entries[1].field.value, 45);
        assert_eq!(settings.entries[1].quality, ValueQualityDto::Inferred);
    }

    #[test]
    fn fault_history_output_preserves_structured_unknown_code_and_distance() {
        let readback = FaultHistoryReadback::fault_since(
            FaultHistoryEntry::reported_unknown(FaultCode::unknown(RawFieldValue::new(0x0040, 1))),
            Some(Measured::reported(Distance::from_millimetres(61_456_941))),
        );

        let output = project_read_only_response(ReadOnlyResponse::FaultHistory(readback));

        assert_eq!(output.command_kind, CommandKindDto::RequestFaultHistory);
        let ReadOnlyOutputPayload::FaultHistory(dto) = output.payload else {
            panic!("expected fault-history DTO");
        };
        assert_eq!(dto.availability, FaultHistoryAvailabilityDto::Available);
        assert_eq!(
            dto.last_fault.expect("fault").code,
            FaultCodeDto {
                raw: RawFieldValueDto {
                    id: 0x0040,
                    value: 1
                }
            }
        );
        assert_eq!(dto.since_distance.expect("distance").value, 61_456_941);
    }

    #[test]
    fn read_only_diagnostics_output_owns_present_details_only() {
        let response = ReadOnlyResponse::Diagnostics(DiagnosticReadback {
            details: [
                Some(DiagnosticDetail {
                    field: RawFieldValue::new(0x0005, 1),
                    severity: DiagnosticSeverity::Warning,
                    quality: ValueQuality::Known,
                    verification: VerificationStatus::SourceVerified,
                }),
                None,
                None,
                None,
            ],
        });

        let output = project_read_only_response(response);

        assert_eq!(output.command_kind, CommandKindDto::RequestDiagnostics);
        let ReadOnlyOutputPayload::Diagnostics(diagnostics) = output.payload else {
            panic!("expected diagnostics DTO");
        };
        assert_eq!(diagnostics.details.len(), 1);
        assert_eq!(
            diagnostics.details[0].severity,
            DiagnosticSeverityDto::Warning
        );
        assert_eq!(
            diagnostics.details[0].verification,
            VerificationStatusDto::SourceVerified
        );
    }

    #[test]
    fn read_only_raw_telemetry_output_owns_present_fields_only() {
        let response = ReadOnlyResponse::RawTelemetry(RawTelemetryReadback {
            fields: [
                RawFieldValue::new(0x8001, 989),
                RawFieldValue::new(0x8002, -21_973),
            ]
            .into_iter()
            .collect(),
            float_fields: arrayvec::ArrayVec::new(),
        });

        let output = project_read_only_response(response);

        assert_eq!(output.command_kind, CommandKindDto::RequestTelemetry);
        let ReadOnlyOutputPayload::RawTelemetry(raw) = output.payload else {
            panic!("expected raw telemetry DTO");
        };
        assert_eq!(raw.fields.len(), 2);
        assert_eq!(raw.fields[0].id, 0x8001);
        assert_eq!(raw.fields[0].value, 989);
        assert_eq!(raw.fields[1].id, 0x8002);
        assert_eq!(raw.fields[1].value, -21_973);
    }

    #[test]
    fn session_input_dto_owns_notification_bytes_and_commands() {
        let notification = SessionInputDto::from(SessionInput::Notification {
            channel: GattChannel::from_bytes([0xA1; 16]),
            service: Some(GattChannel::from_bytes([0xB2; 16])),
            bytes: &[0xde, 0xad, 0xbe, 0xef],
            monotonic_ms: MonotonicTimestamp::new(42),
        });
        let command =
            SessionInputDto::from(SessionInput::Command(DeviceCommand::SetRawMotorCurrent {
                current: PhaseCurrent::from_milliamps(-1_500),
            }));

        assert_eq!(
            notification,
            SessionInputDto::Notification {
                channel: [0xA1; 16],
                service: Some([0xB2; 16]),
                bytes: vec![0xde, 0xad, 0xbe, 0xef],
                monotonic_ms: ms(42),
            }
        );
        assert_eq!(
            command,
            SessionInputDto::Command(DeviceCommandDto::SetRawMotorCurrent { current: -1_500 })
        );
    }

    #[test]
    fn session_input_dto_borrows_core_notification_input() {
        let dto = SessionInputDto::Notification {
            channel: [0xA1; 16],
            service: Some([0xB2; 16]),
            bytes: vec![0xde, 0xad, 0xbe, 0xef],
            monotonic_ms: ms(42),
        };

        assert_eq!(
            dto.as_session_input(),
            SessionInput::Notification {
                channel: GattChannel::from_bytes([0xA1; 16]),
                service: Some(GattChannel::from_bytes([0xB2; 16])),
                bytes: &[0xde, 0xad, 0xbe, 0xef],
                monotonic_ms: MonotonicTimestamp::new(42),
            }
        );
    }

    #[test]
    fn session_input_dto_maps_commands_back_to_core() {
        assert_eq!(
            SessionInputDto::Command(DeviceCommandDto::SetLights(LightStateDto::On))
                .as_session_input(),
            SessionInput::Command(DeviceCommand::SetLights(LightState::On))
        );
        assert_eq!(
            SessionInputDto::Command(DeviceCommandDto::SetRawMotorCurrent { current: -1_500 })
                .as_session_input(),
            SessionInput::Command(DeviceCommand::SetRawMotorCurrent {
                current: PhaseCurrent::from_milliamps(-1_500),
            })
        );
    }

    #[test]
    fn session_output_owns_transport_write_bytes_and_events() {
        let write = SessionOutputDto::from(SessionOutput::Transport(TransportAction::Write {
            channel: GattChannel::from_bytes([0xB2; 16]),
            bytes: WritePayload::try_from_slice(&[1, 2, 3]).expect("payload fits"),
            mode: WriteMode::WithoutResponse,
        }));
        let event = SessionOutputDto::from(SessionOutput::Event(DeviceEvent::LinkUp(LinkInfo {
            monotonic_ms: MonotonicTimestamp::new(7),
            max_write_len: Some(write_len(182)),
        })));
        let readback =
            SessionOutputDto::from(SessionOutput::Event(DeviceEvent::read_only_response(
                ReadOnlyResponse::Settings(SettingsReadback::available([
                    Some(SettingsEntry {
                        field: RawFieldValue::new(0x0014, 30),
                        source: ValueSource::Reported,
                        quality: ValueQuality::Known,
                        verification: VerificationStatus::HardwareVerified,
                    }),
                    None,
                    None,
                    None,
                ])),
            )));

        assert_eq!(
            write,
            SessionOutputDto::Transport(TransportActionDto::Write {
                channel: [0xB2; 16],
                bytes: vec![1, 2, 3],
                mode: WriteModeDto::WithoutResponse,
                operation_id: None,
                application_query: None,
                phone_drive: None,
            })
        );
        assert_eq!(
            event,
            SessionOutputDto::Event(SessionEventDto::LinkUp {
                monotonic_ms: ms(7),
                max_write_len: Some(write_len_dto(182)),
            })
        );
        let SessionOutputDto::ReadOnly(response) = readback else {
            panic!("read-only responses must not be nested under event outputs");
        };
        assert_eq!(response.command_kind, CommandKindDto::RequestSettings);
        let ReadOnlyOutputPayload::Settings(settings) = response.payload else {
            panic!("expected settings readback");
        };
        assert_eq!(
            settings.availability,
            SettingsReadbackAvailabilityDto::Available
        );
        assert_eq!(settings.entries[0].field.id, 0x0014);
        assert_eq!(settings.entries[0].field.value, 30);
    }

    fn telemetry_snapshot_with_optional_fields() -> TelemetrySnapshot {
        let mut observation_timestamps = TelemetryObservationTimestamps::default();
        observation_timestamps.set(
            TelemetryObservationClock::Power,
            Some(MonotonicTimestamp::new(0)),
        );
        observation_timestamps.set(
            TelemetryObservationClock::ControllerTemperature,
            Some(MonotonicTimestamp::new(42)),
        );
        observation_timestamps.set(
            TelemetryObservationClock::MotorTemperature,
            Some(MonotonicTimestamp::new(43)),
        );
        observation_timestamps.set(
            TelemetryObservationClock::BatteryTemperature,
            Some(MonotonicTimestamp::new(44)),
        );
        observation_timestamps.set(
            TelemetryObservationClock::BatteryLevelReported,
            Some(MonotonicTimestamp::new(45)),
        );
        observation_timestamps.set(
            TelemetryObservationClock::BatteryLevelEstimated,
            Some(MonotonicTimestamp::new(46)),
        );
        observation_timestamps.set(
            TelemetryObservationClock::EbikeAssistLevel,
            Some(MonotonicTimestamp::new(42)),
        );
        let mut snapshot = TelemetrySnapshot {
            at_ms: Some(MonotonicTimestamp::new(42)),
            speed_observed_at_ms: Some(MonotonicTimestamp::new(42)),
            battery_current_observed_at_ms: None,
            voltage_observed_at_ms: Some(MonotonicTimestamp::new(42)),
            pwm_observed_at_ms: Some(MonotonicTimestamp::new(42)),
            speed: Some(Measured::reported(Speed::from_millimetres_per_second(
                1_200,
            ))),
            voltage: Some(Measured::reported(Voltage::from_millivolts(84_000))),
            battery_current: Some(Measured::reported(BatteryCurrent::unknown(1_234))),
            charge_mode: Some(Measured::reported(ChargeMode::Charging)),
            operating_state: Some(RideOperatingState::Charging),
            operating_mode: Some(RideOperatingMode::Darkride),
            ebike_assist_level: Some(Measured::reported(EbikeAssistLevel::from_level(4))),
            ride_warning: Some(RideWarning::Unknown),
            ride_stop_reason: Some(RideStopReason::Pitch),
            motor_current: Some(Measured::reported(PhaseCurrent::from_milliamps(-1_500))),
            power: Some(Measured::calculated(Power::from_milliwatts(600_000))),
            power_domain: PowerMeasurementDomain::BatteryPack,
            observation_timestamps,
            controller_temperature: Some(Measured::reported(Temperature::from_millicelsius(
                31_000,
            ))),
            motor_temperature: Some(Measured::estimated(Temperature::from_millicelsius(45_000))),
            battery_temperature: Some(Measured::reported(Temperature::from_millicelsius(31_000))),
            pwm: Some(Measured::reported(DutyCycle::from_permille(250))),
            distance: Some(Measured::reported(Distance::from_millimetres(12_345))),
            trip_distance: Some(Measured::reported(Distance::from_millimetres(678))),
            pitch: None,
            balance_angle: None,
            roll: None,
            footpad: Some(FootpadTelemetry {
                state: 2,
                contact_state: None,
                adc1: Some(FootpadAdcReading {
                    milliunits: 1_250,
                    scale_max_milliunits: None,
                }),
                adc2: None,
            }),
            battery_level_reported: Some(Measured::reported(BatteryLevel::from_percent(85))),
            battery_level_estimated: Some(Measured::estimated(BatteryLevel::from_percent(80))),
        };
        snapshot.set_vesc_fault_state(Some(crate::VescControllerFaultState {
            raw_code: 42,
            warning: Some(RideWarning::Unknown),
        }));
        snapshot.set_refloat_warning_source(Some(RideWarning::DutyPushback));
        snapshot.set_refloat_fault_code(Some(69));
        snapshot
    }

    #[test]
    fn telemetry_snapshot_dto_preserves_optional_fields() {
        let snapshot = telemetry_snapshot_with_optional_fields();
        let dto = TelemetrySnapshotDto::from(snapshot);

        assert_eq!(dto.at_ms, Some(ms(42)));
        assert_eq!(dto.power_domain, PowerMeasurementDomain::BatteryPack);
        assert_eq!(dto.power_observed_at_ms, Some(ms(0)));
        assert_eq!(dto.controller_temperature_observed_at_ms, Some(ms(42)));
        assert_eq!(dto.motor_temperature_observed_at_ms, Some(ms(43)));
        assert_eq!(dto.battery_temperature_observed_at_ms, Some(ms(44)));
        assert_eq!(dto.battery_level_reported_observed_at_ms, Some(ms(45)));
        assert_eq!(dto.battery_level_estimated_observed_at_ms, Some(ms(46)));
        assert_eq!(dto.ebike_assist_level_observed_at_ms, Some(ms(42)));
        assert_eq!(dto.ebike_assist_level.expect("assist level").value, 4);
        assert_eq!(dto.speed.expect("speed").value, 1_200);
        assert_eq!(dto.voltage.expect("voltage").value, 84_000);
        assert_eq!(
            dto.battery_current.expect("battery current").value,
            BatteryCurrentDto::Unknown { milliamps: 1_234 }
        );
        assert_eq!(
            dto.charge_mode.expect("charge mode").value,
            ChargeModeDto::Charging
        );
        assert_eq!(
            dto.operating_state.expect("operating state"),
            RideOperatingStateDto::Charging
        );
        assert_eq!(
            dto.operating_mode.expect("operating mode"),
            RideOperatingModeDto::Darkride
        );
        assert_eq!(
            dto.ride_warning.expect("ride warning"),
            RideWarningDto::Unknown
        );
        assert_eq!(dto.vesc_fault_code, Some(42));
        assert_eq!(dto.vesc_fault_warning, Some(RideWarningDto::Unknown));
        assert_eq!(dto.refloat_warning, Some(RideWarningDto::DutyPushback));
        assert_eq!(dto.refloat_fault_code, Some(69));
        assert_eq!(dto.reported_ride_warning, None);
        assert_eq!(
            dto.ride_stop_reason.expect("ride stop reason"),
            RideStopReasonDto::Pitch
        );
        assert_eq!(dto.motor_current.expect("current").value, -1_500);
        assert_eq!(dto.trip_distance.expect("trip distance").value, 678);
        assert_eq!(
            dto.footpad,
            Some(FootpadTelemetryDto {
                state: 2,
                contact_state: None,
                adc1: Some(FootpadAdcReadingDto {
                    milliunits: 1_250,
                    scale_max_milliunits: None,
                }),
                adc2: None,
            })
        );
        assert_eq!(dto.battery_level_estimated.expect("level").value, 80);
        assert_eq!(TelemetrySnapshot::from(dto), snapshot);

        let mut explicit_clear = TelemetrySnapshot::default();
        explicit_clear.apply_delta(TelemetryDelta {
            vesc_fault: crate::TelemetryFieldUpdate::Set(crate::VescControllerFaultState {
                raw_code: 0,
                warning: None,
            }),
            ..TelemetryDelta::empty(MonotonicTimestamp::new(48))
        });
        let cleared_dto = TelemetrySnapshotDto::from(explicit_clear);
        assert_eq!(cleared_dto.vesc_fault_code, Some(0));
        assert_eq!(cleared_dto.vesc_fault_warning, None);
        assert_eq!(TelemetrySnapshot::from(cleared_dto), explicit_clear);
    }

    #[test]
    fn telemetry_delta_dto_exposes_only_the_reported_assist_level_observation() {
        let at_ms = MonotonicTimestamp::new(72);
        let dto = TelemetryDeltaDto::from(TelemetryDelta {
            ebike_assist_level: Some(Measured::reported(EbikeAssistLevel::from_level(5))),
            ..TelemetryDelta::empty(at_ms)
        });

        assert_eq!(dto.at_ms, MonotonicMillisDto::from_core(at_ms));
        assert_eq!(dto.ebike_assist_level.expect("assist level").value, 5);
        assert_eq!(
            TelemetryDeltaDto::from(TelemetryDelta::empty(MonotonicTimestamp::new(73)))
                .ebike_assist_level,
            None
        );
    }
}
