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

use cutout_core::{
    BatteryCurrent, BatteryLevel, Capabilities, DeviceEvent, GattChannel, MonotonicTimestamp,
    SessionOutput, Speed, TelemetryDelta, Temperature, VehicleKind, Voltage,
};

use crate::protocols::{ProtocolEndpointRole, ReadOnlyProtocolCodec, source_verified, wire};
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

const SUBSCRIBE_CHANNELS: &[GattChannel] = &[FIIDO_ADULT_NOTIFY_CHANNEL, FIIDO_AIR_NOTIFY_CHANNEL];
const HEADER_PREFIX: [u8; 2] = [0x46, 0x64];
const DIR_RX: u8 = 0xaa;
const DIR_TX_READ: u8 = 0x55;
const MAX_PAYLOAD_LEN: usize = 128;
const MAX_BUFFER_LEN: usize = 512;

/// Validated inbound `Fiido` RX frame (`46 64 AA L addr payload[L] xor8`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FiidoRxFrame {
    /// Register address byte at offset 4.
    pub addr: u8,
    /// Payload bytes (`len == L`).
    pub payload: Vec<u8>,
}

impl FiidoRxFrame {
    /// Parses one complete inbound `Fiido` RX frame verifying `46 64 AA` and `xor8`.
    ///
    /// Rejects TX read polls (`46 64 55 ...`) so directions never collide.
    #[must_use]
    pub fn decode_rx(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < 6
            || bytes.get(0..2) != Some(&HEADER_PREFIX[..])
            || *bytes.get(2)? != DIR_RX
        {
            return None;
        }
        let payload_len = usize::from(*bytes.get(3)?);
        if payload_len > MAX_PAYLOAD_LEN {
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
        Some(Self {
            addr: *bytes.get(4)?,
            payload: bytes.get(5..xor_offset)?.to_vec(),
        })
    }

    /// Encodes an inbound RX frame (used for tests and fixtures).
    #[must_use]
    pub fn encode_rx(&self) -> Option<Vec<u8>> {
        if self.payload.len() > MAX_PAYLOAD_LEN {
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

/// Bounded streaming reassembler for inbound `Fiido` RX frames.
#[derive(Clone, Debug, Default)]
pub struct FiidoFrameDecoder {
    buffer: Vec<u8>,
}

impl FiidoFrameDecoder {
    /// Discards buffered partial bytes.
    pub fn reset(&mut self) {
        self.buffer.clear();
    }

    /// Feeds raw notification bytes and returns all validated inbound RX frames.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<FiidoRxFrame> {
        if self.buffer.len().saturating_add(bytes.len()) > MAX_BUFFER_LEN {
            self.buffer.clear();
        }
        self.buffer.extend_from_slice(bytes);
        let mut out = Vec::new();
        loop {
            let Some(start) = self
                .buffer
                .windows(3)
                .position(|w| w == [0x46, 0x64, DIR_RX])
            else {
                let keep = self.buffer.len().min(2);
                let drain = self.buffer.len().saturating_sub(keep);
                self.buffer.drain(..drain);
                break;
            };
            if start > 0 {
                self.buffer.drain(..start);
            }
            if self.buffer.len() < 4 {
                break;
            }
            let payload_len = usize::from(self.buffer.get(3).copied().unwrap_or(0));
            if payload_len > MAX_PAYLOAD_LEN {
                self.buffer.drain(..1);
                continue;
            }
            let total_len = payload_len.saturating_add(6);
            if self.buffer.len() < total_len {
                break;
            }
            if let Some(candidate) = self.buffer.get(..total_len)
                && let Some(frame) = FiidoRxFrame::decode_rx(candidate)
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

/// Decoded `Fiido` register telemetry payload.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FiidoMessage {
    /// Battery status block (`addr == 0x01`): voltage (0.01 V), current (0.01 A), SOC %, temp °C.
    BatteryStatus {
        /// Pack voltage in millivolts.
        voltage_mv: i32,
        /// Pack current in milliamps (positive = charging, negative = discharging).
        current_ma: i32,
        /// Battery SOC percentage (`0..=100`).
        soc_pct: Option<u8>,
        /// Pack temperature in millicelsius.
        temperature_mc: i32,
    },
    /// Bike live status (`addr == 0x02`): speed (`0.1 km/h`), assist level.
    RideStatus {
        /// Speed in `0.1 km/h`.
        speed_deci_kph: u16,
        /// Assist level byte.
        assist_level: u8,
    },
}

/// Decodes a validated [`FiidoRxFrame`] into [`FiidoMessage`].
#[must_use]
pub fn decode_message(frame: &FiidoRxFrame) -> Option<FiidoMessage> {
    let p = &frame.payload;
    match frame.addr {
        0x01 if p.len() >= 6 => {
            let voltage_mv = i32::from(wire::be_u16(p, 0)?).saturating_mul(10);
            let current_ma = i32::from(wire::be_i16(p, 2)?).saturating_mul(10);
            let raw_soc = *p.get(4)?;
            let soc_pct = (raw_soc <= 100).then_some(raw_soc);
            let temp_c = i32::from(*p.get(5)?) - 40;
            Some(FiidoMessage::BatteryStatus {
                voltage_mv,
                current_ma,
                soc_pct,
                temperature_mc: temp_c.saturating_mul(1_000),
            })
        }
        0x02 if p.len() >= 3 => Some(FiidoMessage::RideStatus {
            speed_deci_kph: wire::be_u16(p, 0)?,
            assist_level: *p.get(2)?,
        }),
        _ => None,
    }
}

/// Read-only `Fiido` Adult and Air ebike protocol codec.
#[derive(Clone, Debug, Default)]
pub struct FiidoCodec {
    decoder: FiidoFrameDecoder,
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
        // Strictly enforce exact 128-bit Fiido Adult or Air bindings (never Bluetooth-base FFE0/FFE1!).
        let valid_binding = (channel == FIIDO_ADULT_NOTIFY_CHANNEL
            && (service.is_none() || service == Some(FIIDO_ADULT_SERVICE_CHANNEL)))
            || (channel == FIIDO_AIR_NOTIFY_CHANNEL
                && (service.is_none() || service == Some(FIIDO_AIR_SERVICE_CHANNEL)));
        if !valid_binding {
            return;
        }
        for frame in self.decoder.push(bytes) {
            let Some(message) = decode_message(&frame) else {
                continue;
            };
            let mut delta = TelemetryDelta::empty(monotonic_ms);
            match message {
                FiidoMessage::BatteryStatus {
                    voltage_mv,
                    current_ma,
                    soc_pct,
                    temperature_mc,
                } => {
                    delta.voltage = Some(source_verified(Voltage::from_millivolts(voltage_mv)));
                    delta.battery_current = Some(source_verified(if current_ma >= 0 {
                        BatteryCurrent::current_in(current_ma.unsigned_abs())
                    } else {
                        BatteryCurrent::current_out(current_ma.unsigned_abs())
                    }));
                    if let Some(level) = soc_pct.and_then(BatteryLevel::try_from_percent) {
                        delta.battery_level_reported = Some(source_verified(level));
                    }
                    delta.battery_temperature = Some(source_verified(
                        Temperature::from_millicelsius(temperature_mc),
                    ));
                }
                FiidoMessage::RideStatus { speed_deci_kph, .. } => {
                    delta.speed = Some(source_verified(Speed::from_deci_kmh(i32::from(
                        speed_deci_kph,
                    ))));
                }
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
    fn fiido_passes_streaming_matrix_and_rejects_bluetooth_base_ffe0_and_tx_polls() {
        let mut payload = Vec::new();
        payload.extend_from_slice(&4120_u16.to_be_bytes()); // 41.20 V
        payload.extend_from_slice(&(-350_i16).to_be_bytes()); // -3.50 A discharge
        payload.push(84); // 84% SOC
        payload.push(65); // 25 C (+40 offset)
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
        let bt_base_ffe0 = GattChannel::from_bytes([
            0x00, 0x00, 0xff, 0xe0, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0x80, 0x5f, 0x9b,
            0x34, 0xfb,
        ]);
        let bt_base_ffe1 = GattChannel::from_bytes([
            0x00, 0x00, 0xff, 0xe1, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0x80, 0x5f, 0x9b,
            0x34, 0xfb,
        ]);
        let mut codec = FiidoCodec::default();
        let mut out = Vec::new();
        codec.ingest_notification(
            bt_base_ffe1,
            Some(bt_base_ffe0),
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
