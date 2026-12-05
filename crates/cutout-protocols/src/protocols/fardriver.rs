//! Clean-room, read-only `FarDriver` / `Nanjing` motor controller binary protocol codec.
//!
//! Wire contract:
//! - Envelope: fixed 16-byte binary record: `[0] = 0xAA`, `[1] = header`, `[2..14] = data[12]`,
//!   `[14..16] = crc16_fardriver` (LE u16, reflected poly `0xA001`, init `0x7F3C`, xorout `0x0000`)
//!   computed over bytes `[0..14)`.
//! - Record ID: `id = header & 0x3F`.
//! - Endpoint contract: [`ProtocolEndpointRole::Controller`] with `inherent_vehicle_kind() == None`.
//!   No universal BLE UUID is guessed here; callers bind the codec to a verified stream channel.

use cutout_core::{
    BatteryCurrent, Capabilities, DeviceEvent, GattChannel, MonotonicTimestamp, PhaseCurrent,
    SessionOutput, TelemetryDelta, Temperature, VehicleKind, Voltage,
};

use crate::protocols::{ProtocolEndpointRole, ReadOnlyProtocolCodec, source_verified, wire};
use crate::wire_crc::crc16_fardriver;

/// Placeholder generic stream channel used only when instantiated without an external BLE binding.
pub const FARDRIVER_STREAM_CHANNEL: GattChannel = GattChannel::from_bytes([
    0x00, 0x00, 0xff, 0xe1, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0x80, 0x5f, 0x9b, 0x34, 0xfb,
]);

const SUBSCRIBE_CHANNELS: &[GattChannel] = &[];
const FRAME_LEN: usize = 16;
const MAGIC_HEAD: u8 = 0xaa;
const MAX_BUFFER_LEN: usize = 256;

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
            id: header & 0x3f,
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
}

/// Bounded streaming reassembler for 16-byte `FarDriver` records.
#[derive(Clone, Debug, Default)]
pub struct FarDriverFrameDecoder {
    buffer: Vec<u8>,
}

impl FarDriverFrameDecoder {
    /// Discards buffered partial bytes.
    pub fn reset(&mut self) {
        self.buffer.clear();
    }

    /// Feeds raw stream bytes and returns all validated 16-byte records.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<FarDriverRecord> {
        if self.buffer.len().saturating_add(bytes.len()) > MAX_BUFFER_LEN {
            self.buffer.clear();
        }
        self.buffer.extend_from_slice(bytes);
        let mut out = Vec::new();
        loop {
            let Some(start) = self.buffer.iter().position(|&b| b == MAGIC_HEAD) else {
                self.buffer.clear();
                break;
            };
            if start > 0 {
                self.buffer.drain(..start);
            }
            if self.buffer.len() < FRAME_LEN {
                break;
            }
            if let Some(candidate) = self.buffer.get(..FRAME_LEN)
                && let Some(record) = FarDriverRecord::decode(candidate)
            {
                self.buffer.drain(..FRAME_LEN);
                out.push(record);
            } else {
                self.buffer.drain(..1);
            }
        }
        out
    }
}

/// Decoded `FarDriver` telemetry fields from known record IDs.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FarDriverTelemetry {
    /// Record `0x00`: RPM and controller status flags.
    Motion {
        /// Motor RPM (LE i16 at data offset 4).
        rpm: i16,
        /// Raw status / gear byte at data offset 0.
        status_raw: u8,
    },
    /// Record `0x01`: Pack voltage (`0.1 V`), line current (`0.25 A`), phase current (`0.25 A`).
    Electrical {
        /// Pack voltage in millivolts.
        voltage_mv: i32,
        /// Battery line current in milliamps (positive = discharge).
        line_current_ma: i32,
        /// Motor phase current in milliamps.
        phase_current_ma: i32,
    },
    /// Record `0x04`: Controller MOSFET and motor temperatures (°C).
    Temperatures {
        /// Controller temperature in millicelsius.
        controller_temp_mc: i32,
        /// Motor temperature in millicelsius.
        motor_temp_mc: i32,
    },
    /// Any other valid CRC-checked record ID preserved as raw evidence.
    RawRecord {
        /// 6-bit record ID (`header & 0x3F`).
        id: u8,
        /// Raw 12-byte payload.
        data: [u8; 12],
    },
}

/// Decodes a validated [`FarDriverRecord`] into typed telemetry or raw evidence.
#[must_use]
pub fn decode_record(record: &FarDriverRecord) -> FarDriverTelemetry {
    let d = &record.data;
    match record.id {
        0x00 => FarDriverTelemetry::Motion {
            rpm: wire::le_i16(d, 4).unwrap_or(0),
            status_raw: d.first().copied().unwrap_or(0),
        },
        0x01 => {
            let voltage_mv = i32::from(wire::le_u16(d, 0).unwrap_or(0)).saturating_mul(100);
            let line_current_ma = i32::from(wire::le_i16(d, 2).unwrap_or(0)).saturating_mul(250);
            let phase_current_ma = i32::from(wire::le_i16(d, 4).unwrap_or(0)).saturating_mul(250);
            FarDriverTelemetry::Electrical {
                voltage_mv,
                line_current_ma,
                phase_current_ma,
            }
        }
        0x04 => {
            let ctrl_c = i32::from(wire::le_i16(d, 0).unwrap_or(0));
            let motor_c = i32::from(wire::le_i16(d, 2).unwrap_or(0));
            FarDriverTelemetry::Temperatures {
                controller_temp_mc: ctrl_c.saturating_mul(1_000),
                motor_temp_mc: motor_c.saturating_mul(1_000),
            }
        }
        other => FarDriverTelemetry::RawRecord {
            id: other,
            data: record.data,
        },
    }
}

/// Read-only `FarDriver` motor controller codec (`ProtocolEndpointRole::Controller`, no guessed BLE UUID).
#[derive(Clone, Debug, Default)]
pub struct FarDriverCodec {
    decoder: FarDriverFrameDecoder,
    valid_records: u32,
    last_rpm: Option<i16>,
}

impl FarDriverCodec {
    /// Returns `true` once at least two successive CRC-valid records have been decoded.
    #[must_use]
    pub const fn is_corroborated(&self) -> bool {
        self.valid_records >= 2
    }

    /// Returns the most recently observed motor RPM, if any.
    #[must_use]
    pub const fn last_rpm(&self) -> Option<i16> {
        self.last_rpm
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
        self.last_rpm = None;
    }

    fn ingest_notification(
        &mut self,
        _channel: GattChannel,
        _service: Option<GattChannel>,
        bytes: &[u8],
        monotonic_ms: MonotonicTimestamp,
        output: &mut Vec<SessionOutput>,
    ) {
        for record in self.decoder.push(bytes) {
            self.valid_records = self.valid_records.saturating_add(1);
            let mut delta = TelemetryDelta::empty(monotonic_ms);
            match decode_record(&record) {
                FarDriverTelemetry::Motion { rpm, .. } => {
                    self.last_rpm = Some(rpm);
                    continue;
                }
                FarDriverTelemetry::Electrical {
                    voltage_mv,
                    line_current_ma,
                    phase_current_ma,
                } => {
                    delta.voltage = Some(source_verified(Voltage::from_millivolts(voltage_mv)));
                    delta.battery_current = Some(source_verified(if line_current_ma >= 0 {
                        BatteryCurrent::current_out(line_current_ma.unsigned_abs())
                    } else {
                        BatteryCurrent::current_in(line_current_ma.unsigned_abs())
                    }));
                    delta.motor_current = Some(source_verified(PhaseCurrent::from_milliamps(
                        phase_current_ma,
                    )));
                }
                FarDriverTelemetry::Temperatures {
                    controller_temp_mc,
                    motor_temp_mc,
                } => {
                    delta.controller_temperature = Some(source_verified(
                        Temperature::from_millicelsius(controller_temp_mc),
                    ));
                    delta.motor_temperature = Some(source_verified(
                        Temperature::from_millicelsius(motor_temp_mc),
                    ));
                }
                FarDriverTelemetry::RawRecord { .. } => continue,
            }
            output.push(SessionOutput::Event(DeviceEvent::Telemetry(delta)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::assert_streaming_codec_matrix;

    #[test]
    fn fardriver_electrical_record_passes_streaming_matrix_and_preserves_controller_role() {
        let mut data = [0_u8; 12];
        // 72.4 V -> 724
        data[0..2].copy_from_slice(&724_u16.to_le_bytes());
        // +40.0 A -> 160 (0.25 A/LSB)
        data[2..4].copy_from_slice(&160_i16.to_le_bytes());
        // +120.0 A phase -> 480 (0.25 A/LSB)
        data[4..6].copy_from_slice(&480_i16.to_le_bytes());

        let valid = FarDriverRecord::encode(0x41, data); // id = 0x41 & 0x3F = 0x01
        let mut corrupt = valid;
        corrupt[15] ^= 0x01;

        let events = assert_streaming_codec_matrix::<FarDriverCodec>(
            FARDRIVER_STREAM_CHANNEL,
            None,
            &valid,
            &corrupt,
        );
        let Some(DeviceEvent::Telemetry(delta)) = events.first() else {
            panic!("expected electrical telemetry");
        };
        assert_eq!(delta.voltage.map(|v| v.value.as_millivolts()), Some(72_400));
        assert_eq!(
            delta.motor_current.map(|c| c.value.as_milliamps()),
            Some(120_000)
        );

        let mut codec = FarDriverCodec::default();
        assert_eq!(codec.endpoint_role(), ProtocolEndpointRole::Controller);
        assert_eq!(codec.inherent_vehicle_kind(), None);
        assert!(!codec.is_corroborated());

        let mut out = Vec::new();
        codec.ingest_notification(
            FARDRIVER_STREAM_CHANNEL,
            None,
            &valid,
            MonotonicTimestamp::new(10),
            &mut out,
        );
        assert!(!codec.is_corroborated());
        codec.ingest_notification(
            FARDRIVER_STREAM_CHANNEL,
            None,
            &valid,
            MonotonicTimestamp::new(20),
            &mut out,
        );
        assert!(codec.is_corroborated());
    }
}
