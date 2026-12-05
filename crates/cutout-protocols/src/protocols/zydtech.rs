//! Clean-room, read-only `Zydtech` / `ePowerFun` ePF-1 scooter telemetry codec.
//!
//! Wire contract:
//! - Channel: binary data service `0000f1f0-...`, write `0000f1f1-...`, notify `0000f1f2-...`.
//!   Separate AT service `F2F0`/`F2F1`/`F2F2` is intentionally excluded.
//! - Envelope: fixed 25-byte packet (`byte[0] == 0xAF`, `byte[1] == 0x00`, `byte[2] == 0x19`),
//!   trailing 2-byte `CRC16/MODBUS` **little-endian** over bytes `0..23`.
//! - Collision rule: `F1F0` overlaps `Backfire` Zealot S (`AC 00 19 ... F4 88`). Byte 0 (`0xAF`)
//!   strictly rejects `Backfire` (`0xAC`) frames cleanly.

use cutout_core::{
    BatteryCurrent, BatteryLevel, Capabilities, DeviceEvent, Distance, GattChannel,
    MonotonicTimestamp, SessionOutput, Speed, TelemetryDelta, Temperature, VehicleKind, Voltage,
};

use crate::NotificationBufferState;

use crate::gatt::{
    SHARED_F1F0_SERVICE_CHANNEL, SHARED_F1F1_WRITE_CHANNEL, SHARED_F1F2_NOTIFY_CHANNEL,
};
use crate::protocols::stream::{BoundedStreamBuffer, FrameScan};
use crate::protocols::{ProtocolEndpointRole, ReadOnlyProtocolCodec, source_verified, wire};
use crate::wire_crc::crc16_modbus;

/// Shared `F1F0` binary service UUID used by `Zydtech` / `ePowerFun` scooters.
pub const ZYDTECH_SERVICE_CHANNEL: GattChannel = SHARED_F1F0_SERVICE_CHANNEL;

/// `F1F1` write characteristic UUID (unused by read-only telemetry session).
pub const ZYDTECH_WRITE_CHANNEL: GattChannel = SHARED_F1F1_WRITE_CHANNEL;

/// `F1F2` notify characteristic UUID carrying 25-byte `Zydtech` telemetry packets.
pub const ZYDTECH_NOTIFY_CHANNEL: GattChannel = SHARED_F1F2_NOTIFY_CHANNEL;

const SUBSCRIBE_CHANNELS: &[GattChannel] = &[ZYDTECH_NOTIFY_CHANNEL];
const FRAME_LEN: usize = 25;
const HEADER: [u8; 3] = [0xaf, 0x00, 0x19];
const MAX_BUFFER_LEN: usize = 256;

/// Decoded 25-byte `Zydtech` / `ePowerFun` ePF-1 Packet Type 1 telemetry report.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ZydtechReport {
    /// Selected gear index (`0..=2`).
    pub gear: u8,
    /// State of charge (`0..=100`%).
    pub battery_level: BatteryLevel,
    /// Vehicle speed.
    pub speed: Speed,
    /// Pack voltage.
    pub voltage: Voltage,
    /// Unsigned battery current magnitude (wire polarity is unspecified).
    pub current: BatteryCurrent,
    /// Controller temperature.
    pub controller_temperature: Temperature,
    /// Trip distance.
    pub trip_distance: Distance,
    /// Total odometer distance.
    pub odometer: Distance,
    /// Raw unknown byte at offset 15 preserved as evidence.
    pub raw_byte15: u8,
}

impl ZydtechReport {
    /// Parses one complete 25-byte `Zydtech` ePF-1 frame with `CRC16/MODBUS` LE.
    #[must_use]
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() != FRAME_LEN || bytes.get(..3) != Some(&HEADER[..]) || *bytes.get(3)? != 0x01
        {
            return None;
        }
        let body = bytes.get(..23)?;
        let stored_crc = wire::le_u16(bytes, 23)?;
        if crc16_modbus(body) != stored_crc {
            return None;
        }
        let battery_level = BatteryLevel::try_from_percent(*bytes.get(5)?)?;
        let gear = *bytes.get(4)?;
        let speed = Speed::from_milli_kmh(i32::from(wire::be_u16(bytes, 6)?));
        let voltage =
            Voltage::from_millivolts(i32::from(wire::be_u16(bytes, 10)?).saturating_mul(100));
        let current =
            BatteryCurrent::unknown(u32::from(wire::be_u16(bytes, 12)?).saturating_mul(10));
        let controller_temperature =
            Temperature::from_millicelsius(i32::from(*bytes.get(14)?).saturating_mul(1_000));
        let raw_byte15 = *bytes.get(15)?;
        let trip_distance =
            Distance::from_millimetres(u64::from(wire::be_u16(bytes, 16)?).saturating_mul(100_000));
        let odometer =
            Distance::from_millimetres(u64::from(wire::be_u24(bytes, 18)?).saturating_mul(100_000));

        Some(Self {
            gear,
            battery_level,
            speed,
            voltage,
            current,
            controller_temperature,
            trip_distance,
            odometer,
            raw_byte15,
        })
    }

    fn to_delta(self, at_ms: MonotonicTimestamp) -> TelemetryDelta {
        let mut delta = TelemetryDelta::empty(at_ms);
        delta.battery_level_reported = Some(source_verified(self.battery_level));
        delta.speed = Some(source_verified(self.speed));
        delta.voltage = Some(source_verified(self.voltage));
        delta.battery_current = Some(source_verified(self.current));
        delta.controller_temperature = Some(source_verified(self.controller_temperature));
        delta.trip_distance = Some(source_verified(self.trip_distance));
        delta.distance = Some(source_verified(self.odometer));
        delta
    }
}

/// Zero-allocation streaming reassembler for 25-byte `Zydtech` ePF-1 notifications.
#[derive(Clone, Debug, Default)]
pub struct ZydtechFrameDecoder {
    buffer: BoundedStreamBuffer<MAX_BUFFER_LEN>,
}

impl ZydtechFrameDecoder {
    /// Discards buffered partial bytes.
    pub fn reset(&mut self) {
        self.buffer.reset();
    }

    /// Returns whether partial notification bytes are currently buffered.
    #[must_use]
    pub fn buffer_state(&self) -> NotificationBufferState {
        self.buffer.buffer_state()
    }

    /// Feeds raw notification bytes and invokes `on_report` for each validated report without allocating.
    pub fn feed_bytes(&mut self, bytes: &[u8], on_report: impl FnMut(ZydtechReport)) {
        self.buffer.feed_with_magic(
            bytes,
            &HEADER,
            |buf| {
                if buf.len() < FRAME_LEN {
                    return FrameScan::NeedMore;
                }
                let Some(candidate) = buf.get(..FRAME_LEN) else {
                    return FrameScan::Invalid;
                };
                match ZydtechReport::decode(candidate) {
                    Some(report) => FrameScan::Complete {
                        frame: report,
                        consumed: FRAME_LEN,
                    },
                    None => FrameScan::Invalid,
                }
            },
            on_report,
        );
    }

    /// Feeds raw notification bytes and collects all validated reports.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<ZydtechReport> {
        let mut out = Vec::new();
        self.feed_bytes(bytes, |report| out.push(report));
        out
    }
}

/// Read-only `Zydtech` / `ePowerFun` ePF-1 scooter protocol codec.
#[derive(Clone, Debug, Default)]
pub struct ZydtechCodec {
    decoder: ZydtechFrameDecoder,
}

impl ReadOnlyProtocolCodec for ZydtechCodec {
    fn protocol_id(&self) -> &'static str {
        "zydtech-epf1"
    }

    fn display_name(&self) -> &'static str {
        "Zydtech / ePowerFun ePF-1 Scooter"
    }

    fn endpoint_role(&self) -> ProtocolEndpointRole {
        ProtocolEndpointRole::WholeVehicle
    }

    fn inherent_vehicle_kind(&self) -> Option<VehicleKind> {
        Some(VehicleKind::Scooter)
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities::default()
    }

    fn subscribe_channels(&self) -> &'static [GattChannel] {
        SUBSCRIBE_CHANNELS
    }

    fn reset(&mut self) {
        self.decoder.reset();
    }

    fn notification_buffer_state(&self) -> NotificationBufferState {
        self.decoder.buffer_state()
    }

    fn ingest_notification(
        &mut self,
        channel: GattChannel,
        service: Option<GattChannel>,
        bytes: &[u8],
        monotonic_ms: MonotonicTimestamp,
        output: &mut Vec<SessionOutput>,
    ) {
        if channel != ZYDTECH_NOTIFY_CHANNEL {
            return;
        }
        if let Some(svc) = service
            && svc != ZYDTECH_SERVICE_CHANNEL
        {
            return;
        }
        self.decoder.feed_bytes(bytes, |report| {
            output.push(SessionOutput::Event(DeviceEvent::Telemetry(
                report.to_delta(monotonic_ms),
            )));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::assert_streaming_codec_matrix;

    // Documented golden vector from pinned ZydDash BLE_Telemetry.md (CRC 0x0C06 -> LE 06 0C).
    const GOLDEN_EPF1: [u8; 25] = [
        0xaf, 0x00, 0x19, 0x01, 0x02, 0x30, 0x00, 0x00, 0x00, 0x00, 0x01, 0x70, 0x00, 0x00, 0x18,
        0x00, 0x01, 0x10, 0x00, 0x01, 0x10, 0x0c, 0x02, 0x06, 0x0c,
    ];

    // Archived Backfire Zealot S vector on shared F1F0/F1F2 (CRC 0x88F4 -> LE F4 88).
    const BACKFIRE_VECTOR: [u8; 25] = [
        0xac, 0x00, 0x19, 0x01, 0x01, 0x46, 0x00, 0x00, 0x00, 0x00, 0xb8, 0xa7, 0x00, 0x07, 0x00,
        0x00, 0x00, 0x01, 0x00, 0x03, 0x6e, 0x80, 0x00, 0xf4, 0x88,
    ];

    #[test]
    fn zydtech_golden_vector_passes_streaming_matrix_with_exact_values() {
        let mut corrupt = GOLDEN_EPF1;
        corrupt[24] ^= 0x01;
        let events = assert_streaming_codec_matrix::<ZydtechCodec>(
            ZYDTECH_NOTIFY_CHANNEL,
            Some(ZYDTECH_SERVICE_CHANNEL),
            &GOLDEN_EPF1,
            &corrupt,
        );
        let Some(DeviceEvent::Telemetry(delta)) = events.first() else {
            panic!("expected telemetry delta");
        };
        assert_eq!(
            delta.battery_level_reported.map(|b| b.value.as_percent()),
            Some(48)
        );
        assert_eq!(delta.voltage.map(|v| v.value.as_millivolts()), Some(36_800));
        assert_eq!(
            delta
                .controller_temperature
                .map(|t| t.value.as_millicelsius()),
            Some(24_000)
        );
        assert_eq!(
            delta.trip_distance.map(|d| d.value.as_millimetres()),
            Some(27_200_000)
        );
        assert_eq!(
            delta.distance.map(|d| d.value.as_millimetres()),
            Some(27_200_000)
        );
    }

    #[test]
    fn zydtech_rejects_backfire_on_shared_f1f0() {
        assert_eq!(ZydtechReport::decode(&BACKFIRE_VECTOR), None);
        let mut codec = ZydtechCodec::default();
        let mut out = Vec::new();
        codec.ingest_notification(
            ZYDTECH_NOTIFY_CHANNEL,
            Some(ZYDTECH_SERVICE_CHANNEL),
            &BACKFIRE_VECTOR,
            MonotonicTimestamp::new(10),
            &mut out,
        );
        assert_eq!(out.len(), 0);
    }

    #[test]
    fn zydtech_rejects_non_packet_type_1_even_with_valid_crc() {
        let mut other = [0_u8; FRAME_LEN];
        other[0..3].copy_from_slice(&HEADER);
        other[3] = 0x02;
        other[5] = 50;
        let crc = crc16_modbus(&other[..23]);
        other[23..25].copy_from_slice(&crc.to_le_bytes());
        assert_eq!(ZydtechReport::decode(&other), None);
    }
}
