//! Clean-room, read-only `Fiido` Adult and `Fiido` Air ebike BLE telemetry codec.
//!
//! Wire contract:
//! - Exact 128-bit GATT UUIDs (NEVER match Bluetooth-base `0000ffe0-...`!):
//!   - `Fiido` Adult: service `00010203-0405-0607-0809-0a0b0c0dffe0`, notify `...ffe1`, write `...ffe2`.
//!   - `Fiido` Air: service `c3e6fea0-e966-1000-8000-be99c223df6a`, write `...fea1`, notify `...fea2`.
//! - RX response envelope: `46 64 AA L:u8 addr:u8 payload[L] xor8:u8` (`total = L + 6`, `xor8`
//!   over all preceding bytes `[0..L+5)`).
//! - TX read poll envelope: `46 64 55 L:u8 addr:u8 xor8:u8`. Direction stays explicit so TX `AA`
//!   write frames are never emitted or confused with inbound RX responses.
//! - K1 / Kidz models remain excluded.

use arrayvec::ArrayVec;
use cutout_core::{
    BatteryCurrent, BatteryLevel, Capabilities, DeviceEvent, EbikeAssistLevel, GattChannel,
    MonotonicTimestamp, SessionOutput, Speed, TelemetryDelta, Temperature, VehicleKind, Voltage,
};

use crate::NotificationBufferState;

use crate::protocols::stream::{BoundedStreamBuffer, FrameScan};
use crate::protocols::{
    ProtocolEndpointRole, ReadOnlyProtocolCodec, current_from_positive_charge_ma, source_verified,
    wire,
};
use crate::wire_crc::xor8;

/// `Fiido` Adult vendor service UUID (`00010203-0405-0607-0809-0a0b0c0dffe0`).
pub const FIIDO_ADULT_SERVICE_CHANNEL: GattChannel = GattChannel::from_bytes([
    0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0xff, 0xe0,
]);
/// `Fiido` Adult notify characteristic UUID (`00010203-0405-0607-0809-0a0b0c0dffe1`).
pub const FIIDO_ADULT_NOTIFY_CHANNEL: GattChannel = GattChannel::from_bytes([
    0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0xff, 0xe1,
]);
/// `Fiido` Adult write characteristic UUID (`00010203-0405-0607-0809-0a0b0c0dffe2`).
pub const FIIDO_ADULT_WRITE_CHANNEL: GattChannel = GattChannel::from_bytes([
    0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0xff, 0xe2,
]);

/// `Fiido` Air vendor service UUID (`c3e6fea0-e966-1000-8000-be99c223df6a`).
pub const FIIDO_AIR_SERVICE_CHANNEL: GattChannel = GattChannel::from_bytes([
    0xc3, 0xe6, 0xfe, 0xa0, 0xe9, 0x66, 0x10, 0x00, 0x80, 0x00, 0xbe, 0x99, 0xc2, 0x23, 0xdf, 0x6a,
]);
/// `Fiido` Air write characteristic UUID (`c3e6fea1-e966-1000-8000-be99c223df6a`).
pub const FIIDO_AIR_WRITE_CHANNEL: GattChannel = GattChannel::from_bytes([
    0xc3, 0xe6, 0xfe, 0xa1, 0xe9, 0x66, 0x10, 0x00, 0x80, 0x00, 0xbe, 0x99, 0xc2, 0x23, 0xdf, 0x6a,
]);
/// `Fiido` Air notify characteristic UUID (`c3e6fea2-e966-1000-8000-be99c223df6a`).
pub const FIIDO_AIR_NOTIFY_CHANNEL: GattChannel = GattChannel::from_bytes([
    0xc3, 0xe6, 0xfe, 0xa2, 0xe9, 0x66, 0x10, 0x00, 0x80, 0x00, 0xbe, 0x99, 0xc2, 0x23, 0xdf, 0x6a,
]);

/// Maximum payload bytes in a `Fiido` frame.
pub const FIIDO_MAX_PAYLOAD_LEN: usize = 128;

const SUBSCRIBE_CHANNELS: &[GattChannel] = &[FIIDO_ADULT_NOTIFY_CHANNEL, FIIDO_AIR_NOTIFY_CHANNEL];
const HEADER_PREFIX: [u8; 2] = [0x46, 0x64];
const DIR_RX: u8 = 0xaa;
const DIR_TX_READ: u8 = 0x55;
const RX_MAGIC: [u8; 3] = [0x46, 0x64, DIR_RX];
const MAX_BUFFER_LEN: usize = 512;

/// Validated inbound `Fiido` RX frame (`46 64 AA L addr payload[L] xor8`, stack-allocated payload).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FiidoRxFrame {
    /// Register address byte at offset 4.
    pub addr: u8,
    /// Payload bytes (`len == L`).
    pub payload: ArrayVec<u8, FIIDO_MAX_PAYLOAD_LEN>,
}

impl FiidoRxFrame {
    /// Parses one complete inbound `Fiido` RX frame verifying `46 64 AA` and `xor8`.
    ///
    /// Rejects TX read polls (`46 64 55 ...`) so directions never collide.
    #[must_use]
    pub fn decode_rx(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < 6 || bytes.get(..3) != Some(&RX_MAGIC[..]) {
            return None;
        }
        let payload_len = usize::from(*bytes.get(3)?);
        if payload_len > FIIDO_MAX_PAYLOAD_LEN {
            return None;
        }
        let total_len = payload_len.checked_add(6)?;
        if bytes.len() != total_len {
            return None;
        }
        let xor_offset = total_len.checked_sub(1)?;
        let expected = *bytes.get(xor_offset)?;
        if xor8(bytes.get(..xor_offset)?) != expected {
            return None;
        }
        let mut payload = ArrayVec::new();
        payload
            .try_extend_from_slice(bytes.get(5..xor_offset)?)
            .ok()?;
        Some(Self {
            addr: *bytes.get(4)?,
            payload,
        })
    }

    /// Encodes an inbound RX frame (used for tests and fixtures).
    #[must_use]
    pub fn encode_rx(&self) -> Option<Vec<u8>> {
        if self.payload.len() > FIIDO_MAX_PAYLOAD_LEN {
            return None;
        }
        let len_u8 = u8::try_from(self.payload.len()).ok()?;
        let mut frame = Vec::with_capacity(self.payload.len().saturating_add(6));
        frame.extend_from_slice(&HEADER_PREFIX);
        frame.push(DIR_RX);
        frame.push(len_u8);
        frame.push(self.addr);
        frame.extend_from_slice(&self.payload);
        frame.push(xor8(&frame));
        Some(frame)
    }

    /// Encodes a read-only TX register poll (`46 64 55 00 addr xor8`).
    #[must_use]
    pub fn encode_tx_read_poll(addr: u8) -> [u8; 6] {
        let mut frame = [0x46, 0x64, DIR_TX_READ, 0x00, addr, 0x00];
        frame[5] = xor8(&frame[..5]);
        frame
    }
}

/// Zero-allocation streaming reassembler for inbound `Fiido` RX frames.
#[derive(Clone, Debug, Default)]
pub struct FiidoFrameDecoder {
    buffer: BoundedStreamBuffer<MAX_BUFFER_LEN>,
}

impl FiidoFrameDecoder {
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
    pub fn feed_bytes(&mut self, bytes: &[u8], on_frame: impl FnMut(FiidoRxFrame)) {
        self.buffer.feed_with_magic(
            bytes,
            &RX_MAGIC,
            |buf| {
                let Some(&len_raw) = buf.get(3) else {
                    return FrameScan::NeedMore;
                };
                let payload_len = usize::from(len_raw);
                if payload_len > FIIDO_MAX_PAYLOAD_LEN {
                    return FrameScan::Invalid;
                }
                let total_len = payload_len.saturating_add(6);
                if buf.len() < total_len {
                    return FrameScan::NeedMore;
                }
                let Some(candidate) = buf.get(..total_len) else {
                    return FrameScan::Invalid;
                };
                match FiidoRxFrame::decode_rx(candidate) {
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

    /// Feeds raw notification bytes and collects all validated inbound RX frames.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<FiidoRxFrame> {
        let mut out = Vec::new();
        self.feed_bytes(bytes, |frame| out.push(frame));
        out
    }
}

/// Decoded `Fiido` register telemetry payload.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FiidoMessage {
    /// Battery status block (`addr == 0x01`): voltage (0.01 V), current (0.01 A), SOC %, temp °C.
    BatteryStatus {
        /// Pack voltage.
        voltage: Voltage,
        /// Pack current (positive wire value = charging, negative = discharging).
        current: BatteryCurrent,
        /// Battery SOC percentage (`0..=100`%).
        battery_level: Option<BatteryLevel>,
        /// Pack temperature.
        battery_temperature: Temperature,
    },
    /// Bike live status (`addr == 0x02`): speed (`0.1 km/h`), assist level.
    RideStatus {
        /// Vehicle speed.
        speed: Speed,
        /// Assist level byte.
        assist_level: u8,
    },
}

/// Decodes a validated [`FiidoRxFrame`] into [`FiidoMessage`].
#[must_use]
pub fn decode_message(frame: &FiidoRxFrame) -> Option<FiidoMessage> {
    let p = frame.payload.as_slice();
    match frame.addr {
        0x01 if p.len() >= 6 => {
            let voltage =
                Voltage::from_millivolts(i32::from(wire::be_u16(p, 0)?).saturating_mul(10));
            let current =
                current_from_positive_charge_ma(i32::from(wire::be_i16(p, 2)?).saturating_mul(10));
            let battery_level = BatteryLevel::try_from_percent(*p.get(4)?);
            let temp_c = i32::from(*p.get(5)?) - 40;
            let battery_temperature = Temperature::from_millicelsius(temp_c.saturating_mul(1_000));
            Some(FiidoMessage::BatteryStatus {
                voltage,
                current,
                battery_level,
                battery_temperature,
            })
        }
        0x02 if p.len() >= 3 => Some(FiidoMessage::RideStatus {
            speed: Speed::from_deci_kmh(i32::from(wire::be_u16(p, 0)?)),
            assist_level: *p.get(2)?,
        }),
        _ => None,
    }
}

/// Read-only `Fiido` Adult and Air ebike protocol codec.
#[derive(Clone, Debug, Default)]
pub struct FiidoCodec {
    adult_decoder: FiidoFrameDecoder,
    air_decoder: FiidoFrameDecoder,
}

impl ReadOnlyProtocolCodec for FiidoCodec {
    fn protocol_id(&self) -> &'static str {
        "fiido-ebike"
    }

    fn display_name(&self) -> &'static str {
        "Fiido Adult / Air Ebike"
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
        self.adult_decoder.reset();
        self.air_decoder.reset();
    }

    fn notification_buffer_state(&self) -> NotificationBufferState {
        if self.adult_decoder.buffer_state() == NotificationBufferState::Buffered
            || self.air_decoder.buffer_state() == NotificationBufferState::Buffered
        {
            NotificationBufferState::Buffered
        } else {
            NotificationBufferState::Empty
        }
    }

    fn ingest_notification(
        &mut self,
        channel: GattChannel,
        service: Option<GattChannel>,
        bytes: &[u8],
        monotonic_ms: MonotonicTimestamp,
        output: &mut Vec<SessionOutput>,
    ) {
        // Strictly separate Adult vs Air streams and enforce exact 128-bit Fiido bindings.
        let decoder = if channel == FIIDO_ADULT_NOTIFY_CHANNEL
            && service.is_none_or(|svc| svc == FIIDO_ADULT_SERVICE_CHANNEL)
        {
            &mut self.adult_decoder
        } else if channel == FIIDO_AIR_NOTIFY_CHANNEL
            && service.is_none_or(|svc| svc == FIIDO_AIR_SERVICE_CHANNEL)
        {
            &mut self.air_decoder
        } else {
            return;
        };
        decoder.feed_bytes(bytes, |frame| {
            let Some(message) = decode_message(&frame) else {
                return;
            };
            let mut delta = TelemetryDelta::empty(monotonic_ms);
            match message {
                FiidoMessage::BatteryStatus {
                    voltage,
                    current,
                    battery_level,
                    battery_temperature,
                } => {
                    delta.voltage = Some(source_verified(voltage));
                    delta.battery_current = Some(source_verified(current));
                    delta.battery_level_reported = battery_level.map(source_verified);
                    delta.battery_temperature = Some(source_verified(battery_temperature));
                }
                FiidoMessage::RideStatus {
                    speed,
                    assist_level,
                } => {
                    delta.speed = Some(source_verified(speed));
                    delta.ebike_assist_level =
                        Some(source_verified(EbikeAssistLevel::from_level(assist_level)));
                }
            }
            output.push(SessionOutput::Event(DeviceEvent::Telemetry(delta)));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gatt::{SHARED_FFE0_SERVICE_CHANNEL, SHARED_FFE1_DATA_CHANNEL};
    use crate::test_support::assert_streaming_codec_matrix;

    #[test]
    fn fiido_ride_status_emits_the_reported_assist_level_in_telemetry() {
        let mut payload = ArrayVec::new();
        payload
            .try_extend_from_slice(&237_u16.to_be_bytes())
            .expect("fits");
        payload.try_push(7).expect("fits");
        let frame = FiidoRxFrame {
            addr: 0x02,
            payload,
        }
        .encode_rx()
        .expect("encode fiido ride status");
        let mut codec = FiidoCodec::default();
        let mut output = Vec::new();

        codec.ingest_notification(
            FIIDO_ADULT_NOTIFY_CHANNEL,
            Some(FIIDO_ADULT_SERVICE_CHANNEL),
            &frame,
            MonotonicTimestamp::new(77),
            &mut output,
        );

        let Some(SessionOutput::Event(DeviceEvent::Telemetry(delta))) = output.first() else {
            panic!("expected Fiido ride telemetry delta");
        };
        assert_eq!(delta.at_ms, MonotonicTimestamp::new(77));
        assert_eq!(
            delta
                .ebike_assist_level
                .map(|reading| reading.value.as_level()),
            Some(7)
        );
    }

    #[test]
    fn fiido_passes_streaming_matrix_and_rejects_bluetooth_base_ffe0_and_tx_polls() {
        let mut payload = ArrayVec::new();
        payload
            .try_extend_from_slice(&4120_u16.to_be_bytes())
            .expect("fits"); // 41.20 V
        payload
            .try_extend_from_slice(&(-350_i16).to_be_bytes())
            .expect("fits"); // -3.50 A discharge
        payload.try_push(84).expect("fits"); // 84% SOC
        payload.try_push(65).expect("fits"); // 25 C (+40 offset)
        let valid = FiidoRxFrame {
            addr: 0x01,
            payload,
        }
        .encode_rx()
        .expect("encode fiido");
        let mut corrupt = valid.clone();
        if let Some(last) = corrupt.last_mut() {
            *last ^= 0x01;
        }

        let events = assert_streaming_codec_matrix::<FiidoCodec>(
            FIIDO_ADULT_NOTIFY_CHANNEL,
            Some(FIIDO_ADULT_SERVICE_CHANNEL),
            &valid,
            &corrupt,
        );
        assert_eq!(events.len(), 1);

        // Bluetooth-base 0000ffe0 / 0000ffe1 MUST be rejected!
        let mut codec = FiidoCodec::default();
        let mut out = Vec::new();
        codec.ingest_notification(
            SHARED_FFE1_DATA_CHANNEL,
            Some(SHARED_FFE0_SERVICE_CHANNEL),
            &valid,
            MonotonicTimestamp::new(10),
            &mut out,
        );
        assert_eq!(
            out.len(),
            0,
            "Bluetooth-base FFE0/FFE1 must never bind Fiido"
        );

        // TX read poll (46 64 55 ...) must never decode as RX.
        let tx_poll = FiidoRxFrame::encode_tx_read_poll(0x01);
        assert_eq!(FiidoRxFrame::decode_rx(&tx_poll), None);
    }
}
