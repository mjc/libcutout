//! Clean-room, read-only `Mahle` / `ebikemotion` (`X35` / `X20`) ebike BLE telemetry codec.
//!
//! Wire contract:
//! - Channel: Bluetooth-base write `0000ffe2-...`, notify `0000ffd1-...`.
//! - Read-only ASCII queries: VIN `$S$V#@` (`24 53 24 56 23 40`), protocol version `$S$P#@`
//!   (`24 53 24 50 23 40`).
//! - Protocol versions normalized explicitly: `EBM`, `100`, `102`, `200`, `300`.
//! - Layout separation: 19-byte legacy `EBM` telemetry notifications stay strictly distinct from
//!   20-byte `Mahle` (`100`/`102`/`200`/`300`) telemetry notifications; missing version never
//!   silently falls back as protocol proof.

use cutout_core::{
    BatteryLevel, Capabilities, DeviceEvent, Distance, GattChannel, MonotonicTimestamp,
    SessionOutput, Speed, TelemetryDelta, VehicleKind, Voltage,
};

use crate::protocols::{ProtocolEndpointRole, ReadOnlyProtocolCodec, source_verified, wire};

/// Bluetooth-base `FFE2` write characteristic UUID used by `Mahle` / `ebikemotion`.
pub const MAHLE_WRITE_CHANNEL: GattChannel = GattChannel::from_bytes([
    0x00, 0x00, 0xff, 0xe2, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0x80, 0x5f, 0x9b, 0x34, 0xfb,
]);

/// Bluetooth-base `FFD1` notify characteristic UUID used by `Mahle` / `ebikemotion`.
pub const MAHLE_NOTIFY_CHANNEL: GattChannel = GattChannel::from_bytes([
    0x00, 0x00, 0xff, 0xd1, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0x80, 0x5f, 0x9b, 0x34, 0xfb,
]);

/// Exact read-only VIN query bytes (`$S$V#@`).
pub const MAHLE_QUERY_VIN: [u8; 6] = [0x24, 0x53, 0x24, 0x56, 0x23, 0x40];

/// Exact read-only protocol-version query bytes (`$S$P#@`).
pub const MAHLE_QUERY_PROTOCOL: [u8; 6] = [0x24, 0x53, 0x24, 0x50, 0x23, 0x40];

const SUBSCRIBE_CHANNELS: &[GattChannel] = &[MAHLE_NOTIFY_CHANNEL];

/// Normalized `Mahle` / `ebikemotion` protocol version family.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum MahleProtocolVersion {
    /// Legacy `EBM` (19-byte telemetry layout).
    Ebm,
    /// Protocol `100` (20-byte layout).
    V100,
    /// Protocol `102` (20-byte layout).
    V102,
    /// Protocol `200` (20-byte layout).
    V200,
    /// Protocol `300` (20-byte layout).
    V300,
    /// Unrecognized version string preserved verbatim.
    Unknown(String),
}

impl MahleProtocolVersion {
    /// Normalizes a raw ASCII version reply (for example `"EBM"`, `"200"`, `"v200"`, `"300"`).
    #[must_use]
    pub fn parse(raw: &str) -> Self {
        let trimmed = raw.trim().trim_start_matches(['v', 'V']);
        match trimmed {
            "EBM" | "ebm" => Self::Ebm,
            "100" => Self::V100,
            "102" => Self::V102,
            "200" => Self::V200,
            "300" => Self::V300,
            other => Self::Unknown(other.to_owned()),
        }
    }
}

/// Decoded `Mahle` / `ebikemotion` telemetry packet.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MahleTelemetry {
    /// Battery SOC percentage (`0..=100`).
    pub soc_pct: u8,
    /// Optional pack voltage in millivolts (when present in layout).
    pub voltage_mv: Option<i32>,
    /// Wheel speed in `0.1 km/h`.
    pub speed_deci_kph: u16,
    /// Assist level (`0..=3`).
    pub assist_level: u8,
    /// Total odometer in hectometres (`0.1 km`).
    pub odometer_hectometres: u32,
}

/// Decodes a 19-byte legacy `EBM` notification or a 20-byte `Mahle` (`100`–`300`) notification
/// strictly according to the established [`MahleProtocolVersion`].
#[must_use]
pub fn decode_telemetry(version: &MahleProtocolVersion, bytes: &[u8]) -> Option<MahleTelemetry> {
    match version {
        MahleProtocolVersion::Ebm => {
            // 19-byte EBM layout: [0..2]=0x24 0x45 ("$E"), [2]=soc, [3..5]=speed (BE u16, 0.1 kph),
            // [5]=assist, [6..10]=odometer (BE u32, 0.1 km), [15..18]="EBM" or marker.
            if bytes.len() != 19 || bytes.get(0..2) != Some(b"$E") {
                return None;
            }
            let soc_pct = *bytes.get(2)?;
            if soc_pct > 100 {
                return None;
            }
            let speed_deci_kph = wire::be_u16(bytes, 3)?;
            let assist_level = *bytes.get(5)?;
            let odometer_hectometres = wire::be_u32(bytes, 6)?;
            Some(MahleTelemetry {
                soc_pct,
                voltage_mv: None,
                speed_deci_kph,
                assist_level,
                odometer_hectometres,
            })
        }
        MahleProtocolVersion::V100
        | MahleProtocolVersion::V102
        | MahleProtocolVersion::V200
        | MahleProtocolVersion::V300 => {
            // 20-byte Mahle layout: [0..2]=0x24 0x4D ("$M"), [2]=soc, [3..5]=voltage (BE u16, 0.01 V),
            // [5..7]=speed (BE u16, 0.1 kph), [7]=assist, [8..12]=odometer (BE u32, 0.1 km).
            if bytes.len() != 20 || bytes.get(0..2) != Some(b"$M") {
                return None;
            }
            let soc_pct = *bytes.get(2)?;
            if soc_pct > 100 {
                return None;
            }
            let voltage_mv = Some(i32::from(wire::be_u16(bytes, 3)?).saturating_mul(10));
            let speed_deci_kph = wire::be_u16(bytes, 5)?;
            let assist_level = *bytes.get(7)?;
            let odometer_hectometres = wire::be_u32(bytes, 8)?;
            Some(MahleTelemetry {
                soc_pct,
                voltage_mv,
                speed_deci_kph,
                assist_level,
                odometer_hectometres,
            })
        }
        MahleProtocolVersion::Unknown(_) => None,
    }
}

/// Read-only `Mahle` / `ebikemotion` ebike protocol codec.
#[derive(Clone, Debug, Default)]
pub struct MahleCodec {
    version: Option<MahleProtocolVersion>,
    vin: Option<String>,
    last_assist_level: Option<u8>,
}

impl MahleCodec {
    /// Returns the established protocol version, if a `$P` response has been observed.
    #[must_use]
    pub const fn protocol_version(&self) -> Option<&MahleProtocolVersion> {
        self.version.as_ref()
    }

    /// Returns the observed VIN string, if a `$V` response has been observed.
    #[must_use]
    pub fn vin(&self) -> Option<&str> {
        self.vin.as_deref()
    }
}

impl ReadOnlyProtocolCodec for MahleCodec {
    fn protocol_id(&self) -> &'static str {
        "mahle-ebikemotion"
    }

    fn display_name(&self) -> &'static str {
        "Mahle / ebikemotion Ebike"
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
        self.version = None;
        self.vin = None;
        self.last_assist_level = None;
    }

    fn ingest_notification(
        &mut self,
        channel: GattChannel,
        _service: Option<GattChannel>,
        bytes: &[u8],
        monotonic_ms: MonotonicTimestamp,
        output: &mut Vec<SessionOutput>,
    ) {
        if channel != MAHLE_NOTIFY_CHANNEL {
            return;
        }
        // Protocol version reply: "$P<version>"
        if bytes.get(0..2) == Some(b"$P")
            && let Some(rest) = bytes.get(2..)
            && let Some(text) = wire::ascii_trimmed(rest)
        {
            self.version = Some(MahleProtocolVersion::parse(text));
            return;
        }
        // VIN reply: "$V<vin>"
        if bytes.get(0..2) == Some(b"$V")
            && let Some(rest) = bytes.get(2..)
            && let Some(text) = wire::ascii_trimmed(rest)
        {
            self.vin = Some(text.to_owned());
            return;
        }
        // Never fall back to a guessed telemetry layout before protocol version is known.
        let Some(ref version) = self.version else {
            return;
        };
        let Some(t) = decode_telemetry(version, bytes) else {
            return;
        };
        self.last_assist_level = Some(t.assist_level);
        let mut delta = TelemetryDelta::empty(monotonic_ms);
        if let Some(level) = BatteryLevel::try_from_percent(t.soc_pct) {
            delta.battery_level_reported = Some(source_verified(level));
        }
        if let Some(mv) = t.voltage_mv {
            delta.voltage = Some(source_verified(Voltage::from_millivolts(mv)));
        }
        delta.speed = Some(source_verified(Speed::from_deci_kmh(i32::from(
            t.speed_deci_kph,
        ))));
        delta.distance = Some(source_verified(Distance::from_millimetres(
            u64::from(t.odometer_hectometres).saturating_mul(100_000),
        )));
        output.push(SessionOutput::Event(DeviceEvent::Telemetry(delta)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mahle_verifies_queries_version_normalization_and_19_vs_20_byte_layouts() {
        assert_eq!(&MAHLE_QUERY_VIN, b"$S$V#@");
        assert_eq!(&MAHLE_QUERY_PROTOCOL, b"$S$P#@");
        assert_eq!(
            MahleProtocolVersion::parse("EBM"),
            MahleProtocolVersion::Ebm
        );
        assert_eq!(
            MahleProtocolVersion::parse("v200"),
            MahleProtocolVersion::V200
        );

        let mut frame20 = [0_u8; 20];
        frame20[0..2].copy_from_slice(b"$M");
        frame20[2] = 81;
        frame20[3..5].copy_from_slice(&3840_u16.to_be_bytes());
        frame20[5..7].copy_from_slice(&215_u16.to_be_bytes());
        frame20[7] = 2;
        frame20[8..12].copy_from_slice(&1250_u32.to_be_bytes());

        // Missing version must NOT decode telemetry.
        let mut codec = MahleCodec::default();
        let mut out = Vec::new();
        codec.ingest_notification(
            MAHLE_NOTIFY_CHANNEL,
            None,
            &frame20,
            MonotonicTimestamp::new(10),
            &mut out,
        );
        assert_eq!(out.len(), 0);

        // Once $P200 establishes v200, 20-byte layout decodes and 19-byte EBM layout is rejected.
        codec.ingest_notification(
            MAHLE_NOTIFY_CHANNEL,
            None,
            b"$P200",
            MonotonicTimestamp::new(20),
            &mut out,
        );
        codec.ingest_notification(
            MAHLE_NOTIFY_CHANNEL,
            None,
            &frame20,
            MonotonicTimestamp::new(30),
            &mut out,
        );
        assert_eq!(out.len(), 1);
        assert!(decode_telemetry(&MahleProtocolVersion::V200, &[0_u8; 19]).is_none());

        // Legacy 19-byte EBM layout decodes under Ebm only.
        let mut frame19 = [0_u8; 19];
        frame19[0..2].copy_from_slice(b"$E");
        frame19[2] = 65;
        frame19[3..5].copy_from_slice(&180_u16.to_be_bytes());
        frame19[5] = 1;
        frame19[6..10].copy_from_slice(&500_u32.to_be_bytes());
        assert!(decode_telemetry(&MahleProtocolVersion::Ebm, &frame19).is_some());
        assert!(decode_telemetry(&MahleProtocolVersion::Ebm, &frame20).is_none());
    }
}
