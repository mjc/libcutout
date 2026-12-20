//! Clean-room, wire-aware `Cowboy` ebike BLE protobuf dashboard decoder.
//!
//! Wire presence invariant:
//! - Standard proto3 scalar reflection cannot distinguish an explicitly transmitted `0 km/h`
//!   or `0 W` from an omitted field in a partial dashboard update.
//! - This decoder inspects wire tags directly so an explicit `0` tag updates the live
//!   telemetry snapshot to zero (clearing stale motion/power when the rider stops), while
//!   a partial update omitting those tags retains the previously reported values.
//! - No manufacturer private keys or app secrets are embedded; owner authentication remains
//!   cleanly separated from this pure wire decoder.

use cutout_core::{
    BatteryLevel, Capabilities, DeviceEvent, Distance, GattChannel, MonotonicTimestamp, Power,
    SessionOutput, Speed, TelemetryDelta, VehicleKind,
};

use crate::protocols::proto_wire::{ProtoFieldValue, ProtoWireReader};
use crate::protocols::{ProtocolEndpointRole, ReadOnlyProtocolCodec, source_verified};

/// `Cowboy` dashboard service UUID (`c0b0a000-18eb-499d-b266-2f2910744274`).
pub const COWBOY_SERVICE_CHANNEL: GattChannel = GattChannel::from_bytes([
    0xc0, 0xb0, 0xa0, 0x00, 0x18, 0xeb, 0x49, 0x9d, 0xb2, 0x66, 0x2f, 0x29, 0x10, 0x74, 0x42, 0x74,
]);

/// `Cowboy` dashboard notify characteristic UUID (`c0b0a002-18eb-499d-b266-2f2910744274`).
pub const COWBOY_NOTIFY_CHANNEL: GattChannel = GattChannel::from_bytes([
    0xc0, 0xb0, 0xa0, 0x02, 0x18, 0xeb, 0x49, 0x9d, 0xb2, 0x66, 0x2f, 0x29, 0x10, 0x74, 0x42, 0x74,
]);

const SUBSCRIBE_CHANNELS: &[GattChannel] = &[COWBOY_NOTIFY_CHANNEL];
const MAX_PROTO_BYTES: usize = 512;

/// Wire-aware decoded `Cowboy` dashboard update distinguishing explicit zeros from omissions.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct CowboyDashboardUpdate {
    /// Field 1: vehicle speed, `Some(0)` ONLY if tag 1 appeared explicitly on the wire.
    pub speed: Option<Speed>,
    /// Field 2: motor/rider power, `Some(0)` ONLY if tag 2 appeared explicitly.
    pub power: Option<Power>,
    /// Field 3: battery SOC (`0..=100`%), `Some(x)` ONLY if tag 3 appeared explicitly and in range.
    pub battery_level: Option<BatteryLevel>,
    /// Field 4: trip distance, `Some(x)` ONLY if tag 4 appeared explicitly.
    pub trip_distance: Option<Distance>,
    /// Field 5: total odometer distance, `Some(x)` ONLY if tag 5 appeared explicitly.
    pub odometer: Option<Distance>,
    /// Field 6: assist level, `Some(x)` ONLY if tag 6 appeared explicitly.
    pub assist_level: Option<u8>,
}

impl CowboyDashboardUpdate {
    /// Returns whether at least one known field tag was present on the wire.
    #[must_use]
    pub const fn has_any_field(&self) -> bool {
        self.speed.is_some()
            || self.power.is_some()
            || self.battery_level.is_some()
            || self.trip_distance.is_some()
            || self.odometer.is_some()
            || self.assist_level.is_some()
    }
}

/// Decodes a `Cowboy` dashboard protobuf payload directly from wire tags, preserving explicit
/// zero tags (`0 km/h`, `0 W`) and rejecting malformed framing.
#[must_use]
pub fn decode_cowboy_dashboard(bytes: &[u8]) -> Option<CowboyDashboardUpdate> {
    let mut reader = ProtoWireReader::new(bytes, MAX_PROTO_BYTES).ok()?;
    let mut update = CowboyDashboardUpdate::default();

    while let Some(field) = reader.next_field().ok()? {
        match (field.field_number, field.value) {
            (1, ProtoFieldValue::Varint(raw)) => {
                if let Ok(dkph) = i32::try_from(raw)
                    && (0..=2_000).contains(&dkph)
                {
                    update.speed = Some(Speed::from_deci_kmh(dkph));
                }
            }
            (2, ProtoFieldValue::Varint(raw)) => {
                if let Ok(watts) = i64::try_from(raw)
                    && (0..=5_000).contains(&watts)
                {
                    update.power = Some(Power::from_milliwatts(watts.saturating_mul(1_000)));
                }
            }
            (3, ProtoFieldValue::Varint(raw)) => {
                if let Ok(pct) = u8::try_from(raw) {
                    update.battery_level = BatteryLevel::try_from_percent(pct);
                }
            }
            (4, ProtoFieldValue::Varint(raw)) => {
                if let Ok(metres) = u32::try_from(raw) {
                    update.trip_distance = Some(Distance::from_millimetres(
                        u64::from(metres).saturating_mul(1_000),
                    ));
                }
            }
            (5, ProtoFieldValue::Varint(raw)) => {
                if let Ok(metres) = u32::try_from(raw) {
                    update.odometer = Some(Distance::from_millimetres(
                        u64::from(metres).saturating_mul(1_000),
                    ));
                }
            }
            (6, ProtoFieldValue::Varint(raw)) => {
                if let Ok(level) = u8::try_from(raw) {
                    update.assist_level = Some(level);
                }
            }
            _ => {}
        }
    }
    update.has_any_field().then_some(update)
}

/// Read-only wire-aware `Cowboy` ebike dashboard codec.
#[derive(Clone, Debug, Default)]
pub struct CowboyCodec {
    last_assist_level: Option<u8>,
}

impl CowboyCodec {
    /// Returns the most recently observed assist level, if any.
    #[must_use]
    pub const fn last_assist_level(&self) -> Option<u8> {
        self.last_assist_level
    }
}

impl ReadOnlyProtocolCodec for CowboyCodec {
    fn protocol_id(&self) -> &'static str {
        "cowboy-ebike"
    }

    fn display_name(&self) -> &'static str {
        "Cowboy Ebike Dashboard"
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
        self.last_assist_level = None;
    }

    fn ingest_notification(
        &mut self,
        channel: GattChannel,
        service: Option<GattChannel>,
        bytes: &[u8],
        monotonic_ms: MonotonicTimestamp,
        output: &mut Vec<SessionOutput>,
    ) {
        if channel != COWBOY_NOTIFY_CHANNEL {
            return;
        }
        if let Some(svc) = service
            && svc != COWBOY_SERVICE_CHANNEL
        {
            return;
        }
        let Some(update) = decode_cowboy_dashboard(bytes) else {
            return;
        };
        if let Some(assist) = update.assist_level {
            self.last_assist_level = Some(assist);
        }
        let mut delta = TelemetryDelta::empty(monotonic_ms);
        delta.speed = update.speed.map(source_verified);
        delta.power = update.power.map(source_verified);
        delta.battery_level_reported = update.battery_level.map(source_verified);
        delta.trip_distance = update.trip_distance.map(source_verified);
        delta.distance = update.odometer.map(source_verified);
        output.push(SessionOutput::Event(DeviceEvent::Telemetry(delta)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocols::GenericReadOnlySession;
    use cutout_core::{HostSession, SessionInput};

    fn push_varint_field(buf: &mut Vec<u8>, field: u64, value: u64) {
        let mut push = |mut v: u64| loop {
            let mut b = (v & 0x7f) as u8;
            v >>= 7;
            if v != 0 {
                b |= 0x80;
            }
            buf.push(b);
            if v == 0 {
                break;
            }
        };
        push(field << 3);
        push(value);
    }

    fn ingest_raw(
        host: &mut HostSession<GenericReadOnlySession<CowboyCodec>>,
        bytes: &[u8],
        ms: u64,
    ) {
        host.ingest(SessionInput::Notification {
            channel: COWBOY_NOTIFY_CHANNEL,
            service: Some(COWBOY_SERVICE_CHANNEL),
            bytes,
            monotonic_ms: MonotonicTimestamp::new(ms),
        });
    }

    fn current_speed_mms(host: &HostSession<GenericReadOnlySession<CowboyCodec>>) -> Option<i32> {
        host.session_state()
            .telemetry()
            .current
            .speed
            .map(|s| s.value.as_millimetres_per_second())
    }

    #[test]
    fn cowboy_preserves_explicit_zero_vs_omission_across_valid_zero_omitted_invalid_valid() {
        let mut host = HostSession::new(GenericReadOnlySession::<CowboyCodec>::default());

        // 1. Valid moving frame: 24.5 km/h (245), 180 W, 82% battery
        let mut f1 = Vec::new();
        push_varint_field(&mut f1, 1, 245);
        push_varint_field(&mut f1, 2, 180);
        push_varint_field(&mut f1, 3, 82);
        ingest_raw(&mut host, &f1, 100);
        assert!(current_speed_mms(&host).is_some_and(|v| v > 0));
        assert_eq!(
            host.session_state()
                .telemetry()
                .current
                .power
                .map(|p| p.value.as_milliwatts()),
            Some(180_000)
        );
        assert_eq!(
            host.session_state().telemetry().current.power_domain,
            cutout_core::PowerMeasurementDomain::Unknown,
            "the wire field says motor/rider power without enough detail to prove either domain"
        );
        assert_eq!(
            host.session_state()
                .telemetry()
                .current
                .battery_level_reported
                .map(|b| b.value.as_percent()),
            Some(82)
        );

        // 2. Rider stops: explicit 0 km/h and 0 W (battery omitted) -> clears speed & power to 0, retains 82%.
        let mut f_zero = Vec::new();
        push_varint_field(&mut f_zero, 1, 0);
        push_varint_field(&mut f_zero, 2, 0);
        ingest_raw(&mut host, &f_zero, 200);
        assert_eq!(current_speed_mms(&host), Some(0));
        assert_eq!(
            host.session_state()
                .telemetry()
                .current
                .power
                .map(|p| p.value.as_milliwatts()),
            Some(0)
        );
        assert_eq!(
            host.session_state()
                .telemetry()
                .current
                .battery_level_reported
                .map(|b| b.value.as_percent()),
            Some(82)
        );

        // 3. Partial battery-only update omitting speed/power -> updates battery to 81%, retains 0 speed.
        let mut f_omitted = Vec::new();
        push_varint_field(&mut f_omitted, 3, 81);
        ingest_raw(&mut host, &f_omitted, 300);
        assert_eq!(
            host.session_state()
                .telemetry()
                .current
                .battery_level_reported
                .map(|b| b.value.as_percent()),
            Some(81)
        );
        assert_eq!(current_speed_mms(&host), Some(0));

        // 4. Malformed protobuf bytes -> ignored cleanly without corrupting snapshot.
        ingest_raw(&mut host, &[0xff; 11], 400);
        assert_eq!(
            host.session_state()
                .telemetry()
                .current
                .battery_level_reported
                .map(|b| b.value.as_percent()),
            Some(81)
        );

        // 5. Subsequent valid moving frame updates cleanly.
        let mut f_valid = Vec::new();
        push_varint_field(&mut f_valid, 1, 150);
        ingest_raw(&mut host, &f_valid, 500);
        assert!(current_speed_mms(&host).is_some_and(|v| v > 0));
    }
}
