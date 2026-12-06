//! Clean-room, read-only `LENZOD` clone scooter telemetry protocol (`FF 55`).
//!
//! Wire contract:
//! - Channel: Bluetooth-base service `00007777-...`, write `00008877-...`, notify `00008888-...`.
//! - Envelope: `FF 55 tag:u8 arg_len:u8 args[arg_len] sum8` (`arg_len <= 127`), total
//!   `arg_len + 5` bytes where `sum8` covers ALL preceding bytes including `FF 55`.
//! - Golden status request: `FF 55 01 00 55`.
//! - Decodes big-endian scaled telemetry tags (`0x0A` speed, `0x0B` trip, `0x0C` odometer,
//!   `0x0D` battery %, `0x11` temperature, `0x22` ride time, plus identity tags `0x02`/`0x03`/`0x04`).

use arrayvec::{ArrayString, ArrayVec};
use cutout_core::{
    BatteryLevel, Capabilities, DeviceEvent, Distance, GattChannel, MonotonicTimestamp,
    SessionOutput, Speed, TelemetryDelta, Temperature, VehicleKind,
};

use crate::NotificationBufferState;

use crate::gatt::bluetooth_base_uuid;
use crate::protocols::stream::{BoundedStreamBuffer, FrameScan};
use crate::protocols::{
    ProtocolEndpointRole, ReadOnlyProtocolCodec, bounded_array_string, source_verified, wire,
};
use crate::wire_crc::sum8;

/// Bluetooth-base `7777` service UUID used by `LENZOD` scooters.
pub const LENZOD_SERVICE_CHANNEL: GattChannel = bluetooth_base_uuid(0x7777);

/// Bluetooth-base `8877` write characteristic UUID used by `LENZOD` scooters.
pub const LENZOD_WRITE_CHANNEL: GattChannel = bluetooth_base_uuid(0x8877);

/// Bluetooth-base `8888` notify characteristic UUID used by `LENZOD` scooters.
pub const LENZOD_NOTIFY_CHANNEL: GattChannel = bluetooth_base_uuid(0x8888);

/// Maximum argument byte count in a `LENZOD` frame.
pub const LENZOD_MAX_ARG_LEN: usize = 127;

const SUBSCRIBE_CHANNELS: &[GattChannel] = &[LENZOD_NOTIFY_CHANNEL];
const MAGIC: [u8; 2] = [0xff, 0x55];
const MAX_BUFFER_LEN: usize = 512;

/// Validated `FF 55` `LENZOD` wire frame (stack-allocated arguments).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LenzodFrame {
    /// Message tag byte at offset 2.
    pub tag: u8,
    /// Argument bytes (`len == arg_len <= 127`).
    pub args: ArrayVec<u8, LENZOD_MAX_ARG_LEN>,
}

impl LenzodFrame {
    /// Parses one complete `FF 55` `LENZOD` frame verifying `sum8` over `[0..len-1)`.
    #[must_use]
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < 5 || bytes.get(0..2) != Some(&MAGIC[..]) {
            return None;
        }
        let arg_len = usize::from(*bytes.get(3)?);
        if arg_len > LENZOD_MAX_ARG_LEN {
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
        let mut args = ArrayVec::new();
        args.try_extend_from_slice(bytes.get(4..checksum_offset)?)
            .ok()?;
        Some(Self {
            tag: *bytes.get(2)?,
            args,
        })
    }

    /// Encodes a `LENZOD` frame with `FF 55` preamble and trailing `sum8`.
    #[must_use]
    pub fn encode(&self) -> Option<Vec<u8>> {
        if self.args.len() > LENZOD_MAX_ARG_LEN {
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

/// Zero-allocation streaming reassembler for `FF 55` `LENZOD` frames.
#[derive(Clone, Debug, Default)]
pub struct LenzodFrameDecoder {
    buffer: BoundedStreamBuffer<MAX_BUFFER_LEN>,
}

impl LenzodFrameDecoder {
    /// Discards buffered partial bytes.
    pub fn reset(&mut self) {
        self.buffer.reset();
    }

    /// Returns whether partial notification bytes are currently buffered.
    #[must_use]
    pub fn buffer_state(&self) -> NotificationBufferState {
        self.buffer.buffer_state()
    }

    /// Feeds raw notification bytes and invokes `on_frame` for each validated frame without allocating.
    pub fn feed_bytes(&mut self, bytes: &[u8], on_frame: impl FnMut(LenzodFrame)) {
        self.buffer.feed_with_magic(
            bytes,
            &MAGIC,
            |buf| {
                let Some(&arg_raw) = buf.get(3) else {
                    return FrameScan::NeedMore;
                };
                let arg_len = usize::from(arg_raw);
                if arg_len > LENZOD_MAX_ARG_LEN {
                    return FrameScan::Invalid;
                }
                let total_len = arg_len.saturating_add(5);
                if buf.len() < total_len {
                    return FrameScan::NeedMore;
                }
                let Some(candidate) = buf.get(..total_len) else {
                    return FrameScan::Invalid;
                };
                match LenzodFrame::decode(candidate) {
                    Some(frame) => FrameScan::Complete {
                        frame,
                        consumed: total_len,
                    },
                    None => FrameScan::Invalid,
                }
            },
            on_frame,
        );
    }

    /// Feeds raw notification bytes and collects all validated frames.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<LenzodFrame> {
        let mut out = Vec::new();
        self.feed_bytes(bytes, |frame| out.push(frame));
        out
    }
}

/// Decoded `LENZOD` semantic message.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LenzodMessage {
    /// Serial string (`0x02`).
    Serial(ArrayString<32>),
    /// Firmware version string (`0x03`).
    Version(ArrayString<32>),
    /// Model string (`0x04`).
    Model(ArrayString<32>),
    /// Speed (`0x0A`): BE u16 in `0.001 km/h` (milli-km/h).
    Speed(Speed),
    /// Ride/trip mileage (`0x0B`): BE u32 in `0.001 km` (metres).
    TripDistance(Distance),
    /// Total odometer (`0x0C`): BE u32 in `0.001 km` (metres).
    Odometer(Distance),
    /// Battery charge percentage (`0x0D`, `0..=100`).
    BatteryLevel(BatteryLevel),
    /// Controller temperature (`0x11`).
    Temperature(Temperature),
    /// Ride time in seconds (`0x22`, BE u16).
    RideTimeSecs(u16),
}

/// Decodes a validated [`LenzodFrame`] enforcing exact per-tag argument lengths.
#[must_use]
pub fn decode_message(frame: &LenzodFrame) -> Option<LenzodMessage> {
    let a = frame.args.as_slice();
    match frame.tag {
        0x02 => Some(LenzodMessage::Serial(bounded_array_string(
            wire::ascii_trimmed(a)?,
        ))),
        0x03 => Some(LenzodMessage::Version(bounded_array_string(
            wire::ascii_trimmed(a)?,
        ))),
        0x04 => Some(LenzodMessage::Model(bounded_array_string(
            wire::ascii_trimmed(a)?,
        ))),
        0x0a if a.len() == 2 => Some(LenzodMessage::Speed(Speed::from_milli_kmh(i32::from(
            wire::be_u16(a, 0)?,
        )))),
        0x0b if a.len() == 4 => Some(LenzodMessage::TripDistance(Distance::from_millimetres(
            u64::from(wire::be_u32(a, 0)?).saturating_mul(1_000),
        ))),
        0x0c if a.len() == 4 => Some(LenzodMessage::Odometer(Distance::from_millimetres(
            u64::from(wire::be_u32(a, 0)?).saturating_mul(1_000),
        ))),
        0x0d if a.len() == 1 => Some(LenzodMessage::BatteryLevel(BatteryLevel::try_from_percent(
            *a.first()?,
        )?)),
        0x11 if a.len() == 1 => Some(LenzodMessage::Temperature(Temperature::from_millicelsius(
            i32::from(*a.first()?).saturating_mul(1_000),
        ))),
        0x22 if a.len() == 2 => Some(LenzodMessage::RideTimeSecs(wire::be_u16(a, 0)?)),
        _ => None,
    }
}

/// Read-only `LENZOD` clone scooter protocol codec.
#[derive(Clone, Debug, Default)]
pub struct LenzodCodec {
    decoder: LenzodFrameDecoder,
    last_serial: Option<ArrayString<32>>,
    last_version: Option<ArrayString<32>>,
    last_model: Option<ArrayString<32>>,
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
        if channel != LENZOD_NOTIFY_CHANNEL {
            return;
        }
        if let Some(svc) = service
            && svc != LENZOD_SERVICE_CHANNEL
        {
            return;
        }
        let last_serial = &mut self.last_serial;
        let last_version = &mut self.last_version;
        let last_model = &mut self.last_model;
        let last_ride_time_secs = &mut self.last_ride_time_secs;
        self.decoder.feed_bytes(bytes, |frame| {
            let Some(message) = decode_message(&frame) else {
                return;
            };
            let mut delta = TelemetryDelta::empty(monotonic_ms);
            match message {
                LenzodMessage::Speed(speed) => {
                    delta.speed = Some(source_verified(speed));
                }
                LenzodMessage::TripDistance(trip) => {
                    delta.trip_distance = Some(source_verified(trip));
                }
                LenzodMessage::Odometer(odo) => {
                    delta.distance = Some(source_verified(odo));
                }
                LenzodMessage::BatteryLevel(level) => {
                    delta.battery_level_reported = Some(source_verified(level));
                }
                LenzodMessage::Temperature(temp) => {
                    delta.controller_temperature = Some(source_verified(temp));
                }
                LenzodMessage::Serial(s) => {
                    *last_serial = Some(s);
                    return;
                }
                LenzodMessage::Version(v) => {
                    *last_version = Some(v);
                    return;
                }
                LenzodMessage::Model(m) => {
                    *last_model = Some(m);
                    return;
                }
                LenzodMessage::RideTimeSecs(secs) => {
                    *last_ride_time_secs = Some(secs);
                    return;
                }
            }
            output.push(SessionOutput::Event(DeviceEvent::Telemetry(delta)));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::assert_streaming_codec_matrix;

    fn args_from(slice: &[u8]) -> ArrayVec<u8, LENZOD_MAX_ARG_LEN> {
        let mut out = ArrayVec::new();
        out.try_extend_from_slice(slice).expect("fits LENZOD args");
        out
    }

    #[test]
    fn lenzod_status_request_and_telemetry_tags_pass_streaming_matrix() {
        let req = LenzodFrame::encode_status_request();
        assert_eq!(req, [0xff, 0x55, 0x01, 0x00, 0x55]);
        assert!(LenzodFrame::decode(&req).is_some());

        // Speed 18.450 km/h (0x4812)
        let speed = LenzodFrame {
            tag: 0x0a,
            args: args_from(&18_450_u16.to_be_bytes()),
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
                args: args_from(&[84]),
            }
            .encode()
            .unwrap(),
        );
        stream.extend(
            LenzodFrame {
                tag: 0x11,
                args: args_from(&[29]),
            }
            .encode()
            .unwrap(),
        );
        stream.extend(
            LenzodFrame {
                tag: 0x0c,
                args: args_from(&12_345_u32.to_be_bytes()),
            }
            .encode()
            .unwrap(),
        );
        stream.extend(
            LenzodFrame {
                tag: 0x04,
                args: args_from(b"AOVO-M365"),
            }
            .encode()
            .unwrap(),
        );
        stream.extend(
            LenzodFrame {
                tag: 0x7e,
                args: args_from(&[1, 2, 3]),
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
