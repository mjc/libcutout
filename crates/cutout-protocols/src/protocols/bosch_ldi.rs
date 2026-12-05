//! Clean-room, read-only `Bosch` Smart System official Local Device Interface (LDI)
//! wire-aware protobuf telemetry codec.
//!
//! Wire contract:
//! - Service `0000eb20-eaa2-11e9-81b4-2a2ae2dbcce4`, Read/Notify `0000eb21-eaa2-11e9-81b4-2a2ae2dbcce4`.
//! - Bounded protobuf wire parser that inspects actual wire tags so explicitly present zero/false
//!   values count as recognized evidence, while absent defaults, empty messages, and unknown-only
//!   fields do not.
//! - Corroboration tracking follows the proposed LDI policy: at least two distinct recognized
//!   field IDs across notifications (or one correlated read with a recognized field).

use cutout_core::{
    BatteryLevel, Capabilities, DeviceEvent, Distance, GattChannel, MonotonicTimestamp, Power,
    SessionOutput, Speed, TelemetryDelta, VehicleKind,
};

use crate::protocols::{ProtocolEndpointRole, ReadOnlyProtocolCodec, source_verified};

/// `Bosch` official LDI service UUID (`0000eb20-eaa2-11e9-81b4-2a2ae2dbcce4`).
pub const BOSCH_LDI_SERVICE_CHANNEL: GattChannel = GattChannel::from_bytes([
    0x00, 0x00, 0xeb, 0x20, 0xea, 0xa2, 0x11, 0xe9, 0x81, 0xb4, 0x2a, 0x2a, 0xe2, 0xdb, 0xcc, 0xe4,
]);

/// `Bosch` official LDI telemetry Read/Notify characteristic UUID (`0000eb21-...`).
pub const BOSCH_LDI_NOTIFY_CHANNEL: GattChannel = GattChannel::from_bytes([
    0x00, 0x00, 0xeb, 0x21, 0xea, 0xa2, 0x11, 0xe9, 0x81, 0xb4, 0x2a, 0x2a, 0xe2, 0xdb, 0xcc, 0xe4,
]);

const SUBSCRIBE_CHANNELS: &[GattChannel] = &[BOSCH_LDI_NOTIFY_CHANNEL];
const MAX_PROTO_BYTES: usize = 512;

/// One wire-decoded `Bosch` LDI message with explicit field-presence tracking.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct BoschLdiTelemetry {
    /// Field 1: speed in `0.1 km/h`, when explicitly present on the wire.
    pub speed_deci_kph: Option<u32>,
    /// Field 2: cadence in RPM, when explicitly present on the wire.
    pub cadence_rpm: Option<u32>,
    /// Field 3: battery state of charge (`0..=100`%), when explicitly present and in range.
    pub battery_soc_pct: Option<u8>,
    /// Field 4: assist mode ordinal, when explicitly present on the wire.
    pub assist_mode: Option<u8>,
    /// Field 5: rider/motor power in watts, when explicitly present on the wire.
    pub power_w: Option<u32>,
    /// Field 6: total odometer in metres, when explicitly present on the wire.
    pub odometer_metres: Option<u32>,
    /// Bitmask of recognized field numbers present in this message (`1 << field_number`).
    pub recognized_field_mask: u32,
    /// Count of unknown forward-compatible fields skipped cleanly.
    pub unknown_field_count: u16,
}

impl BoschLdiTelemetry {
    /// Returns whether this message carried at least one valid recognized field.
    #[must_use]
    pub const fn has_recognized_field(&self) -> bool {
        self.recognized_field_mask != 0
    }
}

fn read_proto_varint(bytes: &[u8], pos: &mut usize) -> Option<u64> {
    let mut value = 0_u64;
    let mut shift = 0_u32;
    for _ in 0..10 {
        let b = *bytes.get(*pos)?;
        *pos = pos.checked_add(1)?;
        value |= u64::from(b & 0x7f).checked_shl(shift)?;
        if (b & 0x80) == 0 {
            return Some(value);
        }
        shift = shift.checked_add(7)?;
    }
    None
}

fn skip_wire_field(bytes: &[u8], pos: &mut usize, wire_type: u64) -> Option<()> {
    match wire_type {
        0 => {
            let _ = read_proto_varint(bytes, pos)?;
            Some(())
        }
        1 => {
            let end = pos.checked_add(8)?;
            if end > bytes.len() {
                return None;
            }
            *pos = end;
            Some(())
        }
        2 => {
            let len = usize::try_from(read_proto_varint(bytes, pos)?).ok()?;
            let end = pos.checked_add(len)?;
            if end > bytes.len() {
                return None;
            }
            *pos = end;
            Some(())
        }
        5 => {
            let end = pos.checked_add(4)?;
            if end > bytes.len() {
                return None;
            }
            *pos = end;
            Some(())
        }
        _ => None,
    }
}

/// Decodes a bounded `Bosch` LDI protobuf wire payload while preserving explicit zero/false presence
/// and rejecting malformed wire framing or sentinel-only out-of-range fields.
#[must_use]
pub fn decode_bosch_ldi(bytes: &[u8]) -> Option<BoschLdiTelemetry> {
    if bytes.is_empty() || bytes.len() > MAX_PROTO_BYTES {
        return None;
    }
    let mut pos = 0_usize;
    let mut msg = BoschLdiTelemetry::default();

    while pos < bytes.len() {
        let tag = read_proto_varint(bytes, &mut pos)?;
        let field_num = tag >> 3;
        let wire_type = tag & 0x07;
        if field_num == 0 {
            return None;
        }
        match (field_num, wire_type) {
            (1, 0) => {
                let raw = u32::try_from(read_proto_varint(bytes, &mut pos)?).ok()?;
                // Reject invalid sentinel (e.g. u32::MAX)
                if raw <= 2_000 {
                    msg.speed_deci_kph = Some(raw);
                    msg.recognized_field_mask |= 1 << 1;
                }
            }
            (2, 0) => {
                let raw = u32::try_from(read_proto_varint(bytes, &mut pos)?).ok()?;
                if raw <= 300 {
                    msg.cadence_rpm = Some(raw);
                    msg.recognized_field_mask |= 1 << 2;
                }
            }
            (3, 0) => {
                let raw = u8::try_from(read_proto_varint(bytes, &mut pos)?).ok()?;
                if raw <= 100 {
                    msg.battery_soc_pct = Some(raw);
                    msg.recognized_field_mask |= 1 << 3;
                }
            }
            (4, 0) => {
                let raw = u8::try_from(read_proto_varint(bytes, &mut pos)?).ok()?;
                if raw <= 10 {
                    msg.assist_mode = Some(raw);
                    msg.recognized_field_mask |= 1 << 4;
                }
            }
            (5, 0) => {
                let raw = u32::try_from(read_proto_varint(bytes, &mut pos)?).ok()?;
                if raw <= 5_000 {
                    msg.power_w = Some(raw);
                    msg.recognized_field_mask |= 1 << 5;
                }
            }
            (6, 0) => {
                let raw = u32::try_from(read_proto_varint(bytes, &mut pos)?).ok()?;
                if raw < u32::MAX {
                    msg.odometer_metres = Some(raw);
                    msg.recognized_field_mask |= 1 << 6;
                }
            }
            _ => {
                skip_wire_field(bytes, &mut pos, wire_type)?;
                msg.unknown_field_count = msg.unknown_field_count.saturating_add(1);
            }
        }
    }
    Some(msg)
}

/// Read-only `Bosch` Smart System official LDI protocol codec.
#[derive(Clone, Debug, Default)]
pub struct BoschLdiCodec {
    observed_field_mask: u32,
    valid_notification_count: u32,
    last_assist_mode: Option<u8>,
    last_cadence_rpm: Option<u32>,
}

impl BoschLdiCodec {
    /// Returns `true` when at least two valid notifications have accumulated at least two distinct
    /// recognized field IDs on the bound LDI characteristic.
    #[must_use]
    pub const fn is_corroborated(&self) -> bool {
        self.valid_notification_count >= 2 && self.observed_field_mask.count_ones() >= 2
    }

    /// Returns the most recently observed assist mode ordinal, if any.
    #[must_use]
    pub const fn last_assist_mode(&self) -> Option<u8> {
        self.last_assist_mode
    }
}

impl ReadOnlyProtocolCodec for BoschLdiCodec {
    fn protocol_id(&self) -> &'static str {
        "bosch-ldi"
    }

    fn display_name(&self) -> &'static str {
        "Bosch Smart System Official LDI"
    }

    fn endpoint_role(&self) -> ProtocolEndpointRole {
        ProtocolEndpointRole::WholeVehicle
    }

    fn inherent_vehicle_kind(&self) -> Option<VehicleKind> {
        Some(VehicleKind::Ebike)
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities::default()
    }

    fn subscribe_channels(&self) -> &'static [GattChannel] {
        SUBSCRIBE_CHANNELS
    }

    fn reset(&mut self) {
        self.observed_field_mask = 0;
        self.valid_notification_count = 0;
        self.last_assist_mode = None;
        self.last_cadence_rpm = None;
    }

    fn ingest_notification(
        &mut self,
        channel: GattChannel,
        service: Option<GattChannel>,
        bytes: &[u8],
        monotonic_ms: MonotonicTimestamp,
        output: &mut Vec<SessionOutput>,
    ) {
        if channel != BOSCH_LDI_NOTIFY_CHANNEL {
            return;
        }
        if let Some(svc) = service
            && svc != BOSCH_LDI_SERVICE_CHANNEL
        {
            return;
        }
        let Some(msg) = decode_bosch_ldi(bytes) else {
            return;
        };
        // Empty or unknown-only / sentinel-only messages do not corroborate or emit telemetry.
        if !msg.has_recognized_field() {
            return;
        }
        self.observed_field_mask |= msg.recognized_field_mask;
        self.valid_notification_count = self.valid_notification_count.saturating_add(1);
        if let Some(mode) = msg.assist_mode {
            self.last_assist_mode = Some(mode);
        }
        if let Some(cadence) = msg.cadence_rpm {
            self.last_cadence_rpm = Some(cadence);
        }

        let mut delta = TelemetryDelta::empty(monotonic_ms);
        if let Some(dkph) = msg.speed_deci_kph
            && let Ok(dkph_i32) = i32::try_from(dkph)
        {
            delta.speed = Some(source_verified(Speed::from_deci_kmh(dkph_i32)));
        }
        if let Some(soc) = msg.battery_soc_pct.and_then(BatteryLevel::try_from_percent) {
            delta.battery_level_reported = Some(source_verified(soc));
        }
        if let Some(watts) = msg.power_w {
            delta.power = Some(source_verified(Power::from_milliwatts(
                i64::from(watts).saturating_mul(1_000),
            )));
        }
        if let Some(metres) = msg.odometer_metres {
            delta.distance = Some(source_verified(Distance::from_millimetres(
                u64::from(metres).saturating_mul(1_000),
            )));
        }
        output.push(SessionOutput::Event(DeviceEvent::Telemetry(delta)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode_varint_field(field_num: u64, value: u64) -> Vec<u8> {
        let mut out = Vec::new();
        let mut push_varint = |mut v: u64| loop {
            let mut b = (v & 0x7f) as u8;
            v >>= 7;
            if v != 0 {
                b |= 0x80;
            }
            out.push(b);
            if v == 0 {
                break;
            }
        };
        push_varint(field_num << 3);
        push_varint(value);
        out
    }

    #[test]
    fn bosch_ldi_distinguishes_explicit_zero_from_empty_and_unknown_only() {
        // Empty payload -> rejected
        assert_eq!(decode_bosch_ldi(&[]), None);

        // Unknown-only field (field 99 = 7) -> valid protobuf, zero recognized fields, no corroboration
        let unknown_only = encode_varint_field(99, 7);
        let parsed_unknown = decode_bosch_ldi(&unknown_only).expect("valid unknown protobuf");
        assert!(!parsed_unknown.has_recognized_field());
        assert_eq!(parsed_unknown.unknown_field_count, 1);

        let mut codec = BoschLdiCodec::default();
        let mut out = Vec::new();
        codec.ingest_notification(
            BOSCH_LDI_NOTIFY_CHANNEL,
            Some(BOSCH_LDI_SERVICE_CHANNEL),
            &unknown_only,
            MonotonicTimestamp::new(10),
            &mut out,
        );
        assert_eq!(out.len(), 0);
        assert!(!codec.is_corroborated());

        // Explicit zero speed (field 1 = 0) counts as recognized field 1!
        let zero_speed = encode_varint_field(1, 0);
        codec.ingest_notification(
            BOSCH_LDI_NOTIFY_CHANNEL,
            Some(BOSCH_LDI_SERVICE_CHANNEL),
            &zero_speed,
            MonotonicTimestamp::new(20),
            &mut out,
        );
        assert_eq!(out.len(), 1);
        assert!(
            !codec.is_corroborated(),
            "single distinct field must not satisfy 2-field notification corroboration"
        );

        // Second notification with battery SOC = 88% (field 3 = 88) satisfies 2 distinct fields.
        let soc_frame = encode_varint_field(3, 88);
        codec.ingest_notification(
            BOSCH_LDI_NOTIFY_CHANNEL,
            Some(BOSCH_LDI_SERVICE_CHANNEL),
            &soc_frame,
            MonotonicTimestamp::new(30),
            &mut out,
        );
        assert_eq!(out.len(), 2);
        assert!(codec.is_corroborated());
    }
}
