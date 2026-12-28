use arrayvec::{ArrayString, ArrayVec};
use cutout_core::{BatteryLevel, Capacity, Energy, SeriesCount, VescControllerId};
use cutout_core::{
    Distance, Duration, DutyCycle, ElectricCharge, ElectricEnergy, PeakCurrent, PhaseCurrent,
    PlaneAngle, Power, Quantity, ReportedBatteryCurrent, RotationalSpeed, Speed, TachometerReading,
    Temperature, Unit, Voltage,
};
use thiserror::Error;

use crate::{
    BatteryVoltageProfile, RefloatReadOnlyRequest, encode_refloat_request,
    wire_crc::crc16_xmodem as vesc_crc16,
};

/// Maximum VESC UART frame length supported by the read-only adapter.
pub const VESC_MAX_FRAME_LEN: usize = 1024;

/// Maximum firmware hash string length carried by the private VESC adapter.
pub const VESC_MAX_HASH_LEN: usize = 47;
const _: () = assert!(VESC_MAX_HASH_LEN < u8::MAX as usize);

/// Maximum replies returned from one VESC stream feed.
pub const VESC_MAX_STREAM_REPLIES: usize = 4;

const VESC_FRAME_START_SHORT: u8 = 2;
const VESC_FRAME_START_LONG: u8 = 3;
const VESC_FRAME_START_EXTENDED_24: u8 = 4;
const VESC_FRAME_END: u8 = 3;
const VESC_COMM_FW_VERSION: u8 = 0;
const VESC_COMM_GET_VALUES: u8 = 4;
const VESC_COMM_GET_STATS: u8 = 128;
const VESC_COMM_GET_MCCONF: u8 = 14;
const VESC_COMM_GET_VALUES_SELECTIVE: u8 = 50;
const VESC_COMM_GET_MCCONF_TEMP: u8 = 91;
const VESC_MCCONF_SIGNATURE_V7: u32 = 1_470_992_211;
const VESC_MCCONF_SETUP_OFFSET_V7: usize = 452;
const VESC_MCCONF_SIGNATURE_ADV200: u32 = 471_314_414;
const VESC_MCCONF_SETUP_OFFSET_ADV200: usize = 456;
#[cfg(test)]
const VESC_MCCONF_SIGNATURE: u32 = VESC_MCCONF_SIGNATURE_V7;
#[cfg(test)]
const VESC_MCCONF_SETUP_OFFSET: usize = VESC_MCCONF_SETUP_OFFSET_V7;
const VESC_MCCONF_TEMP_SETUP_OFFSET: usize = 40;
const SONY_VTC6_NOMINAL_MILLIVOLTS: u64 = 3_600;

/// Estimates nominal pack energy for a Sony/Murata VTC6 series pack.
///
/// The capacity is the total usable pack capacity, including parallel strings.
#[must_use]
pub fn sony_vtc6_nominal_pack_energy(
    capacity_milliamp_hours: u32,
    series_cells: u8,
) -> Option<Energy> {
    let watt_hours = u64::from(capacity_milliamp_hours)
        .checked_mul(u64::from(series_cells))?
        .checked_mul(SONY_VTC6_NOMINAL_MILLIVOLTS)?
        / 1_000_000;
    u32::try_from(watt_hours)
        .ok()
        .filter(|watt_hours| *watt_hours > 0)
        .map(Energy::from_watt_hours)
}

/// Parser-owned result for one VESC UART stream feed.
#[allow(
    clippy::large_enum_variant,
    reason = "reply batches stay inline to keep parser hot paths allocation-free"
)]
#[derive(Clone, Debug, PartialEq)]
pub enum VescReadOnlyStreamResult {
    /// The decoder accepted bytes but is still waiting for a complete reply.
    Buffered,

    /// The decoder completed one or more bounded read-only replies.
    Replies {
        /// Replies decoded before the bounded result filled.
        replies: ArrayVec<VescReadOnlyReply, VESC_MAX_STREAM_REPLIES>,
        /// Whether malformed framing or a malformed frame was skipped in this feed.
        malformed_frames: bool,
    },
}

#[cfg(test)]
impl VescReadOnlyStreamResult {
    #[must_use]
    fn into_replies(self) -> ArrayVec<VescReadOnlyReply, VESC_MAX_STREAM_REPLIES> {
        match self {
            Self::Buffered => ArrayVec::new(),
            Self::Replies { replies, .. } => replies,
        }
    }
}

/// Owned VESC selective values mask.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct VescValuesMask(u32);

bitflags::bitflags! {
    impl VescValuesMask: u32 {
        /// MOSFET/controller temperature.
        const TEMP_MOSFET = 1 << 0;
        /// Motor temperature.
        const TEMP_MOTOR = 1 << 1;
        /// Average motor current.
        const AVG_CURRENT_MOTOR = 1 << 2;
        /// Average input current.
        const AVG_CURRENT_INPUT = 1 << 3;
        /// Direct-axis current.
        const AVG_CURRENT_D = 1 << 4;
        /// Quadrature-axis current.
        const AVG_CURRENT_Q = 1 << 5;
        /// Motor duty cycle.
        const DUTY_CYCLE = 1 << 6;
        /// Electrical RPM.
        const RPM = 1 << 7;
        /// Input voltage.
        const VOLTAGE_IN = 1 << 8;
        /// Consumed amp-hours.
        const AMP_HOURS = 1 << 9;
        /// Regenerated amp-hours.
        const AMP_HOURS_CHARGED = 1 << 10;
        /// Consumed watt-hours.
        const WATT_HOURS = 1 << 11;
        /// Regenerated watt-hours.
        const WATT_HOURS_CHARGED = 1 << 12;
        /// Relative tachometer.
        const TACHOMETER = 1 << 13;
        /// Absolute tachometer.
        const TACHOMETER_ABS = 1 << 14;
        /// Fault code.
        const FAULT_CODE = 1 << 15;
        /// Motor control-loop position.
        const PID_POS = 1 << 16;
        /// Controller identifier.
        const CONTROLLER_ID = 1 << 17;
        /// Per-phase MOSFET temperatures.
        const TEMP_MOSFET_ALL = 1 << 18;
        /// Direct-axis voltage.
        const AVG_VOLTAGE_D = 1 << 19;
        /// Quadrature-axis voltage.
        const AVG_VOLTAGE_Q = 1 << 20;
        /// Controller status.
        const STATUS = 1 << 21;
    }
}

/// Owned VESC statistics mask.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct VescStatsMask(u16);

bitflags::bitflags! {
    impl VescStatsMask: u16 {
        /// Average speed.
        const SPEED_AVG = 1 << 0;
        /// Maximum speed.
        const SPEED_MAX = 1 << 1;
        /// Average power.
        const POWER_AVG = 1 << 2;
        /// Maximum power.
        const POWER_MAX = 1 << 3;
        /// Average current.
        const CURRENT_AVG = 1 << 4;
        /// Maximum current.
        const CURRENT_MAX = 1 << 5;
        /// Average MOSFET temperature.
        const TEMP_MOSFET_AVG = 1 << 6;
        /// Maximum MOSFET temperature.
        const TEMP_MOSFET_MAX = 1 << 7;
        /// Average motor temperature.
        const TEMP_MOTOR_AVG = 1 << 8;
        /// Maximum motor temperature.
        const TEMP_MOTOR_MAX = 1 << 9;
        /// Statistics accumulation time.
        const COUNT_TIME = 1 << 10;
    }
}

/// Read-only VESC request allowed through the private codec boundary.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VescReadOnlyRequest {
    /// Request firmware version metadata.
    FirmwareVersion,

    /// Request firmware build information.
    FirmwareInfo,

    /// Request ordinary values telemetry.
    Values,

    /// Request selected values telemetry.
    ValuesSelective(VescValuesMask),

    /// Request selected statistics.
    Stats(VescStatsMask),

    /// Request motor config facts used by VESC itself for pack and speed geometry.
    MotorConfig,

    /// Request the small motor setup config subset used for speed geometry.
    MotorSetupConfig,

    /// Request read-only data from the Refloat custom app package.
    Refloat(RefloatReadOnlyRequest),

    /// Forward a nested read-only request to a CAN controller.
    ForwardCan {
        /// Target VESC controller id on CAN.
        controller_id: VescControllerId,

        /// Nested read-only request.
        request: VescCanReadOnlyRequest,
    },
}

/// Nested read-only VESC request allowed inside CAN forwarding.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VescCanReadOnlyRequest {
    /// Request firmware version metadata.
    FirmwareVersion,

    /// Request firmware build information.
    FirmwareInfo,

    /// Request ordinary values telemetry.
    Values,

    /// Request selected values telemetry.
    ValuesSelective(VescValuesMask),

    /// Request selected statistics.
    Stats(VescStatsMask),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct VescFirmwareHash {
    /// Zero means omitted; reported lengths are stored as `length + 1`.
    reported_len_plus_one: u8,
    bytes: [u8; VESC_MAX_HASH_LEN],
}

impl VescFirmwareHash {
    fn from_option(value: Option<ArrayString<VESC_MAX_HASH_LEN>>) -> Self {
        let Some(value) = value else {
            return Self::default();
        };
        // The array capacity is compile-time bounded below `u8::MAX`; its valid length plus the
        // presence offset therefore always fits in this byte.
        #[allow(
            clippy::cast_possible_truncation,
            reason = "VESC_MAX_HASH_LEN is constrained by the compile-time assertion above."
        )]
        let reported_len_plus_one = (value.len() + 1) as u8;
        let mut bytes = [0; VESC_MAX_HASH_LEN];
        for (dest, source) in bytes.iter_mut().zip(value.as_bytes()) {
            *dest = *source;
        }
        Self {
            reported_len_plus_one,
            bytes,
        }
    }

    fn as_str(&self) -> Option<&str> {
        let length = usize::from(self.reported_len_plus_one.checked_sub(1)?);
        core::str::from_utf8(self.bytes.get(..length)?).ok()
    }

    const fn is_reported(self) -> bool {
        self.reported_len_plus_one != 0
    }
}

impl Default for VescFirmwareHash {
    fn default() -> Self {
        Self {
            reported_len_plus_one: 0,
            bytes: [0; VESC_MAX_HASH_LEN],
        }
    }
}

/// Firmware build metadata reported by a VESC reply.
///
/// A zero in the stored length-plus-one byte means omitted; one means explicitly empty. This
/// encoding retains both states with compact bounded storage.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct VescFirmwareBuildEvidence {
    /// Test-version number when this reply carries it.
    test_version_number: Option<u8>,
    commit_hash: VescFirmwareHash,
    user_commit_hash: VescFirmwareHash,
}

impl VescFirmwareBuildEvidence {
    /// Preserves which optional firmware-build fields were actually reported.
    #[must_use]
    pub fn new(
        test_version_number: Option<u8>,
        commit_hash: Option<ArrayString<VESC_MAX_HASH_LEN>>,
        user_commit_hash: Option<ArrayString<VESC_MAX_HASH_LEN>>,
    ) -> Self {
        Self {
            test_version_number,
            commit_hash: VescFirmwareHash::from_option(commit_hash),
            user_commit_hash: VescFirmwareHash::from_option(user_commit_hash),
        }
    }

    /// Returns the test-version number when present in the reply.
    #[must_use]
    pub const fn test_version_number(&self) -> Option<u8> {
        self.test_version_number
    }

    /// Returns the firmware commit hash, including an explicitly reported empty hash.
    #[must_use]
    pub fn commit_hash(&self) -> Option<&str> {
        self.commit_hash.as_str()
    }

    /// Returns the user firmware commit hash, including an explicitly reported empty hash.
    #[must_use]
    pub fn user_commit_hash(&self) -> Option<&str> {
        self.user_commit_hash.as_str()
    }

    pub(crate) fn conflicts_with(&self, incoming: &Self) -> bool {
        self.test_version_number
            .zip(incoming.test_version_number)
            .is_some_and(|(previous, next)| previous != next)
            || self
                .commit_hash()
                .zip(incoming.commit_hash())
                .is_some_and(|(previous, next)| previous != next)
            || self
                .user_commit_hash()
                .zip(incoming.user_commit_hash())
                .is_some_and(|(previous, next)| previous != next)
    }

    pub(crate) fn incorporate(&mut self, incoming: &Self) {
        if incoming.test_version_number.is_some() {
            self.test_version_number = incoming.test_version_number;
        }
        if incoming.commit_hash.is_reported() {
            self.commit_hash = incoming.commit_hash;
        }
        if incoming.user_commit_hash.is_reported() {
            self.user_commit_hash = incoming.user_commit_hash;
        }
    }
}

/// Owned VESC read-only reply.
#[derive(Clone, Debug, PartialEq)]
pub enum VescReadOnlyReply {
    /// A bounded package configuration response, retaining its package index.
    CustomConfig {
        /// Custom-configuration slot selected by the firmware.
        index: u8,
        /// Complete serialized configuration; its schema is validated separately.
        bytes: Vec<u8>,
    },
    /// Serialized application configuration, validated by the selected settings schema.
    AppConfig(Vec<u8>),
    /// Firmware acknowledged storing a Motor/App configuration; readback is still required.
    ConfigurationStored,
    /// The firmware dispatched a custom-config write; this is not package acceptance.
    CustomConfigDispatched,
    /// Firmware build information.
    FirmwareInfo {
        /// Major firmware version.
        major: u8,

        /// Minor firmware version.
        minor: u8,

        /// Build fields with their source-presence evidence preserved.
        build: VescFirmwareBuildEvidence,
    },

    /// Runtime values telemetry.
    Values(VescValuesTelemetry),

    /// Runtime statistics telemetry.
    Stats(VescStatsTelemetry),

    /// Motor config facts used for display calculations.
    MotorConfig(VescMotorConfig),
    /// A valid motor-configuration response whose firmware schema is not supported.
    UnsupportedMotorConfig {
        /// MCCONF signature advertised by the controller.
        signature: u32,
    },

    /// Motor setup config facts used for speed calculations.
    MotorSetupConfig(VescSpeedGeometry),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct DeciMilliAmpHour;

impl Unit for DeciMilliAmpHour {
    type Dimension = ElectricCharge;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct DeciMilliWattHour;

impl Unit for DeciMilliWattHour {
    type Dimension = ElectricEnergy;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct MicroDegree;

impl Unit for MicroDegree {
    type Dimension = PlaneAngle;
}

/// Cumulative charge transferred through a VESC.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TransferredCharge(Quantity<ElectricCharge, DeciMilliAmpHour, i32>);

impl TransferredCharge {
    /// Creates transferred charge from tenths of a milliamp-hour.
    #[must_use]
    pub const fn from_deci_milliamp_hours(value: i32) -> Self {
        Self(Quantity::new(value))
    }

    /// Returns transferred charge in microamp-hours.
    #[must_use]
    pub fn as_microamp_hours(self) -> i64 {
        i64::from(self.0.get()) * 100
    }

    const fn from_vesc_counter(value: i32) -> Self {
        Self::from_deci_milliamp_hours(value)
    }
}

/// Cumulative energy transferred through a VESC.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TransferredEnergy(Quantity<ElectricEnergy, DeciMilliWattHour, i32>);

impl TransferredEnergy {
    /// Creates transferred energy from tenths of a milliwatt-hour.
    #[must_use]
    pub const fn from_deci_milliwatt_hours(value: i32) -> Self {
        Self(Quantity::new(value))
    }

    /// Returns transferred energy in microwatt-hours.
    #[must_use]
    pub fn as_microwatt_hours(self) -> i64 {
        i64::from(self.0.get()) * 100
    }

    const fn from_vesc_counter(value: i32) -> Self {
        Self::from_deci_milliwatt_hours(value)
    }
}

/// VESC motor control-loop position, stored in microdegrees.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MotorPosition(Quantity<PlaneAngle, MicroDegree, i32>);

impl MotorPosition {
    /// Creates a motor position from microdegrees.
    #[must_use]
    pub const fn from_microdegrees(value: i32) -> Self {
        Self(Quantity::new(value))
    }

    /// Returns the motor position in microdegrees.
    #[must_use]
    pub const fn as_microdegrees(self) -> i32 {
        self.0.get()
    }
}

/// Controller status byte returned by VESC values replies.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct VescStatus(u8);

impl VescStatus {
    /// Creates a controller status from its wire value.
    #[must_use]
    pub const fn new(value: u8) -> Self {
        Self(value)
    }

    /// Returns the controller status wire value.
    #[must_use]
    pub const fn as_u8(self) -> u8 {
        self.0
    }
}

/// Owned semantic values returned by VESC `COMM_GET_VALUES` commands.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct VescValuesTelemetry {
    /// Consumed charge counter.
    pub consumed_charge: TransferredCharge,

    /// Regenerated charge counter.
    pub regenerated_charge: TransferredCharge,

    /// Consumed energy counter.
    pub consumed_energy: TransferredEnergy,

    /// Regenerated energy counter.
    pub regenerated_energy: TransferredEnergy,

    /// MOSFET/controller temperature.
    pub controller_temperature: Temperature,

    /// Motor temperature.
    pub motor_temperature: Temperature,

    /// Average motor current.
    pub motor_current: PhaseCurrent,

    /// Average battery/input current.
    pub input_current: ReportedBatteryCurrent,

    /// Direct-axis motor current.
    pub direct_axis_current: PhaseCurrent,

    /// Quadrature-axis motor current.
    pub quadrature_axis_current: PhaseCurrent,

    /// Electrical RPM.
    pub rpm: RotationalSpeed,

    /// Input voltage.
    pub voltage: Voltage,

    /// Relative tachometer.
    pub tachometer: TachometerReading,

    /// Absolute tachometer count.
    pub tachometer_absolute: TachometerReading,

    /// Motor control-loop position.
    pub motor_position: MotorPosition,

    /// First phase MOSFET temperature.
    pub mosfet_temperature_1: Temperature,

    /// Second phase MOSFET temperature.
    pub mosfet_temperature_2: Temperature,

    /// Third phase MOSFET temperature.
    pub mosfet_temperature_3: Temperature,

    /// Direct-axis voltage.
    pub direct_axis_voltage: Voltage,

    /// Quadrature-axis voltage.
    pub quadrature_axis_voltage: Voltage,

    /// Fields present in this full or selective reply.
    pub present_fields: VescValuesMask,

    /// Motor duty cycle.
    pub duty_cycle: DutyCycle,

    /// Current VESC fault code.
    pub fault_code: VescFaultCode,

    /// Controller identifier.
    pub controller_id: VescControllerId,

    /// Controller status byte.
    pub status: VescStatus,
}

impl Default for VescValuesTelemetry {
    fn default() -> Self {
        Self {
            consumed_charge: TransferredCharge::from_deci_milliamp_hours(0),
            regenerated_charge: TransferredCharge::from_deci_milliamp_hours(0),
            consumed_energy: TransferredEnergy::from_deci_milliwatt_hours(0),
            regenerated_energy: TransferredEnergy::from_deci_milliwatt_hours(0),
            controller_temperature: Temperature::from_millicelsius(0),
            motor_temperature: Temperature::from_millicelsius(0),
            motor_current: PhaseCurrent::from_milliamps(0),
            input_current: ReportedBatteryCurrent::from_milliamps(0),
            direct_axis_current: PhaseCurrent::from_milliamps(0),
            quadrature_axis_current: PhaseCurrent::from_milliamps(0),
            rpm: RotationalSpeed::from_erpm(0),
            voltage: Voltage::from_millivolts(0),
            tachometer: TachometerReading::from_counts(0),
            tachometer_absolute: TachometerReading::from_counts(0),
            motor_position: MotorPosition::from_microdegrees(0),
            mosfet_temperature_1: Temperature::from_millicelsius(0),
            mosfet_temperature_2: Temperature::from_millicelsius(0),
            mosfet_temperature_3: Temperature::from_millicelsius(0),
            direct_axis_voltage: Voltage::from_millivolts(0),
            quadrature_axis_voltage: Voltage::from_millivolts(0),
            present_fields: VescValuesMask::empty(),
            duty_cycle: DutyCycle::from_permille(0),
            fault_code: VescFaultCode::None,
            controller_id: VescControllerId::new(0),
            status: VescStatus::new(0),
        }
    }
}

/// Motor pole-pair count used to convert VESC eRPM to mechanical RPM.
pub use cutout_core::{GearRatioDenominator, MotorPolePairs, VescSpeedGeometry};

/// Owned VESC statistics telemetry subset.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct VescStatsTelemetry {
    /// Statistics fields present in this reply.
    pub present_fields: VescStatsMask,
    /// Average speed.
    pub speed_avg: Speed,

    /// Maximum speed.
    pub speed_max: Speed,

    /// Average power.
    pub power_avg: Power,

    /// Maximum power.
    pub power_max: Power,

    /// Average motor current reported by the controller.
    pub current_avg: PhaseCurrent,

    /// Peak current.
    pub peak_current: PeakCurrent,

    /// Average MOSFET temperature, when requested.
    pub mosfet_temperature_avg: Temperature,
    /// Maximum MOSFET temperature, when requested.
    pub mosfet_temperature_max: Temperature,
    /// Average motor temperature, when requested.
    pub motor_temperature_avg: Temperature,
    /// Maximum motor temperature, when requested.
    pub motor_temperature_max: Temperature,

    /// Statistics accumulation time.
    pub count_time: Duration,
}

impl Default for VescStatsTelemetry {
    fn default() -> Self {
        Self {
            present_fields: VescStatsMask::empty(),
            speed_avg: Speed::from_millimetres_per_second(0),
            speed_max: Speed::from_millimetres_per_second(0),
            power_avg: Power::from_watts_f32(0.0),
            power_max: Power::from_watts_f32(0.0),
            current_avg: PhaseCurrent::from_milliamps(0),
            peak_current: PeakCurrent::from_milliamps(0),
            mosfet_temperature_avg: Temperature::from_millicelsius(0),
            mosfet_temperature_max: Temperature::from_millicelsius(0),
            motor_temperature_avg: Temperature::from_millicelsius(0),
            motor_temperature_max: Temperature::from_millicelsius(0),
            count_time: Duration::from_milliseconds(0),
        }
    }
}

/// VESC motor config facts needed by read-only display code.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VescMotorConfig {
    /// Checked speed geometry, when the VESC setup values can represent it.
    pub speed_geometry: Option<VescSpeedGeometry>,

    /// VESC battery type used for voltage-derived pack level.
    pub battery_type: VescBatteryType,

    /// Battery series cell count from VESC setup config.
    pub battery_cells: SeriesCount,

    /// Configured battery capacity from VESC setup config, when positive and representable.
    pub battery_capacity: Option<Capacity>,

    /// Configured tire diameter from VESC setup config in micrometres.
    pub wheel_diameter_micrometres: Option<u32>,

    /// Configured motor pole count, even if another geometry field is invalid.
    pub motor_poles: Option<u8>,

    /// Configured gear ratio in thousandths, when valid and representable.
    pub gear_ratio_milli: Option<u32>,

    // Retain the complete wire image for preserving, schema-checked settings writes.
    pub(crate) serialized: Vec<u8>,
}

/// Copyable read-only VESC motor configuration facts for a verified connection.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct VescMotorConfiguration {
    /// Battery chemistry selected in VESC motor setup.
    pub battery_type: VescBatteryType,
    /// Positive series-cell count selected in VESC motor setup.
    pub series_cells: Option<SeriesCount>,
    /// Positive configured battery capacity in milliamp-hours.
    pub configured_capacity: Option<Capacity>,
    /// Nominal pack voltage derived from the configured chemistry's VESC voltage range.
    pub nominal_pack_voltage: Option<Voltage>,
    /// Rated pack energy derived from nominal voltage and configured capacity.
    pub rated_pack_energy: Option<Energy>,
    /// Configured tire diameter in micrometres, independent of other geometry fields.
    pub wheel_diameter_micrometres: Option<u32>,
    /// Configured motor pole count when present.
    pub motor_poles: Option<u8>,
    /// Configured gear ratio in thousandths when valid.
    pub gear_ratio_milli: Option<u32>,
    /// Validated speed geometry when all required setup values are usable.
    pub speed_geometry: Option<cutout_core::VescSpeedGeometry>,
}

impl VescMotorConfig {
    /// Returns the validated pack and drivetrain facts suitable for live display.
    #[must_use]
    pub fn configuration(&self) -> VescMotorConfiguration {
        let series_cells = (self.battery_cells.get() > 0).then_some(self.battery_cells);
        let nominal_cell_mv = match self.battery_type {
            // Nominal values match the averages used by VESC firmware.
            VescBatteryType::LiIon => Some(3_700_u32),
            VescBatteryType::LiIron => Some(3_200_u32),
            VescBatteryType::LeadAcid => Some(2_230_u32),
            VescBatteryType::Other(_) => None,
        };
        let nominal_pack_voltage = nominal_cell_mv
            .zip(series_cells)
            .and_then(|(cell_mv, series)| {
                i32::try_from(cell_mv.checked_mul(u32::from(series.get()))?).ok()
            })
            .map(Voltage::from_millivolts);
        let rated_pack_energy = nominal_pack_voltage
            .zip(self.battery_capacity)
            .and_then(|(voltage, capacity)| {
                let voltage_mv = u32::try_from(voltage.as_millivolts()).ok()?;
                let microwatt_hours =
                    u64::from(voltage_mv).checked_mul(u64::from(capacity.as_milliamp_hours()))?;
                let rounded_wh = microwatt_hours.checked_add(500_000)? / 1_000_000;
                u32::try_from(rounded_wh).ok()
            })
            .filter(|watt_hours| *watt_hours > 0)
            .map(Energy::from_watt_hours);
        VescMotorConfiguration {
            battery_type: self.battery_type,
            series_cells,
            configured_capacity: self.battery_capacity,
            nominal_pack_voltage,
            rated_pack_energy,
            wheel_diameter_micrometres: self.wheel_diameter_micrometres,
            motor_poles: self.motor_poles,
            gear_ratio_milli: self.gear_ratio_milli,
            speed_geometry: self.speed_geometry,
        }
    }
}

impl VescMotorConfiguration {
    /// Stable battery-configuration identity based on verified chemistry, series and Ah facts.
    #[must_use]
    pub fn battery_configuration_key(&self) -> Option<String> {
        let chemistry = match self.battery_type {
            VescBatteryType::LiIon => "li-ion",
            VescBatteryType::LiIron => "lifepo4",
            VescBatteryType::LeadAcid => "lead-acid",
            VescBatteryType::Other(_) => return None,
        };
        let series = self.series_cells.filter(|series| series.get() > 0)?;
        let capacity = self
            .configured_capacity
            .filter(|capacity| capacity.as_milliamp_hours() > 0)?;
        Some(format!(
            "vesc:{chemistry}:{}s:{}mah",
            series.get(),
            capacity.as_milliamp_hours()
        ))
    }

    /// Whether voltage telemetry is plausible for these configured battery facts.
    #[must_use]
    pub fn voltage_is_plausible(self, pack_voltage: Voltage) -> bool {
        let Some(series_cells) = self.series_cells else {
            return true;
        };
        let full_cell_mv = match self.battery_type {
            VescBatteryType::LiIon => 4_200_i32,
            VescBatteryType::LiIron => 3_600_i32,
            VescBatteryType::LeadAcid => 2_360_i32,
            VescBatteryType::Other(_) => return true,
        };
        vesc_voltage_below_full_charge(pack_voltage, full_cell_mv, series_cells)
    }
}

/// VESC battery type from motor setup config.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VescBatteryType {
    /// Li-ion 3.0-4.2 V pack type.
    LiIon,

    /// `LiFePO4` / lithium iron 2.6-3.6 V pack type.
    LiIron,

    /// Lead-acid 2.1-2.36 V cell model.
    LeadAcid,

    /// A battery type not modeled by libcutout yet.
    Other(u8),
}

/// Verified VESC board facts used to calculate display telemetry.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct VescBoardProfile {
    /// Motor pole pairs used to convert electrical RPM to mechanical RPM.
    pub motor_pole_pairs: MotorPolePairs,

    /// Mechanical gear reduction denominator.
    pub gear_ratio_denominator: GearRatioDenominator,

    /// Wheel circumference.
    pub wheel_circumference: Distance,

    /// Optional voltage curve used to estimate battery level.
    pub battery_profile: Option<VescBatteryProfile>,

    /// Optional usable pack capacity, including its original evidence.
    pub charge_profile: Option<cutout_core::ChargeProfile>,

    /// Pack energy supplied by a configuration specific to this board.
    pub configured_pack_energy: Option<cutout_core::Energy>,

    /// True when this profile should calculate speed from eRPM.
    pub calculates_speed: bool,

    /// True when VESC input-current telemetry is a trustworthy battery-current reading.
    pub reports_battery_current: bool,
}

/// VESC battery voltage curve and pack layout.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct VescBatteryProfile {
    /// Single-cell voltage curve.
    pub curve: VescBatteryCurve,

    /// Series cell count in the pack.
    pub series_cells: SeriesCount,
}

/// Battery curve used for VESC voltage-derived level estimates.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VescBatteryCurve {
    /// Explicit known cell voltage profile.
    CellProfile(&'static BatteryVoltageProfile),

    /// VESC firmware Li-ion curve.
    VescLiIon,

    /// Linear per-cell voltage range.
    Linear {
        /// Empty per-cell voltage in millivolts.
        empty_cell_mv: i32,

        /// Full per-cell voltage in millivolts.
        full_cell_mv: i32,
    },
}

impl VescBoardProfile {
    /// Creates a pack-only profile whose physical speed remains unavailable.
    #[must_use]
    pub const fn without_geometry() -> Self {
        Self::new(
            MotorPolePairs::new(0),
            GearRatioDenominator::new(0),
            Distance::from_millimetres(0),
        )
        .without_calculated_speed()
    }

    /// Creates a board profile from explicit geometry.
    #[must_use]
    pub const fn new(
        motor_pole_pairs: MotorPolePairs,
        gear_ratio_denominator: GearRatioDenominator,
        wheel_circumference: Distance,
    ) -> Self {
        Self {
            motor_pole_pairs,
            gear_ratio_denominator,
            wheel_circumference,
            battery_profile: None,
            charge_profile: None,
            configured_pack_energy: None,
            calculates_speed: true,
            reports_battery_current: false,
        }
    }

    /// Adds a voltage curve used to estimate battery percent from pack voltage.
    #[must_use]
    pub const fn with_battery_profile(
        mut self,
        voltage_profile: &'static BatteryVoltageProfile,
        series_cells: SeriesCount,
    ) -> Self {
        self.battery_profile = Some(VescBatteryProfile {
            curve: VescBatteryCurve::CellProfile(voltage_profile),
            series_cells,
        });
        self
    }

    /// Adds a VESC motor-config battery type and series count.
    #[must_use]
    pub const fn with_vesc_battery_type(
        mut self,
        battery_type: VescBatteryType,
        series_cells: SeriesCount,
    ) -> Self {
        self.battery_profile = match battery_type.curve() {
            Some(curve) => Some(VescBatteryProfile {
                curve,
                series_cells,
            }),
            None => None,
        };
        self
    }

    /// Disables eRPM speed calculation when only non-geometry facts are known.
    #[must_use]
    pub const fn without_calculated_speed(mut self) -> Self {
        self.calculates_speed = false;
        self
    }

    /// Marks VESC input-current telemetry as a displayable battery-current reading.
    #[must_use]
    pub const fn with_reported_battery_current(mut self) -> Self {
        self.reports_battery_current = true;
        self
    }

    /// Replaces local speed geometry without inventing pack or charge facts.
    #[must_use]
    pub const fn with_speed_geometry(mut self, geometry: VescSpeedGeometry) -> Self {
        self.motor_pole_pairs = geometry.motor_pole_pairs;
        self.gear_ratio_denominator = geometry.gear_ratio_denominator;
        self.wheel_circumference = geometry.wheel_circumference;
        self.calculates_speed = true;
        self
    }

    /// Returns the checked geometry used by this profile's calculated speed.
    pub(crate) fn speed_geometry(self) -> Option<VescSpeedGeometry> {
        self.calculates_speed
            .then(|| {
                VescSpeedGeometry::new(
                    self.motor_pole_pairs,
                    self.gear_ratio_denominator,
                    self.wheel_circumference,
                )
            })
            .flatten()
    }

    /// Creates a profile from VESC speed geometry.
    #[must_use]
    pub const fn from_speed_geometry(geometry: VescSpeedGeometry) -> Self {
        Self::new(
            geometry.motor_pole_pairs,
            geometry.gear_ratio_denominator,
            geometry.wheel_circumference,
        )
    }

    /// Creates a profile from VESC motor config and a known cell voltage curve.
    #[must_use]
    pub fn from_motor_config(config: &VescMotorConfig) -> Self {
        let profile = match config.speed_geometry {
            Some(geometry) => Self::from_speed_geometry(geometry),
            None => Self::without_geometry(),
        };
        let mut profile = profile.with_vesc_battery_type(config.battery_type, config.battery_cells);
        profile.configured_pack_energy = config.configuration().rated_pack_energy;
        profile
    }

    /// Calculates signed road speed from eRPM.
    #[must_use]
    pub fn speed_from_erpm(self, erpm: RotationalSpeed) -> Option<Speed> {
        let geometry = self.speed_geometry()?;
        let denominator = i128::from(geometry.motor_pole_pairs.get())
            * i128::from(geometry.gear_ratio_denominator.as_milli())
            * 60;
        let numerator = i128::from(erpm.as_erpm())
            * i128::from(geometry.wheel_circumference.as_millimetres())
            * 1_000;
        // Nearest millimetre per second, with ties rounded away from zero.
        let rounded = if numerator >= 0 {
            (numerator + denominator / 2) / denominator
        } else {
            (numerator - denominator / 2) / denominator
        };
        i32::try_from(rounded)
            .ok()
            .map(Speed::from_millimetres_per_second)
    }

    /// Estimates battery level from pack voltage when a voltage curve is known.
    #[must_use]
    pub fn battery_level_from_voltage(self, voltage: Voltage) -> Option<BatteryLevel> {
        self.battery_profile
            .filter(|profile| profile.series_cells.get() > 0)
            .map(|profile| profile.estimate_level_from_pack_voltage(voltage))
    }
}

impl VescBatteryProfile {
    /// Whether voltage telemetry is plausible below the profile's full-charge ceiling.
    #[must_use]
    pub fn voltage_is_plausible(self, pack_voltage: Voltage) -> bool {
        let full_cell_mv = match self.curve {
            VescBatteryCurve::CellProfile(profile) => profile
                .points
                .last()
                .map(|point| point.cell_voltage.as_microvolts() / 1_000),
            VescBatteryCurve::VescLiIon => Some(4_200),
            VescBatteryCurve::Linear { full_cell_mv, .. } => Some(full_cell_mv),
        };
        let Some(full_cell_mv) = full_cell_mv else {
            return true;
        };
        vesc_voltage_below_full_charge(pack_voltage, full_cell_mv, self.series_cells)
    }

    #[must_use]
    fn estimate_level_from_pack_voltage(self, voltage: Voltage) -> BatteryLevel {
        match self.curve {
            VescBatteryCurve::CellProfile(profile) => {
                profile.estimate_level_from_pack_voltage(voltage, self.series_cells)
            }
            VescBatteryCurve::VescLiIon => {
                vesc_liion_level(voltage.as_cell_voltage(self.series_cells))
            }
            VescBatteryCurve::Linear {
                empty_cell_mv,
                full_cell_mv,
            } => linear_cell_voltage_level(
                voltage.as_cell_voltage(self.series_cells),
                empty_cell_mv,
                full_cell_mv,
            ),
        }
    }
}

fn vesc_voltage_below_full_charge(
    pack_voltage: Voltage,
    full_cell_mv: i32,
    series_cells: SeriesCount,
) -> bool {
    let maximum_pack_mv = full_cell_mv.saturating_mul(i32::from(series_cells.get()));
    let tolerated_maximum_mv = maximum_pack_mv
        .saturating_add(maximum_pack_mv / 100)
        .saturating_add(500);
    pack_voltage.as_millivolts() <= tolerated_maximum_mv
}

impl VescBatteryType {
    #[must_use]
    const fn from_raw(value: u8) -> Self {
        match value {
            0 => Self::LiIon,
            1 => Self::LiIron,
            2 => Self::LeadAcid,
            other => Self::Other(other),
        }
    }

    #[must_use]
    const fn curve(self) -> Option<VescBatteryCurve> {
        match self {
            Self::LiIon => Some(VescBatteryCurve::VescLiIon),
            Self::LiIron => Some(VescBatteryCurve::Linear {
                empty_cell_mv: 2_600,
                full_cell_mv: 3_600,
            }),
            Self::LeadAcid => Some(VescBatteryCurve::Linear {
                empty_cell_mv: 2_100,
                full_cell_mv: 2_360,
            }),
            Self::Other(_) => None,
        }
    }
}

fn vesc_liion_level(cell_voltage: cutout_core::CellVoltage) -> BatteryLevel {
    let norm = ((f64::from(cell_voltage.as_microvolts()) / 1_000.0) - 3_200.0) / 1_000.0;
    let norm = norm.clamp(0.0, 1.0);
    let v2 = norm * norm;
    let v3 = v2 * norm;
    let v4 = v3 * norm;
    let v5 = v4 * norm;
    let capacity =
        -2.979_767 * v5 + 5.487_81 * v4 - 3.501_286 * v3 + 1.675_683 * v2 + 0.317_147 * norm;
    let percent = rounded_percent(capacity.clamp(0.0, 1.0));
    BatteryLevel::from_percent(percent)
}

fn rounded_percent(ratio: f64) -> u8 {
    let scaled = ratio.clamp(0.0, 1.0) * 100.0;
    (0_u8..=100)
        .find(|percent| scaled < f64::from(*percent) + 0.5)
        .unwrap_or(100)
}

fn linear_cell_voltage_level(
    cell_voltage: cutout_core::CellVoltage,
    empty_cell_mv: i32,
    full_cell_mv: i32,
) -> BatteryLevel {
    let cell_mv = cell_voltage.as_microvolts() / 1_000;
    if full_cell_mv <= empty_cell_mv {
        return BatteryLevel::from_percent(0);
    }
    BatteryLevel::from_percent_i32(
        (cell_mv - empty_cell_mv).clamp(0, full_cell_mv - empty_cell_mv) * 100
            / (full_cell_mv - empty_cell_mv),
    )
}

/// VESC fault code subset.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum VescFaultCode {
    /// No fault.
    #[default]
    None,

    /// Absolute over-current fault.
    AbsOverCurrent,

    /// A fault not yet modeled by libcutout.
    Other(u8),
}

impl VescFaultCode {
    /// Decodes a VESC fault-code wire value without discarding unknown codes.
    #[must_use]
    pub const fn from_raw(value: u8) -> Self {
        match value {
            0 => Self::None,
            4 => Self::AbsOverCurrent,
            other => Self::Other(other),
        }
    }

    /// Returns the original VESC fault-code wire value.
    #[must_use]
    pub const fn as_raw(self) -> u8 {
        match self {
            Self::None => 0,
            Self::AbsOverCurrent => 4,
            Self::Other(value) => value,
        }
    }
}

/// Error returned by the private VESC codec adapter.
#[derive(Clone, Copy, Debug, Error, Eq, PartialEq)]
pub enum VescCodecError {
    /// Encoded frame exceeded the bounded output buffer.
    #[error("encoded VESC frame exceeded bounded output")]
    EncodedFrameTooLong,

    /// VESC dependency failed to encode the request.
    #[error("VESC request encoding failed")]
    EncodeFailed,

    /// VESC dependency failed to decode the reply.
    #[error("VESC reply decoding failed")]
    DecodeFailed,

    /// Reply was for a command not exposed by the read-only adapter.
    #[error("unsupported VESC reply")]
    UnsupportedReply,

    /// Extended 24-bit length VESC frame (`04 L:u24BE`) is refused cleanly.
    #[error("unsupported extended 24-bit VESC frame")]
    UnsupportedExtendedFrame,
}

/// Controller hardware identity fields preserved from `COMM_FW_VERSION` (`0x00`).
///
/// Preserves controller-level strings (for example `EBMX_X9000`) and 12-byte STM32
/// UUIDs without inferring a physical `VehicleKind` or OEM vehicle model.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VescHardwareIdentity {
    /// Major firmware version byte.
    pub major: u8,
    /// Minor firmware version byte.
    pub minor: u8,
    /// NUL-terminated hardware name string, when present and valid ASCII/UTF-8.
    pub hardware_name: Option<ArrayString<32>>,
    /// 12-byte controller UUID following the hardware name, when present.
    pub uuid: Option<[u8; 12]>,
    /// Optional pairing-done flag byte.
    pub pairing_done: Option<u8>,
    /// Optional test version number byte.
    pub test_version_number: Option<u8>,
}

/// Extracts `VescHardwareIdentity` from a complete validated `COMM_FW_VERSION` (`0x00`) frame.
#[must_use]
pub fn decode_fw_version_hardware_identity(frame: &[u8]) -> Option<VescHardwareIdentity> {
    let (payload_start, payload_len, _total_len) = frame_parts(frame).ok()??;
    let payload = frame.get(payload_start..payload_start.checked_add(payload_len)?)?;
    if payload.first().copied() != Some(VESC_COMM_FW_VERSION) || payload.len() < 3 {
        return None;
    }
    let major = *payload.get(1)?;
    let minor = *payload.get(2)?;
    let rest = payload.get(3..)?;
    let nul_pos = rest.iter().position(|&b| b == 0)?;
    let name_bytes = rest.get(..nul_pos)?;
    let hardware_name = core::str::from_utf8(name_bytes)
        .ok()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(bounded_hardware_name);
    let after_name = rest.get(nul_pos.checked_add(1)?..)?;
    let uuid: Option<[u8; 12]> = after_name.get(..12).and_then(|s| s.try_into().ok());
    let pairing_done = after_name.get(12).copied();
    let test_version_number = after_name.get(13).copied();
    Some(VescHardwareIdentity {
        major,
        minor,
        hardware_name,
        uuid,
        pairing_done,
        test_version_number,
    })
}

fn bounded_hardware_name(value: &str) -> ArrayString<32> {
    let mut out = ArrayString::new();
    for ch in value.chars() {
        if out.try_push(ch).is_err() {
            break;
        }
    }
    out
}

/// Private VESC codec adapter with libcutout-owned public types.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct VescReadOnlyCodec;

impl VescReadOnlyCodec {
    /// Encodes a read-only VESC request into the provided bounded output.
    ///
    /// # Errors
    ///
    /// Returns [`VescCodecError`] if encoding fails or the encoded frame does
    /// not fit in `output`.
    pub fn encode_request(
        request: VescReadOnlyRequest,
        output: &mut ArrayVec<u8, VESC_MAX_FRAME_LEN>,
    ) -> Result<(), VescCodecError> {
        let mut frame = [0; VESC_MAX_FRAME_LEN];
        let len = encode_request_frame(request, &mut frame)?;
        let encoded = frame
            .get(..len)
            .ok_or(VescCodecError::EncodedFrameTooLong)?;
        output
            .try_extend_from_slice(encoded)
            .map_err(|_err| VescCodecError::EncodedFrameTooLong)
    }

    /// Decodes a read-only VESC reply.
    ///
    /// # Errors
    ///
    /// Returns [`VescCodecError`] if the frame is invalid or the decoded reply
    /// is outside the read-only adapter surface.
    pub fn decode_reply(bytes: &[u8]) -> Result<VescReadOnlyReply, VescCodecError> {
        if let Some(reply) = decode_typed_reply(bytes)? {
            return Ok(reply);
        }
        let (_consumed, reply) =
            vesc::decode(bytes).map_err(|_err| VescCodecError::DecodeFailed)?;
        map_command_reply(reply)
    }
}

const MAX_TRACKED_OVERSIZED_EXTENDED_LEN: usize = VESC_MAX_FRAME_LEN * 8;

/// Bounded streaming VESC decoder with libcutout-owned output types.
#[derive(Clone, Debug)]
pub struct VescReadOnlyStreamDecoder {
    buffer: [u8; VESC_MAX_FRAME_LEN],
    read_position: usize,
    write_position: usize,
    last_hardware_identity: Option<VescHardwareIdentity>,
    discard_oversized_remaining: usize,
}

impl Default for VescReadOnlyStreamDecoder {
    fn default() -> Self {
        Self::new()
    }
}

impl VescReadOnlyStreamDecoder {
    /// Creates an empty VESC stream decoder.
    #[must_use]
    pub fn new() -> Self {
        Self {
            buffer: [0; VESC_MAX_FRAME_LEN],
            read_position: 0,
            write_position: 0,
            last_hardware_identity: None,
            discard_oversized_remaining: 0,
        }
    }

    /// Returns the most recently observed controller hardware identity from `COMM_FW_VERSION`.
    #[must_use]
    pub const fn last_hardware_identity(&self) -> Option<&VescHardwareIdentity> {
        self.last_hardware_identity.as_ref()
    }

    pub(crate) fn buffered_bytes(&self) -> &[u8] {
        self.buffer
            .get(self.read_position..self.write_position)
            .unwrap_or_default()
    }

    /// Remaining bytes of a split UART frame, excluding any following application frame.
    pub(crate) fn pending_frame_bytes(&self) -> Option<usize> {
        let buffered = self.buffered_bytes();
        uart_frame_len(buffered)?
            .checked_sub(buffered.len())
            .filter(|n| *n > 0)
    }

    /// Feeds bytes into the stream decoder and returns a typed parser result.
    ///
    /// # Errors
    ///
    /// Returns [`VescCodecError`] if the private decoder rejects the input,
    /// produces an unsupported reply, or yields more replies than the bounded
    /// result can hold.
    pub fn feed_result(
        &mut self,
        bytes: &[u8],
    ) -> Result<VescReadOnlyStreamResult, VescCodecError> {
        let mut replies = ArrayVec::new();
        let mut saw_invalid_frame = false;
        let mut offset = 0_usize;

        if self.discard_oversized_remaining > 0 {
            let skipped = bytes.len().min(self.discard_oversized_remaining);
            self.discard_oversized_remaining -= skipped;
            offset += skipped;
            saw_invalid_frame = true;
        }

        let mut skip_before = 0_usize;
        self.drain_buffered_frames(
            &mut replies,
            &mut saw_invalid_frame,
            bytes.get(offset..).unwrap_or(&[]),
            &mut skip_before,
        )?;
        offset += skip_before;

        while offset < bytes.len() {
            self.compact();
            let free = self.buffer.len().saturating_sub(self.write_position);
            if free == 0 {
                return Err(VescCodecError::DecodeFailed);
            }
            let take = bytes.len().saturating_sub(offset).min(free);
            let end = offset + take;
            let write_end = self
                .write_position
                .checked_add(take)
                .ok_or(VescCodecError::DecodeFailed)?;
            let slice = bytes.get(offset..end).ok_or(VescCodecError::DecodeFailed)?;
            self.buffer
                .get_mut(self.write_position..write_end)
                .ok_or(VescCodecError::DecodeFailed)?
                .copy_from_slice(slice);
            self.write_position = write_end;
            offset = end;

            if replies.is_full() {
                continue;
            }

            let mut skip_after = 0_usize;
            self.drain_buffered_frames(
                &mut replies,
                &mut saw_invalid_frame,
                bytes.get(offset..).unwrap_or(&[]),
                &mut skip_after,
            )?;
            offset += skip_after;
        }
        if replies.is_empty() && saw_invalid_frame {
            return Err(VescCodecError::DecodeFailed);
        }
        Ok(if replies.is_empty() {
            VescReadOnlyStreamResult::Buffered
        } else {
            VescReadOnlyStreamResult::Replies {
                replies,
                malformed_frames: saw_invalid_frame,
            }
        })
    }

    fn drain_buffered_frames(
        &mut self,
        replies: &mut ArrayVec<VescReadOnlyReply, VESC_MAX_STREAM_REPLIES>,
        saw_invalid_frame: &mut bool,
        unpulled_bytes: &[u8],
        consumed_unpulled: &mut usize,
    ) -> Result<(), VescCodecError> {
        while self.read_position < self.write_position {
            let frame = self
                .buffer
                .get(self.read_position..self.write_position)
                .ok_or(VescCodecError::DecodeFailed)?;
            match frame_parts(frame) {
                Ok(Some((_payload_start, _payload_len, len))) => {
                    let frame = frame.get(..len).ok_or(VescCodecError::DecodeFailed)?;
                    if replies.is_full() {
                        break;
                    }
                    if let Some(hw) = decode_fw_version_hardware_identity(frame) {
                        self.last_hardware_identity = Some(hw);
                    }
                    match decode_frame(frame) {
                        Ok(reply) => {
                            replies
                                .try_push(reply)
                                .map_err(|_reply| VescCodecError::DecodeFailed)?;
                            self.read_position += len;
                        }
                        Err(_error) => {
                            *saw_invalid_frame = true;
                            // `frame_parts` already validated the complete frame, including
                            // its terminator and CRC, so consume this invalid payload before
                            // scanning for the next frame boundary.
                            self.read_position += len;
                        }
                    }
                }
                Ok(None) => break,
                Err(VescCodecError::UnsupportedExtendedFrame) => {
                    *saw_invalid_frame = true;
                    let (discarded_len, extra_discard) = extended_frame_discard_plan(frame);
                    self.read_position += discarded_len;
                    if extra_discard > 0 {
                        self.discard_oversized_remaining = extra_discard;
                        let skip_tail = unpulled_bytes
                            .len()
                            .saturating_sub(*consumed_unpulled)
                            .min(self.discard_oversized_remaining);
                        self.discard_oversized_remaining -= skip_tail;
                        *consumed_unpulled += skip_tail;
                    }
                }
                Err(_error) => {
                    *saw_invalid_frame = true;
                    let discarded_len = recoverable_frame_len(frame).unwrap_or(1);
                    self.read_position += discarded_len;
                }
            }
        }
        Ok(())
    }

    fn compact(&mut self) {
        if self.read_position == 0 {
            return;
        }
        self.buffer
            .copy_within(self.read_position..self.write_position, 0);
        self.write_position -= self.read_position;
        self.read_position = 0;
    }
}

fn map_command_reply(reply: vesc::CommandReply) -> Result<VescReadOnlyReply, VescCodecError> {
    match reply {
        vesc::CommandReply::FwInfo(info) => Ok(VescReadOnlyReply::FirmwareInfo {
            major: info.major,
            minor: info.minor,
            build: VescFirmwareBuildEvidence::new(
                Some(info.test_version_number),
                info.commit_hash().map(bounded_string),
                info.user_commit_hash().map(bounded_string),
            ),
        }),
        vesc::CommandReply::GetStats(stats) => Ok(VescReadOnlyReply::Stats(stats.into())),
        vesc::CommandReply::FwVersion(info) => Ok(VescReadOnlyReply::FirmwareInfo {
            major: info.major,
            minor: info.minor,
            build: VescFirmwareBuildEvidence::new(Some(info.test_version_number), None, None),
        }),
        vesc::CommandReply::GetValues(_)
        | vesc::CommandReply::GetValuesSelective(_)
        | vesc::CommandReply::GetValuesSetupSelective(_)
        | vesc::CommandReply::ResetStats => Err(VescCodecError::UnsupportedReply),
    }
}

fn encode_request_frame(
    request: VescReadOnlyRequest,
    frame: &mut [u8; VESC_MAX_FRAME_LEN],
) -> Result<usize, VescCodecError> {
    match request {
        VescReadOnlyRequest::FirmwareVersion => vesc::encode(vesc::Command::FwVersion, frame),
        VescReadOnlyRequest::FirmwareInfo => vesc::encode(vesc::Command::FwInfo, frame),
        VescReadOnlyRequest::Values => vesc::encode(vesc::Command::GetValues, frame),
        VescReadOnlyRequest::ValuesSelective(mask) => vesc::encode(
            vesc::Command::GetValuesSelective(vesc_values_mask(mask)),
            frame,
        ),
        VescReadOnlyRequest::Stats(mask) => {
            vesc::encode(vesc::Command::GetStats(vesc_stats_mask(mask)), frame)
        }
        VescReadOnlyRequest::MotorConfig => {
            return Ok(encode_raw_command(VESC_COMM_GET_MCCONF, frame));
        }
        VescReadOnlyRequest::MotorSetupConfig => {
            return Ok(encode_raw_command(VESC_COMM_GET_MCCONF_TEMP, frame));
        }
        VescReadOnlyRequest::Refloat(request) => {
            let mut output = ArrayVec::new();
            encode_refloat_request(request, &mut output)
                .map_err(|_err| VescCodecError::EncodeFailed)?;
            let len = output.len();
            frame
                .get_mut(..len)
                .ok_or(VescCodecError::EncodedFrameTooLong)?
                .copy_from_slice(output.as_slice());
            return Ok(len);
        }
        VescReadOnlyRequest::ForwardCan {
            controller_id,
            request,
        } => {
            let nested = command_for_can_request(request);
            vesc::encode(
                vesc::Command::ForwardCan(controller_id.get(), &nested),
                frame,
            )
        }
    }
    .map_err(|_err| VescCodecError::EncodeFailed)
}

/// Encodes positive local motor current or brake magnitude; release is zero current.
pub(crate) fn encode_phone_drive_current(
    action: Option<cutout_core::PhoneDriveAction>,
    milliamps: u32,
) -> Option<cutout_core::WritePayload> {
    let current = i32::try_from(milliamps).ok()?;
    let command = match action {
        Some(cutout_core::PhoneDriveAction::Brake) => 7,
        Some(cutout_core::PhoneDriveAction::Throttle) | None => 6,
    };
    let mut frame = [2, 5, command, 0, 0, 0, 0, 0, 0, 3];
    frame[3..7].copy_from_slice(&current.to_be_bytes());
    let checksum = vesc_crc16(&frame[2..7]);
    frame[7..9].copy_from_slice(&checksum.to_be_bytes());
    cutout_core::WritePayload::try_from_slice(&frame).ok()
}

fn encode_raw_command(command_id: u8, frame: &mut [u8; VESC_MAX_FRAME_LEN]) -> usize {
    frame[0] = VESC_FRAME_START_SHORT;
    frame[1] = 1;
    frame[2] = command_id;
    let checksum = vesc_crc16(&frame[2..3]);
    frame[3..5].copy_from_slice(&checksum.to_be_bytes());
    frame[5] = VESC_FRAME_END;
    6
}

/// Frames only the bounded private settings payload selected by the protocol owner.
pub(crate) fn encode_settings_payload(payload: &[u8]) -> Option<cutout_core::WritePayload> {
    if payload.is_empty() || payload.len() > cutout_core::MAX_TRANSPORT_WRITE_LEN.saturating_sub(7)
    {
        return None;
    }
    let mut frame = ArrayVec::<u8, VESC_MAX_FRAME_LEN>::new();
    if let Ok(length) = u8::try_from(payload.len()) {
        frame.try_extend_from_slice(&[2, length]).ok()?;
    } else {
        let length = u16::try_from(payload.len()).ok()?;
        frame.try_push(3).ok()?;
        frame.try_extend_from_slice(&length.to_be_bytes()).ok()?;
    }
    frame.try_extend_from_slice(payload).ok()?;
    frame
        .try_extend_from_slice(&vesc_crc16(payload).to_be_bytes())
        .ok()?;
    frame.try_push(3).ok()?;
    cutout_core::WritePayload::try_from_slice(&frame).ok()
}

fn decode_frame(frame: &[u8]) -> Result<VescReadOnlyReply, VescCodecError> {
    if let Some(reply) = decode_typed_reply(frame)? {
        return Ok(reply);
    }
    let (_consumed, reply) = vesc::decode(frame).map_err(|_err| VescCodecError::DecodeFailed)?;
    map_command_reply(reply)
}

fn decode_typed_reply(frame: &[u8]) -> Result<Option<VescReadOnlyReply>, VescCodecError> {
    let Some((payload_start, payload_len, _frame_len)) = frame_parts(frame)? else {
        return Ok(None);
    };
    let payload = frame
        .get(payload_start..payload_start + payload_len)
        .ok_or(VescCodecError::DecodeFailed)?;
    let Some((&command_id, body)) = payload.split_first() else {
        return Err(VescCodecError::DecodeFailed);
    };
    match command_id {
        VESC_COMM_FW_VERSION => {
            let Some(hw) = decode_fw_version_hardware_identity(frame) else {
                return Ok(None);
            };
            Ok(Some(VescReadOnlyReply::FirmwareInfo {
                major: hw.major,
                minor: hw.minor,
                build: VescFirmwareBuildEvidence::new(hw.test_version_number, None, None),
            }))
        }
        93 => {
            let (&index, bytes) = body.split_first().ok_or(VescCodecError::DecodeFailed)?;
            if bytes.len() > VESC_MAX_FRAME_LEN - 4 {
                return Err(VescCodecError::DecodeFailed);
            }
            Ok(Some(VescReadOnlyReply::CustomConfig {
                index,
                bytes: bytes.to_vec(),
            }))
        }
        17 => Ok(Some(VescReadOnlyReply::AppConfig(body.to_vec()))),
        13 | 16 if body.is_empty() => Ok(Some(VescReadOnlyReply::ConfigurationStored)),
        95 if body.is_empty() => Ok(Some(VescReadOnlyReply::CustomConfigDispatched)),
        VESC_COMM_GET_VALUES => decode_values(body, full_values_mask(body.len())?)
            .map(|values| Some(VescReadOnlyReply::Values(values))),
        VESC_COMM_GET_STATS => {
            decode_stats(body).map(|stats| Some(VescReadOnlyReply::Stats(stats)))
        }
        VESC_COMM_GET_MCCONF => {
            let signature = body
                .get(..4)
                .and_then(|bytes| bytes.try_into().ok())
                .map(u32::from_be_bytes)
                .ok_or(VescCodecError::DecodeFailed)?;
            if signature != VESC_MCCONF_SIGNATURE_V7 && signature != VESC_MCCONF_SIGNATURE_ADV200 {
                return Ok(Some(VescReadOnlyReply::UnsupportedMotorConfig {
                    signature,
                }));
            }
            decode_motor_config(body).map(|config| Some(VescReadOnlyReply::MotorConfig(config)))
        }
        VESC_COMM_GET_VALUES_SELECTIVE => {
            decode_selective_values(body).map(|values| Some(VescReadOnlyReply::Values(values)))
        }
        VESC_COMM_GET_MCCONF_TEMP => decode_speed_geometry(body)
            .map(|geometry| Some(VescReadOnlyReply::MotorSetupConfig(geometry))),
        _ => Ok(None),
    }
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "VESC temperature fields are rounded into the bounded telemetry integer type."
)]
fn decode_stats(body: &[u8]) -> Result<VescStatsTelemetry, VescCodecError> {
    let mut reader = VescValuesReader::new(body);
    let raw_mask = reader.read_u32()?;
    let present_fields = VescStatsMask::from_bits(
        u16::try_from(raw_mask).map_err(|_| VescCodecError::DecodeFailed)?,
    )
    .ok_or(VescCodecError::DecodeFailed)?;
    let mut stats = VescStatsTelemetry {
        present_fields,
        ..VescStatsTelemetry::default()
    };
    if present_fields.contains(VescStatsMask::SPEED_AVG) {
        stats.speed_avg = Speed::from_metres_per_second(reader.read_f32()?);
    }
    if present_fields.contains(VescStatsMask::SPEED_MAX) {
        stats.speed_max = Speed::from_metres_per_second(reader.read_f32()?);
    }
    if present_fields.contains(VescStatsMask::POWER_AVG) {
        stats.power_avg = Power::from_watts_f32(reader.read_f32()?);
    }
    if present_fields.contains(VescStatsMask::POWER_MAX) {
        stats.power_max = Power::from_watts_f32(reader.read_f32()?);
    }
    if present_fields.contains(VescStatsMask::CURRENT_AVG) {
        stats.current_avg = PhaseCurrent::from_amps_f32(reader.read_f32()?);
    }
    if present_fields.contains(VescStatsMask::CURRENT_MAX) {
        stats.peak_current = PeakCurrent::from_amps_f32(reader.read_f32()?);
    }
    if present_fields.contains(VescStatsMask::TEMP_MOSFET_AVG) {
        stats.mosfet_temperature_avg =
            Temperature::from_millicelsius((reader.read_f32()? * 1_000.0).round() as i32);
    }
    if present_fields.contains(VescStatsMask::TEMP_MOSFET_MAX) {
        stats.mosfet_temperature_max =
            Temperature::from_millicelsius((reader.read_f32()? * 1_000.0).round() as i32);
    }
    if present_fields.contains(VescStatsMask::TEMP_MOTOR_AVG) {
        stats.motor_temperature_avg =
            Temperature::from_millicelsius((reader.read_f32()? * 1_000.0).round() as i32);
    }
    if present_fields.contains(VescStatsMask::TEMP_MOTOR_MAX) {
        stats.motor_temperature_max =
            Temperature::from_millicelsius((reader.read_f32()? * 1_000.0).round() as i32);
    }
    if present_fields.contains(VescStatsMask::COUNT_TIME) {
        stats.count_time = Duration::from_seconds_f32(reader.read_f32()?);
    }
    if !reader.remaining().is_empty() {
        return Err(VescCodecError::DecodeFailed);
    }
    Ok(stats)
}

struct VescValuesReader<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> VescValuesReader<'a> {
    const fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, offset: 0 }
    }

    fn read<const N: usize>(&mut self) -> Result<[u8; N], VescCodecError> {
        let end = self
            .offset
            .checked_add(N)
            .ok_or(VescCodecError::DecodeFailed)?;
        let value = self
            .bytes
            .get(self.offset..end)
            .and_then(|bytes| bytes.try_into().ok())
            .ok_or(VescCodecError::DecodeFailed)?;
        self.offset = end;
        Ok(value)
    }

    fn read_u8(&mut self) -> Result<u8, VescCodecError> {
        self.read().map(|[value]| value)
    }

    fn read_i16(&mut self) -> Result<i16, VescCodecError> {
        self.read().map(i16::from_be_bytes)
    }

    fn read_i32(&mut self) -> Result<i32, VescCodecError> {
        self.read().map(i32::from_be_bytes)
    }

    fn read_u32(&mut self) -> Result<u32, VescCodecError> {
        self.read().map(u32::from_be_bytes)
    }

    fn read_f32(&mut self) -> Result<f32, VescCodecError> {
        let value = self.read_u32().map(f32::from_bits)?;
        value
            .is_finite()
            .then_some(value)
            .ok_or(VescCodecError::DecodeFailed)
    }

    fn remaining(&self) -> &'a [u8] {
        self.bytes.get(self.offset..).unwrap_or_default()
    }
}

fn full_values_mask(body_len: usize) -> Result<VescValuesMask, VescCodecError> {
    let field_count = match body_len {
        53 => 16,
        57 => 17,
        58 => 18,
        64 => 19,
        72 => 21,
        73 => 22,
        _ => return Err(VescCodecError::DecodeFailed),
    };

    Ok(VescValuesMask::from_bits_retain((1_u32 << field_count) - 1))
}

fn decode_selective_values(body: &[u8]) -> Result<VescValuesTelemetry, VescCodecError> {
    let mut reader = VescValuesReader::new(body);
    let present_fields =
        VescValuesMask::from_bits(reader.read_u32()?).ok_or(VescCodecError::DecodeFailed)?;
    decode_values(reader.remaining(), present_fields)
}

fn decode_values(
    body: &[u8],
    present_fields: VescValuesMask,
) -> Result<VescValuesTelemetry, VescCodecError> {
    let mut reader = VescValuesReader::new(body);
    let mut values = VescValuesTelemetry {
        present_fields,
        ..VescValuesTelemetry::default()
    };

    if present_fields.contains(VescValuesMask::TEMP_MOSFET) {
        values.controller_temperature = temperature_from_deci_celsius(reader.read_i16()?);
    }
    if present_fields.contains(VescValuesMask::TEMP_MOTOR) {
        values.motor_temperature = temperature_from_deci_celsius(reader.read_i16()?);
    }
    if present_fields.contains(VescValuesMask::AVG_CURRENT_MOTOR) {
        values.motor_current = phase_current_from_centi_amps(reader.read_i32()?)?;
    }
    if present_fields.contains(VescValuesMask::AVG_CURRENT_INPUT) {
        values.input_current = battery_current_from_centi_amps(reader.read_i32()?)?;
    }
    if present_fields.contains(VescValuesMask::AVG_CURRENT_D) {
        values.direct_axis_current = phase_current_from_centi_amps(reader.read_i32()?)?;
    }
    if present_fields.contains(VescValuesMask::AVG_CURRENT_Q) {
        values.quadrature_axis_current = phase_current_from_centi_amps(reader.read_i32()?)?;
    }
    if present_fields.contains(VescValuesMask::DUTY_CYCLE) {
        values.duty_cycle = DutyCycle::from_permille(reader.read_i16()?);
    }
    if present_fields.contains(VescValuesMask::RPM) {
        values.rpm = RotationalSpeed::from_erpm(reader.read_i32()?);
    }
    if present_fields.contains(VescValuesMask::VOLTAGE_IN) {
        values.voltage = voltage_from_deci_volts(reader.read_i16()?);
    }
    if present_fields.contains(VescValuesMask::AMP_HOURS) {
        values.consumed_charge = TransferredCharge::from_vesc_counter(reader.read_i32()?);
    }
    if present_fields.contains(VescValuesMask::AMP_HOURS_CHARGED) {
        values.regenerated_charge = TransferredCharge::from_vesc_counter(reader.read_i32()?);
    }
    if present_fields.contains(VescValuesMask::WATT_HOURS) {
        values.consumed_energy = TransferredEnergy::from_vesc_counter(reader.read_i32()?);
    }
    if present_fields.contains(VescValuesMask::WATT_HOURS_CHARGED) {
        values.regenerated_energy = TransferredEnergy::from_vesc_counter(reader.read_i32()?);
    }
    if present_fields.contains(VescValuesMask::TACHOMETER) {
        values.tachometer = TachometerReading::from_counts(reader.read_i32()?);
    }
    if present_fields.contains(VescValuesMask::TACHOMETER_ABS) {
        values.tachometer_absolute = TachometerReading::from_counts(reader.read_i32()?);
    }
    if present_fields.contains(VescValuesMask::FAULT_CODE) {
        values.fault_code = VescFaultCode::from_raw(reader.read_u8()?);
    }
    if present_fields.contains(VescValuesMask::PID_POS) {
        values.motor_position = MotorPosition::from_microdegrees(reader.read_i32()?);
    }
    if present_fields.contains(VescValuesMask::CONTROLLER_ID) {
        values.controller_id = VescControllerId::new(reader.read_u8()?);
    }
    if present_fields.contains(VescValuesMask::TEMP_MOSFET_ALL) {
        values.mosfet_temperature_1 = temperature_from_deci_celsius(reader.read_i16()?);
        values.mosfet_temperature_2 = temperature_from_deci_celsius(reader.read_i16()?);
        values.mosfet_temperature_3 = temperature_from_deci_celsius(reader.read_i16()?);
    }
    if present_fields.contains(VescValuesMask::AVG_VOLTAGE_D) {
        values.direct_axis_voltage = Voltage::from_millivolts(reader.read_i32()?);
    }
    if present_fields.contains(VescValuesMask::AVG_VOLTAGE_Q) {
        values.quadrature_axis_voltage = Voltage::from_millivolts(reader.read_i32()?);
    }
    if present_fields.contains(VescValuesMask::STATUS) {
        values.status = VescStatus::new(reader.read_u8()?);
    }

    if !reader.remaining().is_empty() {
        return Err(VescCodecError::DecodeFailed);
    }

    Ok(values)
}

fn temperature_from_deci_celsius(value: i16) -> Temperature {
    Temperature::from_millicelsius(i32::from(value) * 100)
}

fn phase_current_from_centi_amps(value: i32) -> Result<PhaseCurrent, VescCodecError> {
    value
        .checked_mul(10)
        .map(PhaseCurrent::from_milliamps)
        .ok_or(VescCodecError::DecodeFailed)
}

fn battery_current_from_centi_amps(value: i32) -> Result<ReportedBatteryCurrent, VescCodecError> {
    value
        .checked_mul(10)
        .map(ReportedBatteryCurrent::from_milliamps)
        .ok_or(VescCodecError::DecodeFailed)
}

fn voltage_from_deci_volts(value: i16) -> Voltage {
    Voltage::from_millivolts(i32::from(value) * 100)
}

fn extended_frame_discard_plan(bytes: &[u8]) -> (usize, usize) {
    if bytes.first().copied() != Some(VESC_FRAME_START_EXTENDED_24) {
        return (1, 0);
    }
    let Some(len_slice) = bytes.get(1..4) else {
        return (bytes.len(), 0);
    };
    let Ok(len_bytes): Result<[u8; 3], _> = len_slice.try_into() else {
        return (bytes.len(), 0);
    };
    let payload_len = usize::try_from(u32::from_be_bytes([
        0,
        len_bytes[0],
        len_bytes[1],
        len_bytes[2],
    ]))
    .ok();
    let Some(total_len) = payload_len.and_then(|len| 4_usize.checked_add(len)?.checked_add(3))
    else {
        return (bytes.len(), 0);
    };
    if total_len > VESC_MAX_FRAME_LEN {
        let extra = if total_len <= MAX_TRACKED_OVERSIZED_EXTENDED_LEN {
            total_len.saturating_sub(bytes.len())
        } else {
            // Bound recovery for absurd/corrupt 24-bit length headers.
            0
        };
        return (bytes.len(), extra);
    }
    if bytes.len() >= total_len && bytes.get(total_len - 1) == Some(&VESC_FRAME_END) {
        (total_len, 0)
    } else {
        (1, 0)
    }
}

pub(crate) fn uart_frame_len(bytes: &[u8]) -> Option<usize> {
    let (header_len, payload_len): (usize, usize) = match bytes.first().copied()? {
        VESC_FRAME_START_SHORT => (2, usize::from(*bytes.get(1)?)),
        VESC_FRAME_START_LONG => {
            let length = bytes.get(1..3)?.try_into().ok()?;
            (3, usize::from(u16::from_be_bytes(length)))
        }
        _ => return None,
    };
    header_len.checked_add(payload_len)?.checked_add(3)
}

fn recoverable_frame_len(bytes: &[u8]) -> Option<usize> {
    if bytes.first() == Some(&VESC_FRAME_START_EXTENDED_24) {
        return Some(extended_frame_discard_plan(bytes).0);
    }
    let total_len = uart_frame_len(bytes)?;
    (total_len <= VESC_MAX_FRAME_LEN
        && bytes.len() >= total_len
        && bytes.get(total_len - 1) == Some(&VESC_FRAME_END))
    .then_some(total_len)
}

fn frame_parts(bytes: &[u8]) -> Result<Option<(usize, usize, usize)>, VescCodecError> {
    let Some(&start) = bytes.first() else {
        return Ok(None);
    };
    let (payload_start, payload_len): (usize, usize) = match start {
        VESC_FRAME_START_SHORT => {
            let Some(&len) = bytes.get(1) else {
                return Ok(None);
            };
            (2, usize::from(len))
        }
        VESC_FRAME_START_LONG => {
            let Some(len_bytes) = bytes.get(1..3) else {
                return Ok(None);
            };
            let len = len_bytes
                .try_into()
                .map(u16::from_be_bytes)
                .map_err(|_| VescCodecError::DecodeFailed)?;
            (3, usize::from(len))
        }
        VESC_FRAME_START_EXTENDED_24 => {
            // Wait for 3-byte 24-bit length header, then refuse cleanly as unsupported
            // without falling into the 16-bit decoder or allocating from the 24-bit value.
            if bytes.len() < 4 {
                return Ok(None);
            }
            let len_bytes: [u8; 3] = bytes
                .get(1..4)
                .and_then(|s| s.try_into().ok())
                .ok_or(VescCodecError::DecodeFailed)?;
            let payload_len = usize::try_from(u32::from_be_bytes([
                0,
                len_bytes[0],
                len_bytes[1],
                len_bytes[2],
            ]))
            .map_err(|_| VescCodecError::UnsupportedExtendedFrame)?;
            let total_len = 4_usize
                .checked_add(payload_len)
                .and_then(|n| n.checked_add(3))
                .ok_or(VescCodecError::UnsupportedExtendedFrame)?;
            if total_len <= VESC_MAX_FRAME_LEN && bytes.len() < total_len {
                return Ok(None);
            }
            return Err(VescCodecError::UnsupportedExtendedFrame);
        }
        _ => return Err(VescCodecError::DecodeFailed),
    };
    let checksum_start = payload_start
        .checked_add(payload_len)
        .ok_or(VescCodecError::DecodeFailed)?;
    let total_len = checksum_start
        .checked_add(3)
        .ok_or(VescCodecError::DecodeFailed)?;
    if total_len > VESC_MAX_FRAME_LEN {
        return Err(VescCodecError::DecodeFailed);
    }
    if bytes.len() < total_len {
        return Ok(None);
    }
    if bytes.get(total_len - 1) != Some(&VESC_FRAME_END) {
        return Err(VescCodecError::DecodeFailed);
    }
    let expected = bytes
        .get(checksum_start..checksum_start + 2)
        .and_then(|checksum| checksum.try_into().ok())
        .map(u16::from_be_bytes)
        .ok_or(VescCodecError::DecodeFailed)?;
    let payload = bytes
        .get(payload_start..checksum_start)
        .ok_or(VescCodecError::DecodeFailed)?;
    let actual = vesc_crc16(payload);
    if expected != actual {
        return Err(VescCodecError::DecodeFailed);
    }
    Ok(Some((payload_start, payload_len, total_len)))
}

fn decode_motor_config(body: &[u8]) -> Result<VescMotorConfig, VescCodecError> {
    let signature = body
        .get(..4)
        .and_then(|bytes| bytes.try_into().ok())
        .map(u32::from_be_bytes)
        .ok_or(VescCodecError::DecodeFailed)?;
    let setup_offset = match signature {
        VESC_MCCONF_SIGNATURE_V7 => VESC_MCCONF_SETUP_OFFSET_V7,
        VESC_MCCONF_SIGNATURE_ADV200 => VESC_MCCONF_SETUP_OFFSET_ADV200,
        _ => return Err(VescCodecError::DecodeFailed),
    };
    let setup = body
        .get(setup_offset..)
        .ok_or(VescCodecError::DecodeFailed)?;
    let (speed_geometry, next) = decode_setup_fields(setup)?;
    let battery_type = *setup.get(next).ok_or(VescCodecError::DecodeFailed)?;
    let battery_cells = *setup.get(next + 1).ok_or(VescCodecError::DecodeFailed)?;
    let wheel_diameter_metres = read_vesc_f32_auto(setup, 5)?;
    let wheel_diameter_micrometres = positive_metres_to_micrometres(wheel_diameter_metres);
    let gear_ratio = read_vesc_f32_auto(setup, 1)?;
    let gear_ratio_milli =
        GearRatioDenominator::from_ratio(gear_ratio).map(GearRatioDenominator::as_milli);
    let motor_poles = setup.first().copied().filter(|poles| *poles > 0);
    let battery_capacity_ah = read_vesc_f32_auto(setup, next + 2)?;
    let battery_capacity = positive_ah_to_capacity(battery_capacity_ah);
    Ok(VescMotorConfig {
        speed_geometry,
        battery_type: VescBatteryType::from_raw(battery_type),
        battery_cells: SeriesCount::new(battery_cells),
        battery_capacity,
        wheel_diameter_micrometres,
        motor_poles,
        gear_ratio_milli,
        serialized: body.to_vec(),
    })
}

fn positive_metres_to_micrometres(value: f32) -> Option<u32> {
    if !value.is_finite() || value <= 0.0 {
        return None;
    }
    let micrometres = f64::from(value) * 1_000_000.0;
    if !micrometres.is_finite() || micrometres > f64::from(u32::MAX) {
        return None;
    }
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "The positive finite range check bounds this conversion."
    )]
    let micrometres = micrometres.round() as u32;
    (micrometres > 0).then_some(micrometres)
}

fn positive_ah_to_capacity(value: f32) -> Option<Capacity> {
    if !value.is_finite() || value <= 0.0 {
        return None;
    }
    let milliamp_hours = f64::from(value) * 1_000.0;
    if !milliamp_hours.is_finite() || milliamp_hours > f64::from(u32::MAX) {
        return None;
    }
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "The positive finite range check bounds this conversion."
    )]
    let milliamp_hours = milliamp_hours.round() as u32;
    (milliamp_hours > 0).then(|| Capacity::from_milliamp_hours(milliamp_hours))
}

fn decode_speed_geometry(body: &[u8]) -> Result<VescSpeedGeometry, VescCodecError> {
    let setup = body
        .get(VESC_MCCONF_TEMP_SETUP_OFFSET..)
        .ok_or(VescCodecError::DecodeFailed)?;
    decode_setup_fields(setup)?
        .0
        .ok_or(VescCodecError::DecodeFailed)
}

fn decode_setup_fields(body: &[u8]) -> Result<(Option<VescSpeedGeometry>, usize), VescCodecError> {
    let motor_poles = *body.first().ok_or(VescCodecError::DecodeFailed)?;
    let gear_ratio = read_vesc_f32_auto(body, 1)?;
    let wheel_diameter_metres = read_vesc_f32_auto(body, 5)?;
    Ok((
        checked_setup_geometry(motor_poles, gear_ratio, wheel_diameter_metres),
        9,
    ))
}

fn checked_setup_geometry(
    motor_poles: u8,
    gear_ratio: f32,
    wheel_diameter_metres: f32,
) -> Option<VescSpeedGeometry> {
    let motor_pole_pairs = MotorPolePairs::from_motor_poles(motor_poles)?;
    if !wheel_diameter_metres.is_finite() || wheel_diameter_metres <= 0.0 {
        return None;
    }
    let gear_ratio_denominator = GearRatioDenominator::from_ratio(gear_ratio)?;
    VescSpeedGeometry::new(
        motor_pole_pairs,
        gear_ratio_denominator,
        Distance::from_metres_f32(wheel_diameter_metres * core::f32::consts::PI),
    )
}

fn read_vesc_f32_auto(bytes: &[u8], offset: usize) -> Result<f32, VescCodecError> {
    let word = bytes
        .get(offset..offset + 4)
        .and_then(|bytes| bytes.try_into().ok())
        .map(u32::from_be_bytes)
        .ok_or(VescCodecError::DecodeFailed)?;
    Ok(f32::from_bits(word))
}

fn command_for_can_request(request: VescCanReadOnlyRequest) -> vesc::Command<'static> {
    match request {
        VescCanReadOnlyRequest::FirmwareVersion => vesc::Command::FwVersion,
        VescCanReadOnlyRequest::FirmwareInfo => vesc::Command::FwInfo,
        VescCanReadOnlyRequest::Values => vesc::Command::GetValues,
        VescCanReadOnlyRequest::ValuesSelective(mask) => {
            vesc::Command::GetValuesSelective(vesc_values_mask(mask))
        }
        VescCanReadOnlyRequest::Stats(mask) => vesc::Command::GetStats(vesc_stats_mask(mask)),
    }
}

fn vesc_values_mask(mask: VescValuesMask) -> vesc::ValuesMask {
    vesc::ValuesMask::from_bits_retain(mask.bits())
}

fn vesc_stats_mask(mask: VescStatsMask) -> vesc::StatsMask {
    let mut converted = vesc::StatsMask::empty();
    if mask.contains(VescStatsMask::SPEED_AVG) {
        converted |= vesc::StatsMask::SPEED_AVG;
    }
    if mask.contains(VescStatsMask::SPEED_MAX) {
        converted |= vesc::StatsMask::SPEED_MAX;
    }
    if mask.contains(VescStatsMask::POWER_AVG) {
        converted |= vesc::StatsMask::POWER_AVG;
    }
    if mask.contains(VescStatsMask::POWER_MAX) {
        converted |= vesc::StatsMask::POWER_MAX;
    }
    if mask.contains(VescStatsMask::CURRENT_AVG) {
        converted |= vesc::StatsMask::CURRENT_AVG;
    }
    if mask.contains(VescStatsMask::CURRENT_MAX) {
        converted |= vesc::StatsMask::CURRENT_MAX;
    }
    if mask.contains(VescStatsMask::TEMP_MOSFET_AVG) {
        converted |= vesc::StatsMask::TEMP_MOSFET_AVG;
    }
    if mask.contains(VescStatsMask::TEMP_MOSFET_MAX) {
        converted |= vesc::StatsMask::TEMP_MOSFET_MAX;
    }
    if mask.contains(VescStatsMask::TEMP_MOTOR_AVG) {
        converted |= vesc::StatsMask::TEMP_MOTOR_AVG;
    }
    if mask.contains(VescStatsMask::TEMP_MOTOR_MAX) {
        converted |= vesc::StatsMask::TEMP_MOTOR_MAX;
    }
    if mask.contains(VescStatsMask::COUNT_TIME) {
        converted |= vesc::StatsMask::COUNT_TIME;
    }
    converted
}

fn bounded_string(value: &str) -> ArrayString<VESC_MAX_HASH_LEN> {
    let mut output = ArrayString::new();
    let _ = output.try_push_str(value);
    output
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "VESC temperature fields are rounded into the bounded telemetry integer type."
)]
impl From<vesc::Stats> for VescStatsTelemetry {
    fn from(stats: vesc::Stats) -> Self {
        Self {
            present_fields: VescStatsMask::all(),
            speed_avg: Speed::from_metres_per_second(stats.speed_avg),
            speed_max: Speed::from_metres_per_second(stats.speed_max),
            power_avg: Power::from_watts_f32(stats.power_avg),
            power_max: Power::from_watts_f32(stats.power_max),
            current_avg: PhaseCurrent::from_amps_f32(stats.current_avg),
            peak_current: PeakCurrent::from_amps_f32(stats.current_max),
            mosfet_temperature_avg: Temperature::from_millicelsius(
                (stats.temp_mosfet_avg * 1_000.0).round() as i32,
            ),
            mosfet_temperature_max: Temperature::from_millicelsius(
                (stats.temp_mosfet_max * 1_000.0).round() as i32,
            ),
            motor_temperature_avg: Temperature::from_millicelsius(
                (stats.temp_motor_avg * 1_000.0).round() as i32,
            ),
            motor_temperature_max: Temperature::from_millicelsius(
                (stats.temp_motor_max * 1_000.0).round() as i32,
            ),
            count_time: Duration::from_seconds_f32(stats.count_time),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SAMSUNG_50S_PROFILE;

    #[test]
    fn crc16_matches_xmodem_golden_vectors() {
        assert_eq!(super::vesc_crc16(b""), 0);
        assert_eq!(super::vesc_crc16(b"123456789"), 0x31c3);
        assert_eq!(super::vesc_crc16(&[0x00, 0x7f, 0x80, 0xff]), 0xf151);
        assert_eq!(super::vesc_crc16(&[4]), 0x4084);
    }

    #[test]
    fn encodes_read_only_requests_without_exposing_vesc_types() {
        let mut output = ArrayVec::<u8, VESC_MAX_FRAME_LEN>::new();

        VescReadOnlyCodec::encode_request(VescReadOnlyRequest::FirmwareVersion, &mut output)
            .expect("firmware version request encodes");
        assert_eq!(output.as_slice(), &[2, 1, 0, 0, 0, 3]);

        output.clear();
        VescReadOnlyCodec::encode_request(VescReadOnlyRequest::Values, &mut output)
            .expect("values request encodes");
        assert_eq!(output.as_slice(), &[2, 1, 4, 64, 132, 3]);

        output.clear();
        VescReadOnlyCodec::encode_request(VescReadOnlyRequest::FirmwareInfo, &mut output)
            .expect("firmware info request encodes");
        assert_eq!(output.as_slice(), &[2, 1, 157, 82, 20, 3]);

        output.clear();
        VescReadOnlyCodec::encode_request(VescReadOnlyRequest::MotorConfig, &mut output)
            .expect("motor config request encodes");
        assert_eq!(output.as_slice(), &[2, 1, 14, 225, 206, 3]);

        output.clear();
        VescReadOnlyCodec::encode_request(VescReadOnlyRequest::MotorSetupConfig, &mut output)
            .expect("motor setup config request encodes");
        assert_eq!(output.as_slice(), &[2, 1, 91, 235, 158, 3]);
    }

    #[test]
    fn encodes_selective_values_and_stats_requests_through_owned_masks() {
        let mut output = ArrayVec::<u8, VESC_MAX_FRAME_LEN>::new();

        VescReadOnlyCodec::encode_request(
            VescReadOnlyRequest::ValuesSelective(
                VescValuesMask::RPM | VescValuesMask::WATT_HOURS | VescValuesMask::CONTROLLER_ID,
            ),
            &mut output,
        )
        .expect("selective values request encodes");
        assert_eq!(output.as_slice(), &[2, 5, 50, 0, 2, 8, 128, 62, 44, 3]);

        output.clear();
        VescReadOnlyCodec::encode_request(
            VescReadOnlyRequest::Stats(
                VescStatsMask::SPEED_AVG
                    | VescStatsMask::TEMP_MOTOR_MAX
                    | VescStatsMask::COUNT_TIME,
            ),
            &mut output,
        )
        .expect("stats request encodes");
        assert_eq!(output.as_slice(), &[2, 3, 128, 6, 1, 129, 221, 3]);
    }

    #[test]
    fn encodes_can_forwarding_only_for_nested_read_only_requests() {
        let mut output = ArrayVec::<u8, VESC_MAX_FRAME_LEN>::new();

        VescReadOnlyCodec::encode_request(
            VescReadOnlyRequest::ForwardCan {
                controller_id: VescControllerId::new(7),
                request: VescCanReadOnlyRequest::Values,
            },
            &mut output,
        )
        .expect("forwarded read-only values request encodes");

        assert_eq!(output.as_slice(), &[2, 3, 34, 7, 4, 49, 181, 3]);
    }

    #[test]
    fn decodes_firmware_info_into_owned_reply() {
        let input = [
            2, 20, 157, 7, 1, 2, 97, 98, 99, 49, 50, 51, 0, 117, 115, 101, 114, 104, 97, 115, 104,
            0, 38, 208, 3,
        ];

        let reply = VescReadOnlyCodec::decode_reply(&input).expect("firmware info decodes");

        assert_eq!(
            reply,
            VescReadOnlyReply::FirmwareInfo {
                major: 7,
                minor: 1,
                build: VescFirmwareBuildEvidence::new(
                    Some(2),
                    Some(bounded_string("abc123")),
                    Some(bounded_string("userhash")),
                ),
            }
        );
    }

    #[test]
    fn firmware_info_preserves_explicit_empty_and_omits_invalid_utf8_hashes() {
        let mut empty_payload = ArrayVec::<u8, VESC_MAX_FRAME_LEN>::new();
        empty_payload
            .try_extend_from_slice(&[157, 7, 1, 2, 0, 0])
            .expect("firmware payload fits");
        let empty = VescReadOnlyCodec::decode_reply(&frame_from_payload(&empty_payload))
            .expect("explicitly empty firmware hashes decode");
        assert_eq!(
            empty,
            VescReadOnlyReply::FirmwareInfo {
                major: 7,
                minor: 1,
                build: VescFirmwareBuildEvidence::new(
                    Some(2),
                    Some(bounded_string("")),
                    Some(bounded_string("")),
                ),
            }
        );

        let mut invalid_payload = ArrayVec::<u8, VESC_MAX_FRAME_LEN>::new();
        invalid_payload
            .try_extend_from_slice(&[157, 7, 1, 2, 0xff, 0, b'u', 0])
            .expect("firmware payload fits");
        let invalid = VescReadOnlyCodec::decode_reply(&frame_from_payload(&invalid_payload))
            .expect("invalid firmware hash bytes remain a decodable reply");
        assert_eq!(
            invalid,
            VescReadOnlyReply::FirmwareInfo {
                major: 7,
                minor: 1,
                build: VescFirmwareBuildEvidence::new(Some(2), None, Some(bounded_string("u")),),
            }
        );
    }

    #[test]
    fn decodes_selective_values_into_owned_telemetry() {
        let input = [
            2, 23, 50, 0, 2, 161, 138, 0, 0, 0, 0, 0, 4, 0, 0, 3, 221, 1, 119, 255, 255, 170, 43,
            0, 20, 45, 58, 3,
        ];

        let reply = VescReadOnlyCodec::decode_reply(&input).expect("selective values decode");
        let VescReadOnlyReply::Values(telemetry) = reply else {
            panic!("expected values reply");
        };

        assert_eq!(telemetry.rpm, RotationalSpeed::from_erpm(989));
        assert_eq!(telemetry.voltage.as_millivolts(), 37_500);
        assert_eq!(telemetry.input_current.as_milliamps(), 40);
        assert_eq!(
            telemetry.tachometer,
            TachometerReading::from_counts(-21_973)
        );
        assert_eq!(telemetry.controller_id, VescControllerId::new(20));
        assert_eq!(telemetry.fault_code, VescFaultCode::None);
        assert_eq!(
            telemetry.present_fields,
            VescValuesMask::TEMP_MOTOR
                | VescValuesMask::AVG_CURRENT_INPUT
                | VescValuesMask::RPM
                | VescValuesMask::VOLTAGE_IN
                | VescValuesMask::TACHOMETER
                | VescValuesMask::FAULT_CODE
                | VescValuesMask::CONTROLLER_ID
        );
        assert!(
            !telemetry
                .present_fields
                .contains(VescValuesMask::TEMP_MOSFET)
        );
    }

    #[test]
    fn selective_values_reject_trailing_payload_bytes() {
        let input = [
            2, 23, 50, 0, 2, 161, 138, 0, 0, 0, 0, 0, 4, 0, 0, 3, 221, 1, 119, 255, 255, 170, 43,
            0, 20, 45, 58, 3,
        ];
        let mut payload = input[2..25].to_vec();
        payload.push(0xaa);

        assert!(matches!(
            VescReadOnlyCodec::decode_reply(&frame_from_payload(&payload)),
            Err(VescCodecError::DecodeFailed)
        ));
    }

    #[test]
    fn selective_values_reject_currents_outside_domain_storage() {
        for (mask, raw_current) in [
            (VescValuesMask::AVG_CURRENT_MOTOR, i32::MAX),
            (VescValuesMask::AVG_CURRENT_INPUT, i32::MIN),
        ] {
            let mut payload = vec![VESC_COMM_GET_VALUES_SELECTIVE];
            payload.extend_from_slice(&mask.bits().to_be_bytes());
            payload.extend_from_slice(&raw_current.to_be_bytes());

            assert!(matches!(
                VescReadOnlyCodec::decode_reply(&frame_from_payload(&payload)),
                Err(VescCodecError::DecodeFailed)
            ));
        }
    }

    #[test]
    fn selective_values_reject_unknown_mask_bits() {
        let mut payload = vec![VESC_COMM_GET_VALUES_SELECTIVE];
        payload.extend_from_slice(&(1_u32 << 31).to_be_bytes());

        assert!(matches!(
            VescReadOnlyCodec::decode_reply(&frame_from_payload(&payload)),
            Err(VescCodecError::DecodeFailed)
        ));
    }

    #[test]
    fn selective_values_preserve_unknown_fault_code_bytes() {
        let mut payload = vec![VESC_COMM_GET_VALUES_SELECTIVE];
        payload.extend_from_slice(&VescValuesMask::FAULT_CODE.bits().to_be_bytes());
        payload.push(200);

        let reply = VescReadOnlyCodec::decode_reply(&frame_from_payload(&payload))
            .expect("unknown fault code decodes");
        let VescReadOnlyReply::Values(values) = reply else {
            panic!("expected values reply");
        };
        assert_eq!(values.fault_code, VescFaultCode::Other(200));
    }

    #[test]
    fn full_values_decode_into_named_semantic_fields() {
        let payload = full_values_payload();

        let reply = VescReadOnlyCodec::decode_reply(&frame_from_payload(&payload))
            .expect("full values decode");
        let VescReadOnlyReply::Values(values) = reply else {
            panic!("expected values reply");
        };

        assert_eq!(values.direct_axis_current.as_milliamps(), 1_110);
        assert_eq!(values.quadrature_axis_current.as_milliamps(), -2_220);
        assert_eq!(values.duty_cycle.as_permille(), 750);
        assert_eq!(values.consumed_charge.as_microamp_hours(), 1_234_500);
        assert_eq!(values.regenerated_charge.as_microamp_hours(), 678_900);
        assert_eq!(values.consumed_energy.as_microwatt_hours(), 54_321_000);
        assert_eq!(values.regenerated_energy.as_microwatt_hours(), 12_345_000);
        assert_eq!(values.motor_position.as_microdegrees(), 1_500_000);
        assert_eq!(values.mosfet_temperature_1.as_millicelsius(), 27_100);
        assert_eq!(values.mosfet_temperature_2.as_millicelsius(), 27_200);
        assert_eq!(values.mosfet_temperature_3.as_millicelsius(), 27_300);
        assert_eq!(values.direct_axis_voltage.as_millivolts(), 12_345);
        assert_eq!(values.quadrature_axis_voltage.as_millivolts(), -6_789);
        assert_eq!(values.status, VescStatus::new(3));
        assert_eq!(values.present_fields, VescValuesMask::all());
    }

    #[test]
    fn full_values_decode_each_released_layout_without_inventing_missing_fields() {
        let payload = full_values_payload();

        for (body_len, field_count) in [(53, 16), (57, 17), (58, 18), (64, 19), (72, 21), (73, 22)]
        {
            let reply = VescReadOnlyCodec::decode_reply(&frame_from_payload(&payload[..=body_len]))
                .expect("released full-values layout decodes");
            let VescReadOnlyReply::Values(values) = reply else {
                panic!("expected values reply");
            };

            assert_eq!(
                values.present_fields,
                VescValuesMask::from_bits_retain((1 << field_count) - 1)
            );
        }
    }

    #[test]
    fn full_values_reject_truncations_that_were_never_released_layouts() {
        let payload = full_values_payload();

        assert!(matches!(
            VescReadOnlyCodec::decode_reply(&frame_from_payload(&payload[..=54])),
            Err(VescCodecError::DecodeFailed)
        ));
    }

    #[test]
    fn values_reply_has_compact_semantic_storage() {
        let values_size = size_of::<VescValuesTelemetry>();
        let reply_size = size_of::<VescReadOnlyReply>();
        let batch_size = size_of::<VescReadOnlyStreamResult>();
        assert!(
            values_size <= 112,
            "values telemetry is {values_size} bytes"
        );
        assert!(reply_size <= 112, "reply is {reply_size} bytes");
        assert!(batch_size <= 464, "reply batch is {batch_size} bytes");
    }

    #[test]
    fn decodes_stats_into_owned_telemetry() {
        let input = [
            2, 49, 128, 0, 0, 7, 255, 63, 128, 0, 0, 64, 0, 0, 0, 64, 64, 0, 0, 64, 128, 0, 0, 64,
            160, 0, 0, 64, 192, 0, 0, 64, 224, 0, 0, 65, 0, 0, 0, 65, 16, 0, 0, 65, 32, 0, 0, 65,
            48, 0, 0, 213, 206, 3,
        ];

        let reply = VescReadOnlyCodec::decode_reply(&input).expect("stats decode");
        let VescReadOnlyReply::Stats(stats) = reply else {
            panic!("expected stats reply");
        };

        assert_eq!(stats.speed_avg.as_millimetres_per_second(), 1_000);
        assert_eq!(stats.speed_max.as_millimetres_per_second(), 2_000);
        assert_eq!(stats.power_avg.as_milliwatts(), 3_000);
        assert_eq!(stats.power_max.as_milliwatts(), 4_000);
        assert_eq!(stats.current_avg.as_milliamps(), 5_000);
        assert_eq!(stats.peak_current.as_milliamps(), 6_000);
        assert_eq!(stats.count_time, Duration::from_seconds(11));
    }

    #[test]
    fn rejects_non_finite_stats_float_fields_at_protocol_admission() {
        for raw in [f32::NAN.to_bits(), f32::INFINITY.to_bits()] {
            let mut payload = vec![VESC_COMM_GET_STATS];
            payload.extend_from_slice(&u32::from(VescStatsMask::POWER_AVG.bits()).to_be_bytes());
            payload.extend_from_slice(&raw.to_be_bytes());

            assert!(matches!(
                VescReadOnlyCodec::decode_reply(&frame_from_payload(&payload)),
                Err(VescCodecError::DecodeFailed)
            ));
        }
    }

    #[test]
    fn decodes_long_motor_config_into_owned_board_facts() {
        let frame = motor_config_frame(30, 1.0, 0.280, 20);

        let reply = VescReadOnlyCodec::decode_reply(&frame).expect("motor config decodes");
        let VescReadOnlyReply::MotorConfig(config) = reply else {
            panic!("expected motor config reply");
        };

        assert_eq!(config.battery_cells, SeriesCount::new(20));
        assert_eq!(config.battery_type, VescBatteryType::LiIon);
        assert_eq!(
            config.battery_capacity,
            Some(Capacity::from_milliamp_hours(6_000))
        );
        assert_eq!(config.wheel_diameter_micrometres, Some(280_000));
        assert_eq!(config.motor_poles, Some(30));
        assert_eq!(config.gear_ratio_milli, Some(1_000));
        assert_eq!(
            config.configuration().rated_pack_energy,
            Some(Energy::from_watt_hours(444))
        );
        assert_eq!(
            config.configuration().nominal_pack_voltage,
            Some(Voltage::from_millivolts(74_000))
        );
        let geometry = config.speed_geometry.expect("valid speed geometry");
        assert_eq!(geometry.motor_pole_pairs, MotorPolePairs::new(15));
        assert_eq!(
            geometry.gear_ratio_denominator,
            GearRatioDenominator::new(1)
        );
        assert_eq!(geometry.wheel_circumference.as_millimetres(), 880);
        assert_eq!(
            VescBoardProfile::from_motor_config(&config)
                .battery_level_from_voltage(Voltage::from_millivolts(84_000)),
            Some(BatteryLevel::from_percent(100))
        );
    }

    #[test]
    fn unknown_motor_config_signature_is_a_terminal_typed_reply() {
        let frame = motor_config_frame_with_layout(0x1234_5678, 0, 0, 1.0, 0.1, 0, 10, 5.0);
        assert_eq!(
            VescReadOnlyCodec::decode_reply(&frame),
            Ok(VescReadOnlyReply::UnsupportedMotorConfig {
                signature: 0x1234_5678,
            })
        );

        let truncated = frame_from_payload(&[VESC_COMM_GET_MCCONF, 0x12, 0x34]);
        assert_eq!(
            VescReadOnlyCodec::decode_reply(&truncated),
            Err(VescCodecError::DecodeFailed)
        );
    }

    #[test]
    fn motor_config_with_zero_cells_keeps_raw_facts_without_battery_estimate() {
        for motor_poles in [0, 30] {
            let frame = motor_config_frame(motor_poles, 1.0, 0.280, 0);
            let VescReadOnlyReply::MotorConfig(config) =
                VescReadOnlyCodec::decode_reply(&frame).unwrap()
            else {
                panic!("expected motor config");
            };
            assert_eq!(config.battery_cells, SeriesCount::new(0));
            assert_eq!(config.battery_type, VescBatteryType::LiIon);
            assert_eq!(config.wheel_diameter_micrometres, Some(280_000));
            assert_eq!(config.speed_geometry.is_some(), motor_poles != 0);
            assert_eq!(
                VescBoardProfile::from_motor_config(&config)
                    .battery_level_from_voltage(Voltage::from_millivolts(84_000)),
                None
            );
        }
    }

    #[test]
    fn motor_config_keeps_battery_facts_when_speed_geometry_is_unusable() {
        for (motor_poles, gear_ratio, diameter) in [
            (0, 1.0, 0.280),
            (31, 1.0, 0.280),
            (30, 1.0, 0.0),
            (30, 1.0, -0.280),
            (30, 1.0, f32::NAN),
            (30, 0.0, 0.280),
            (30, 2.666_666_7, 0.280),
        ] {
            let frame = motor_config_frame(motor_poles, gear_ratio, diameter, 20);
            let reply = VescReadOnlyCodec::decode_reply(&frame)
                .expect("valid motor config framing retains independent battery facts");
            let VescReadOnlyReply::MotorConfig(config) = reply else {
                panic!("expected motor config reply");
            };
            assert_eq!(config.battery_cells, SeriesCount::new(20));
            assert_eq!(config.battery_type, VescBatteryType::LiIon);
            assert_eq!(
                config.wheel_diameter_micrometres,
                (diameter.is_finite() && diameter > 0.0).then_some(280_000)
            );
            assert_eq!(config.motor_poles, (motor_poles > 0).then_some(motor_poles));
            assert_eq!(
                config.serialized.get(VESC_MCCONF_SETUP_OFFSET),
                Some(&motor_poles)
            );
            assert_eq!(
                config
                    .serialized
                    .get(VESC_MCCONF_SETUP_OFFSET + 1..VESC_MCCONF_SETUP_OFFSET + 5),
                Some(gear_ratio.to_bits().to_be_bytes().as_slice())
            );
            let profile = VescBoardProfile::from_motor_config(&config);
            assert_eq!(
                profile.speed_from_erpm(RotationalSpeed::from_erpm(4_500)),
                None
            );
            assert_eq!(
                profile.battery_level_from_voltage(Voltage::from_millivolts(84_000)),
                Some(BatteryLevel::from_percent(100))
            );
        }
    }

    #[test]
    fn decodes_verified_legacy_adv200_and_current_v7_motor_configuration_layouts() {
        for (signature, setup_offset, expected_cells) in [
            (
                VESC_MCCONF_SIGNATURE_ADV200,
                VESC_MCCONF_SETUP_OFFSET_ADV200,
                20,
            ),
            (VESC_MCCONF_SIGNATURE_V7, VESC_MCCONF_SETUP_OFFSET_V7, 20),
        ] {
            let frame = motor_config_frame_with_layout(
                signature,
                setup_offset,
                30,
                1.0,
                0.083,
                0,
                expected_cells,
                10.5,
            );
            let VescReadOnlyReply::MotorConfig(config) =
                VescReadOnlyCodec::decode_reply(&frame).expect("supported MCCONF layout")
            else {
                panic!("expected motor config");
            };
            assert_eq!(config.battery_cells, SeriesCount::new(20));
            assert_eq!(
                config.battery_capacity,
                Some(Capacity::from_milliamp_hours(10_500))
            );
            assert_eq!(config.wheel_diameter_micrometres, Some(83_000));
            assert_eq!(
                config.configuration().rated_pack_energy,
                Some(Energy::from_watt_hours(777))
            );
        }
    }

    #[test]
    fn missing_or_invalid_configured_capacity_never_produces_pack_energy() {
        for capacity_ah in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            let frame = motor_config_frame_with_layout(
                VESC_MCCONF_SIGNATURE_V7,
                VESC_MCCONF_SETUP_OFFSET_V7,
                30,
                1.0,
                0.083,
                0,
                20,
                capacity_ah,
            );
            let VescReadOnlyReply::MotorConfig(config) =
                VescReadOnlyCodec::decode_reply(&frame).expect("valid motor config")
            else {
                panic!("expected motor config");
            };
            assert_eq!(config.battery_capacity, None);
            assert_eq!(config.configuration().rated_pack_energy, None);
        }

        let full = motor_config_frame(30, 1.0, 0.083, 20);
        let payload_end = full.len() - 3;
        let mut truncated_payload = full[3..payload_end].to_vec();
        truncated_payload.truncate(truncated_payload.len() - 4);
        let truncated = frame_from_payload(&truncated_payload);
        assert!(matches!(
            VescReadOnlyCodec::decode_reply(&truncated),
            Err(VescCodecError::DecodeFailed)
        ));
    }

    #[test]
    fn battery_configuration_key_uses_only_confirmed_chemistry_series_and_capacity() {
        let frame = motor_config_frame(30, 1.0, 0.280, 20);
        let VescReadOnlyReply::MotorConfig(config) =
            VescReadOnlyCodec::decode_reply(&frame).expect("valid motor config")
        else {
            panic!("expected motor config");
        };
        assert_eq!(
            config
                .configuration()
                .battery_configuration_key()
                .as_deref(),
            Some("vesc:li-ion:20s:6000mah")
        );

        let missing_capacity = motor_config_frame_with_layout(
            VESC_MCCONF_SIGNATURE,
            VESC_MCCONF_SETUP_OFFSET,
            30,
            1.0,
            0.280,
            0,
            20,
            0.0,
        );
        let VescReadOnlyReply::MotorConfig(config) =
            VescReadOnlyCodec::decode_reply(&missing_capacity).expect("valid motor config")
        else {
            panic!("expected motor config");
        };
        assert_eq!(config.configuration().battery_configuration_key(), None);
    }

    #[test]
    fn short_motor_setup_config_still_requires_usable_speed_geometry() {
        for (motor_poles, gear_ratio, diameter) in [
            (0, 1.0, 0.280),
            (31, 1.0, 0.280),
            (30, 1.0, 0.0),
            (30, 1.0, f32::NAN),
            (30, 2.666_666_7, 0.280),
        ] {
            let frame = motor_setup_config_frame(motor_poles, gear_ratio, diameter);
            assert_eq!(
                VescReadOnlyCodec::decode_reply(&frame),
                Err(VescCodecError::DecodeFailed)
            );
        }
    }

    #[test]
    fn decodes_short_motor_setup_config_into_owned_speed_geometry() {
        let frame = motor_setup_config_frame(30, 1.0, 0.280);

        let reply = VescReadOnlyCodec::decode_reply(&frame).expect("motor setup config decodes");
        let VescReadOnlyReply::MotorSetupConfig(geometry) = reply else {
            panic!("expected motor setup config reply");
        };

        assert_eq!(geometry.motor_pole_pairs, MotorPolePairs::new(15));
        assert_eq!(
            geometry.gear_ratio_denominator,
            GearRatioDenominator::new(1)
        );
        assert_eq!(geometry.wheel_circumference.as_millimetres(), 880);
    }

    #[test]
    fn preserves_fractional_vesc_gear_ratio() {
        let frame = motor_setup_config_frame(30, 2.5, 0.280);
        let reply = VescReadOnlyCodec::decode_reply(&frame).expect("motor setup config decodes");
        let VescReadOnlyReply::MotorSetupConfig(geometry) = reply else {
            panic!("expected motor setup config reply");
        };

        assert_eq!(geometry.gear_ratio_denominator.as_milli(), 2_500);
        assert_eq!(
            VescBoardProfile::from_speed_geometry(geometry)
                .speed_from_erpm(RotationalSpeed::from_erpm(4_500)),
            Some(Speed::from_millimetres_per_second(1_760))
        );
    }

    #[test]
    fn stream_decoder_decodes_fragmented_long_motor_config_frame() {
        let frame = motor_config_frame(30, 1.0, 0.280, 20);
        let mut decoder = VescReadOnlyStreamDecoder::new();

        assert_eq!(
            decoder.feed_result(&frame[..200]).expect("first fragment"),
            VescReadOnlyStreamResult::Buffered
        );
        let replies = decoder
            .feed_result(&frame[200..])
            .expect("second fragment")
            .into_replies();

        assert!(matches!(
            replies.first(),
            Some(VescReadOnlyReply::MotorConfig(config))
                if config.battery_cells == SeriesCount::new(20)
        ));
    }

    #[test]
    fn vesc_board_profile_calculates_speed_from_erpm() {
        let profile = VescBoardProfile::new(
            MotorPolePairs::new(15),
            GearRatioDenominator::new(1),
            Distance::from_millimetres(2_100),
        );

        assert_eq!(
            profile.speed_from_erpm(RotationalSpeed::from_erpm(4_500)),
            Some(Speed::from_millimetres_per_second(10_500))
        );
    }

    #[test]
    fn vesc_board_profile_estimates_battery_level_from_voltage_curve() {
        let profile = VescBoardProfile::new(
            MotorPolePairs::new(15),
            GearRatioDenominator::new(1),
            Distance::from_millimetres(2_100),
        )
        .with_battery_profile(&SAMSUNG_50S_PROFILE, SeriesCount::new(20));

        assert_eq!(
            profile.battery_level_from_voltage(Voltage::from_millivolts(61_800)),
            Some(SAMSUNG_50S_PROFILE.estimate_level_from_pack_voltage(
                Voltage::from_millivolts(61_800),
                SeriesCount::new(20)
            ))
        );
    }

    #[test]
    fn vesc_board_profile_does_not_report_battery_current_by_default() {
        let profile = VescBoardProfile::new(
            MotorPolePairs::new(15),
            GearRatioDenominator::new(1),
            Distance::from_millimetres(2_100),
        );

        assert!(!profile.reports_battery_current);
    }

    #[test]
    fn vesc_board_profile_can_mark_battery_current_reported() {
        let profile = VescBoardProfile::new(
            MotorPolePairs::new(15),
            GearRatioDenominator::new(1),
            Distance::from_millimetres(2_100),
        )
        .with_reported_battery_current();

        assert!(profile.reports_battery_current);
    }

    #[test]
    fn vesc_board_profile_can_disable_calculated_speed() {
        let profile = VescBoardProfile::new(
            MotorPolePairs::new(15),
            GearRatioDenominator::new(1),
            Distance::from_millimetres(2_100),
        )
        .without_calculated_speed();

        assert_eq!(
            profile.speed_from_erpm(RotationalSpeed::from_erpm(4_500)),
            None
        );
    }

    #[test]
    fn vesc_board_profile_preserves_reverse_erpm_sign() {
        let profile = VescBoardProfile::new(
            MotorPolePairs::new(15),
            GearRatioDenominator::new(1),
            Distance::from_millimetres(2_100),
        );

        assert_eq!(
            profile.speed_from_erpm(RotationalSpeed::from_erpm(-4_500)),
            Some(Speed::from_millimetres_per_second(-10_500))
        );
    }

    #[test]
    #[allow(
        clippy::float_cmp,
        reason = "The fixed-point projection must preserve exact simple ratios."
    )]
    fn fractional_gear_ratio_roundtrips_without_integer_truncation() {
        let ratio = GearRatioDenominator::from_ratio(2.5).expect("valid reduction");
        assert_eq!(ratio.as_milli(), 2_500);
        assert_eq!(ratio.get(), 2.5);
        assert_eq!(
            GearRatioDenominator::from_ratio(2.7).unwrap().as_milli(),
            2_700
        );
        assert_eq!(GearRatioDenominator::new(255).get(), 255.0);
        assert_eq!(GearRatioDenominator::from_milli(0), None);
        assert_eq!(
            GearRatioDenominator::from_milli(u32::MAX)
                .unwrap()
                .as_milli(),
            u32::MAX
        );
    }

    #[test]
    fn gear_ratio_rejects_unrepresentable_values() {
        for ratio in [
            0.0,
            -1.0,
            0.000_1,
            2.500_1,
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
            4_294_967.5,
        ] {
            assert_eq!(GearRatioDenominator::from_ratio(ratio), None, "{ratio}");
        }
    }

    #[test]
    fn vesc_geometry_rejects_odd_motor_poles_and_zero_wheel() {
        for (poles, diameter) in [
            (0, 0.1),
            (1, 0.1),
            (15, 0.1),
            (14, 0.0),
            (14, -0.1),
            (14, 0.000_001),
            (14, f32::NAN),
            (14, f32::INFINITY),
            (14, f32::MAX),
        ] {
            let frame = motor_setup_config_frame(poles, 2.5, diameter);
            assert!(VescReadOnlyCodec::decode_reply(&frame).is_err());
        }
        assert_eq!(
            MotorPolePairs::from_motor_poles(14),
            Some(MotorPolePairs::new(7))
        );
    }

    #[test]
    fn fractional_vesc_geometry_preserves_signed_speed_and_checked_range() {
        let profile = VescBoardProfile::new(
            MotorPolePairs::new(7),
            GearRatioDenominator::from_milli(2_500).unwrap(),
            Distance::from_millimetres(300),
        );
        assert_eq!(
            profile.speed_from_erpm(RotationalSpeed::from_erpm(6_000)),
            Some(Speed::from_millimetres_per_second(1_714))
        );
        assert_eq!(
            profile.speed_from_erpm(RotationalSpeed::from_erpm(-6_000)),
            Some(Speed::from_millimetres_per_second(-1_714))
        );
        assert_eq!(
            VescBoardProfile::new(
                MotorPolePairs::new(7),
                GearRatioDenominator::new(1),
                Distance::from_millimetres(300),
            )
            .speed_from_erpm(RotationalSpeed::from_erpm(6_000)),
            Some(Speed::from_millimetres_per_second(4_286))
        );
        for circumference in [0, u64::MAX / 2, u64::MAX] {
            let invalid = VescBoardProfile::new(
                MotorPolePairs::new(7),
                GearRatioDenominator::new(1),
                Distance::from_millimetres(circumference),
            );
            assert_eq!(
                invalid.speed_from_erpm(RotationalSpeed::from_erpm(i32::MAX)),
                None
            );
        }
    }

    #[test]
    fn vesc_speed_geometry_preserves_signed_extrema_and_half_ties() {
        let profile = |ratio, circumference| {
            VescBoardProfile::new(
                MotorPolePairs::new(1),
                GearRatioDenominator::from_milli(ratio).unwrap(),
                Distance::from_millimetres(circumference),
            )
        };
        for erpm in [0, i32::MIN, i32::MAX] {
            assert_eq!(
                profile(1_000, 60).speed_from_erpm(RotationalSpeed::from_erpm(erpm)),
                Some(Speed::from_millimetres_per_second(erpm))
            );
        }
        for (erpm, expected) in [(24, 0), (25, 1), (26, 1), (-24, 0), (-25, -1), (-26, -1)] {
            assert_eq!(
                profile(2_500, 3).speed_from_erpm(RotationalSpeed::from_erpm(erpm)),
                Some(Speed::from_millimetres_per_second(expected))
            );
        }
        for (erpm, expected) in [
            (1_073_741_823, Some(i32::MAX - 1)),
            (1_073_741_824, None),
            (-1_073_741_824, Some(i32::MIN)),
            (-1_073_741_825, None),
        ] {
            assert_eq!(
                profile(1_000, 120)
                    .speed_from_erpm(RotationalSpeed::from_erpm(erpm))
                    .map(Speed::as_millimetres_per_second),
                expected
            );
        }
        assert_eq!(
            profile(1_000, u64::MAX / 2).speed_from_erpm(RotationalSpeed::from_erpm(0)),
            Some(Speed::from_millimetres_per_second(0))
        );
        assert_eq!(
            profile(1_000, u64::MAX / 2 + 1).speed_from_erpm(RotationalSpeed::from_erpm(0)),
            None
        );
    }

    #[test]
    fn vesc_board_profile_applies_gear_reduction() {
        let direct_drive = VescBoardProfile::new(
            MotorPolePairs::new(15),
            GearRatioDenominator::new(1),
            Distance::from_millimetres(2_100),
        );
        let geared = VescBoardProfile::new(
            MotorPolePairs::new(15),
            GearRatioDenominator::new(2),
            Distance::from_millimetres(2_100),
        );

        assert_eq!(
            direct_drive.speed_from_erpm(RotationalSpeed::from_erpm(4_500)),
            Some(Speed::from_millimetres_per_second(10_500))
        );
        assert_eq!(
            geared.speed_from_erpm(RotationalSpeed::from_erpm(4_500)),
            Some(Speed::from_millimetres_per_second(5_250))
        );
    }

    #[test]
    fn vesc_board_profile_refuses_zero_denominators() {
        assert_eq!(
            VescBoardProfile::new(
                MotorPolePairs::new(0),
                GearRatioDenominator::new(1),
                Distance::from_millimetres(2_100)
            )
            .speed_from_erpm(RotationalSpeed::from_erpm(4_500)),
            None
        );
        assert_eq!(
            VescBoardProfile::new(
                MotorPolePairs::new(15),
                GearRatioDenominator::new(0),
                Distance::from_millimetres(2_100)
            )
            .speed_from_erpm(RotationalSpeed::from_erpm(4_500)),
            None
        );
    }

    #[test]
    fn stream_decoder_decodes_whole_frame_like_complete_frame_decoder() {
        let frame = selective_values_frame();
        let expected = VescReadOnlyCodec::decode_reply(&frame).expect("fixture decodes");
        let mut decoder = VescReadOnlyStreamDecoder::new();

        let replies = decoder
            .feed_result(&frame)
            .expect("stream feed succeeds")
            .into_replies();

        assert_eq!(replies.as_slice(), &[expected]);
    }

    #[test]
    fn stream_decoder_reports_typed_buffered_result_for_partial_frame() {
        let mut decoder = VescReadOnlyStreamDecoder::new();

        assert_eq!(
            decoder.feed_result(&selective_values_frame()[..3]),
            Ok(VescReadOnlyStreamResult::Buffered)
        );
    }

    #[test]
    fn stream_decoder_reports_typed_replies_for_complete_frame() {
        let frame = selective_values_frame();
        let expected = VescReadOnlyCodec::decode_reply(&frame).expect("fixture decodes");
        let mut decoder = VescReadOnlyStreamDecoder::new();
        let mut expected_replies = ArrayVec::<VescReadOnlyReply, VESC_MAX_STREAM_REPLIES>::new();
        expected_replies
            .try_push(expected)
            .expect("fixture emits one reply");

        assert_eq!(
            decoder.feed_result(&frame),
            Ok(VescReadOnlyStreamResult::Replies {
                replies: expected_replies,
                malformed_frames: false,
            })
        );
    }

    #[test]
    fn stream_decoder_decodes_one_byte_at_a_time_like_complete_frame_decoder() {
        let frame = selective_values_frame();
        let expected = VescReadOnlyCodec::decode_reply(&frame).expect("fixture decodes");
        let mut decoder = VescReadOnlyStreamDecoder::new();
        let mut replies = ArrayVec::<VescReadOnlyReply, VESC_MAX_STREAM_REPLIES>::new();

        for byte in frame {
            let feed_result = decoder
                .feed_result(&[byte])
                .expect("single-byte feed succeeds");
            if let VescReadOnlyStreamResult::Replies {
                replies: feed_replies,
                ..
            } = feed_result
            {
                for reply in feed_replies {
                    replies.try_push(reply).expect("fixture emits one reply");
                }
            }
        }

        assert_eq!(replies.as_slice(), &[expected]);
    }

    #[test]
    fn stream_decoder_decodes_arbitrary_chunks_and_multiple_replies() {
        let values_frame = selective_values_frame();
        let stats_frame = stats_frame();
        let expected_values =
            VescReadOnlyCodec::decode_reply(&values_frame).expect("values decode");
        let expected_stats = VescReadOnlyCodec::decode_reply(&stats_frame).expect("stats decode");
        let mut decoder = VescReadOnlyStreamDecoder::new();
        let mut input = ArrayVec::<u8, 128>::new();
        input
            .try_extend_from_slice(&values_frame)
            .expect("values fit");
        input
            .try_extend_from_slice(&stats_frame)
            .expect("stats fit");
        let mut replies = ArrayVec::<VescReadOnlyReply, VESC_MAX_STREAM_REPLIES>::new();

        for chunk in input.chunks(7) {
            let feed_result = decoder.feed_result(chunk).expect("chunk feed succeeds");
            if let VescReadOnlyStreamResult::Replies {
                replies: feed_replies,
                ..
            } = feed_result
            {
                for reply in feed_replies {
                    replies
                        .try_push(reply)
                        .expect("fixture emits bounded replies");
                }
            }
        }

        assert_eq!(replies.as_slice(), &[expected_values, expected_stats]);
    }

    #[test]
    fn stream_decoder_consumes_semantically_invalid_frame_before_following_frame() {
        let invalid = stats_power_avg_frame(f32::NAN);
        let valid = stats_power_avg_frame(1.0);
        let expected = VescReadOnlyCodec::decode_reply(&valid).expect("valid stats decode");
        let mut decoder = VescReadOnlyStreamDecoder::new();

        assert_eq!(
            decoder.feed_result(&invalid),
            Err(VescCodecError::DecodeFailed)
        );
        assert_eq!(
            decoder
                .feed_result(&valid)
                .expect("following frame decodes")
                .into_replies()
                .as_slice(),
            &[expected]
        );
    }

    #[test]
    fn stream_decoder_emits_following_frame_after_invalid_frame_in_same_feed() {
        let invalid = stats_power_avg_frame(f32::INFINITY);
        let valid = stats_power_avg_frame(1.0);
        let expected = VescReadOnlyCodec::decode_reply(&valid).expect("valid stats decode");
        let mut input = ArrayVec::<u8, VESC_MAX_FRAME_LEN>::new();
        input
            .try_extend_from_slice(&invalid)
            .expect("invalid frame fits");
        input
            .try_extend_from_slice(&valid)
            .expect("valid frame fits");
        let mut decoder = VescReadOnlyStreamDecoder::new();

        assert_eq!(
            decoder
                .feed_result(&input)
                .expect("following frame decodes")
                .into_replies()
                .as_slice(),
            &[expected]
        );
    }

    #[test]
    fn stream_decoder_recovers_after_bad_checksum_before_valid_frame() {
        let valid = selective_values_frame();
        let mut corrupt = valid;
        let checksum_index = corrupt.len() - 2;
        corrupt[checksum_index] ^= 0xff;
        let mut input = ArrayVec::<u8, 64>::new();
        input.try_extend_from_slice(&corrupt).unwrap();
        input.try_extend_from_slice(&valid).unwrap();
        let mut decoder = VescReadOnlyStreamDecoder::new();

        assert_eq!(
            decoder
                .feed_result(&input)
                .expect("valid frame after bad checksum is still decoded")
                .into_replies()
                .as_slice(),
            &[VescReadOnlyCodec::decode_reply(&valid).unwrap()]
        );
    }

    #[test]
    fn stream_decoder_resynchronizes_after_noise_before_valid_frame() {
        let frame = selective_values_frame();
        let mut input = ArrayVec::<u8, 64>::new();
        input.push(0x99);
        input.try_extend_from_slice(&frame).unwrap();
        let mut decoder = VescReadOnlyStreamDecoder::new();

        let replies = decoder
            .feed_result(&input)
            .expect("noise must not poison the following frame")
            .into_replies();
        assert_eq!(
            replies.as_slice(),
            &[VescReadOnlyCodec::decode_reply(&frame).unwrap()]
        );
    }

    #[test]
    fn stream_decoder_discards_impossible_length_and_recovers() {
        let frame = selective_values_frame();
        let mut input = ArrayVec::<u8, 64>::new();
        input
            .try_extend_from_slice(&[VESC_FRAME_START_LONG, 0xff, 0xff])
            .unwrap();
        input.try_extend_from_slice(&frame).unwrap();
        let mut decoder = VescReadOnlyStreamDecoder::new();

        let replies = decoder
            .feed_result(&input)
            .expect("impossible length must not poison the following frame")
            .into_replies();
        assert_eq!(
            replies.as_slice(),
            &[VescReadOnlyCodec::decode_reply(&frame).unwrap()]
        );
    }

    #[test]
    fn stream_decoder_keeps_replies_after_bounded_batch_is_full() {
        let frame = selective_values_frame();
        let mut input = ArrayVec::<u8, 160>::new();
        for _ in 0..=VESC_MAX_STREAM_REPLIES {
            input.try_extend_from_slice(&frame).unwrap();
        }
        let mut decoder = VescReadOnlyStreamDecoder::new();
        let first = decoder
            .feed_result(&input)
            .expect("first batch")
            .into_replies();
        assert_eq!(first.len(), VESC_MAX_STREAM_REPLIES);
        let second = decoder
            .feed_result(&[])
            .expect("remaining frame")
            .into_replies();
        assert_eq!(
            second.as_slice(),
            &[VescReadOnlyCodec::decode_reply(&frame).unwrap()]
        );

        // Feeding > 2*VESC_MAX_STREAM_REPLIES frames across two non-empty chunks must never lose
        // buffered replies when `replies` becomes full before consuming the newly appended tail.
        let mut decoder2 = VescReadOnlyStreamDecoder::new();
        let mut batch1 = Vec::new();
        for _ in 0..=(2 * VESC_MAX_STREAM_REPLIES) {
            batch1.extend_from_slice(&frame);
        }
        let r1 = decoder2
            .feed_result(&batch1)
            .expect("first full batch")
            .into_replies();
        assert_eq!(r1.len(), VESC_MAX_STREAM_REPLIES);
        let r2 = decoder2
            .feed_result(&frame)
            .expect("second batch preserves tail")
            .into_replies();
        assert_eq!(r2.len(), VESC_MAX_STREAM_REPLIES);
        let r3 = decoder2
            .feed_result(&[])
            .expect("final queued frames")
            .into_replies();
        assert_eq!(r3.len(), 2);
    }

    #[test]
    fn stream_decoder_decodes_live_full_values_over_ble_uart_chunks() {
        let frame = live_full_values_frame();
        let expected =
            VescReadOnlyCodec::decode_reply(frame.as_slice()).expect("live values decode");
        let mut decoder = VescReadOnlyStreamDecoder::new();
        let mut replies = ArrayVec::<VescReadOnlyReply, VESC_MAX_STREAM_REPLIES>::new();

        for chunk in live_full_values_ble_uart_chunks() {
            let feed_result = decoder.feed_result(chunk).expect("chunk feed succeeds");
            if let VescReadOnlyStreamResult::Replies {
                replies: feed_replies,
                ..
            } = feed_result
            {
                for reply in feed_replies {
                    replies
                        .try_push(reply)
                        .expect("fixture emits bounded replies");
                }
            }
        }

        assert_eq!(replies.as_slice(), &[expected]);
    }

    fn selective_values_frame() -> [u8; 28] {
        [
            2, 23, 50, 0, 2, 161, 138, 0, 0, 0, 0, 0, 4, 0, 0, 3, 221, 1, 119, 255, 255, 170, 43,
            0, 20, 45, 58, 3,
        ]
    }

    fn stats_frame() -> [u8; 54] {
        [
            2, 49, 128, 0, 0, 7, 255, 63, 128, 0, 0, 64, 0, 0, 0, 64, 64, 0, 0, 64, 128, 0, 0, 64,
            160, 0, 0, 64, 192, 0, 0, 64, 224, 0, 0, 65, 0, 0, 0, 65, 16, 0, 0, 65, 32, 0, 0, 65,
            48, 0, 0, 213, 206, 3,
        ]
    }

    fn stats_power_avg_frame(value: f32) -> ArrayVec<u8, VESC_MAX_FRAME_LEN> {
        let mut payload = ArrayVec::<u8, VESC_MAX_FRAME_LEN>::new();
        payload.push(VESC_COMM_GET_STATS);
        push_bytes(
            &mut payload,
            &u32::from(VescStatsMask::POWER_AVG.bits()).to_be_bytes(),
        );
        push_bytes(&mut payload, &value.to_bits().to_be_bytes());
        frame_from_payload(&payload)
    }

    const LIVE_FULL_VALUES_CHUNK_0: [u8; 2] = hex_literal::hex!("024a");
    const LIVE_FULL_VALUES_CHUNK_1: [u8; 20] =
        hex_literal::hex!("04010b00ea000000000000000000000000000000");
    const LIVE_FULL_VALUES_CHUNK_2: [u8; 20] =
        hex_literal::hex!("00000000000000026b0000000000000000000000");
    const LIVE_FULL_VALUES_CHUNK_3: [u8; 20] =
        hex_literal::hex!("0000000000fffffffe00000004000036ee861700");
    const LIVE_FULL_VALUES_CHUNK_4: [u8; 14] = hex_literal::hex!("000000000000000007ffffffec00");
    const LIVE_FULL_VALUES_CHUNK_5: [u8; 3] = hex_literal::hex!("e3be03");

    fn live_full_values_ble_uart_chunks() -> [&'static [u8]; 6] {
        [
            &LIVE_FULL_VALUES_CHUNK_0,
            &LIVE_FULL_VALUES_CHUNK_1,
            &LIVE_FULL_VALUES_CHUNK_2,
            &LIVE_FULL_VALUES_CHUNK_3,
            &LIVE_FULL_VALUES_CHUNK_4,
            &LIVE_FULL_VALUES_CHUNK_5,
        ]
    }

    fn live_full_values_frame() -> ArrayVec<u8, VESC_MAX_FRAME_LEN> {
        let mut frame = ArrayVec::new();
        for chunk in live_full_values_ble_uart_chunks() {
            frame
                .try_extend_from_slice(chunk)
                .expect("fixture frame fits");
        }
        frame
    }

    fn motor_config_frame(
        motor_poles: u8,
        gear_ratio: f32,
        wheel_diameter_metres: f32,
        battery_cells: u8,
    ) -> ArrayVec<u8, VESC_MAX_FRAME_LEN> {
        motor_config_frame_with_layout(
            VESC_MCCONF_SIGNATURE,
            VESC_MCCONF_SETUP_OFFSET,
            motor_poles,
            gear_ratio,
            wheel_diameter_metres,
            0,
            battery_cells,
            6.0,
        )
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "The fixture controls fields at their schema-defined wire offsets."
    )]
    fn motor_config_frame_with_layout(
        signature: u32,
        setup_offset: usize,
        motor_poles: u8,
        gear_ratio: f32,
        wheel_diameter_metres: f32,
        battery_type: u8,
        battery_cells: u8,
        battery_capacity_ah: f32,
    ) -> ArrayVec<u8, VESC_MAX_FRAME_LEN> {
        let mut payload = ArrayVec::<u8, VESC_MAX_FRAME_LEN>::new();
        payload.push(VESC_COMM_GET_MCCONF);
        push_bytes(&mut payload, &signature.to_be_bytes());
        pad_to(&mut payload, 1 + setup_offset);
        append_setup_fields(&mut payload, motor_poles, gear_ratio, wheel_diameter_metres);
        payload.push(battery_type);
        payload.push(battery_cells);
        push_bytes(&mut payload, &battery_capacity_ah.to_bits().to_be_bytes());
        frame_from_payload(&payload)
    }

    fn motor_setup_config_frame(
        motor_poles: u8,
        gear_ratio: f32,
        wheel_diameter_metres: f32,
    ) -> ArrayVec<u8, VESC_MAX_FRAME_LEN> {
        let mut payload = ArrayVec::<u8, VESC_MAX_FRAME_LEN>::new();
        payload.push(VESC_COMM_GET_MCCONF_TEMP);
        pad_to(&mut payload, 1 + VESC_MCCONF_TEMP_SETUP_OFFSET);
        append_setup_fields(&mut payload, motor_poles, gear_ratio, wheel_diameter_metres);
        frame_from_payload(&payload)
    }

    fn append_setup_fields(
        payload: &mut ArrayVec<u8, VESC_MAX_FRAME_LEN>,
        motor_poles: u8,
        gear_ratio: f32,
        wheel_diameter_metres: f32,
    ) {
        payload.push(motor_poles);
        push_bytes(payload, &gear_ratio.to_bits().to_be_bytes());
        push_bytes(payload, &wheel_diameter_metres.to_bits().to_be_bytes());
    }

    fn frame_from_payload(payload: &[u8]) -> ArrayVec<u8, VESC_MAX_FRAME_LEN> {
        let mut frame = ArrayVec::<u8, VESC_MAX_FRAME_LEN>::new();
        if payload.len() <= u8::MAX.into() {
            frame.push(VESC_FRAME_START_SHORT);
            frame.push(u8::try_from(payload.len()).expect("short payload length"));
        } else {
            frame.push(VESC_FRAME_START_LONG);
            push_bytes(
                &mut frame,
                &u16::try_from(payload.len())
                    .expect("long payload length")
                    .to_be_bytes(),
            );
        }
        push_bytes(&mut frame, payload);
        push_bytes(&mut frame, &vesc_crc16(payload).to_be_bytes());
        frame.push(VESC_FRAME_END);
        frame
    }

    fn full_values_payload() -> Vec<u8> {
        let mut payload = vec![VESC_COMM_GET_VALUES];
        payload.extend_from_slice(&267_i16.to_be_bytes());
        payload.extend_from_slice(&315_i16.to_be_bytes());
        payload.extend_from_slice(&1_234_i32.to_be_bytes());
        payload.extend_from_slice(&(-456_i32).to_be_bytes());
        payload.extend_from_slice(&111_i32.to_be_bytes());
        payload.extend_from_slice(&(-222_i32).to_be_bytes());
        payload.extend_from_slice(&750_i16.to_be_bytes());
        payload.extend_from_slice(&989_i32.to_be_bytes());
        payload.extend_from_slice(&375_i16.to_be_bytes());
        payload.extend_from_slice(&12_345_i32.to_be_bytes());
        payload.extend_from_slice(&6_789_i32.to_be_bytes());
        payload.extend_from_slice(&543_210_i32.to_be_bytes());
        payload.extend_from_slice(&123_450_i32.to_be_bytes());
        payload.extend_from_slice(&(-2_i32).to_be_bytes());
        payload.extend_from_slice(&4_i32.to_be_bytes());
        payload.push(0);
        payload.extend_from_slice(&1_500_000_i32.to_be_bytes());
        payload.push(7);
        payload.extend_from_slice(&271_i16.to_be_bytes());
        payload.extend_from_slice(&272_i16.to_be_bytes());
        payload.extend_from_slice(&273_i16.to_be_bytes());
        payload.extend_from_slice(&12_345_i32.to_be_bytes());
        payload.extend_from_slice(&(-6_789_i32).to_be_bytes());
        payload.push(3);
        payload
    }

    fn pad_to(payload: &mut ArrayVec<u8, VESC_MAX_FRAME_LEN>, len: usize) {
        while payload.len() < len {
            payload.push(0);
        }
    }

    fn push_bytes(output: &mut ArrayVec<u8, VESC_MAX_FRAME_LEN>, bytes: &[u8]) {
        output
            .try_extend_from_slice(bytes)
            .expect("fixture bytes fit");
    }

    #[test]
    fn preserves_comm_fw_version_hardware_name_and_uuid() {
        let mut payload = vec![VESC_COMM_FW_VERSION, 6, 5];
        payload.extend_from_slice(b"EBMX_X9000\0");
        let expected_uuid = [
            0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef, 0x10, 0x20, 0x30, 0x40,
        ];
        payload.extend_from_slice(&expected_uuid);
        payload.push(0); // pairing_done
        payload.push(2); // test_version_number
        let crc = vesc_crc16(&payload).to_be_bytes();
        let mut frame = vec![VESC_FRAME_START_SHORT, u8::try_from(payload.len()).unwrap()];
        frame.extend_from_slice(&payload);
        frame.extend_from_slice(&crc);
        frame.push(VESC_FRAME_END);

        let mut decoder = VescReadOnlyStreamDecoder::new();
        let res = decoder.feed_result(&frame).expect("decode fw version");
        assert_eq!(res.into_replies().len(), 1);
        let hw = decoder
            .last_hardware_identity()
            .expect("hardware identity must be preserved");
        assert_eq!(hw.major, 6);
        assert_eq!(hw.minor, 5);
        assert_eq!(hw.hardware_name.as_deref(), Some("EBMX_X9000"));
        assert_eq!(hw.uuid, Some(expected_uuid));
        assert_eq!(hw.test_version_number, Some(2));
    }

    #[test]
    fn refuses_extended_24bit_frames_without_oom_or_embedded_short_frame_promotion() {
        // Build a valid short FW_VERSION frame and embed it INSIDE a 04 L:u24BE extended frame.
        let inner_payload = vec![VESC_COMM_FW_VERSION, 6, 2, b'X', 0];
        let inner_crc = vesc_crc16(&inner_payload).to_be_bytes();
        let mut embedded_short = vec![
            VESC_FRAME_START_SHORT,
            u8::try_from(inner_payload.len()).unwrap(),
        ];
        embedded_short.extend_from_slice(&inner_payload);
        embedded_short.extend_from_slice(&inner_crc);
        embedded_short.push(VESC_FRAME_END);

        // Bounded 04 frame carrying the embedded short frame inside its payload.
        let ext_len = u32::try_from(embedded_short.len()).unwrap();
        let ext_len_be = ext_len.to_be_bytes();
        let mut bounded_04 = vec![
            VESC_FRAME_START_EXTENDED_24,
            ext_len_be[1],
            ext_len_be[2],
            ext_len_be[3],
        ];
        bounded_04.extend_from_slice(&embedded_short);
        bounded_04.extend_from_slice(&vesc_crc16(&embedded_short).to_be_bytes());
        bounded_04.push(VESC_FRAME_END);

        let mut decoder = VescReadOnlyStreamDecoder::new();
        let err = decoder.feed_result(&bounded_04);
        assert!(
            err.is_err(),
            "04 L:u24BE frame must be refused without promoting embedded short frame"
        );
        assert_eq!(decoder.last_hardware_identity(), None);

        // Oversized 24-bit length (1 MiB declared) must refuse cleanly without OOM.
        let mut huge_04 = vec![VESC_FRAME_START_EXTENDED_24, 0x10, 0x00, 0x00];
        huge_04.extend_from_slice(&embedded_short);
        let err_huge = decoder.feed_result(&huge_04);
        assert!(err_huge.is_err());
        assert_eq!(decoder.last_hardware_identity(), None);

        // Split oversized 04 frame (within tracked bound) keeps rejecting across feeds
        // and recovers cleanly after the declared frame length.
        let split_payload_len = VESC_MAX_FRAME_LEN + 64;
        let split_len_be = u32::try_from(split_payload_len).unwrap().to_be_bytes();
        let mut split_04 = vec![
            VESC_FRAME_START_EXTENDED_24,
            split_len_be[1],
            split_len_be[2],
            split_len_be[3],
        ];
        split_04.extend_from_slice(&embedded_short);
        split_04.resize(4 + split_payload_len, 0x55);
        split_04.extend_from_slice(&[0x00, 0x00, VESC_FRAME_END]);
        let mut split_decoder = VescReadOnlyStreamDecoder::new();
        assert!(split_decoder.feed_result(&split_04[..4]).is_err());
        assert!(
            split_decoder
                .feed_result(&split_04[4..4 + embedded_short.len()])
                .is_err()
        );
        assert_eq!(split_decoder.last_hardware_identity(), None);
        let mut trailing_plus_reply = split_04[4 + embedded_short.len()..].to_vec();
        trailing_plus_reply.extend_from_slice(&embedded_short);
        match split_decoder.feed_result(&trailing_plus_reply).unwrap() {
            VescReadOnlyStreamResult::Replies {
                replies,
                malformed_frames,
            } => {
                assert!(malformed_frames);
                assert_eq!(replies.len(), 1);
            }
            VescReadOnlyStreamResult::Buffered => panic!("expected following reply"),
        }

        // Bounded 1024-byte 04 frame split at 1010 bytes followed by 14 completion bytes + reply.
        let bounded_payload_len = VESC_MAX_FRAME_LEN - 7;
        let bounded_len_be = u32::try_from(bounded_payload_len).unwrap().to_be_bytes();
        let mut bounded_1024 = vec![
            VESC_FRAME_START_EXTENDED_24,
            bounded_len_be[1],
            bounded_len_be[2],
            bounded_len_be[3],
        ];
        bounded_1024.resize(VESC_MAX_FRAME_LEN - 1, 0x11);
        bounded_1024.push(VESC_FRAME_END);
        let mut full_decoder = VescReadOnlyStreamDecoder::new();
        assert_eq!(
            full_decoder.feed_result(&bounded_1024[..VESC_MAX_FRAME_LEN - 14]),
            Ok(VescReadOnlyStreamResult::Buffered)
        );
        let mut completion_plus_reply = bounded_1024[VESC_MAX_FRAME_LEN - 14..].to_vec();
        completion_plus_reply.extend_from_slice(&embedded_short);
        match full_decoder.feed_result(&completion_plus_reply).unwrap() {
            VescReadOnlyStreamResult::Replies {
                replies,
                malformed_frames,
            } => {
                assert!(malformed_frames);
                assert_eq!(replies.len(), 1);
            }
            VescReadOnlyStreamResult::Buffered => panic!("expected reply after bounded 04"),
        }
    }

    #[test]
    fn validates_254_255_256_byte_envelope_boundaries() {
        // 254-byte payload in 02 short frame -> valid frame_parts
        let p254 = vec![0xaa_u8; 254];
        let mut f254 = vec![VESC_FRAME_START_SHORT, 254];
        f254.extend_from_slice(&p254);
        f254.extend_from_slice(&vesc_crc16(&p254).to_be_bytes());
        f254.push(VESC_FRAME_END);
        assert_eq!(frame_parts(&f254), Ok(Some((2, 254, 259))));

        // 255-byte payload in 02 short frame -> valid frame_parts
        let p255 = vec![0xbb_u8; 255];
        let mut f255_short = vec![VESC_FRAME_START_SHORT, 255];
        f255_short.extend_from_slice(&p255);
        f255_short.extend_from_slice(&vesc_crc16(&p255).to_be_bytes());
        f255_short.push(VESC_FRAME_END);
        assert_eq!(frame_parts(&f255_short), Ok(Some((2, 255, 260))));

        // 255-byte payload in 03 long frame -> valid frame_parts (receiver accepts CRC-valid long form)
        let mut f255_long = vec![VESC_FRAME_START_LONG, 0x00, 0xff];
        f255_long.extend_from_slice(&p255);
        f255_long.extend_from_slice(&vesc_crc16(&p255).to_be_bytes());
        f255_long.push(VESC_FRAME_END);
        assert_eq!(frame_parts(&f255_long), Ok(Some((3, 255, 261))));

        // 256-byte payload in 03 long frame -> valid frame_parts
        let p256 = vec![0xcc_u8; 256];
        let mut f256_long = vec![VESC_FRAME_START_LONG, 0x01, 0x00];
        f256_long.extend_from_slice(&p256);
        f256_long.extend_from_slice(&vesc_crc16(&p256).to_be_bytes());
        f256_long.push(VESC_FRAME_END);
        assert_eq!(frame_parts(&f256_long), Ok(Some((3, 256, 262))));
    }

    #[test]
    fn sony_vtc6_nominal_pack_energy_uses_nominal_cell_voltage() {
        assert_eq!(
            sony_vtc6_nominal_pack_energy(5_000, 20),
            Some(Energy::from_watt_hours(360))
        );
        assert_eq!(sony_vtc6_nominal_pack_energy(1, 1), None);
        assert_eq!(
            sony_vtc6_nominal_pack_energy(u32::MAX, u8::MAX),
            Some(Energy::from_watt_hours(3_942_779_976))
        );
    }
}
