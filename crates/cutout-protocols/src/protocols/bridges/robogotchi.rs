//! Clean-room, read-only `FreeSK8` / `Robogotchi` BLE telemetry bridge & logger codec.
//!
//! Wire contract:
//! - Standard Nordic UART (`6e400001-...`, write `0002`, notify `0003`) carries pass-through
//!   VESC `02`/`03` traffic; `Robogotchi` logger/bridge metadata uses dedicated characteristics
//!   (`6e400004-...` / `6e400005-...`) with `0x0D` start / `0x0A` end delimited frames.
//! - Bridge separation: logger framing is strictly demultiplexed from raw VESC NUS streams so
//!   buffers never cross-contaminate, and `ProtocolEndpointRole::Bridge` never infers `VehicleKind`.

use cutout_core::{
    Capabilities, DeviceEvent, GattChannel, MonotonicTimestamp, SessionOutput, TelemetryDelta,
    VehicleKind, Voltage,
};

use crate::protocols::{ProtocolEndpointRole, ReadOnlyProtocolCodec, source_verified, wire};

/// Nordic UART / `FreeSK8` service UUID hosting both pass-through VESC and `Robogotchi` logger chars.
pub const ROBOGOTCHI_SERVICE_CHANNEL: GattChannel = GattChannel::from_bytes([
    0x6e, 0x40, 0x00, 0x01, 0xb5, 0xa3, 0xf3, 0x93, 0xe0, 0xa9, 0xe5, 0x0e, 0x24, 0xdc, 0xca, 0x9e,
]);

/// `Robogotchi` logger write characteristic UUID (`6e400004-...`).
pub const ROBOGOTCHI_LOGGER_WRITE_CHANNEL: GattChannel = GattChannel::from_bytes([
    0x6e, 0x40, 0x00, 0x04, 0xb5, 0xa3, 0xf3, 0x93, 0xe0, 0xa9, 0xe5, 0x0e, 0x24, 0xdc, 0xca, 0x9e,
]);

/// `Robogotchi` logger notify characteristic UUID (`6e400005-...`).
pub const ROBOGOTCHI_LOGGER_NOTIFY_CHANNEL: GattChannel = GattChannel::from_bytes([
    0x6e, 0x40, 0x00, 0x05, 0xb5, 0xa3, 0xf3, 0x93, 0xe0, 0xa9, 0xe5, 0x0e, 0x24, 0xdc, 0xca, 0x9e,
]);

const SUBSCRIBE_CHANNELS: &[GattChannel] = &[ROBOGOTCHI_LOGGER_NOTIFY_CHANNEL];
const FRAME_START: u8 = 0x0d;
const FRAME_END: u8 = 0x0a;
const MAX_FRAME_BODY: usize = 256;

/// Validated `0x0D ... 0x0A` `Robogotchi` logger frame.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RobogotchiFrame {
    /// Logger protocol version byte.
    pub version: u8,
    /// Logger message type byte.
    pub msg_type: u8,
    /// Payload bytes between `[version, msg_type]` and `0x0A`.
    pub payload: Vec<u8>,
}

impl RobogotchiFrame {
    /// Encodes a `Robogotchi` logger frame (`0x0D version msg_type payload... 0x0A`).
    #[must_use]
    pub fn encode(&self) -> Option<Vec<u8>> {
        if self.payload.len().saturating_add(2) > MAX_FRAME_BODY
            || self.version == FRAME_START
            || self.version == FRAME_END
            || self.msg_type == FRAME_START
            || self.msg_type == FRAME_END
            || self.payload.contains(&FRAME_START)
            || self.payload.contains(&FRAME_END)
        {
            return None;
        }
        let mut frame = Vec::with_capacity(self.payload.len().saturating_add(4));
        frame.push(FRAME_START);
        frame.push(self.version);
        frame.push(self.msg_type);
        frame.extend_from_slice(&self.payload);
        frame.push(FRAME_END);
        Some(frame)
    }
}

/// Bounded streaming decoder for `0x0D ... 0x0A` `Robogotchi` logger frames.
#[derive(Clone, Debug, Default)]
pub struct RobogotchiFrameDecoder {
    in_frame: bool,
    body: Vec<u8>,
}

impl RobogotchiFrameDecoder {
    /// Discards buffered partial bytes.
    pub fn reset(&mut self) {
        self.in_frame = false;
        self.body.clear();
    }

    /// Feeds raw notification bytes from the logger channel and extracts complete frames.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<RobogotchiFrame> {
        let mut out = Vec::new();
        for &b in bytes {
            if b == FRAME_START {
                self.in_frame = true;
                self.body.clear();
            } else if self.in_frame {
                if b == FRAME_END {
                    if self.body.len() >= 2
                        && let Some(&version) = self.body.first()
                        && let Some(&msg_type) = self.body.get(1)
                        && let Some(payload) = self.body.get(2..)
                    {
                        out.push(RobogotchiFrame {
                            version,
                            msg_type,
                            payload: payload.to_vec(),
                        });
                    }
                    self.reset();
                } else if self.body.len() < MAX_FRAME_BODY {
                    self.body.push(b);
                } else {
                    self.reset();
                }
            }
        }
        out
    }
}

/// Decoded `Robogotchi` bridge metadata message.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RobogotchiMessage {
    /// Bridge firmware version & logging state (`msg_type == 0x01`).
    Status {
        /// Firmware major version.
        fw_major: u8,
        /// Firmware minor version.
        fw_minor: u8,
        /// Firmware patch version.
        fw_patch: u8,
        /// Whether SD/flash ride logging is currently active.
        logging_active: bool,
        /// Optional bridge supply / pack voltage in millivolts when reported.
        supply_mv: Option<i32>,
    },
    /// Unrecognized logger message type retained as raw bridge evidence.
    Raw {
        /// Protocol version byte.
        version: u8,
        /// Raw message type byte.
        msg_type: u8,
        /// Raw payload bytes.
        payload: Vec<u8>,
    },
}

/// Decodes a validated [`RobogotchiFrame`] into typed bridge metadata.
#[must_use]
pub fn decode_message(frame: &RobogotchiFrame) -> RobogotchiMessage {
    if frame.msg_type == 0x01 && frame.payload.len() >= 4 {
        let fw_major = frame.payload.first().copied().unwrap_or(0);
        let fw_minor = frame.payload.get(1).copied().unwrap_or(0);
        let fw_patch = frame.payload.get(2).copied().unwrap_or(0);
        let logging_active = frame.payload.get(3).copied().unwrap_or(0) != 0;
        let supply_mv = wire::be_u16(&frame.payload, 4)
            .filter(|&v| v > 0)
            .map(|v| i32::from(v).saturating_mul(10));
        return RobogotchiMessage::Status {
            fw_major,
            fw_minor,
            fw_patch,
            logging_active,
            supply_mv,
        };
    }
    RobogotchiMessage::Raw {
        version: frame.version,
        msg_type: frame.msg_type,
        payload: frame.payload.clone(),
    }
}

/// Read-only `FreeSK8` / `Robogotchi` BLE bridge codec.
#[derive(Clone, Debug, Default)]
pub struct RobogotchiCodec {
    decoder: RobogotchiFrameDecoder,
    last_firmware: Option<(u8, u8, u8)>,
    logging_active: Option<bool>,
}

impl RobogotchiCodec {
    /// Returns the most recently observed `Robogotchi` bridge firmware tuple `(major, minor, patch)`.
    #[must_use]
    pub const fn last_firmware(&self) -> Option<(u8, u8, u8)> {
        self.last_firmware
    }

    /// Returns whether the bridge reported active logging.
    #[must_use]
    pub const fn logging_active(&self) -> Option<bool> {
        self.logging_active
    }
}

impl ReadOnlyProtocolCodec for RobogotchiCodec {
    fn protocol_id(&self) -> &'static str {
        "robogotchi-bridge"
    }

    fn display_name(&self) -> &'static str {
        "FreeSK8 / Robogotchi BLE Bridge"
    }

    fn endpoint_role(&self) -> ProtocolEndpointRole {
        ProtocolEndpointRole::Bridge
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
        self.last_firmware = None;
        self.logging_active = None;
    }

    fn ingest_notification(
        &mut self,
        channel: GattChannel,
        _service: Option<GattChannel>,
        bytes: &[u8],
        monotonic_ms: MonotonicTimestamp,
        output: &mut Vec<SessionOutput>,
    ) {
        // Strictly ignore NUS VESC pass-through (0003) so bridge and VESC streams never collide.
        if channel != ROBOGOTCHI_LOGGER_NOTIFY_CHANNEL {
            return;
        }
        for frame in self.decoder.push(bytes) {
            if let RobogotchiMessage::Status {
                fw_major,
                fw_minor,
                fw_patch,
                logging_active,
                supply_mv,
            } = decode_message(&frame)
            {
                self.last_firmware = Some((fw_major, fw_minor, fw_patch));
                self.logging_active = Some(logging_active);
                if let Some(mv) = supply_mv {
                    let mut delta = TelemetryDelta::empty(monotonic_ms);
                    delta.voltage = Some(source_verified(Voltage::from_millivolts(mv)));
                    output.push(SessionOutput::Event(DeviceEvent::Telemetry(delta)));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::assert_streaming_codec_matrix;

    #[test]
    fn robogotchi_status_passes_streaming_matrix_and_ignores_vesc_nus_channel() {
        let valid = RobogotchiFrame {
            version: 1,
            msg_type: 0x01,
            payload: vec![0, 11, 2, 1, 0x13, 0x88], // fw 0.11.2, logging=true, 50.00 V
        }
        .encode()
        .expect("encode status");
        // Corrupt frame: missing msg_type / empty body between 0x0D and 0x0A
        let corrupt = [0x0d, 0x01, 0x0a];

        let events = assert_streaming_codec_matrix::<RobogotchiCodec>(
            ROBOGOTCHI_LOGGER_NOTIFY_CHANNEL,
            Some(ROBOGOTCHI_SERVICE_CHANNEL),
            &valid,
            &corrupt,
        );
        assert_eq!(events.len(), 1);

        // VESC frame arriving on NUS 0003 must not contaminate Robogotchi's logger decoder.
        let nus_notify = GattChannel::from_bytes([
            0x6e, 0x40, 0x00, 0x03, 0xb5, 0xa3, 0xf3, 0x93, 0xe0, 0xa9, 0xe5, 0x0e, 0x24, 0xdc,
            0xca, 0x9e,
        ]);
        let mut codec = RobogotchiCodec::default();
        let mut out = Vec::new();
        codec.ingest_notification(
            nus_notify,
            Some(ROBOGOTCHI_SERVICE_CHANNEL),
            &valid,
            MonotonicTimestamp::new(10),
            &mut out,
        );
        assert_eq!(out.len(), 0);
        assert_eq!(codec.last_firmware(), None);
        assert_eq!(codec.endpoint_role(), ProtocolEndpointRole::Bridge);
        assert_eq!(codec.inherent_vehicle_kind(), None);
    }
}
