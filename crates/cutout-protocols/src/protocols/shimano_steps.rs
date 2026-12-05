//! Clean-room, read-only `Shimano` STEPS / EW-EN100 ebike BLE telemetry codec.
//!
//! Wire contract:
//! - Service `000018ef-5348-494d-414e-4f5f424c4500`, notify `00002ac1-5348-494d-414e-4f5f424c4500`.
//! - 10-byte live message: mode at offset 1 (`0..=4`), speed LE u16 at offset 2 (`0.1 km/h`),
//!   assist level at offset 4, cadence at offset 5.
//! - 17-byte drivetrain message: gear index at offset 5.
//! - Because no application magic/CRC exists, two independently received valid 10-byte messages
//!   with mode in `0..=4` on the full bound service/characteristic are required for corroboration.

use cutout_core::{
    Capabilities, DeviceEvent, GattChannel, MonotonicTimestamp, SessionOutput, Speed,
    TelemetryDelta, VehicleKind,
};

use crate::protocols::{ProtocolEndpointRole, ReadOnlyProtocolCodec, source_verified, wire};

/// `Shimano` STEPS / EW-EN100 custom BLE service UUID (`000018ef-5348-494d-414e-4f5f424c4500`).
pub const SHIMANO_STEPS_SERVICE_CHANNEL: GattChannel = GattChannel::from_bytes([
    0x00, 0x00, 0x18, 0xef, 0x53, 0x48, 0x49, 0x4d, 0x41, 0x4e, 0x4f, 0x5f, 0x42, 0x4c, 0x45, 0x00,
]);

/// `Shimano` STEPS / EW-EN100 notify characteristic UUID (`00002ac1-5348-494d-414e-4f5f424c4500`).
pub const SHIMANO_STEPS_NOTIFY_CHANNEL: GattChannel = GattChannel::from_bytes([
    0x00, 0x00, 0x2a, 0xc1, 0x53, 0x48, 0x49, 0x4d, 0x41, 0x4e, 0x4f, 0x5f, 0x42, 0x4c, 0x45, 0x00,
]);

const SUBSCRIBE_CHANNELS: &[GattChannel] = &[SHIMANO_STEPS_NOTIFY_CHANNEL];

/// Valid `Shimano` STEPS assist mode values (`0..=4`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ShimanoAssistMode {
    /// Mode 0: Off.
    Off,
    /// Mode 1: Eco.
    Eco,
    /// Mode 2: Trail.
    Trail,
    /// Mode 3: Boost.
    Boost,
    /// Mode 4: Walk assist.
    Walk,
}

impl ShimanoAssistMode {
    #[must_use]
    const fn from_byte(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Off),
            1 => Some(Self::Eco),
            2 => Some(Self::Trail),
            3 => Some(Self::Boost),
            4 => Some(Self::Walk),
            _ => None,
        }
    }
}

/// Decoded `Shimano` STEPS notification payload (10-byte live or 17-byte gear message).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ShimanoStepsMessage {
    /// 10-byte primary telemetry notification.
    Live {
        /// Assist mode (`0..=4`).
        mode: ShimanoAssistMode,
        /// Wheel speed in `0.1 km/h`.
        speed_deci_kph: u16,
        /// Raw assist bar/level byte at offset 4.
        assist_raw: u8,
        /// Cadence in RPM at offset 5.
        cadence_rpm: u8,
    },
    /// 17-byte Di2 / electronic gear notification.
    Gear {
        /// Selected gear index at offset 5.
        gear: u8,
    },
}

/// Decodes one `Shimano` STEPS notification strictly validating exact lengths (10 or 17 bytes)
/// and valid mode range (`0..=4`).
#[must_use]
pub fn decode_notification(bytes: &[u8]) -> Option<ShimanoStepsMessage> {
    match bytes.len() {
        10 => {
            let mode = ShimanoAssistMode::from_byte(*bytes.get(1)?)?;
            let speed_deci_kph = wire::le_u16(bytes, 2)?;
            let assist_raw = *bytes.get(4)?;
            let cadence_rpm = *bytes.get(5)?;
            Some(ShimanoStepsMessage::Live {
                mode,
                speed_deci_kph,
                assist_raw,
                cadence_rpm,
            })
        }
        17 => Some(ShimanoStepsMessage::Gear {
            gear: *bytes.get(5)?,
        }),
        _ => None,
    }
}

/// Read-only `Shimano` STEPS / EW-EN100 ebike protocol codec with 2-frame corroboration tracking.
#[derive(Clone, Debug, Default)]
pub struct ShimanoStepsCodec {
    valid_live_frames: u32,
    last_mode: Option<ShimanoAssistMode>,
    last_cadence_rpm: Option<u8>,
    last_gear: Option<u8>,
}

impl ShimanoStepsCodec {
    /// Returns `true` once at least two valid 10-byte live messages with mode `0..=4` have arrived.
    #[must_use]
    pub const fn is_corroborated(&self) -> bool {
        self.valid_live_frames >= 2
    }

    /// Returns the most recently observed assist mode, if any.
    #[must_use]
    pub const fn last_mode(&self) -> Option<ShimanoAssistMode> {
        self.last_mode
    }

    /// Returns the most recently observed cadence in RPM, if any.
    #[must_use]
    pub const fn last_cadence_rpm(&self) -> Option<u8> {
        self.last_cadence_rpm
    }

    /// Returns the most recently observed gear index from 17-byte messages, if any.
    #[must_use]
    pub const fn last_gear(&self) -> Option<u8> {
        self.last_gear
    }
}

impl ReadOnlyProtocolCodec for ShimanoStepsCodec {
    fn protocol_id(&self) -> &'static str {
        "shimano-steps"
    }

    fn display_name(&self) -> &'static str {
        "Shimano STEPS / EW-EN100 Ebike"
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

    fn is_corroborated(&self) -> bool {
        Self::is_corroborated(self)
    }

    fn reset(&mut self) {
        self.valid_live_frames = 0;
        self.last_mode = None;
        self.last_cadence_rpm = None;
        self.last_gear = None;
    }

    fn ingest_notification(
        &mut self,
        channel: GattChannel,
        service: Option<GattChannel>,
        bytes: &[u8],
        monotonic_ms: MonotonicTimestamp,
        output: &mut Vec<SessionOutput>,
    ) {
        if channel != SHIMANO_STEPS_NOTIFY_CHANNEL {
            return;
        }
        if let Some(svc) = service
            && svc != SHIMANO_STEPS_SERVICE_CHANNEL
        {
            return;
        }
        let Some(message) = decode_notification(bytes) else {
            return;
        };
        match message {
            ShimanoStepsMessage::Live {
                mode,
                speed_deci_kph,
                cadence_rpm,
                ..
            } => {
                self.valid_live_frames = self.valid_live_frames.saturating_add(1);
                self.last_mode = Some(mode);
                self.last_cadence_rpm = Some(cadence_rpm);
                let mut delta = TelemetryDelta::empty(monotonic_ms);
                delta.speed = Some(source_verified(Speed::from_deci_kmh(i32::from(
                    speed_deci_kph,
                ))));
                output.push(SessionOutput::Event(DeviceEvent::Telemetry(delta)));
            }
            ShimanoStepsMessage::Gear { gear } => {
                self.last_gear = Some(gear);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shimano_steps_corroborates_on_two_live_frames_and_rejects_unmapped_modes() {
        let mut live1 = [0_u8; 10];
        live1[1] = 2; // Trail
        live1[2..4].copy_from_slice(&234_u16.to_le_bytes()); // 23.4 km/h
        live1[4] = 3;
        live1[5] = 78;

        let mut bad_mode = live1;
        bad_mode[1] = 9; // unmapped mode must be rejected

        let mut gear17 = [0_u8; 17];
        gear17[5] = 7;

        let mut codec = ShimanoStepsCodec::default();
        let mut out = Vec::new();
        assert!(!codec.is_corroborated());

        codec.ingest_notification(
            SHIMANO_STEPS_NOTIFY_CHANNEL,
            Some(SHIMANO_STEPS_SERVICE_CHANNEL),
            &bad_mode,
            MonotonicTimestamp::new(10),
            &mut out,
        );
        assert_eq!(out.len(), 0);
        assert!(!codec.is_corroborated());

        codec.ingest_notification(
            SHIMANO_STEPS_NOTIFY_CHANNEL,
            Some(SHIMANO_STEPS_SERVICE_CHANNEL),
            &live1,
            MonotonicTimestamp::new(20),
            &mut out,
        );
        assert!(!codec.is_corroborated());

        // Stationary zero-speed second frame still counts toward corroboration.
        let mut live_zero = [0_u8; 10];
        live_zero[1] = 0; // Off, speed 0.0 km/h
        codec.ingest_notification(
            SHIMANO_STEPS_NOTIFY_CHANNEL,
            Some(SHIMANO_STEPS_SERVICE_CHANNEL),
            &live_zero,
            MonotonicTimestamp::new(30),
            &mut out,
        );
        assert!(codec.is_corroborated());
        assert_eq!(codec.last_mode(), Some(ShimanoAssistMode::Off));

        codec.ingest_notification(
            SHIMANO_STEPS_NOTIFY_CHANNEL,
            Some(SHIMANO_STEPS_SERVICE_CHANNEL),
            &gear17,
            MonotonicTimestamp::new(40),
            &mut out,
        );
        assert_eq!(codec.last_gear(), Some(7));
    }
}
