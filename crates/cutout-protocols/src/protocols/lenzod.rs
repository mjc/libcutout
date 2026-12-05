//! Clean-room, read-only `LENZOD` clone scooter telemetry protocol (`FF 55`).
//!
//! Wire contract:
//! - Channel: Bluetooth-base service `00007777-...`, write `00008877-...`, notify `00008888-...`.
//! - Envelope: `FF 55 tag:u8 arg_len:u8 args[arg_len] sum8` (`arg_len <= 127`), total
//!   `arg_len + 5` bytes where `sum8` covers ALL preceding bytes including `FF 55`.
//! - Golden status request: `FF 55 01 00 55`.
//! - Decodes big-endian scaled telemetry tags (`0x0A` speed, `0x0B` trip, `0x0C` odometer,
//!   `0x0D` battery %, `0x11` temperature, `0x22` ride time, plus identity tags `0x02`/`0x03`/`0x04`).

use cutout_core::{
    BatteryLevel, Capabilities, DeviceEvent, Distance, GattChannel, MonotonicTimestamp,
    SessionOutput, Speed, TelemetryDelta, Temperature, VehicleKind,
};

use crate::protocols::{ProtocolEndpointRole, ReadOnlyProtocolCodec, source_verified, wire};
use crate::wire_crc::sum8;

/// Bluetooth-base `7777` service UUID used by `LENZOD` scooters.
pub const LENZOD_SERVICE_CHANNEL: GattChannel = GattChannel::from_bytes([
    0x00, 0x00, 0x77, 0x77, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0x80, 0x5f, 0x9b, 0x34, 0xfb,
]);

/// Bluetooth-base `8877` write characteristic UUID used by `LENZOD` scooters.
pub const LENZOD_WRITE_CHANNEL: GattChannel = GattChannel::from_bytes([
    0x00, 0x00, 0x88, 0x77, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0x80, 0x5f, 0x9b, 0x34, 0xfb,
]);

/// Bluetooth-base `8888` notify characteristic UUID used by `LENZOD` scooters.
pub const LENZOD_NOTIFY_CHANNEL: GattChannel = GattChannel::from_bytes([
    0x00, 0x00, 0x88, 0x88, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0x80, 0x5f, 0x9b, 0x34, 0xfb,
]);

const SUBSCRIBE_CHANNELS: &[GattChannel] = &[LENZOD_NOTIFY_CHANNEL];
const MAGIC: [u8; 2] = [0xff, 0x55];
const MAX_ARG_LEN: usize = 127;
const MAX_BUFFER_LEN: usize = 512;

/// Validated `FF 55` `LENZOD` wire frame.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LenzodFrame {
    /// Message tag byte at offset 2.
    pub tag: u8,
    /// Argument bytes (`len == arg_len <= 127`).
    pub args: Vec<u8>,
}

impl LenzodFrame {
    /// Parses one complete `FF 55` `LENZOD` frame verifying `sum8` over `[0..len-1)`.
    #[must_use]
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < 5 || bytes.get(0..2) != Some(&MAGIC[..]) {
            return None;
        }
        let arg_len = usize::from(*bytes.get(3)?);
        if arg_len > MAX_ARG_LEN {
            return None;
        }
        let total_len = arg_len.checked_add(5)?;
        if bytes.len() != total_len {
            return None;
        }
        let checksum_offset = total_len.checked_sub(1)?;
        let expected = *bytes.get(checksum_offset)?;
        if sum8(bytes.get(..checksum_offset)?) != expected {
            return None;
        }
        Some(Self {
            tag: *bytes.get(2)?,
            args: bytes.get(4..checksum_offset)?.to_vec(),
        })
    }

    /// Encodes a `LENZOD` frame with `FF 55` preamble and trailing `sum8`.
    #[must_use]
    pub fn encode(&self) -> Option<Vec<u8>> {
        if self.args.len() > MAX_ARG_LEN {
            return None;
        }
        let arg_len = u8::try_from(self.args.len()).ok()?;
        let mut frame = Vec::with_capacity(self.args.len().saturating_add(5));
        frame.extend_from_slice(&MAGIC);
        frame.push(self.tag);
        frame.push(arg_len);
        frame.extend_from_slice(&self.args);
        frame.push(sum8(&frame));
        Some(frame)
    }

    /// Builds the golden `LENZOD` read-only status request (`FF 55 01 00 55`).
    #[must_use]
    pub const fn encode_status_request() -> [u8; 5] {
        [0xff, 0x55, 0x01, 0x00, 0x55]
    }
}

/// Bounded streaming reassembler for `FF 55` `LENZOD` frames.
#[derive(Clone, Debug, Default)]
pub struct LenzodFrameDecoder {
    buffer: Vec<u8>,
}

impl LenzodFrameDecoder {
    /// Discards buffered partial bytes.
    pub fn reset(&mut self) {
        self.buffer.clear();
    }

    /// Feeds raw notification bytes and returns all validated frames.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<LenzodFrame> {
        if self.buffer.len().saturating_add(bytes.len()) > MAX_BUFFER_LEN {
            self.buffer.clear();
        }
        self.buffer.extend_from_slice(bytes);
        let mut out = Vec::new();
        loop {
            let Some(start) = self.buffer.windows(2).position(|w| w == MAGIC) else {
                if self.buffer.last() == Some(&MAGIC[0]) {
                    self.buffer.drain(..self.buffer.len().saturating_sub(1));
                } else {
                    self.buffer.clear();
                }
                break;
            };
            if start > 0 {
                self.buffer.drain(..start);
            }
            if self.buffer.len() < 4 {
                break;
            }
            let arg_len = usize::from(self.buffer.get(3).copied().unwrap_or(0));
            if arg_len > MAX_ARG_LEN {
                self.buffer.drain(..1);
                continue;
            }
            let total_len = arg_len.saturating_add(5);
            if self.buffer.len() < total_len {
                break;
            }
            if let Some(candidate) = self.buffer.get(..total_len)
                && let Some(frame) = LenzodFrame::decode(candidate)
            {
                self.buffer.drain(..total_len);
                out.push(frame);
            } else {
                self.buffer.drain(..1);
            }
        }
        out
    }
}

/// Decoded `LENZOD` semantic message.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LenzodMessage {
    /// Serial string (`0x02`).
    Serial(String),
    /// Firmware version string (`0x03`).
    Version(String),
    /// Model string (`0x04`).
    Model(String),
    /// Speed (`0x0A`): BE u16 in `0.001 km/h` (milli-km/h).
    SpeedMilliKph(i32),
    /// Ride/trip mileage (`0x0B`): BE u32 in `0.001 km` (metres).
    RideMileageMetres(u32),
    /// Total odometer (`0x0C`): BE u32 in `0.001 km` (metres).
    TotalMileageMetres(u32),
    /// Battery charge percentage (`0x0D`, `0..=100`).
    BatteryPercent(u8),
    /// Temperature in degrees Celsius (`0x11`).
    TemperatureCelsius(u8),
    /// Ride time in seconds (`0x22`, BE u16).
    RideTimeSecs(u16),
}

/// Decodes a validated [`LenzodFrame`] enforcing exact per-tag argument lengths.
#[must_use]
pub fn decode_message(frame: &LenzodFrame) -> Option<LenzodMessage> {
    let a = &frame.args;
    match frame.tag {
        0x02 => Some(LenzodMessage::Serial(wire::ascii_trimmed(a)?.to_owned())),
        0x03 => Some(LenzodMessage::Version(wire::ascii_trimmed(a)?.to_owned())),
        0x04 => Some(LenzodMessage::Model(wire::ascii_trimmed(a)?.to_owned())),
        0x0a if a.len() == 2 => Some(LenzodMessage::SpeedMilliKph(i32::from(wire::be_u16(a, 0)?))),
        0x0b if a.len() == 4 => Some(LenzodMessage::RideMileageMetres(wire::be_u32(a, 0)?)),
        0x0c if a.len() == 4 => Some(LenzodMessage::TotalMileageMetres(wire::be_u32(a, 0)?)),
        0x0d if a.len() == 1 => {
            let pct = *a.first()?;
            (pct <= 100).then_some(LenzodMessage::BatteryPercent(pct))
        }
        0x11 if a.len() == 1 => Some(LenzodMessage::TemperatureCelsius(*a.first()?)),
        0x22 if a.len() == 2 => Some(LenzodMessage::RideTimeSecs(wire::be_u16(a, 0)?)),
        _ => None,
    }
}

/// Read-only `LENZOD` clone scooter protocol codec.
#[derive(Clone, Debug, Default)]
pub struct LenzodCodec {
    decoder: LenzodFrameDecoder,
    last_serial: Option<String>,
    last_version: Option<String>,
    last_model: Option<String>,
    last_ride_time_secs: Option<u16>,
}

impl LenzodCodec {
    /// Returns the most recently observed model string, if any.
    #[must_use]
    pub fn last_model(&self) -> Option<&str> {
        self.last_model.as_deref()
    }

    /// Returns the most recently observed ride time in seconds, if any.
    #[must_use]
    pub const fn last_ride_time_secs(&self) -> Option<u16> {
        self.last_ride_time_secs
    }
}

impl ReadOnlyProtocolCodec for LenzodCodec {
    fn protocol_id(&self) -> &'static str {
        "lenzod"
    }

    fn display_name(&self) -> &'static str {
        "LENZOD Clone Scooter"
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
        self.last_serial = None;
        self.last_version = None;
        self.last_model = None;
        self.last_ride_time_secs = None;
    }

    fn ingest_notification(
        &mut self,
        channel: GattChannel,
        service: Option<GattChannel>,
        bytes: &[u8],
        monotonic_ms: MonotonicTimestamp,
        output: &mut Vec<SessionOutput>,
    ) {
        if channel != LENZOD_NOTIFY_CHANNEL {
            return;
        }
        if let Some(svc) = service
            && svc != LENZOD_SERVICE_CHANNEL
        {
            return;
        }
        for frame in self.decoder.push(bytes) {
            let Some(message) = decode_message(&frame) else {
                continue;
            };
            let mut delta = TelemetryDelta::empty(monotonic_ms);
            let mut emit = true;
            match message {
                LenzodMessage::SpeedMilliKph(mkph) => {
                    delta.speed = Some(source_verified(Speed::from_milli_kmh(mkph)));
                }
                LenzodMessage::RideMileageMetres(m) => {
                    delta.trip_distance = Some(source_verified(Distance::from_millimetres(
                        u64::from(m).saturating_mul(1_000),
                    )));
                }
                LenzodMessage::TotalMileageMetres(m) => {
                    delta.distance = Some(source_verified(Distance::from_millimetres(
                        u64::from(m).saturating_mul(1_000),
                    )));
                }
                LenzodMessage::BatteryPercent(pct) => {
                    if let Some(level) = BatteryLevel::try_from_percent(pct) {
                        delta.battery_level_reported = Some(source_verified(level));
                    } else {
                        emit = false;
                    }
                }
                LenzodMessage::TemperatureCelsius(c) => {
                    delta.controller_temperature = Some(source_verified(
                        Temperature::from_millicelsius(i32::from(c).saturating_mul(1_000)),
                    ));
                }
                LenzodMessage::Serial(s) => {
                    self.last_serial = Some(s);
                    emit = false;
                }
                LenzodMessage::Version(v) => {
                    self.last_version = Some(v);
                    emit = false;
                }
                LenzodMessage::Model(m) => {
                    self.last_model = Some(m);
                    emit = false;
                }
                LenzodMessage::RideTimeSecs(secs) => {
                    self.last_ride_time_secs = Some(secs);
                    emit = false;
                }
            }
            if emit {
                output.push(SessionOutput::Event(DeviceEvent::Telemetry(delta)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::assert_streaming_codec_matrix;

    #[test]
    fn lenzod_status_request_and_telemetry_tags_pass_streaming_matrix() {
        let req = LenzodFrame::encode_status_request();
        assert_eq!(req, [0xff, 0x55, 0x01, 0x00, 0x55]);
        assert!(LenzodFrame::decode(&req).is_some());

        // Speed 18.450 km/h (0x4812)
        let speed = LenzodFrame {
            tag: 0x0a,
            args: 18_450_u16.to_be_bytes().to_vec(),
        }
        .encode()
        .expect("encode speed");
        let mut corrupt = speed.clone();
        if let Some(last) = corrupt.last_mut() {
            *last ^= 0x01;
        }
        let events = assert_streaming_codec_matrix::<LenzodCodec>(
            LENZOD_NOTIFY_CHANNEL,
            Some(LENZOD_SERVICE_CHANNEL),
            &speed,
            &corrupt,
        );
        assert_eq!(events.len(), 1);

        // Coalesced battery + temp + total odometer + model + unknown tag (ignored safely)
        let mut stream = Vec::new();
        stream.extend(
            LenzodFrame {
                tag: 0x0d,
                args: vec![84],
            }
            .encode()
            .unwrap(),
        );
        stream.extend(
            LenzodFrame {
                tag: 0x11,
                args: vec![29],
            }
            .encode()
            .unwrap(),
        );
        stream.extend(
            LenzodFrame {
                tag: 0x0c,
                args: 12_345_u32.to_be_bytes().to_vec(),
            }
            .encode()
            .unwrap(),
        );
        stream.extend(
            LenzodFrame {
                tag: 0x04,
                args: b"AOVO-M365".to_vec(),
            }
            .encode()
            .unwrap(),
        );
        stream.extend(
            LenzodFrame {
                tag: 0x7e,
                args: vec![1, 2, 3],
            }
            .encode()
            .unwrap(),
        );

        let mut codec = LenzodCodec::default();
        let mut out = Vec::new();
        codec.ingest_notification(
            LENZOD_NOTIFY_CHANNEL,
            Some(LENZOD_SERVICE_CHANNEL),
            &stream,
            MonotonicTimestamp::new(100),
            &mut out,
        );
        assert_eq!(out.len(), 3);
        assert_eq!(codec.last_model(), Some("AOVO-M365"));
    }
}
