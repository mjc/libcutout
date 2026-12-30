use super::{
    Angle, ArrayVec, BatteryCurrent, BatteryLevel, BatteryPagePayload, BmsCellIndex,
    BmsObservationIndex, BmsPackIndex, CommandKind, Distance, DutyCycle, EbikeAssistLevel,
    FirmwareInfo, Measured, MonotonicTimestamp, PhaseCurrent, Power, RawFieldValue,
    RawFloatFieldValue, Speed, Temperature, ValueQuality, ValueSource, VerificationStatus, Voltage,
};

/// Charging state from explicit protocol evidence or bounded electrical inference.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ChargeMode {
    /// Current evidence cannot establish whether charging is active.
    Unknown,
    /// The device reports that charging is not active.
    NotCharging,

    /// The device reports that charging is active.
    Charging,
}

impl ChargeMode {
    /// Converts a protocol-specific active/inactive charging flag.
    #[must_use]
    pub const fn from_active(active: bool) -> Self {
        if active {
            Self::Charging
        } else {
            Self::NotCharging
        }
    }

    /// Returns true when charging is active.
    #[must_use]
    pub const fn is_active(self) -> bool {
        match self {
            Self::Charging => true,
            Self::NotCharging | Self::Unknown => false,
        }
    }

    /// Applies fresh connected-wheel motion evidence to this charging state.
    #[must_use]
    pub fn for_motion(
        self,
        reported: Option<RideOperatingState>,
        speed: Option<Speed>,
        speed_at: Option<MonotonicTimestamp>,
        now: MonotonicTimestamp,
    ) -> Self {
        let fresh_speed = Speed::fresh_motion(speed, speed_at, Some(now));
        if reported == Some(RideOperatingState::Riding) || fresh_speed.is_some_and(Speed::is_moving)
        {
            return Self::NotCharging;
        }
        if self == Self::Charging && fresh_speed.is_none() {
            Self::Unknown
        } else {
            self
        }
    }
}

/// Conservative ride operating state decoded from protocol-specific status fields.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RideOperatingState {
    /// No live evidence has established whether the vehicle is parked, riding, or charging.
    Unknown,

    /// Explicit telemetry indicates the vehicle is parked or ready but not balancing.
    Parked,

    /// Live telemetry indicates the vehicle is stationary without explicit parked/off evidence.
    Standing,

    /// Telemetry indicates the vehicle is moving or balancing under ride context.
    Riding,

    /// Telemetry indicates charger-connected/charging state.
    Charging,
}

impl RideOperatingState {
    /// Explicit riding wins; live motion also overrides charging evidence.
    ///
    /// Speed fallback requires current connected-wheel telemetry. Pass no speed
    /// when it is unavailable or stale; retained samples are not motion evidence.
    #[must_use]
    pub fn resolve(
        reported: Option<Self>,
        charge_mode: Option<ChargeMode>,
        speed: Option<Speed>,
    ) -> Self {
        if reported == Some(Self::Riding) {
            return Self::Riding;
        }
        if (reported == Some(Self::Charging) || charge_mode == Some(ChargeMode::Charging))
            && speed.is_some_and(Speed::is_moving)
        {
            return Self::Riding;
        }
        if charge_mode == Some(ChargeMode::Charging) {
            return Self::Charging;
        }
        if let Some(state) = reported.filter(|state| *state != Self::Unknown) {
            return state;
        }
        match speed.map(Speed::is_moving) {
            Some(false) => Self::Standing,
            Some(true) => Self::Riding,
            None => Self::Unknown,
        }
    }

    /// Resolves charge and ride state using only fresh connected-wheel speed evidence.
    #[must_use]
    pub fn resolve_fresh(
        reported: Option<Self>,
        charge_mode: Option<ChargeMode>,
        speed: Option<Speed>,
        speed_at: Option<MonotonicTimestamp>,
        now: Option<MonotonicTimestamp>,
    ) -> (Self, Option<ChargeMode>) {
        let fresh_speed = Speed::fresh_motion(speed, speed_at, now);
        let charge_mode = charge_mode.map(|mode| match now {
            Some(now) => mode.for_motion(reported, speed, speed_at, now),
            None if reported == Some(Self::Riding) || fresh_speed.is_some_and(Speed::is_moving) => {
                ChargeMode::NotCharging
            }
            None if mode == ChargeMode::Charging => ChargeMode::Unknown,
            None => mode,
        });
        let effective_reported = match reported {
            Some(Self::Charging) if fresh_speed.is_none() => None,
            Some(Self::Charging) if fresh_speed.is_some_and(Speed::is_moving) => Some(Self::Riding),
            state => state,
        };
        let state = Self::resolve(
            effective_reported,
            Some(charge_mode.unwrap_or(ChargeMode::Unknown)),
            fresh_speed,
        );
        (state, charge_mode)
    }
}

/// Protocol-decoded controller operating mode.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RideOperatingMode {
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

/// Protocol-decoded ride warning whose meaning is independent of presentation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RideWarning {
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

/// Protocol-decoded reason that the controller stopped balancing.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RideStopReason {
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

impl core::fmt::Display for ChargeMode {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Unknown => f.write_str("unknown"),
            Self::NotCharging => f.write_str("not_charging"),
            Self::Charging => f.write_str("charging"),
        }
    }
}

/// Generic battery or BMS information.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct BatteryInfo {
    /// Pack or input voltage in millivolts.
    pub voltage: Option<Measured<Voltage>>,

    /// Pack or battery current in milliamps.
    pub current: Option<Measured<BatteryCurrent>>,

    /// Battery level reported by the device.
    pub level_reported: Option<Measured<BatteryLevel>>,

    /// Battery level estimated by Cutout.
    pub level_estimated: Option<Measured<BatteryLevel>>,

    /// Battery or BMS temperature in millicelsius.
    pub temperature: Option<Measured<Temperature>>,

    /// Raw battery/BMS state field, when present.
    pub raw_state: Option<RawFieldValue>,
}

/// Availability of read-only battery or BMS data.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum BatteryReadbackAvailability {
    /// Battery or BMS data was reported by the device.
    Available,

    /// Battery or BMS data is expected for this device/profile but was not reported.
    #[default]
    Unavailable,

    /// Battery or BMS data is not supported for this device/profile.
    Unsupported,
}

/// Read-only battery or BMS page readback.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct BatteryReadback {
    /// Whole-pack series count explicitly supplied by a BMS configuration field.
    reported_series_cells: Option<crate::SeriesCount>,

    /// Whether battery or BMS data is available for display.
    availability: BatteryReadbackAvailability,

    /// Battery/BMS page payload, when available.
    page: Option<BatteryPagePayload>,

    /// First stable observation index assigned by the protocol decoder, when known.
    ///
    /// This identifies cell readings across pages without asserting physical pack topology.
    first_observation_index: Option<BmsObservationIndex>,

    /// Protocol-assigned pack/BMS identity for this page, when known.
    observation_pack_index: Option<BmsPackIndex>,

    /// First zero-based observation position within the protocol-assigned pack.
    first_pack_observation_index: Option<BmsCellIndex>,

    /// Host monotonic receipt time attached by the session facade.
    observed_at: Option<MonotonicTimestamp>,

    /// Monotonic identity assigned to a decoded cell-voltage page before presentation aggregation.
    observation_event_sequence: Option<u64>,
}

impl BatteryReadback {
    /// Creates an available battery/BMS readback.
    #[must_use]
    pub const fn available(page: BatteryPagePayload) -> Self {
        Self {
            availability: BatteryReadbackAvailability::Available,
            page: Some(page),
            reported_series_cells: None,
            first_observation_index: None,
            observation_pack_index: None,
            first_pack_observation_index: None,
            observed_at: None,
            observation_event_sequence: None,
        }
    }

    /// Creates an unavailable battery/BMS readback.
    #[must_use]
    pub const fn unavailable() -> Self {
        Self {
            availability: BatteryReadbackAvailability::Unavailable,
            page: None,
            reported_series_cells: None,
            first_observation_index: None,
            observation_pack_index: None,
            first_pack_observation_index: None,
            observed_at: None,
            observation_event_sequence: None,
        }
    }

    /// Creates an unsupported battery/BMS readback.
    #[must_use]
    pub const fn unsupported() -> Self {
        Self {
            availability: BatteryReadbackAvailability::Unsupported,
            page: None,
            reported_series_cells: None,
            first_observation_index: None,
            observation_pack_index: None,
            first_pack_observation_index: None,
            observed_at: None,
            observation_event_sequence: None,
        }
    }

    /// Returns whether battery or BMS data is available for display.
    #[must_use]
    pub const fn availability(&self) -> BatteryReadbackAvailability {
        self.availability
    }

    /// Retains the declared series count independently of individual page lengths.
    #[must_use]
    pub const fn with_reported_series_cells(mut self, count: Option<crate::SeriesCount>) -> Self {
        self.reported_series_cells = count;
        self
    }

    /// Whole-pack series count, when the protocol declares it.
    #[must_use]
    pub const fn reported_series_cells(&self) -> Option<crate::SeriesCount> {
        self.reported_series_cells
    }

    /// Attaches a protocol-derived identity to an available typed cell page.
    #[must_use]
    pub const fn with_first_observation_index(mut self, index: BmsObservationIndex) -> Self {
        self.first_observation_index = Some(index);
        self
    }

    /// Returns the first stable observation index for this readback, when known.
    #[must_use]
    pub const fn first_observation_index(&self) -> Option<BmsObservationIndex> {
        self.first_observation_index
    }

    /// Attaches the pack/BMS and pack-local position assigned by the protocol decoder.
    #[must_use]
    pub const fn with_observation_pack(
        mut self,
        pack_index: BmsPackIndex,
        first_pack_observation_index: BmsCellIndex,
    ) -> Self {
        self.observation_pack_index = Some(pack_index);
        self.first_pack_observation_index = Some(first_pack_observation_index);
        self
    }

    /// Returns the protocol-assigned pack/BMS identity, when known.
    #[must_use]
    pub const fn observation_pack_index(&self) -> Option<BmsPackIndex> {
        self.observation_pack_index
    }

    /// Returns the first pack-local observation position, when known.
    #[must_use]
    pub const fn first_pack_observation_index(&self) -> Option<BmsCellIndex> {
        self.first_pack_observation_index
    }

    /// Attaches the host monotonic receipt time.
    #[must_use]
    pub const fn with_observed_at(mut self, observed_at: MonotonicTimestamp) -> Self {
        self.observed_at = Some(observed_at);
        self
    }

    /// Returns the host monotonic receipt time, when available.
    #[must_use]
    pub const fn observed_at(&self) -> Option<MonotonicTimestamp> {
        self.observed_at
    }

    /// Attaches the sequence assigned to this decoded cell-voltage event.
    #[must_use]
    pub const fn with_observation_event_sequence(mut self, sequence: u64) -> Self {
        self.observation_event_sequence = Some(sequence);
        self
    }

    /// Returns the decoded cell-voltage event sequence, when this readback has one.
    #[must_use]
    pub const fn observation_event_sequence(&self) -> Option<u64> {
        self.observation_event_sequence
    }

    /// Returns the battery/BMS page payload, when available.
    #[must_use]
    pub const fn page(&self) -> Option<&BatteryPagePayload> {
        self.page.as_ref()
    }
}

/// Severity for a diagnostic detail.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DiagnosticSeverity {
    /// Informational diagnostic.
    Info,

    /// Warning diagnostic.
    Warning,

    /// Error diagnostic.
    Error,
}

/// Generic diagnostic detail.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DiagnosticDetail {
    /// Raw diagnostic field.
    pub field: RawFieldValue,

    /// Diagnostic severity.
    pub severity: DiagnosticSeverity,

    /// Confidence in the diagnostic interpretation.
    pub quality: ValueQuality,

    /// Verification state for the diagnostic interpretation.
    pub verification: VerificationStatus,
}

/// Bounded diagnostic readback response.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct DiagnosticReadback {
    /// Diagnostic detail slots.
    pub details: [Option<DiagnosticDetail>; 4],
}

/// Bounded protocol-native raw telemetry readback.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RawTelemetryReadback {
    /// Present raw telemetry fields.
    #[cfg_attr(feature = "serde", serde(deserialize_with = "deserialize_raw_fields"))]
    pub fields: ArrayVec<RawFieldValue, 8>,

    /// Present protocol-native float fields, retained without narrowing.
    #[cfg_attr(
        feature = "serde",
        serde(deserialize_with = "deserialize_raw_float_fields")
    )]
    pub float_fields: ArrayVec<RawFloatFieldValue, 19>,
}

#[cfg(feature = "serde")]
fn deserialize_raw_fields<'de, D>(deserializer: D) -> Result<ArrayVec<RawFieldValue, 8>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    deserialize_sparse_slots(deserializer)
}

#[cfg(feature = "serde")]
fn deserialize_raw_float_fields<'de, D>(
    deserializer: D,
) -> Result<ArrayVec<RawFloatFieldValue, 19>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    deserialize_sparse_slots(deserializer)
}

#[cfg(feature = "serde")]
fn deserialize_sparse_slots<'de, T, D, const CAPACITY: usize>(
    deserializer: D,
) -> Result<ArrayVec<T, CAPACITY>, D::Error>
where
    T: serde::Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    let slots = <Vec<Option<T>> as serde::Deserialize>::deserialize(deserializer)?;
    let mut fields = ArrayVec::new();
    for field in slots.into_iter().flatten().take(CAPACITY) {
        if fields.try_push(field).is_err() {
            break;
        }
    }
    Ok(fields)
}

/// Generic read-only settings entry.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SettingsEntry {
    /// Raw settings field.
    pub field: RawFieldValue,

    /// Source of the settings value.
    pub source: ValueSource,

    /// Confidence in the settings value.
    pub quality: ValueQuality,

    /// Verification state for the settings value.
    pub verification: VerificationStatus,
}

/// Availability of a read-only settings response.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SettingsReadbackAvailability {
    /// Settings were reported by the device.
    Available,

    /// Settings are expected for this device/profile but were not reported.
    #[default]
    Unavailable,

    /// Settings are not supported for this device/profile.
    Unsupported,
}

/// Number of settings entries retained in a settings readback.
const SETTINGS_READBACK_CAPACITY: usize = 18;

// Flatten the nested RawFieldValue here so its alignment padding can be used
// by the provenance fields. Keep the public SettingsEntry representation at
// the API boundary, including sparse slots and full-width signed values.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct StoredSettingsEntry {
    value: i64,
    id: u16,
    source: ValueSource,
    quality: ValueQuality,
    verification: VerificationStatus,
}

impl StoredSettingsEntry {
    const fn from_entry(entry: SettingsEntry) -> Self {
        Self {
            value: entry.field.value,
            id: entry.field.id,
            source: entry.source,
            quality: entry.quality,
            verification: entry.verification,
        }
    }

    const fn into_entry(self) -> SettingsEntry {
        SettingsEntry {
            field: RawFieldValue::new(self.id, self.value),
            source: self.source,
            quality: self.quality,
            verification: self.verification,
        }
    }
}

/// Bounded settings readback response.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct SettingsReadback {
    /// Whether settings are available for display.
    availability: SettingsReadbackAvailability,

    /// Settings entries.
    entries: [Option<StoredSettingsEntry>; SETTINGS_READBACK_CAPACITY],
}

impl SettingsReadback {
    /// Maximum number of settings entries retained in one readback.
    #[must_use]
    pub const fn capacity() -> usize {
        SETTINGS_READBACK_CAPACITY
    }

    /// Creates an available settings readback.
    #[must_use]
    pub fn available<const N: usize>(entries: [Option<SettingsEntry>; N]) -> Self {
        let mut slots = [None; SETTINGS_READBACK_CAPACITY];
        for (slot, entry) in slots.iter_mut().zip(entries) {
            *slot = entry.map(StoredSettingsEntry::from_entry);
        }
        Self {
            availability: SettingsReadbackAvailability::Available,
            entries: slots,
        }
    }

    /// Creates an unavailable settings readback.
    #[must_use]
    pub const fn unavailable() -> Self {
        Self {
            availability: SettingsReadbackAvailability::Unavailable,
            entries: [None; SETTINGS_READBACK_CAPACITY],
        }
    }

    /// Creates an unsupported settings readback.
    #[must_use]
    pub const fn unsupported() -> Self {
        Self {
            availability: SettingsReadbackAvailability::Unsupported,
            entries: [None; SETTINGS_READBACK_CAPACITY],
        }
    }

    /// Returns whether settings are available for display.
    #[must_use]
    pub const fn availability(self) -> SettingsReadbackAvailability {
        self.availability
    }

    /// Returns the bounded settings entries.
    #[must_use]
    pub const fn entries(self) -> [Option<SettingsEntry>; SETTINGS_READBACK_CAPACITY] {
        let mut entries = [None; SETTINGS_READBACK_CAPACITY];
        let mut index = 0;
        while index < SETTINGS_READBACK_CAPACITY {
            entries[index] = match self.entries[index] {
                Some(entry) => Some(entry.into_entry()),
                None => None,
            };
            index += 1;
        }
        entries
    }
}

/// Availability of read-only fault-history data.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum FaultHistoryAvailability {
    /// Fault history was reported by the device.
    Available,

    /// Fault history is expected for this device/profile but was not reported.
    #[default]
    Unavailable,

    /// Fault history is not supported for this device/profile.
    Unsupported,
}

/// Protocol-specific fault code without proven semantic mapping.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FaultCode {
    /// Raw protocol field/value pair for an unknown fault code.
    pub raw: RawFieldValue,
}

impl FaultCode {
    /// Creates a structured unknown fault code from a raw protocol field/value pair.
    #[must_use]
    pub const fn unknown(raw: RawFieldValue) -> Self {
        Self { raw }
    }
}

/// Last reported fault, preserving fault identity separately from provenance.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FaultHistoryEntry {
    /// Protocol-specific fault code without proven semantic mapping.
    pub code: FaultCode,

    /// Source of the fault code.
    pub source: ValueSource,

    /// Confidence in the fault-code interpretation.
    pub quality: ValueQuality,

    /// Verification state for the fault-code interpretation.
    pub verification: VerificationStatus,
}

impl FaultHistoryEntry {
    /// Creates a structured unknown fault code reported directly by the device.
    #[must_use]
    pub const fn reported_unknown(code: FaultCode) -> Self {
        Self {
            code,
            source: ValueSource::Reported,
            quality: ValueQuality::Known,
            verification: VerificationStatus::HardwareVerified,
        }
    }
}

/// Read-only last-fault history.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct FaultHistoryReadback {
    /// Whether fault history is available for display.
    availability: FaultHistoryAvailability,

    /// Last reported fault, if the device reports one.
    last_fault: Option<FaultHistoryEntry>,

    /// Distance since the last fault, if reported separately.
    since_distance: Option<Measured<Distance>>,
}

impl FaultHistoryReadback {
    /// Creates an unavailable fault-history readback.
    #[must_use]
    pub const fn unavailable() -> Self {
        Self {
            availability: FaultHistoryAvailability::Unavailable,
            last_fault: None,
            since_distance: None,
        }
    }

    /// Creates an unsupported fault-history readback.
    #[must_use]
    pub const fn unsupported() -> Self {
        Self {
            availability: FaultHistoryAvailability::Unsupported,
            last_fault: None,
            since_distance: None,
        }
    }

    /// Creates an available fault-history readback proving no fault at a reported distance.
    #[must_use]
    pub const fn no_fault_since(since_distance: Measured<Distance>) -> Self {
        Self {
            availability: FaultHistoryAvailability::Available,
            last_fault: None,
            since_distance: Some(since_distance),
        }
    }

    /// Creates an available fault-history readback with a last-fault code.
    #[must_use]
    pub const fn fault_since(
        last_fault: FaultHistoryEntry,
        since_distance: Option<Measured<Distance>>,
    ) -> Self {
        Self {
            availability: FaultHistoryAvailability::Available,
            last_fault: Some(last_fault),
            since_distance,
        }
    }

    /// Returns whether fault-history data is available for display.
    #[must_use]
    pub const fn availability(self) -> FaultHistoryAvailability {
        self.availability
    }

    /// Returns the last reported fault, if one was reported.
    #[must_use]
    pub const fn last_fault(self) -> Option<FaultHistoryEntry> {
        self.last_fault
    }

    /// Returns distance since the last fault, if reported separately.
    #[must_use]
    pub const fn since_distance(self) -> Option<Measured<Distance>> {
        self.since_distance
    }
}

/// Generic read-only response payload.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ReadOnlyResponse {
    /// Firmware or protocol version response.
    Firmware(FirmwareInfo),

    /// Battery or BMS response.
    Battery(BatteryReadback),

    /// Diagnostic response.
    Diagnostics(DiagnosticReadback),

    /// Protocol-native raw telemetry response.
    RawTelemetry(RawTelemetryReadback),

    /// Settings readback response.
    Settings(SettingsReadback),

    /// Fault-history readback response.
    FaultHistory(FaultHistoryReadback),
}

impl ReadOnlyResponse {
    /// Returns the command kind that requested this response.
    #[must_use]
    pub const fn command_kind(&self) -> CommandKind {
        match self {
            Self::Firmware(_) => CommandKind::RequestFirmwareInfo,
            Self::Battery(_) => CommandKind::RequestBatteryInfo,
            Self::Diagnostics(_) => CommandKind::RequestDiagnostics,
            Self::FaultHistory(_) => CommandKind::RequestFaultHistory,
            Self::RawTelemetry(_) => CommandKind::RequestTelemetry,
            Self::Settings(_) => CommandKind::RequestSettings,
        }
    }
}

/// A field update that distinguishes omission from rejected evidence.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum TelemetryFieldUpdate<T> {
    /// This update says nothing about the field; retain its previous value.
    #[default]
    Unchanged,
    /// Replace the field with a usable value.
    Set(T),
    /// The field was present but invalid; discard its previous value.
    Invalid,
}

impl<T> TelemetryFieldUpdate<T> {
    /// Converts the payload without losing omission or invalidation.
    #[must_use]
    pub fn map<U>(self, convert: impl FnOnce(T) -> U) -> TelemetryFieldUpdate<U> {
        match self {
            Self::Unchanged => TelemetryFieldUpdate::Unchanged,
            Self::Set(value) => TelemetryFieldUpdate::Set(convert(value)),
            Self::Invalid => TelemetryFieldUpdate::Invalid,
        }
    }
}

impl<T> From<Option<T>> for TelemetryFieldUpdate<T> {
    /// An absent optional field is unchanged, not invalid.
    fn from(value: Option<T>) -> Self {
        value.map_or(Self::Unchanged, Self::Set)
    }
}

/// Standard VESC controller fault evidence retained independently from package warnings.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct VescControllerFaultState {
    /// Raw VESC fault code, including zero and codes not yet mapped by this version.
    pub raw_code: u8,
    /// Rider-facing warning for a nonzero fault code.
    pub warning: Option<RideWarning>,
}

/// Partial telemetry update from a protocol session.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TelemetryDelta {
    /// Host monotonic timestamp for this update.
    pub at_ms: MonotonicTimestamp,

    /// Reported or calculated speed in millimeters per second.
    pub speed: Option<Measured<Speed>>,

    /// Reported or measured input voltage in millivolts.
    pub voltage: Option<Measured<Voltage>>,

    /// Battery/input current in milliamps.
    pub battery_current: Option<Measured<BatteryCurrent>>,

    /// Device charging state decoded from protocol-specific status fields.
    pub charge_mode: Option<Measured<ChargeMode>>,

    /// Ride operating state decoded from protocol-specific status fields.
    pub operating_state: Option<RideOperatingState>,

    /// Controller operating mode decoded from protocol-specific status fields.
    pub operating_mode: Option<RideOperatingMode>,

    /// E-bike assist level freshly reported by a protocol.
    pub ebike_assist_level: Option<Measured<EbikeAssistLevel>>,

    /// Ride warning from a protocol that has no dedicated warning-source field.
    pub ride_warning: Option<RideWarning>,

    /// Standard VESC fault-code evidence; omission preserves the prior controller source.
    pub vesc_fault: TelemetryFieldUpdate<VescControllerFaultState>,

    /// Refloat package warning; omission preserves the prior package source.
    pub refloat_warning: Option<RideWarning>,

    /// Last raw Refloat fault byte; `Invalid` clears it and `Unchanged` preserves it.
    pub refloat_fault_code: TelemetryFieldUpdate<u8>,

    /// Reason the controller stopped balancing.
    pub ride_stop_reason: Option<RideStopReason>,

    /// Motor/phase current in milliamps.
    pub motor_current: Option<Measured<PhaseCurrent>>,

    /// Electrical power in milliwatts.
    pub power: Option<Measured<Power>>,

    /// Physical domain represented by `power`; provenance alone does not identify it.
    pub power_domain: PowerMeasurementDomain,

    /// Controller temperature in millicelsius.
    pub controller_temperature: Option<Measured<Temperature>>,

    /// Motor temperature in millicelsius.
    pub motor_temperature: Option<Measured<Temperature>>,

    /// Battery temperature in millicelsius.
    pub battery_temperature: Option<Measured<Temperature>>,

    /// PWM duty update; omitted fields preserve, invalid fields clear the snapshot.
    pub pwm: TelemetryFieldUpdate<Measured<DutyCycle>>,

    /// Total or trip distance in millimeters.
    pub distance: Option<Measured<Distance>>,

    /// Trip distance in millimeters when the protocol reports it separately.
    pub trip_distance: Option<Measured<Distance>>,

    /// Pitch in millidegrees.
    pub pitch: Option<Measured<Angle>>,

    /// Balance-loop target angle in millidegrees.
    pub balance_angle: Option<Measured<Angle>>,

    /// Roll in millidegrees.
    pub roll: Option<Measured<Angle>>,

    /// Footpad/sensor state for single-wheel boards (partial patch; channels are independent).
    pub footpad: Option<FootpadTelemetryPatch>,

    /// Battery level reported by the device.
    pub battery_level_reported: Option<Measured<BatteryLevel>>,

    /// Estimated battery update; invalidated estimates clear the previous value.
    pub battery_level_estimated: TelemetryFieldUpdate<Measured<BatteryLevel>>,
}

impl TelemetryDelta {
    /// Creates an empty telemetry delta at a timestamp.
    #[must_use]
    pub const fn empty(at_ms: MonotonicTimestamp) -> Self {
        Self {
            at_ms,
            speed: None,
            voltage: None,
            battery_current: None,
            charge_mode: None,
            operating_state: None,
            operating_mode: None,
            ebike_assist_level: None,
            ride_warning: None,
            vesc_fault: TelemetryFieldUpdate::Unchanged,
            refloat_warning: None,
            refloat_fault_code: TelemetryFieldUpdate::Unchanged,
            ride_stop_reason: None,
            motor_current: None,
            power: None,
            power_domain: PowerMeasurementDomain::Unknown,
            controller_temperature: None,
            motor_temperature: None,
            battery_temperature: None,
            pwm: TelemetryFieldUpdate::Unchanged,
            distance: None,
            trip_distance: None,
            pitch: None,
            balance_angle: None,
            roll: None,
            footpad: None,
            battery_level_reported: None,
            battery_level_estimated: TelemetryFieldUpdate::Unchanged,
        }
    }
}

/// Physical domain represented by a power measurement.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum PowerMeasurementDomain {
    /// The source does not establish which physical power quantity is measured.
    #[default]
    Unknown,
    /// Electrical power entering or leaving the battery pack.
    BatteryPack,
    /// Motor or phase electrical power.
    Motor,
    /// Rider power, such as power reported by a cycling sensor.
    Rider,
}

/// Semantically decoded footpad contact state.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FootpadContactState {
    /// Neither footpad contact is active.
    None,

    /// Only the left footpad contact is active.
    Left,

    /// Only the right footpad contact is active.
    Right,

    /// Both footpad contacts are active.
    Both,
}

/// One footpad ADC reading with an optional trusted normalization scale.
///
/// `milliunits` preserves the protocol-reported value (scaled by 1000). `scale_max_milliunits` is
/// the profile-validated full-scale used for normalization; when absent the reading is contact/
/// diagnostic only and must not be projected as force/weight/percent.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FootpadAdcReading {
    /// Protocol-specific ADC reading in source units, scaled by 1000.
    pub milliunits: i32,
    /// Trusted full-scale for normalization, in the same milliunits. `None` means untrusted/unknown.
    pub scale_max_milliunits: Option<u16>,
}

/// Decoded footpad contact observation (independent of ADC channel readings).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FootpadContactObservation {
    /// Protocol-specific footpad state bitfield/nibble.
    pub state: u8,
    /// Semantically decoded contact state when the protocol defines one.
    pub contact_state: Option<FootpadContactState>,
}

/// Partial footpad update carried by a telemetry delta.
///
/// Each field is independent: a packet may report contact only, one ADC channel, or any combination.
/// Absent fields must not clear or refresh other channels.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FootpadTelemetryPatch {
    /// Contact observation reported by this packet.
    pub contact: Option<FootpadContactObservation>,
    /// First (left) footpad ADC reading reported by this packet.
    pub adc1: Option<FootpadAdcReading>,
    /// Second (right) footpad ADC reading reported by this packet.
    pub adc2: Option<FootpadAdcReading>,
}

impl FootpadTelemetryPatch {
    /// Returns `true` when no field was reported.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.contact.is_none() && self.adc1.is_none() && self.adc2.is_none()
    }
}

/// Latest known merged footpad sensor state.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FootpadTelemetry {
    /// Protocol-specific footpad state bitfield/nibble.
    pub state: u8,

    /// Semantically decoded contact state when the protocol defines one.
    pub contact_state: Option<FootpadContactState>,

    /// First (left) footpad ADC reading in protocol units, scaled by 1000.
    pub adc1: Option<FootpadAdcReading>,

    /// Second (right) footpad ADC reading in protocol units, scaled by 1000.
    pub adc2: Option<FootpadAdcReading>,
}

/// Observation clocks added to a telemetry snapshot.
///
/// Timestamps are stored as raw 64-bit values with a shared presence mask. This keeps each
/// additional optional timestamp at eight bytes instead of the sixteen bytes used by
/// `Option<MonotonicTimestamp>` while preserving the full timestamp range, including zero. The
/// unused upper bits of the metadata word hold compact warning-source state so the hot snapshot
/// retains its existing size bound.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[doc(hidden)]
pub struct TelemetryObservationTimestamps {
    values: [MonotonicTimestamp; 10],
    metadata: u64,
}

const TELEMETRY_CLOCK_COUNT: u32 = 10;
const TELEMETRY_CLOCK_MASK: u64 = (1_u64 << TELEMETRY_CLOCK_COUNT) - 1;
const WARNING_STATE_SHIFT: u32 = 16;
const VESC_FAULT_CODE_SHIFT: u32 = 0;
const VESC_FAULT_WARNING_SHIFT: u32 = 9;
const REFLOAT_WARNING_SHIFT: u32 = 13;
const REFLOAT_FAULT_CODE_SHIFT: u32 = 17;
const REPORTED_WARNING_SHIFT: u32 = 26;
const WARNING_CODE_MASK: u64 = 0x0f;
const RAW_FAULT_CODE_MASK: u64 = 0x01ff;

#[derive(Clone, Copy)]
#[repr(u8)]
pub(crate) enum TelemetryObservationClock {
    Power,
    ControllerTemperature,
    MotorTemperature,
    BatteryTemperature,
    BatteryLevelReported,
    BatteryLevelEstimated,
    FootpadContact,
    FootpadAdc1,
    FootpadAdc2,
    EbikeAssistLevel,
}

impl TelemetryObservationTimestamps {
    const fn get(self, clock: TelemetryObservationClock) -> Option<MonotonicTimestamp> {
        let index = clock as usize;
        let bit = 1_u16 << index;
        if self.metadata & bit as u64 == 0 {
            None
        } else {
            Some(self.values[index])
        }
    }

    pub(crate) const fn set(
        &mut self,
        clock: TelemetryObservationClock,
        value: Option<MonotonicTimestamp>,
    ) {
        let index = clock as usize;
        let bit = 1_u64 << index;
        if let Some(value) = value {
            self.values[index] = value;
            self.metadata |= bit;
        } else {
            self.values[index] = MonotonicTimestamp::new(0);
            self.metadata &= !bit;
        }
    }

    const fn warning_source_bits(self, shift: u32, mask: u64) -> u64 {
        (self.metadata >> (WARNING_STATE_SHIFT + shift)) & mask
    }

    const fn set_warning_source_bits(&mut self, shift: u32, mask: u64, value: u64) {
        let bit_shift = WARNING_STATE_SHIFT + shift;
        let shifted_mask = mask << bit_shift;
        self.metadata = (self.metadata & !shifted_mask) | ((value & mask) << bit_shift);
    }

    const fn vesc_fault(self) -> Option<VescControllerFaultState> {
        let Some(raw_code) = decode_raw_fault_code(
            self.warning_source_bits(VESC_FAULT_CODE_SHIFT, RAW_FAULT_CODE_MASK),
        ) else {
            return None;
        };
        Some(VescControllerFaultState {
            raw_code,
            warning: decode_optional_warning(
                self.warning_source_bits(VESC_FAULT_WARNING_SHIFT, WARNING_CODE_MASK),
            ),
        })
    }

    const fn set_vesc_fault(&mut self, fault: Option<VescControllerFaultState>) {
        let (raw_code, warning) = match fault {
            Some(fault) => (
                fault.raw_code as u64 + 1,
                encode_optional_warning(fault.warning),
            ),
            None => (0, 0),
        };
        self.set_warning_source_bits(VESC_FAULT_CODE_SHIFT, RAW_FAULT_CODE_MASK, raw_code);
        self.set_warning_source_bits(VESC_FAULT_WARNING_SHIFT, WARNING_CODE_MASK, warning);
    }

    const fn refloat_warning(self) -> Option<RideWarning> {
        decode_optional_warning(self.warning_source_bits(REFLOAT_WARNING_SHIFT, WARNING_CODE_MASK))
    }

    const fn set_refloat_warning(&mut self, warning: Option<RideWarning>) {
        self.set_warning_source_bits(
            REFLOAT_WARNING_SHIFT,
            WARNING_CODE_MASK,
            encode_optional_warning(warning),
        );
    }

    const fn refloat_fault_code(self) -> Option<u8> {
        decode_raw_fault_code(
            self.warning_source_bits(REFLOAT_FAULT_CODE_SHIFT, RAW_FAULT_CODE_MASK),
        )
    }

    const fn set_refloat_fault_code(&mut self, code: Option<u8>) {
        let encoded_code = match code {
            Some(code) => code as u64 + 1,
            None => 0,
        };
        self.set_warning_source_bits(REFLOAT_FAULT_CODE_SHIFT, RAW_FAULT_CODE_MASK, encoded_code);
    }

    const fn reported_ride_warning(self) -> Option<RideWarning> {
        decode_optional_warning(self.warning_source_bits(REPORTED_WARNING_SHIFT, WARNING_CODE_MASK))
    }

    const fn set_reported_ride_warning(&mut self, warning: Option<RideWarning>) {
        self.set_warning_source_bits(
            REPORTED_WARNING_SHIFT,
            WARNING_CODE_MASK,
            encode_optional_warning(warning),
        );
    }

    const fn clear_warning_sources(&mut self) {
        self.metadata &= TELEMETRY_CLOCK_MASK;
    }
}

const fn decode_raw_fault_code(encoded_code: u64) -> Option<u8> {
    if encoded_code == 0 || encoded_code > (u8::MAX as u64 + 1) {
        None
    } else {
        #[allow(
            clippy::cast_possible_truncation,
            reason = "encoded_code is checked to lie within 1..=u8::MAX + 1"
        )]
        Some((encoded_code - 1) as u8)
    }
}

const fn encode_optional_warning(warning: Option<RideWarning>) -> u64 {
    match warning {
        None => 0,
        Some(warning) => (encode_ride_warning(warning) + 1) as u64,
    }
}

const fn decode_optional_warning(encoded: u64) -> Option<RideWarning> {
    if encoded == 0 {
        None
    } else {
        Some(decode_ride_warning(encoded - 1))
    }
}

const fn encode_ride_warning(warning: RideWarning) -> u8 {
    match warning {
        RideWarning::None => 0,
        RideWarning::LowVoltage => 1,
        RideWarning::HighVoltage => 2,
        RideWarning::MosfetTemperature => 3,
        RideWarning::MotorTemperature => 4,
        RideWarning::Current => 5,
        RideWarning::DutyPushback => 6,
        RideWarning::SpeedPushback => 7,
        RideWarning::TemperaturePushback => 8,
        RideWarning::Wheelslip => 9,
        RideWarning::Sensors => 10,
        RideWarning::LowBattery => 11,
        RideWarning::Error => 12,
        RideWarning::BmsConnection => 13,
        RideWarning::Unknown => 14,
    }
}

const fn decode_ride_warning(encoded: u64) -> RideWarning {
    match encoded {
        0 => RideWarning::None,
        1 => RideWarning::LowVoltage,
        2 => RideWarning::HighVoltage,
        3 => RideWarning::MosfetTemperature,
        4 => RideWarning::MotorTemperature,
        5 => RideWarning::Current,
        6 => RideWarning::DutyPushback,
        7 => RideWarning::SpeedPushback,
        8 => RideWarning::TemperaturePushback,
        9 => RideWarning::Wheelslip,
        10 => RideWarning::Sensors,
        11 => RideWarning::LowBattery,
        12 => RideWarning::Error,
        13 => RideWarning::BmsConnection,
        _ => RideWarning::Unknown,
    }
}

/// Aggregated latest-known telemetry snapshot.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct TelemetrySnapshot {
    /// Timestamp of the latest applied delta.
    pub at_ms: Option<MonotonicTimestamp>,

    /// Timestamp of the delta that last supplied speed, retained across unrelated deltas.
    pub speed_observed_at_ms: Option<MonotonicTimestamp>,

    /// Timestamp of the delta that last supplied voltage.
    pub voltage_observed_at_ms: Option<MonotonicTimestamp>,

    /// Timestamp of the delta that last supplied battery current.
    pub battery_current_observed_at_ms: Option<MonotonicTimestamp>,

    /// Timestamp of the delta that last supplied PWM duty, retained across non-PWM deltas.
    pub pwm_observed_at_ms: Option<MonotonicTimestamp>,

    /// Latest known speed in millimeters per second.
    pub speed: Option<Measured<Speed>>,

    /// Latest known input voltage in millivolts.
    pub voltage: Option<Measured<Voltage>>,

    /// Latest known battery/input current in milliamps.
    pub battery_current: Option<Measured<BatteryCurrent>>,

    /// Latest known device charging state.
    pub charge_mode: Option<Measured<ChargeMode>>,

    /// Latest known ride operating state.
    pub operating_state: Option<RideOperatingState>,

    /// Latest known controller operating mode.
    pub operating_mode: Option<RideOperatingMode>,

    /// Latest e-bike assist level reported by the active protocol.
    pub ebike_assist_level: Option<Measured<EbikeAssistLevel>>,

    /// Latest protocol-decoded ride warning.
    pub ride_warning: Option<RideWarning>,

    /// Latest reason the controller stopped balancing.
    pub ride_stop_reason: Option<RideStopReason>,

    /// Latest known motor/phase current in milliamps.
    pub motor_current: Option<Measured<PhaseCurrent>>,

    /// Latest known electrical power in milliwatts.
    pub power: Option<Measured<Power>>,

    /// Physical domain represented by `power`.
    pub power_domain: PowerMeasurementDomain,

    /// Compact timestamps for fields whose observation ages can differ from the latest delta.
    /// Private packed clocks kept public only so external `..Default::default()` struct updates
    /// remain source-compatible.
    #[doc(hidden)]
    pub observation_timestamps: TelemetryObservationTimestamps,

    /// Latest known controller temperature in millicelsius.
    pub controller_temperature: Option<Measured<Temperature>>,

    /// Latest known motor temperature in millicelsius.
    pub motor_temperature: Option<Measured<Temperature>>,

    /// Latest known battery temperature in millicelsius.
    pub battery_temperature: Option<Measured<Temperature>>,

    /// Latest known PWM duty in permille.
    pub pwm: Option<Measured<DutyCycle>>,

    /// Latest known total or trip distance in millimeters.
    pub distance: Option<Measured<Distance>>,

    /// Latest known trip distance in millimeters when the protocol reports it separately.
    pub trip_distance: Option<Measured<Distance>>,

    /// Latest known pitch in millidegrees.
    pub pitch: Option<Measured<Angle>>,

    /// Latest known balance-loop target angle in millidegrees.
    pub balance_angle: Option<Measured<Angle>>,

    /// Latest known roll in millidegrees.
    pub roll: Option<Measured<Angle>>,

    /// Latest known footpad/sensor state.
    pub footpad: Option<FootpadTelemetry>,

    /// Latest known battery level reported by the device.
    pub battery_level_reported: Option<Measured<BatteryLevel>>,

    /// Latest known battery level estimated by Cutout.
    pub battery_level_estimated: Option<Measured<BatteryLevel>>,
}

impl TelemetrySnapshot {
    /// Last standard VESC fault observation, including an explicit clear code.
    #[must_use]
    pub const fn vesc_fault_state(self) -> Option<VescControllerFaultState> {
        self.observation_timestamps.vesc_fault()
    }

    /// Last Refloat package warning observation, including an explicit clear.
    #[must_use]
    pub const fn refloat_warning_source(self) -> Option<RideWarning> {
        self.observation_timestamps.refloat_warning()
    }

    /// Last raw fault byte reported by a Refloat realtime or compact all-data reply.
    #[must_use]
    pub const fn refloat_fault_code(self) -> Option<u8> {
        self.observation_timestamps.refloat_fault_code()
    }

    /// Last warning from protocols without a dedicated source field.
    #[must_use]
    pub const fn reported_ride_warning_source(self) -> Option<RideWarning> {
        self.observation_timestamps.reported_ride_warning()
    }

    pub(crate) const fn set_vesc_fault_state(&mut self, fault: Option<VescControllerFaultState>) {
        self.observation_timestamps.set_vesc_fault(fault);
    }

    pub(crate) const fn set_refloat_warning_source(&mut self, warning: Option<RideWarning>) {
        self.observation_timestamps.set_refloat_warning(warning);
    }

    pub(crate) const fn set_refloat_fault_code(&mut self, code: Option<u8>) {
        self.observation_timestamps.set_refloat_fault_code(code);
    }

    pub(crate) const fn set_reported_ride_warning_source(&mut self, warning: Option<RideWarning>) {
        self.observation_timestamps
            .set_reported_ride_warning(warning);
    }

    /// Timestamp of the delta that last supplied electrical power.
    #[must_use]
    pub const fn power_observed_at_ms(self) -> Option<MonotonicTimestamp> {
        self.observation_timestamps
            .get(TelemetryObservationClock::Power)
    }

    /// Timestamp of the delta that last supplied controller temperature.
    #[must_use]
    pub const fn controller_temperature_observed_at_ms(self) -> Option<MonotonicTimestamp> {
        self.observation_timestamps
            .get(TelemetryObservationClock::ControllerTemperature)
    }

    /// Timestamp of the delta that last supplied motor temperature.
    #[must_use]
    pub const fn motor_temperature_observed_at_ms(self) -> Option<MonotonicTimestamp> {
        self.observation_timestamps
            .get(TelemetryObservationClock::MotorTemperature)
    }

    /// Timestamp of the delta that last supplied battery temperature.
    #[must_use]
    pub const fn battery_temperature_observed_at_ms(self) -> Option<MonotonicTimestamp> {
        self.observation_timestamps
            .get(TelemetryObservationClock::BatteryTemperature)
    }

    /// Timestamp of the delta that last supplied the reported battery level.
    #[must_use]
    pub const fn battery_level_reported_observed_at_ms(self) -> Option<MonotonicTimestamp> {
        self.observation_timestamps
            .get(TelemetryObservationClock::BatteryLevelReported)
    }

    /// Timestamp of the delta that last supplied the estimated battery level.
    #[must_use]
    pub const fn battery_level_estimated_observed_at_ms(self) -> Option<MonotonicTimestamp> {
        self.observation_timestamps
            .get(TelemetryObservationClock::BatteryLevelEstimated)
    }

    /// Timestamp of the delta that last supplied the e-bike assist level.
    #[must_use]
    pub const fn ebike_assist_level_observed_at_ms(self) -> Option<MonotonicTimestamp> {
        self.observation_timestamps
            .get(TelemetryObservationClock::EbikeAssistLevel)
    }

    /// Timestamp of the delta that last supplied a footpad contact observation.
    #[must_use]
    pub const fn footpad_contact_observed_at_ms(self) -> Option<MonotonicTimestamp> {
        self.observation_timestamps
            .get(TelemetryObservationClock::FootpadContact)
    }

    /// Timestamp of the delta that last supplied footpad ADC1.
    #[must_use]
    pub const fn footpad_adc1_observed_at_ms(self) -> Option<MonotonicTimestamp> {
        self.observation_timestamps
            .get(TelemetryObservationClock::FootpadAdc1)
    }

    /// Timestamp of the delta that last supplied footpad ADC2.
    #[must_use]
    pub const fn footpad_adc2_observed_at_ms(self) -> Option<MonotonicTimestamp> {
        self.observation_timestamps
            .get(TelemetryObservationClock::FootpadAdc2)
    }

    /// Clears the retained footpad reading and all footpad observation clocks.
    pub const fn clear_footpad(&mut self) {
        self.footpad = None;
        self.observation_timestamps
            .set(TelemetryObservationClock::FootpadContact, None);
        self.observation_timestamps
            .set(TelemetryObservationClock::FootpadAdc1, None);
        self.observation_timestamps
            .set(TelemetryObservationClock::FootpadAdc2, None);
    }

    /// Discards speed calculated from a configuration that no longer applies.
    /// Other values and their observation timestamps remain unchanged.
    pub fn invalidate_calculated_speed(&mut self) {
        if self
            .speed
            .is_some_and(|speed| speed.source == ValueSource::Calculated)
        {
            self.speed = None;
            self.speed_observed_at_ms = None;
        }
    }

    /// Applies a partial telemetry update, preserving fields absent from it.
    pub const fn apply_delta(&mut self, delta: TelemetryDelta) {
        self.at_ms = Some(delta.at_ms);
        self.apply_basic_delta(delta);
        self.apply_electrical_delta(delta);
        self.apply_motion_delta(delta);
        self.apply_battery_level_delta(delta);
    }

    /// Clears warning and stop evidence at a live connection boundary.
    pub(crate) const fn clear_live_ride_state(&mut self) {
        self.observation_timestamps.clear_warning_sources();
        self.ride_warning = None;
        self.ride_stop_reason = None;
    }

    const fn apply_basic_delta(&mut self, delta: TelemetryDelta) {
        if delta.speed.is_some() {
            self.speed = delta.speed;
            self.speed_observed_at_ms = Some(delta.at_ms);
        }
        if delta.voltage.is_some() {
            self.voltage = delta.voltage;
            self.voltage_observed_at_ms = Some(delta.at_ms);
        }
        if delta.battery_current.is_some() {
            self.battery_current = delta.battery_current;
            self.battery_current_observed_at_ms = Some(delta.at_ms);
        }
        if delta.charge_mode.is_some() {
            self.charge_mode = delta.charge_mode;
        }
        if delta.operating_state.is_some() {
            self.operating_state = delta.operating_state;
        }
        if delta.operating_mode.is_some() {
            self.operating_mode = delta.operating_mode;
        }
        if delta.ebike_assist_level.is_some() {
            self.ebike_assist_level = delta.ebike_assist_level;
            self.observation_timestamps.set(
                TelemetryObservationClock::EbikeAssistLevel,
                Some(delta.at_ms),
            );
        }
        let vesc_source_changed = match delta.vesc_fault {
            TelemetryFieldUpdate::Unchanged => false,
            TelemetryFieldUpdate::Set(_) | TelemetryFieldUpdate::Invalid => true,
        };
        let dedicated_source_changed = vesc_source_changed || delta.refloat_warning.is_some();
        let warning_sources_changed = delta.ride_warning.is_some() || dedicated_source_changed;
        if delta.ride_warning.is_some() {
            self.set_reported_ride_warning_source(delta.ride_warning);
        } else if dedicated_source_changed
            && self.vesc_fault_state().is_none()
            && self.refloat_warning_source().is_none()
            && self.reported_ride_warning_source().is_none()
        {
            // Old callers supplied only `ride_warning`. Preserve that generic source when a
            // dedicated protocol source is first introduced, before it takes precedence.
            self.set_reported_ride_warning_source(self.ride_warning);
        }
        match delta.vesc_fault {
            TelemetryFieldUpdate::Unchanged => {}
            TelemetryFieldUpdate::Set(value) => self.set_vesc_fault_state(Some(value)),
            TelemetryFieldUpdate::Invalid => self.set_vesc_fault_state(None),
        }
        if delta.refloat_warning.is_some() {
            self.set_refloat_warning_source(delta.refloat_warning);
        }
        match delta.refloat_fault_code {
            TelemetryFieldUpdate::Unchanged => {}
            TelemetryFieldUpdate::Set(raw_code) => self.set_refloat_fault_code(Some(raw_code)),
            TelemetryFieldUpdate::Invalid => self.set_refloat_fault_code(None),
        }
        if warning_sources_changed {
            self.resolve_ride_warning();
        }
        if delta.ride_stop_reason.is_some() {
            self.ride_stop_reason = delta.ride_stop_reason;
        }
        if delta.motor_current.is_some() {
            self.motor_current = delta.motor_current;
        }
    }

    const fn apply_electrical_delta(&mut self, delta: TelemetryDelta) {
        if delta.power.is_some() {
            self.power = delta.power;
            self.power_domain = delta.power_domain;
            self.observation_timestamps
                .set(TelemetryObservationClock::Power, Some(delta.at_ms));
        }
        if delta.controller_temperature.is_some() {
            self.controller_temperature = delta.controller_temperature;
            self.observation_timestamps.set(
                TelemetryObservationClock::ControllerTemperature,
                Some(delta.at_ms),
            );
        }
        if delta.motor_temperature.is_some() {
            self.motor_temperature = delta.motor_temperature;
            self.observation_timestamps.set(
                TelemetryObservationClock::MotorTemperature,
                Some(delta.at_ms),
            );
        }
        if delta.battery_temperature.is_some() {
            self.battery_temperature = delta.battery_temperature;
            self.observation_timestamps.set(
                TelemetryObservationClock::BatteryTemperature,
                Some(delta.at_ms),
            );
        }
        match delta.pwm {
            TelemetryFieldUpdate::Unchanged => {}
            TelemetryFieldUpdate::Set(value) => {
                self.pwm = Some(value);
                self.pwm_observed_at_ms = Some(delta.at_ms);
            }
            TelemetryFieldUpdate::Invalid => {
                self.pwm = None;
                self.pwm_observed_at_ms = None;
            }
        }
    }

    const fn apply_motion_delta(&mut self, delta: TelemetryDelta) {
        if delta.distance.is_some() {
            self.distance = delta.distance;
        }
        if delta.trip_distance.is_some() {
            self.trip_distance = delta.trip_distance;
        }
        if delta.pitch.is_some() {
            self.pitch = delta.pitch;
        }
        if delta.balance_angle.is_some() {
            self.balance_angle = delta.balance_angle;
        }
        if delta.roll.is_some() {
            self.roll = delta.roll;
        }
        if let Some(patch) = delta.footpad {
            let mut merged = match self.footpad {
                Some(footpad) => footpad,
                None => FootpadTelemetry {
                    state: 0,
                    contact_state: None,
                    adc1: None,
                    adc2: None,
                },
            };
            if let Some(contact) = patch.contact {
                merged.state = contact.state;
                merged.contact_state = contact.contact_state;
                self.observation_timestamps
                    .set(TelemetryObservationClock::FootpadContact, Some(delta.at_ms));
            }
            if let Some(adc1) = patch.adc1 {
                merged.adc1 = Some(adc1);
                self.observation_timestamps
                    .set(TelemetryObservationClock::FootpadAdc1, Some(delta.at_ms));
            }
            if let Some(adc2) = patch.adc2 {
                merged.adc2 = Some(adc2);
                self.observation_timestamps
                    .set(TelemetryObservationClock::FootpadAdc2, Some(delta.at_ms));
            }
            self.footpad = Some(merged);
        }
    }

    const fn apply_battery_level_delta(&mut self, delta: TelemetryDelta) {
        if delta.battery_level_reported.is_some() {
            self.battery_level_reported = delta.battery_level_reported;
            self.observation_timestamps.set(
                TelemetryObservationClock::BatteryLevelReported,
                Some(delta.at_ms),
            );
        }
        match delta.battery_level_estimated {
            TelemetryFieldUpdate::Unchanged => {}
            TelemetryFieldUpdate::Set(value) => {
                self.battery_level_estimated = Some(value);
                self.observation_timestamps.set(
                    TelemetryObservationClock::BatteryLevelEstimated,
                    Some(delta.at_ms),
                );
            }
            TelemetryFieldUpdate::Invalid => {
                self.battery_level_estimated = None;
                self.observation_timestamps
                    .set(TelemetryObservationClock::BatteryLevelEstimated, None);
            }
        }
    }

    /// Resolves independent warning sources once, with controller faults taking priority.
    /// A present VESC clear code has no active warning and therefore falls through to Refloat.
    const fn resolve_ride_warning(&mut self) {
        let vesc_fault = self.vesc_fault_state();
        let refloat_warning = self.refloat_warning_source();
        let reported_ride_warning = self.reported_ride_warning_source();
        let controller_warning = match vesc_fault {
            Some(fault) => fault.warning,
            None => None,
        };
        let package_warning = refloat_warning;
        let reported_warning = reported_ride_warning;

        if let Some(warning) = active_ride_warning(controller_warning) {
            self.ride_warning = Some(warning);
        } else if let Some(warning) = active_ride_warning(package_warning) {
            self.ride_warning = Some(warning);
        } else if let Some(warning) = active_ride_warning(reported_warning) {
            self.ride_warning = Some(warning);
        } else if vesc_fault.is_some()
            || refloat_warning.is_some()
            || reported_ride_warning.is_some()
        {
            self.ride_warning = Some(RideWarning::None);
        } else {
            self.ride_warning = None;
        }
    }
}

const fn active_ride_warning(warning: Option<RideWarning>) -> Option<RideWarning> {
    match warning {
        Some(RideWarning::None) | None => None,
        Some(warning) => Some(warning),
    }
}
