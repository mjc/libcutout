//! Clean-room, read-only Future Motion `Onewheel` legacy GATT telemetry protocol
//! (Original, Plus, and early unencrypted XR hardware revisions).
//!
//! Wire contract:
//! - Primary GATT Service: `e659f300-ea98-11e3-ac10-0800200c9a66`.
//! - Read-only characteristics under `e659f3xx-ea98-11e3-ac10-0800200c9a66`:
//!   hardware revision (`f318`), firmware revision (`f311`), battery remaining (`f303`),
//!   battery voltage (`f316`), controller/motor temperatures (`f310`), battery temp (`f315`),
//!   current (`f312`), speed RPM (`f30b`), trip (`f30a`), lifetime odometer (`f319`),
//!   pitch/roll/yaw (`f307`/`f308`/`f309`), status/error (`f30f`), battery cells (`f31b`).
//! - Locked-board guard: later firmware returns all-zero `[0x00, 0x00]` telemetry reads
//!   until challenge-response unlock completes. This codec detects locked/handshake-gated
//!   boards and transitions to [`OnewheelAccessState::AuthRequired`] instead of emitting
//!   bogus `0 V` or `0%` battery telemetry.
//! - Strictly read-only: NEVER writes to `f311` (handshake), `f302` (ride mode), or `f30c`.

use cutout_core::{
    Angle, BatteryCurrent, BatteryLevel, Capabilities, DeviceEvent, FootpadContactObservation,
    FootpadContactState, FootpadTelemetryPatch, GattChannel, MonotonicTimestamp, SessionOutput,
    TelemetryDelta, Temperature, VehicleKind, Voltage,
};

use crate::protocols::{ProtocolEndpointRole, ReadOnlyProtocolCodec, source_verified, wire};

/// Helper constructing an `e659f3xx-ea98-11e3-ac10-0800200c9a66` channel constant.
const fn fm_uuid(byte3: u8) -> GattChannel {
    GattChannel::from_bytes([
        0xe6, 0x59, 0xf3, byte3, 0xea, 0x98, 0x11, 0xe3, 0xac, 0x10, 0x08, 0x00, 0x20, 0x0c, 0x9a,
        0x66,
    ])
}

/// Primary Future Motion `Onewheel` GATT service (`e659f300-...`).
pub const ONEWHEEL_FM_SERVICE_CHANNEL: GattChannel = fm_uuid(0x00);
/// Battery remaining percentage characteristic (`...f303`).
pub const ONEWHEEL_FM_BATTERY_REMAINING_CHANNEL: GattChannel = fm_uuid(0x03);
/// Pitch characteristic (`...f307`).
pub const ONEWHEEL_FM_PITCH_CHANNEL: GattChannel = fm_uuid(0x07);
/// Roll characteristic (`...f308`).
pub const ONEWHEEL_FM_ROLL_CHANNEL: GattChannel = fm_uuid(0x08);
/// Yaw characteristic (`...f309`).
pub const ONEWHEEL_FM_YAW_CHANNEL: GattChannel = fm_uuid(0x09);
/// Trip odometer characteristic (`...f30a`).
pub const ONEWHEEL_FM_TRIP_ODOMETER_CHANNEL: GattChannel = fm_uuid(0x0a);
/// Speed RPM characteristic (`...f30b`).
pub const ONEWHEEL_FM_SPEED_RPM_CHANNEL: GattChannel = fm_uuid(0x0b);
/// Status / error bitmask characteristic (`...f30f`).
pub const ONEWHEEL_FM_STATUS_ERROR_CHANNEL: GattChannel = fm_uuid(0x0f);
/// Controller and motor temperature characteristic (`...f310`).
pub const ONEWHEEL_FM_TEMPERATURES_CHANNEL: GattChannel = fm_uuid(0x10);
/// Firmware revision characteristic (`...f311`, read-only).
pub const ONEWHEEL_FM_FIRMWARE_REV_CHANNEL: GattChannel = fm_uuid(0x11);
/// Current amps characteristic (`...f312`).
pub const ONEWHEEL_FM_CURRENT_CHANNEL: GattChannel = fm_uuid(0x12);
/// Battery temperature characteristic (`...f315`).
pub const ONEWHEEL_FM_BATTERY_TEMP_CHANNEL: GattChannel = fm_uuid(0x15);
/// Battery voltage characteristic (`...f316`).
pub const ONEWHEEL_FM_BATTERY_VOLTAGE_CHANNEL: GattChannel = fm_uuid(0x16);
/// Hardware revision characteristic (`...f318`).
pub const ONEWHEEL_FM_HARDWARE_REV_CHANNEL: GattChannel = fm_uuid(0x18);
/// Lifetime odometer characteristic (`...f319`).
pub const ONEWHEEL_FM_LIFETIME_ODOMETER_CHANNEL: GattChannel = fm_uuid(0x19);
/// Individual battery cell voltage characteristic (`...f31b`).
pub const ONEWHEEL_FM_BATTERY_CELLS_CHANNEL: GattChannel = fm_uuid(0x1b);

const SUBSCRIBE_CHANNELS: &[GattChannel] = &[
    ONEWHEEL_FM_HARDWARE_REV_CHANNEL,
    ONEWHEEL_FM_FIRMWARE_REV_CHANNEL,
    ONEWHEEL_FM_BATTERY_REMAINING_CHANNEL,
    ONEWHEEL_FM_BATTERY_VOLTAGE_CHANNEL,
    ONEWHEEL_FM_TEMPERATURES_CHANNEL,
    ONEWHEEL_FM_BATTERY_TEMP_CHANNEL,
    ONEWHEEL_FM_CURRENT_CHANNEL,
    ONEWHEEL_FM_SPEED_RPM_CHANNEL,
    ONEWHEEL_FM_PITCH_CHANNEL,
    ONEWHEEL_FM_ROLL_CHANNEL,
    ONEWHEEL_FM_STATUS_ERROR_CHANNEL,
    ONEWHEEL_FM_BATTERY_CELLS_CHANNEL,
];

/// Chemistry / generation era derived from hardware revision (`f318`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OnewheelGeneration {
    /// Original (16S LFP, hw < 3000).
    OriginalLfp,
    /// Plus (16S LFP, hw 3000..=3999).
    PlusLfp,
    /// XR (15S NMC, hw 4000..=4999).
    XrNmc,
    /// Pint / Pint X (15S NMC, hw 5000..=5999, handshake-gated).
    PintNmc,
    /// GT / GT-S (18S+ NMC, hw 6000..=6999, handshake-gated).
    GtNmc,
    /// Unrecognized hardware revision preserved verbatim.
    Unknown(u16),
}

impl OnewheelGeneration {
    /// Classifies a Future Motion hardware revision integer without guessing a single curve.
    #[must_use]
    pub const fn from_hardware_rev(rev: u16) -> Self {
        match rev {
            1..=2999 => Self::OriginalLfp,
            3000..=3999 => Self::PlusLfp,
            4000..=4999 => Self::XrNmc,
            5000..=5999 => Self::PintNmc,
            6000..=6999 => Self::GtNmc,
            other => Self::Unknown(other),
        }
    }

    /// Returns whether this hardware/firmware pairing requires a Gemini/handshake unlock.
    #[must_use]
    pub const fn requires_handshake(self, firmware_rev: Option<u16>) -> bool {
        match self {
            Self::PintNmc | Self::GtNmc => true,
            Self::XrNmc => match firmware_rev {
                Some(fw) => fw >= 4144,
                None => false,
            },
            Self::OriginalLfp | Self::PlusLfp | Self::Unknown(_) => false,
        }
    }
}

/// Telemetry access state distinguishing legacy unencrypted boards from locked boards.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OnewheelAccessState {
    /// No revision or coherent non-zero reading observed yet.
    Unknown,
    /// Legacy unencrypted board producing coherent telemetry.
    Unlocked,
    /// Board requires handshake unlock (firmware-gated or zero-filled locked reads).
    AuthRequired,
}

/// Read-only Future Motion `Onewheel` legacy GATT codec.
#[derive(Clone, Debug)]
pub struct OnewheelFmCodec {
    hardware_rev: Option<u16>,
    firmware_rev: Option<u16>,
    access_state: OnewheelAccessState,
    last_rpm: Option<u16>,
    last_trip_revs: Option<u16>,
    last_lifetime_raw: Option<u16>,
    last_cell_mv: Option<(u8, u16)>,
}

impl Default for OnewheelFmCodec {
    fn default() -> Self {
        Self {
            hardware_rev: None,
            firmware_rev: None,
            access_state: OnewheelAccessState::Unknown,
            last_rpm: None,
            last_trip_revs: None,
            last_lifetime_raw: None,
            last_cell_mv: None,
        }
    }
}

impl OnewheelFmCodec {
    /// Returns the observed hardware generation, if `f318` has been read.
    #[must_use]
    pub fn generation(&self) -> Option<OnewheelGeneration> {
        self.hardware_rev.map(OnewheelGeneration::from_hardware_rev)
    }

    /// Returns the observed firmware revision (`f311`), if read.
    #[must_use]
    pub const fn firmware_rev(&self) -> Option<u16> {
        self.firmware_rev
    }

    /// Returns the current telemetry access state (`Unknown`, `Unlocked`, or `AuthRequired`).
    #[must_use]
    pub const fn access_state(&self) -> OnewheelAccessState {
        self.access_state
    }

    /// Returns the most recently observed motor speed RPM (`f30b`).
    #[must_use]
    pub const fn last_rpm(&self) -> Option<u16> {
        self.last_rpm
    }

    /// Returns the most recently observed cell voltage sample `(cell_index, millivolts)`.
    #[must_use]
    pub const fn last_cell_mv(&self) -> Option<(u8, u16)> {
        self.last_cell_mv
    }

    fn update_lock_status(&mut self) {
        if let Some(generation) = self.generation()
            && generation.requires_handshake(self.firmware_rev)
        {
            self.access_state = OnewheelAccessState::AuthRequired;
        }
    }
}

impl ReadOnlyProtocolCodec for OnewheelFmCodec {
    fn identified_pack_energy(&self, series_cells: Option<u16>) -> Option<cutout_core::Energy> {
        if self.access_state() != OnewheelAccessState::Unlocked {
            return None;
        }
        let model = match self.generation()? {
            OnewheelGeneration::OriginalLfp => "Onewheel Original",
            OnewheelGeneration::PlusLfp => "Onewheel+",
            OnewheelGeneration::XrNmc => "Onewheel+ XR",
            OnewheelGeneration::PintNmc
            | OnewheelGeneration::GtNmc
            | OnewheelGeneration::Unknown(_) => return None,
        };
        crate::stock_pack_capacity_wh_for_identity("Future Motion", model, series_cells, None)
            .map(cutout_core::Energy::from_watt_hours)
    }

    fn protocol_id(&self) -> &'static str {
        "onewheel-fm-legacy"
    }

    fn display_name(&self) -> &'static str {
        "Future Motion Onewheel Legacy GATT"
    }

    fn endpoint_role(&self) -> ProtocolEndpointRole {
        ProtocolEndpointRole::WholeVehicle
    }

    fn inherent_vehicle_kind(&self) -> Option<VehicleKind> {
        Some(VehicleKind::Onewheel)
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities::default()
    }

    fn subscribe_channels(&self) -> &'static [GattChannel] {
        SUBSCRIBE_CHANNELS
    }

    fn reset(&mut self) {
        *self = Self::default();
    }

    fn ingest_notification(
        &mut self,
        channel: GattChannel,
        service: Option<GattChannel>,
        bytes: &[u8],
        monotonic_ms: MonotonicTimestamp,
        output: &mut Vec<SessionOutput>,
    ) {
        if let Some(svc) = service
            && svc != ONEWHEEL_FM_SERVICE_CHANNEL
        {
            return;
        }
        if bytes.len() < 2 {
            return;
        }
        let Some(raw_be) = wire::be_u16(bytes, 0) else {
            return;
        };

        if channel == ONEWHEEL_FM_HARDWARE_REV_CHANNEL {
            self.hardware_rev = Some(raw_be);
            self.update_lock_status();
            return;
        }
        if channel == ONEWHEEL_FM_FIRMWARE_REV_CHANNEL {
            self.firmware_rev = Some(raw_be);
            self.update_lock_status();
            return;
        }
        if self.access_state == OnewheelAccessState::AuthRequired {
            return;
        }

        // Guard against locked boards emitting all-zero voltage / battery / temp reads.
        // Zero battery percentage or temperature can legitimately appear provisionally on
        // pre-handshake firmware (e.g. HW 4208 / FW 4134), so suppress without permanently locking
        // unless pack voltage itself is still locked at 0.0 V.
        if self.access_state != OnewheelAccessState::Unlocked && bytes.iter().all(|&b| b == 0) {
            if channel == ONEWHEEL_FM_BATTERY_VOLTAGE_CHANNEL {
                self.access_state = OnewheelAccessState::AuthRequired;
                return;
            }
            if channel == ONEWHEEL_FM_BATTERY_REMAINING_CHANNEL
                || channel == ONEWHEEL_FM_TEMPERATURES_CHANNEL
                || channel == ONEWHEEL_FM_BATTERY_TEMP_CHANNEL
                || channel == ONEWHEEL_FM_CURRENT_CHANNEL
                || channel == ONEWHEEL_FM_PITCH_CHANNEL
                || channel == ONEWHEEL_FM_ROLL_CHANNEL
                || channel == ONEWHEEL_FM_STATUS_ERROR_CHANNEL
            {
                return;
            }
        }

        if let Some(delta) =
            self.apply_telemetry_characteristic(channel, bytes, raw_be, monotonic_ms)
        {
            output.push(SessionOutput::Event(DeviceEvent::Telemetry(delta)));
        }
    }
}

impl OnewheelFmCodec {
    fn apply_telemetry_characteristic(
        &mut self,
        channel: GattChannel,
        bytes: &[u8],
        raw_be: u16,
        monotonic_ms: MonotonicTimestamp,
    ) -> Option<TelemetryDelta> {
        let mut delta = TelemetryDelta::empty(monotonic_ms);
        if channel == ONEWHEEL_FM_BATTERY_VOLTAGE_CHANNEL {
            self.access_state = OnewheelAccessState::Unlocked;
            delta.voltage = Some(source_verified(Voltage::from_millivolts(
                i32::from(raw_be).saturating_mul(100),
            )));
            return Some(delta);
        }
        if channel == ONEWHEEL_FM_BATTERY_REMAINING_CHANNEL {
            let pct_byte = bytes.get(1).copied().unwrap_or(0);
            let level = BatteryLevel::try_from_percent(pct_byte)?;
            self.access_state = OnewheelAccessState::Unlocked;
            delta.battery_level_reported = Some(source_verified(level));
            return Some(delta);
        }
        if channel == ONEWHEEL_FM_TEMPERATURES_CHANNEL {
            self.access_state = OnewheelAccessState::Unlocked;
            let ctrl_c = i32::from(bytes.first().copied().unwrap_or(0));
            let motor_c = i32::from(bytes.get(1).copied().unwrap_or(0));
            delta.controller_temperature = Some(source_verified(Temperature::from_millicelsius(
                ctrl_c.saturating_mul(1_000),
            )));
            delta.motor_temperature = Some(source_verified(Temperature::from_millicelsius(
                motor_c.saturating_mul(1_000),
            )));
            return Some(delta);
        }
        if channel == ONEWHEEL_FM_BATTERY_TEMP_CHANNEL {
            let batt_c = i32::from(bytes.get(1).copied().unwrap_or(0));
            delta.battery_temperature = Some(source_verified(Temperature::from_millicelsius(
                batt_c.saturating_mul(1_000),
            )));
            return Some(delta);
        }
        if channel == ONEWHEEL_FM_CURRENT_CHANNEL {
            let ma = u32::from(raw_be).saturating_mul(10);
            delta.battery_current = Some(source_verified(BatteryCurrent::unknown(ma)));
            return Some(delta);
        }
        if channel == ONEWHEEL_FM_PITCH_CHANNEL {
            let mdeg = i32::from(wire::be_i16(bytes, 0).unwrap_or(0)).saturating_mul(100);
            delta.pitch = Some(source_verified(Angle::from_millidegrees(mdeg)));
            return Some(delta);
        }
        if channel == ONEWHEEL_FM_ROLL_CHANNEL {
            let mdeg = i32::from(wire::be_i16(bytes, 0).unwrap_or(0)).saturating_mul(100);
            delta.roll = Some(source_verified(Angle::from_millidegrees(mdeg)));
            return Some(delta);
        }
        if channel == ONEWHEEL_FM_STATUS_ERROR_CHANNEL {
            let status = bytes.first().copied().unwrap_or(0);
            let left = (status & 0x02) != 0;
            let right = (status & 0x04) != 0;
            let contact_state = match (left, right) {
                (false, false) => Some(FootpadContactState::None),
                (true, false) => Some(FootpadContactState::Left),
                (false, true) => Some(FootpadContactState::Right),
                (true, true) => Some(FootpadContactState::Both),
            };
            delta.footpad = Some(FootpadTelemetryPatch {
                contact: Some(FootpadContactObservation {
                    state: status,
                    contact_state,
                }),
                adc1: None,
                adc2: None,
            });
            return Some(delta);
        }
        if channel == ONEWHEEL_FM_SPEED_RPM_CHANNEL {
            self.last_rpm = Some(raw_be);
        } else if channel == ONEWHEEL_FM_TRIP_ODOMETER_CHANNEL {
            self.last_trip_revs = Some(raw_be);
        } else if channel == ONEWHEEL_FM_LIFETIME_ODOMETER_CHANNEL {
            self.last_lifetime_raw = Some(raw_be);
        } else if channel == ONEWHEEL_FM_BATTERY_CELLS_CHANNEL {
            let cell_idx = bytes.first().copied().unwrap_or(0);
            let cell_mv = u16::from(bytes.get(1).copied().unwrap_or(0)).saturating_mul(20);
            if cell_mv > 0 {
                self.last_cell_mv = Some((cell_idx, cell_mv));
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocols::GenericReadOnlySession;
    use cutout_core::{
        ControlRefusalReason, DeviceCommand, LightState, ProtocolSession, SessionInput,
    };

    #[test]
    fn legacy_unencrypted_plus_and_early_xr_decode_telemetry_without_writes() {
        let mut codec = OnewheelFmCodec::default();
        let mut out = Vec::new();
        // Hardware 4208 (Early XR NMC), Firmware 4134 (pre-handshake)
        codec.ingest_notification(
            ONEWHEEL_FM_HARDWARE_REV_CHANNEL,
            Some(ONEWHEEL_FM_SERVICE_CHANNEL),
            &4208_u16.to_be_bytes(),
            MonotonicTimestamp::new(10),
            &mut out,
        );
        codec.ingest_notification(
            ONEWHEEL_FM_FIRMWARE_REV_CHANNEL,
            Some(ONEWHEEL_FM_SERVICE_CHANNEL),
            &4134_u16.to_be_bytes(),
            MonotonicTimestamp::new(11),
            &mut out,
        );
        assert_eq!(codec.generation(), Some(OnewheelGeneration::XrNmc));
        assert_eq!(codec.access_state(), OnewheelAccessState::Unknown);
        assert_eq!(codec.identified_pack_energy(None), None);

        // Voltage 61.8 V -> 618 (0.1 V)
        codec.ingest_notification(
            ONEWHEEL_FM_BATTERY_VOLTAGE_CHANNEL,
            Some(ONEWHEEL_FM_SERVICE_CHANNEL),
            &618_u16.to_be_bytes(),
            MonotonicTimestamp::new(20),
            &mut out,
        );
        // Battery 88%
        codec.ingest_notification(
            ONEWHEEL_FM_BATTERY_REMAINING_CHANNEL,
            Some(ONEWHEEL_FM_SERVICE_CHANNEL),
            &[0x00, 88],
            MonotonicTimestamp::new(21),
            &mut out,
        );
        // Temps: ctrl 32 C, motor 40 C
        codec.ingest_notification(
            ONEWHEEL_FM_TEMPERATURES_CHANNEL,
            Some(ONEWHEEL_FM_SERVICE_CHANNEL),
            &[32, 40],
            MonotonicTimestamp::new(22),
            &mut out,
        );
        assert_eq!(codec.access_state(), OnewheelAccessState::Unlocked);
        assert_eq!(
            codec.identified_pack_energy(None),
            Some(cutout_core::Energy::from_watt_hours(324))
        );
        assert_eq!(out.len(), 3);

        // Verify read-only session refuses write/control commands.
        let mut session = GenericReadOnlySession::<OnewheelFmCodec>::default();
        let mut cmd_out = Vec::new();
        session.handle(
            SessionInput::Command(DeviceCommand::SetLights(LightState::On)),
            &mut cmd_out,
        );
        assert!(matches!(
            cmd_out.first(),
            Some(SessionOutput::Event(DeviceEvent::ControlRefusal(r)))
                if r.reason == ControlRefusalReason::UnsupportedCommand
        ));
    }

    #[test]
    fn locked_all_zero_reads_report_auth_required_never_bogus_zero_telemetry() {
        let mut codec = OnewheelFmCodec::default();
        let mut out = Vec::new();
        // Locked board returning 0x0000 on voltage and battery remaining.
        codec.ingest_notification(
            ONEWHEEL_FM_BATTERY_VOLTAGE_CHANNEL,
            Some(ONEWHEEL_FM_SERVICE_CHANNEL),
            &[0x00, 0x00],
            MonotonicTimestamp::new(10),
            &mut out,
        );
        codec.ingest_notification(
            ONEWHEEL_FM_BATTERY_REMAINING_CHANNEL,
            Some(ONEWHEEL_FM_SERVICE_CHANNEL),
            &[0x00, 0x00],
            MonotonicTimestamp::new(11),
            &mut out,
        );
        assert_eq!(codec.access_state(), OnewheelAccessState::AuthRequired);
        assert_eq!(
            out.len(),
            0,
            "locked zero reads must never emit bogus 0 V or 0% SOC telemetry"
        );
    }

    #[test]
    fn handshake_gated_firmware_marks_auth_required() {
        let mut codec = OnewheelFmCodec::default();
        let mut out = Vec::new();
        // Hardware 4210 (XR), Firmware 4150 (handshake-gated)
        codec.ingest_notification(
            ONEWHEEL_FM_HARDWARE_REV_CHANNEL,
            Some(ONEWHEEL_FM_SERVICE_CHANNEL),
            &4210_u16.to_be_bytes(),
            MonotonicTimestamp::new(10),
            &mut out,
        );
        codec.ingest_notification(
            ONEWHEEL_FM_FIRMWARE_REV_CHANNEL,
            Some(ONEWHEEL_FM_SERVICE_CHANNEL),
            &4150_u16.to_be_bytes(),
            MonotonicTimestamp::new(11),
            &mut out,
        );
        assert_eq!(codec.access_state(), OnewheelAccessState::AuthRequired);
        // Even non-zero bytes after AuthRequired are suppressed until unlocked.
        codec.ingest_notification(
            ONEWHEEL_FM_BATTERY_VOLTAGE_CHANNEL,
            Some(ONEWHEEL_FM_SERVICE_CHANNEL),
            &600_u16.to_be_bytes(),
            MonotonicTimestamp::new(12),
            &mut out,
        );
        assert_eq!(out.len(), 0);
    }

    #[test]
    fn provisional_zero_soc_or_temp_on_unlocked_firmware_does_not_lock_out_voltage() {
        let mut codec = OnewheelFmCodec::default();
        let mut out = Vec::new();
        codec.ingest_notification(
            ONEWHEEL_FM_HARDWARE_REV_CHANNEL,
            Some(ONEWHEEL_FM_SERVICE_CHANNEL),
            &4208_u16.to_be_bytes(),
            MonotonicTimestamp::new(10),
            &mut out,
        );
        codec.ingest_notification(
            ONEWHEEL_FM_FIRMWARE_REV_CHANNEL,
            Some(ONEWHEEL_FM_SERVICE_CHANNEL),
            &4134_u16.to_be_bytes(),
            MonotonicTimestamp::new(11),
            &mut out,
        );
        codec.ingest_notification(
            ONEWHEEL_FM_BATTERY_REMAINING_CHANNEL,
            Some(ONEWHEEL_FM_SERVICE_CHANNEL),
            &[0x00, 0x00],
            MonotonicTimestamp::new(12),
            &mut out,
        );
        codec.ingest_notification(
            ONEWHEEL_FM_TEMPERATURES_CHANNEL,
            Some(ONEWHEEL_FM_SERVICE_CHANNEL),
            &[0x00, 0x00],
            MonotonicTimestamp::new(13),
            &mut out,
        );
        assert_eq!(out.len(), 0);
        assert_eq!(codec.access_state(), OnewheelAccessState::Unknown);

        codec.ingest_notification(
            ONEWHEEL_FM_BATTERY_VOLTAGE_CHANNEL,
            Some(ONEWHEEL_FM_SERVICE_CHANNEL),
            &600_u16.to_be_bytes(),
            MonotonicTimestamp::new(14),
            &mut out,
        );
        assert_eq!(codec.access_state(), OnewheelAccessState::Unlocked);
        assert_eq!(out.len(), 1);
    }

    #[test]
    fn all_zero_secondary_channels_are_suppressed_before_unlock() {
        let mut codec = OnewheelFmCodec::default();
        let mut out = Vec::new();
        for channel in [
            ONEWHEEL_FM_BATTERY_TEMP_CHANNEL,
            ONEWHEEL_FM_CURRENT_CHANNEL,
            ONEWHEEL_FM_PITCH_CHANNEL,
            ONEWHEEL_FM_ROLL_CHANNEL,
            ONEWHEEL_FM_STATUS_ERROR_CHANNEL,
        ] {
            codec.ingest_notification(
                channel,
                Some(ONEWHEEL_FM_SERVICE_CHANNEL),
                &[0x00, 0x00],
                MonotonicTimestamp::new(10),
                &mut out,
            );
        }
        assert_eq!(out.len(), 0);
        assert_eq!(codec.access_state(), OnewheelAccessState::Unknown);
    }
}
