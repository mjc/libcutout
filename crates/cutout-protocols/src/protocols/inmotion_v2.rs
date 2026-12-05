//! Clean-room, read-only `InMotion` V2 EUC protocol (V11/V12/V13/V14/V9/V12S/E20/P6-family).
//!
//! Wire contract:
//! - Channel: Nordic UART Service (`6e400001-...`, write `...0002`, notify `...0003`).
//! - Envelope: `AA AA` unescaped start marker, followed by `0xA5`-escaped bytes for
//!   `[flag:u8, len:u8, payload[len], xor8]`.
//! - Integrity: enforces BOTH exact unescaped length equality (`payload.len() == len`)
//!   AND `xor8` checksum over `[flag, len, payload...]` (since `0xAA ^ 0xAA == 0`,
//!   the XOR with or without `AA AA` is identical).
//! - Strictly separate from `InMotion` V1 (`AA AA ... 55 55` + `sum8`).
//! - Read-only telemetry and identity only; no control, lock, calibration, or LED writes.

use cutout_core::{
    Angle, BatteryCurrent, BatteryLevel, Capabilities, DeviceEvent, Distance, DutyCycle,
    GattChannel, MonotonicTimestamp, SessionOutput, Speed, TelemetryDelta, TelemetryFieldUpdate,
    Temperature, VehicleKind, Voltage,
};

use crate::protocols::{ProtocolEndpointRole, ReadOnlyProtocolCodec, source_verified, wire};
use crate::wire_crc::xor8;

/// Nordic UART Service UUID used by `InMotion` V2 wheels.
pub const INMOTION_V2_SERVICE_CHANNEL: GattChannel = GattChannel::from_bytes([
    0x6e, 0x40, 0x00, 0x01, 0xb5, 0xa3, 0xf3, 0x93, 0xe0, 0xa9, 0xe5, 0x0e, 0x24, 0xdc, 0xca, 0x9e,
]);

/// Nordic UART notify characteristic UUID used by `InMotion` V2 wheels.
pub const INMOTION_V2_NOTIFY_CHANNEL: GattChannel = GattChannel::from_bytes([
    0x6e, 0x40, 0x00, 0x03, 0xb5, 0xa3, 0xf3, 0x93, 0xe0, 0xa9, 0xe5, 0x0e, 0x24, 0xdc, 0xca, 0x9e,
]);

/// Nordic UART write characteristic UUID used by `InMotion` V2 wheels.
pub const INMOTION_V2_WRITE_CHANNEL: GattChannel = GattChannel::from_bytes([
    0x6e, 0x40, 0x00, 0x02, 0xb5, 0xa3, 0xf3, 0x93, 0xe0, 0xa9, 0xe5, 0x0e, 0x24, 0xdc, 0xca, 0x9e,
]);

const SUBSCRIBE_CHANNELS: &[GattChannel] = &[INMOTION_V2_NOTIFY_CHANNEL];
const ESCAPE_BYTE: u8 = 0xa5;
const SYNC_BYTE: u8 = 0xaa;
const MAX_PAYLOAD_LEN: usize = 240;

/// Validated, unescaped `InMotion` V2 frame.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InMotionV2Frame {
    /// Protocol flag / command byte at unescaped offset 2.
    pub flag: u8,
    /// Unescaped payload bytes (`len == wire_len`).
    pub payload: Vec<u8>,
}

impl InMotionV2Frame {
    /// Encodes a frame onto the wire with `0xA5` escaping for `0xAA` and `0xA5`.
    #[must_use]
    pub fn encode(&self) -> Option<Vec<u8>> {
        if self.payload.len() > MAX_PAYLOAD_LEN {
            return None;
        }
        let len_u8 = u8::try_from(self.payload.len()).ok()?;
        let mut unescaped = Vec::with_capacity(self.payload.len().saturating_add(3));
        unescaped.push(self.flag);
        unescaped.push(len_u8);
        unescaped.extend_from_slice(&self.payload);
        let checksum = xor8(&unescaped);
        unescaped.push(checksum);

        let mut wire_bytes = Vec::with_capacity(unescaped.len().saturating_add(8));
        wire_bytes.push(SYNC_BYTE);
        wire_bytes.push(SYNC_BYTE);
        for byte in unescaped {
            if byte == SYNC_BYTE || byte == ESCAPE_BYTE {
                wire_bytes.push(ESCAPE_BYTE);
            }
            wire_bytes.push(byte);
        }
        Some(wire_bytes)
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum DecoderState {
    #[default]
    WaitSync1,
    WaitSync2,
    ReadFlag,
    ReadLength {
        flag: u8,
    },
    ReadBody {
        flag: u8,
        expected_len: usize,
    },
}

/// Bounded streaming decoder for `InMotion` V2 frames that handles `0xA5` escaping
/// across arbitrary BLE notification boundaries and enforces exact length + `xor8`.
#[derive(Clone, Debug, Default)]
pub struct InMotionV2FrameDecoder {
    state: DecoderState,
    pending_escape: bool,
    body: Vec<u8>,
}

impl InMotionV2FrameDecoder {
    /// Resets the streaming state machine and discards partial bytes.
    pub fn reset(&mut self) {
        self.state = DecoderState::WaitSync1;
        self.pending_escape = false;
        self.body.clear();
    }

    /// Feeds raw BLE notification bytes and returns every validated frame.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<InMotionV2Frame> {
        let mut frames = Vec::new();
        for &raw in bytes {
            self.push_byte(raw, &mut frames);
        }
        frames
    }

    fn push_byte(&mut self, raw: u8, out: &mut Vec<InMotionV2Frame>) {
        match self.state {
            DecoderState::WaitSync1 => {
                if raw == SYNC_BYTE {
                    self.state = DecoderState::WaitSync2;
                }
            }
            DecoderState::WaitSync2 => {
                if raw == SYNC_BYTE {
                    self.state = DecoderState::ReadFlag;
                    self.pending_escape = false;
                    self.body.clear();
                } else {
                    self.state = DecoderState::WaitSync1;
                }
            }
            DecoderState::ReadFlag
            | DecoderState::ReadLength { .. }
            | DecoderState::ReadBody { .. } => {
                let byte = if self.pending_escape {
                    self.pending_escape = false;
                    raw
                } else if raw == ESCAPE_BYTE {
                    self.pending_escape = true;
                    return;
                } else if raw == SYNC_BYTE {
                    // Unescaped 0xAA inside a frame indicates a corrupted/truncated frame
                    // followed by a fresh sync header.
                    self.body.clear();
                    self.state = DecoderState::WaitSync2;
                    return;
                } else {
                    raw
                };
                self.consume_unescaped(byte, out);
            }
        }
    }

    fn consume_unescaped(&mut self, byte: u8, out: &mut Vec<InMotionV2Frame>) {
        match self.state {
            DecoderState::ReadFlag => {
                self.state = DecoderState::ReadLength { flag: byte };
            }
            DecoderState::ReadLength { flag } => {
                let expected_len = usize::from(byte);
                if expected_len == 0 || expected_len > MAX_PAYLOAD_LEN {
                    self.reset();
                    return;
                }
                self.body.clear();
                self.body.reserve(expected_len.saturating_add(1));
                self.state = DecoderState::ReadBody { flag, expected_len };
            }
            DecoderState::ReadBody { flag, expected_len } => {
                self.body.push(byte);
                if self.body.len() == expected_len.saturating_add(1) {
                    if let Some(payload) = self.body.get(..expected_len)
                        && let Some(&received_xor) = self.body.get(expected_len)
                    {
                        let len_u8 = u8::try_from(expected_len).unwrap_or(0);
                        let computed = flag ^ len_u8 ^ xor8(payload);
                        if computed == received_xor {
                            out.push(InMotionV2Frame {
                                flag,
                                payload: payload.to_vec(),
                            });
                        }
                    }
                    self.reset();
                }
            }
            DecoderState::WaitSync1 | DecoderState::WaitSync2 => {}
        }
    }
}

/// Source-verified `InMotion` V2 model identifier from `0x82` subtype `0x01`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InMotionV2Model {
    /// V11 series (model ID 6).
    V11 {
        /// Sub-variant byte at offset 4.
        variant: u8,
    },
    /// V12 series (model ID 7).
    V12 {
        /// Sub-variant byte at offset 4.
        variant: u8,
    },
    /// V13 series (model ID 8).
    V13 {
        /// Sub-variant byte at offset 4.
        variant: u8,
    },
    /// V14 series (model ID 9).
    V14 {
        /// Sub-variant byte at offset 4.
        variant: u8,
    },
    /// Unknown or unverified model ID preserved verbatim.
    Unknown {
        /// Raw model ID byte at offset 3.
        model_id: u8,
        /// Raw variant byte at offset 4.
        variant: u8,
    },
}

impl InMotionV2Model {
    #[must_use]
    const fn from_ids(model_id: u8, variant: u8) -> Self {
        match model_id {
            6 => Self::V11 { variant },
            7 => Self::V12 { variant },
            8 => Self::V13 { variant },
            9 => Self::V14 { variant },
            _ => Self::Unknown { model_id, variant },
        }
    }
}

/// Decoded `InMotion` V2 semantic message.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum InMotionV2Message {
    /// Identity response `0x82` subtype `0x01` (model ID and variant).
    ModelIdentity(InMotionV2Model),
    /// Identity response `0x82` subtype `0x02` (21-byte ASCII serial at offset 2).
    SerialNumber(String),
    /// Real-time telemetry response (`0x04`).
    RealTime {
        /// Pack voltage in millivolts.
        voltage_mv: i32,
        /// Battery current in milliamps (positive = discharge).
        current_ma: i32,
        /// Wheel speed in milli-km/h.
        speed_milli_kph: i32,
        /// Battery percentage `0..=100`, if in range.
        battery_pct: Option<u8>,
        /// Pitch angle in millidegrees.
        pitch_mdeg: i32,
        /// Roll angle in millidegrees.
        roll_mdeg: i32,
        /// Controller temperature in millicelsius.
        controller_temp_mc: i32,
        /// Optional PWM duty in permille (`0..=1000`).
        pwm_permille: Option<i16>,
    },
    /// Total stats response (`0x06`) carrying odometer and trip distance in metres.
    TotalStats {
        /// Total odometer in metres.
        odometer_metres: u32,
        /// Trip distance in metres.
        trip_metres: u32,
    },
}

/// Decodes a validated [`InMotionV2Frame`] into a typed [`InMotionV2Message`].
#[must_use]
pub fn decode_message(frame: &InMotionV2Frame) -> Option<InMotionV2Message> {
    let p = &frame.payload;
    let cmd = *p.first()?;
    match cmd {
        0x82 => {
            let subtype = *p.get(1)?;
            match subtype {
                0x01 => {
                    let model_id = *p.get(3)?;
                    let variant = *p.get(4)?;
                    Some(InMotionV2Message::ModelIdentity(InMotionV2Model::from_ids(
                        model_id, variant,
                    )))
                }
                0x02 => {
                    let serial_slice = p.get(2..23)?;
                    let serial = wire::ascii_trimmed(serial_slice)?;
                    Some(InMotionV2Message::SerialNumber(serial.to_owned()))
                }
                _ => None,
            }
        }
        0x04 => {
            // Standard RealTimeInfo layout:
            // [1..3] voltage (LE u16, 0.01 V)
            // [3..5] current (LE i16, 0.01 A)
            // [5..7] speed (LE i16, 0.01 km/h)
            // [7]    battery % (0..=100)
            // [8..10] pitch (LE i16, 0.01 deg)
            // [10..12] roll (LE i16, 0.01 deg)
            // [12..14] controller temp (LE i16, 0.01 C)
            // [14..16] optional PWM (LE u16, 0.01 % -> permille / 10)
            if p.len() < 14 {
                return None;
            }
            let voltage_mv = i32::from(wire::le_u16(p, 1)?).saturating_mul(10);
            let current_ma = i32::from(wire::le_i16(p, 3)?).saturating_mul(10);
            let speed_milli_kph = i32::from(wire::le_i16(p, 5)?).saturating_mul(10);
            let raw_soc = *p.get(7)?;
            let battery_pct = (raw_soc <= 100).then_some(raw_soc);
            let pitch_mdeg = i32::from(wire::le_i16(p, 8)?).saturating_mul(10);
            let roll_mdeg = i32::from(wire::le_i16(p, 10)?).saturating_mul(10);
            let controller_temp_mc = i32::from(wire::le_i16(p, 12)?).saturating_mul(10);
            let pwm_permille = wire::le_u16(p, 14)
                .filter(|&raw| raw <= 10_000)
                .and_then(|raw| i16::try_from(raw / 10).ok());
            Some(InMotionV2Message::RealTime {
                voltage_mv,
                current_ma,
                speed_milli_kph,
                battery_pct,
                pitch_mdeg,
                roll_mdeg,
                controller_temp_mc,
                pwm_permille,
            })
        }
        0x06 => {
            if p.len() < 9 {
                return None;
            }
            let odometer_metres = wire::le_u32(p, 1)?;
            let trip_metres = wire::le_u32(p, 5)?;
            Some(InMotionV2Message::TotalStats {
                odometer_metres,
                trip_metres,
            })
        }
        _ => None,
    }
}

/// Read-only `InMotion` V2 protocol codec for [`crate::protocols::GenericReadOnlySession`].
#[derive(Clone, Debug, Default)]
pub struct InMotionV2Codec {
    decoder: InMotionV2FrameDecoder,
    last_model: Option<InMotionV2Model>,
    last_serial: Option<String>,
}

impl InMotionV2Codec {
    /// Returns the most recently decoded model identity, if any.
    #[must_use]
    pub const fn last_model(&self) -> Option<InMotionV2Model> {
        self.last_model
    }

    /// Returns the most recently decoded serial number, if any.
    #[must_use]
    pub fn last_serial(&self) -> Option<&str> {
        self.last_serial.as_deref()
    }
}

impl ReadOnlyProtocolCodec for InMotionV2Codec {
    fn protocol_id(&self) -> &'static str {
        "inmotion-v2"
    }

    fn display_name(&self) -> &'static str {
        "InMotion V2 EUC"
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

    fn reset(&mut self) {
        self.decoder.reset();
        self.last_model = None;
        self.last_serial = None;
    }

    fn ingest_notification(
        &mut self,
        channel: GattChannel,
        _service: Option<GattChannel>,
        bytes: &[u8],
        monotonic_ms: MonotonicTimestamp,
        output: &mut Vec<SessionOutput>,
    ) {
        if channel != INMOTION_V2_NOTIFY_CHANNEL {
            return;
        }
        for frame in self.decoder.push(bytes) {
            let Some(message) = decode_message(&frame) else {
                continue;
            };
            match message {
                InMotionV2Message::ModelIdentity(model) => {
                    self.last_model = Some(model);
                }
                InMotionV2Message::SerialNumber(serial) => {
                    self.last_serial = Some(serial);
                }
                InMotionV2Message::RealTime {
                    voltage_mv,
                    current_ma,
                    speed_milli_kph,
                    battery_pct,
                    pitch_mdeg,
                    roll_mdeg,
                    controller_temp_mc,
                    pwm_permille,
                } => {
                    let mut delta = TelemetryDelta::empty(monotonic_ms);
                    delta.voltage = Some(source_verified(Voltage::from_millivolts(voltage_mv)));
                    delta.battery_current = Some(source_verified(if current_ma >= 0 {
                        BatteryCurrent::current_out(current_ma.unsigned_abs())
                    } else {
                        BatteryCurrent::current_in(current_ma.unsigned_abs())
                    }));
                    delta.speed = Some(source_verified(Speed::from_milli_kmh(speed_milli_kph)));
                    if let Some(pct) = battery_pct.and_then(BatteryLevel::try_from_percent) {
                        delta.battery_level_reported = Some(source_verified(pct));
                    }
                    delta.pitch = Some(source_verified(Angle::from_millidegrees(pitch_mdeg)));
                    delta.roll = Some(source_verified(Angle::from_millidegrees(roll_mdeg)));
                    delta.controller_temperature = Some(source_verified(
                        Temperature::from_millicelsius(controller_temp_mc),
                    ));
                    if let Some(permille) = pwm_permille {
                        delta.pwm = TelemetryFieldUpdate::Set(source_verified(
                            DutyCycle::from_permille(permille),
                        ));
                    }
                    output.push(SessionOutput::Event(DeviceEvent::Telemetry(delta)));
                }
                InMotionV2Message::TotalStats {
                    odometer_metres,
                    trip_metres,
                } => {
                    let mut delta = TelemetryDelta::empty(monotonic_ms);
                    delta.distance = Some(source_verified(Distance::from_millimetres(
                        u64::from(odometer_metres).saturating_mul(1_000),
                    )));
                    delta.trip_distance = Some(source_verified(Distance::from_millimetres(
                        u64::from(trip_metres).saturating_mul(1_000),
                    )));
                    output.push(SessionOutput::Event(DeviceEvent::Telemetry(delta)));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{assert_streaming_codec_matrix, collect_codec_events};

    fn realtime_frame_with_escape_bytes() -> Vec<u8> {
        // Deliberately include 0xAA and 0xA5 inside the payload to exercise escaping.
        let mut payload = vec![0x04];
        // Voltage = 0x29AA (10666 centi-V = 106.66 V) -> contains 0xAA!
        payload.extend_from_slice(&0x29aa_u16.to_le_bytes());
        // Current = 0x01A5 (421 centi-A = 4.21 A) -> contains 0xA5!
        payload.extend_from_slice(&0x01a5_i16.to_le_bytes());
        // Speed = 3200 centi-km/h (32.00 km/h)
        payload.extend_from_slice(&3200_i16.to_le_bytes());
        // Battery = 85 %
        payload.push(85);
        // Pitch = -150 (-1.50 deg), Roll = 200 (2.00 deg)
        payload.extend_from_slice(&(-150_i16).to_le_bytes());
        payload.extend_from_slice(&200_i16.to_le_bytes());
        // Controller temp = 3850 (38.50 C)
        payload.extend_from_slice(&3850_i16.to_le_bytes());
        // PWM = 4250 (42.5 % -> 425 permille)
        payload.extend_from_slice(&4250_u16.to_le_bytes());

        InMotionV2Frame {
            flag: 0x14,
            payload,
        }
        .encode()
        .expect("encode realtime frame")
    }

    #[test]
    fn inmotion_v2_passes_streaming_matrix_and_split_escape_boundaries() {
        let valid = realtime_frame_with_escape_bytes();
        let mut corrupt = valid.clone();
        if let Some(last) = corrupt.last_mut() {
            *last ^= 0x01;
        }

        let events = assert_streaming_codec_matrix::<InMotionV2Codec>(
            INMOTION_V2_NOTIFY_CHANNEL,
            Some(INMOTION_V2_SERVICE_CHANNEL),
            &valid,
            &corrupt,
        );
        let Some(DeviceEvent::Telemetry(delta)) = events.first() else {
            panic!("expected telemetry delta");
        };
        assert_eq!(
            delta.voltage.map(|v| v.value.as_millivolts()),
            Some(106_660)
        );
        assert_eq!(
            delta.battery_level_reported.map(|b| b.value.as_percent()),
            Some(85)
        );

        // Explicitly split right after every 0xA5 escape prefix across chunk boundaries.
        let escape_positions: Vec<usize> = valid
            .iter()
            .enumerate()
            .skip(2)
            .filter_map(|(i, &b)| (b == ESCAPE_BYTE).then_some(i))
            .collect();
        assert_ne!(
            escape_positions.len(),
            0,
            "fixture must contain 0xA5 escapes"
        );
        for pos in escape_positions {
            let split_at = pos + 1;
            let split_events = collect_codec_events(
                &mut InMotionV2Codec::default(),
                INMOTION_V2_NOTIFY_CHANNEL,
                Some(INMOTION_V2_SERVICE_CHANNEL),
                &[&valid[..split_at], &valid[split_at..]],
            );
            assert_eq!(
                split_events, events,
                "split escape across boundary at {split_at} must decode identically"
            );
        }
    }

    #[test]
    fn inmotion_v2_decodes_identity_and_preserves_unknown_model_ids() {
        let v14 = InMotionV2Frame {
            flag: 0x11,
            payload: vec![0x82, 0x01, 0x00, 0x09, 0x02],
        }
        .encode()
        .expect("encode v14");
        let unknown = InMotionV2Frame {
            flag: 0x11,
            payload: vec![0x82, 0x01, 0x00, 0x55, 0x01],
        }
        .encode()
        .expect("encode unknown");
        let mut serial_payload = vec![0x82, 0x02];
        serial_payload.extend_from_slice(b"IMV14A202600001234567");
        let serial = InMotionV2Frame {
            flag: 0x11,
            payload: serial_payload,
        }
        .encode()
        .expect("encode serial");

        let mut codec = InMotionV2Codec::default();
        let mut out = Vec::new();
        codec.ingest_notification(
            INMOTION_V2_NOTIFY_CHANNEL,
            Some(INMOTION_V2_SERVICE_CHANNEL),
            &v14,
            MonotonicTimestamp::new(10),
            &mut out,
        );
        assert_eq!(
            codec.last_model(),
            Some(InMotionV2Model::V14 { variant: 2 })
        );

        codec.ingest_notification(
            INMOTION_V2_NOTIFY_CHANNEL,
            Some(INMOTION_V2_SERVICE_CHANNEL),
            &unknown,
            MonotonicTimestamp::new(20),
            &mut out,
        );
        assert_eq!(
            codec.last_model(),
            Some(InMotionV2Model::Unknown {
                model_id: 0x55,
                variant: 1
            })
        );

        codec.ingest_notification(
            INMOTION_V2_NOTIFY_CHANNEL,
            Some(INMOTION_V2_SERVICE_CHANNEL),
            &serial,
            MonotonicTimestamp::new(30),
            &mut out,
        );
        assert_eq!(codec.last_serial(), Some("IMV14A202600001234567"));
    }

    #[test]
    fn inmotion_v2_rejects_vesc_m365_tenways_and_inmotion_v1() {
        let vesc = [0x02, 0x01, 0x00, 0x00, 0x00, 0x03];
        let m365 = [0x55, 0xaa, 0x03, 0x20, 0x01, 0x10, 0x0e, 0xbd, 0xff];
        let tenways = [0x52, 0x02, 0x07, 0x03, 0xf3, 0x6d, 0x45];
        let v1_like = [
            0xaa, 0xaa, 0x13, 0x01, 0x55, 0x0f, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x08, 0x05, 0x00, 0x00, 0x76, 0x55, 0x55,
        ];
        let mut codec = InMotionV2Codec::default();
        let mut out = Vec::new();
        for foreign in [&vesc[..], &m365[..], &tenways[..], &v1_like[..]] {
            codec.ingest_notification(
                INMOTION_V2_NOTIFY_CHANNEL,
                Some(INMOTION_V2_SERVICE_CHANNEL),
                foreign,
                MonotonicTimestamp::new(10),
                &mut out,
            );
        }
        assert_eq!(out.len(), 0);
    }
}
