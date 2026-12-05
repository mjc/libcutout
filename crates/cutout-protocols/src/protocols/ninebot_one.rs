//! Clean-room, read-only `Ninebot` One Classic / E+ / P / S2 / A1 EUC protocol (`55 AA`).
//!
//! Wire contract:
//! - Envelope: `55 AA L:u8 a:u8 b:u8 c:u8 payload[L-2] checksum:u16LE`, total `L + 6` bytes.
//! - Integrity: `complemented_sum16` over `[2 .. L + 4)` (includes `L`).
//! - Allocation-free hot path using [`BoundedStreamBuffer`], inline [`ArrayVec`], and [`ArrayString`].

use arrayvec::{ArrayString, ArrayVec};
use cutout_core::{
    Angle, BatteryCurrent, BatteryLevel, Capabilities, DeviceEvent, Distance, GattChannel,
    MonotonicTimestamp, SessionOutput, Speed, TelemetryDelta, Temperature, VehicleKind, Voltage,
};

use crate::protocols::{
    ProtocolEndpointRole, ReadOnlyProtocolCodec, bounded_array_string,
    current_from_positive_discharge_ma, source_verified,
    stream::{BoundedStreamBuffer, FrameScan},
    wire,
};
use crate::wire_crc::complemented_sum16;
use crate::{NotificationBufferState, SHARED_FFE0_SERVICE_CHANNEL, SHARED_FFE1_DATA_CHANNEL};

/// Shared `FFE0` service UUID used by `Ninebot` One wheels.
pub const NINEBOT_ONE_SERVICE_CHANNEL: GattChannel = SHARED_FFE0_SERVICE_CHANNEL;

/// Shared `FFE1` data characteristic UUID used by `Ninebot` One wheels.
pub const NINEBOT_ONE_DATA_CHANNEL: GattChannel = SHARED_FFE1_DATA_CHANNEL;

const SUBSCRIBE_CHANNELS: &[GattChannel] = &[NINEBOT_ONE_DATA_CHANNEL];
const MAGIC: [u8; 2] = [0x55, 0xaa];
const MAX_LENGTH_BYTE: usize = 240;
const MAX_BUFFER_LEN: usize = 512;
const EUC_REPLY_ADDR: u8 = 0x09;
const EUC_REPLY_CMD: u8 = 0x04;

/// Validated `55 AA` `Ninebot` One wire frame stored inline without heap allocation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NinebotOneFrame {
    /// Address / routing byte `a`.
    pub addr: u8,
    /// Command byte `b`.
    pub cmd: u8,
    /// Register index `c`.
    pub reg: u8,
    /// Payload bytes (`len == L - 2`) stored inline.
    pub payload: ArrayVec<u8, MAX_LENGTH_BYTE>,
}

impl NinebotOneFrame {
    /// Parses one complete `55 AA` frame and checks `complemented_sum16` including `L`.
    #[must_use]
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < 8 || bytes.get(0..2) != Some(&MAGIC[..]) {
            return None;
        }
        let len_byte = usize::from(*bytes.get(2)?);
        if !(2..=MAX_LENGTH_BYTE).contains(&len_byte) {
            return None;
        }
        let total_len = len_byte.checked_add(6)?;
        if bytes.len() != total_len {
            return None;
        }
        let checksum_offset = total_len.checked_sub(2)?;
        if complemented_sum16(bytes.get(2..checksum_offset)?)
            != wire::le_u16(bytes, checksum_offset)?
        {
            return None;
        }
        let mut payload = ArrayVec::new();
        payload
            .try_extend_from_slice(bytes.get(6..checksum_offset)?)
            .ok()?;
        Some(Self {
            addr: *bytes.get(3)?,
            cmd: *bytes.get(4)?,
            reg: *bytes.get(5)?,
            payload,
        })
    }

    /// Encodes a `Ninebot` One frame onto the wire.
    #[must_use]
    pub fn encode(&self) -> Option<Vec<u8>> {
        let len_usize = self.payload.len().checked_add(2)?;
        if len_usize > MAX_LENGTH_BYTE {
            return None;
        }
        let len_byte = u8::try_from(len_usize).ok()?;
        let mut frame = Vec::with_capacity(len_usize.saturating_add(6));
        frame.extend_from_slice(&MAGIC);
        frame.push(len_byte);
        frame.push(self.addr);
        frame.push(self.cmd);
        frame.push(self.reg);
        frame.extend_from_slice(&self.payload);
        let checksum = complemented_sum16(frame.get(2..)?);
        frame.extend_from_slice(&checksum.to_le_bytes());
        Some(frame)
    }
}

/// Allocation-free streaming reassembler for `55 AA` `Ninebot` One frames.
#[derive(Clone, Debug, Default)]
pub struct NinebotOneFrameDecoder {
    buffer: BoundedStreamBuffer<MAX_BUFFER_LEN>,
}

impl NinebotOneFrameDecoder {
    /// Discards buffered partial bytes.
    pub fn reset(&mut self) {
        self.buffer.reset();
    }

    /// Returns whether partial bytes remain buffered.
    #[must_use]
    pub fn buffer_state(&self) -> NotificationBufferState {
        self.buffer.buffer_state()
    }

    /// Feeds raw notification bytes and delivers each validated frame without allocating.
    pub fn feed_bytes(&mut self, bytes: &[u8], on_frame: impl FnMut(NinebotOneFrame)) {
        self.buffer.feed_with_magic(
            bytes,
            &MAGIC,
            |buf| {
                let Some(&len_u8) = buf.get(2) else {
                    return FrameScan::NeedMore;
                };
                let len_byte = usize::from(len_u8);
                if !(2..=MAX_LENGTH_BYTE).contains(&len_byte) {
                    return FrameScan::Invalid;
                }
                let total_len = len_byte.saturating_add(6);
                if buf.len() < total_len {
                    return FrameScan::NeedMore;
                }
                match buf.get(..total_len).and_then(NinebotOneFrame::decode) {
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
}

/// Decoded `Ninebot` One semantic message using typed `cutout_core` domain units.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NinebotOneMessage<'a> {
    /// Live telemetry block (`reg == 0xB0`, 32 bytes).
    Live {
        /// Battery level, if in `0..=100`%.
        battery_level: Option<BatteryLevel>,
        /// Wheel speed.
        speed: Speed,
        /// Pack voltage.
        voltage: Voltage,
        /// Battery current with discharge/regen polarity.
        current: BatteryCurrent,
        /// Controller temperature.
        temperature: Temperature,
        /// Total odometer distance.
        odometer: Distance,
        /// Pitch angle.
        pitch: Angle,
        /// Roll angle.
        roll: Angle,
    },
    /// Serial number register (`reg == 0x10`, 14 inline ASCII bytes).
    Serial(ArrayString<14>),
    /// Firmware revision register (`reg == 0x1A`).
    Firmware(u16),
    /// Additional unverified EUC pages retained as a borrowed slice of raw evidence.
    RawPage {
        /// Register index.
        reg: u8,
        /// Raw register payload slice borrowed from the validated frame.
        payload: &'a [u8],
    },
}

/// Decodes a validated [`NinebotOneFrame`] requiring `Ninebot` One EUC reply semantics.
#[must_use]
pub fn decode_message(frame: &NinebotOneFrame) -> Option<NinebotOneMessage<'_>> {
    if frame.addr != EUC_REPLY_ADDR || frame.cmd != EUC_REPLY_CMD {
        return None;
    }
    let p = frame.payload.as_slice();
    match frame.reg {
        0xb0 if p.len() >= 32 => {
            let battery_level = u8::try_from(wire::le_u16(p, 10)?)
                .ok()
                .and_then(BatteryLevel::try_from_percent);
            let speed = Speed::from_milli_kmh(i32::from(wire::le_i16(p, 12)?).saturating_mul(10));
            let odometer =
                Distance::from_millimetres(u64::from(wire::le_u32(p, 16)?).saturating_mul(1_000));
            let temperature =
                Temperature::from_millicelsius(i32::from(wire::le_i16(p, 22)?).saturating_mul(100));
            let voltage =
                Voltage::from_millivolts(i32::from(wire::le_u16(p, 24)?).saturating_mul(10));
            let current = current_from_positive_discharge_ma(
                i32::from(wire::le_i16(p, 26)?).saturating_mul(10),
            );
            let pitch =
                Angle::from_millidegrees(i32::from(wire::le_i16(p, 28)?).saturating_mul(10));
            let roll = Angle::from_millidegrees(i32::from(wire::le_i16(p, 30)?).saturating_mul(10));
            Some(NinebotOneMessage::Live {
                battery_level,
                speed,
                voltage,
                current,
                temperature,
                odometer,
                pitch,
                roll,
            })
        }
        0x10 if p.len() >= 14 => Some(NinebotOneMessage::Serial(bounded_array_string(
            wire::ascii_trimmed(p.get(..14)?)?,
        ))),
        0x1a => Some(NinebotOneMessage::Firmware(wire::le_u16(p, 0)?)),
        0xb3 | 0xb6 | 0xb9 | 0xbc | 0xbf => Some(NinebotOneMessage::RawPage {
            reg: frame.reg,
            payload: frame.payload.as_slice(),
        }),
        _ => None,
    }
}

/// Read-only `Ninebot` One protocol codec for [`crate::protocols::GenericReadOnlySession`].
#[derive(Clone, Debug, Default)]
pub struct NinebotOneCodec {
    decoder: NinebotOneFrameDecoder,
    last_serial: Option<ArrayString<14>>,
    last_firmware: Option<u16>,
}

impl NinebotOneCodec {
    /// Returns the most recently decoded serial string, if any.
    #[must_use]
    pub fn last_serial(&self) -> Option<&str> {
        self.last_serial.as_deref()
    }

    /// Returns the most recently decoded raw firmware version word, if any.
    #[must_use]
    pub const fn last_firmware(&self) -> Option<u16> {
        self.last_firmware
    }
}

impl ReadOnlyProtocolCodec for NinebotOneCodec {
    fn protocol_id(&self) -> &'static str {
        "ninebot-one"
    }

    fn display_name(&self) -> &'static str {
        "Ninebot One EUC"
    }

    fn endpoint_role(&self) -> ProtocolEndpointRole {
        ProtocolEndpointRole::WholeVehicle
    }

    fn inherent_vehicle_kind(&self) -> Option<VehicleKind> {
        Some(VehicleKind::ElectricUnicycle)
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities::default()
    }

    fn subscribe_channels(&self) -> &'static [GattChannel] {
        SUBSCRIBE_CHANNELS
    }

    fn notification_buffer_state(&self) -> NotificationBufferState {
        self.decoder.buffer_state()
    }

    fn reset(&mut self) {
        self.decoder.reset();
        self.last_serial = None;
        self.last_firmware = None;
    }

    fn ingest_notification(
        &mut self,
        channel: GattChannel,
        _service: Option<GattChannel>,
        bytes: &[u8],
        monotonic_ms: MonotonicTimestamp,
        output: &mut Vec<SessionOutput>,
    ) {
        if channel != NINEBOT_ONE_DATA_CHANNEL {
            return;
        }
        let last_serial = &mut self.last_serial;
        let last_firmware = &mut self.last_firmware;
        self.decoder.feed_bytes(bytes, |frame| {
            let Some(message) = decode_message(&frame) else {
                return;
            };
            match message {
                NinebotOneMessage::Live {
                    battery_level,
                    speed,
                    voltage,
                    current,
                    temperature,
                    odometer,
                    pitch,
                    roll,
                } => {
                    let mut delta = TelemetryDelta::empty(monotonic_ms);
                    delta.battery_level_reported = battery_level.map(source_verified);
                    delta.speed = Some(source_verified(speed));
                    delta.voltage = Some(source_verified(voltage));
                    delta.battery_current = Some(source_verified(current));
                    delta.controller_temperature = Some(source_verified(temperature));
                    delta.distance = Some(source_verified(odometer));
                    delta.pitch = Some(source_verified(pitch));
                    delta.roll = Some(source_verified(roll));
                    output.push(SessionOutput::Event(DeviceEvent::Telemetry(delta)));
                }
                NinebotOneMessage::Serial(serial) => *last_serial = Some(serial),
                NinebotOneMessage::Firmware(fw) => *last_firmware = Some(fw),
                NinebotOneMessage::RawPage { .. } => {}
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::assert_streaming_codec_matrix;

    fn frame_with(addr: u8, cmd: u8, reg: u8, bytes: &[u8]) -> Vec<u8> {
        let mut payload = ArrayVec::new();
        payload.try_extend_from_slice(bytes).unwrap();
        NinebotOneFrame {
            addr,
            cmd,
            reg,
            payload,
        }
        .encode()
        .expect("encode")
    }

    fn live_b0_frame() -> Vec<u8> {
        let mut payload = [0_u8; 32];
        payload[10..12].copy_from_slice(&78_u16.to_le_bytes());
        payload[12..14].copy_from_slice(&1920_i16.to_le_bytes());
        payload[16..20].copy_from_slice(&45_100_u32.to_le_bytes());
        payload[22..24].copy_from_slice(&315_i16.to_le_bytes());
        payload[24..26].copy_from_slice(&5860_u16.to_le_bytes());
        payload[26..28].copy_from_slice(&940_i16.to_le_bytes());
        payload[28..30].copy_from_slice(&(-120_i16).to_le_bytes());
        payload[30..32].copy_from_slice(&80_i16.to_le_bytes());
        frame_with(EUC_REPLY_ADDR, EUC_REPLY_CMD, 0xb0, &payload)
    }

    #[test]
    fn ninebot_one_live_b0_passes_full_streaming_matrix() {
        let valid = live_b0_frame();
        let mut corrupt = valid.clone();
        if let Some(last) = corrupt.last_mut() {
            *last ^= 0x01;
        }
        let events = assert_streaming_codec_matrix::<NinebotOneCodec>(
            NINEBOT_ONE_DATA_CHANNEL,
            Some(NINEBOT_ONE_SERVICE_CHANNEL),
            &valid,
            &corrupt,
        );
        let Some(DeviceEvent::Telemetry(delta)) = events.first() else {
            panic!("expected telemetry delta");
        };
        assert_eq!(delta.voltage.map(|v| v.value.as_millivolts()), Some(58_600));
        assert_eq!(
            delta.battery_level_reported.map(|b| b.value.as_percent()),
            Some(78)
        );
    }

    #[test]
    fn ninebot_one_rejects_begode_m365_and_xbot_55aa_collisions() {
        let mut begode = [0_u8; 24];
        begode[0] = 0x55;
        begode[1] = 0xaa;
        begode[20..24].copy_from_slice(&[0x5a, 0x5a, 0x5a, 0x5a]);
        let m365_req = [0x55, 0xaa, 0x03, 0x20, 0x01, 0x10, 0x0e, 0xbd, 0xff];
        let m365_reply = frame_with(0x23, 0x01, 0xb0, &[0_u8; 32]);
        let xbot = frame_with(0x20, 0x61, 0xb0, &[0_u8; 32]);

        let mut codec = NinebotOneCodec::default();
        let mut out = Vec::new();
        for foreign in [&begode[..], &m365_req[..], &m365_reply[..], &xbot[..]] {
            codec.ingest_notification(
                NINEBOT_ONE_DATA_CHANNEL,
                Some(NINEBOT_ONE_SERVICE_CHANNEL),
                foreign,
                MonotonicTimestamp::new(10),
                &mut out,
            );
        }
        assert_eq!(out.len(), 0);
    }
}
