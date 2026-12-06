//! Clean-room, read-only `Stark` VARG e-moto BLE attribute telemetry codec.
//!
//! Wire contract (vendor suffix `-5374-6172-4b20-467574757265`):
//! - `6000` / `6004`: >= 2 bytes, raw SOC LE u16 (`soc_raw` preserved without guessed scaling).
//! - `2000` / `2001`: >= 4 bytes, speed LE i16 (`0.1 km/h`) at offset 0, motor RPM LE i16 at offset 2.
//! - `2000` / `2004`: >= 1 byte, active riding map u8.
//! - `1000` / `1002`: >= 18 bytes status (LE u16 bitfields at 0/2/4/6/8, lock at 10,
//!   `lock_time` LE u16 at 11, update at 13, `battery_status` LE u32 at 14).
//! - Multi-characteristic corroboration gate: requires an actually received SOC value AND an
//!   actually received speed/RPM or status value on its distinct characteristic in the same
//!   binding epoch. SOC + map alone or duplicate SOC alone is insufficient; valid zeros count.

use cutout_core::{
    Capabilities, DeviceEvent, GattChannel, MonotonicTimestamp, SessionOutput, Speed,
    TelemetryDelta, VehicleKind,
};

use crate::protocols::{ProtocolEndpointRole, ReadOnlyProtocolCodec, source_verified, wire};

const fn stark_uuid(short_prefix: u16) -> GattChannel {
    let [hi, lo] = short_prefix.to_be_bytes();
    GattChannel::from_bytes([
        0x00, 0x00, hi, lo, 0x53, 0x74, 0x61, 0x72, 0x4b, 0x20, 0x46, 0x75, 0x74, 0x75, 0x72, 0x65,
    ])
}

/// `Stark` VARG status service UUID (`00001000-5374-6172-4b20-467574757265`).
pub const STARK_STATUS_SERVICE: GattChannel = stark_uuid(0x1000);
/// `Stark` VARG status notify characteristic (`00001002-...`).
pub const STARK_STATUS_CHANNEL: GattChannel = stark_uuid(0x1002);

/// `Stark` VARG drive telemetry service UUID (`00002000-...`).
pub const STARK_DRIVE_SERVICE: GattChannel = stark_uuid(0x2000);
/// `Stark` VARG speed/RPM notify characteristic (`00002001-...`).
pub const STARK_SPEED_RPM_CHANNEL: GattChannel = stark_uuid(0x2001);
/// `Stark` VARG riding map notify characteristic (`00002004-...`).
pub const STARK_MAP_CHANNEL: GattChannel = stark_uuid(0x2004);

/// `Stark` VARG battery service UUID (`00006000-...`).
pub const STARK_BATTERY_SERVICE: GattChannel = stark_uuid(0x6000);
/// `Stark` VARG raw SOC notify characteristic (`00006004-...`).
pub const STARK_SOC_CHANNEL: GattChannel = stark_uuid(0x6004);

const SUBSCRIBE_CHANNELS: &[GattChannel] = &[
    STARK_SOC_CHANNEL,
    STARK_SPEED_RPM_CHANNEL,
    STARK_MAP_CHANNEL,
    STARK_STATUS_CHANNEL,
];

/// Decoded `Stark` VARG `1000`/`1002` status payload (>= 18 bytes).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StarkStatus {
    /// Raw LE u16 status bitfields at offsets 0, 2, 4, 6, 8.
    pub bitfields: [u16; 5],
    /// Lock state byte at offset 10.
    pub lock_state: u8,
    /// Lock timer LE u16 at offset 11.
    pub lock_time: u16,
    /// Update flag byte at offset 13.
    pub update_flag: u8,
    /// Battery status bitfield LE u32 at offset 14.
    pub battery_status: u32,
}

/// Decodes a `Stark` VARG `1000`/`1002` status payload requiring at least 18 bytes.
#[must_use]
pub fn decode_status(bytes: &[u8]) -> Option<StarkStatus> {
    if bytes.len() < 18 {
        return None;
    }
    Some(StarkStatus {
        bitfields: [
            wire::le_u16(bytes, 0)?,
            wire::le_u16(bytes, 2)?,
            wire::le_u16(bytes, 4)?,
            wire::le_u16(bytes, 6)?,
            wire::le_u16(bytes, 8)?,
        ],
        lock_state: *bytes.get(10)?,
        lock_time: wire::le_u16(bytes, 11)?,
        update_flag: *bytes.get(13)?,
        battery_status: wire::le_u32(bytes, 14)?,
    })
}

/// Read-only `Stark` VARG BLE attribute telemetry codec.
#[derive(Clone, Debug, Default)]
pub struct StarkVargCodec {
    soc_raw: Option<u16>,
    last_rpm: Option<i16>,
    last_map: Option<u8>,
    last_status: Option<StarkStatus>,
    saw_soc: bool,
    saw_speed_or_status: bool,
    validated_event_count: u64,
}

impl StarkVargCodec {
    /// Returns the preserved raw LE u16 SOC value without imposing unverified scaling.
    #[must_use]
    pub const fn soc_raw(&self) -> Option<u16> {
        self.soc_raw
    }

    /// Returns the most recently observed motor RPM (`2000`/`2001`), if any.
    #[must_use]
    pub const fn last_rpm(&self) -> Option<i16> {
        self.last_rpm
    }

    /// Returns the most recently observed riding map ordinal (`2000`/`2004`), if any.
    #[must_use]
    pub const fn last_map(&self) -> Option<u8> {
        self.last_map
    }

    /// Returns the most recently decoded status payload (`1000`/`1002`), if any.
    #[must_use]
    pub const fn last_status(&self) -> Option<StarkStatus> {
        self.last_status
    }

    /// Returns `true` only when BOTH an actual SOC value (`6000`/`6004`) AND an actual
    /// speed/RPM (`2000`/`2001`) or status (`1000`/`1002`) value arrived in this epoch.
    #[must_use]
    pub const fn is_corroborated(&self) -> bool {
        self.saw_soc && self.saw_speed_or_status
    }
}

impl ReadOnlyProtocolCodec for StarkVargCodec {
    fn protocol_id(&self) -> &'static str {
        "stark-varg"
    }

    fn display_name(&self) -> &'static str {
        "Stark VARG E-Moto"
    }

    fn endpoint_role(&self) -> ProtocolEndpointRole {
        ProtocolEndpointRole::WholeVehicle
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
        self.soc_raw = None;
        self.last_rpm = None;
        self.last_map = None;
        self.last_status = None;
        self.saw_soc = false;
        self.saw_speed_or_status = false;
        self.validated_event_count = 0;
    }

    fn is_corroborated(&self) -> bool {
        Self::is_corroborated(self)
    }

    fn silent_detection_evidence_count(&self) -> u64 {
        self.validated_event_count
    }

    fn ingest_notification(
        &mut self,
        channel: GattChannel,
        service: Option<GattChannel>,
        bytes: &[u8],
        monotonic_ms: MonotonicTimestamp,
        output: &mut Vec<SessionOutput>,
    ) {
        if channel == STARK_SOC_CHANNEL
            && (service.is_none() || service == Some(STARK_BATTERY_SERVICE))
            && let Some(raw) = wire::le_u16(bytes, 0)
        {
            self.soc_raw = Some(raw);
            self.saw_soc = true;
            self.validated_event_count = self.validated_event_count.saturating_add(1);
        } else if channel == STARK_SPEED_RPM_CHANNEL
            && (service.is_none() || service == Some(STARK_DRIVE_SERVICE))
            && bytes.len() >= 4
            && let Some(speed_deci_kph) = wire::le_i16(bytes, 0)
            && let Some(rpm) = wire::le_i16(bytes, 2)
        {
            self.last_rpm = Some(rpm);
            self.saw_speed_or_status = true;
            self.validated_event_count = self.validated_event_count.saturating_add(1);
            let mut delta = TelemetryDelta::empty(monotonic_ms);
            delta.speed = Some(source_verified(Speed::from_deci_kmh(i32::from(
                speed_deci_kph,
            ))));
            output.push(SessionOutput::Event(DeviceEvent::Telemetry(delta)));
        } else if channel == STARK_MAP_CHANNEL
            && (service.is_none() || service == Some(STARK_DRIVE_SERVICE))
            && let Some(&map) = bytes.first()
        {
            self.last_map = Some(map);
        } else if channel == STARK_STATUS_CHANNEL
            && (service.is_none() || service == Some(STARK_STATUS_SERVICE))
            && let Some(status) = decode_status(bytes)
        {
            self.last_status = Some(status);
            self.saw_speed_or_status = true;
            self.validated_event_count = self.validated_event_count.saturating_add(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stark_varg_enforces_corroboration_and_preserves_raw_soc_without_guessed_scaling() {
        let mut codec = StarkVargCodec::default();
        let mut out = Vec::new();

        // SOC raw = 850 (values > 100 must be preserved without clamping or rejecting!)
        codec.ingest_notification(
            STARK_SOC_CHANNEL,
            Some(STARK_BATTERY_SERVICE),
            &850_u16.to_le_bytes(),
            MonotonicTimestamp::new(10),
            &mut out,
        );
        // Duplicate SOC + Map alone must NOT satisfy corroboration.
        codec.ingest_notification(
            STARK_SOC_CHANNEL,
            Some(STARK_BATTERY_SERVICE),
            &850_u16.to_le_bytes(),
            MonotonicTimestamp::new(20),
            &mut out,
        );
        codec.ingest_notification(
            STARK_MAP_CHANNEL,
            Some(STARK_DRIVE_SERVICE),
            &[3],
            MonotonicTimestamp::new(30),
            &mut out,
        );
        assert_eq!(codec.soc_raw(), Some(850));
        assert_eq!(codec.last_map(), Some(3));
        assert!(
            !codec.is_corroborated(),
            "SOC + map alone must NOT corroborate Stark VARG"
        );

        // Stationary zero speed/RPM on 2000/2001 DOES satisfy corroboration.
        codec.ingest_notification(
            STARK_SPEED_RPM_CHANNEL,
            Some(STARK_DRIVE_SERVICE),
            &[0x00, 0x00, 0x00, 0x00],
            MonotonicTimestamp::new(40),
            &mut out,
        );
        assert!(codec.is_corroborated());
        assert_eq!(codec.last_rpm(), Some(0));
        assert_eq!(out.len(), 1);

        // Status characteristic requires >= 18 bytes.
        assert_eq!(decode_status(&[0_u8; 17]), None);
        let mut st = [0_u8; 18];
        st[10] = 1;
        st[14..18].copy_from_slice(&0x0001_0203_u32.to_le_bytes());
        let parsed = decode_status(&st).expect("18-byte status decodes");
        assert_eq!(parsed.lock_state, 1);
        assert_eq!(parsed.battery_status, 0x0001_0203);
    }
}
