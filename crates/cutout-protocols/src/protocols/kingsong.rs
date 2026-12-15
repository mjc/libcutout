//! Clean-room, read-only `KingSong` EUC telemetry and identity protocol.
//!
//! Wire contract:
//! - Channel: shared Bluetooth-base `FFE0` / `FFE1` (`0000ffe0-...` / `0000ffe1-...`).
//! - Envelope: fixed 20 bytes: `[0..2] = AA 55`, payload `[2..16]`, operation/response
//!   discriminator at byte 16, byte `17 = 0x14`, trailer `[18..20]` is either the
//!   fixed `5A 5A` trailer or big-endian `CRC16/XMODEM` over bytes `[2..18]`.
//! - Allocation-free hot path using [`BoundedStreamBuffer`] and inline [`ArrayString`].

use arrayvec::ArrayString;
use cutout_core::{
    BatteryCurrent, Capabilities, ChargeMode, CommandKind, DeviceEvent, Distance, FirmwareInfo,
    GattChannel, Measured, MonotonicTimestamp, RawFieldValue, ReadOnlyResponse, SessionOutput,
    Speed, TelemetryDelta, Temperature, TransportAction, VehicleKind, Voltage, WriteMode,
    WritePayload,
};

use crate::protocols::{
    ProtocolEndpointRole, ReadOnlyProtocolCodec, bounded_array_string,
    current_from_positive_discharge_ma, source_verified,
    stream::{BoundedStreamBuffer, FrameScan},
    wire,
};
use crate::wire_crc::crc16_xmodem;
use crate::{NotificationBufferState, SHARED_FFE0_SERVICE_CHANNEL, SHARED_FFE1_DATA_CHANNEL};

/// Shared Bluetooth-base `FFE0` service UUID used by `KingSong` wheels.
pub const KINGSONG_SERVICE_CHANNEL: GattChannel = SHARED_FFE0_SERVICE_CHANNEL;

/// Shared Bluetooth-base `FFE1` notify/write characteristic UUID used by `KingSong` wheels.
pub const KINGSONG_DATA_CHANNEL: GattChannel = SHARED_FFE1_DATA_CHANNEL;

const SUBSCRIBE_CHANNELS: &[GattChannel] = &[KINGSONG_DATA_CHANNEL];
const FRAME_LEN: usize = 20;
const HEADER: [u8; 2] = [0xaa, 0x55];
const FIXED_MARKER: u8 = 0x14;
const FIXED_TRAILER: [u8; 2] = [0x5a, 0x5a];
const MAX_BUFFER_LEN: usize = 256;

/// Which trailer check validated a 20-byte `KingSong` frame.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KingSongIntegrity {
    /// Fixed `[0x5A, 0x5A]` trailer at bytes `18..20`.
    FixedTrailer,
    /// Big-endian `CRC16/XMODEM` over bytes `2..18` matched bytes `18..20`.
    Crc16Xmodem,
}

/// Validated 20-byte `KingSong` wire frame.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct KingSongFrame {
    /// Operation or response discriminator at byte 16.
    pub frame_type: u8,
    /// Raw 14-byte payload from bytes `2..16`.
    pub payload: [u8; 14],
    /// Raw trailing bytes `17..20` preserved for serial/region diagnostics.
    pub raw_tail: [u8; 3],
    /// Which integrity check matched bytes `18..20`.
    pub integrity: KingSongIntegrity,
}

impl KingSongFrame {
    /// Parses one complete 20-byte `KingSong` frame.
    #[must_use]
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() != FRAME_LEN || bytes.get(0..2) != Some(&HEADER[..]) {
            return None;
        }
        let frame_type = *bytes.get(16)?;
        if *bytes.get(17)? != FIXED_MARKER {
            return None;
        }
        let trailer = bytes.get(18..20)?;
        let expected_crc = crc16_xmodem(bytes.get(2..18)?).to_be_bytes();
        let integrity = if trailer == expected_crc {
            KingSongIntegrity::Crc16Xmodem
        } else if trailer == FIXED_TRAILER {
            KingSongIntegrity::FixedTrailer
        } else {
            return None;
        };

        Some(Self {
            frame_type,
            payload: bytes.get(2..16)?.try_into().ok()?,
            raw_tail: bytes.get(17..20)?.try_into().ok()?,
            integrity,
        })
    }

    /// Builds a read-only 20-byte `KingSong` query frame with the standard `5A 5A` trailer.
    #[must_use]
    pub const fn encode_read_query(discriminator: u8) -> [u8; FRAME_LEN] {
        let mut frame = [0_u8; FRAME_LEN];
        frame[0] = 0xaa;
        frame[1] = 0x55;
        frame[16] = discriminator;
        frame[17] = FIXED_MARKER;
        frame[18] = 0x5a;
        frame[19] = 0x5a;
        frame
    }
}

/// Allocation-free streaming reassembler for 20-byte `KingSong` frames over `FFE1`.
#[derive(Clone, Debug, Default)]
pub struct KingSongFrameDecoder {
    buffer: BoundedStreamBuffer<MAX_BUFFER_LEN>,
}

impl KingSongFrameDecoder {
    /// Discards any buffered partial bytes.
    pub fn reset(&mut self) {
        self.buffer.reset();
    }

    /// Returns whether partial bytes remain buffered.
    #[must_use]
    pub fn buffer_state(&self) -> NotificationBufferState {
        self.buffer.buffer_state()
    }

    /// Feeds raw notification bytes and delivers each validated frame without allocating.
    pub fn feed_bytes(&mut self, bytes: &[u8], on_frame: impl FnMut(KingSongFrame)) {
        self.buffer.feed_with_magic(
            bytes,
            &HEADER,
            |buf| {
                if buf.len() < FRAME_LEN {
                    return FrameScan::NeedMore;
                }
                match buf.get(..FRAME_LEN).and_then(KingSongFrame::decode) {
                    Some(frame) => FrameScan::Complete {
                        frame,
                        consumed: FRAME_LEN,
                    },
                    None => FrameScan::Invalid,
                }
            },
            on_frame,
        );
    }
}

/// Decoded `0xA9` live telemetry payload using typed `cutout_core` domain units.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct KingSongLiveTelemetry {
    /// Pack voltage.
    pub voltage: Voltage,
    /// Wheel speed.
    pub speed: Speed,
    /// Total odometer distance.
    pub odometer: Distance,
    /// Battery current with discharge/regen polarity.
    pub current: BatteryCurrent,
    /// Controller temperature.
    pub temperature: Temperature,
    /// Raw ride/pedal mode byte at payload offset 12 (frame offset 14).
    pub ride_mode_raw: u8,
}

/// Decoded `0xB9` secondary telemetry payload using typed `cutout_core` domain units.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct KingSongSecondaryTelemetry {
    /// Trip distance.
    pub trip: Distance,
    /// Uptime in seconds.
    pub uptime_secs: u16,
    /// Recorded top speed.
    pub top_speed: Speed,
    /// Cooling fan active flag.
    pub fan_active: bool,
    /// Charging state.
    pub charge_mode: ChargeMode,
    /// Optional motor temperature when non-zero.
    pub motor_temperature: Option<Temperature>,
}

/// Raw `0xB3` serial evidence preserved intact until capture confirms per-region slicing.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct KingSongSerialEvidence {
    /// Raw payload bytes `2..16`.
    pub raw_primary: [u8; 14],
    /// Raw tail bytes `17..20`.
    pub raw_tail: [u8; 3],
    /// Region hint byte at frame offset 15 (payload offset 13).
    pub region_byte: u8,
}

/// Read-only `0xA4` speed alarm / tiltback thresholds in km/h.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct KingSongSpeedAlarms {
    /// First speed alarm in km/h.
    pub alarm1_kph: u8,
    /// Second speed alarm in km/h.
    pub alarm2_kph: u8,
    /// Third speed alarm in km/h.
    pub alarm3_kph: u8,
    /// Tiltback speed in km/h.
    pub tiltback_kph: u8,
}

/// Semantic `KingSong` response message decoded from a validated 20-byte frame.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KingSongMessage {
    /// `0xA9` primary live telemetry.
    Live(KingSongLiveTelemetry),
    /// `0xB9` secondary telemetry (trip, fan, charging, motor temp).
    Secondary(KingSongSecondaryTelemetry),
    /// `0xB3` raw serial evidence.
    Serial(KingSongSerialEvidence),
    /// `0xBB` ASCII model/name banner stored inline.
    ModelBanner(ArrayString<14>),
    /// `0xA4` read-only speed alarm / tiltback readback.
    SpeedAlarms(KingSongSpeedAlarms),
    /// Smart BMS or diagnostic page retained as typed raw evidence.
    DiagnosticPage {
        /// Response discriminator byte.
        frame_type: u8,
        /// Raw 14-byte page payload.
        payload: [u8; 14],
    },
}

/// Decodes a validated [`KingSongFrame`] into a typed [`KingSongMessage`].
#[must_use]
pub fn decode_message(frame: &KingSongFrame) -> Option<KingSongMessage> {
    let p = &frame.payload;
    match frame.frame_type {
        0xa9 => {
            let voltage =
                Voltage::from_millivolts(i32::from(wire::le_u16(p, 0)?).saturating_mul(10));
            let speed = Speed::from_milli_kmh(i32::from(wire::le_i16(p, 2)?).saturating_mul(10));
            let odometer =
                Distance::from_millimetres(u64::from(mixed_word_u32(p, 4)?).saturating_mul(1_000));
            let current = current_from_positive_discharge_ma(
                i32::from(wire::le_i16(p, 8)?).saturating_mul(10),
            );
            let temperature =
                Temperature::from_millicelsius(i32::from(wire::le_i16(p, 10)?).saturating_mul(10));
            let ride_mode_raw = *p.get(12)?;
            Some(KingSongMessage::Live(KingSongLiveTelemetry {
                voltage,
                speed,
                odometer,
                current,
                temperature,
                ride_mode_raw,
            }))
        }
        0xb9 => {
            let trip =
                Distance::from_millimetres(u64::from(mixed_word_u32(p, 0)?).saturating_mul(1_000));
            let uptime_secs = wire::le_u16(p, 4)?;
            let top_speed =
                Speed::from_milli_kmh(i32::from(wire::le_u16(p, 6)?).saturating_mul(10));
            let fan_active = *p.get(10)? != 0;
            let charge_mode = if *p.get(11)? != 0 {
                ChargeMode::Charging
            } else {
                ChargeMode::NotCharging
            };
            let motor_temp_raw = wire::le_i16(p, 12)?;
            let motor_temperature = (motor_temp_raw != 0).then(|| {
                Temperature::from_millicelsius(i32::from(motor_temp_raw).saturating_mul(10))
            });
            Some(KingSongMessage::Secondary(KingSongSecondaryTelemetry {
                trip,
                uptime_secs,
                top_speed,
                fan_active,
                charge_mode,
                motor_temperature,
            }))
        }
        0xb3 => Some(KingSongMessage::Serial(KingSongSerialEvidence {
            raw_primary: frame.payload,
            raw_tail: frame.raw_tail,
            region_byte: *p.get(13)?,
        })),
        0xbb => Some(KingSongMessage::ModelBanner(bounded_array_string(
            wire::ascii_trimmed(p)?,
        ))),
        0xa4 => Some(KingSongMessage::SpeedAlarms(KingSongSpeedAlarms {
            alarm1_kph: *p.get(2)?,
            alarm2_kph: *p.get(4)?,
            alarm3_kph: *p.get(6)?,
            tiltback_kph: *p.get(8)?,
        })),
        0xd0 | 0xe1 | 0xe2 | 0xe5 | 0xe6 | 0xf1 | 0xf2 => Some(KingSongMessage::DiagnosticPage {
            frame_type: frame.frame_type,
            payload: frame.payload,
        }),
        _ => None,
    }
}

fn mixed_word_u32(bytes: &[u8], start: usize) -> Option<u32> {
    let high = u32::from(wire::le_u16(bytes, start)?);
    let low = u32::from(wire::le_u16(bytes, start.checked_add(2)?)?);
    Some((high << 16) | low)
}

/// Read-only `KingSong` protocol codec for [`crate::protocols::GenericReadOnlySession`].
#[derive(Clone, Debug, Default)]
pub struct KingSongCodec {
    decoder: KingSongFrameDecoder,
    last_banner: Option<ArrayString<14>>,
    last_serial: Option<KingSongSerialEvidence>,
    last_alarms: Option<KingSongSpeedAlarms>,
    last_integrity: Option<KingSongIntegrity>,
    startup_firmware_queried: bool,
}

impl KingSongCodec {
    /// Returns the most recently observed model banner, if any.
    #[must_use]
    pub fn last_banner(&self) -> Option<&str> {
        self.last_banner.as_deref()
    }

    /// Returns the most recently observed raw serial evidence, if any.
    #[must_use]
    pub const fn last_serial(&self) -> Option<KingSongSerialEvidence> {
        self.last_serial
    }

    /// Returns the most recently observed speed alarms readback, if any.
    #[must_use]
    pub const fn last_alarms(&self) -> Option<KingSongSpeedAlarms> {
        self.last_alarms
    }

    /// Returns which trailer check validated the most recent frame.
    #[must_use]
    pub const fn last_integrity(&self) -> Option<KingSongIntegrity> {
        self.last_integrity
    }
}

impl ReadOnlyProtocolCodec for KingSongCodec {
    fn identified_pack_energy(&self, series_cells: Option<u16>) -> Option<cutout_core::Energy> {
        crate::stock_pack_capacity_wh_for_identity(
            "KingSong",
            self.last_banner()?,
            series_cells,
            None,
        )
        .map(cutout_core::Energy::from_watt_hours)
    }

    fn protocol_id(&self) -> &'static str {
        "kingsong"
    }

    fn display_name(&self) -> &'static str {
        "KingSong EUC"
    }

    fn endpoint_role(&self) -> ProtocolEndpointRole {
        ProtocolEndpointRole::WholeVehicle
    }

    fn inherent_vehicle_kind(&self) -> Option<VehicleKind> {
        Some(VehicleKind::ElectricUnicycle)
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities::from_supported_commands([CommandKind::RequestFirmwareInfo])
    }

    fn subscribe_channels(&self) -> &'static [GattChannel] {
        SUBSCRIBE_CHANNELS
    }

    fn notification_buffer_state(&self) -> NotificationBufferState {
        self.decoder.buffer_state()
    }

    fn reset(&mut self) {
        self.decoder.reset();
        self.last_banner = None;
        self.last_serial = None;
        self.last_alarms = None;
        self.last_integrity = None;
        self.startup_firmware_queried = false;
    }

    fn poll_interval_ms(&self) -> Option<u64> {
        (!self.startup_firmware_queried).then_some(2_000)
    }

    fn on_tick(&mut self, monotonic_ms: MonotonicTimestamp, output: &mut Vec<SessionOutput>) {
        if !self.startup_firmware_queried {
            self.startup_firmware_queried = true;
            self.encode_read_command(CommandKind::RequestFirmwareInfo, monotonic_ms, output);
        }
    }

    fn ingest_notification(
        &mut self,
        channel: GattChannel,
        _service: Option<GattChannel>,
        bytes: &[u8],
        monotonic_ms: MonotonicTimestamp,
        output: &mut Vec<SessionOutput>,
    ) {
        if channel != KINGSONG_DATA_CHANNEL {
            return;
        }
        let last_banner = &mut self.last_banner;
        let last_serial = &mut self.last_serial;
        let last_alarms = &mut self.last_alarms;
        let last_integrity = &mut self.last_integrity;

        self.decoder.feed_bytes(bytes, |frame| {
            *last_integrity = Some(frame.integrity);
            let Some(message) = decode_message(&frame) else {
                return;
            };
            match message {
                KingSongMessage::Live(live) => {
                    let mut delta = TelemetryDelta::empty(monotonic_ms);
                    delta.voltage = Some(source_verified(live.voltage));
                    delta.speed = Some(source_verified(live.speed));
                    delta.distance = Some(source_verified(live.odometer));
                    delta.battery_current = Some(source_verified(live.current));
                    delta.controller_temperature = Some(source_verified(live.temperature));
                    output.push(SessionOutput::Event(DeviceEvent::Telemetry(delta)));
                }
                KingSongMessage::Secondary(sec) => {
                    let mut delta = TelemetryDelta::empty(monotonic_ms);
                    delta.trip_distance = Some(source_verified(sec.trip));
                    delta.charge_mode = Some(source_verified(sec.charge_mode));
                    delta.motor_temperature = sec.motor_temperature.map(source_verified);
                    output.push(SessionOutput::Event(DeviceEvent::Telemetry(delta)));
                }
                KingSongMessage::Serial(serial) => *last_serial = Some(serial),
                KingSongMessage::ModelBanner(banner) => {
                    *last_banner = Some(banner);
                    output.push(SessionOutput::Event(DeviceEvent::read_only_response(
                        ReadOnlyResponse::Firmware(encode_kingsong_firmware_info(banner.as_str())),
                    )));
                }
                KingSongMessage::SpeedAlarms(alarms) => *last_alarms = Some(alarms),
                KingSongMessage::DiagnosticPage { .. } => {}
            }
        });
    }

    fn encode_read_command(
        &mut self,
        kind: CommandKind,
        _at: MonotonicTimestamp,
        output: &mut Vec<SessionOutput>,
    ) {
        if kind == CommandKind::RequestFirmwareInfo {
            for discriminator in [0x9b_u8, 0x63_u8] {
                let raw = KingSongFrame::encode_read_query(discriminator);
                if let Ok(bytes) = WritePayload::try_from_slice(&raw) {
                    output.push(SessionOutput::Transport(TransportAction::Write {
                        channel: KINGSONG_DATA_CHANNEL,
                        mode: WriteMode::WithoutResponse,
                        bytes,
                    }));
                }
            }
        }
    }
}

const KINGSONG_RAW_BANNER_FIELD_ID: u16 = 0xbb;

fn encode_kingsong_firmware_info(banner: &str) -> FirmwareInfo {
    let bytes = banner.as_bytes();
    let take = bytes.len().min(7);
    let mut packed = 0_i64;
    if let Some(head) = bytes.get(..take) {
        for &b in head {
            packed = (packed << 8) | i64::from(b);
        }
    }
    let trailing_digits = banner
        .rsplit('-')
        .next()
        .filter(|tail| tail.len() == 4 && tail.bytes().all(|b| b.is_ascii_digit()));
    let (firmware_major, firmware_minor) = if let Some(digits) = trailing_digits {
        let major = digits
            .get(..2)
            .and_then(|s| s.parse::<u16>().ok())
            .map(Measured::reported);
        let minor = digits
            .get(2..4)
            .and_then(|s| s.parse::<u16>().ok())
            .map(Measured::reported);
        (major, minor)
    } else {
        (None, None)
    };
    FirmwareInfo {
        firmware_major,
        firmware_minor,
        build_id: Some(RawFieldValue::new(KINGSONG_RAW_BANNER_FIELD_ID, packed)),
        ..FirmwareInfo::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::assert_streaming_codec_matrix;

    fn build_kingsong_frame(frame_type: u8, payload: [u8; 14], use_crc: bool) -> [u8; 20] {
        let mut frame = [0_u8; 20];
        frame[0] = 0xaa;
        frame[1] = 0x55;
        frame[2..16].copy_from_slice(&payload);
        frame[16] = frame_type;
        frame[17] = 0x14;
        if use_crc {
            let crc = crc16_xmodem(&frame[2..18]).to_be_bytes();
            frame[18] = crc[0];
            frame[19] = crc[1];
        } else {
            frame[18] = 0x5a;
            frame[19] = 0x5a;
        }
        frame
    }

    fn live_a9_payload() -> [u8; 14] {
        let mut p = [0_u8; 14];
        p[0..2].copy_from_slice(&8240_u16.to_le_bytes());
        p[2..4].copy_from_slice(&2550_i16.to_le_bytes());
        p[4..6].copy_from_slice(&2_u16.to_le_bytes());
        p[6..8].copy_from_slice(&500_u16.to_le_bytes());
        p[8..10].copy_from_slice(&1420_i16.to_le_bytes());
        p[10..12].copy_from_slice(&3650_i16.to_le_bytes());
        p[12] = 0;
        p
    }

    #[test]
    fn kingsong_live_a9_passes_streaming_matrix_with_both_trailer_modes() {
        let fixed_frame = build_kingsong_frame(0xa9, live_a9_payload(), false);
        let mut corrupt = fixed_frame;
        corrupt[19] = 0x00;

        let events = assert_streaming_codec_matrix::<KingSongCodec>(
            KINGSONG_DATA_CHANNEL,
            Some(KINGSONG_SERVICE_CHANNEL),
            &fixed_frame,
            &corrupt,
        );
        let Some(DeviceEvent::Telemetry(delta)) = events.first() else {
            panic!("expected telemetry delta");
        };
        assert_eq!(delta.voltage.map(|v| v.value.as_millivolts()), Some(82_400));
        assert_eq!(
            delta.distance.map(|d| d.value.as_millimetres()),
            Some(131_572_000)
        );
        assert_eq!(
            delta
                .controller_temperature
                .map(|t| t.value.as_millicelsius()),
            Some(36_500)
        );

        let crc_frame = build_kingsong_frame(0xa9, live_a9_payload(), true);
        let parsed = KingSongFrame::decode(&crc_frame).expect("CRC frame should decode");
        assert_eq!(parsed.integrity, KingSongIntegrity::Crc16Xmodem);
        assert_eq!(
            KingSongFrame::decode(&fixed_frame).map(|f| f.integrity),
            Some(KingSongIntegrity::FixedTrailer)
        );
    }

    #[test]
    fn kingsong_decodes_secondary_serial_banner_and_alarms() {
        let mut sec_payload = [0_u8; 14];
        sec_payload[0..2].copy_from_slice(&0_u16.to_le_bytes());
        sec_payload[2..4].copy_from_slice(&4200_u16.to_le_bytes());
        sec_payload[10] = 1;
        sec_payload[11] = 1;
        sec_payload[12..14].copy_from_slice(&4100_i16.to_le_bytes());
        let sec = build_kingsong_frame(0xb9, sec_payload, false);

        let mut banner_payload = [0_u8; 14];
        banner_payload[..9].copy_from_slice(b"KS-S22Pro");
        let banner = build_kingsong_frame(0xbb, banner_payload, false);

        let mut serial_payload = [0_u8; 14];
        serial_payload.copy_from_slice(b"KS18XL2024001A");
        let serial = build_kingsong_frame(0xb3, serial_payload, false);

        let mut alarms_payload = [0_u8; 14];
        alarms_payload[2] = 25;
        alarms_payload[4] = 30;
        alarms_payload[6] = 40;
        alarms_payload[8] = 45;
        let alarms = build_kingsong_frame(0xa4, alarms_payload, false);

        let mut codec = KingSongCodec::default();
        let mut out = Vec::new();
        for f in [&sec, &banner, &serial, &alarms] {
            codec.ingest_notification(
                KINGSONG_DATA_CHANNEL,
                Some(KINGSONG_SERVICE_CHANNEL),
                f,
                MonotonicTimestamp::new(100),
                &mut out,
            );
        }
        assert_eq!(codec.last_banner(), Some("KS-S22Pro"));
        assert_eq!(
            codec.identified_pack_energy(None),
            Some(cutout_core::Energy::from_watt_hours(2_220))
        );
        assert_eq!(codec.last_serial().map(|s| s.region_byte), Some(b'A'));
        assert_eq!(
            codec.last_alarms(),
            Some(KingSongSpeedAlarms {
                alarm1_kph: 25,
                alarm2_kph: 30,
                alarm3_kph: 40,
                tiltback_kph: 45,
            })
        );

        let mut fw_codec = KingSongCodec::default();
        let mut fw_out = Vec::new();
        fw_codec.encode_read_command(
            CommandKind::RequestFirmwareInfo,
            MonotonicTimestamp::new(10),
            &mut fw_out,
        );
        assert!(matches!(
            fw_out.first(),
            Some(SessionOutput::Transport(TransportAction::Write { .. }))
        ));
        fw_out.clear();
        let mut ver_banner = [0_u8; 14];
        ver_banner[..12].copy_from_slice(b"KS-18XL-0205");
        let ver_frame = build_kingsong_frame(0xbb, ver_banner, false);
        fw_codec.ingest_notification(
            KINGSONG_DATA_CHANNEL,
            Some(KINGSONG_SERVICE_CHANNEL),
            &ver_frame,
            MonotonicTimestamp::new(20),
            &mut fw_out,
        );
        assert!(matches!(
            fw_out.first(),
            Some(SessionOutput::Event(DeviceEvent::ReadOnlyResponse(
                ReadOnlyResponse::Firmware(fw)
            ))) if fw.firmware_major.map(|v| v.value) == Some(2)
                && fw.firmware_minor.map(|v| v.value) == Some(5)
                && fw.build_id.is_some()
        ));
    }

    #[test]
    fn kingsong_rejects_begode_veteran_and_jikong_on_shared_ffe1() {
        let mut begode = [0_u8; 24];
        begode[0] = 0x55;
        begode[1] = 0xaa;
        begode[20..24].copy_from_slice(&[0x5a, 0x5a, 0x5a, 0x5a]);
        let veteran = [0xdc, 0x5a, 0x5c, 0x20, 0x00, 0x01, 0x02, 0x03];
        let jikong = [0x55, 0xaa, 0xeb, 0x90, 0x02, 0x00, 0x01, 0x02];

        let mut codec = KingSongCodec::default();
        let mut out = Vec::new();
        for foreign in [&begode[..], &veteran[..], &jikong[..]] {
            codec.ingest_notification(
                KINGSONG_DATA_CHANNEL,
                Some(KINGSONG_SERVICE_CHANNEL),
                foreign,
                MonotonicTimestamp::new(10),
                &mut out,
            );
        }
        assert_eq!(
            out.len(),
            0,
            "foreign FFE1 protocols must not decode as KingSong"
        );
    }
}
