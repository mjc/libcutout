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

use arrayvec::ArrayString;
use cutout_core::{
    BatteryLevel, Capabilities, CommandKind, DeviceEvent, Distance, EbikeAssistLevel, FirmwareInfo,
    GattChannel, Measured, MonotonicTimestamp, ReadOnlyResponse, SessionOutput, Speed,
    TelemetryDelta, TransportAction, VehicleKind, Voltage, WriteMode, WritePayload,
};

use crate::gatt::bluetooth_base_uuid;
use crate::protocols::{
    ProtocolEndpointRole, ReadOnlyProtocolCodec, bounded_array_string, source_verified, wire,
};

/// Bluetooth-base `FFE2` write characteristic UUID used by `Mahle` / `ebikemotion`.
pub const MAHLE_WRITE_CHANNEL: GattChannel = bluetooth_base_uuid(0xffe2);

/// Bluetooth-base `FFD1` notify characteristic UUID used by `Mahle` / `ebikemotion`.
pub const MAHLE_NOTIFY_CHANNEL: GattChannel = bluetooth_base_uuid(0xffd1);

/// Exact read-only VIN query bytes (`$S$V#@`).
pub const MAHLE_QUERY_VIN: [u8; 6] = [0x24, 0x53, 0x24, 0x56, 0x23, 0x40];

/// Exact read-only protocol-version query bytes (`$S$P#@`).
pub const MAHLE_QUERY_PROTOCOL: [u8; 6] = [0x24, 0x53, 0x24, 0x50, 0x23, 0x40];

const SUBSCRIBE_CHANNELS: &[GattChannel] = &[MAHLE_NOTIFY_CHANNEL];

/// Normalized `Mahle` / `ebikemotion` protocol version family.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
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
    /// Unrecognized version string preserved verbatim (truncated to 32 bytes).
    Unknown(ArrayString<32>),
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
            other => Self::Unknown(bounded_array_string(other)),
        }
    }
}

/// Decoded `Mahle` / `ebikemotion` telemetry packet.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MahleTelemetry {
    /// Battery SOC percentage (`0..=100`%).
    pub battery_level: BatteryLevel,
    /// Optional pack voltage (when present in layout).
    pub voltage: Option<Voltage>,
    /// Wheel speed.
    pub speed: Speed,
    /// Assist level (`0..=3`).
    pub assist_level: u8,
    /// Total odometer distance.
    pub odometer: Distance,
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
            let battery_level = BatteryLevel::try_from_percent(*bytes.get(2)?)?;
            let speed = Speed::from_deci_kmh(i32::from(wire::be_u16(bytes, 3)?));
            let assist_level = *bytes.get(5)?;
            let odometer = Distance::from_millimetres(
                u64::from(wire::be_u32(bytes, 6)?).saturating_mul(100_000),
            );
            Some(MahleTelemetry {
                battery_level,
                voltage: None,
                speed,
                assist_level,
                odometer,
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
            let battery_level = BatteryLevel::try_from_percent(*bytes.get(2)?)?;
            let voltage = Some(Voltage::from_millivolts(
                i32::from(wire::be_u16(bytes, 3)?).saturating_mul(10),
            ));
            let speed = Speed::from_deci_kmh(i32::from(wire::be_u16(bytes, 5)?));
            let assist_level = *bytes.get(7)?;
            let odometer = Distance::from_millimetres(
                u64::from(wire::be_u32(bytes, 8)?).saturating_mul(100_000),
            );
            Some(MahleTelemetry {
                battery_level,
                voltage,
                speed,
                assist_level,
                odometer,
            })
        }
        MahleProtocolVersion::Unknown(_) => None,
    }
}

/// Read-only `Mahle` / `ebikemotion` ebike protocol codec.
#[derive(Clone, Debug, Default)]
pub struct MahleCodec {
    version: Option<MahleProtocolVersion>,
    vin: Option<ArrayString<32>>,
    last_assist_level: Option<u8>,
    version_poll_attempts: u8,
}

const MAHLE_PROTOCOL_POLL_INTERVAL_MS: u64 = 2_000;
const MAHLE_MAX_PROTOCOL_POLL_ATTEMPTS: u8 = 3;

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
        Capabilities::from_supported_commands([CommandKind::RequestFirmwareInfo])
    }

    fn subscribe_channels(&self) -> &'static [GattChannel] {
        SUBSCRIBE_CHANNELS
    }

    fn encode_read_command(
        &mut self,
        kind: CommandKind,
        _at: MonotonicTimestamp,
        output: &mut Vec<SessionOutput>,
    ) {
        if kind == CommandKind::RequestFirmwareInfo
            && let Ok(bytes) = WritePayload::try_from_slice(&MAHLE_QUERY_PROTOCOL)
        {
            output.push(SessionOutput::Transport(TransportAction::Write {
                channel: MAHLE_WRITE_CHANNEL,
                mode: WriteMode::WithoutResponse,
                bytes,
            }));
        }
    }

    fn reset(&mut self) {
        self.version = None;
        self.vin = None;
        self.last_assist_level = None;
        self.version_poll_attempts = 0;
    }

    fn poll_interval_ms(&self) -> Option<u64> {
        (self.version.is_none() && self.version_poll_attempts < MAHLE_MAX_PROTOCOL_POLL_ATTEMPTS)
            .then_some(MAHLE_PROTOCOL_POLL_INTERVAL_MS)
    }

    fn on_tick(&mut self, monotonic_ms: MonotonicTimestamp, output: &mut Vec<SessionOutput>) {
        if self.version.is_none() && self.version_poll_attempts < MAHLE_MAX_PROTOCOL_POLL_ATTEMPTS {
            self.version_poll_attempts = self.version_poll_attempts.saturating_add(1);
            self.encode_read_command(CommandKind::RequestFirmwareInfo, monotonic_ms, output);
        }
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
            let version = MahleProtocolVersion::parse(text);
            self.version = Some(version);
            let protocol_version = match version {
                MahleProtocolVersion::V100 => Some(100_u16),
                MahleProtocolVersion::V102 => Some(102_u16),
                MahleProtocolVersion::V200 => Some(200_u16),
                MahleProtocolVersion::V300 => Some(300_u16),
                MahleProtocolVersion::Ebm | MahleProtocolVersion::Unknown(_) => None,
            };
            if let Some(proto_ver) = protocol_version {
                output.push(SessionOutput::Event(DeviceEvent::read_only_response(
                    ReadOnlyResponse::Firmware(FirmwareInfo {
                        protocol_version: Some(Measured::reported(proto_ver)),
                        ..FirmwareInfo::default()
                    }),
                )));
            }
            return;
        }
        // VIN reply: "$V<vin>"
        if bytes.get(0..2) == Some(b"$V")
            && let Some(rest) = bytes.get(2..)
            && let Some(text) = wire::ascii_trimmed(rest)
        {
            self.vin = Some(bounded_array_string(text));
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
        delta.battery_level_reported = Some(source_verified(t.battery_level));
        delta.voltage = t.voltage.map(source_verified);
        delta.speed = Some(source_verified(t.speed));
        delta.ebike_assist_level = Some(source_verified(EbikeAssistLevel::from_level(
            t.assist_level,
        )));
        delta.distance = Some(source_verified(t.odometer));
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
        assert_eq!(out.len(), 2);
        assert!(matches!(
            out.first(),
            Some(SessionOutput::Event(DeviceEvent::ReadOnlyResponse(
                ReadOnlyResponse::Firmware(fw)
            ))) if fw.protocol_version.map(|v| v.value) == Some(200)
        ));
        assert!(matches!(
            out.get(1),
            Some(SessionOutput::Event(DeviceEvent::Telemetry(delta)))
                if delta.at_ms == MonotonicTimestamp::new(30)
                    && delta.ebike_assist_level
                        .map(|reading| reading.value.as_level()) == Some(2)
        ));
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

    #[test]
    fn mahle_encodes_explicit_protocol_version_query() {
        let mut codec = MahleCodec::default();
        assert!(
            codec
                .capabilities()
                .supports_command_kind(CommandKind::RequestFirmwareInfo)
        );
        assert!(
            !codec
                .capabilities()
                .supports_command_kind(CommandKind::RequestBatteryInfo)
        );

        let mut out = Vec::new();
        codec.encode_read_command(
            CommandKind::RequestBatteryInfo,
            MonotonicTimestamp::new(10),
            &mut out,
        );
        assert_eq!(out, []);

        codec.encode_read_command(
            CommandKind::RequestFirmwareInfo,
            MonotonicTimestamp::new(20),
            &mut out,
        );
        assert_eq!(out.len(), 1);
        match out.first() {
            Some(SessionOutput::Transport(TransportAction::Write {
                channel,
                mode,
                bytes,
            })) => {
                assert_eq!(*channel, MAHLE_WRITE_CHANNEL);
                assert_eq!(*mode, WriteMode::WithoutResponse);
                assert_eq!(bytes.as_slice(), &MAHLE_QUERY_PROTOCOL);
            }
            other => panic!("expected MAHLE_QUERY_PROTOCOL write, got {other:?}"),
        }
    }
}
