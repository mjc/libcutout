use super::{
    DeviceActionId, DeviceActionRequest, DeviceSettingValue, Duration, Error, LightingPlayback,
    MonotonicTimestamp, PhaseCurrent, RideOperatingState, SettingId, Speed,
};

/// Documented pedal stiffness setting.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PedalMode {
    /// Firm pedal response.
    Hard,

    /// Mid-range pedal response.
    Medium,

    /// Soft pedal response.
    Soft,
}

/// Documented roll-angle sensitivity setting for Begode wheels.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RollAngle {
    /// Low roll-angle sensitivity.
    Low,

    /// Medium roll-angle sensitivity.
    Medium,

    /// High roll-angle sensitivity.
    High,
}

/// Documented speed-alarm mode for Begode wheels.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SpeedAlarmMode {
    /// Both speed alarms are enabled.
    Both,
    /// Only the first-stage speed alarm is enabled.
    StageOneOnly,
    /// Speed alarms are disabled.
    Off,
    /// Firmware-controlled PWM tiltback mode.
    PwmTiltback,
}

/// Command requested by the host application.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeviceCommand {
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

    /// Submit one checked semantic setting request.
    SetSetting {
        /// Stable semantic setting identity.
        id: SettingId,
        /// Descriptor-shaped value in semantic units.
        value: DeviceSettingValue,
    },

    /// Invoke a protocol-owned semantic action.
    InvokeAction(DeviceActionRequest),

    /// Set the device lights.
    SetLights(LightState),

    /// Set the taillight state independently of the existing light control.
    SetTaillight(LightState),

    /// Sound a device horn or alert.
    SoundHorn,

    /// Set raw motor current in milliamps.
    SetRawMotorCurrent {
        /// Target motor/phase current in milliamps.
        current: PhaseCurrent,
    },
}

impl DeviceCommand {
    /// Returns the stable command kind, excluding command payload values.
    #[must_use]
    pub const fn kind(self) -> CommandKind {
        match self {
            Self::RequestIdentity => CommandKind::RequestIdentity,
            Self::RequestTelemetry => CommandKind::RequestTelemetry,
            Self::RequestFirmwareInfo => CommandKind::RequestFirmwareInfo,
            Self::RequestBatteryInfo => CommandKind::RequestBatteryInfo,
            Self::RequestDiagnostics => CommandKind::RequestDiagnostics,
            Self::RequestFaultHistory => CommandKind::RequestFaultHistory,
            Self::RequestSettings => CommandKind::RequestSettings,
            Self::SetSetting { .. } => CommandKind::SetSetting,
            Self::InvokeAction(request) => match request.id {
                DeviceActionId::Horn => CommandKind::SoundHorn,
                DeviceActionId::ResetTripMeter => CommandKind::ResetTripMeter,
                DeviceActionId::GyroCalibration => CommandKind::GyroCalibration,
            },
            Self::SetLights(_) => CommandKind::SetLights,
            Self::SetTaillight(_) => CommandKind::SetTaillight,
            Self::SoundHorn => CommandKind::SoundHorn,
            Self::SetRawMotorCurrent { .. } => CommandKind::SetRawMotorCurrent,
        }
    }

    /// Returns the safety class for this command.
    #[must_use]
    pub const fn safety_class(self) -> SafetyClass {
        match self {
            Self::SetSetting {
                id:
                    SettingId::Headlight
                    | SettingId::HighBeam
                    | SettingId::DisplayBrightness
                    | SettingId::DisplayUnits,
                ..
            } => SafetyClass::BenignControl,
            _ => self.kind().safety_class(),
        }
    }

    /// Returns command metadata.
    #[must_use]
    pub const fn metadata(self) -> CommandMetadata {
        CommandMetadata {
            kind: self.kind(),
            safety_class: self.safety_class(),
        }
    }
}

/// Device light state.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LightState {
    /// Lights off.
    Off,

    /// Lights on.
    On,

    /// Begode strobe/running-light mode.
    Strobe,
}

/// User-facing acceleration-assist state.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AccelerationAssistState {
    /// Acceleration assist is disabled.
    Disabled,

    /// Acceleration assist is enabled.
    Enabled,
}

/// A light state accepted for submission by the protocol session.
///
/// This is intentionally distinct from device readback: a write accepted by
/// the session may still be queued or sent without a controller response.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RequestedLightState(LightState);

impl RequestedLightState {
    /// Creates a requested light state from the submitted value.
    #[must_use]
    pub const fn new(state: LightState) -> Self {
        Self(state)
    }

    /// Returns the submitted light state.
    #[must_use]
    pub const fn state(self) -> LightState {
        self.0
    }
}

/// What the session knows about its most recent light command.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum LightCommandState {
    /// No accepted light request is associated with the current link.
    #[default]
    Unknown,

    /// A command was accepted for transport, without asserting device readback.
    Requested(RequestedLightState),
}

/// A 24-bit RGB color for a standalone lighting accessory.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RgbColor {
    red: u8,
    green: u8,
    blue: u8,
}

impl RgbColor {
    /// Creates a color from red, green, and blue channels.
    #[must_use]
    pub const fn new(red: u8, green: u8, blue: u8) -> Self {
        Self { red, green, blue }
    }

    /// Returns the red channel.
    #[must_use]
    pub const fn red(self) -> u8 {
        self.red
    }

    /// Returns the green channel.
    #[must_use]
    pub const fn green(self) -> u8 {
        self.green
    }

    /// Returns the blue channel.
    #[must_use]
    pub const fn blue(self) -> u8 {
        self.blue
    }

    /// Returns the channels in RGB order.
    #[must_use]
    pub const fn channels(self) -> [u8; 3] {
        [self.red, self.green, self.blue]
    }
}

/// Brightness for a standalone lighting accessory, from 0 through 100 percent.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct LightingBrightness(u8);

impl LightingBrightness {
    /// Creates a brightness from a percentage.
    ///
    /// # Errors
    ///
    /// Returns [`LightingBrightnessOutOfRange`] when `percent` exceeds 100.
    pub const fn try_from_percent(percent: u8) -> Result<Self, LightingBrightnessOutOfRange> {
        if percent <= 100 {
            Ok(Self(percent))
        } else {
            Err(LightingBrightnessOutOfRange { percent })
        }
    }

    /// Returns this brightness as a percentage.
    #[must_use]
    pub const fn as_percent(self) -> u8 {
        self.0
    }
}

impl TryFrom<u8> for LightingBrightness {
    type Error = LightingBrightnessOutOfRange;

    fn try_from(percent: u8) -> Result<Self, Self::Error> {
        Self::try_from_percent(percent)
    }
}

/// Error returned for a standalone-lighting brightness above 100 percent.
#[derive(Clone, Copy, Debug, Error, Eq, PartialEq)]
#[error("lighting brightness {percent}% exceeds 100%")]
pub struct LightingBrightnessOutOfRange {
    /// Rejected percentage.
    pub percent: u8,
}

/// Requested power state for a standalone lighting accessory.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LightingPowerState {
    /// Turn the accessory off.
    Off,

    /// Turn the accessory on.
    On,
}

/// Typed command for a standalone RGB lighting accessory.
///
/// This command is intentionally separate from [`DeviceCommand::SetLights`],
/// which controls lights built into a vehicle.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RgbLightingCommand {
    /// Set accessory power.
    SetPower(LightingPowerState),

    /// Set one solid color for the whole controller.
    SetSolidColor(RgbColor),

    /// Set accessory brightness.
    SetBrightness(LightingBrightness),
}

/// Last requested solid-lighting state eligible for explicit restoration.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RgbLightingRequestedState {
    power: LightingPowerState,
    color: RgbColor,
    brightness: LightingBrightness,
    playback: LightingPlayback,
}

impl RgbLightingRequestedState {
    /// Creates a complete solid-lighting state.
    #[must_use]
    pub const fn new(
        power: LightingPowerState,
        color: RgbColor,
        brightness: LightingBrightness,
    ) -> Self {
        Self {
            power,
            color,
            brightness,
            playback: LightingPlayback::Solid,
        }
    }

    /// Replaces playback while retaining power, RGB, and brightness.
    #[must_use]
    pub const fn with_playback(mut self, playback: LightingPlayback) -> Self {
        self.playback = playback;
        self
    }

    /// Returns the requested controller-local playback.
    #[must_use]
    pub const fn playback(self) -> LightingPlayback {
        self.playback
    }

    /// Returns the requested power state.
    #[must_use]
    pub const fn power(self) -> LightingPowerState {
        self.power
    }

    /// Returns the requested solid color.
    #[must_use]
    pub const fn color(self) -> RgbColor {
        self.color
    }

    /// Returns the requested brightness.
    #[must_use]
    pub const fn brightness(self) -> LightingBrightness {
        self.brightness
    }
}

/// Persisted marker for one selected standalone lighting accessory.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RgbLightingRestoreMarker {
    platform_identifier: String,
    requested: RgbLightingRequestedState,
}

impl RgbLightingRestoreMarker {
    /// Creates a marker after the requested state has been confirmed.
    #[must_use]
    pub fn new(platform_identifier: String, requested: RgbLightingRequestedState) -> Self {
        Self {
            platform_identifier,
            requested,
        }
    }

    /// Reconciles an opted-in restore with the platform identity `CoreBluetooth` restored.
    #[must_use]
    pub fn recover(
        &self,
        restored_platform_identifier: &str,
        restore_enabled: bool,
    ) -> RgbLightingRestoreDecision {
        if !restore_enabled {
            return RgbLightingRestoreDecision::Disabled;
        }
        if self.platform_identifier.is_empty() || restored_platform_identifier.is_empty() {
            return RgbLightingRestoreDecision::DifferentAccessory;
        }
        if self.platform_identifier != restored_platform_identifier {
            return RgbLightingRestoreDecision::DifferentAccessory;
        }
        RgbLightingRestoreDecision::Restore(self.requested)
    }
}

/// Outcome of reconciling a persisted lighting marker.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RgbLightingRestoreDecision {
    /// The user did not opt into restoration.
    Disabled,

    /// The restored platform identity is not the remembered accessory.
    DifferentAccessory,

    /// The remembered state may be restored to the reverified accessory.
    Restore(RgbLightingRequestedState),
}

/// Stable command discriminator, excluding command payload values.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum CommandKind {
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

    /// Invoke the trip-meter reset action.
    ResetTripMeter,

    /// Invoke the gyro-calibration action.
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

impl CommandKind {
    /// Returns the safety class for this command kind.
    #[must_use]
    pub const fn safety_class(self) -> SafetyClass {
        match self {
            Self::RequestIdentity
            | Self::RequestTelemetry
            | Self::RequestFirmwareInfo
            | Self::RequestBatteryInfo
            | Self::RequestDiagnostics
            | Self::RequestFaultHistory
            | Self::RequestSettings => SafetyClass::ReadOnly,
            Self::SetLights | Self::SetTaillight | Self::SoundHorn | Self::ResetTripMeter => {
                SafetyClass::BenignControl
            }
            Self::GyroCalibration | Self::SetSetting => SafetyClass::StationaryOnly,
            Self::SetRawMotorCurrent => SafetyClass::Actuation,
        }
    }
}

/// Safety class for a device command.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SafetyClass {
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

/// Command metadata available before transport writes are generated.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CommandMetadata {
    /// Stable command kind.
    pub kind: CommandKind,

    /// Safety class for this command.
    pub safety_class: SafetyClass,
}

/// Reason a command is unavailable in the current context.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UnsupportedReason {
    /// The command kind is not reported as supported.
    CommandNotSupported(CommandKind),
}

/// Short-lived authorization token for dangerous actuation commands.
///
/// Arm tokens are issued by [`DangerousActuationPolicy::arm`]. External
/// callers can inspect the derived model and expiry values, but cannot forge a
/// valid-looking token with a struct literal.
///
/// ```compile_fail
/// # use cutout_core::{DangerousActuationArm, MonotonicTimestamp};
/// let _forged = DangerousActuationArm {
///     model: "Begode Falcon",
///     expires_at_ms: MonotonicTimestamp::new(u64::MAX),
/// };
/// ```
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DangerousActuationArm {
    model: &'static str,
    expires_at_ms: MonotonicTimestamp,
}

impl DangerousActuationArm {
    /// Returns the model this token was issued for.
    #[must_use]
    pub const fn model(self) -> &'static str {
        self.model
    }

    /// Returns the monotonic expiry time for this token.
    #[must_use]
    pub const fn expires_at_ms(self) -> MonotonicTimestamp {
        self.expires_at_ms
    }

    const fn is_for_model(self, model: &str) -> bool {
        str_eq(self.model, model)
    }

    const fn is_expired_at(self, monotonic_ms: MonotonicTimestamp) -> bool {
        monotonic_ms.get() > self.expires_at_ms.get()
    }
}

/// Dangerous actuation policy for a single model/session.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DangerousActuationPolicy {
    /// Model this policy allows.
    pub model: &'static str,

    /// Maximum absolute motor/phase current allowed by this policy.
    pub max_current: PhaseCurrent,

    /// Duration of newly issued arming tokens.
    pub arm_duration: Duration,
}

impl DangerousActuationPolicy {
    /// Creates an expiring arm token for this policy's model.
    #[must_use]
    pub const fn arm(self, monotonic_ms: MonotonicTimestamp) -> DangerousActuationArm {
        DangerousActuationArm {
            model: self.model,
            expires_at_ms: monotonic_ms.saturating_add_duration(self.arm_duration),
        }
    }

    /// Authorizes a dangerous actuation command if the policy and token allow it.
    ///
    /// # Errors
    ///
    /// Returns [`DangerousActuationRefusal`] when the command is not dangerous
    /// actuation, the token is missing/expired/wrong-model, or the requested
    /// current exceeds this policy's absolute limit.
    pub const fn authorize(
        self,
        command: DeviceCommand,
        monotonic_ms: MonotonicTimestamp,
        arm: Option<DangerousActuationArm>,
    ) -> Result<CommandMetadata, DangerousActuationRefusal> {
        let SafetyClass::Actuation = command.safety_class() else {
            return Err(DangerousActuationRefusal::WrongSafetyClass);
        };

        let Some(arm) = arm else {
            return Err(DangerousActuationRefusal::MissingArm);
        };

        if !arm.is_for_model(self.model) {
            return Err(DangerousActuationRefusal::WrongModel);
        }
        if arm.is_expired_at(monotonic_ms) {
            return Err(DangerousActuationRefusal::ExpiredArm);
        }
        if let DeviceCommand::SetRawMotorCurrent { current } = command
            && current.as_milliamps().saturating_abs() > self.max_current.as_milliamps()
        {
            return Err(DangerousActuationRefusal::CurrentLimitExceeded);
        }

        Ok(command.metadata())
    }
}

/// Short-lived authorization for a settings write from bounded low-speed or charging evidence.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StationarySettingsArm {
    model: &'static str,
    issued_at_ms: MonotonicTimestamp,
    expires_at_ms: MonotonicTimestamp,
}

impl StationarySettingsArm {
    /// Returns the model this token was issued for.
    #[must_use]
    pub const fn model(self) -> &'static str {
        self.model
    }

    /// Returns the monotonic timestamp at which this token was issued.
    #[must_use]
    pub const fn issued_at_ms(self) -> MonotonicTimestamp {
        self.issued_at_ms
    }

    /// Returns the monotonic expiry timestamp for this token.
    #[must_use]
    pub const fn expires_at_ms(self) -> MonotonicTimestamp {
        self.expires_at_ms
    }

    /// Returns whether this token is still valid for the model and timestamp.
    #[must_use]
    pub const fn is_valid_for(self, model: &str, monotonic_ms: MonotonicTimestamp) -> bool {
        str_eq(self.model, model) && monotonic_ms.get() <= self.expires_at_ms.get()
    }
}

/// Policy for issuing a short-lived settings authorization.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StationarySettingsPolicy {
    /// Model this policy allows.
    pub model: &'static str,

    /// Duration of newly issued authorizations.
    pub arm_duration: Duration,
}

impl StationarySettingsPolicy {
    /// Issues an authorization from a parked, standing, or charging state.
    #[must_use]
    pub const fn arm(
        self,
        state: RideOperatingState,
        monotonic_ms: MonotonicTimestamp,
    ) -> Option<StationarySettingsArm> {
        match state {
            RideOperatingState::Parked
            | RideOperatingState::Standing
            | RideOperatingState::Charging => Some(StationarySettingsArm {
                model: self.model,
                issued_at_ms: monotonic_ms,
                expires_at_ms: monotonic_ms.saturating_add_duration(self.arm_duration),
            }),
            RideOperatingState::Unknown | RideOperatingState::Riding => None,
        }
    }

    /// Issues an authorization for a model-specific bounded low-speed window.
    #[must_use]
    pub fn arm_with_speed(
        self,
        state: RideOperatingState,
        speed: Option<Speed>,
        max_speed: Option<Speed>,
        monotonic_ms: MonotonicTimestamp,
    ) -> Option<StationarySettingsArm> {
        let speed_limit =
            max_speed.map_or(0, |speed| speed.as_millimetres_per_second().unsigned_abs());
        if speed.is_some_and(|speed| speed.as_millimetres_per_second().unsigned_abs() > speed_limit)
        {
            return None;
        }
        self.arm(state, monotonic_ms).or_else(|| {
            if state != RideOperatingState::Riding {
                return None;
            }
            let speed = speed?;
            let max_speed = max_speed?;
            (speed.as_millimetres_per_second().unsigned_abs()
                <= max_speed.as_millimetres_per_second().unsigned_abs())
            .then_some(StationarySettingsArm {
                model: self.model,
                issued_at_ms: monotonic_ms,
                expires_at_ms: monotonic_ms.saturating_add_duration(self.arm_duration),
            })
        })
    }
}

/// Refusal reason for dangerous actuation authorization.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DangerousActuationRefusal {
    /// Command is not classified as dangerous actuation.
    WrongSafetyClass,

    /// No arm token was supplied.
    MissingArm,

    /// Arm token was issued for another model.
    WrongModel,

    /// Arm token has expired.
    ExpiredArm,

    /// Requested current exceeds the policy limit.
    CurrentLimitExceeded,
}

/// Host-facing control refusal details.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ControlRefusal {
    /// Command that was refused.
    pub command: CommandKind,

    /// Safety class of the refused command.
    pub safety_class: SafetyClass,

    /// Refusal reason.
    pub reason: ControlRefusalReason,
}

/// Reason a control command was refused before transport writes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ControlRefusalReason {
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

impl From<DangerousActuationRefusal> for ControlRefusalReason {
    fn from(value: DangerousActuationRefusal) -> Self {
        match value {
            DangerousActuationRefusal::WrongSafetyClass => Self::WrongSafetyClass,
            DangerousActuationRefusal::MissingArm => Self::MissingArm,
            DangerousActuationRefusal::WrongModel => Self::WrongModel,
            DangerousActuationRefusal::ExpiredArm => Self::ExpiredArm,
            DangerousActuationRefusal::CurrentLimitExceeded => Self::CurrentLimitExceeded,
        }
    }
}

const fn str_eq(left: &str, right: &str) -> bool {
    let left = left.as_bytes();
    let right = right.as_bytes();
    if left.len() != right.len() {
        return false;
    }

    let mut index = 0;
    while index < left.len() {
        if left[index] != right[index] {
            return false;
        }
        index += 1;
    }
    true
}
