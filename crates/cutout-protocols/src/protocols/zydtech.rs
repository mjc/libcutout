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

use crate::protocols::{ProtocolEndpointRole, ReadOnlyProtocolCodec, source_verified, wire};
use crate::wire_crc::crc16_modbus;

/// Shared `F1F0` binary service UUID used by `Zydtech` / `ePowerFun` scooters.
pub const ZYDTECH_SERVICE_CHANNEL: GattChannel = GattChannel::from_bytes([
    0x00, 0x00, 0xf1, 0xf0, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0x80, 0x5f, 0x9b, 0x34, 0xfb,
]);

/// `F1F1` write characteristic UUID (unused by read-only telemetry session).
pub const ZYDTECH_WRITE_CHANNEL: GattChannel = GattChannel::from_bytes([
    0x00, 0x00, 0xf1, 0xf1, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0x80, 0x5f, 0x9b, 0x34, 0xfb,
]);

/// `F1F2` notify characteristic UUID carrying 25-byte `Zydtech` telemetry packets.
pub const ZYDTECH_NOTIFY_CHANNEL: GattChannel = GattChannel::from_bytes([
    0x00, 0x00, 0xf1, 0xf2, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0x80, 0x5f, 0x9b, 0x34, 0xfb,
]);

const SUBSCRIBE_CHANNELS: &[GattChannel] = &[ZYDTECH_NOTIFY_CHANNEL];
const FRAME_LEN: usize = 25;
const EPF_ADDRESS: u8 = 0xaf;
const PACKET_TYPE_1: u8 = 0x00;
const LENGTH_BYTE: u8 = 0x19;
const MAX_BUFFER_LEN: usize = 256;

/// Decoded 25-byte `Zydtech` / `ePowerFun` ePF-1 Packet Type 1 telemetry report.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ZydtechReport {
    /// Selected gear index (`0..=2`).
    pub gear: u8,
    /// State of charge (`0..=100`%).
    pub soc_pct: u8,
    /// Speed in milli-km/h (`0.001 km/h`).
    pub speed_milli_kph: i32,
    /// Pack voltage in millivolts (`raw * 100`).
    pub voltage_mv: i32,
    /// Battery current magnitude in milliamps (`raw * 10`).
    pub current_ma: u32,
    /// Controller temperature in millicelsius (`raw * 1000`).
    pub temperature_mc: i32,
    /// Trip distance in hectometres (`0.1 km`).
    pub trip_hectometres: u16,
    /// Total odometer in hectometres (`0.1 km`).
    pub odometer_hectometres: u32,
    /// Raw unknown byte at offset 15 preserved as evidence.
    pub raw_byte15: u8,
}

impl ZydtechReport {
    /// Parses one complete 25-byte `Zydtech` ePF-1 frame with `CRC16/MODBUS` LE.
    #[must_use]
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() != FRAME_LEN {
            return None;
        }
        if *bytes.first()? != EPF_ADDRESS
            || *bytes.get(1)? != PACKET_TYPE_1
            || *bytes.get(2)? != LENGTH_BYTE
        {
            return None;
        }
        let body = bytes.get(..23)?;
        let stored_crc = wire::le_u16(bytes, 23)?;
        if crc16_modbus(body) != stored_crc {
            return None;
        }
        let soc_pct = *bytes.get(5)?;
        if soc_pct > 100 {
            return None;
        }
        let gear = *bytes.get(4)?;
        let speed_milli_kph = i32::from(wire::be_u16(bytes, 6)?);
        let voltage_mv = i32::from(wire::be_u16(bytes, 10)?).saturating_mul(100);
        let current_ma = u32::from(wire::be_u16(bytes, 12)?).saturating_mul(10);
        let temperature_mc = i32::from(*bytes.get(14)?).saturating_mul(1_000);
        let raw_byte15 = *bytes.get(15)?;
        let trip_hectometres = wire::be_u16(bytes, 16)?;
        let odometer_hectometres = wire::be_u24(bytes, 18)?;

        Some(Self {
            gear,
            soc_pct,
            speed_milli_kph,
            voltage_mv,
            current_ma,
            temperature_mc,
            trip_hectometres,
            odometer_hectometres,
            raw_byte15,
        })
    }

    fn to_delta(self, at_ms: MonotonicTimestamp) -> TelemetryDelta {
        let mut delta = TelemetryDelta::empty(at_ms);
        if let Some(level) = BatteryLevel::try_from_percent(self.soc_pct) {
            delta.battery_level_reported = Some(source_verified(level));
        }
        delta.speed = Some(source_verified(Speed::from_milli_kmh(self.speed_milli_kph)));
        delta.voltage = Some(source_verified(Voltage::from_millivolts(self.voltage_mv)));
        delta.battery_current = Some(source_verified(BatteryCurrent::unknown(self.current_ma)));
        delta.controller_temperature = Some(source_verified(Temperature::from_millicelsius(
            self.temperature_mc,
        )));
        delta.trip_distance = Some(source_verified(Distance::from_millimetres(
            u64::from(self.trip_hectometres).saturating_mul(100_000),
        )));
        delta.distance = Some(source_verified(Distance::from_millimetres(
            u64::from(self.odometer_hectometres).saturating_mul(100_000),
        )));
        delta
    }
}

/// Bounded streaming reassembler for 25-byte `Zydtech` ePF-1 notifications.
#[derive(Clone, Debug, Default)]
pub struct ZydtechFrameDecoder {
    buffer: Vec<u8>,
}

impl ZydtechFrameDecoder {
    /// Discards buffered partial bytes.
    pub fn reset(&mut self) {
        self.buffer.clear();
    }

    /// Feeds raw notification bytes and returns all validated reports.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<ZydtechReport> {
        if self.buffer.len().saturating_add(bytes.len()) > MAX_BUFFER_LEN {
            self.buffer.clear();
        }
        self.buffer.extend_from_slice(bytes);
        let mut out = Vec::new();
        loop {
            let Some(start) = self
                .buffer
                .windows(3)
                .position(|w| w == [EPF_ADDRESS, PACKET_TYPE_1, LENGTH_BYTE])
            else {
                let keep = self.buffer.len().min(2);
                let drain = self.buffer.len().saturating_sub(keep);
                self.buffer.drain(..drain);
                break;
            };
            if start > 0 {
                self.buffer.drain(..start);
            }
            if self.buffer.len() < FRAME_LEN {
                break;
            }
            if let Some(candidate) = self.buffer.get(..FRAME_LEN)
                && let Some(report) = ZydtechReport::decode(candidate)
            {
                self.buffer.drain(..FRAME_LEN);
                out.push(report);
            } else {
                self.buffer.drain(..1);
            }
        }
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
        for report in self.decoder.push(bytes) {
            output.push(SessionOutput::Event(DeviceEvent::Telemetry(
                report.to_delta(monotonic_ms),
            )));
        }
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
}
