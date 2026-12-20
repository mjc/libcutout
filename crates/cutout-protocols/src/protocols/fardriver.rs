//! Clean-room, read-only `FarDriver` / `Nanjing` motor controller binary protocol codec.
//!
//! Wire contract:
//! - Envelope: fixed 16-byte binary record: `[0] = 0xAA`, `[1] = header`, `[2..14] = data[12]`,
//!   `[14..16] = crc16_fardriver` (LE `u16`, reflected poly `0xA001`, init `0x7F3C`, xorout `0x0000`)
//!   computed over bytes `[0..14)`.
//! - Header byte: `flags = (header & 0xC0) >> 6`, `id = header & 0x3F`.
//!   Controller RX telemetry frames set `flags == 2` (`header & 0xC0 == 0x80`). Host write echoes
//!   (`flags == 1` / `0x40`) and `SysCmd` frames (`flags == 3` / `0xC0`) are ignored by the codec.
//! - Flash address mapping: `id` indexes the 55-entry [`FLASH_READ_ADDR`] table. Repeating IDs
//!   for `0xE2`, `0xE8`, and `0xEE` map to the same flash address.
//! - Endpoint contract: [`ProtocolEndpointRole::Controller`] with `inherent_vehicle_kind() == None`,
//!   bound to BLE `(0xFFE0, 0xFFEC)`.
//! - `AddrD0` (`0xD0`, ID `47`) wheel-geometry byte offsets are not yet hardware-capture verified,
//!   so `AddrE2.MeasureSpeed` is cached in codec state without emitting road speed.

use cutout_core::{
    BatteryCurrent, BatteryLevel, Capabilities, DeviceEvent, GattChannel, Measured,
    MonotonicTimestamp, PhaseCurrent, Power, SessionOutput, TelemetryDelta, Temperature,
    VehicleKind, Voltage,
};

use crate::NotificationBufferState;

use crate::protocols::stream::{BoundedStreamBuffer, FrameScan};
use crate::protocols::{
    ProtocolEndpointRole, ReadOnlyProtocolCodec, current_from_positive_discharge_ma,
    source_verified, wire,
};
use crate::wire_crc::crc16_fardriver;

/// Live BLE `FFE0` service UUID for `FarDriver` / `Nanjing` controllers.
pub const FARDRIVER_SERVICE_CHANNEL: GattChannel = crate::gatt::FARDRIVER_SERVICE_CHANNEL;

/// Live BLE `FFEC` data characteristic UUID for `FarDriver` / `Nanjing` controllers.
pub const FARDRIVER_DATA_CHANNEL: GattChannel = crate::gatt::FARDRIVER_DATA_CHANNEL;

/// Stream channel alias preserving the prior export name while binding to `0xFFEC`.
pub const FARDRIVER_STREAM_CHANNEL: GattChannel = FARDRIVER_DATA_CHANNEL;

/// Upper two header bits identifying controller-to-host RX telemetry (`flags == 2`).
pub const FARDRIVER_RX_FLAGS: u8 = 0x80;

/// 55-entry `FarDriver` `flash_read_addr` table mapping 6-bit record IDs (`0..55`) to flash addresses.
pub const FLASH_READ_ADDR: [u8; 55] = [
    0xE2, 0xE8, 0xEE, 0x00, 0x06, 0x0C, 0x12, 0xE2, 0xE8, 0xEE, 0x18, 0x1E, 0x24, 0x2A, 0xE2, 0xE8,
    0xEE, 0x30, 0x5D, 0x63, 0x69, 0xE2, 0xE8, 0xEE, 0x7C, 0x82, 0x88, 0x8E, 0xE2, 0xE8, 0xEE, 0x94,
    0x9A, 0xA0, 0xA6, 0xE2, 0xE8, 0xEE, 0xAC, 0xB2, 0xB8, 0xBE, 0xE2, 0xE8, 0xEE, 0xC4, 0xCA, 0xD0,
    0xE2, 0xE8, 0xEE, 0xD6, 0xDC, 0xF4, 0xFA,
];

const SUBSCRIBE_CHANNELS: &[GattChannel] = &[FARDRIVER_DATA_CHANNEL];
const FRAME_LEN: usize = 16;
const MAGIC_HEAD: u8 = 0xaa;
const HEADER_FLAGS_MASK: u8 = 0xc0;
const RECORD_ID_MASK: u8 = 0x3f;
const MAX_BUFFER_LEN: usize = 256;

const FLASH_ADDR_MOTION: u8 = 0xe2;
const FLASH_ADDR_ELECTRICAL: u8 = 0xe8;
const FLASH_ADDR_PHASE_CURRENTS: u8 = 0xee;
const FLASH_ADDR_CONTROLLER_TEMP: u8 = 0xd6;
const FLASH_ADDR_MOTOR_AND_BATTERY: u8 = 0xf4;

/// Maps a 6-bit `FarDriver` record ID (`0..55`) to its flash address in [`FLASH_READ_ADDR`].
#[must_use]
pub const fn flash_address_for_record_id(id: u8) -> Option<u8> {
    let idx = id as usize;
    if idx < FLASH_READ_ADDR.len() {
        #[expect(
            clippy::indexing_slicing,
            reason = "idx is bounds-checked against FLASH_READ_ADDR.len() in const fn"
        )]
        Some(FLASH_READ_ADDR[idx])
    } else {
        None
    }
}

/// Validated 16-byte `FarDriver` binary record.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FarDriverRecord {
    /// Raw header byte at offset 1.
    pub header: u8,
    /// Record ID (`header & 0x3F`).
    pub id: u8,
    /// 12-byte record payload from offsets `2..14`.
    pub data: [u8; 12],
}

impl FarDriverRecord {
    /// Parses one complete 16-byte `FarDriver` record verifying `0xAA` and `crc16_fardriver` LE.
    #[must_use]
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() != FRAME_LEN || *bytes.first()? != MAGIC_HEAD {
            return None;
        }
        let body = bytes.get(..14)?;
        let stored_crc = wire::le_u16(bytes, 14)?;
        if crc16_fardriver(body) != stored_crc {
            return None;
        }
        let header = *bytes.get(1)?;
        let data: [u8; 12] = bytes.get(2..14)?.try_into().ok()?;
        Some(Self {
            header,
            id: header & RECORD_ID_MASK,
            data,
        })
    }

    /// Encodes a 16-byte `FarDriver` record with `crc16_fardriver` LE.
    #[must_use]
    pub fn encode(header: u8, data: [u8; 12]) -> [u8; FRAME_LEN] {
        let mut frame = [0_u8; FRAME_LEN];
        frame[0] = MAGIC_HEAD;
        frame[1] = header;
        frame[2..14].copy_from_slice(&data);
        let crc = crc16_fardriver(&frame[..14]).to_le_bytes();
        frame[14] = crc[0];
        frame[15] = crc[1];
        frame
    }

    /// Returns the 2-bit header direction/frame flags (`(header & 0xC0) >> 6`).
    #[must_use]
    pub const fn flags(self) -> u8 {
        (self.header & HEADER_FLAGS_MASK) >> 6
    }

    /// Returns `true` when this record is a controller-to-host RX telemetry frame (`header & 0xC0 == 0x80`).
    #[must_use]
    pub const fn is_controller_rx(self) -> bool {
        (self.header & HEADER_FLAGS_MASK) == FARDRIVER_RX_FLAGS
    }

    /// Returns the flash address mapped from `self.id` via [`FLASH_READ_ADDR`].
    #[must_use]
    pub const fn flash_address(self) -> Option<u8> {
        flash_address_for_record_id(self.id)
    }
}

/// Zero-allocation streaming reassembler for 16-byte `FarDriver` records.
#[derive(Clone, Debug, Default)]
pub struct FarDriverFrameDecoder {
    buffer: BoundedStreamBuffer<MAX_BUFFER_LEN>,
}

impl FarDriverFrameDecoder {
    /// Discards buffered partial bytes.
    pub fn reset(&mut self) {
        self.buffer.reset();
    }

    /// Returns whether partial notification bytes are currently buffered.
    #[must_use]
    pub fn buffer_state(&self) -> NotificationBufferState {
        self.buffer.buffer_state()
    }

    /// Feeds raw stream bytes and invokes `on_record` for each validated 16-byte record without allocating.
    pub fn feed_bytes(&mut self, bytes: &[u8], on_record: impl FnMut(FarDriverRecord)) {
        self.buffer.feed_with_magic(
            bytes,
            &[MAGIC_HEAD],
            |buf| {
                if buf.len() < FRAME_LEN {
                    return FrameScan::NeedMore;
                }
                let Some(candidate) = buf.get(..FRAME_LEN) else {
                    return FrameScan::Invalid;
                };
                match FarDriverRecord::decode(candidate) {
                    Some(record) => FrameScan::Complete {
                        frame: record,
                        consumed: FRAME_LEN,
                    },
                    None => FrameScan::Invalid,
                }
            },
            on_record,
        );
    }

    /// Feeds raw stream bytes and collects all validated 16-byte records.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<FarDriverRecord> {
        let mut out = Vec::new();
        self.feed_bytes(bytes, |record| out.push(record));
        out
    }
}

/// Decoded `FarDriver` telemetry fields from verified flash-table record addresses.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FarDriverTelemetry {
    /// Flash address `0xE2` (`AddrE2`, IDs `0, 7, 14, 21, 28, 35, 42, 48`): status, errors, modulation, and `MeasureSpeed`.
    Motion {
        /// Raw status byte at data offset `0` (bit 0 `forward`, bit 1 `reverse`, bits `2..=3` `gear`, bit 5 `motion`).
        status_raw: u8,
        /// Function flags byte at data offset `1`.
        function_flags: u8,
        /// Controller error bitfield at data offsets `2..4` (brake on bit 15 / byte `3 & 0x80`).
        error_flags: u16,
        /// PWM modulation byte at data offset `4`.
        pwm_modulation: u8,
        /// Raw `AddrE2.MeasureSpeed` value at data offsets `6..8`.
        measure_speed: u16,
    },
    /// Flash address `0xE8` (`AddrE8`, IDs `1, 8, 15, 22, 29, 36, 43, 49`): pack voltage, signed line current, and throttle depth.
    Electrical {
        /// Pack voltage (`0.1 V/LSB`, `data[0..2]`), omitted when negative.
        voltage: Option<Voltage>,
        /// Battery line current (`0.25 A/LSB`, `data[4..6]`; positive wire value = discharge, negative = regen).
        line_current: BatteryCurrent,
        /// Raw throttle depth at data offsets `10..12`.
        throttle_depth: i16,
    },
    /// Flash address `0xEE` (`AddrEE`, IDs `2, 9, 16, 23, 30, 37, 44, 50`): 24-bit BE phase A and phase C current magnitudes.
    PhaseCurrents {
        /// Phase A current (`1.953125 * sqrt(raw)` A from `data[4..7]` BE `u24`).
        phase_a: PhaseCurrent,
        /// Phase C current (`1.953125 * sqrt(raw)` A from `data[7..10]` BE `u24`).
        phase_c: PhaseCurrent,
    },
    /// Flash address `0xD6` (`AddrD6`, ID `51` / `0x33`): controller MOSFET temperature.
    ControllerTemperature {
        /// MOSFET temperature in °C (`data[10..12]` LE `i16`, direct °C without `-40` bias), admitted in `-40..=200`.
        controller_temperature: Option<Temperature>,
    },
    /// Flash address `0xF4` (`AddrF4`, ID `53` / `0x35`): motor temperature and reported battery `SoC`.
    MotorAndBattery {
        /// Motor temperature in °C (`data[0..2]` LE `i16`, direct °C without `-40` bias), admitted in `-40..=250`.
        motor_temperature: Option<Temperature>,
        /// Reported battery state-of-charge percent (`data[3]`, `batt_cap`), admitted in `0..=100`.
        battery_level: Option<BatteryLevel>,
    },
    /// Any other valid CRC-checked record ID (including unverified `0xD0` geometry and config pages) preserved as raw evidence.
    RawRecord {
        /// 6-bit record ID (`header & 0x3F`).
        id: u8,
        /// Flash address from [`FLASH_READ_ADDR`] when `id < 55`.
        flash_address: Option<u8>,
        /// Raw 12-byte payload.
        data: [u8; 12],
    },
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "milliamps_f64 is checked finite and clamped to 0.0..=f64::from(i32::MAX)"
)]
fn phase_current_from_raw(raw: u32) -> PhaseCurrent {
    // 1.953125 A/sqrt(LSB) = 250 / 128 A, exact in IEEE-754 binary64.
    let milliamps_f64 = 1_953.125 * f64::from(raw).sqrt();
    let milliamps = if milliamps_f64.is_finite() {
        milliamps_f64.clamp(0.0, f64::from(i32::MAX)).round() as i32
    } else {
        0
    };
    PhaseCurrent::from_milliamps(milliamps)
}

/// Decodes a validated [`FarDriverRecord`] by flash address into typed telemetry or raw evidence.
#[must_use]
pub fn decode_record(record: &FarDriverRecord) -> FarDriverTelemetry {
    let d = &record.data;
    match record.flash_address() {
        Some(FLASH_ADDR_MOTION) => FarDriverTelemetry::Motion {
            status_raw: d.first().copied().unwrap_or(0),
            function_flags: d.get(1).copied().unwrap_or(0),
            error_flags: wire::le_u16(d, 2).unwrap_or(0),
            pwm_modulation: d.get(4).copied().unwrap_or(0),
            measure_speed: wire::le_u16(d, 6).unwrap_or(0),
        },
        Some(FLASH_ADDR_ELECTRICAL) => {
            let deci_volts = wire::le_i16(d, 0).unwrap_or(0);
            let voltage = (deci_volts >= 0)
                .then(|| Voltage::from_millivolts(i32::from(deci_volts).saturating_mul(100)));
            let line_current_raw = wire::le_i16(d, 4).unwrap_or(0);
            let line_current =
                current_from_positive_discharge_ma(i32::from(line_current_raw).saturating_mul(250));
            let throttle_depth = wire::le_i16(d, 10).unwrap_or(0);
            FarDriverTelemetry::Electrical {
                voltage,
                line_current,
                throttle_depth,
            }
        }
        Some(FLASH_ADDR_PHASE_CURRENTS) => {
            let first_phase_raw = wire::be_u24(d, 4).unwrap_or(0);
            let third_phase_raw = wire::be_u24(d, 7).unwrap_or(0);
            FarDriverTelemetry::PhaseCurrents {
                phase_a: phase_current_from_raw(first_phase_raw),
                phase_c: phase_current_from_raw(third_phase_raw),
            }
        }
        Some(FLASH_ADDR_CONTROLLER_TEMP) => {
            let mos_temp_c = wire::le_i16(d, 10).unwrap_or(0);
            let controller_temperature = (-40..=200).contains(&mos_temp_c).then(|| {
                Temperature::from_millicelsius(i32::from(mos_temp_c).saturating_mul(1_000))
            });
            FarDriverTelemetry::ControllerTemperature {
                controller_temperature,
            }
        }
        Some(FLASH_ADDR_MOTOR_AND_BATTERY) => {
            let motor_temp_c = wire::le_i16(d, 0).unwrap_or(0);
            let motor_temperature = (-40..=250).contains(&motor_temp_c).then(|| {
                Temperature::from_millicelsius(i32::from(motor_temp_c).saturating_mul(1_000))
            });
            let battery_level = d
                .get(3)
                .copied()
                .filter(|&pct| pct <= 100)
                .map(BatteryLevel::from_percent);
            FarDriverTelemetry::MotorAndBattery {
                motor_temperature,
                battery_level,
            }
        }
        other => FarDriverTelemetry::RawRecord {
            id: record.id,
            flash_address: other,
            data: record.data,
        },
    }
}

/// Read-only `FarDriver` motor controller codec (`ProtocolEndpointRole::Controller`, BLE `(0xFFE0, 0xFFEC)`).
#[derive(Clone, Debug, Default)]
pub struct FarDriverCodec {
    decoder: FarDriverFrameDecoder,
    valid_records: u32,
    silent_evidence_count: u64,
    last_measure_speed: Option<u16>,
}

impl FarDriverCodec {
    /// Returns `true` once at least two successive CRC-valid controller RX records (`flags == 2`) have been decoded.
    #[must_use]
    pub const fn is_corroborated(&self) -> bool {
        self.valid_records >= 2
    }

    /// Returns the most recently observed raw `AddrE2.MeasureSpeed` value, if any.
    ///
    /// Road speed conversion remains unemitted until `AddrD0` (`0xD0`) wheel-geometry
    /// byte offsets are verified against a hardware capture.
    #[must_use]
    pub const fn last_measure_speed(&self) -> Option<u16> {
        self.last_measure_speed
    }
}

impl ReadOnlyProtocolCodec for FarDriverCodec {
    fn protocol_id(&self) -> &'static str {
        "fardriver"
    }

    fn display_name(&self) -> &'static str {
        "FarDriver / Nanjing Controller"
    }

    fn endpoint_role(&self) -> ProtocolEndpointRole {
        ProtocolEndpointRole::Controller
    }

    fn inherent_vehicle_kind(&self) -> Option<VehicleKind> {
        None
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities::default()
    }

    fn subscribe_channels(&self) -> &'static [GattChannel] {
        SUBSCRIBE_CHANNELS
    }

    fn reset(&mut self) {
        self.decoder.reset();
        self.valid_records = 0;
        self.silent_evidence_count = 0;
        self.last_measure_speed = None;
    }

    fn notification_buffer_state(&self) -> NotificationBufferState {
        self.decoder.buffer_state()
    }

    fn is_corroborated(&self) -> bool {
        Self::is_corroborated(self)
    }

    fn silent_detection_evidence_count(&self) -> u64 {
        self.silent_evidence_count
    }

    fn ingest_notification(
        &mut self,
        _channel: GattChannel,
        _service: Option<GattChannel>,
        bytes: &[u8],
        monotonic_ms: MonotonicTimestamp,
        output: &mut Vec<SessionOutput>,
    ) {
        let valid_records = &mut self.valid_records;
        let silent_evidence_count = &mut self.silent_evidence_count;
        let last_measure_speed = &mut self.last_measure_speed;
        self.decoder.feed_bytes(bytes, |record| {
            // Host write echoes (flags == 1 / 0x40) and SysCmd (flags == 3 / 0xC0) are not telemetry.
            // Out-of-table record IDs (55..=63) do not map to known flash addresses.
            if !record.is_controller_rx() || record.flash_address().is_none() {
                return;
            }
            *valid_records = valid_records.saturating_add(1);
            let mut delta = TelemetryDelta::empty(monotonic_ms);
            match decode_record(&record) {
                FarDriverTelemetry::Motion { measure_speed, .. } => {
                    *last_measure_speed = Some(measure_speed);
                    *silent_evidence_count = silent_evidence_count.saturating_add(1);
                    return;
                }
                FarDriverTelemetry::Electrical {
                    voltage,
                    line_current,
                    ..
                } => {
                    delta.voltage = voltage.map(source_verified);
                    delta.battery_current = Some(source_verified(line_current));
                    delta.power = voltage
                        .and_then(|v| Power::from_pack_voltage_current(v, line_current))
                        .map(Measured::calculated);
                    if delta.power.is_some() {
                        delta.power_domain = cutout_core::PowerMeasurementDomain::BatteryPack;
                    }
                }
                FarDriverTelemetry::PhaseCurrents { phase_a, phase_c } => {
                    let max_ma = phase_a.as_milliamps().max(phase_c.as_milliamps());
                    delta.motor_current =
                        Some(source_verified(PhaseCurrent::from_milliamps(max_ma)));
                }
                FarDriverTelemetry::ControllerTemperature {
                    controller_temperature,
                } => {
                    let Some(temp) = controller_temperature else {
                        *silent_evidence_count = silent_evidence_count.saturating_add(1);
                        return;
                    };
                    delta.controller_temperature = Some(source_verified(temp));
                }
                FarDriverTelemetry::MotorAndBattery {
                    motor_temperature,
                    battery_level,
                } => {
                    if motor_temperature.is_none() && battery_level.is_none() {
                        *silent_evidence_count = silent_evidence_count.saturating_add(1);
                        return;
                    }
                    delta.motor_temperature = motor_temperature.map(source_verified);
                    delta.battery_level_reported = battery_level.map(source_verified);
                }
                FarDriverTelemetry::RawRecord { .. } => {
                    *silent_evidence_count = silent_evidence_count.saturating_add(1);
                    return;
                }
            }
            output.push(SessionOutput::Event(DeviceEvent::Telemetry(delta)));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{assert_streaming_codec_matrix, collect_codec_events};

    #[test]
    fn flash_read_addr_maps_all_repeating_ids_for_e2_e8_ee_and_single_pages() {
        assert_eq!(FLASH_READ_ADDR.len(), 55);
        for id in [0, 7, 14, 21, 28, 35, 42, 48] {
            assert_eq!(flash_address_for_record_id(id), Some(0xe2));
        }
        for id in [1, 8, 15, 22, 29, 36, 43, 49] {
            assert_eq!(flash_address_for_record_id(id), Some(0xe8));
        }
        for id in [2, 9, 16, 23, 30, 37, 44, 50] {
            assert_eq!(flash_address_for_record_id(id), Some(0xee));
        }
        assert_eq!(flash_address_for_record_id(4), Some(0x06));
        assert_eq!(flash_address_for_record_id(47), Some(0xd0));
        assert_eq!(flash_address_for_record_id(51), Some(0xd6));
        assert_eq!(flash_address_for_record_id(53), Some(0xf4));
        assert_eq!(flash_address_for_record_id(54), Some(0xfa));
        assert_eq!(flash_address_for_record_id(55), None);
        assert_eq!(flash_address_for_record_id(63), None);
    }

    #[test]
    fn fardriver_electrical_record_passes_streaming_matrix_and_preserves_controller_role() {
        let mut data = [0_u8; 12];
        // 72.4 V -> 724 (0.1 V/LSB at data[0..2])
        data[0..2].copy_from_slice(&724_u16.to_le_bytes());
        // Non-zero per_mille noise at data[2..4] must be ignored.
        data[2..4].copy_from_slice(&999_i16.to_le_bytes());
        // +40.0 A discharge -> 160 (0.25 A/LSB at data[4..6])
        data[4..6].copy_from_slice(&160_i16.to_le_bytes());
        // Throttle depth at data[10..12]
        data[10..12].copy_from_slice(&512_i16.to_le_bytes());

        let valid = FarDriverRecord::encode(0x81, data); // flags = 2, id = 1 -> 0xE8
        let mut corrupt = valid;
        corrupt[15] ^= 0x01;

        let events = assert_streaming_codec_matrix::<FarDriverCodec>(
            FARDRIVER_DATA_CHANNEL,
            Some(FARDRIVER_SERVICE_CHANNEL),
            &valid,
            &corrupt,
        );
        let Some(DeviceEvent::Telemetry(delta)) = events.first() else {
            panic!("expected electrical telemetry");
        };
        assert_eq!(delta.voltage.map(|v| v.value.as_millivolts()), Some(72_400));
        assert_eq!(
            delta.battery_current.map(|c| c.value),
            Some(BatteryCurrent::current_out(40_000))
        );
        assert_eq!(
            delta.power.map(|p| p.value.as_milliwatts()),
            Some(2_896_000)
        );
        assert_eq!(
            delta.power_domain,
            cutout_core::PowerMeasurementDomain::BatteryPack
        );
        assert_eq!(
            delta.power.map(|p| p.source),
            Some(cutout_core::ValueSource::Calculated)
        );
        assert_eq!(delta.motor_current, None);

        let mut codec = FarDriverCodec::default();
        assert_eq!(codec.endpoint_role(), ProtocolEndpointRole::Controller);
        assert_eq!(codec.inherent_vehicle_kind(), None);
        assert_eq!(codec.capabilities(), Capabilities::default());
        assert_eq!(codec.subscribe_channels(), &[FARDRIVER_DATA_CHANNEL]);
        assert!(!codec.is_corroborated());

        let mut out = Vec::new();
        codec.ingest_notification(
            FARDRIVER_DATA_CHANNEL,
            Some(FARDRIVER_SERVICE_CHANNEL),
            &valid,
            MonotonicTimestamp::new(10),
            &mut out,
        );
        assert!(!codec.is_corroborated());
        // Repeating 0xE8 ID 8 (header 0x88) corroborates the stream.
        let repeat = FarDriverRecord::encode(0x88, data);
        codec.ingest_notification(
            FARDRIVER_DATA_CHANNEL,
            Some(FARDRIVER_SERVICE_CHANNEL),
            &repeat,
            MonotonicTimestamp::new(20),
            &mut out,
        );
        assert!(codec.is_corroborated());
    }

    #[test]
    fn fardriver_electrical_regen_and_negative_voltage_are_handled() {
        let mut regen_data = [0_u8; 12];
        regen_data[0..2].copy_from_slice(&720_i16.to_le_bytes()); // 72.0 V
        regen_data[2..4].copy_from_slice(&777_i16.to_le_bytes()); // ignored per_mille
        regen_data[4..6].copy_from_slice(&(-80_i16).to_le_bytes()); // -20.0 A regen

        let regen_frame = FarDriverRecord::encode(0x81, regen_data);
        let events = collect_codec_events(
            &mut FarDriverCodec::default(),
            FARDRIVER_DATA_CHANNEL,
            Some(FARDRIVER_SERVICE_CHANNEL),
            &[&regen_frame],
        );
        let Some(DeviceEvent::Telemetry(delta)) = events.first() else {
            panic!("expected regen telemetry");
        };
        assert_eq!(delta.voltage.map(|v| v.value.as_millivolts()), Some(72_000));
        assert_eq!(
            delta.battery_current.map(|c| c.value),
            Some(BatteryCurrent::current_in(20_000))
        );
        assert_eq!(
            delta.power.map(|p| p.value.as_milliwatts()),
            Some(-1_440_000)
        );

        let mut neg_v_data = [0_u8; 12];
        neg_v_data[0..2].copy_from_slice(&(-5_i16).to_le_bytes());
        neg_v_data[4..6].copy_from_slice(&40_i16.to_le_bytes());
        let neg_v_frame = FarDriverRecord::encode(0x81, neg_v_data);
        let neg_events = collect_codec_events(
            &mut FarDriverCodec::default(),
            FARDRIVER_DATA_CHANNEL,
            Some(FARDRIVER_SERVICE_CHANNEL),
            &[&neg_v_frame],
        );
        let Some(DeviceEvent::Telemetry(delta)) = neg_events.first() else {
            panic!("expected current telemetry without negative voltage");
        };
        assert_eq!(delta.voltage, None);
        assert_eq!(
            delta.battery_current.map(|c| c.value),
            Some(BatteryCurrent::current_out(10_000))
        );
        assert_eq!(delta.power, None);
    }

    #[test]
    fn fardriver_motion_and_phase_currents_decode_by_flash_addr() {
        // 0xE2 repeating IDs update MeasureSpeed without emitting unverified road speed.
        let mut motion_data = [0_u8; 12];
        motion_data[0] = 0b0010_0101; // forward | gear 1 | motion
        motion_data[1] = 0x12;
        motion_data[2..4].copy_from_slice(&0x8004_u16.to_le_bytes()); // brake bit 15 + fault bit
        motion_data[4] = 0x55;
        motion_data[6..8].copy_from_slice(&1234_u16.to_le_bytes());
        for id in [0_u8, 7, 14, 21, 28, 35, 42, 48] {
            let frame = FarDriverRecord::encode(FARDRIVER_RX_FLAGS | id, motion_data);
            let record = FarDriverRecord::decode(&frame).expect("decode e2");
            assert_eq!(record.flash_address(), Some(0xe2));
            assert_eq!(
                decode_record(&record),
                FarDriverTelemetry::Motion {
                    status_raw: 0b0010_0101,
                    function_flags: 0x12,
                    error_flags: 0x8004,
                    pwm_modulation: 0x55,
                    measure_speed: 1234,
                }
            );
            let mut codec = FarDriverCodec::default();
            let mut out = Vec::new();
            codec.ingest_notification(
                FARDRIVER_DATA_CHANNEL,
                Some(FARDRIVER_SERVICE_CHANNEL),
                &frame,
                MonotonicTimestamp::new(1),
                &mut out,
            );
            assert_eq!(codec.last_measure_speed(), Some(1234));
            assert_eq!(
                out,
                [],
                "speed must not be emitted without verified AddrD0 layout"
            );
            codec.reset();
            assert_eq!(codec.last_measure_speed(), None);
        }

        // 0xEE repeating IDs decode 24-bit BE phase currents via 1.953125 * sqrt(raw).
        let mut phase_data = [0_u8; 12];
        // Phase A = 256 -> sqrt=16 -> 31.25 A = 31_250 mA
        phase_data[4..7].copy_from_slice(&[0x00, 0x01, 0x00]);
        // Phase C = 1600 -> sqrt=40 -> 78.125 A = 78_125 mA
        phase_data[7..10].copy_from_slice(&[0x00, 0x06, 0x40]);
        for id in [2_u8, 9, 16, 23, 30, 37, 44, 50] {
            let frame = FarDriverRecord::encode(FARDRIVER_RX_FLAGS | id, phase_data);
            let events = collect_codec_events(
                &mut FarDriverCodec::default(),
                FARDRIVER_DATA_CHANNEL,
                Some(FARDRIVER_SERVICE_CHANNEL),
                &[&frame],
            );
            let Some(DeviceEvent::Telemetry(delta)) = events.first() else {
                panic!("expected phase current telemetry for id {id}");
            };
            assert_eq!(
                delta.motor_current.map(|c| c.value.as_milliamps()),
                Some(78_125)
            );
        }
    }

    #[test]
    fn fardriver_temperatures_soc_and_config_block_decode_by_flash_addr() {
        // 0xD6 (ID 51 / 0x33, header 0xB3): MOSFET temperature at data[10..12], direct °C.
        let mut d6_data = [0_u8; 12];
        d6_data[10..12].copy_from_slice(&47_i16.to_le_bytes());
        let d6_frame = FarDriverRecord::encode(0xb3, d6_data);
        let d6_events = collect_codec_events(
            &mut FarDriverCodec::default(),
            FARDRIVER_DATA_CHANNEL,
            Some(FARDRIVER_SERVICE_CHANNEL),
            &[&d6_frame],
        );
        let Some(DeviceEvent::Telemetry(delta)) = d6_events.first() else {
            panic!("expected controller temperature telemetry");
        };
        assert_eq!(
            delta
                .controller_temperature
                .map(|t| t.value.as_millicelsius()),
            Some(47_000)
        );

        // 0xF4 (ID 53 / 0x35, header 0xB5): motor temp at data[0..2] and batt_cap SOC % at data[3].
        let mut f4_data = [0_u8; 12];
        f4_data[0..2].copy_from_slice(&68_i16.to_le_bytes());
        f4_data[3] = 84;
        let f4_frame = FarDriverRecord::encode(0xb5, f4_data);
        let f4_events = collect_codec_events(
            &mut FarDriverCodec::default(),
            FARDRIVER_DATA_CHANNEL,
            Some(FARDRIVER_SERVICE_CHANNEL),
            &[&f4_frame],
        );
        let Some(DeviceEvent::Telemetry(delta)) = f4_events.first() else {
            panic!("expected motor temp and SOC telemetry");
        };
        assert_eq!(
            delta.motor_temperature.map(|t| t.value.as_millicelsius()),
            Some(68_000)
        );
        assert_eq!(
            delta.battery_level_reported.map(|b| b.value.as_percent()),
            Some(84)
        );

        // ID 0x04 maps to Addr06 config block and must NOT emit temperatures.
        let mut cfg_data = [0_u8; 12];
        cfg_data[0..2].copy_from_slice(&50_i16.to_le_bytes());
        cfg_data[2..4].copy_from_slice(&60_i16.to_le_bytes());
        let cfg_frame = FarDriverRecord::encode(0x84, cfg_data);
        let cfg_events = collect_codec_events(
            &mut FarDriverCodec::default(),
            FARDRIVER_DATA_CHANNEL,
            Some(FARDRIVER_SERVICE_CHANNEL),
            &[&cfg_frame],
        );
        assert!(
            cfg_events.is_empty(),
            "Addr06 config block must not emit temperatures"
        );
    }

    #[test]
    fn fardriver_ignores_host_write_and_syscmd_headers() {
        let mut data = [0_u8; 12];
        data[0..2].copy_from_slice(&724_u16.to_le_bytes());
        data[4..6].copy_from_slice(&160_i16.to_le_bytes());

        for non_rx_header in [0x01_u8, 0x41_u8, 0xc1_u8] {
            let frame = FarDriverRecord::encode(non_rx_header, data);
            let record = FarDriverRecord::decode(&frame).expect("valid CRC envelope");
            assert_eq!(record.flags(), non_rx_header >> 6);
            assert!(!record.is_controller_rx());

            let mut codec = FarDriverCodec::default();
            let mut out = Vec::new();
            codec.ingest_notification(
                FARDRIVER_DATA_CHANNEL,
                Some(FARDRIVER_SERVICE_CHANNEL),
                &frame,
                MonotonicTimestamp::new(1),
                &mut out,
            );
            codec.ingest_notification(
                FARDRIVER_DATA_CHANNEL,
                Some(FARDRIVER_SERVICE_CHANNEL),
                &frame,
                MonotonicTimestamp::new(2),
                &mut out,
            );
            assert_eq!(out, []);
            assert!(!codec.is_corroborated());
        }
    }

    #[test]
    fn fardriver_out_of_table_rx_ids_do_not_corroborate_detection() {
        let mut data = [0_u8; 12];
        data[0..2].copy_from_slice(&724_u16.to_le_bytes());
        data[4..6].copy_from_slice(&160_i16.to_le_bytes());

        let mut codec = FarDriverCodec::default();
        let mut probe = crate::protocols::find_protocol_descriptor("fardriver")
            .expect("fardriver descriptor")
            .open_detector_probe();
        let mut out = Vec::new();
        for id in 55_u8..=63 {
            let frame = FarDriverRecord::encode(FARDRIVER_RX_FLAGS | id, data);
            let record = FarDriverRecord::decode(&frame).expect("valid CRC envelope");
            assert_eq!(record.flash_address(), None);

            codec.ingest_notification(
                FARDRIVER_DATA_CHANNEL,
                Some(FARDRIVER_SERVICE_CHANNEL),
                &frame,
                MonotonicTimestamp::new(u64::from(id)),
                &mut out,
            );
            assert!(
                !probe.probe_notification(
                    FARDRIVER_SERVICE_CHANNEL,
                    FARDRIVER_DATA_CHANNEL,
                    &frame,
                ),
                "out-of-table id {id} must not corroborate detection"
            );
        }
        assert_eq!(out, []);
        assert_eq!(codec.silent_detection_evidence_count(), 0);
        assert!(!codec.is_corroborated());
    }

    #[test]
    fn fardriver_e8_followed_by_silent_flash_table_rx_corroborates_detection() {
        let mut e8_data = [0_u8; 12];
        e8_data[0..2].copy_from_slice(&724_u16.to_le_bytes());
        e8_data[4..6].copy_from_slice(&160_i16.to_le_bytes());
        let e8_frame = FarDriverRecord::encode(0x81, e8_data);

        let mut e2_data = [0_u8; 12];
        e2_data[6..8].copy_from_slice(&1234_u16.to_le_bytes());
        let e2_frame = FarDriverRecord::encode(0x80, e2_data);

        let raw_cfg_frame = FarDriverRecord::encode(0x84, [0_u8; 12]);

        let mut d6_oob_data = [0_u8; 12];
        d6_oob_data[10..12].copy_from_slice(&250_i16.to_le_bytes());
        let d6_oob_frame = FarDriverRecord::encode(0xb3, d6_oob_data);

        let mut f4_oob_data = [0_u8; 12];
        f4_oob_data[0..2].copy_from_slice(&300_i16.to_le_bytes());
        f4_oob_data[3] = 150;
        let f4_oob_frame = FarDriverRecord::encode(0xb5, f4_oob_data);

        let mut codec = FarDriverCodec::default();
        let mut out = Vec::new();
        codec.ingest_notification(
            FARDRIVER_DATA_CHANNEL,
            Some(FARDRIVER_SERVICE_CHANNEL),
            &e8_frame,
            MonotonicTimestamp::new(1),
            &mut out,
        );
        assert_eq!(out.len(), 1);
        assert_eq!(codec.silent_detection_evidence_count(), 0);
        assert!(!codec.is_corroborated());

        codec.ingest_notification(
            FARDRIVER_DATA_CHANNEL,
            Some(FARDRIVER_SERVICE_CHANNEL),
            &e2_frame,
            MonotonicTimestamp::new(2),
            &mut out,
        );
        assert_eq!(out.len(), 1);
        assert_eq!(codec.silent_detection_evidence_count(), 1);
        assert!(codec.is_corroborated());

        codec.ingest_notification(
            FARDRIVER_DATA_CHANNEL,
            Some(FARDRIVER_SERVICE_CHANNEL),
            &raw_cfg_frame,
            MonotonicTimestamp::new(3),
            &mut out,
        );
        assert_eq!(out.len(), 1);
        assert_eq!(codec.silent_detection_evidence_count(), 2);

        codec.ingest_notification(
            FARDRIVER_DATA_CHANNEL,
            Some(FARDRIVER_SERVICE_CHANNEL),
            &d6_oob_frame,
            MonotonicTimestamp::new(4),
            &mut out,
        );
        assert_eq!(out.len(), 1);
        assert_eq!(codec.silent_detection_evidence_count(), 3);

        codec.ingest_notification(
            FARDRIVER_DATA_CHANNEL,
            Some(FARDRIVER_SERVICE_CHANNEL),
            &f4_oob_frame,
            MonotonicTimestamp::new(5),
            &mut out,
        );
        assert_eq!(out.len(), 1);
        assert_eq!(codec.silent_detection_evidence_count(), 4);

        codec.reset();
        assert_eq!(codec.silent_detection_evidence_count(), 0);
        assert!(!codec.is_corroborated());

        let mut probe = crate::protocols::find_protocol_descriptor("fardriver")
            .expect("fardriver descriptor")
            .open_detector_probe();
        assert!(!probe.probe_notification(
            FARDRIVER_SERVICE_CHANNEL,
            FARDRIVER_DATA_CHANNEL,
            &e8_frame,
        ));
        assert!(probe.probe_notification(
            FARDRIVER_SERVICE_CHANNEL,
            FARDRIVER_DATA_CHANNEL,
            &e2_frame,
        ));
    }
}
