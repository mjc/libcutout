//! Clean-room, read-only `Tenways` CGO600 ebike BLE protocol (`52 ... 45`).
//!
//! Wire contract:
//! - Channel: Nordic UART Service (`6e400001-...`, write `0002`, notify `0003`).
//! - RX envelope (bike -> host): `0x52 L:u8 payload[L] CRC_hi CRC_lo 0x45`, total `L + 5` bytes,
//!   where `CRC16/MODBUS` covers `[0..L + 2)` (header `52 L` + payload) and is encoded **big-endian**.
//! - TX envelope (host -> bike): `0x52 L:u8 payload[L] CRC_lo CRC_hi 0x45` (**little-endian** CRC).
//! - Golden profile query: `52 02 07 03 F3 6D 45`.
//! - Unproved `0x57` bootstrap writes are intentionally excluded.

use arrayvec::ArrayVec;
use cutout_core::{
    BatteryLevel, Capabilities, DeviceEvent, Distance, EbikeAssistLevel, GattChannel,
    MonotonicTimestamp, SessionOutput, Speed, TelemetryDelta, VehicleKind,
};

use crate::NotificationBufferState;

use crate::gatt::{
    NORDIC_UART_NOTIFY_CHANNEL, NORDIC_UART_SERVICE_CHANNEL, NORDIC_UART_WRITE_CHANNEL,
};
use crate::protocols::stream::{BoundedStreamBuffer, FrameScan};
use crate::protocols::{ProtocolEndpointRole, ReadOnlyProtocolCodec, source_verified, wire};
use crate::wire_crc::crc16_modbus;

/// Nordic UART Service UUID used by `Tenways` CGO600 bikes.
pub const TENWAYS_SERVICE_CHANNEL: GattChannel = NORDIC_UART_SERVICE_CHANNEL;

/// Nordic UART notify characteristic UUID used by `Tenways` CGO600 bikes.
pub const TENWAYS_NOTIFY_CHANNEL: GattChannel = NORDIC_UART_NOTIFY_CHANNEL;

/// Nordic UART write characteristic UUID used by `Tenways` CGO600 bikes.
pub const TENWAYS_WRITE_CHANNEL: GattChannel = NORDIC_UART_WRITE_CHANNEL;

/// Maximum payload bytes in a `Tenways` frame.
pub const TENWAYS_MAX_PAYLOAD_LEN: usize = 128;

const SUBSCRIBE_CHANNELS: &[GattChannel] = &[TENWAYS_NOTIFY_CHANNEL];
const FRAME_START: u8 = 0x52;
const FRAME_END: u8 = 0x45;
const MAX_BUFFER_LEN: usize = 512;

/// Validated `Tenways` RX frame (`52 L payload CRC_BE 45`, stack-allocated payload).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TenwaysRxFrame {
    /// Raw payload bytes (`len == L`).
    pub payload: ArrayVec<u8, TENWAYS_MAX_PAYLOAD_LEN>,
}

impl TenwaysRxFrame {
    /// Parses one complete RX frame verifying **big-endian** `CRC16/MODBUS` over `[0..L+2)`.
    #[must_use]
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < 6 || *bytes.first()? != FRAME_START {
            return None;
        }
        let payload_len = usize::from(*bytes.get(1)?);
        if payload_len == 0 || payload_len > TENWAYS_MAX_PAYLOAD_LEN {
            return None;
        }
        let total_len = payload_len.checked_add(5)?;
        if bytes.len() != total_len || *bytes.get(total_len.checked_sub(1)?)? != FRAME_END {
            return None;
        }
        let crc_pos = payload_len.checked_add(2)?;
        let expected_be = wire::be_u16(bytes, crc_pos)?;
        if crc16_modbus(bytes.get(..crc_pos)?) != expected_be {
            return None;
        }
        let mut payload = ArrayVec::new();
        payload.try_extend_from_slice(bytes.get(2..crc_pos)?).ok()?;
        Some(Self { payload })
    }

    /// Encodes an RX frame with **big-endian** `CRC16/MODBUS` (for tests and fixtures).
    #[must_use]
    pub fn encode_rx(payload: &[u8]) -> Option<Vec<u8>> {
        if payload.is_empty() || payload.len() > TENWAYS_MAX_PAYLOAD_LEN {
            return None;
        }
        let len_u8 = u8::try_from(payload.len()).ok()?;
        let mut frame = Vec::with_capacity(payload.len().saturating_add(5));
        frame.push(FRAME_START);
        frame.push(len_u8);
        frame.extend_from_slice(payload);
        let crc = crc16_modbus(&frame).to_be_bytes();
        frame.extend_from_slice(&crc);
        frame.push(FRAME_END);
        Some(frame)
    }

    /// Encodes a TX read-only request frame with **little-endian** `CRC16/MODBUS`.
    #[must_use]
    pub fn encode_tx(payload: &[u8]) -> Option<Vec<u8>> {
        if payload.is_empty() || payload.len() > TENWAYS_MAX_PAYLOAD_LEN {
            return None;
        }
        let len_u8 = u8::try_from(payload.len()).ok()?;
        let mut frame = Vec::with_capacity(payload.len().saturating_add(5));
        frame.push(FRAME_START);
        frame.push(len_u8);
        frame.extend_from_slice(payload);
        let crc = crc16_modbus(&frame).to_le_bytes();
        frame.extend_from_slice(&crc);
        frame.push(FRAME_END);
        Some(frame)
    }

    /// Builds the golden documented `Tenways` CGO600 initial read query (`52 02 07 03 F3 6D 45`).
    #[must_use]
    pub fn encode_initial_query() -> Vec<u8> {
        Self::encode_tx(&[0x07, 0x03]).unwrap_or_default()
    }
}

/// Zero-allocation streaming reassembler for `Tenways` RX (`52 L ... CRC_BE 45`) frames.
#[derive(Clone, Debug, Default)]
pub struct TenwaysFrameDecoder {
    buffer: BoundedStreamBuffer<MAX_BUFFER_LEN>,
}

impl TenwaysFrameDecoder {
    /// Discards buffered partial bytes.
    pub fn reset(&mut self) {
        self.buffer.reset();
    }

    /// Returns whether partial notification bytes are currently buffered.
    #[must_use]
    pub fn buffer_state(&self) -> NotificationBufferState {
        self.buffer.buffer_state()
    }

    /// Feeds raw notification bytes and invokes `on_frame` for each validated RX frame without allocating.
    pub fn feed_bytes(&mut self, bytes: &[u8], on_frame: impl FnMut(TenwaysRxFrame)) {
        self.buffer.feed_with_magic(
            bytes,
            &[FRAME_START],
            |buf| {
                let Some(&len_raw) = buf.get(1) else {
                    return FrameScan::NeedMore;
                };
                let payload_len = usize::from(len_raw);
                if payload_len == 0 || payload_len > TENWAYS_MAX_PAYLOAD_LEN {
                    return FrameScan::Invalid;
                }
                let total_len = payload_len.saturating_add(5);
                if buf.len() < total_len {
                    return FrameScan::NeedMore;
                }
                let Some(candidate) = buf.get(..total_len) else {
                    return FrameScan::Invalid;
                };
                match TenwaysRxFrame::decode(candidate) {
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

    /// Feeds raw notification bytes and collects all validated RX frames.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<TenwaysRxFrame> {
        let mut out = Vec::new();
        self.feed_bytes(bytes, |frame| out.push(frame));
        out
    }
}

/// Decoded `Tenways` CGO600 telemetry report (`payload[0] == 0x07`, `payload[1] == 0x03`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TenwaysTelemetry {
    /// Battery SOC percentage (`0..=100`%).
    pub battery_level: Option<BatteryLevel>,
    /// Vehicle speed.
    pub speed: Speed,
    /// Assist level byte.
    pub assist_level: u8,
    /// Trip distance.
    pub trip_distance: Distance,
    /// Total odometer distance.
    pub odometer: Distance,
}

/// Decodes a validated [`TenwaysRxFrame`] into [`TenwaysTelemetry`].
#[must_use]
pub fn decode_telemetry(frame: &TenwaysRxFrame) -> Option<TenwaysTelemetry> {
    let p = frame.payload.as_slice();
    if p.len() < 11 || p.get(0..2) != Some(&[0x07, 0x03]) {
        return None;
    }
    let battery_level = BatteryLevel::try_from_percent(*p.get(2)?);
    let speed = Speed::from_deci_kmh(i32::from(wire::be_u16(p, 3)?));
    let assist_level = *p.get(5)?;
    let trip_distance =
        Distance::from_millimetres(u64::from(wire::be_u16(p, 6)?).saturating_mul(100_000));
    let odometer =
        Distance::from_millimetres(u64::from(wire::be_u24(p, 8)?).saturating_mul(100_000));
    Some(TenwaysTelemetry {
        battery_level,
        speed,
        assist_level,
        trip_distance,
        odometer,
    })
}

/// Read-only `Tenways` CGO600 ebike protocol codec.
#[derive(Clone, Debug, Default)]
pub struct TenwaysCodec {
    decoder: TenwaysFrameDecoder,
    last_assist_level: Option<u8>,
}

impl TenwaysCodec {
    /// Returns the most recently observed assist level, if any.
    #[must_use]
    pub const fn last_assist_level(&self) -> Option<u8> {
        self.last_assist_level
    }
}

impl ReadOnlyProtocolCodec for TenwaysCodec {
    fn protocol_id(&self) -> &'static str {
        "tenways-cgo600"
    }

    fn display_name(&self) -> &'static str {
        "Tenways CGO600 Ebike"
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
        self.decoder.reset();
        self.last_assist_level = None;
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
        if channel != TENWAYS_NOTIFY_CHANNEL
            || service.is_some_and(|svc| svc != TENWAYS_SERVICE_CHANNEL)
        {
            return;
        }
        let last_assist_level = &mut self.last_assist_level;
        self.decoder.feed_bytes(bytes, |frame| {
            let Some(t) = decode_telemetry(&frame) else {
                return;
            };
            *last_assist_level = Some(t.assist_level);
            let mut delta = TelemetryDelta::empty(monotonic_ms);
            delta.battery_level_reported = t.battery_level.map(source_verified);
            delta.speed = Some(source_verified(t.speed));
            delta.ebike_assist_level = Some(source_verified(EbikeAssistLevel::from_level(
                t.assist_level,
            )));
            delta.trip_distance = Some(source_verified(t.trip_distance));
            delta.distance = Some(source_verified(t.odometer));
            output.push(SessionOutput::Event(DeviceEvent::Telemetry(delta)));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::assert_streaming_codec_matrix;

    #[test]
    fn tenways_verifies_golden_tx_query_and_asymmetric_rx_be_crc() {
        let query = TenwaysRxFrame::encode_initial_query();
        assert_eq!(query, vec![0x52, 0x02, 0x07, 0x03, 0xf3, 0x6d, 0x45]);
        // TX uses LE CRC so it must NOT validate under RX BE CRC decoder.
        assert_eq!(TenwaysRxFrame::decode(&query), None);

        // Build RX telemetry payload: [07, 03, soc=76, speed=245(24.5kph), assist=2, trip=125, odo=4321]
        let mut payload = vec![0x07, 0x03, 76];
        payload.extend_from_slice(&245_u16.to_be_bytes());
        payload.push(2);
        payload.extend_from_slice(&125_u16.to_be_bytes());
        let odo = 4321_u32.to_be_bytes();
        payload.extend_from_slice(&odo[1..4]);

        let valid_rx = TenwaysRxFrame::encode_rx(&payload).expect("encode rx");
        let mut corrupt = valid_rx.clone();
        let crc_idx = corrupt.len() - 2;
        corrupt[crc_idx] ^= 0x01;

        let events = assert_streaming_codec_matrix::<TenwaysCodec>(
            TENWAYS_NOTIFY_CHANNEL,
            Some(TENWAYS_SERVICE_CHANNEL),
            &valid_rx,
            &corrupt,
        );
        let Some(DeviceEvent::Telemetry(delta)) = events.first() else {
            panic!("expected telemetry delta");
        };
        assert_eq!(
            delta.battery_level_reported.map(|b| b.value.as_percent()),
            Some(76)
        );
        assert_eq!(
            delta.distance.map(|d| d.value.as_millimetres()),
            Some(432_100_000)
        );
        assert_eq!(
            delta
                .ebike_assist_level
                .map(|reading| reading.value.as_level()),
            Some(2)
        );
    }
}
