//! Clean-room, read-only Bluetooth SIG Standard Cycling Sensor codecs:
//! - Cycling Speed and Cadence (CSC, `1816` / `2A5B`)
//! - Cycling Power Service (CPS, `1818` / `2A63`)
//! - Fitness Machine Indoor Bike Data (FTMS, `1826` / `2AD2`)
//! - Battery Service (`180F` / `2A19`)
//!
//! Endpoint role contract:
//! - Always [`ProtocolEndpointRole::CyclingSensor`] with `inherent_vehicle_kind() == None`.
//! - A human-powered cycling sensor or sensor battery NEVER implies an ebike or traction pack.
//! - Speed from CSC requires an explicitly configured `wheel_circumference_mm` (never guessed).
//! - Handles 32-bit wheel revolution and 16-bit 1/1024 s event-time wraparound cleanly.

use cutout_core::{
    BatteryLevel, Capabilities, DeviceEvent, GattChannel, MonotonicTimestamp, Power, SessionOutput,
    Speed, TelemetryDelta, VehicleKind,
};

use crate::gatt::bluetooth_base_uuid;
use crate::protocols::{ProtocolEndpointRole, ReadOnlyProtocolCodec, source_verified, wire};

/// Bluetooth SIG Cycling Speed and Cadence service (`1816`).
pub const BLE_CSC_SERVICE_CHANNEL: GattChannel = bluetooth_base_uuid(0x1816);
/// CSC Measurement characteristic (`2A5B`).
pub const BLE_CSC_MEASUREMENT_CHANNEL: GattChannel = bluetooth_base_uuid(0x2a5b);
/// Bluetooth SIG Cycling Power service (`1818`).
pub const BLE_CPS_SERVICE_CHANNEL: GattChannel = bluetooth_base_uuid(0x1818);
/// Cycling Power Measurement characteristic (`2A63`).
pub const BLE_CPS_MEASUREMENT_CHANNEL: GattChannel = bluetooth_base_uuid(0x2a63);
/// Bluetooth SIG Fitness Machine Service (`1826`).
pub const BLE_FTMS_SERVICE_CHANNEL: GattChannel = bluetooth_base_uuid(0x1826);
/// FTMS Indoor Bike Data characteristic (`2AD2`).
pub const BLE_FTMS_INDOOR_BIKE_CHANNEL: GattChannel = bluetooth_base_uuid(0x2ad2);
/// Bluetooth SIG Battery Service (`180F`).
pub const BLE_BATTERY_SERVICE_CHANNEL: GattChannel = bluetooth_base_uuid(0x180f);
/// Battery Level characteristic (`2A19`).
pub const BLE_BATTERY_LEVEL_CHANNEL: GattChannel = bluetooth_base_uuid(0x2a19);

const SUBSCRIBE_CHANNELS: &[GattChannel] = &[
    BLE_CSC_MEASUREMENT_CHANNEL,
    BLE_CPS_MEASUREMENT_CHANNEL,
    BLE_FTMS_INDOOR_BIKE_CHANNEL,
    BLE_BATTERY_LEVEL_CHANNEL,
];

/// Decoded CSC Measurement (`2A5B`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CscMeasurement {
    /// Cumulative wheel revolutions + last wheel event time (`1/1024 s`), when flag bit 0 is set.
    pub wheel: Option<(u32, u16)>,
    /// Cumulative crank revolutions + last crank event time (`1/1024 s`), when flag bit 1 is set.
    pub crank: Option<(u16, u16)>,
}

/// Decodes a Bluetooth SIG CSC Measurement (`2A5B`) enforcing exact flag-conditional length.
#[must_use]
pub fn decode_csc_measurement(bytes: &[u8]) -> Option<CscMeasurement> {
    let flags = *bytes.first()?;
    let has_wheel = (flags & 0x01) != 0;
    let has_crank = (flags & 0x02) != 0;
    if (flags & !0x03) != 0 {
        return None;
    }
    let expected_len = 1 + if has_wheel { 6 } else { 0 } + if has_crank { 4 } else { 0 };
    if bytes.len() != expected_len {
        return None;
    }
    let mut pos = 1_usize;
    let wheel = if has_wheel {
        let revs = wire::le_u32(bytes, pos)?;
        let event_time = wire::le_u16(bytes, pos + 4)?;
        pos += 6;
        Some((revs, event_time))
    } else {
        None
    };
    let crank = if has_crank {
        let revs = wire::le_u16(bytes, pos)?;
        let event_time = wire::le_u16(bytes, pos + 2)?;
        Some((revs, event_time))
    } else {
        None
    };
    Some(CscMeasurement { wheel, crank })
}

/// Decoded Cycling Power Measurement (`2A63`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CyclingPowerMeasurement {
    /// Raw LE u16 flags word.
    pub flags: u16,
    /// Instantaneous power in watts (signed LE i16).
    pub instantaneous_power_w: i16,
}

/// Decodes a Bluetooth SIG Cycling Power Measurement (`2A63`) validating flag-declared length.
#[must_use]
pub fn decode_cycling_power(bytes: &[u8]) -> Option<CyclingPowerMeasurement> {
    if bytes.len() < 4 {
        return None;
    }
    let flags = wire::le_u16(bytes, 0)?;
    let instantaneous_power_w = wire::le_i16(bytes, 2)?;
    let mut required_len = 4_usize;
    if (flags & 0x0001) != 0 {
        required_len += 1; // Bit 0: Pedal Power Balance (u8)
    }
    if (flags & 0x0004) != 0 {
        required_len += 2; // Bit 2: Accumulated Torque (u16)
    }
    if (flags & 0x0010) != 0 {
        required_len += 6; // Bit 4: Wheel Revolution Data (u32 revs + u16 event_time)
    }
    if (flags & 0x0020) != 0 {
        required_len += 4; // Bit 5: Crank Revolution Data (u16 revs + u16 event_time)
    }
    if (flags & 0x0040) != 0 {
        required_len += 4; // Bit 6: Extreme Force Magnitudes (i16 max + i16 min)
    }
    if (flags & 0x0080) != 0 {
        required_len += 4; // Bit 7: Extreme Torque Magnitudes (i16 max + i16 min)
    }
    if (flags & 0x0100) != 0 {
        required_len += 3; // Bit 8: Extreme Angles (2 x 12-bit packed)
    }
    if (flags & 0x0200) != 0 {
        required_len += 2; // Bit 9: Top Dead Spot Angle (u16)
    }
    if (flags & 0x0400) != 0 {
        required_len += 2; // Bit 10: Bottom Dead Spot Angle (u16)
    }
    if (flags & 0x0800) != 0 {
        required_len += 2; // Bit 11: Accumulated Energy (u16)
    }
    if bytes.len() < required_len {
        return None;
    }
    Some(CyclingPowerMeasurement {
        flags,
        instantaneous_power_w,
    })
}

/// Decoded FTMS Indoor Bike Data (`2AD2`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FtmsIndoorBikeData {
    /// Instantaneous speed in `0.01 km/h`, present when `MoreData` (bit 0) is `0`.
    pub speed_centi_kph: Option<u16>,
    /// Instantaneous cadence in `0.5 rpm`, present when bit 2 is `1`.
    pub cadence_half_rpm: Option<u16>,
    /// Instantaneous power in watts, present when bit 6 is `1`.
    pub power_w: Option<i16>,
}

/// Decodes FTMS Indoor Bike Data (`2AD2`), respecting the inverted `MoreData` flag (bit 0).
#[must_use]
pub fn decode_ftms_indoor_bike(bytes: &[u8]) -> Option<FtmsIndoorBikeData> {
    let flags = wire::le_u16(bytes, 0)?;
    let mut pos = 2_usize;

    // Bit 0 == 0 means Instantaneous Speed is present (FTMS "More Data" inverted flag).
    let speed_centi_kph = if (flags & 0x0001) == 0 {
        let v = wire::le_u16(bytes, pos)?;
        pos += 2;
        Some(v)
    } else {
        None
    };
    // Bit 1: Average Speed (u16)
    if (flags & 0x0002) != 0 {
        let _ = wire::le_u16(bytes, pos)?;
        pos += 2;
    }
    // Bit 2: Instantaneous Cadence (u16, 0.5 rpm)
    let cadence_half_rpm = if (flags & 0x0004) != 0 {
        let v = wire::le_u16(bytes, pos)?;
        pos += 2;
        Some(v)
    } else {
        None
    };
    // Bit 3: Average Cadence (u16)
    if (flags & 0x0008) != 0 {
        let _ = wire::le_u16(bytes, pos)?;
        pos += 2;
    }
    // Bit 4: Total Distance (u24, 3 bytes)
    if (flags & 0x0010) != 0 {
        if bytes.len() < pos + 3 {
            return None;
        }
        pos += 3;
    }
    // Bit 5: Resistance Level (uint8 per Bluetooth SIG GATT Specification Supplement)
    if (flags & 0x0020) != 0 {
        if bytes.len() <= pos {
            return None;
        }
        pos += 1;
    }
    // Bit 6: Instantaneous Power (i16, watts)
    let power_w = if (flags & 0x0040) != 0 {
        let v = wire::le_i16(bytes, pos)?;
        pos += 2;
        Some(v)
    } else {
        None
    };
    // Bits 7..12 trailing fields (must be present when flagged).
    if (flags & 0x0080) != 0 {
        pos += 2; // Bit 7: Average Power (i16)
    }
    if (flags & 0x0100) != 0 {
        pos += 5; // Bit 8: Expended Energy (u16 total + u16/hr + u8/min)
    }
    if (flags & 0x0200) != 0 {
        pos += 1; // Bit 9: Heart Rate (u8)
    }
    if (flags & 0x0400) != 0 {
        pos += 1; // Bit 10: Metabolic Equivalent (u8)
    }
    if (flags & 0x0800) != 0 {
        pos += 2; // Bit 11: Elapsed Time (u16)
    }
    if (flags & 0x1000) != 0 {
        pos += 2; // Bit 12: Remaining Time (u16)
    }
    if bytes.len() < pos {
        return None;
    }

    Some(FtmsIndoorBikeData {
        speed_centi_kph,
        cadence_half_rpm,
        power_w,
    })
}

/// Read-only standard Bluetooth SIG cycling sensor codec (`CSC` / `CPS` / `FTMS` / `Battery`).
#[derive(Clone, Debug, Default)]
pub struct BleCyclingSensorCodec {
    wheel_circumference_mm: Option<u32>,
    prev_wheel: Option<(u32, u16)>,
    prev_crank: Option<(u16, u16)>,
    last_cadence_rpm: Option<u16>,
    last_sensor_battery_pct: Option<u8>,
    validated_cycling_packet_count: u64,
    has_semantic_event: bool,
}

impl BleCyclingSensorCodec {
    /// Creates a cycling sensor codec with an explicit wheel circumference in millimetres
    /// for computing speed from CSC wheel revolution deltas.
    #[must_use]
    pub const fn with_wheel_circumference_mm(wheel_circumference_mm: u32) -> Self {
        Self {
            wheel_circumference_mm: Some(wheel_circumference_mm),
            prev_wheel: None,
            prev_crank: None,
            last_cadence_rpm: None,
            last_sensor_battery_pct: None,
            validated_cycling_packet_count: 0,
            has_semantic_event: false,
        }
    }

    /// Returns the most recently derived crank cadence in RPM, if any.
    #[must_use]
    pub const fn last_cadence_rpm(&self) -> Option<u16> {
        self.last_cadence_rpm
    }

    /// Returns the sensor's own Battery Service (`2A19`) level — kept separate from traction pack.
    #[must_use]
    pub const fn last_sensor_battery_pct(&self) -> Option<u8> {
        self.last_sensor_battery_pct
    }

    fn update_csc(&mut self, sample: CscMeasurement) -> Option<Speed> {
        let mut computed_speed = None;
        if let Some((revs, event_time)) = sample.wheel {
            if let Some((prev_revs, prev_time)) = self.prev_wheel
                && let Some(circ_mm) = self.wheel_circumference_mm
            {
                let d_revs = revs.wrapping_sub(prev_revs);
                let d_ticks = event_time.wrapping_sub(prev_time);
                if d_ticks > 0 {
                    // mm/s = (d_revs * circ_mm * 1024) / d_ticks
                    let numer = u64::from(d_revs)
                        .saturating_mul(u64::from(circ_mm))
                        .saturating_mul(1_024);
                    let mm_per_s = numer / u64::from(d_ticks);
                    if let Ok(speed_i32) = i32::try_from(mm_per_s) {
                        computed_speed = Some(Speed::from_millimetres_per_second(speed_i32));
                    }
                }
            }
            self.prev_wheel = Some((revs, event_time));
        }
        if let Some((revs, event_time)) = sample.crank {
            if let Some((prev_revs, prev_time)) = self.prev_crank {
                let d_revs = revs.wrapping_sub(prev_revs);
                let d_ticks = event_time.wrapping_sub(prev_time);
                if d_ticks > 0 {
                    let rpm = (u64::from(d_revs).saturating_mul(60 * 1_024)) / u64::from(d_ticks);
                    self.last_cadence_rpm = u16::try_from(rpm).ok();
                }
            }
            self.prev_crank = Some((revs, event_time));
        }
        computed_speed
    }
}

impl ReadOnlyProtocolCodec for BleCyclingSensorCodec {
    fn protocol_id(&self) -> &'static str {
        "ble-cycling-sensors"
    }

    fn display_name(&self) -> &'static str {
        "Bluetooth SIG Cycling Sensors (CSC/CPS/FTMS/BAS)"
    }

    fn endpoint_role(&self) -> ProtocolEndpointRole {
        ProtocolEndpointRole::CyclingSensor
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
        self.prev_wheel = None;
        self.prev_crank = None;
        self.last_cadence_rpm = None;
        self.last_sensor_battery_pct = None;
        self.validated_cycling_packet_count = 0;
        self.has_semantic_event = false;
    }

    fn silent_detection_evidence_count(&self) -> u64 {
        self.validated_cycling_packet_count
    }

    fn is_corroborated(&self) -> bool {
        self.has_semantic_event || self.validated_cycling_packet_count >= 2
    }

    fn ingest_notification(
        &mut self,
        channel: GattChannel,
        service: Option<GattChannel>,
        bytes: &[u8],
        monotonic_ms: MonotonicTimestamp,
        output: &mut Vec<SessionOutput>,
    ) {
        let valid_pair = match channel {
            BLE_CSC_MEASUREMENT_CHANNEL => service.is_none_or(|s| s == BLE_CSC_SERVICE_CHANNEL),
            BLE_CPS_MEASUREMENT_CHANNEL => service.is_none_or(|s| s == BLE_CPS_SERVICE_CHANNEL),
            BLE_FTMS_INDOOR_BIKE_CHANNEL => service.is_none_or(|s| s == BLE_FTMS_SERVICE_CHANNEL),
            BLE_BATTERY_LEVEL_CHANNEL => service.is_none_or(|s| s == BLE_BATTERY_SERVICE_CHANNEL),
            _ => false,
        };
        if !valid_pair {
            return;
        }
        if channel == BLE_CSC_MEASUREMENT_CHANNEL {
            let Some(sample) = decode_csc_measurement(bytes) else {
                return;
            };
            self.validated_cycling_packet_count =
                self.validated_cycling_packet_count.saturating_add(1);
            if let Some(speed) = self.update_csc(sample) {
                let mut delta = TelemetryDelta::empty(monotonic_ms);
                delta.speed = Some(source_verified(speed));
                output.push(SessionOutput::Event(DeviceEvent::Telemetry(delta)));
                self.has_semantic_event = true;
            }
        } else if channel == BLE_CPS_MEASUREMENT_CHANNEL {
            let Some(power) = decode_cycling_power(bytes) else {
                return;
            };
            self.validated_cycling_packet_count =
                self.validated_cycling_packet_count.saturating_add(1);
            let mut delta = TelemetryDelta::empty(monotonic_ms);
            delta.power = Some(source_verified(Power::from_milliwatts(
                i64::from(power.instantaneous_power_w).saturating_mul(1_000),
            )));
            delta.power_domain = cutout_core::PowerMeasurementDomain::Rider;
            output.push(SessionOutput::Event(DeviceEvent::Telemetry(delta)));
            self.has_semantic_event = true;
        } else if channel == BLE_FTMS_INDOOR_BIKE_CHANNEL {
            let Some(ftms) = decode_ftms_indoor_bike(bytes) else {
                return;
            };
            self.validated_cycling_packet_count =
                self.validated_cycling_packet_count.saturating_add(1);
            if let Some(half_rpm) = ftms.cadence_half_rpm {
                self.last_cadence_rpm = Some(half_rpm / 2);
            }
            let mut delta = TelemetryDelta::empty(monotonic_ms);
            let mut emit = false;
            if let Some(ckph) = ftms.speed_centi_kph {
                delta.speed = Some(source_verified(Speed::from_milli_kmh(
                    i32::from(ckph).saturating_mul(10),
                )));
                emit = true;
            }
            if let Some(watts) = ftms.power_w {
                delta.power = Some(source_verified(Power::from_milliwatts(
                    i64::from(watts).saturating_mul(1_000),
                )));
                delta.power_domain = cutout_core::PowerMeasurementDomain::Rider;
                emit = true;
            }
            if emit {
                output.push(SessionOutput::Event(DeviceEvent::Telemetry(delta)));
                self.has_semantic_event = true;
            }
        } else if channel == BLE_BATTERY_LEVEL_CHANNEL
            && bytes.len() == 1
            && let Some(&pct) = bytes.first()
            && BatteryLevel::try_from_percent(pct).is_some()
        {
            // Retained as sensor endpoint battery, not automatically promoted as traction pack SOC.
            self.last_sensor_battery_pct = Some(pct);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn csc_wheel_crank(w_revs: u32, w_time: u16, c_revs: u16, c_time: u16) -> Vec<u8> {
        let mut out = vec![0x03];
        out.extend_from_slice(&w_revs.to_le_bytes());
        out.extend_from_slice(&w_time.to_le_bytes());
        out.extend_from_slice(&c_revs.to_le_bytes());
        out.extend_from_slice(&c_time.to_le_bytes());
        out
    }

    #[test]
    fn csc_handles_counter_rollover_and_requires_explicit_wheel_circumference() {
        // Without circumference, speed must NOT be invented.
        let mut no_circ = BleCyclingSensorCodec::default();
        let mut out = Vec::new();
        no_circ.ingest_notification(
            BLE_CSC_MEASUREMENT_CHANNEL,
            Some(BLE_CSC_SERVICE_CHANNEL),
            &csc_wheel_crank(10, 1000, 5, 1000),
            MonotonicTimestamp::new(10),
            &mut out,
        );
        no_circ.ingest_notification(
            BLE_CSC_MEASUREMENT_CHANNEL,
            Some(BLE_CSC_SERVICE_CHANNEL),
            &csc_wheel_crank(12, 2024, 6, 2024),
            MonotonicTimestamp::new(20),
            &mut out,
        );
        assert_eq!(out.len(), 0);
        assert_eq!(no_circ.last_cadence_rpm(), Some(60));

        // With 2100 mm circumference across u32 + u16 rollover: +2 revs in 1024 ticks (1.0 s) => 4200 mm/s.
        let mut codec = BleCyclingSensorCodec::with_wheel_circumference_mm(2_100);
        let mut out2 = Vec::new();
        codec.ingest_notification(
            BLE_CSC_MEASUREMENT_CHANNEL,
            Some(BLE_CSC_SERVICE_CHANNEL),
            &csc_wheel_crank(u32::MAX, 65_000, u16::MAX, 65_000),
            MonotonicTimestamp::new(10),
            &mut out2,
        );
        codec.ingest_notification(
            BLE_CSC_MEASUREMENT_CHANNEL,
            Some(BLE_CSC_SERVICE_CHANNEL),
            &csc_wheel_crank(
                1,
                65_000_u16.wrapping_add(1_024),
                0,
                65_000_u16.wrapping_add(1_024),
            ),
            MonotonicTimestamp::new(20),
            &mut out2,
        );
        assert!(matches!(
            out2.first(),
            Some(SessionOutput::Event(DeviceEvent::Telemetry(d)))
                if d.speed.map(|s| s.value.as_millimetres_per_second()) == Some(4_200)
        ));
        assert_eq!(codec.last_cadence_rpm(), Some(60));
        assert_eq!(codec.inherent_vehicle_kind(), None);
    }

    #[test]
    fn ftms_handles_more_data_flag_and_cps_decodes_power() {
        // FTMS flags = 0x0044 (MoreData=0 -> speed present; bit2=1 -> cadence; bit6=1 -> power)
        let mut ftms = Vec::new();
        ftms.extend_from_slice(&0x0044_u16.to_le_bytes());
        ftms.extend_from_slice(&2500_u16.to_le_bytes()); // 25.00 km/h
        ftms.extend_from_slice(&170_u16.to_le_bytes()); // 85 rpm
        ftms.extend_from_slice(&240_i16.to_le_bytes()); // 240 W

        let mut codec = BleCyclingSensorCodec::default();
        let mut out = Vec::new();
        codec.ingest_notification(
            BLE_FTMS_INDOOR_BIKE_CHANNEL,
            Some(BLE_FTMS_SERVICE_CHANNEL),
            &ftms,
            MonotonicTimestamp::new(10),
            &mut out,
        );
        assert_eq!(codec.last_cadence_rpm(), Some(85));
        assert!(matches!(
            out.first(),
            Some(SessionOutput::Event(DeviceEvent::Telemetry(d)))
                if d.power.map(|p| p.value.as_milliwatts()) == Some(240_000)
                    && d.power_domain == cutout_core::PowerMeasurementDomain::Rider
                    && d.speed.is_some()
        ));

        // When MoreData bit 0 == 1, speed is omitted even if power bit 6 == 1.
        let mut ftms_no_speed = Vec::new();
        ftms_no_speed.extend_from_slice(&0x0041_u16.to_le_bytes());
        ftms_no_speed.extend_from_slice(&180_i16.to_le_bytes());
        let parsed = decode_ftms_indoor_bike(&ftms_no_speed).expect("ftms without speed");
        assert_eq!(parsed.speed_centi_kph, None);
        assert_eq!(parsed.power_w, Some(180));

        // FTMS with Resistance Level (bit 5, 1 byte uint8) + Instantaneous Power (bit 6).
        let ftms_res = [0x60_u8, 0x00, 0xC4, 0x09, 0x05, 0xF0, 0x00];
        let parsed_res = decode_ftms_indoor_bike(&ftms_res).expect("ftms resistance");
        assert_eq!(parsed_res.speed_centi_kph, Some(2_500));
        assert_eq!(parsed_res.power_w, Some(240));

        // FTMS truncated trailing field (bit 7 set without 2 Average Power bytes) rejects.
        assert_eq!(decode_ftms_indoor_bike(&[0xC1_u8, 0x00, 0xF0, 0x00]), None);

        // CPS truncated flag-declared bytes (bit 4 wheel rev present without 6 bytes) rejects.
        assert_eq!(decode_cycling_power(&[0x10_u8, 0x00, 0xF0, 0x00]), None);
        assert!(decode_cycling_power(&[0x00_u8, 0x00, 0xF0, 0x00]).is_some());

        // Duplicate CSC sample does not synthesize 0 m/s speed, and wrong service pair is rejected.
        let mut dup = BleCyclingSensorCodec::with_wheel_circumference_mm(2_100);
        let mut out_dup = Vec::new();
        let sample = csc_wheel_crank(10, 1_000, 5, 1_000);
        dup.ingest_notification(
            BLE_CSC_MEASUREMENT_CHANNEL,
            Some(BLE_CSC_SERVICE_CHANNEL),
            &sample,
            MonotonicTimestamp::new(10),
            &mut out_dup,
        );
        dup.ingest_notification(
            BLE_CSC_MEASUREMENT_CHANNEL,
            Some(BLE_CSC_SERVICE_CHANNEL),
            &sample,
            MonotonicTimestamp::new(20),
            &mut out_dup,
        );
        assert_eq!(out_dup, [] as [cutout_core::SessionOutput; 0]);

        let mut mismatch = BleCyclingSensorCodec::default();
        let mut out_bad_svc = Vec::new();
        mismatch.ingest_notification(
            BLE_CPS_MEASUREMENT_CHANNEL,
            Some(BLE_BATTERY_SERVICE_CHANNEL),
            &[0x00_u8, 0x00, 0xF0, 0x00],
            MonotonicTimestamp::new(10),
            &mut out_bad_svc,
        );
        assert_eq!(out_bad_svc, [] as [cutout_core::SessionOutput; 0]);
    }
}
