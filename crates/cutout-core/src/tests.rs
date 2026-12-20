use super::crate_name;
use crate::round_div_i32;
use crate::{
    Angle, BatteryCurrent, BatteryLevel, Capacity, CellVoltage, ControlRefusalReason, Current,
    DeviceCommand, DeviceEvent, Distance, Duration, DutyCycle, EbikeAssistLevel, Energy,
    FootpadAdcReading, FootpadContactObservation, FootpadContactState, FootpadTelemetry,
    FootpadTelemetryPatch, GattChannel, LightState, LinkInfo, Measured, MonotonicTimestamp,
    ParallelCount, PeakCurrent, PhaseCurrent, Power, ProtocolSession, RideWarning,
    SETTING_WRITE_CONFIRMATION_TIMEOUT, SeriesCount, SessionInput, SessionOutput, SettingState,
    Speed, TelemetryDelta, TelemetryDeltaDto, TelemetryFieldUpdate, TelemetrySnapshot, Temperature,
    TransportAction, UnsupportedReason, ValueQuality, ValueSource, VerificationStatus,
    VescControllerFaultState, Voltage, WriteMode, WritePayload,
};
use core::mem::size_of;
use proptest::prelude::*;

const TEST_CHANNEL: GattChannel = GattChannel::from_bytes([0xA1; 16]);

const fn ms(value: u64) -> MonotonicTimestamp {
    MonotonicTimestamp::new(value)
}

const fn dropped_bytes(value: u64) -> crate::ParserDroppedBytes {
    crate::ParserDroppedBytes::from_bytes(value)
}

const fn diag_count(value: u64) -> crate::ParserDiagnosticCount {
    crate::ParserDiagnosticCount::from_events(value)
}

const fn write_len(value: u16) -> crate::TransportWriteLimit {
    crate::TransportWriteLimit::from_bytes(value)
}

const fn frame_len(value: usize) -> crate::ParserFrameLen {
    crate::ParserFrameLen::from_bytes(value)
}

#[test]
fn exposes_the_expected_name() {
    assert_eq!(crate_name(), "cutout-core");
}

#[test]
fn rgb_color_preserves_all_channels() {
    let color = crate::RgbColor::new(0x12, 0x34, 0x56);

    assert_eq!(color.red(), 0x12);
    assert_eq!(color.green(), 0x34);
    assert_eq!(color.blue(), 0x56);
    assert_eq!(color.channels(), [0x12, 0x34, 0x56]);
}

#[test]
fn lighting_brightness_accepts_only_percent_values() {
    assert_eq!(
        crate::LightingBrightness::try_from_percent(0)
            .expect("zero percent is valid")
            .as_percent(),
        0
    );
    assert_eq!(
        crate::LightingBrightness::try_from_percent(100)
            .expect("one hundred percent is valid")
            .as_percent(),
        100
    );
    assert_eq!(
        crate::LightingBrightness::try_from_percent(101),
        Err(crate::LightingBrightnessOutOfRange { percent: 101 })
    );
}

proptest! {
    #[test]
    fn lighting_brightness_validates_every_u8(percent in any::<u8>()) {
        let brightness = crate::LightingBrightness::try_from_percent(percent);

        if percent <= 100 {
            prop_assert_eq!(brightness.map(crate::LightingBrightness::as_percent), Ok(percent));
        } else {
            prop_assert_eq!(
                brightness,
                Err(crate::LightingBrightnessOutOfRange { percent })
            );
        }
    }
}

#[test]
fn rgb_lighting_commands_are_typed_and_standalone() {
    let brightness =
        crate::LightingBrightness::try_from_percent(42).expect("brightness is in range");

    assert_eq!(
        crate::RgbLightingCommand::SetPower(crate::LightingPowerState::On),
        crate::RgbLightingCommand::SetPower(crate::LightingPowerState::On)
    );
    assert_eq!(
        crate::RgbLightingCommand::SetSolidColor(crate::RgbColor::new(1, 2, 3)),
        crate::RgbLightingCommand::SetSolidColor(crate::RgbColor::new(1, 2, 3))
    );
    assert_eq!(
        crate::RgbLightingCommand::SetBrightness(brightness),
        crate::RgbLightingCommand::SetBrightness(brightness)
    );
}

#[test]
fn lighting_restore_requires_opt_in_and_same_platform_identity() {
    let brightness =
        crate::LightingBrightness::try_from_percent(42).expect("brightness is in range");
    let requested = crate::RgbLightingRequestedState::new(
        crate::LightingPowerState::On,
        crate::RgbColor::new(1, 2, 3),
        brightness,
    );
    let marker = crate::RgbLightingRestoreMarker::new("melk-1".to_owned(), requested);

    assert_eq!(
        marker.recover("melk-1", false),
        crate::RgbLightingRestoreDecision::Disabled
    );
    assert_eq!(
        marker.recover("melk-2", true),
        crate::RgbLightingRestoreDecision::DifferentAccessory
    );
    assert_eq!(
        marker.recover("melk-1", true),
        crate::RgbLightingRestoreDecision::Restore(requested)
    );
}

#[test]
fn lighting_restore_rejects_empty_platform_identity() {
    let brightness =
        crate::LightingBrightness::try_from_percent(42).expect("brightness is in range");
    let requested = crate::RgbLightingRequestedState::new(
        crate::LightingPowerState::On,
        crate::RgbColor::new(1, 2, 3),
        brightness,
    );
    let marker = crate::RgbLightingRestoreMarker::new(String::new(), requested);
    assert_eq!(
        marker.recover("", true),
        crate::RgbLightingRestoreDecision::DifferentAccessory
    );
    assert_eq!(
        crate::RgbLightingRestoreMarker::new("melk-1".to_owned(), requested).recover("", true),
        crate::RgbLightingRestoreDecision::DifferentAccessory
    );
}

#[test]
fn setting_state_timeout_waits_for_deadline() {
    let mut state = SettingState::<LightState>::unknown();
    state.submit(LightState::On, ms(10));
    let timeout = SETTING_WRITE_CONFIRMATION_TIMEOUT;

    assert!(!state.timeout_if_elapsed(ms(2_009), timeout));
    assert!(matches!(state, SettingState::Pending { .. }));

    assert!(state.timeout_if_elapsed(ms(2_010), timeout));
    assert!(matches!(
        state,
        SettingState::TimedOut {
            requested: LightState::On,
            ..
        }
    ));
}

#[test]
fn setting_state_preserves_refusal_without_a_transport_write() {
    let mut state = SettingState::<LightState>::unknown();
    state.submit(LightState::On, ms(30));
    state.refuse(ControlRefusalReason::UnsupportedCommand);
}

#[test]
fn write_payload_preserves_bytes_without_vec_storage() {
    let payload = WritePayload::try_from_slice(b"telemetry").expect("payload fits");

    assert_eq!(payload.as_slice(), b"telemetry");
    assert_eq!(payload.len(), 9);
    assert!(payload.is_inline());
}

#[test]
fn write_payload_uses_explicit_large_variant_for_rare_max_size_writes() {
    let bytes = [0xa5; crate::MAX_TRANSPORT_WRITE_LEN];
    let payload = WritePayload::try_from_slice(&bytes).expect("max payload fits");

    assert_eq!(payload.as_slice(), bytes);
    assert_eq!(payload.len(), crate::MAX_TRANSPORT_WRITE_LEN);
    assert!(!payload.is_inline());
}

#[test]
fn write_payload_rejects_oversized_writes() {
    let bytes = vec![0; crate::MAX_TRANSPORT_WRITE_LEN + 1];

    assert_eq!(
        WritePayload::try_from_slice(&bytes),
        Err(crate::WritePayloadTooLong {
            len: crate::MAX_TRANSPORT_WRITE_LEN + 1,
            max: crate::MAX_TRANSPORT_WRITE_LEN,
        })
    );
}

#[test]
fn wire_voltage_keeps_protocol_voltage_units_explicit() {
    let voltage = crate::WireVoltage::from_centivolts(6_005);

    assert_eq!(voltage.as_centivolts(), 6_005);
    assert_eq!(voltage.as_millivolts(), 60_050);
    assert_eq!(
        voltage.as_scaled_voltage(1_000),
        Voltage::from_millivolts(60_050)
    );
    assert_eq!(
        crate::WireVoltage::from_scaled_voltage(Voltage::from_millivolts(60_050), 1_000),
        voltage
    );
}

#[test]
fn battery_page_types_remain_small() {
    assert_eq!(size_of::<crate::BatteryPageKind>(), 1);
    assert_eq!(size_of::<crate::BatteryPageMetadata>(), 8);
    assert!(size_of::<crate::BatteryInfo>() <= 64);
    // Three currents now retain a direction tag as well as the full unsigned
    // magnitude. Keep the payload inline and bounded without adding allocation.
    assert!(
        size_of::<crate::BatteryPagePayload>() <= 144,
        "BatteryPagePayload size={}",
        size_of::<crate::BatteryPagePayload>()
    );
    // Eight raw integer slots plus thirty-two lossless float slots keep this
    // bounded while allowing the VESC read-only decoder to retain native data.
    assert!(
        size_of::<crate::RawTelemetryReadback>() <= 1_024,
        "RawTelemetryReadback size={}",
        size_of::<crate::RawTelemetryReadback>()
    );
    assert!(
        size_of::<crate::ReadOnlyResponse>() <= 1_024,
        "ReadOnlyResponse size={}",
        size_of::<crate::ReadOnlyResponse>()
    );
    assert!(size_of::<SessionOutput>() <= 1024);
    assert_eq!(size_of::<TransportAction>(), 80);
}

#[test]
fn inline_write_capacity_size_snapshot_quantifies_transport_cost() {
    assert_eq!(crate::MAX_TRANSPORT_WRITE_LEN, 512);
    assert_eq!(crate::MAX_INLINE_TRANSPORT_WRITE_LEN, 32);
    assert_eq!(size_of::<WritePayload>(), 56);
    assert_eq!(size_of::<TransportAction>(), 80);
    assert!(size_of::<SessionOutput>() <= 1024);
}

#[test]
fn raw_telemetry_response_preserves_protocol_native_fields() {
    let response = crate::ReadOnlyResponse::RawTelemetry(crate::RawTelemetryReadback {
        fields: [
            crate::RawFieldValue::new(0x8001, 989),
            crate::RawFieldValue::new(0x8002, -21_973),
            crate::RawFieldValue::new(0x8003, 20),
            crate::RawFieldValue::new(0x8004, 0),
        ]
        .into_iter()
        .collect(),
        float_fields: arrayvec::ArrayVec::new(),
    });

    assert_eq!(
        response.command_kind(),
        crate::CommandKind::RequestTelemetry
    );
    let crate::ReadOnlyResponse::RawTelemetry(raw) = response else {
        panic!("expected raw telemetry");
    };
    assert_eq!(raw.fields[0], crate::RawFieldValue::new(0x8001, 989));
    assert_eq!(raw.fields[1], crate::RawFieldValue::new(0x8002, -21_973));
}

#[cfg(feature = "serde")]
#[test]
fn raw_telemetry_serde_reads_sparse_slots_and_writes_packed_fields() {
    let raw: crate::RawTelemetryReadback = serde_json::from_value(serde_json::json!({
        "fields": [null, { "id": 0x8002, "value": -21_973 }],
        "float_fields": [null, null, { "id": 0x8010, "value_bits": 0x3f80_0001 }]
    }))
    .expect("legacy sparse telemetry should deserialize");

    assert_eq!(
        raw.fields.as_slice(),
        &[crate::RawFieldValue::new(0x8002, -21_973)]
    );
    assert_eq!(
        raw.float_fields.as_slice(),
        &[crate::RawFloatFieldValue {
            id: 0x8010,
            value_bits: 0x3f80_0001,
        }]
    );
    assert_eq!(
        serde_json::to_value(raw).expect("packed telemetry should serialize"),
        serde_json::json!({
            "fields": [{ "id": 0x8002, "value": -21_973 }],
            "float_fields": [{ "id": 0x8010, "value_bits": 0x3f80_0001 }]
        })
    );
}

#[test]
fn request_scheduler_size_snapshot_separates_queue_and_diagnostics_cost() {
    assert_eq!(size_of::<crate::QueuedRequest>(), 32);
    assert_eq!(size_of::<crate::RequestSchedulerDiagnostics>(), 72);
    assert_eq!(size_of::<crate::RequestQueue<3>>(), 104);
    assert_eq!(size_of::<crate::RequestScheduler<3>>(), 184);
    assert_eq!(size_of::<crate::RequestQueue<8>>(), 264);
    assert_eq!(size_of::<crate::RequestScheduler<8>>(), 344);
}

#[test]
fn request_hot_path_types_remain_small() {
    assert!(size_of::<crate::RequestKey>() <= 16);
    assert!(size_of::<crate::RequestPolicy>() <= 24);
    assert!(size_of::<crate::QueuedRequest>() <= 32);
    assert!(size_of::<crate::RequestTracker>() <= 56);
    assert!(size_of::<crate::PollRequest>() <= 32);
    assert!(size_of::<crate::RequestQueue<3>>() <= 104);
    assert!(size_of::<crate::RequestScheduler<3>>() <= 184);
    assert!(size_of::<crate::PollingPlan<4>>() <= 128);
}

#[test]
fn parser_hot_path_types_remain_small() {
    assert!(size_of::<Measured<u16>>() <= 8);
    assert!(size_of::<Measured<i32>>() <= 16);
    assert!(size_of::<Measured<u64>>() <= 24);
    assert_eq!(size_of::<crate::NotificationByteLen>(), size_of::<usize>());
    assert_eq!(size_of::<crate::NotificationChunkLen>(), size_of::<usize>());
    assert_eq!(size_of::<crate::PayloadBodyLen>(), size_of::<usize>());
    assert_eq!(size_of::<crate::SemanticEventCount>(), size_of::<usize>());
    assert_eq!(size_of::<crate::ProtocolSelector>(), size_of::<u8>());
    assert_eq!(size_of::<crate::ProtocolTag>(), size_of::<u16>());
    assert_eq!(size_of::<SeriesCount>(), size_of::<u8>());
    assert_eq!(size_of::<ParallelCount>(), size_of::<u8>());
    assert_eq!(size_of::<crate::BmsCellValuesPerPage>(), size_of::<u8>());
    assert_eq!(
        size_of::<crate::BmsTemperatureValuesPerPage>(),
        size_of::<u8>()
    );
    assert_eq!(size_of::<crate::BmsPackIndex>(), size_of::<u8>());
    assert_eq!(size_of::<crate::BmsHalfIndex>(), size_of::<u8>());
    assert_eq!(size_of::<crate::BmsCellIndex>(), size_of::<u16>());
    assert_eq!(size_of::<crate::ParserDiagnostics>(), 56);
    assert_eq!(size_of::<crate::DiagnosticSnapshot>(), 56);
    assert!(size_of::<crate::DiagnosticError>() <= 80);
    assert!(size_of::<crate::NotificationIngestOutcome>() <= 128);
    assert!(size_of::<crate::NotificationEvidence>() <= 64);
    assert!(size_of::<crate::PayloadClassifier>() <= 4);
    assert!(size_of::<crate::ReservedPayloadEvidence>() <= 64);
    assert!(size_of::<crate::TelemetryObservationTimestamps>() <= 88);
    // Ten observation clocks cost 88 bytes after packing, versus 160 bytes as independent
    // `Option<MonotonicTimestamp>` fields. The e-bike assist clock adds eight bytes while keeping
    // observation age separate from the latest delta timestamp.
    assert!(
        size_of::<TelemetrySnapshot>() <= 352,
        "TelemetrySnapshot is {} bytes",
        size_of::<TelemetrySnapshot>()
    );
    assert!(size_of::<crate::CaptureRecord>() <= 48);
    assert!(size_of::<crate::HostSession<EchoSession>>() <= 376);
}

#[test]
fn notification_ingest_evidence_uses_distinct_typed_protocol_values() {
    let notification_len = crate::NotificationByteLen::from_bytes(77);
    let body_len = crate::PayloadBodyLen::from_bytes(24);
    let event_count = crate::SemanticEventCount::from_events(3);
    let selector = crate::ProtocolSelector::new(8);
    let tag = crate::ProtocolTag::new(0x5c);

    assert_eq!(notification_len.as_bytes(), 77);
    assert_eq!(body_len.as_bytes(), 24);
    assert_eq!(event_count.as_events(), 3);
    assert_eq!(selector.get(), 8);
    assert_eq!(tag.get(), 0x5c);
}

#[test]
fn notification_ingest_outcome_distinguishes_buffered_fragments_from_ignored_traffic() {
    let buffered = crate::NotificationIngestOutcome::buffered_fragment(
        crate::ProtocolFamily::VeteranLeaperkimNosfet,
        TEST_CHANNEL,
        crate::NotificationByteLen::from_bytes(20),
        ms(7),
    );
    let ignored = crate::NotificationIngestOutcome::ignored_wrong_channel(
        TEST_CHANNEL,
        crate::NotificationByteLen::from_bytes(20),
        ms(7),
    );
    let wrong_channel = crate::NotificationIngestOutcome::wrong_channel_for_family(
        crate::ProtocolFamily::VeteranLeaperkimNosfet,
        TEST_CHANNEL,
        crate::NotificationByteLen::from_bytes(9),
        ms(8),
    );
    let unmapped = crate::NotificationIngestOutcome::accepted_but_unmapped(
        crate::ProtocolFamily::Vesc,
        TEST_CHANNEL,
        crate::NotificationByteLen::from_bytes(10),
        ms(9),
    );
    let dropped = crate::NotificationIngestOutcome::intentionally_dropped(
        crate::ProtocolFamily::BegodeGotway,
        TEST_CHANNEL,
        crate::NotificationByteLen::from_bytes(12),
        ms(10),
    );

    assert!(matches!(
        buffered,
        crate::NotificationIngestOutcome::BufferedFragment(evidence)
            if evidence.family == crate::ProtocolFamily::VeteranLeaperkimNosfet
                && evidence.channel == TEST_CHANNEL
                && evidence.len == crate::NotificationByteLen::from_bytes(20)
                && evidence.monotonic_ms == ms(7)
    ));
    assert!(matches!(
        ignored,
        crate::NotificationIngestOutcome::Ignored { evidence, reason }
            if reason == crate::IgnoredNotificationReason::WrongChannel
                && evidence.family.is_none()
                && evidence.channel == TEST_CHANNEL
                && evidence.len == crate::NotificationByteLen::from_bytes(20)
                && evidence.monotonic_ms == ms(7)
    ));
    assert!(matches!(
        wrong_channel,
        crate::NotificationIngestOutcome::Ignored { evidence, reason }
            if reason == crate::IgnoredNotificationReason::WrongChannel
                && evidence.family == Some(crate::ProtocolFamily::VeteranLeaperkimNosfet)
                && evidence.channel == TEST_CHANNEL
                && evidence.len == crate::NotificationByteLen::from_bytes(9)
                && evidence.monotonic_ms == ms(8)
    ));
    assert!(matches!(
        unmapped,
        crate::NotificationIngestOutcome::Ignored { evidence, reason }
            if reason == crate::IgnoredNotificationReason::AcceptedButUnmapped
                && evidence.family == Some(crate::ProtocolFamily::Vesc)
                && evidence.channel == TEST_CHANNEL
                && evidence.len == crate::NotificationByteLen::from_bytes(10)
                && evidence.monotonic_ms == ms(9)
    ));
    assert!(matches!(
        dropped,
        crate::NotificationIngestOutcome::Ignored { evidence, reason }
            if reason == crate::IgnoredNotificationReason::IntentionallyDropped
                && evidence.family == Some(crate::ProtocolFamily::BegodeGotway)
                && evidence.channel == TEST_CHANNEL
                && evidence.len == crate::NotificationByteLen::from_bytes(12)
                && evidence.monotonic_ms == ms(10)
    ));
}

#[test]
fn notification_ingest_outcome_carries_known_reserved_payload_evidence() {
    let outcome = crate::NotificationIngestOutcome::known_reserved(
        crate::ProtocolFamily::VeteranLeaperkimNosfet,
        TEST_CHANNEL,
        crate::NotificationByteLen::from_bytes(75),
        ms(12),
        crate::ReservedPayloadEvidence {
            classifier: crate::PayloadClassifier::selector(crate::ProtocolSelector::new(8)),
            body_len: crate::PayloadBodyLen::from_bytes(68),
            retained_payload: crate::RetainedNotificationPayload::from_bytes(&[0x08, 0xaa]),
            verification: VerificationStatus::HardwareVerified,
        },
    );

    assert!(matches!(
        outcome,
        crate::NotificationIngestOutcome::KnownReserved {
            notification,
            payload,
        } if notification.family == crate::ProtocolFamily::VeteranLeaperkimNosfet
            && notification.channel == TEST_CHANNEL
            && notification.len == crate::NotificationByteLen::from_bytes(75)
            && notification.monotonic_ms == ms(12)
            && payload.classifier.selector_value() == Some(crate::ProtocolSelector::new(8))
            && payload.classifier.tag_value().is_none()
            && payload.body_len == crate::PayloadBodyLen::from_bytes(68)
            && payload.retained_payload.as_slice() == [0x08, 0xaa]
            && payload.verification == VerificationStatus::HardwareVerified
    ));
}

#[test]
fn notification_ingest_outcome_counts_semantic_events_without_storing_them() {
    let outcome = crate::NotificationIngestOutcome::semantic_events(
        crate::ProtocolFamily::VeteranLeaperkimNosfet,
        TEST_CHANNEL,
        crate::NotificationByteLen::from_bytes(77),
        ms(21),
        crate::SemanticEventCount::from_events(3),
    );

    assert!(matches!(
        outcome,
        crate::NotificationIngestOutcome::SemanticEvents {
            notification,
            event_count,
        } if notification.family == crate::ProtocolFamily::VeteranLeaperkimNosfet
            && notification.channel == TEST_CHANNEL
            && notification.len == crate::NotificationByteLen::from_bytes(77)
            && notification.monotonic_ms == ms(21)
            && event_count == crate::SemanticEventCount::from_events(3)
    ));
}

#[test]
fn notification_ingest_outcome_carries_parser_diagnostics_without_raw_bytes() {
    let outcome = crate::NotificationIngestOutcome::parser_diagnostic(
        crate::ProtocolFamily::VeteranLeaperkimNosfet,
        TEST_CHANNEL,
        crate::NotificationByteLen::from_bytes(77),
        ms(22),
        crate::ParserError::BadChecksum,
    );

    assert!(matches!(
        outcome,
        crate::NotificationIngestOutcome::ParserDiagnostic {
            notification,
            error: crate::ParserError::BadChecksum,
        } if notification.family == crate::ProtocolFamily::VeteranLeaperkimNosfet
            && notification.channel == TEST_CHANNEL
    ));
}

#[test]
fn notification_ingest_debug_keeps_retained_payload_evidence() {
    let outcome = crate::NotificationIngestOutcome::parser_gap(
        crate::ProtocolFamily::VeteranLeaperkimNosfet,
        TEST_CHANNEL,
        crate::NotificationByteLen::from_bytes(77),
        ms(15),
        crate::ParserGapEvidence {
            classifier: crate::PayloadClassifier::tag(crate::ProtocolTag::new(0x5c)),
            body_len: crate::PayloadBodyLen::from_bytes(70),
            retained_payload: crate::RetainedNotificationPayload::from_bytes(&[
                0x5c, 0xde, 0xad, 0xbe, 0xef,
            ]),
        },
    );
    let debug = format!("{outcome:?}");

    assert!(debug.contains("ParserGap"));
    assert!(debug.contains("body_len"));
    assert!(debug.contains("value: 70"));
    assert!(debug.contains("retained_payload"));
    assert!(debug.contains("222"));
}

#[derive(Default)]
struct EchoSession {
    last_notification_len: usize,
    link_is_up: bool,
}

impl ProtocolSession for EchoSession {
    fn handle(&mut self, input: SessionInput<'_>, output: &mut Vec<SessionOutput>) {
        match input {
            SessionInput::LinkUp(info) => {
                self.link_is_up = true;
                output.push(SessionOutput::Event(DeviceEvent::LinkUp(info)));
            }
            SessionInput::LinkDown => {
                self.link_is_up = false;
                output.push(SessionOutput::Event(DeviceEvent::LinkDown));
            }
            SessionInput::Notification {
                service: _,
                bytes,
                channel,
                monotonic_ms,
            } => {
                self.last_notification_len = bytes.len();
                output.push(SessionOutput::NotificationIngest(
                    crate::NotificationIngestOutcome::ignored_wrong_channel(
                        channel,
                        crate::NotificationByteLen::from_bytes(bytes.len()),
                        monotonic_ms,
                    ),
                ));
            }
            SessionInput::Tick { monotonic_ms } => {
                output.push(SessionOutput::Event(DeviceEvent::Tick { monotonic_ms }));
            }
            SessionInput::Command(DeviceCommand::RequestTelemetry) => {
                output.push(SessionOutput::Transport(TransportAction::Write {
                    channel: GattChannel::from_bytes([1; 16]),
                    bytes: WritePayload::try_from_slice(b"telemetry")
                        .expect("test write payload fits"),
                    mode: WriteMode::WithResponse,
                }));
            }
            SessionInput::Command(DeviceCommand::RequestIdentity) => {
                output.push(SessionOutput::Transport(TransportAction::Subscribe {
                    channel: GattChannel::from_bytes([2; 16]),
                }));
            }
            SessionInput::Command(
                DeviceCommand::RequestFirmwareInfo
                | DeviceCommand::RequestBatteryInfo
                | DeviceCommand::RequestDiagnostics
                | DeviceCommand::RequestFaultHistory
                | DeviceCommand::RequestSettings
                | DeviceCommand::SetSetting { .. }
                | DeviceCommand::InvokeAction(_)
                | DeviceCommand::SetLights(_)
                | DeviceCommand::SetTaillight(_)
                | DeviceCommand::SoundHorn
                | DeviceCommand::SetRawMotorCurrent { .. },
            ) => {}
        }
    }
}

#[test]
fn default_live_host_clears_charge_evidence_on_link_changes() {
    use crate::{ChargeMode, HostSession, RideOperatingState, SessionTelemetryRetention};
    for input in [
        SessionInput::LinkDown,
        SessionInput::LinkUp(LinkInfo {
            monotonic_ms: ms(200),
            max_write_len: None,
        }),
    ] {
        let mut host = HostSession::new(EchoSession::default());
        let mut delta = TelemetryDelta::empty(ms(100));
        delta.charge_mode = Some(Measured::reported(ChargeMode::Charging));
        delta.operating_state = Some(RideOperatingState::Charging);
        delta.speed = Some(Measured::reported(Speed::from_millimetres_per_second(0)));
        delta.voltage = Some(Measured::reported(Voltage::from_millivolts(84_000)));
        host.state.observe_outputs(
            &[SessionOutput::Event(DeviceEvent::Telemetry(delta))],
            SessionTelemetryRetention::Live,
        );
        let before = host.current_snapshot();
        assert_eq!(before.operating_state, Some(RideOperatingState::Charging));
        assert_eq!(
            before.charge_mode,
            Some(Measured::reported(ChargeMode::Charging))
        );
        host.ingest(input);
        let mut expected = before;
        expected.charge_mode = None;
        expected.operating_state = None;
        assert_eq!(host.current_snapshot(), expected);
    }
}

#[test]
fn drives_a_session_without_runtime_or_ble_stack() {
    let mut session = EchoSession::default();
    let mut output = Vec::new();
    let link = LinkInfo {
        monotonic_ms: ms(10),
        max_write_len: Some(write_len(185)),
    };

    session.handle(SessionInput::LinkUp(link), &mut output);

    assert!(session.link_is_up);
    assert_eq!(
        output.as_slice(),
        &[SessionOutput::Event(DeviceEvent::LinkUp(link))]
    );
}

#[test]
fn passes_notification_bytes_through_borrowed_input() {
    let mut session = EchoSession::default();
    let mut output = Vec::new();
    let channel = GattChannel::from_bytes([0xfe; 16]);

    session.handle(
        SessionInput::Notification {
            service: None,
            channel,
            bytes: &[0xdc, 0x5a, 0x5c],
            monotonic_ms: ms(20),
        },
        &mut output,
    );

    assert_eq!(session.last_notification_len, 3);
    assert_eq!(
        output.as_slice(),
        &[SessionOutput::NotificationIngest(
            crate::NotificationIngestOutcome::ignored_wrong_channel(
                channel,
                crate::NotificationByteLen::from_bytes(3),
                ms(20)
            )
        )]
    );
}

#[test]
fn hosts_can_drain_owned_actions_after_each_input() {
    let mut session = EchoSession::default();
    let mut output = Vec::new();

    session.handle(
        SessionInput::Command(DeviceCommand::RequestTelemetry),
        &mut output,
    );
    let drained = core::mem::take(&mut output);

    assert_eq!(output.len(), 0);
    assert_eq!(
        drained.as_slice(),
        &[SessionOutput::Transport(TransportAction::Write {
            channel: GattChannel::from_bytes([1; 16]),
            bytes: WritePayload::try_from_slice(b"telemetry").expect("test write payload fits"),
            mode: WriteMode::WithResponse,
        })]
    );
}

#[test]
fn quantity_conversions_keep_unit_math_in_core() {
    assert_eq!(Speed::from_mph(10).as_millimetres_per_second(), 4_474);
    assert_eq!(Speed::from_millimetres_per_second(4_470).as_mph(), 10);
    assert_eq!(Speed::from_kmh(50).as_kmh_rounded(), 50);
    assert_eq!(
        Speed::from_centimetres_per_second(1_336).as_millimetres_per_second(),
        13_360
    );
    assert_eq!(
        Speed::from_millimetres_per_second(22_222).as_kmh_rounded(),
        80
    );
    assert_eq!(
        Speed::from_millimetres_per_second(15_277).as_deci_kmh_rounded(),
        550
    );
    assert_eq!(
        Speed::from_milli_kmh_scaled(10_000, 1_609_344).as_millimetres_per_second(),
        4_470
    );
    assert_eq!(round_div_i32(5, 2), 3);
    assert_eq!(round_div_i32(-5, 2), -3);

    assert_eq!(Voltage::from_volts(126).as_millivolts(), 126_000);
    assert_eq!(Voltage::from_millivolts(84_400).as_whole_volts(), 84);
    assert_eq!(
        <Voltage as crate::QuantityDisplayValue>::display_value(Voltage::from_millivolts(84_400,)),
        84
    );
    assert_eq!(Voltage::from_deci_volts(915).as_millivolts(), 91_500);
    assert_eq!(
        Current::from_milliamps(-1_700).abs(),
        Current::from_milliamps(1_700)
    );
    assert_eq!(
        Temperature::from_mpu6050_counts(0).as_millicelsius(),
        36_530
    );
    assert_eq!(
        Voltage::from_millivolts(91_000).as_cell_voltage(SeriesCount::new(30)),
        CellVoltage::from_microvolts(3_033_333)
    );
    let voltage_range = Voltage::from_volts(91)..=Voltage::from_volts(126);
    assert_eq!(
        Voltage::from_millivolts(108_500)
            .percent_of_range(&voltage_range)
            .as_percent(),
        50
    );
    assert_eq!(Voltage::from_centivolts(9_150).as_millivolts(), 91_500);
    assert_eq!(
        Voltage::from_cell_voltage(CellVoltage::from_microvolts(3_050_000), 30).as_millivolts(),
        91_500
    );
    assert_eq!(
        Capacity::from_parallel_packs(5_000, ParallelCount::new(2)).as_milliamp_hours(),
        10_000
    );
    assert_eq!(
        Energy::from_cell_geometry(18, SeriesCount::new(20), ParallelCount::new(2)).as_watt_hours(),
        720
    );
}

#[test]
fn quantity_conversions_cover_current_and_battery_level() {
    assert_eq!(Current::from_amps(-12).as_milliamps(), -12_000);
    assert_eq!(Current::from_centiamps(-1_240).as_milliamps(), -12_400);
    assert_eq!(Current::from_deciamps(-124).as_milliamps(), -12_400);
    assert_eq!(Current::from_milliamps(-12_400).as_whole_amps(), -12);
    assert_eq!(Current::from_milliamps(-12_400).as_abs_whole_amps(), 12);
    assert_eq!(BatteryLevel::from_percent_i32(-1).as_percent(), 0);
    assert_eq!(BatteryLevel::from_percent_i32(120).as_percent(), 100);
    assert_eq!(
        <BatteryLevel as crate::PercentQuantity>::as_percent(BatteryLevel::from_percent(75)),
        75
    );
    assert_eq!(
        <BatteryLevel as crate::QuantityDisplayValue>::display_value(BatteryLevel::from_percent(
            42
        )),
        42
    );
    assert!((BatteryLevel::from_percent(75).as_ratio() - 0.75).abs() < f64::EPSILON);
    assert_eq!(
        BatteryLevel::interpolate(
            BatteryLevel::from_percent(20),
            BatteryLevel::from_percent(80),
            50,
            0,
            100,
        )
        .as_percent(),
        50
    );
    assert_eq!(
        BatteryLevel::interpolate(
            BatteryLevel::from_percent(0),
            BatteryLevel::from_percent(100),
            50_000_000,
            0,
            100_000_000,
        )
        .as_percent(),
        50
    );
    assert_eq!(
        BatteryLevel::from_piecewise_linear(
            5_440,
            &[
                (5_120, BatteryLevel::from_percent(0)),
                (5_440, BatteryLevel::from_percent(9)),
                (6_680, BatteryLevel::from_percent(100)),
            ],
        )
        .as_percent(),
        9
    );
}

#[test]
fn quantity_conversions_cover_angles_ratios_and_power() {
    assert_eq!(Temperature::from_celsius(36).as_millicelsius(), 36_000);
    assert_eq!(
        Temperature::from_centi_celsius(-3_660).as_millicelsius(),
        -36_600
    );
    assert_eq!(
        Temperature::from_millicelsius(-36_600).as_abs_whole_celsius(),
        37
    );
    assert_eq!(Duration::from_deciseconds(12).as_milliseconds(), 1_200);

    assert_eq!(Angle::from_degrees(69).as_millidegrees(), 69_000);
    assert_eq!(Angle::from_deci_degrees(690).as_millidegrees(), 69_000);
    assert_eq!(Angle::from_millidegrees(69_060).as_whole_degrees(), 69);

    assert_eq!(DutyCycle::from_decipermille(524).as_permille(), 52);
    assert_eq!(DutyCycle::from_centered_pwm(0).as_permille(), -1_000);
    assert_eq!(DutyCycle::from_centered_pwm(0x8000).as_permille(), 0);
    assert_eq!(DutyCycle::from_centered_pwm(u16::MAX).as_permille(), 999);

    assert_eq!(
        Power::from_pack_voltage_current(
            Voltage::from_volts(53),
            BatteryCurrent::current_in(6_000),
        ),
        Some(Power::from_watts(-318))
    );
    assert_eq!(
        Power::from_pack_voltage_current(
            Voltage::from_millivolts(i32::MAX),
            BatteryCurrent::current_out(i32::MAX as u32),
        ),
        Some(Power::from_milliwatts(4_611_686_014_132_420))
    );
    assert_eq!(DutyCycle::from_centipercent(755).as_permille(), 75);
}

#[test]
fn quantity_rounding_and_bounded_admission_handle_public_extremes() {
    assert_eq!(
        crate::RotationalSpeed::from_erpm(i32::MAX).as_speed(
            u8::MAX,
            u8::MAX,
            Distance::from_millimetres(u64::MAX),
        ),
        Some(Speed::from_millimetres_per_second(i32::MAX))
    );
    assert!((BatteryLevel::from_percent(255).as_ratio() - 1.0).abs() < f64::EPSILON);
    assert_eq!(
        BatteryLevel::try_from_percent(100).map(BatteryLevel::as_percent),
        Some(100)
    );
    assert_eq!(BatteryLevel::try_from_percent(101), None);
}

#[test]
fn whole_unit_constructors_saturate_at_storage_bounds() {
    assert_eq!(Voltage::from_volts(u64::MAX).as_millivolts(), i32::MAX);
    assert_eq!(Current::from_amps(i64::MAX).as_milliamps(), i32::MAX);
    assert_eq!(Current::from_amps(i64::MIN).as_milliamps(), i32::MIN);
    assert_eq!(
        Temperature::from_celsius(i64::MAX).as_millicelsius(),
        i32::MAX
    );
    assert_eq!(Angle::from_degrees(i64::MIN).as_millidegrees(), i32::MIN);
}

#[test]
fn telemetry_delta_updates_only_present_fields() {
    let mut snapshot = TelemetrySnapshot::default();
    let first = TelemetryDelta {
        at_ms: ms(100),
        speed: Some(Measured::reported(Speed::from_millimetres_per_second(
            1_500,
        ))),
        voltage: Some(Measured::reported(Voltage::from_millivolts(81_000))),
        battery_current: Some(Measured::reported(BatteryCurrent::current_in(2_000))),
        ebike_assist_level: Some(Measured::reported(EbikeAssistLevel::from_level(4))),
        ..TelemetryDelta::empty(ms(100))
    };
    let second = TelemetryDelta {
        at_ms: ms(150),
        motor_temperature: Some(Measured::reported(Temperature::from_millicelsius(42_500))),
        ..TelemetryDelta::empty(ms(150))
    };

    snapshot.apply_delta(first);
    snapshot.apply_delta(second);

    assert_eq!(snapshot.at_ms, Some(ms(150)));
    assert_eq!(snapshot.speed_observed_at_ms, Some(ms(100)));
    assert_eq!(
        snapshot.speed,
        Some(Measured::reported(Speed::from_millimetres_per_second(
            1_500
        )))
    );
    assert_eq!(
        snapshot.voltage,
        Some(Measured::reported(Voltage::from_millivolts(81_000)))
    );
    assert_eq!(
        snapshot.ebike_assist_level,
        Some(Measured::reported(EbikeAssistLevel::from_level(4)))
    );
    assert_eq!(snapshot.ebike_assist_level_observed_at_ms(), Some(ms(100)));
    assert_eq!(
        snapshot.motor_temperature,
        Some(Measured::reported(Temperature::from_millicelsius(42_500)))
    );

    snapshot.apply_delta(TelemetryDelta {
        ebike_assist_level: Some(Measured::reported(EbikeAssistLevel::from_level(6))),
        ..TelemetryDelta::empty(ms(180))
    });
    snapshot.apply_delta(TelemetryDelta::empty(ms(200)));

    assert_eq!(
        snapshot.ebike_assist_level,
        Some(Measured::reported(EbikeAssistLevel::from_level(6)))
    );
    assert_eq!(snapshot.ebike_assist_level_observed_at_ms(), Some(ms(180)));
}

#[test]
fn controller_fault_and_refloat_warnings_are_retained_and_resolved_by_source() {
    let controller_fault = VescControllerFaultState {
        raw_code: 4,
        warning: Some(RideWarning::Error),
    };
    let package_warning = RideWarning::DutyPushback;

    for controller_first in [true, false] {
        let mut snapshot = TelemetrySnapshot::default();
        let controller = TelemetryDelta {
            vesc_fault: TelemetryFieldUpdate::Set(controller_fault),
            ..TelemetryDelta::empty(ms(10))
        };
        let package = TelemetryDelta {
            refloat_warning: Some(package_warning),
            ..TelemetryDelta::empty(ms(11))
        };
        if controller_first {
            snapshot.apply_delta(controller);
            snapshot.apply_delta(package);
        } else {
            snapshot.apply_delta(package);
            snapshot.apply_delta(controller);
        }

        assert_eq!(snapshot.vesc_fault_state(), Some(controller_fault));
        assert_eq!(snapshot.refloat_warning_source(), Some(package_warning));
        assert_eq!(
            snapshot.ride_warning,
            Some(RideWarning::Error),
            "controller fault wins in either packet order"
        );

        snapshot.apply_delta(TelemetryDelta::empty(ms(12)));
        assert_eq!(snapshot.vesc_fault_state(), Some(controller_fault));
        assert_eq!(snapshot.refloat_warning_source(), Some(package_warning));
        assert_eq!(snapshot.ride_warning, Some(RideWarning::Error));

        snapshot.apply_delta(TelemetryDelta {
            refloat_warning: Some(RideWarning::None),
            ..TelemetryDelta::empty(ms(13))
        });
        assert_eq!(snapshot.ride_warning, Some(RideWarning::Error));

        snapshot.apply_delta(TelemetryDelta {
            refloat_warning: Some(package_warning),
            ..TelemetryDelta::empty(ms(14))
        });
        snapshot.apply_delta(TelemetryDelta {
            vesc_fault: TelemetryFieldUpdate::Set(VescControllerFaultState {
                raw_code: 0,
                warning: None,
            }),
            ..TelemetryDelta::empty(ms(15))
        });
        assert_eq!(
            snapshot.vesc_fault_state().map(|fault| fault.raw_code),
            Some(0)
        );
        assert_eq!(snapshot.ride_warning, Some(package_warning));

        snapshot.apply_delta(TelemetryDelta {
            refloat_warning: Some(RideWarning::None),
            ..TelemetryDelta::empty(ms(16))
        });
        assert_eq!(snapshot.ride_warning, Some(RideWarning::None));
    }

    let unknown = VescControllerFaultState {
        raw_code: 42,
        warning: Some(RideWarning::Unknown),
    };
    let mut snapshot = TelemetrySnapshot::default();
    snapshot.apply_delta(TelemetryDelta {
        vesc_fault: TelemetryFieldUpdate::Set(unknown),
        ..TelemetryDelta::empty(ms(17))
    });
    assert_eq!(snapshot.vesc_fault_state(), Some(unknown));
    assert_eq!(snapshot.ride_warning, Some(RideWarning::Unknown));
    snapshot.apply_delta(TelemetryDelta {
        vesc_fault: TelemetryFieldUpdate::Invalid,
        ..TelemetryDelta::empty(ms(18))
    });
    assert_eq!(snapshot.vesc_fault_state(), None);
}

#[test]
fn unrelated_telemetry_does_not_clear_a_legacy_ride_warning() {
    let mut snapshot = TelemetrySnapshot {
        ride_warning: Some(RideWarning::Unknown),
        ..TelemetrySnapshot::default()
    };

    snapshot.apply_delta(TelemetryDelta {
        speed: Some(Measured::reported(Speed::from_millimetres_per_second(
            1_000,
        ))),
        ..TelemetryDelta::empty(ms(19))
    });

    assert_eq!(snapshot.ride_warning, Some(RideWarning::Unknown));
}

#[test]
fn legacy_ride_warning_survives_first_vesc_source_clear_and_active_transitions() {
    let legacy_warning = RideWarning::DutyPushback;
    let active_warning = RideWarning::Error;
    let mut snapshot = TelemetrySnapshot {
        ride_warning: Some(legacy_warning),
        ..TelemetrySnapshot::default()
    };

    snapshot.apply_delta(TelemetryDelta {
        vesc_fault: TelemetryFieldUpdate::Set(VescControllerFaultState {
            raw_code: 0,
            warning: None,
        }),
        ..TelemetryDelta::empty(ms(20))
    });
    assert_eq!(snapshot.ride_warning, Some(legacy_warning));
    assert_eq!(
        snapshot.reported_ride_warning_source(),
        Some(legacy_warning)
    );

    snapshot.apply_delta(TelemetryDelta {
        vesc_fault: TelemetryFieldUpdate::Set(VescControllerFaultState {
            raw_code: 42,
            warning: Some(active_warning),
        }),
        ..TelemetryDelta::empty(ms(21))
    });
    assert_eq!(snapshot.ride_warning, Some(active_warning));

    snapshot.apply_delta(TelemetryDelta {
        vesc_fault: TelemetryFieldUpdate::Set(VescControllerFaultState {
            raw_code: 0,
            warning: None,
        }),
        ..TelemetryDelta::empty(ms(22))
    });
    assert_eq!(snapshot.ride_warning, Some(legacy_warning));
}

#[test]
fn telemetry_delta_updates_footpad_without_clearing_other_fields() {
    let mut snapshot = TelemetrySnapshot::default();
    snapshot.apply_delta(TelemetryDelta {
        at_ms: ms(100),
        speed: Some(Measured::reported(Speed::from_millimetres_per_second(
            1_500,
        ))),
        ..TelemetryDelta::empty(ms(100))
    });
    snapshot.apply_delta(TelemetryDelta {
        at_ms: ms(150),
        footpad: Some(FootpadTelemetryPatch {
            contact: Some(FootpadContactObservation {
                state: 3,
                contact_state: Some(FootpadContactState::Both),
            }),
            adc1: Some(FootpadAdcReading {
                milliunits: 1_250,
                scale_max_milliunits: Some(3_300),
            }),
            adc2: Some(FootpadAdcReading {
                milliunits: 875,
                scale_max_milliunits: Some(3_300),
            }),
        }),
        ..TelemetryDelta::empty(ms(150))
    });

    assert_eq!(snapshot.at_ms, Some(ms(150)));
    assert_eq!(snapshot.speed_observed_at_ms, Some(ms(100)));
    assert_eq!(
        snapshot.speed,
        Some(Measured::reported(Speed::from_millimetres_per_second(
            1_500
        )))
    );
    assert_eq!(
        snapshot.footpad,
        Some(FootpadTelemetry {
            state: 3,
            contact_state: Some(FootpadContactState::Both),
            adc1: Some(FootpadAdcReading {
                milliunits: 1_250,
                scale_max_milliunits: Some(3_300),
            }),
            adc2: Some(FootpadAdcReading {
                milliunits: 875,
                scale_max_milliunits: Some(3_300),
            }),
        })
    );
}

#[test]
fn footpad_patch_preserves_independent_channel_timestamps_and_values() {
    let mut snapshot = TelemetrySnapshot::default();
    snapshot.apply_delta(TelemetryDelta {
        at_ms: ms(100),
        footpad: Some(FootpadTelemetryPatch {
            contact: Some(FootpadContactObservation {
                state: 1,
                contact_state: Some(FootpadContactState::Left),
            }),
            adc1: Some(FootpadAdcReading {
                milliunits: 0,
                scale_max_milliunits: Some(4_095),
            }),
            adc2: None,
        }),
        ..TelemetryDelta::empty(ms(100))
    });
    snapshot.apply_delta(TelemetryDelta {
        at_ms: ms(200),
        footpad: Some(FootpadTelemetryPatch {
            contact: None,
            adc1: None,
            adc2: Some(FootpadAdcReading {
                milliunits: 2_048,
                scale_max_milliunits: Some(4_095),
            }),
        }),
        ..TelemetryDelta::empty(ms(200))
    });

    assert_eq!(snapshot.footpad_contact_observed_at_ms(), Some(ms(100)));
    assert_eq!(snapshot.footpad_adc1_observed_at_ms(), Some(ms(100)));
    assert_eq!(snapshot.footpad_adc2_observed_at_ms(), Some(ms(200)));
    let footpad = snapshot.footpad.expect("footpad");
    assert_eq!(footpad.contact_state, Some(FootpadContactState::Left));
    assert_eq!(
        footpad.adc1,
        Some(FootpadAdcReading {
            milliunits: 0,
            scale_max_milliunits: Some(4_095),
        }),
        "valid zero and independent ADC1 must be preserved"
    );
    assert_eq!(
        footpad.adc2,
        Some(FootpadAdcReading {
            milliunits: 2_048,
            scale_max_milliunits: Some(4_095),
        })
    );
}

#[test]
fn zero_measurement_is_not_unknown() {
    let mut snapshot = TelemetrySnapshot::default();
    snapshot.apply_delta(TelemetryDelta {
        at_ms: ms(200),
        speed: Some(Measured::reported(Speed::from_millimetres_per_second(0))),
        battery_current: Some(Measured::reported(BatteryCurrent::Zero)),
        ..TelemetryDelta::empty(ms(200))
    });

    assert_eq!(
        snapshot.speed,
        Some(Measured::reported(Speed::from_millimetres_per_second(0)))
    );
    assert_eq!(
        snapshot.battery_current,
        Some(Measured::reported(BatteryCurrent::Zero))
    );
    assert_eq!(snapshot.motor_current, None);
}

#[test]
fn duration_quantity_converts_protocol_time_units_to_milliseconds() {
    assert_eq!(Duration::from_milliseconds(750).as_milliseconds(), 750);
    assert_eq!(Duration::from_seconds(11).as_milliseconds(), 11_000);
    assert_eq!(Duration::from_minutes(15).as_milliseconds(), 900_000);
    assert_eq!(Duration::from_minutes(15).as_seconds(), 900);
    assert_eq!(Duration::from_minutes(15).as_minutes(), 15);
}

#[test]
fn battery_quantity_types_preserve_capacity_and_energy_units() {
    assert_eq!(
        Capacity::from_milliamp_hours(10_000).as_milliamp_hours(),
        10_000
    );
    assert_eq!(Energy::from_watt_hours(900).as_watt_hours(), 900);
    assert_eq!(
        BatteryCurrent::current_out(1_250).magnitude_milliamps(),
        1_250
    );
    assert_eq!(PhaseCurrent::from_amps_f32(-1.25).as_milliamps(), -1_250);
    assert_eq!(PeakCurrent::from_milliamps(1_250).as_milliamps(), 1_250);
    assert_eq!(PeakCurrent::from_amps_f32(-1.25).as_milliamps(), -1_250);
}

#[test]
fn signal_strength_quantity_preserves_dbm_unit() {
    let signal = crate::SignalStrength::from_dbm(-61);
    assert_eq!(signal.as_dbm(), -61);
    assert_eq!(signal.as_quality_percent(), 78);
    assert_eq!(
        <crate::SignalStrength as crate::QuantityDisplayValue>::display_value(signal),
        78
    );
    assert_eq!(
        crate::SignalStrength::from_dbm(-120).as_quality_percent(),
        0
    );
}

#[test]
fn rotational_speed_quantity_preserves_erpm_unit() {
    assert_eq!(crate::RotationalSpeed::from_erpm(4_500).as_erpm(), 4_500);
}

#[test]
fn rotational_speed_quantity_converts_to_linear_speed_with_drive_geometry() {
    let wheel = Distance::from_millimetres(2_100);

    assert_eq!(
        crate::RotationalSpeed::from_erpm(4_500).as_speed(15, 1, wheel),
        Some(Speed::from_millimetres_per_second(10_500))
    );
    assert_eq!(
        crate::RotationalSpeed::from_erpm(4_500).as_speed(15, 2, wheel),
        Some(Speed::from_millimetres_per_second(5_250))
    );
    assert_eq!(
        crate::RotationalSpeed::from_erpm(4_500).as_speed(0, 1, wheel),
        None
    );
}

#[test]
fn tachometer_reading_quantity_preserves_signed_counts() {
    assert_eq!(
        crate::TachometerReading::from_counts(-21_973).as_counts(),
        -21_973
    );
}

#[test]
fn distance_offset_quantity_preserves_signed_length_unit() {
    assert_eq!(
        crate::DistanceOffset::from_metres(805).as_millimetres(),
        805_000
    );
    assert_eq!(
        crate::DistanceOffset::from_metres(-2).as_millimetres(),
        -2_000
    );
}

#[test]
fn measured_constructors_preserve_provenance_and_verification() {
    let reported = Measured::reported(7);
    let calculated = Measured::calculated(11);
    let estimated = Measured::estimated(13);

    assert_eq!(reported.source, ValueSource::Reported);
    assert_eq!(reported.quality, ValueQuality::Known);
    assert_eq!(reported.verification, VerificationStatus::HardwareVerified);

    assert_eq!(calculated.source, ValueSource::Calculated);
    assert_eq!(calculated.quality, ValueQuality::Known);
    assert_eq!(calculated.verification, VerificationStatus::Inferred);

    assert_eq!(estimated.source, ValueSource::Estimated);
    assert_eq!(estimated.quality, ValueQuality::Inferred);
    assert_eq!(estimated.verification, VerificationStatus::Inferred);
}

#[test]
fn telemetry_keeps_distinct_current_temperature_and_estimate_fields() {
    let mut snapshot = TelemetrySnapshot::default();
    let estimated_level = Measured::estimated(BatteryLevel::from_percent(76));

    snapshot.apply_delta(TelemetryDelta {
        at_ms: ms(300),
        battery_current: Some(Measured::reported(BatteryCurrent::current_in(1_200))),
        motor_current: Some(Measured::reported(PhaseCurrent::from_milliamps(3_400))),
        controller_temperature: Some(Measured::reported(Temperature::from_millicelsius(35_000))),
        motor_temperature: Some(Measured::reported(Temperature::from_millicelsius(45_000))),
        battery_temperature: Some(Measured::reported(Temperature::from_millicelsius(31_000))),
        battery_level_reported: Some(Measured::reported(BatteryLevel::from_percent(80))),
        battery_level_estimated: TelemetryFieldUpdate::Set(estimated_level),
        ..TelemetryDelta::empty(ms(300))
    });

    assert_eq!(
        snapshot.battery_current,
        Some(Measured::reported(BatteryCurrent::current_in(1_200)))
    );
    assert_eq!(
        snapshot.motor_current,
        Some(Measured::reported(PhaseCurrent::from_milliamps(3_400)))
    );
    assert_eq!(
        snapshot.controller_temperature,
        Some(Measured::reported(Temperature::from_millicelsius(35_000)))
    );
    assert_eq!(
        snapshot.controller_temperature_observed_at_ms(),
        Some(ms(300))
    );
    assert_eq!(
        snapshot.motor_temperature,
        Some(Measured::reported(Temperature::from_millicelsius(45_000)))
    );
    assert_eq!(snapshot.motor_temperature_observed_at_ms(), Some(ms(300)));
    assert_eq!(
        snapshot.battery_temperature,
        Some(Measured::reported(Temperature::from_millicelsius(31_000)))
    );
    assert_eq!(snapshot.battery_temperature_observed_at_ms(), Some(ms(300)));
    assert_eq!(
        snapshot.battery_level_reported,
        Some(Measured::reported(BatteryLevel::from_percent(80)))
    );
    assert_eq!(
        snapshot.battery_level_reported_observed_at_ms(),
        Some(ms(300))
    );
    assert_eq!(snapshot.battery_level_estimated, Some(estimated_level));
    assert_eq!(
        snapshot.battery_level_estimated_observed_at_ms(),
        Some(ms(300))
    );
    assert_eq!(
        snapshot
            .battery_level_estimated
            .map(|value| value.verification),
        Some(VerificationStatus::Inferred)
    );
}

#[test]
fn retained_power_keeps_its_own_observation_timestamp() {
    let mut snapshot = TelemetrySnapshot::default();
    snapshot.apply_delta(TelemetryDelta {
        at_ms: ms(0),
        power: Some(Measured::reported(Power::from_milliwatts(600_000))),
        ..TelemetryDelta::empty(ms(0))
    });
    assert_eq!(snapshot.power_observed_at_ms(), Some(ms(0)));

    snapshot.apply_delta(TelemetryDelta {
        at_ms: ms(2_500),
        speed: Some(Measured::reported(Speed::from_millimetres_per_second(0))),
        ..TelemetryDelta::empty(ms(2_500))
    });
    assert_eq!(snapshot.power_observed_at_ms(), Some(ms(0)));
}

#[test]
fn estimated_battery_invalidation_preserves_reported_battery_and_voltage() {
    let mut snapshot = TelemetrySnapshot::default();
    snapshot.apply_delta(TelemetryDelta {
        battery_level_estimated: TelemetryFieldUpdate::Set(Measured::estimated(
            BatteryLevel::from_percent(45),
        )),
        battery_level_reported: Some(Measured::reported(BatteryLevel::from_percent(50))),
        voltage: Some(Measured::reported(Voltage::from_millivolts(37_500))),
        ..TelemetryDelta::empty(ms(1))
    });
    let before = snapshot;
    snapshot.apply_delta(TelemetryDelta::empty(ms(2)));
    assert_eq!(
        snapshot.battery_level_estimated,
        before.battery_level_estimated
    );
    assert_eq!(
        snapshot.battery_level_estimated_observed_at_ms(),
        before.battery_level_estimated_observed_at_ms()
    );
    assert_eq!(
        snapshot.battery_level_reported_observed_at_ms(),
        before.battery_level_reported_observed_at_ms()
    );
    let invalid = TelemetryDelta {
        battery_level_estimated: TelemetryFieldUpdate::Invalid,
        ..TelemetryDelta::empty(ms(3))
    };
    let dto = TelemetryDeltaDto::from(invalid);
    assert_eq!(dto.battery_level_estimated, TelemetryFieldUpdate::Invalid);
    snapshot.apply_delta(invalid);
    assert_eq!(snapshot.battery_level_estimated, None);
    assert_eq!(snapshot.battery_level_estimated_observed_at_ms(), None);
    assert_eq!(
        snapshot.battery_level_reported,
        before.battery_level_reported
    );
    assert_eq!(snapshot.voltage, before.voltage);
    let zero = Measured::estimated(BatteryLevel::from_percent(0));
    let restored = TelemetryDelta {
        battery_level_estimated: TelemetryFieldUpdate::Set(zero),
        ..TelemetryDelta::empty(ms(4))
    };
    assert_eq!(
        TelemetryDeltaDto::from(restored).battery_level_estimated,
        TelemetryFieldUpdate::Set(zero.into())
    );
    snapshot.apply_delta(restored);
    assert_eq!(snapshot.battery_level_estimated, Some(zero));
    assert_eq!(
        snapshot.battery_level_estimated_observed_at_ms(),
        Some(ms(4))
    );
    assert_eq!(
        crate::TelemetrySnapshotDto::from(snapshot).battery_level_estimated,
        Some(zero.into())
    );
    assert_eq!(
        snapshot.battery_level_reported,
        before.battery_level_reported
    );
    assert_eq!(snapshot.voltage, before.voltage);
    assert_eq!(
        snapshot.voltage_observed_at_ms,
        before.voltage_observed_at_ms
    );
}

#[test]
fn telemetry_delta_can_be_emitted_as_device_event() {
    let delta = TelemetryDelta {
        at_ms: ms(400),
        distance: Some(Measured::reported(Distance::from_millimetres(12_345))),
        ..TelemetryDelta::empty(ms(400))
    };

    assert_eq!(
        DeviceEvent::Telemetry(delta),
        DeviceEvent::Telemetry(TelemetryDelta {
            at_ms: ms(400),
            distance: Some(Measured::reported(Distance::from_millimetres(12_345))),
            ..TelemetryDelta::empty(ms(400))
        })
    );
}

#[test]
fn firmware_response_preserves_version_fields_and_evidence() {
    let response = crate::FirmwareInfo {
        protocol_version: Some(Measured::reported(3)),
        firmware_major: Some(Measured::reported(1)),
        firmware_minor: Some(Measured::reported(14)),
        firmware_patch: None,
        build_id: Some(crate::RawFieldValue::new(0x20, 0x0000_1234)),
    };

    assert_eq!(response.protocol_version, Some(Measured::reported(3)));
    assert_eq!(response.firmware_patch, None);
    assert_eq!(
        response.build_id,
        Some(crate::RawFieldValue::new(0x20, 0x0000_1234))
    );
}

#[test]
fn battery_response_distinguishes_reported_estimated_and_unknown_percent() {
    let battery = crate::BatteryInfo {
        voltage: Some(Measured::reported(Voltage::from_millivolts(80_400))),
        current: Some(Measured::reported(BatteryCurrent::Zero)),
        level_reported: Some(Measured::reported(BatteryLevel::from_percent(0))),
        level_estimated: Some(Measured::estimated(BatteryLevel::from_percent(42))),
        temperature: None,
        raw_state: None,
    };
    let response = crate::BatteryPagePayload::Raw(crate::BatteryRawPage::new(
        crate::BatteryPageMetadata::raw(
            crate::ProtocolSelector::new(8),
            VerificationStatus::SourceVerified,
        ),
        battery,
    ));

    assert_eq!(
        response.page(),
        crate::BatteryPageMetadata::raw(
            crate::ProtocolSelector::new(8),
            VerificationStatus::SourceVerified,
        )
    );
    assert_eq!(
        response.battery().current,
        Some(Measured::reported(BatteryCurrent::Zero))
    );
    assert_eq!(
        response.battery().level_reported,
        Some(Measured::reported(BatteryLevel::from_percent(0)))
    );
    assert_eq!(
        response.battery().voltage.map(|value| value.verification),
        Some(VerificationStatus::HardwareVerified)
    );
    assert_eq!(
        response
            .battery()
            .level_estimated
            .map(|value| value.verification),
        Some(VerificationStatus::Inferred)
    );
    assert_eq!(response.battery().temperature, None);
}

#[test]
fn diagnostic_detail_preserves_raw_field_identifier_and_severity() {
    let detail = crate::DiagnosticDetail {
        field: crate::RawFieldValue::new(0x55, -7),
        severity: crate::DiagnosticSeverity::Warning,
        quality: ValueQuality::Inferred,
        verification: VerificationStatus::Inferred,
    };

    assert_eq!(detail.field.id, 0x55);
    assert_eq!(detail.field.value, -7);
    assert_eq!(detail.severity, crate::DiagnosticSeverity::Warning);
    assert_eq!(detail.quality, ValueQuality::Inferred);
    assert_eq!(detail.verification, VerificationStatus::Inferred);
}

#[test]
fn settings_readback_entry_carries_numeric_values_without_writes() {
    let entry = crate::SettingsEntry {
        field: crate::RawFieldValue::new(0x10, 2),
        source: ValueSource::Reported,
        quality: ValueQuality::Known,
        verification: VerificationStatus::HardwareVerified,
    };
    let response = crate::SettingsReadback::available([Some(entry), None, None, None]);

    assert_eq!(
        response.availability(),
        crate::SettingsReadbackAvailability::Available
    );
    assert_eq!(response.entries()[0], Some(entry));
    assert_eq!(response.entries()[1], None);
    assert_eq!(
        response.entries()[0].map(|entry| entry.verification),
        Some(VerificationStatus::HardwareVerified)
    );
}

#[test]
fn settings_readback_preserves_the_eighteenth_entry() {
    assert_eq!(crate::SettingsReadback::capacity(), 18);
    let entry = crate::SettingsEntry {
        field: crate::RawFieldValue::new(0x11, 3),
        source: ValueSource::Reported,
        quality: ValueQuality::Known,
        verification: VerificationStatus::SourceVerified,
    };
    let mut entries = [None; 18];
    entries[17] = Some(entry);

    let response = crate::SettingsReadback::available(entries);

    assert_eq!(response.entries()[17], Some(entry));
}

#[test]
fn settings_storage_preserves_sparse_slots_full_width_values_and_provenance() {
    for source in [
        ValueSource::Reported,
        ValueSource::Calculated,
        ValueSource::Estimated,
    ] {
        for quality in [ValueQuality::Known, ValueQuality::Inferred] {
            for verification in [
                VerificationStatus::Unverified,
                VerificationStatus::Inferred,
                VerificationStatus::SourceVerified,
                VerificationStatus::HardwareVerified,
                VerificationStatus::SourceAndHardwareVerified,
            ] {
                let mut entries = [None; 18];
                entries[0] = Some(crate::SettingsEntry {
                    field: crate::RawFieldValue::new(0, i64::MIN),
                    source,
                    quality,
                    verification,
                });
                entries[17] = Some(crate::SettingsEntry {
                    field: crate::RawFieldValue::new(u16::MAX, i64::MAX),
                    source,
                    quality,
                    verification,
                });
                assert_eq!(
                    crate::SettingsReadback::available(entries).entries(),
                    entries
                );
            }
        }
    }
    assert_eq!(crate::SettingsReadback::unavailable().entries(), [None; 18]);
    assert_eq!(crate::SettingsReadback::unsupported().entries(), [None; 18]);
}

#[test]
fn inline_response_storage_stays_compact() {
    assert!(size_of::<super::StoredSettingsEntry>() <= 16);
    assert!(size_of::<crate::SettingsReadback>() <= 296);
    assert!(size_of::<crate::ReadOnlyResponse>() <= 304);
    assert!(size_of::<DeviceEvent>() <= 304);
    assert!(size_of::<SessionOutput>() <= 304);
}

#[test]
fn fault_history_readback_separates_unknown_code_from_since_distance() {
    let code = crate::FaultCode::unknown(crate::RawFieldValue::new(0x0040, 1));
    let last_fault = crate::FaultHistoryEntry::reported_unknown(code);
    let distance = Measured::reported(Distance::from_millimetres(61_456_941));
    let readback = crate::FaultHistoryReadback::fault_since(last_fault, Some(distance));

    assert_eq!(
        readback.availability(),
        crate::FaultHistoryAvailability::Available
    );
    assert_eq!(readback.last_fault(), Some(last_fault));
    assert_eq!(readback.last_fault().expect("fault").code, code);
    assert_eq!(readback.since_distance(), Some(distance));
    assert_eq!(
        crate::FaultHistoryReadback::no_fault_since(distance).last_fault(),
        None
    );
    assert_eq!(
        crate::FaultHistoryReadback::unavailable().availability(),
        crate::FaultHistoryAvailability::Unavailable
    );
    assert_eq!(
        crate::FaultHistoryReadback::unsupported().availability(),
        crate::FaultHistoryAvailability::Unsupported
    );
}

#[test]
fn registry_entry_represents_capture_backed_aero_metadata() {
    const AERO_GATT: [crate::GattFingerprint; 1] = [crate::GattFingerprint {
        service: GattChannel::from_bytes([
            0x00, 0x00, 0xff, 0xe0, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0x80, 0x5f, 0x9b,
            0x34, 0xfb,
        ]),
        characteristic: GattChannel::from_bytes([
            0x00, 0x00, 0xff, 0xe1, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0x80, 0x5f, 0x9b,
            0x34, 0xfb,
        ]),
        roles: crate::GattRoles::empty()
            .with_read()
            .with_write()
            .with_write_without_response()
            .with_notify(),
        verification: VerificationStatus::HardwareVerified,
    }];
    const AERO_BMS_SELECTORS: [crate::BmsPageSelectorSpec; 2] = [
        crate::BmsPageSelectorSpec {
            selector: crate::ProtocolSelector::new(0),
            kind: crate::BatteryPageKind::Metadata,
            verification: VerificationStatus::HardwareVerified,
        },
        crate::BmsPageSelectorSpec {
            selector: crate::ProtocolSelector::new(1),
            kind: crate::BatteryPageKind::CellVoltage,
            verification: VerificationStatus::HardwareVerified,
        },
    ];
    let entry = crate::ModelRegistryEntry {
        manufacturer: crate::ManufacturerKey::new("NOSFET"),
        model: crate::ModelKey::new("Aero"),
        protocol_family: crate::ProtocolFamily::VeteranLeaperkimNosfet,
        advertised_name_hints: &["NF2557"],
        wire_model_id: Some(crate::VerifiedValue {
            value: 43_u16,
            verification: VerificationStatus::HardwareVerified,
        }),
        battery: Some(crate::BatterySpec {
            series_cells: SeriesCount::new(30),
            nominal_capacity: Some(Capacity::from_milliamp_hours(10_000)),
            voltage_range: Voltage::from_millivolts(99_180)..=Voltage::from_millivolts(123_370),
            verification: VerificationStatus::SourceAndHardwareVerified,
        }),
        bms: Some(crate::BmsLayoutSpec {
            series_cells: SeriesCount::new(30),
            parallel_packs: ParallelCount::new(2),
            cell_values_per_page: crate::BmsCellValuesPerPage::new(15),
            temperature_values_per_page: crate::BmsTemperatureValuesPerPage::new(6),
            selectors: &AERO_BMS_SELECTORS,
            verification: VerificationStatus::HardwareVerified,
        }),
        gatt: &AERO_GATT,
        capabilities: crate::Capabilities::from_supported_commands([
            crate::CommandKind::RequestIdentity,
            crate::CommandKind::RequestTelemetry,
            crate::CommandKind::RequestFirmwareInfo,
            crate::CommandKind::RequestBatteryInfo,
            crate::CommandKind::RequestFaultHistory,
        ]),
        verification: VerificationStatus::HardwareVerified,
    };

    assert_eq!(entry.manufacturer, "NOSFET");
    assert_eq!(
        entry.protocol_family,
        crate::ProtocolFamily::VeteranLeaperkimNosfet
    );
    assert!(
        entry
            .capabilities
            .supports_command_kind(crate::CommandKind::RequestTelemetry)
    );
    assert!(
        !entry
            .capabilities
            .supports_command_kind(crate::CommandKind::SetRawMotorCurrent)
    );
    assert_eq!(entry.wire_model_id.map(|model_id| model_id.value), Some(43));
    assert!(entry.gatt[0].roles.supports_read());
    assert!(entry.gatt[0].roles.supports_write());
    assert!(entry.gatt[0].roles.supports_write_without_response());
    assert!(entry.gatt[0].roles.supports_notify());
    assert!(!entry.gatt[0].roles.supports_indicate());
    let bms = entry
        .bms
        .expect("Aero registry entry should carry BMS layout");
    assert_eq!(bms.series_cells, SeriesCount::new(30));
    assert_eq!(bms.parallel_packs, ParallelCount::new(2));
    assert_eq!(bms.selectors[1].kind, crate::BatteryPageKind::CellVoltage);
}

#[test]
fn registry_hash_sha256_empty_golden() {
    // SHA-256 reference: b"cutout-registry-sha256-v1" followed by
    // an eight-byte little-endian zero entry count.
    assert_eq!(
        crate::registry_entries_hash(&[]),
        [
            0x62, 0x84, 0x6f, 0x95, 0xce, 0x06, 0x71, 0x09, 0xf0, 0xe4, 0xb1, 0xb2, 0x9f, 0x4f,
            0xfe, 0xc6, 0x7b, 0xab, 0x7f, 0x27, 0x80, 0xa1, 0x9c, 0x9f, 0xf2, 0xb4, 0x8e, 0x8d,
            0x2f, 0xe0, 0xdc, 0x6a,
        ]
    );
}

fn populated_hash_entry() -> crate::ModelRegistryEntry {
    let mut entry = sample_registry_entry_with_bms("NOSFET", "Aero", 30, 2);
    entry.wire_model_id = Some(crate::VerifiedValue {
        value: 43,
        verification: VerificationStatus::HardwareVerified,
    });
    entry.battery = Some(crate::BatterySpec {
        series_cells: SeriesCount::new(30),
        nominal_capacity: Some(Capacity::from_milliamp_hours(10_000)),
        voltage_range: Voltage::from_millivolts(99_180)..=Voltage::from_millivolts(123_370),
        verification: VerificationStatus::SourceAndHardwareVerified,
    });
    entry
}

#[test]
fn registry_hash_sha256_populated_golden() {
    // Independent hashlib.sha256 reference over the canonical domain,
    // entry count and fixed fields, including wire ID, battery, BMS,
    // GATT roles, capability flags and verification discriminants.
    assert_eq!(
        crate::registry_entries_hash(&[&populated_hash_entry()]),
        [
            0x36, 0xda, 0x0d, 0x66, 0xcf, 0x0c, 0x91, 0x9d, 0xc2, 0xa6, 0x06, 0x76, 0x05, 0xee,
            0xa9, 0xf0, 0xcf, 0x46, 0xcd, 0xbf, 0x77, 0xd0, 0xdc, 0x8c, 0x56, 0x2d, 0xcd, 0x6f,
            0x91, 0xa9, 0xa5, 0x91,
        ]
    );
}

#[test]
fn registry_hash_sha256_preserves_entry_order_and_optional_fields() {
    let populated = populated_hash_entry();
    let absent = sample_registry_entry("NOSFET", "Aero");
    assert_eq!(
        crate::registry_entries_hash(&[&absent]),
        [
            0x7f, 0x11, 0xd5, 0xa6, 0x2b, 0x56, 0x62, 0xd2, 0xf8, 0xec, 0x9a, 0xfc, 0xa2, 0x6f,
            0x69, 0x42, 0x02, 0x3a, 0xf3, 0xde, 0xf7, 0x5c, 0x2a, 0x65, 0x7e, 0x44, 0x0d, 0xdd,
            0x06, 0xfe, 0x44, 0x5a,
        ]
    );
    assert_eq!(
        crate::registry_entries_hash(&[&populated, &absent]),
        [
            0x56, 0xce, 0xda, 0x48, 0x8e, 0xf2, 0x6c, 0x5d, 0xb8, 0x5a, 0xc9, 0x50, 0xa1, 0x15,
            0xf8, 0x12, 0x3d, 0xf3, 0xec, 0x5f, 0xe9, 0xd8, 0xcb, 0x04, 0x27, 0x92, 0xe9, 0xdf,
            0xee, 0xef, 0xb7, 0x24,
        ]
    );
    assert_eq!(
        crate::registry_entries_hash(&[&absent, &populated]),
        [
            0xc6, 0x7a, 0xa3, 0x37, 0x51, 0xc9, 0x11, 0x63, 0xa9, 0xe5, 0xf5, 0xf9, 0x1c, 0xcf,
            0xaf, 0xaa, 0x27, 0xad, 0xa9, 0x5a, 0xbd, 0x0a, 0x12, 0x68, 0xd6, 0x99, 0xf0, 0x54,
            0x8f, 0x1d, 0x1f, 0x98,
        ]
    );
}

#[test]
fn registry_hash_preserves_canonical_value_boundaries() {
    let first = sample_registry_entry("AB", "C");
    let second = sample_registry_entry("A", "BC");
    assert_ne!(
        crate::registry_entries_hash(&[&first]),
        crate::registry_entries_hash(&[&second])
    );

    let absent = sample_registry_entry("NOSFET", "Aero");
    let mut zero = absent.clone();
    zero.wire_model_id = Some(crate::VerifiedValue {
        value: 0,
        verification: VerificationStatus::Unverified,
    });
    assert_ne!(
        crate::registry_entries_hash(&[&absent]),
        crate::registry_entries_hash(&[&zero])
    );

    let mut absent_capacity = populated_hash_entry();
    absent_capacity.battery.as_mut().unwrap().nominal_capacity = None;
    let mut zero_capacity = absent_capacity.clone();
    zero_capacity.battery.as_mut().unwrap().nominal_capacity =
        Some(Capacity::from_milliamp_hours(0));
    assert_ne!(
        crate::registry_entries_hash(&[&absent_capacity]),
        crate::registry_entries_hash(&[&zero_capacity])
    );
}

#[test]
fn registry_hash_is_stable_for_same_entries() {
    let entry = sample_registry_entry("NOSFET", "Aero");

    assert_eq!(
        crate::registry_entries_hash(&[&entry]),
        crate::registry_entries_hash(&[&entry])
    );
}

#[test]
fn registry_hash_changes_when_entry_metadata_changes() {
    let aero = sample_registry_entry("NOSFET", "Aero");
    let aeon = sample_registry_entry("NOSFET", "Aeon");

    assert_ne!(
        crate::registry_entries_hash(&[&aero]),
        crate::registry_entries_hash(&[&aeon])
    );
}

#[test]
fn registry_hash_changes_when_bms_layout_changes() {
    let without_bms = sample_registry_entry("NOSFET", "Aero");
    let with_bms = sample_registry_entry_with_bms("NOSFET", "Aero", 30, 2);

    assert_ne!(
        crate::registry_entries_hash(&[&without_bms]),
        crate::registry_entries_hash(&[&with_bms])
    );
}

#[test]
fn registry_validation_accepts_well_formed_entries() {
    let aero = sample_registry_entry("NOSFET", "Aero");
    let falcon = sample_registry_entry("Begode", "Falcon");

    assert_eq!(crate::validate_registry_entries(&[&aero, &falcon]), Ok(()));
}

#[test]
fn registry_validation_rejects_empty_manufacturer_or_model() {
    let empty_manufacturer = sample_registry_entry("", "Aero");
    let empty_model = sample_registry_entry("NOSFET", "");

    assert_eq!(
        crate::validate_registry_entries(&[&empty_manufacturer]),
        Err(crate::RegistryValidationError::EmptyManufacturer { index: 0 })
    );
    assert_eq!(
        crate::validate_registry_entries(&[&empty_model]),
        Err(crate::RegistryValidationError::EmptyModel { index: 0 })
    );
}

#[test]
fn registry_validation_rejects_duplicate_model_keys() {
    let first = sample_registry_entry("NOSFET", "Aero");
    let duplicate = sample_registry_entry("NOSFET", "Aero");

    assert_eq!(
        crate::validate_registry_entries(&[&first, &duplicate]),
        Err(crate::RegistryValidationError::DuplicateModel {
            index: 1,
            first_index: 0,
        })
    );
}

#[test]
fn registry_validation_rejects_conflicting_wire_model_claims() {
    let mut first = sample_registry_entry("NOSFET", "Aero");
    first.wire_model_id = Some(crate::VerifiedValue {
        value: 43,
        verification: VerificationStatus::HardwareVerified,
    });
    let mut duplicate_wire_id = sample_registry_entry("NOSFET", "Aero Pro");
    duplicate_wire_id.wire_model_id = Some(crate::VerifiedValue {
        value: 43,
        verification: VerificationStatus::Inferred,
    });

    assert_eq!(
        crate::validate_registry_entries(&[&first, &duplicate_wire_id]),
        Err(crate::RegistryValidationError::ConflictingWireModelId {
            index: 1,
            first_index: 0,
        })
    );
}

#[test]
fn registry_validation_rejects_missing_gatt_fingerprint() {
    let mut entry = sample_registry_entry("NOSFET", "Aero");
    entry.gatt = &[];

    assert_eq!(
        crate::validate_registry_entries(&[&entry]),
        Err(crate::RegistryValidationError::MissingGattFingerprint { index: 0 })
    );
}

#[test]
fn registry_validation_rejects_empty_capabilities() {
    let mut entry = sample_registry_entry("NOSFET", "Aero");
    entry.capabilities = crate::Capabilities::default();

    assert_eq!(
        crate::validate_registry_entries(&[&entry]),
        Err(crate::RegistryValidationError::EmptyCapabilities { index: 0 })
    );
}

#[test]
fn model_authoring_emits_static_registry_and_catalog_entries() {
    const AUTHORING: crate::CompleteModelAuthoring = crate::ModelAuthoring::new()
        .manufacturer(crate::ManufacturerKey::new("TypedCo"))
        .model(crate::ModelKey::new("Typed Model"))
        .family(crate::FamilyKey::new(
            crate::ProtocolFamily::VeteranLeaperkimNosfet,
        ))
        .advertised_name_hints(&["TypedHint"])
        .gatt(&STATIC_SAMPLE_GATT)
        .capabilities(crate::Capabilities::from_supported_commands([
            crate::CommandKind::RequestIdentity,
            crate::CommandKind::RequestTelemetry,
        ]))
        .verification(VerificationStatus::Inferred)
        .active_runtime(
            crate::ParserKey::new("typed-parser"),
            crate::SessionKey::new("typed-session"),
        );
    static AUTHORED_MODEL: crate::ModelRegistryEntry = AUTHORING.registry_entry();
    const CATALOG: [crate::ModelCatalogEntry; 1] = [AUTHORING.catalog_entry(&AUTHORED_MODEL)];

    assert_eq!(crate::validate_model_catalog(&CATALOG), Ok(()));
    assert_eq!(
        crate::ModelCatalog::new(&CATALOG)
            .find_model(
                crate::ManufacturerKey::new("TypedCo"),
                crate::ModelKey::new("Typed Model")
            )
            .map(|entry| entry.registration.parser),
        Some(Some(crate::ParserKey::new("typed-parser")))
    );
}

#[test]
fn catalog_entry_exposes_typed_keys_for_common_model_path() {
    let catalog = crate::ModelCatalogEntry {
        registry: &STATIC_AERO_REGISTRY_ENTRY,
        registration: crate::ModelRuntimeRegistration {
            parser: Some(crate::ParserKey::new("test-parser")),
            session: Some(crate::SessionKey::new("test-session")),
        },
    };

    assert_eq!(catalog.manufacturer_key().as_str(), "NOSFET");
    assert_eq!(catalog.model_key().as_str(), "Aero");
    assert_eq!(
        catalog.family_key().protocol_family(),
        crate::ProtocolFamily::VeteranLeaperkimNosfet
    );
    assert_eq!(crate::validate_model_catalog(&[catalog]), Ok(()));
}

#[test]
fn catalog_validation_rejects_missing_active_registrations() {
    let missing_parser = crate::ModelCatalogEntry {
        registry: &STATIC_AERO_REGISTRY_ENTRY,
        registration: crate::ModelRuntimeRegistration {
            parser: None,
            session: Some(crate::SessionKey::new("test-session")),
        },
    };
    let missing_session = crate::ModelCatalogEntry {
        registry: &STATIC_AERO_REGISTRY_ENTRY,
        registration: crate::ModelRuntimeRegistration {
            parser: Some(crate::ParserKey::new("test-parser")),
            session: None,
        },
    };

    assert_eq!(
        crate::validate_model_catalog(&[missing_parser]),
        Err(crate::RegistryValidationError::MissingParserRegistration { index: 0 })
    );
    assert_eq!(
        crate::validate_model_catalog(&[missing_session]),
        Err(crate::RegistryValidationError::MissingSessionRegistration { index: 0 })
    );
}

#[test]
fn catalog_lookup_uses_typed_keys_over_static_entries() {
    const CATALOG: [crate::ModelCatalogEntry; 1] = [crate::ModelCatalogEntry {
        registry: &STATIC_AERO_REGISTRY_ENTRY,
        registration: crate::ModelRuntimeRegistration {
            parser: Some(crate::ParserKey::new("test-parser")),
            session: Some(crate::SessionKey::new("test-session")),
        },
    }];
    let catalog = crate::ModelCatalog::new(&CATALOG);

    assert_eq!(
        catalog
            .find_model(
                crate::ManufacturerKey::new("NOSFET"),
                crate::ModelKey::new("Aero")
            )
            .map(|entry| entry.registry.model),
        Some(crate::ModelKey::new("Aero"))
    );
    assert_eq!(
        catalog
            .family_entries(crate::FamilyKey::new(
                crate::ProtocolFamily::VeteranLeaperkimNosfet
            ))
            .count(),
        1
    );
}

#[test]
fn catalog_lookup_finds_registered_parser_and_session_keys() {
    const CATALOG: [crate::ModelCatalogEntry; 1] = [crate::ModelCatalogEntry {
        registry: &STATIC_AERO_REGISTRY_ENTRY,
        registration: crate::ModelRuntimeRegistration {
            parser: Some(crate::ParserKey::new("test-parser")),
            session: Some(crate::SessionKey::new("test-session")),
        },
    }];
    let catalog = crate::ModelCatalog::new(&CATALOG);

    assert_eq!(
        catalog
            .find_parser(crate::ParserKey::new("test-parser"))
            .map(|entry| entry.model_key()),
        Some(crate::ModelKey::new("Aero"))
    );
    assert_eq!(
        catalog
            .find_session(crate::SessionKey::new("test-session"))
            .map(|entry| entry.model_key()),
        Some(crate::ModelKey::new("Aero"))
    );
    assert!(
        catalog
            .find_parser(crate::ParserKey::new("missing"))
            .is_none()
    );
    assert!(
        catalog
            .find_session(crate::SessionKey::new("missing"))
            .is_none()
    );
}

#[test]
fn catalog_resolves_borrowed_display_model_without_allocating_keys() {
    let entries = [crate::ModelCatalogEntry {
        registry: &STATIC_AERO_REGISTRY_ENTRY,
        registration: crate::ModelRuntimeRegistration {
            parser: Some(crate::ParserKey::new("test-parser")),
            session: Some(crate::SessionKey::new("test-session")),
        },
    }];
    let catalog = crate::ModelCatalog::new(&entries);

    assert_eq!(
        catalog
            .find_model_names("NOSFET", "Aero")
            .map(|entry| entry.model_key()),
        Some(crate::ModelKey::new("Aero"))
    );
    let crate::CatalogModelResolution::Matched(entry) =
        catalog.resolve_display_model(crate::ProtocolFamily::VeteranLeaperkimNosfet, "NOSFET Aero")
    else {
        panic!("display model should resolve");
    };
    assert_eq!(entry.model_key(), crate::ModelKey::new("Aero"));

    assert!(matches!(
        catalog.resolve_display_model(crate::ProtocolFamily::BegodeGotway, "NOSFET Aero"),
        crate::CatalogModelResolution::NoMatch
    ));
}

#[test]
fn catalog_resolves_advertised_name_hints_without_allocating_keys() {
    let entries = [crate::ModelCatalogEntry {
        registry: &STATIC_AERO_REGISTRY_ENTRY,
        registration: crate::ModelRuntimeRegistration {
            parser: Some(crate::ParserKey::new("test-parser")),
            session: Some(crate::SessionKey::new("test-session")),
        },
    }];
    let catalog = crate::ModelCatalog::new(&entries);

    let crate::CatalogModelResolution::Matched(entry) =
        catalog.resolve_advertised_name("Aero NF2557")
    else {
        panic!("advertised name should resolve through registry hints");
    };

    assert_eq!(
        entry.manufacturer_key(),
        crate::ManufacturerKey::new("NOSFET")
    );
    assert_eq!(entry.model_key(), crate::ModelKey::new("Aero"));
    assert!(matches!(
        catalog.resolve_advertised_name("mystery device"),
        crate::CatalogModelResolution::NoMatch
    ));
}

#[test]
fn catalog_display_model_resolution_reports_ambiguity() {
    static OTHER_AERO_REGISTRY_ENTRY: crate::ModelRegistryEntry = crate::ModelRegistryEntry {
        manufacturer: crate::ManufacturerKey::new("Other"),
        model: crate::ModelKey::new("Aero"),
        protocol_family: crate::ProtocolFamily::VeteranLeaperkimNosfet,
        advertised_name_hints: &[],
        wire_model_id: None,
        battery: None,
        bms: None,
        gatt: STATIC_AERO_REGISTRY_ENTRY.gatt,
        capabilities: STATIC_AERO_REGISTRY_ENTRY.capabilities,
        verification: VerificationStatus::Inferred,
    };
    let entries = [
        crate::ModelCatalogEntry {
            registry: &STATIC_AERO_REGISTRY_ENTRY,
            registration: crate::ModelRuntimeRegistration {
                parser: Some(crate::ParserKey::new("test-parser")),
                session: Some(crate::SessionKey::new("test-session")),
            },
        },
        crate::ModelCatalogEntry {
            registry: &OTHER_AERO_REGISTRY_ENTRY,
            registration: crate::ModelRuntimeRegistration {
                parser: Some(crate::ParserKey::new("other-parser")),
                session: Some(crate::SessionKey::new("other-session")),
            },
        },
    ];
    let catalog = crate::ModelCatalog::new(&entries);

    assert!(matches!(
        catalog.resolve_display_model(crate::ProtocolFamily::VeteranLeaperkimNosfet, "Aero"),
        crate::CatalogModelResolution::Ambiguous
    ));
}

#[test]
fn catalog_advertised_name_resolution_reports_ambiguity() {
    static OTHER_AERO_REGISTRY_ENTRY: crate::ModelRegistryEntry = crate::ModelRegistryEntry {
        manufacturer: crate::ManufacturerKey::new("Other"),
        model: crate::ModelKey::new("Shared"),
        protocol_family: crate::ProtocolFamily::VeteranLeaperkimNosfet,
        advertised_name_hints: &["NF2557"],
        wire_model_id: None,
        battery: None,
        bms: None,
        gatt: STATIC_AERO_REGISTRY_ENTRY.gatt,
        capabilities: STATIC_AERO_REGISTRY_ENTRY.capabilities,
        verification: VerificationStatus::Inferred,
    };
    let entries = [
        crate::ModelCatalogEntry {
            registry: &STATIC_AERO_REGISTRY_ENTRY,
            registration: crate::ModelRuntimeRegistration {
                parser: Some(crate::ParserKey::new("test-parser")),
                session: Some(crate::SessionKey::new("test-session")),
            },
        },
        crate::ModelCatalogEntry {
            registry: &OTHER_AERO_REGISTRY_ENTRY,
            registration: crate::ModelRuntimeRegistration {
                parser: Some(crate::ParserKey::new("other-parser")),
                session: Some(crate::SessionKey::new("other-session")),
            },
        },
    ];
    let catalog = crate::ModelCatalog::new(&entries);

    assert!(matches!(
        catalog.resolve_advertised_name("NF2557"),
        crate::CatalogModelResolution::Ambiguous
    ));
}

#[test]
fn synthetic_catalog_scales_to_one_thousand_models() {
    const MODEL_COUNT: usize = 1_000;
    let entries: Vec<_> = (0..MODEL_COUNT).map(synthetic_catalog_entry).collect();
    let registry_entries: Vec<_> = entries.iter().map(|entry| entry.registry).collect();
    let catalog = crate::ModelCatalog::new(&entries);

    assert_eq!(crate::validate_registry_entries(&registry_entries), Ok(()));
    assert_eq!(crate::validate_model_catalog(&entries), Ok(()));
    assert_eq!(
        catalog
            .find_model_names("Synthetic", "Model0999")
            .map(|entry| entry.registration.session),
        Some(Some(crate::SessionKey::new("synthetic-session-0999")))
    );
    let crate::CatalogModelResolution::Matched(entry) = catalog.resolve_advertised_name("PEV-0999")
    else {
        panic!("unique synthetic advertised hint should resolve");
    };
    assert_eq!(entry.registry.model, "Model0999");
}

#[test]
fn catalog_ambiguity_is_independent_of_registration_order() {
    let mut forward = vec![
        synthetic_catalog_entry_with_hint(1, "shared-hint"),
        synthetic_catalog_entry_with_hint(2, "shared-hint"),
    ];
    let mut reversed = forward.clone();
    reversed.reverse();

    assert!(matches!(
        crate::ModelCatalog::new(&forward).resolve_advertised_name("shared-hint"),
        crate::CatalogModelResolution::Ambiguous
    ));
    assert!(matches!(
        crate::ModelCatalog::new(&reversed).resolve_advertised_name("shared-hint"),
        crate::CatalogModelResolution::Ambiguous
    ));

    forward.reverse();
    assert_eq!(
        crate::validate_model_catalog(&forward),
        Ok(()),
        "shared advertised hints are ambiguous identity evidence, not invalid metadata"
    );
}

#[test]
fn registry_validation_rejects_invalid_gatt_fingerprints() {
    const INVALID_GATT: [crate::GattFingerprint; 1] = [crate::GattFingerprint {
        service: GattChannel::from_bytes([0x11; 16]),
        characteristic: GattChannel::from_bytes([0x22; 16]),
        roles: crate::GattRoles::empty(),
        verification: VerificationStatus::SourceVerified,
    }];
    let mut entry = sample_registry_entry("NOSFET", "Aero");
    entry.gatt = &INVALID_GATT;

    assert_eq!(
        crate::validate_registry_entries(&[&entry]),
        Err(crate::RegistryValidationError::InvalidGattFingerprint {
            index: 0,
            fingerprint_index: 0,
        })
    );
}

#[test]
fn bms_layout_spec_preserves_static_selector_map() {
    const SELECTORS: [crate::BmsPageSelectorSpec; 4] = [
        crate::BmsPageSelectorSpec {
            selector: crate::ProtocolSelector::new(0),
            kind: crate::BatteryPageKind::Metadata,
            verification: VerificationStatus::HardwareVerified,
        },
        crate::BmsPageSelectorSpec {
            selector: crate::ProtocolSelector::new(1),
            kind: crate::BatteryPageKind::CellVoltage,
            verification: VerificationStatus::HardwareVerified,
        },
        crate::BmsPageSelectorSpec {
            selector: crate::ProtocolSelector::new(3),
            kind: crate::BatteryPageKind::Raw,
            verification: VerificationStatus::SourceVerified,
        },
        crate::BmsPageSelectorSpec {
            selector: crate::ProtocolSelector::new(8),
            kind: crate::BatteryPageKind::Raw,
            verification: VerificationStatus::SourceVerified,
        },
    ];
    let layout = crate::BmsLayoutSpec {
        series_cells: SeriesCount::new(30),
        parallel_packs: ParallelCount::new(2),
        cell_values_per_page: crate::BmsCellValuesPerPage::new(15),
        temperature_values_per_page: crate::BmsTemperatureValuesPerPage::new(6),
        selectors: &SELECTORS,
        verification: VerificationStatus::HardwareVerified,
    };

    assert_eq!(layout.selectors.len(), 4);
    assert_eq!(
        layout.selectors[2].selector,
        crate::ProtocolSelector::new(3)
    );
    assert_eq!(layout.selectors[2].kind, crate::BatteryPageKind::Raw);
    assert_eq!(
        layout.selectors[2].verification,
        VerificationStatus::SourceVerified
    );
}

#[test]
fn installed_device_identity_uses_core_bluetooth_id_as_opaque_primary_key() {
    const GATT: [crate::GattFingerprint; 1] = [crate::GattFingerprint {
        service: GattChannel::from_bytes([
            0x00, 0x00, 0xff, 0xe0, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0x80, 0x5f, 0x9b,
            0x34, 0xfb,
        ]),
        characteristic: GattChannel::from_bytes([
            0x00, 0x00, 0xff, 0xe1, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0x80, 0x5f, 0x9b,
            0x34, 0xfb,
        ]),
        roles: crate::GattRoles::empty()
            .with_write_without_response()
            .with_notify(),
        verification: VerificationStatus::HardwareVerified,
    }];
    let identity = crate::InstalledDeviceIdentity {
        platform_id: crate::InstalledDevicePlatformId {
            platform: crate::InstalledDevicePlatform::CoreBluetooth,
            value: "8de871ff-6aa1-a767-34dd-608e584b610e",
        },
        protocol_serial: Some(crate::VerifiedValue {
            value: "NF2557",
            verification: VerificationStatus::HardwareVerified,
        }),
        user_alias: Some("shop Aero"),
        resolved_model: Some(crate::InstalledDeviceModel {
            manufacturer: "NOSFET",
            model: "Aero",
            protocol_family: crate::ProtocolFamily::VeteranLeaperkimNosfet,
            verification: VerificationStatus::HardwareVerified,
        }),
        gatt_fingerprints: &GATT,
    };

    assert_eq!(
        identity.platform_id.platform,
        crate::InstalledDevicePlatform::CoreBluetooth
    );
    assert_eq!(
        identity.platform_id.value,
        "8de871ff-6aa1-a767-34dd-608e584b610e"
    );
    assert_eq!(
        identity.protocol_serial.map(|serial| serial.value),
        Some("NF2557")
    );
    assert_eq!(identity.user_alias, Some("shop Aero"));
    assert_eq!(
        identity
            .resolved_model
            .map(|model| (model.manufacturer, model.model)),
        Some(("NOSFET", "Aero"))
    );
    assert!(identity.gatt_fingerprints[0].roles.supports_notify());
}

#[test]
fn installed_device_identity_treats_android_identifier_as_platform_scoped_opaque_value() {
    let identity = crate::InstalledDeviceIdentity {
        platform_id: crate::InstalledDevicePlatformId {
            platform: crate::InstalledDevicePlatform::Android,
            value: "00:00:00:00:00:00",
        },
        protocol_serial: None,
        user_alias: None,
        resolved_model: Some(crate::InstalledDeviceModel {
            manufacturer: "Begode",
            model: "Falcon",
            protocol_family: crate::ProtocolFamily::BegodeGotway,
            verification: VerificationStatus::Inferred,
        }),
        gatt_fingerprints: &[],
    };

    assert_eq!(
        identity.platform_id.platform,
        crate::InstalledDevicePlatform::Android
    );
    assert_eq!(identity.platform_id.value, "00:00:00:00:00:00");
    assert_eq!(identity.protocol_serial, None);
    assert_eq!(identity.user_alias, None);
    assert_eq!(identity.gatt_fingerprints, &[]);
    assert_eq!(
        identity
            .resolved_model
            .map(|model| (model.protocol_family, model.verification)),
        Some((
            crate::ProtocolFamily::BegodeGotway,
            VerificationStatus::Inferred
        ))
    );
}

fn sample_registry_entry(
    manufacturer: &'static str,
    model: &'static str,
) -> crate::ModelRegistryEntry {
    const SAMPLE_GATT: [crate::GattFingerprint; 1] = [crate::GattFingerprint {
        service: GattChannel::from_bytes([0x11; 16]),
        characteristic: GattChannel::from_bytes([0x22; 16]),
        roles: crate::GattRoles::empty()
            .with_write_without_response()
            .with_notify(),
        verification: VerificationStatus::SourceVerified,
    }];

    crate::ModelRegistryEntry {
        manufacturer: crate::ManufacturerKey::new(manufacturer),
        model: crate::ModelKey::new(model),
        protocol_family: crate::ProtocolFamily::VeteranLeaperkimNosfet,
        advertised_name_hints: &["NF"],
        wire_model_id: None,
        battery: None,
        bms: None,
        gatt: &SAMPLE_GATT,
        capabilities: crate::Capabilities::from_supported_commands([
            crate::CommandKind::RequestIdentity,
            crate::CommandKind::RequestTelemetry,
        ]),
        verification: VerificationStatus::Inferred,
    }
}

fn sample_registry_entry_with_bms(
    manufacturer: &'static str,
    model: &'static str,
    series_cells: u8,
    parallel_packs: u8,
) -> crate::ModelRegistryEntry {
    const SELECTORS: [crate::BmsPageSelectorSpec; 1] = [crate::BmsPageSelectorSpec {
        selector: crate::ProtocolSelector::new(1),
        kind: crate::BatteryPageKind::CellVoltage,
        verification: VerificationStatus::SourceVerified,
    }];
    let mut entry = sample_registry_entry(manufacturer, model);
    entry.bms = Some(crate::BmsLayoutSpec {
        series_cells: SeriesCount::new(series_cells),
        parallel_packs: ParallelCount::new(parallel_packs),
        cell_values_per_page: crate::BmsCellValuesPerPage::new(15),
        temperature_values_per_page: crate::BmsTemperatureValuesPerPage::new(6),
        selectors: &SELECTORS,
        verification: VerificationStatus::Inferred,
    });
    entry
}

fn synthetic_catalog_entry(index: usize) -> crate::ModelCatalogEntry {
    let hint = leak_static_str(format!("PEV-{index:04}"));
    synthetic_catalog_entry_with_hint(index, hint)
}

fn synthetic_catalog_entry_with_hint(index: usize, hint: &'static str) -> crate::ModelCatalogEntry {
    let model = leak_static_str(format!("Model{index:04}"));
    let hints = Box::leak(Box::new([hint]));
    let registry = Box::leak(Box::new(crate::ModelRegistryEntry {
        manufacturer: crate::ManufacturerKey::new("Synthetic"),
        model: crate::ModelKey::new(model),
        protocol_family: crate::ProtocolFamily::VeteranLeaperkimNosfet,
        advertised_name_hints: hints,
        wire_model_id: None,
        battery: None,
        bms: None,
        gatt: &STATIC_SAMPLE_GATT,
        capabilities: crate::Capabilities::from_supported_commands([
            crate::CommandKind::RequestIdentity,
            crate::CommandKind::RequestTelemetry,
        ]),
        verification: VerificationStatus::Inferred,
    }));

    crate::ModelCatalogEntry {
        registry,
        registration: crate::ModelRuntimeRegistration {
            parser: Some(crate::ParserKey::new(leak_static_str(format!(
                "synthetic-parser-{index:04}"
            )))),
            session: Some(crate::SessionKey::new(leak_static_str(format!(
                "synthetic-session-{index:04}"
            )))),
        },
    }
}

fn leak_static_str(value: String) -> &'static str {
    Box::leak(value.into_boxed_str())
}

const STATIC_SAMPLE_GATT: [crate::GattFingerprint; 1] = [crate::GattFingerprint {
    service: GattChannel::from_bytes([0x11; 16]),
    characteristic: GattChannel::from_bytes([0x22; 16]),
    roles: crate::GattRoles::empty()
        .with_write_without_response()
        .with_notify(),
    verification: VerificationStatus::SourceVerified,
}];

static STATIC_AERO_REGISTRY_ENTRY: crate::ModelRegistryEntry = crate::ModelRegistryEntry {
    manufacturer: crate::ManufacturerKey::new("NOSFET"),
    model: crate::ModelKey::new("Aero"),
    protocol_family: crate::ProtocolFamily::VeteranLeaperkimNosfet,
    advertised_name_hints: &["NF"],
    wire_model_id: None,
    battery: None,
    bms: None,
    gatt: &STATIC_SAMPLE_GATT,
    capabilities: crate::Capabilities::from_supported_commands([
        crate::CommandKind::RequestIdentity,
        crate::CommandKind::RequestTelemetry,
    ]),
    verification: VerificationStatus::Inferred,
};

#[test]
fn read_only_response_reports_matching_command_kind() {
    let firmware = crate::ReadOnlyResponse::Firmware(crate::FirmwareInfo::default());
    let battery = crate::ReadOnlyResponse::Battery(crate::BatteryReadback::available(
        crate::BatteryPagePayload::Raw(crate::BatteryRawPage::new(
            crate::BatteryPageMetadata::raw(
                crate::ProtocolSelector::new(8),
                VerificationStatus::SourceVerified,
            ),
            crate::BatteryInfo::default(),
        )),
    ));
    let diagnostics = crate::ReadOnlyResponse::Diagnostics(crate::DiagnosticReadback {
        details: [None, None, None, None],
    });
    let settings = crate::ReadOnlyResponse::Settings(crate::SettingsReadback::available([None; 4]));
    let fault_history =
        crate::ReadOnlyResponse::FaultHistory(crate::FaultHistoryReadback::unavailable());

    assert_eq!(
        firmware.command_kind(),
        crate::CommandKind::RequestFirmwareInfo
    );
    assert_eq!(
        battery.command_kind(),
        crate::CommandKind::RequestBatteryInfo
    );
    assert_eq!(
        diagnostics.command_kind(),
        crate::CommandKind::RequestDiagnostics
    );
    assert_eq!(settings.command_kind(), crate::CommandKind::RequestSettings);
    assert_eq!(
        fault_history.command_kind(),
        crate::CommandKind::RequestFaultHistory
    );
}

#[test]
fn read_only_response_can_be_emitted_as_device_event() {
    let firmware = crate::FirmwareInfo {
        firmware_major: Some(Measured::reported(43)),
        ..crate::FirmwareInfo::default()
    };

    assert_eq!(
        DeviceEvent::read_only_response(crate::ReadOnlyResponse::Firmware(firmware)),
        DeviceEvent::read_only_response(crate::ReadOnlyResponse::Firmware(crate::FirmwareInfo {
            firmware_major: Some(Measured::reported(43)),
            ..crate::FirmwareInfo::default()
        },))
    );
}

#[test]
fn read_only_commands_have_queryable_metadata() {
    let command = DeviceCommand::RequestTelemetry;
    let metadata = command.metadata();

    assert_eq!(metadata.kind, command.kind());
    assert_eq!(metadata.safety_class, command.safety_class());
    assert_eq!(metadata.kind, crate::CommandKind::RequestTelemetry);
    assert_eq!(metadata.safety_class, crate::SafetyClass::ReadOnly);
}

#[test]
fn read_only_probe_commands_have_distinct_metadata() {
    let probes = [
        (
            DeviceCommand::RequestFirmwareInfo,
            crate::CommandKind::RequestFirmwareInfo,
        ),
        (
            DeviceCommand::RequestBatteryInfo,
            crate::CommandKind::RequestBatteryInfo,
        ),
        (
            DeviceCommand::RequestDiagnostics,
            crate::CommandKind::RequestDiagnostics,
        ),
        (
            DeviceCommand::RequestFaultHistory,
            crate::CommandKind::RequestFaultHistory,
        ),
        (
            DeviceCommand::RequestSettings,
            crate::CommandKind::RequestSettings,
        ),
    ];

    for (command, kind) in probes {
        assert_eq!(
            command.metadata(),
            crate::CommandMetadata {
                kind,
                safety_class: crate::SafetyClass::ReadOnly,
            }
        );
    }
}

#[test]
fn capabilities_accept_new_read_only_probe_commands() {
    let capabilities = crate::Capabilities::from_supported_commands([
        crate::CommandKind::RequestFirmwareInfo,
        crate::CommandKind::RequestBatteryInfo,
        crate::CommandKind::RequestDiagnostics,
        crate::CommandKind::RequestFaultHistory,
        crate::CommandKind::RequestSettings,
    ]);

    assert_eq!(
        capabilities.check_command(DeviceCommand::RequestFirmwareInfo),
        Ok(crate::CommandMetadata {
            kind: crate::CommandKind::RequestFirmwareInfo,
            safety_class: crate::SafetyClass::ReadOnly,
        })
    );
    assert_eq!(
        capabilities.check_command(DeviceCommand::RequestBatteryInfo),
        Ok(crate::CommandMetadata {
            kind: crate::CommandKind::RequestBatteryInfo,
            safety_class: crate::SafetyClass::ReadOnly,
        })
    );
    assert_eq!(
        capabilities.check_command(DeviceCommand::RequestDiagnostics),
        Ok(crate::CommandMetadata {
            kind: crate::CommandKind::RequestDiagnostics,
            safety_class: crate::SafetyClass::ReadOnly,
        })
    );
    assert_eq!(
        capabilities.check_command(DeviceCommand::RequestFaultHistory),
        Ok(crate::CommandMetadata {
            kind: crate::CommandKind::RequestFaultHistory,
            safety_class: crate::SafetyClass::ReadOnly,
        })
    );
    assert_eq!(
        capabilities.check_command(DeviceCommand::RequestSettings),
        Ok(crate::CommandMetadata {
            kind: crate::CommandKind::RequestSettings,
            safety_class: crate::SafetyClass::ReadOnly,
        })
    );
}

#[test]
fn read_only_probe_request_keys_are_distinct() {
    let keys = [
        crate::RequestKey::new(crate::CommandKind::RequestIdentity),
        crate::RequestKey::new(crate::CommandKind::RequestTelemetry),
        crate::RequestKey::new(crate::CommandKind::RequestFirmwareInfo),
        crate::RequestKey::new(crate::CommandKind::RequestBatteryInfo),
        crate::RequestKey::new(crate::CommandKind::RequestDiagnostics),
        crate::RequestKey::new(crate::CommandKind::RequestFaultHistory),
        crate::RequestKey::new(crate::CommandKind::RequestSettings),
    ];

    for (index, key) in keys.into_iter().enumerate() {
        assert!(!keys[index + 1..].contains(&key));
    }
}

#[test]
fn request_key_preserves_optional_transport_target() {
    let local = crate::RequestKey::new(crate::CommandKind::RequestTelemetry);
    let can = crate::RequestKey::for_target(
        crate::CommandKind::RequestTelemetry,
        crate::RequestTarget::VescCanController {
            controller_id: crate::VescControllerId::new(42),
        },
    );

    assert_eq!(local.command, crate::CommandKind::RequestTelemetry);
    assert_eq!(local.target, crate::RequestTarget::Local);
    assert_eq!(can.command, crate::CommandKind::RequestTelemetry);
    assert_eq!(
        can.target,
        crate::RequestTarget::VescCanController {
            controller_id: crate::VescControllerId::new(42),
        }
    );
    assert_ne!(local, can);
}

#[test]
fn benign_controls_are_distinct_from_read_only_requests() {
    let lights = DeviceCommand::SetLights(LightState::On);
    let horn = DeviceCommand::SoundHorn;

    assert_eq!(lights.kind(), crate::CommandKind::SetLights);
    assert_eq!(horn.kind(), crate::CommandKind::SoundHorn);
    assert_eq!(lights.safety_class(), crate::SafetyClass::BenignControl);
    assert_eq!(horn.safety_class(), crate::SafetyClass::BenignControl);
}

#[test]
fn remaining_euc_setting_intents_are_typed_and_safety_classified() {
    let acceleration = DeviceCommand::SetSetting {
        id: crate::SettingId::AccelerationAssist,
        value: crate::DeviceSettingValue::Boolean(true),
    };
    let taillight = DeviceCommand::SetTaillight(LightState::On);

    assert_eq!(acceleration.kind(), crate::CommandKind::SetSetting);
    assert_eq!(
        acceleration.safety_class(),
        crate::SafetyClass::StationaryOnly
    );
    assert_eq!(taillight.kind(), crate::CommandKind::SetTaillight);
    assert_eq!(taillight.safety_class(), crate::SafetyClass::BenignControl);
}

#[test]
fn command_safety_classes_match_control_matrix() {
    let matrix = [
        (
            crate::SafetyClass::ReadOnly,
            &[
                crate::CommandKind::RequestIdentity,
                crate::CommandKind::RequestTelemetry,
                crate::CommandKind::RequestFirmwareInfo,
                crate::CommandKind::RequestBatteryInfo,
                crate::CommandKind::RequestDiagnostics,
                crate::CommandKind::RequestFaultHistory,
                crate::CommandKind::RequestSettings,
            ][..],
        ),
        (
            crate::SafetyClass::BenignControl,
            &[crate::CommandKind::SetLights, crate::CommandKind::SoundHorn][..],
        ),
        (
            crate::SafetyClass::StationaryOnly,
            &[
                crate::CommandKind::SetSetting,
                crate::CommandKind::GyroCalibration,
            ][..],
        ),
        (
            crate::SafetyClass::Actuation,
            &[crate::CommandKind::SetRawMotorCurrent][..],
        ),
    ];

    for (safety_class, commands) in matrix {
        for command in commands {
            assert_eq!(command.safety_class(), safety_class);
        }
    }
}

#[test]
fn stationary_settings_policy_only_arms_stationary_states() {
    let policy = crate::StationarySettingsPolicy {
        model: "NOSFET Aero",
        arm_duration: Duration::from_milliseconds(100),
    };
    let low_speed = crate::CONNECTED_WHEEL_MOVEMENT_THRESHOLD;
    let max_speed = crate::CONNECTED_WHEEL_MOVEMENT_THRESHOLD;

    assert!(
        policy
            .arm(crate::RideOperatingState::Unknown, ms(10))
            .is_none()
    );
    assert!(
        policy
            .arm(crate::RideOperatingState::Riding, ms(10))
            .is_none()
    );
    assert!(
        policy
            .arm(crate::RideOperatingState::Charging, ms(10))
            .is_some()
    );
    assert!(
        policy
            .arm(crate::RideOperatingState::Standing, ms(10))
            .is_some()
    );
    assert!(
        policy
            .arm(crate::RideOperatingState::Parked, ms(10))
            .is_some()
    );
    assert!(
        policy
            .arm_with_speed(
                crate::RideOperatingState::Unknown,
                Some(low_speed),
                Some(max_speed),
                ms(10)
            )
            .is_none()
    );
    assert!(
        policy
            .arm_with_speed(
                crate::RideOperatingState::Charging,
                Some(low_speed),
                Some(max_speed),
                ms(10)
            )
            .is_some()
    );
    assert!(
        policy
            .arm_with_speed(
                crate::RideOperatingState::Riding,
                Some(low_speed),
                Some(max_speed),
                ms(10)
            )
            .is_some()
    );
}

#[test]
fn connected_wheel_motion_uses_the_stationary_speed_window() {
    let threshold = crate::CONNECTED_WHEEL_MOVEMENT_THRESHOLD.as_millimetres_per_second();
    for raw_speed in [-threshold + 1, 0, threshold - 1] {
        assert_eq!(
            crate::RideOperatingState::resolve(
                None,
                None,
                Some(Speed::from_millimetres_per_second(raw_speed)),
            ),
            crate::RideOperatingState::Standing,
            "speed {raw_speed}",
        );
    }
    for raw_speed in [
        i32::MIN,
        -threshold - 1,
        -threshold,
        threshold,
        threshold + 1,
        i32::MAX,
    ] {
        assert_eq!(
            crate::RideOperatingState::resolve(
                None,
                None,
                Some(Speed::from_millimetres_per_second(raw_speed)),
            ),
            crate::RideOperatingState::Riding,
            "speed {raw_speed}",
        );
    }
    assert_eq!(
        crate::RideOperatingState::resolve(None, None, None),
        crate::RideOperatingState::Unknown,
    );
    for state in [
        crate::RideOperatingState::Parked,
        crate::RideOperatingState::Standing,
        crate::RideOperatingState::Riding,
        crate::RideOperatingState::Charging,
    ] {
        let expected = if state == crate::RideOperatingState::Charging {
            crate::RideOperatingState::Riding
        } else {
            state
        };
        assert_eq!(
            crate::RideOperatingState::resolve(
                Some(state),
                None,
                Some(crate::CONNECTED_WHEEL_MOVEMENT_THRESHOLD),
            ),
            expected,
        );
    }
}

#[test]
fn charging_evidence_overrides_parked_state_and_zero_speed() {
    assert_eq!(
        crate::RideOperatingState::resolve(
            Some(crate::RideOperatingState::Parked),
            Some(crate::ChargeMode::Charging),
            Some(Speed::from_millimetres_per_second(0)),
        ),
        crate::RideOperatingState::Charging,
    );
    assert_eq!(
        crate::RideOperatingState::resolve(
            Some(crate::RideOperatingState::Parked),
            Some(crate::ChargeMode::NotCharging),
            Some(Speed::from_millimetres_per_second(0)),
        ),
        crate::RideOperatingState::Parked,
    );
    assert_eq!(
        crate::RideOperatingState::resolve(
            Some(crate::RideOperatingState::Charging),
            Some(crate::ChargeMode::NotCharging),
            Some(crate::CONNECTED_WHEEL_MOVEMENT_THRESHOLD),
        ),
        crate::RideOperatingState::Riding,
    );
}

#[test]
fn fresh_wheel_motion_overrides_all_charging_evidence() {
    let threshold = crate::CONNECTED_WHEEL_MOVEMENT_THRESHOLD.as_millimetres_per_second();
    for raw_speed in [-threshold, threshold] {
        assert_eq!(
            crate::RideOperatingState::resolve(
                Some(crate::RideOperatingState::Parked),
                Some(crate::ChargeMode::Charging),
                Some(Speed::from_millimetres_per_second(raw_speed)),
            ),
            crate::RideOperatingState::Riding,
            "speed {raw_speed}",
        );
    }
}

#[test]
fn explicit_riding_overrides_charging_without_motion_speed() {
    for speed in [None, Some(Speed::from_millimetres_per_second(0))] {
        assert_eq!(
            crate::RideOperatingState::resolve(
                Some(crate::RideOperatingState::Riding),
                Some(crate::ChargeMode::Charging),
                speed,
            ),
            crate::RideOperatingState::Riding,
        );
    }
}

#[test]
fn charge_mode_for_motion_requires_fresh_stationary_speed_to_remain_charging() {
    let now = MonotonicTimestamp::new(10_000);
    let threshold = crate::CONNECTED_WHEEL_MOVEMENT_THRESHOLD.as_millimetres_per_second();
    assert_eq!(
        crate::ChargeMode::Charging.for_motion(
            None,
            Some(Speed::from_millimetres_per_second(threshold)),
            Some(MonotonicTimestamp::new(10_000)),
            now,
        ),
        crate::ChargeMode::NotCharging,
    );
    assert_eq!(
        crate::ChargeMode::Charging.for_motion(
            Some(crate::RideOperatingState::Riding),
            None,
            None,
            now,
        ),
        crate::ChargeMode::NotCharging,
    );
    for speed_at in [
        None,
        Some(MonotonicTimestamp::new(4_999)),
        Some(MonotonicTimestamp::new(10_001)),
    ] {
        assert_eq!(
            crate::ChargeMode::Charging.for_motion(
                None,
                Some(Speed::from_millimetres_per_second(0)),
                speed_at,
                now,
            ),
            crate::ChargeMode::Unknown,
        );
    }
    assert_eq!(
        crate::ChargeMode::Charging.for_motion(
            None,
            Some(Speed::from_millimetres_per_second(0)),
            Some(MonotonicTimestamp::new(5_000)),
            now,
        ),
        crate::ChargeMode::Charging,
    );
}

#[test]
fn stationary_settings_policy_rejects_speed_that_contradicts_stationary_state() {
    let policy = crate::StationarySettingsPolicy {
        model: "NOSFET Aero",
        arm_duration: Duration::from_milliseconds(100),
    };
    for state in [
        crate::RideOperatingState::Parked,
        crate::RideOperatingState::Standing,
    ] {
        let threshold = crate::CONNECTED_WHEEL_MOVEMENT_THRESHOLD.as_millimetres_per_second();
        for raw_speed in [-threshold - 1, threshold + 1] {
            assert!(
                policy
                    .arm_with_speed(
                        state,
                        Some(Speed::from_millimetres_per_second(raw_speed)),
                        Some(crate::CONNECTED_WHEEL_MOVEMENT_THRESHOLD),
                        ms(10),
                    )
                    .is_none()
            );
        }
        assert!(
            policy
                .arm_with_speed(
                    state,
                    Some(Speed::from_millimetres_per_second(1)),
                    None,
                    ms(10),
                )
                .is_none()
        );
    }
}

#[test]
fn actuation_commands_are_not_supported_without_capability() {
    let capabilities = crate::Capabilities::default();
    let command = DeviceCommand::SetRawMotorCurrent {
        current: PhaseCurrent::from_milliamps(1_000),
    };

    assert_eq!(command.safety_class(), crate::SafetyClass::Actuation);
    assert_eq!(
        capabilities.check_command(command),
        Err(UnsupportedReason::CommandNotSupported(command.kind()))
    );
}

#[test]
fn dangerous_actuation_policy_requires_arm_token() {
    let policy = crate::DangerousActuationPolicy {
        model: "Begode Falcon",
        max_current: PhaseCurrent::from_milliamps(5_000),
        arm_duration: Duration::from_milliseconds(1_000),
    };
    let command = DeviceCommand::SetRawMotorCurrent {
        current: PhaseCurrent::from_milliamps(1_000),
    };

    assert_eq!(
        policy.authorize(command, ms(42), None),
        Err(crate::DangerousActuationRefusal::MissingArm)
    );
}

#[test]
fn dangerous_actuation_policy_rejects_expired_or_wrong_model_arms() {
    let falcon = crate::DangerousActuationPolicy {
        model: "Begode Falcon",
        max_current: PhaseCurrent::from_milliamps(5_000),
        arm_duration: Duration::from_milliseconds(1_000),
    };
    let aero = crate::DangerousActuationPolicy {
        model: "NOSFET Aero",
        max_current: PhaseCurrent::from_milliamps(5_000),
        arm_duration: Duration::from_milliseconds(1_000),
    };
    let command = DeviceCommand::SetRawMotorCurrent {
        current: PhaseCurrent::from_milliamps(1_000),
    };
    let falcon_arm = falcon.arm(ms(10));
    let aero_arm = aero.arm(ms(10));

    assert_eq!(
        falcon.authorize(command, ms(1_011), Some(falcon_arm)),
        Err(crate::DangerousActuationRefusal::ExpiredArm)
    );
    assert_eq!(
        falcon.authorize(command, ms(42), Some(aero_arm)),
        Err(crate::DangerousActuationRefusal::WrongModel)
    );
}

#[test]
fn dangerous_actuation_policy_rejects_non_actuation_and_over_limit_commands() {
    let policy = crate::DangerousActuationPolicy {
        model: "Begode Falcon",
        max_current: PhaseCurrent::from_milliamps(5_000),
        arm_duration: Duration::from_milliseconds(1_000),
    };
    let arm = policy.arm(ms(10));

    assert_eq!(
        policy.authorize(DeviceCommand::SoundHorn, ms(42), Some(arm)),
        Err(crate::DangerousActuationRefusal::WrongSafetyClass)
    );
    assert_eq!(
        policy.authorize(
            DeviceCommand::SetRawMotorCurrent {
                current: PhaseCurrent::from_milliamps(5_001)
            },
            ms(42),
            Some(arm)
        ),
        Err(crate::DangerousActuationRefusal::CurrentLimitExceeded)
    );
}

#[test]
fn dangerous_actuation_policy_accepts_armed_in_limit_actuation() {
    let policy = crate::DangerousActuationPolicy {
        model: "Begode Falcon",
        max_current: PhaseCurrent::from_milliamps(5_000),
        arm_duration: Duration::from_milliseconds(1_000),
    };
    let command = DeviceCommand::SetRawMotorCurrent {
        current: PhaseCurrent::from_milliamps(-5_000),
    };
    let arm = policy.arm(ms(10));

    assert_eq!(
        policy.authorize(command, ms(1_010), Some(arm)),
        Ok(crate::CommandMetadata {
            kind: crate::CommandKind::SetRawMotorCurrent,
            safety_class: crate::SafetyClass::Actuation,
        })
    );
}

#[test]
fn hosts_can_query_support_before_writes() {
    let capabilities = crate::Capabilities::from_supported_commands([
        crate::CommandKind::RequestTelemetry,
        crate::CommandKind::SetLights,
    ]);

    assert_eq!(
        capabilities.check_command(DeviceCommand::RequestTelemetry),
        Ok(crate::CommandMetadata {
            kind: crate::CommandKind::RequestTelemetry,
            safety_class: crate::SafetyClass::ReadOnly,
        })
    );
    assert_eq!(
        capabilities.check_command(DeviceCommand::SoundHorn),
        Err(UnsupportedReason::CommandNotSupported(
            crate::CommandKind::SoundHorn
        ))
    );
}

#[test]
fn capability_union_combines_read_and_control_commands() {
    let read = crate::Capabilities::from_supported_commands([crate::CommandKind::RequestTelemetry]);
    let control = crate::Capabilities::from_supported_commands([crate::CommandKind::SetLights]);

    let combined = read.union(control);

    assert!(combined.supports_command_kind(crate::CommandKind::RequestTelemetry));
    assert!(combined.supports_command_kind(crate::CommandKind::SetLights));
    assert!(!combined.supports_command_kind(crate::CommandKind::SoundHorn));
}

#[test]
fn parser_limits_reject_oversized_frame_lengths() {
    let limits = crate::ParserLimits {
        max_frame_len: frame_len(24),
        ..crate::ParserLimits::default()
    };

    assert_eq!(limits.validate_frame_len(frame_len(24)), Ok(()));
    assert_eq!(
        limits.validate_frame_len(frame_len(25)),
        Err(crate::ParserError::OversizedFrame {
            claimed: frame_len(25),
            max: frame_len(24),
        })
    );
}

#[test]
fn parser_diagnostics_saturate_counters() {
    let mut diagnostics = crate::ParserDiagnostics {
        dropped_bytes: dropped_bytes(u64::MAX),
        ..crate::ParserDiagnostics::default()
    };

    diagnostics.add_dropped_bytes(dropped_bytes(10));
    diagnostics.record_resync();
    diagnostics.record_error(crate::ParserError::BadChecksum);

    assert_eq!(diagnostics.dropped_bytes, dropped_bytes(u64::MAX));
    assert_eq!(diagnostics.resyncs, diag_count(1));
    assert_eq!(diagnostics.bad_checksums, diag_count(1));
}

#[test]
fn parser_diagnostics_merge_with_saturating_counts() {
    let mut left = crate::ParserDiagnostics {
        timeouts: diag_count(u64::MAX),
        malformed_frames: diag_count(2),
        ..crate::ParserDiagnostics::default()
    };
    let right = crate::ParserDiagnostics {
        timeouts: diag_count(1),
        unmatched_replies: diag_count(3),
        ..crate::ParserDiagnostics::default()
    };

    left.merge(right);

    assert_eq!(left.timeouts, diag_count(u64::MAX));
    assert_eq!(left.malformed_frames, diag_count(2));
    assert_eq!(left.unmatched_replies, diag_count(3));
}

#[test]
fn parser_errors_map_to_expected_diagnostic_counters() {
    let mut diagnostics = crate::ParserDiagnostics::default();

    diagnostics.record_error(crate::ParserError::OversizedFrame {
        claimed: frame_len(4_097),
        max: frame_len(4_096),
    });
    diagnostics.record_error(crate::ParserError::MalformedFrame);
    diagnostics.record_error(crate::ParserError::Timeout {
        elapsed_ms: ms(1_500),
        timeout_ms: ms(1_000),
    });
    diagnostics.record_error(crate::ParserError::UnmatchedReply);

    assert_eq!(diagnostics.oversized_frames, diag_count(1));
    assert_eq!(diagnostics.malformed_frames, diag_count(1));
    assert_eq!(diagnostics.timeouts, diag_count(1));
    assert_eq!(diagnostics.unmatched_replies, diag_count(1));
}

#[test]
fn parser_diagnostics_can_be_emitted_as_device_event() {
    let diagnostics = crate::ParserDiagnostics {
        bad_checksums: diag_count(2),
        resyncs: diag_count(1),
        ..crate::ParserDiagnostics::default()
    };

    assert_eq!(
        DeviceEvent::Diagnostics(diagnostics),
        DeviceEvent::Diagnostics(crate::ParserDiagnostics {
            bad_checksums: diag_count(2),
            resyncs: diag_count(1),
            ..crate::ParserDiagnostics::default()
        })
    );
}

#[test]
fn diagnostic_error_can_be_emitted_as_device_event() {
    let error = crate::DiagnosticError::from_parser_error(crate::ParserError::Timeout {
        elapsed_ms: ms(1_500),
        timeout_ms: ms(1_000),
    });

    assert_eq!(
        DeviceEvent::DiagnosticError(error),
        DeviceEvent::DiagnosticError(crate::DiagnosticError {
            kind: crate::DiagnosticErrorKind::Timeout,
            claimed_len: None,
            max_len: None,
            elapsed_ms: Some(ms(1_500)),
            timeout_ms: Some(ms(1_000)),
        })
    );
}

#[test]
fn diagnostic_snapshot_preserves_counter_fields() {
    let diagnostics = crate::ParserDiagnostics {
        dropped_bytes: dropped_bytes(1),
        resyncs: diag_count(2),
        bad_checksums: diag_count(3),
        timeouts: diag_count(4),
        oversized_frames: diag_count(5),
        malformed_frames: diag_count(6),
        unmatched_replies: diag_count(7),
    };

    assert_eq!(
        crate::DiagnosticSnapshot::from_parser_diagnostics(diagnostics),
        crate::DiagnosticSnapshot {
            dropped_bytes: dropped_bytes(1),
            resyncs: diag_count(2),
            bad_checksums: diag_count(3),
            timeouts: diag_count(4),
            oversized_frames: diag_count(5),
            malformed_frames: diag_count(6),
            unmatched_replies: diag_count(7),
        }
    );
}

#[test]
fn diagnostic_error_preserves_oversized_frame_details() {
    let error = crate::DiagnosticError::from_parser_error(crate::ParserError::OversizedFrame {
        claimed: frame_len(4_097),
        max: frame_len(4_096),
    });

    assert_eq!(
        error,
        crate::DiagnosticError {
            kind: crate::DiagnosticErrorKind::OversizedFrame,
            claimed_len: Some(frame_len(4_097)),
            max_len: Some(frame_len(4_096)),
            elapsed_ms: None,
            timeout_ms: None,
        }
    );
}

#[test]
fn diagnostic_error_preserves_timeout_details() {
    let error = crate::DiagnosticError::from_parser_error(crate::ParserError::Timeout {
        elapsed_ms: ms(1_500),
        timeout_ms: ms(1_000),
    });

    assert_eq!(
        error,
        crate::DiagnosticError {
            kind: crate::DiagnosticErrorKind::Timeout,
            claimed_len: None,
            max_len: None,
            elapsed_ms: Some(ms(1_500)),
            timeout_ms: Some(ms(1_000)),
        }
    );
}

#[test]
fn diagnostic_snapshot_maps_from_device_event() {
    let diagnostics = crate::ParserDiagnostics {
        bad_checksums: diag_count(2),
        ..crate::ParserDiagnostics::default()
    };

    assert_eq!(
        crate::DiagnosticSnapshot::from_device_event(&DeviceEvent::Diagnostics(diagnostics)),
        Some(crate::DiagnosticSnapshot {
            bad_checksums: diag_count(2),
            ..crate::DiagnosticSnapshot::default()
        })
    );
    assert_eq!(
        crate::DiagnosticSnapshot::from_device_event(&DeviceEvent::LinkDown),
        None
    );
}

#[test]
fn request_tracker_enforces_write_pacing() {
    let policy = crate::RequestPolicy {
        min_interval: Duration::from_milliseconds(100),
        ..crate::RequestPolicy::default()
    };
    let mut tracker = crate::RequestTracker::default();
    let key = crate::RequestKey::new(crate::CommandKind::RequestTelemetry);

    assert_eq!(tracker.start(key, policy, ms(1_000)), Ok(()));
    assert_eq!(
        tracker.correlate_reply(key, &mut crate::ParserDiagnostics::default()),
        crate::CorrelationResult::Matched { key, attempts: 1 }
    );
    assert_eq!(
        tracker.start(key, policy, ms(1_050)),
        Err(crate::RequestStartError::Pacing {
            ready_at_ms: ms(1_100)
        })
    );
    assert_eq!(tracker.start(key, policy, ms(1_100)), Ok(()));
}

#[test]
fn request_tracker_reports_retry_after_timeout() {
    let policy = crate::RequestPolicy {
        timeout: Duration::from_milliseconds(250),
        max_retries: 2,
        ..crate::RequestPolicy::default()
    };
    let mut tracker = crate::RequestTracker::default();
    let key = crate::RequestKey::new(crate::CommandKind::RequestIdentity);

    tracker.start(key, policy, ms(10)).unwrap();

    assert_eq!(tracker.on_tick(ms(259)), crate::RequestTick::Waiting);
    assert_eq!(
        tracker.on_tick(ms(260)),
        crate::RequestTick::Retry { key, attempt: 1 }
    );
    assert_eq!(tracker.retry_started(ms(260)), Ok(()));
    assert_eq!(
        tracker.on_tick(ms(510)),
        crate::RequestTick::Retry { key, attempt: 2 }
    );
    assert_eq!(tracker.retry_started(ms(510)), Ok(()));
    assert_eq!(
        tracker.on_tick(ms(760)),
        crate::RequestTick::TimedOut { key, attempts: 3 }
    );
}

#[test]
fn request_tracker_retry_start_updates_same_key_pacing_watermark() {
    let policy = crate::RequestPolicy {
        min_interval: Duration::from_milliseconds(100),
        timeout: Duration::from_milliseconds(250),
        max_retries: 1,
    };
    let mut tracker = crate::RequestTracker::default();
    let key = crate::RequestKey::new(crate::CommandKind::RequestIdentity);

    assert_eq!(tracker.start(key, policy, ms(10)), Ok(()));
    assert_eq!(
        tracker.on_tick(ms(260)),
        crate::RequestTick::Retry { key, attempt: 1 }
    );
    assert_eq!(tracker.retry_started(ms(260)), Ok(()));
    assert_eq!(
        tracker.correlate_reply(key, &mut crate::ParserDiagnostics::default()),
        crate::CorrelationResult::Matched { key, attempts: 2 }
    );

    assert_eq!(
        tracker.start(key, policy, ms(300)),
        Err(crate::RequestStartError::Pacing {
            ready_at_ms: ms(360)
        })
    );
}

#[test]
fn request_tracker_rejects_retry_without_active_request_or_retry_budget() {
    let policy = crate::RequestPolicy {
        timeout: Duration::from_milliseconds(250),
        max_retries: 0,
        ..crate::RequestPolicy::default()
    };
    let mut tracker = crate::RequestTracker::default();
    let key = crate::RequestKey::new(crate::CommandKind::RequestIdentity);

    assert_eq!(
        tracker.retry_started(ms(10)),
        Err(crate::RequestStartError::NoActiveRequest)
    );
    assert_eq!(tracker.start(key, policy, ms(10)), Ok(()));
    assert_eq!(
        tracker.retry_started(ms(260)),
        Err(crate::RequestStartError::Busy { key })
    );
}

#[test]
fn request_tracker_correlates_reply_and_clears_slot() {
    let policy = crate::RequestPolicy::default();
    let mut tracker = crate::RequestTracker::default();
    let key = crate::RequestKey::new(crate::CommandKind::RequestTelemetry);

    tracker.start(key, policy, ms(20)).unwrap();

    assert_eq!(
        tracker.correlate_reply(key, &mut crate::ParserDiagnostics::default()),
        crate::CorrelationResult::Matched { key, attempts: 1 }
    );
    assert_eq!(tracker.in_flight(), None);
    assert_eq!(tracker.start(key, policy, ms(21)), Ok(()));
}

#[test]
fn request_tracker_counts_unmatched_replies() {
    let mut diagnostics = crate::ParserDiagnostics::default();
    let mut tracker = crate::RequestTracker::default();
    let key = crate::RequestKey::new(crate::CommandKind::RequestTelemetry);

    assert_eq!(
        tracker.correlate_reply(key, &mut diagnostics),
        crate::CorrelationResult::Unmatched { key }
    );
    assert_eq!(diagnostics.unmatched_replies, diag_count(1));
}

#[test]
fn request_tracker_serializes_ambiguous_overlaps() {
    let policy = crate::RequestPolicy::default();
    let mut tracker = crate::RequestTracker::default();
    let telemetry = crate::RequestKey::new(crate::CommandKind::RequestTelemetry);
    let identity = crate::RequestKey::new(crate::CommandKind::RequestIdentity);

    tracker.start(telemetry, policy, ms(20)).unwrap();

    assert_eq!(
        tracker.start(identity, policy, ms(21)),
        Err(crate::RequestStartError::Busy { key: telemetry })
    );
}

#[test]
fn request_tracker_correlates_can_target_separately_from_local_command() {
    let policy = crate::RequestPolicy::default();
    let mut tracker = crate::RequestTracker::default();
    let local = crate::RequestKey::new(crate::CommandKind::RequestTelemetry);
    let can = crate::RequestKey::for_target(
        crate::CommandKind::RequestTelemetry,
        crate::RequestTarget::VescCanController {
            controller_id: crate::VescControllerId::new(7),
        },
    );
    let mut diagnostics = crate::ParserDiagnostics::default();

    tracker.start(can, policy, ms(20)).unwrap();

    assert_eq!(
        tracker.correlate_reply(local, &mut diagnostics),
        crate::CorrelationResult::Unmatched { key: local }
    );
    assert_eq!(diagnostics.unmatched_replies, diag_count(1));
    assert_eq!(
        tracker.correlate_reply(can, &mut diagnostics),
        crate::CorrelationResult::Matched {
            key: can,
            attempts: 1
        }
    );
}

#[test]
fn request_queue_pops_in_fifo_order() {
    let mut queue = crate::RequestQueue::<3>::new();
    let telemetry = crate::QueuedRequest::new(
        crate::RequestKey::new(crate::CommandKind::RequestTelemetry),
        crate::RequestPolicy::default(),
    );
    let identity = crate::QueuedRequest::new(
        crate::RequestKey::new(crate::CommandKind::RequestIdentity),
        crate::RequestPolicy::default(),
    );

    assert_eq!(queue.enqueue(telemetry), Ok(()));
    assert_eq!(queue.enqueue(identity), Ok(()));

    assert_eq!(queue.pop_next(), Some(telemetry));
    assert_eq!(queue.pop_next(), Some(identity));
    assert_eq!(queue.pop_next(), None);
}

#[test]
fn request_queue_rejects_overflow() {
    let mut queue = crate::RequestQueue::<1>::new();
    let telemetry = crate::QueuedRequest::new(
        crate::RequestKey::new(crate::CommandKind::RequestTelemetry),
        crate::RequestPolicy::default(),
    );
    let identity = crate::QueuedRequest::new(
        crate::RequestKey::new(crate::CommandKind::RequestIdentity),
        crate::RequestPolicy::default(),
    );

    assert_eq!(queue.enqueue(telemetry), Ok(()));
    assert_eq!(
        queue.enqueue(identity),
        Err(crate::RequestQueueError::Full { capacity: 1 })
    );
}

#[test]
fn request_queue_rejects_duplicate_keys() {
    let mut queue = crate::RequestQueue::<2>::new();
    let key = crate::RequestKey::new(crate::CommandKind::RequestTelemetry);
    let request = crate::QueuedRequest::new(key, crate::RequestPolicy::default());

    assert_eq!(queue.enqueue(request), Ok(()));
    assert_eq!(
        queue.enqueue(request),
        Err(crate::RequestQueueError::DuplicateKey { key })
    );
}

#[test]
fn request_queue_allows_reenqueue_after_dequeue() {
    let mut queue = crate::RequestQueue::<1>::new();
    let request = crate::QueuedRequest::new(
        crate::RequestKey::new(crate::CommandKind::RequestTelemetry),
        crate::RequestPolicy::default(),
    );

    assert_eq!(queue.enqueue(request), Ok(()));
    assert_eq!(queue.pop_next(), Some(request));
    assert_eq!(queue.enqueue(request), Ok(()));
    assert_eq!(queue.len(), 1);
}

#[test]
fn request_queue_inserts_higher_urgency_before_routine_work() {
    let mut queue = crate::RequestQueue::<3>::new();
    let telemetry = crate::QueuedRequest::new(
        crate::RequestKey::new(crate::CommandKind::RequestTelemetry),
        crate::RequestPolicy::default(),
    );
    let identity = crate::QueuedRequest::with_urgency(
        crate::RequestKey::new(crate::CommandKind::RequestIdentity),
        crate::RequestPolicy::default(),
        crate::RequestUrgency::High,
    );

    assert_eq!(queue.enqueue_by_urgency(telemetry), Ok(()));
    assert_eq!(queue.enqueue_by_urgency(identity), Ok(()));

    assert_eq!(queue.pop_next(), Some(identity));
    assert_eq!(queue.pop_next(), Some(telemetry));
}

#[test]
fn request_queue_preserves_fifo_within_same_urgency() {
    let mut queue = crate::RequestQueue::<3>::new();
    let telemetry = crate::QueuedRequest::with_urgency(
        crate::RequestKey::new(crate::CommandKind::RequestTelemetry),
        crate::RequestPolicy::default(),
        crate::RequestUrgency::High,
    );
    let identity = crate::QueuedRequest::with_urgency(
        crate::RequestKey::new(crate::CommandKind::RequestIdentity),
        crate::RequestPolicy::default(),
        crate::RequestUrgency::High,
    );

    assert_eq!(queue.enqueue_by_urgency(telemetry), Ok(()));
    assert_eq!(queue.enqueue_by_urgency(identity), Ok(()));

    assert_eq!(queue.pop_next(), Some(telemetry));
    assert_eq!(queue.pop_next(), Some(identity));
}

#[test]
fn request_queue_refuses_duplicate_before_priority_insertion() {
    let mut queue = crate::RequestQueue::<2>::new();
    let key = crate::RequestKey::new(crate::CommandKind::RequestTelemetry);
    let routine = crate::QueuedRequest::new(key, crate::RequestPolicy::default());
    let urgent = crate::QueuedRequest::with_urgency(
        key,
        crate::RequestPolicy::default(),
        crate::RequestUrgency::Critical,
    );

    assert_eq!(queue.enqueue_by_urgency(routine), Ok(()));
    assert_eq!(
        queue.enqueue_by_urgency(urgent),
        Err(crate::RequestQueueError::DuplicateKey { key })
    );
    assert_eq!(queue.pop_next(), Some(routine));
}

#[test]
fn request_queue_refuses_full_before_priority_insertion() {
    let mut queue = crate::RequestQueue::<1>::new();
    let telemetry = crate::QueuedRequest::new(
        crate::RequestKey::new(crate::CommandKind::RequestTelemetry),
        crate::RequestPolicy::default(),
    );
    let identity = crate::QueuedRequest::with_urgency(
        crate::RequestKey::new(crate::CommandKind::RequestIdentity),
        crate::RequestPolicy::default(),
        crate::RequestUrgency::Critical,
    );

    assert_eq!(queue.enqueue_by_urgency(telemetry), Ok(()));
    assert_eq!(
        queue.enqueue_by_urgency(identity),
        Err(crate::RequestQueueError::Full { capacity: 1 })
    );
    assert_eq!(queue.pop_next(), Some(telemetry));
}

#[test]
fn request_scheduler_counts_enqueue_and_dequeue_by_urgency() {
    let mut scheduler = crate::RequestScheduler::<3>::new();
    let telemetry = crate::QueuedRequest::new(
        crate::RequestKey::new(crate::CommandKind::RequestTelemetry),
        crate::RequestPolicy::default(),
    );
    let identity = crate::QueuedRequest::with_urgency(
        crate::RequestKey::new(crate::CommandKind::RequestIdentity),
        crate::RequestPolicy::default(),
        crate::RequestUrgency::High,
    );
    let diagnostics = crate::QueuedRequest::with_urgency(
        crate::RequestKey::new(crate::CommandKind::RequestDiagnostics),
        crate::RequestPolicy::default(),
        crate::RequestUrgency::Critical,
    );

    assert_eq!(scheduler.enqueue_by_urgency(telemetry), Ok(()));
    assert_eq!(scheduler.enqueue_by_urgency(identity), Ok(()));
    assert_eq!(scheduler.enqueue_by_urgency(diagnostics), Ok(()));

    assert_eq!(
        scheduler.diagnostics().enqueued,
        crate::RequestUrgencyCounters {
            routine: 1,
            high: 1,
            critical: 1,
        }
    );
    assert_eq!(scheduler.pop_next(), Some(diagnostics));
    assert_eq!(scheduler.pop_next(), Some(identity));
    assert_eq!(scheduler.pop_next(), Some(telemetry));
    assert_eq!(
        scheduler.diagnostics().dequeued,
        crate::RequestUrgencyCounters {
            routine: 1,
            high: 1,
            critical: 1,
        }
    );
}

#[test]
fn request_scheduler_preserves_fifo_within_same_urgency() {
    let mut scheduler = crate::RequestScheduler::<3>::new();
    let telemetry = crate::QueuedRequest::with_urgency(
        crate::RequestKey::new(crate::CommandKind::RequestTelemetry),
        crate::RequestPolicy::default(),
        crate::RequestUrgency::High,
    );
    let identity = crate::QueuedRequest::with_urgency(
        crate::RequestKey::new(crate::CommandKind::RequestIdentity),
        crate::RequestPolicy::default(),
        crate::RequestUrgency::High,
    );

    assert_eq!(scheduler.enqueue_by_urgency(telemetry), Ok(()));
    assert_eq!(scheduler.enqueue_by_urgency(identity), Ok(()));

    assert_eq!(scheduler.pop_next(), Some(telemetry));
    assert_eq!(scheduler.pop_next(), Some(identity));
}

#[test]
fn request_scheduler_inserts_between_higher_and_lower_urgency_work() {
    let mut scheduler = crate::RequestScheduler::<3>::new();
    let critical = crate::QueuedRequest::with_urgency(
        crate::RequestKey::new(crate::CommandKind::RequestDiagnostics),
        crate::RequestPolicy::default(),
        crate::RequestUrgency::Critical,
    );
    let routine = crate::QueuedRequest::new(
        crate::RequestKey::new(crate::CommandKind::RequestTelemetry),
        crate::RequestPolicy::default(),
    );
    let high = crate::QueuedRequest::with_urgency(
        crate::RequestKey::new(crate::CommandKind::RequestIdentity),
        crate::RequestPolicy::default(),
        crate::RequestUrgency::High,
    );

    assert_eq!(scheduler.enqueue_by_urgency(critical), Ok(()));
    assert_eq!(scheduler.enqueue_by_urgency(routine), Ok(()));
    assert_eq!(scheduler.enqueue_by_urgency(high), Ok(()));

    assert_eq!(scheduler.pop_next(), Some(critical));
    assert_eq!(scheduler.pop_next(), Some(high));
    assert_eq!(scheduler.pop_next(), Some(routine));
}

#[test]
fn request_scheduler_counts_duplicate_and_overflow_refusals() {
    let mut scheduler = crate::RequestScheduler::<1>::new();
    let telemetry = crate::QueuedRequest::new(
        crate::RequestKey::new(crate::CommandKind::RequestTelemetry),
        crate::RequestPolicy::default(),
    );
    let identity = crate::QueuedRequest::new(
        crate::RequestKey::new(crate::CommandKind::RequestIdentity),
        crate::RequestPolicy::default(),
    );

    assert_eq!(scheduler.enqueue(telemetry), Ok(()));
    assert_eq!(
        scheduler.enqueue(telemetry),
        Err(crate::RequestQueueError::DuplicateKey { key: telemetry.key })
    );
    assert_eq!(
        scheduler.enqueue(identity),
        Err(crate::RequestQueueError::Full { capacity: 1 })
    );

    assert_eq!(scheduler.diagnostics().duplicate_refusals, 1);
    assert_eq!(scheduler.diagnostics().overflow_refusals, 1);
    assert_eq!(
        scheduler.diagnostics().enqueued,
        crate::RequestUrgencyCounters {
            routine: 1,
            high: 0,
            critical: 0,
        }
    );
}

#[test]
fn request_scheduler_exposes_queue_len_and_empty_state() {
    let mut scheduler = crate::RequestScheduler::<1>::new();
    let request = crate::QueuedRequest::new(
        crate::RequestKey::new(crate::CommandKind::RequestTelemetry),
        crate::RequestPolicy::default(),
    );

    assert!(scheduler.is_empty());
    assert_eq!(scheduler.len(), 0);
    assert_eq!(scheduler.enqueue(request), Ok(()));
    assert!(!scheduler.is_empty());
    assert_eq!(scheduler.len(), 1);
    assert_eq!(scheduler.pop_next(), Some(request));
    assert!(scheduler.is_empty());
    assert_eq!(scheduler.len(), 0);
}

#[test]
fn request_scheduler_ages_skipped_routine_work_ahead_of_repeated_critical_work() {
    let mut scheduler = crate::RequestScheduler::<3>::new();
    let routine = crate::QueuedRequest::new(
        crate::RequestKey::new(crate::CommandKind::RequestTelemetry),
        crate::RequestPolicy::default(),
    );
    let firmware = crate::QueuedRequest::with_urgency(
        crate::RequestKey::new(crate::CommandKind::RequestFirmwareInfo),
        crate::RequestPolicy::default(),
        crate::RequestUrgency::Critical,
    );
    let identity = crate::QueuedRequest::with_urgency(
        crate::RequestKey::new(crate::CommandKind::RequestIdentity),
        crate::RequestPolicy::default(),
        crate::RequestUrgency::Critical,
    );
    let diagnostics = crate::QueuedRequest::with_urgency(
        crate::RequestKey::new(crate::CommandKind::RequestDiagnostics),
        crate::RequestPolicy::default(),
        crate::RequestUrgency::Critical,
    );

    assert_eq!(scheduler.enqueue_by_urgency(routine), Ok(()));
    assert_eq!(scheduler.enqueue_by_urgency(firmware), Ok(()));
    assert_eq!(scheduler.pop_next(), Some(firmware));
    assert_eq!(scheduler.enqueue_by_urgency(identity), Ok(()));
    assert_eq!(scheduler.pop_next(), Some(identity));
    assert_eq!(scheduler.enqueue_by_urgency(diagnostics), Ok(()));

    assert_eq!(scheduler.pop_next(), Some(routine));
    assert_eq!(scheduler.diagnostics().starvation_aging_events, 1);
    assert_eq!(scheduler.pop_next(), Some(diagnostics));
}

#[test]
fn request_scheduler_continues_after_aged_promotion_without_stale_skip_counts() {
    let mut scheduler = crate::RequestScheduler::<3>::new();
    let routine = crate::QueuedRequest::new(
        crate::RequestKey::new(crate::CommandKind::RequestTelemetry),
        crate::RequestPolicy::default(),
    );
    let identity = crate::QueuedRequest::with_urgency(
        crate::RequestKey::new(crate::CommandKind::RequestIdentity),
        crate::RequestPolicy::default(),
        crate::RequestUrgency::Critical,
    );
    let firmware = crate::QueuedRequest::with_urgency(
        crate::RequestKey::new(crate::CommandKind::RequestFirmwareInfo),
        crate::RequestPolicy::default(),
        crate::RequestUrgency::Critical,
    );
    let diagnostics = crate::QueuedRequest::with_urgency(
        crate::RequestKey::new(crate::CommandKind::RequestDiagnostics),
        crate::RequestPolicy::default(),
        crate::RequestUrgency::Critical,
    );

    assert_eq!(scheduler.enqueue_by_urgency(routine), Ok(()));
    assert_eq!(scheduler.enqueue_by_urgency(identity), Ok(()));
    assert_eq!(scheduler.pop_next(), Some(identity));
    assert_eq!(scheduler.enqueue_by_urgency(firmware), Ok(()));
    assert_eq!(scheduler.pop_next(), Some(firmware));
    assert_eq!(scheduler.enqueue_by_urgency(diagnostics), Ok(()));
    assert_eq!(scheduler.pop_next(), Some(routine));

    assert_eq!(scheduler.pop_next(), Some(diagnostics));
    assert_eq!(scheduler.pop_next(), None);
    assert_eq!(scheduler.enqueue_by_urgency(identity), Ok(()));
    assert_eq!(scheduler.pop_next(), Some(identity));
    assert_eq!(scheduler.diagnostics().starvation_aging_events, 1);
}

#[test]
fn request_scheduler_does_not_age_new_middle_insert_after_promotion() {
    let mut scheduler = crate::RequestScheduler::<4>::new();
    let routine = crate::QueuedRequest::new(
        crate::RequestKey::new(crate::CommandKind::RequestTelemetry),
        crate::RequestPolicy::default(),
    );
    let firmware = crate::QueuedRequest::with_urgency(
        crate::RequestKey::new(crate::CommandKind::RequestFirmwareInfo),
        crate::RequestPolicy::default(),
        crate::RequestUrgency::Critical,
    );
    let identity = crate::QueuedRequest::with_urgency(
        crate::RequestKey::new(crate::CommandKind::RequestIdentity),
        crate::RequestPolicy::default(),
        crate::RequestUrgency::Critical,
    );
    let diagnostics = crate::QueuedRequest::with_urgency(
        crate::RequestKey::new(crate::CommandKind::RequestDiagnostics),
        crate::RequestPolicy::default(),
        crate::RequestUrgency::Critical,
    );
    let set_lights = crate::QueuedRequest::with_urgency(
        crate::RequestKey::new(crate::CommandKind::SetLights),
        crate::RequestPolicy::default(),
        crate::RequestUrgency::High,
    );

    assert_eq!(scheduler.enqueue_by_urgency(routine), Ok(()));
    assert_eq!(scheduler.enqueue_by_urgency(firmware), Ok(()));
    assert_eq!(scheduler.pop_next(), Some(firmware));
    assert_eq!(scheduler.enqueue_by_urgency(identity), Ok(()));
    assert_eq!(scheduler.pop_next(), Some(identity));
    assert_eq!(scheduler.enqueue_by_urgency(diagnostics), Ok(()));
    assert_eq!(scheduler.pop_next(), Some(routine));
    assert_eq!(scheduler.enqueue_by_urgency(set_lights), Ok(()));

    assert_eq!(scheduler.pop_next(), Some(diagnostics));
    assert_eq!(scheduler.pop_next(), Some(set_lights));
    assert_eq!(scheduler.diagnostics().starvation_aging_events, 1);
}

#[test]
fn request_scheduler_does_not_count_aging_when_fifo_front_is_selected() {
    let mut scheduler = crate::RequestScheduler::<2>::new();
    let telemetry = crate::QueuedRequest::new(
        crate::RequestKey::new(crate::CommandKind::RequestTelemetry),
        crate::RequestPolicy::default(),
    );
    let identity = crate::QueuedRequest::new(
        crate::RequestKey::new(crate::CommandKind::RequestIdentity),
        crate::RequestPolicy::default(),
    );

    assert_eq!(scheduler.enqueue(telemetry), Ok(()));
    assert_eq!(scheduler.enqueue(identity), Ok(()));
    assert_eq!(scheduler.pop_next(), Some(telemetry));
    assert_eq!(scheduler.pop_next(), Some(identity));

    assert_eq!(scheduler.diagnostics().starvation_aging_events, 0);
}

#[test]
fn poll_request_converts_read_only_command_to_queued_request() {
    let policy = crate::RequestPolicy {
        timeout: Duration::from_milliseconds(250),
        max_retries: 2,
        min_interval: Duration::from_milliseconds(50),
    };
    let request = crate::PollRequest::new(
        crate::CommandKind::RequestIdentity,
        policy,
        crate::RequestUrgency::High,
    );

    assert_eq!(
        request.to_queued_request(),
        Ok(crate::QueuedRequest::with_urgency(
            crate::RequestKey::new(crate::CommandKind::RequestIdentity),
            policy,
            crate::RequestUrgency::High
        ))
    );
}

#[test]
fn poll_request_rejects_non_read_only_command() {
    let request = crate::PollRequest::new(
        crate::CommandKind::SetLights,
        crate::RequestPolicy::default(),
        crate::RequestUrgency::High,
    );

    assert_eq!(
        request.to_queued_request(),
        Err(crate::PollingPlanError::UnsupportedCommand {
            kind: crate::CommandKind::SetLights,
            safety_class: crate::SafetyClass::BenignControl,
        })
    );
}

#[test]
fn polling_plan_enqueues_requests_by_urgency() {
    let plan = crate::PollingPlan::new([
        crate::PollRequest::new(
            crate::CommandKind::RequestTelemetry,
            crate::RequestPolicy::default(),
            crate::RequestUrgency::Routine,
        ),
        crate::PollRequest::new(
            crate::CommandKind::RequestIdentity,
            crate::RequestPolicy::default(),
            crate::RequestUrgency::High,
        ),
    ]);
    let mut queue = crate::RequestQueue::<2>::new();

    assert_eq!(plan.enqueue_into(&mut queue), Ok(()));

    assert_eq!(
        queue.pop_next(),
        Some(crate::QueuedRequest::with_urgency(
            crate::RequestKey::new(crate::CommandKind::RequestIdentity),
            crate::RequestPolicy::default(),
            crate::RequestUrgency::High
        ))
    );
    assert_eq!(
        queue.pop_next(),
        Some(crate::QueuedRequest::new(
            crate::RequestKey::new(crate::CommandKind::RequestTelemetry),
            crate::RequestPolicy::default()
        ))
    );
}

#[test]
fn polling_plan_propagates_duplicate_queue_errors() {
    let plan = crate::PollingPlan::new([
        crate::PollRequest::new(
            crate::CommandKind::RequestTelemetry,
            crate::RequestPolicy::default(),
            crate::RequestUrgency::Routine,
        ),
        crate::PollRequest::new(
            crate::CommandKind::RequestTelemetry,
            crate::RequestPolicy::default(),
            crate::RequestUrgency::High,
        ),
    ]);
    let mut queue = crate::RequestQueue::<2>::new();

    assert_eq!(
        plan.enqueue_into(&mut queue),
        Err(crate::PollingPlanError::Queue(
            crate::RequestQueueError::DuplicateKey {
                key: crate::RequestKey::new(crate::CommandKind::RequestTelemetry),
            }
        ))
    );
}

#[test]
fn polling_plan_propagates_capacity_errors() {
    let plan = crate::PollingPlan::new([
        crate::PollRequest::new(
            crate::CommandKind::RequestTelemetry,
            crate::RequestPolicy::default(),
            crate::RequestUrgency::Routine,
        ),
        crate::PollRequest::new(
            crate::CommandKind::RequestIdentity,
            crate::RequestPolicy::default(),
            crate::RequestUrgency::High,
        ),
    ]);
    let mut queue = crate::RequestQueue::<1>::new();

    assert_eq!(
        plan.enqueue_into(&mut queue),
        Err(crate::PollingPlanError::Queue(
            crate::RequestQueueError::Full { capacity: 1 }
        ))
    );
}

#[test]
fn zero_capacity_request_queue_refuses_enqueue() {
    let mut queue = crate::RequestQueue::<0>::new();
    let request = crate::QueuedRequest::new(
        crate::RequestKey::new(crate::CommandKind::RequestTelemetry),
        crate::RequestPolicy::default(),
    );

    assert_eq!(
        queue.enqueue(request),
        Err(crate::RequestQueueError::Full { capacity: 0 })
    );
    assert!(queue.is_empty());
}

proptest! {
    #[test]
    fn request_queue_preserves_order_up_to_capacity(input in proptest::collection::vec(0u8..5, 0..8)) {
        let mut queue = crate::RequestQueue::<3>::new();
        let mut expected = Vec::new();

        for value in input {
            let command = if value % 2 == 0 {
                crate::CommandKind::RequestTelemetry
            } else {
                crate::CommandKind::RequestIdentity
            };
            let request = crate::QueuedRequest::new(
                crate::RequestKey::new(command),
                crate::RequestPolicy::default(),
            );
            if expected.iter().any(|queued: &crate::QueuedRequest| queued.key == request.key) {
                prop_assert_eq!(
                    queue.enqueue(request),
                    Err(crate::RequestQueueError::DuplicateKey { key: request.key })
                );
            } else if expected.len() == 3 {
                prop_assert_eq!(
                    queue.enqueue(request),
                    Err(crate::RequestQueueError::Full { capacity: 3 })
                );
            } else {
                prop_assert_eq!(queue.enqueue(request), Ok(()));
                expected.push(request);
            }
        }

        let mut observed = Vec::new();
        while let Some(request) = queue.pop_next() {
            observed.push(request);
        }
        prop_assert_eq!(observed, expected);
    }
}

proptest! {
    #[test]
    fn poll_request_accepts_read_only_commands(value in 0u8..7) {
        let kind = match value {
            0 => crate::CommandKind::RequestIdentity,
            1 => crate::CommandKind::RequestTelemetry,
            2 => crate::CommandKind::RequestFirmwareInfo,
            3 => crate::CommandKind::RequestBatteryInfo,
            4 => crate::CommandKind::RequestDiagnostics,
            5 => crate::CommandKind::RequestFaultHistory,
            _ => crate::CommandKind::RequestSettings,
        };
        let request = crate::PollRequest::new(
            kind,
            crate::RequestPolicy::default(),
            crate::RequestUrgency::Routine,
        );

        prop_assert_eq!(
            request.to_queued_request(),
            Ok(crate::QueuedRequest::new(
                crate::RequestKey::new(kind),
                crate::RequestPolicy::default()
            ))
        );
    }
}

proptest! {
    #[test]
    fn battery_response_keeps_unknown_distinct_from_zero(include_zero in any::<bool>()) {
        let level_reported = include_zero.then_some(Measured::reported(BatteryLevel::from_percent(0)));
        let response = crate::BatteryInfo {
            level_reported,
            ..crate::BatteryInfo::default()
        };

        if include_zero {
            prop_assert_eq!(
                response.level_reported,
                Some(Measured::reported(BatteryLevel::from_percent(0)))
            );
        } else {
            prop_assert_eq!(response.level_reported, None);
        }
    }
}

proptest! {
    #[test]
    fn request_queue_priority_order_is_monotonic(urgencies in proptest::collection::vec(0u8..3, 0..3)) {
        let commands = [
            crate::CommandKind::RequestTelemetry,
            crate::CommandKind::RequestIdentity,
            crate::CommandKind::SetLights,
        ];
        let mut queue = crate::RequestQueue::<3>::new();

        for (index, urgency) in urgencies.into_iter().enumerate() {
            let request = crate::QueuedRequest::with_urgency(
                crate::RequestKey::new(commands[index]),
                crate::RequestPolicy::default(),
                match urgency {
                    0 => crate::RequestUrgency::Routine,
                    1 => crate::RequestUrgency::High,
                    _ => crate::RequestUrgency::Critical,
                },
            );
            prop_assert_eq!(queue.enqueue_by_urgency(request), Ok(()));
        }

        let mut last = crate::RequestUrgency::Critical;
        while let Some(request) = queue.pop_next() {
            prop_assert!(request.urgency <= last);
            last = request.urgency;
        }
    }
}

#[test]
fn host_session_drives_link_events_and_drains_outputs() {
    let mut host = crate::HostSession::new(EchoSession::default());
    let link = LinkInfo {
        monotonic_ms: ms(10),
        max_write_len: Some(write_len(185)),
    };

    host.ingest_link_up(link);
    let drained = host.drain_outputs();

    assert_eq!(
        drained.as_slice(),
        &[SessionOutput::Event(DeviceEvent::LinkUp(link))]
    );
    assert_eq!(host.drain_outputs().len(), 0);
}

#[test]
fn host_session_ingests_owned_notifications_without_retaining_bytes() {
    let mut host = crate::HostSession::new(EchoSession::default());
    let channel = GattChannel::from_bytes([0xfe; 16]);

    host.ingest_notification_owned(channel, vec![0xdc, 0x5a, 0x5c], ms(20));

    assert_eq!(
        host.drain_outputs().as_slice(),
        &[SessionOutput::NotificationIngest(
            crate::NotificationIngestOutcome::ignored_wrong_channel(
                channel,
                crate::NotificationByteLen::from_bytes(3),
                ms(20)
            )
        )]
    );
}

#[test]
fn host_session_ingests_borrowed_session_input_for_ffi_wrappers() {
    let mut host = crate::HostSession::new(EchoSession::default());
    let channel = GattChannel::from_bytes([0xa1; 16]);
    let bytes = [0xde, 0xad, 0xbe, 0xef];

    host.ingest(SessionInput::Notification {
        service: None,
        channel,
        bytes: &bytes,
        monotonic_ms: ms(42),
    });

    assert_eq!(
        host.drain_outputs().as_slice(),
        &[SessionOutput::NotificationIngest(
            crate::NotificationIngestOutcome::ignored_wrong_channel(
                channel,
                crate::NotificationByteLen::from_bytes(4),
                ms(42)
            )
        )]
    );
}

#[test]
fn host_session_issues_commands_through_facade() {
    let mut host = crate::HostSession::new(EchoSession::default());

    host.issue_command(DeviceCommand::RequestTelemetry);

    assert_eq!(
        host.drain_outputs().as_slice(),
        &[SessionOutput::Transport(TransportAction::Write {
            channel: GattChannel::from_bytes([1; 16]),
            bytes: WritePayload::try_from_slice(b"telemetry").expect("test write payload fits"),
            mode: WriteMode::WithResponse,
        })]
    );
}

#[derive(Default)]
struct StateSession {
    bms_step: u8,
    telemetry_step: u8,
}

impl ProtocolSession for StateSession {
    fn handle(&mut self, input: SessionInput<'_>, output: &mut Vec<SessionOutput>) {
        match input {
            SessionInput::Command(DeviceCommand::RequestTelemetry) => {
                let delta = match self.telemetry_step {
                    0 => TelemetryDelta {
                        at_ms: ms(40),
                        speed: Some(Measured::reported(Speed::from_millimetres_per_second(
                            1_200,
                        ))),
                        ..TelemetryDelta::empty(ms(40))
                    },
                    _ => TelemetryDelta {
                        at_ms: ms(41),
                        voltage: Some(Measured::reported(Voltage::from_millivolts(80_400))),
                        ..TelemetryDelta::empty(ms(41))
                    },
                };
                self.telemetry_step = self.telemetry_step.saturating_add(1);
                output.push(SessionOutput::Event(DeviceEvent::Telemetry(delta)));
            }
            SessionInput::Command(DeviceCommand::RequestBatteryInfo) => {
                let selector = match self.bms_step {
                    0 => 8,
                    _ => 9,
                };
                self.bms_step = self.bms_step.saturating_add(1);
                output.push(SessionOutput::Event(DeviceEvent::Telemetry(
                    TelemetryDelta::empty(ms(42)),
                )));
                output.push(SessionOutput::Event(DeviceEvent::read_only_response(
                    crate::ReadOnlyResponse::Battery(crate::BatteryReadback::available(
                        crate::BatteryPagePayload::Raw(crate::BatteryRawPage::new(
                            crate::BatteryPageMetadata::raw(
                                crate::ProtocolSelector::new(selector),
                                VerificationStatus::SourceVerified,
                            ),
                            crate::BatteryInfo {
                                voltage: Some(Measured::reported(Voltage::from_millivolts(80_400))),
                                ..crate::BatteryInfo::default()
                            },
                        )),
                    )),
                )));
            }
            SessionInput::Tick { monotonic_ms } => {
                output.push(SessionOutput::Event(DeviceEvent::Diagnostics(
                    crate::ParserDiagnostics {
                        timeouts: diag_count(monotonic_ms.get()),
                        ..crate::ParserDiagnostics::default()
                    },
                )));
            }
            SessionInput::LinkUp(_)
            | SessionInput::LinkDown
            | SessionInput::Notification { .. }
            | SessionInput::Command(_) => {}
        }
    }
}

#[test]
fn host_session_aggregates_current_snapshot_from_multiple_events() {
    let mut host = crate::HostSession::new(StateSession::default());

    host.issue_command(DeviceCommand::RequestTelemetry);
    host.issue_command(DeviceCommand::RequestTelemetry);

    assert_eq!(host.current_snapshot().at_ms, Some(ms(41)));
    assert_eq!(
        host.current_snapshot().speed,
        Some(Measured::reported(Speed::from_millimetres_per_second(
            1_200
        )))
    );
    assert_eq!(
        host.current_snapshot().voltage,
        Some(Measured::reported(Voltage::from_millivolts(80_400)))
    );
}

#[test]
fn host_session_aggregates_bms_pages_under_telemetry_state() {
    let mut host = crate::HostSession::new(StateSession::default());

    host.issue_command(DeviceCommand::RequestBatteryInfo);
    host.issue_command(DeviceCommand::RequestBatteryInfo);

    assert_eq!(
        host.session_state().telemetry().bms.latest.availability(),
        crate::BatteryReadbackAvailability::Available
    );
    assert_eq!(
        host.session_state()
            .telemetry()
            .bms
            .latest
            .page()
            .map(crate::BatteryPagePayload::page)
            .map(|page| page.selector.get()),
        Some(9)
    );
    assert_eq!(
        host.session_state()
            .telemetry()
            .bms
            .pages
            .iter()
            .filter_map(crate::BatteryReadback::page)
            .map(crate::BatteryPagePayload::page)
            .map(|page| page.selector.get())
            .collect::<Vec<_>>(),
        vec![8, 9]
    );
}

#[test]
fn host_session_merges_diagnostics_from_events() {
    let mut host = crate::HostSession::new(StateSession::default());

    host.tick(ms(2));
    host.tick(ms(3));

    assert_eq!(
        host.session_state().diagnostics.parser.timeouts,
        diag_count(5)
    );
}

#[test]
fn diagnostic_snapshot_maps_from_host_session_diagnostics() {
    let mut host = crate::HostSession::new(StateSession::default());

    host.tick(ms(2));

    assert_eq!(
        crate::DiagnosticSnapshot::from_parser_diagnostics(host.diagnostics()),
        crate::DiagnosticSnapshot {
            timeouts: diag_count(2),
            ..crate::DiagnosticSnapshot::default()
        }
    );
}

#[derive(Default)]
struct FramedCaptureSession {
    sum: i32,
}

impl ProtocolSession for FramedCaptureSession {
    fn handle(&mut self, input: SessionInput<'_>, output: &mut Vec<SessionOutput>) {
        match input {
            SessionInput::LinkUp(info) => {
                output.push(SessionOutput::Event(DeviceEvent::LinkUp(info)));
            }
            SessionInput::LinkDown => {
                output.push(SessionOutput::Event(DeviceEvent::LinkDown));
            }
            SessionInput::Notification { bytes, .. } => {
                for byte in bytes {
                    if *byte == 0xff {
                        output.push(SessionOutput::Event(DeviceEvent::Telemetry(
                            TelemetryDelta {
                                at_ms: ms(90),
                                speed: Some(Measured::reported(
                                    Speed::from_millimetres_per_second(self.sum),
                                )),
                                ..TelemetryDelta::empty(ms(90))
                            },
                        )));
                        self.sum = 0;
                    } else {
                        self.sum += i32::from(*byte);
                    }
                }
            }
            SessionInput::Tick { monotonic_ms } => {
                output.push(SessionOutput::Event(DeviceEvent::Tick { monotonic_ms }));
            }
            SessionInput::Command(command) => {
                output.push(SessionOutput::Event(DeviceEvent::Diagnostics(
                    crate::ParserDiagnostics {
                        unmatched_replies: diag_count(command.kind() as u64),
                        ..crate::ParserDiagnostics::default()
                    },
                )));
            }
        }
    }
}

fn replay_events(records: &[crate::CaptureRecord]) -> Vec<DeviceEvent> {
    let mut host = crate::HostSession::new(FramedCaptureSession::default());
    crate::replay_capture(&mut host, records)
        .into_iter()
        .filter_map(|output| match output {
            SessionOutput::Event(event) => Some(event),
            SessionOutput::Transport(_) | SessionOutput::NotificationIngest(_) => None,
        })
        .collect()
}

#[test]
fn capture_record_owns_notification_payloads() {
    let channel = GattChannel::from_bytes([0x11; 16]);
    let source = vec![1, 2, 0xff];
    let record = crate::CaptureRecord::notification(channel, source.clone(), ms(10));

    assert_eq!(
        record,
        crate::CaptureRecord::Notification {
            channel,
            bytes: source,
            monotonic_ms: ms(10),
        }
    );
}

#[test]
fn capture_record_preserves_targeted_command_metadata() {
    let target = crate::RequestTarget::VescCanController {
        controller_id: crate::VescControllerId::new(7),
    };
    let record = crate::CaptureRecord::targeted_command(DeviceCommand::RequestTelemetry, target);

    assert_eq!(
        record,
        crate::CaptureRecord::TargetedCommand {
            command: DeviceCommand::RequestTelemetry,
            target,
        }
    );
}

#[test]
fn replay_capture_drives_link_tick_command_and_notification_records() {
    let channel = GattChannel::from_bytes([0x22; 16]);
    let link = LinkInfo {
        monotonic_ms: ms(1),
        max_write_len: Some(write_len(185)),
    };
    let records = [
        crate::CaptureRecord::LinkUp(link),
        crate::CaptureRecord::Tick {
            monotonic_ms: ms(2),
        },
        crate::CaptureRecord::Command(DeviceCommand::RequestIdentity),
        crate::CaptureRecord::notification(channel, vec![4, 5, 0xff], ms(3)),
        crate::CaptureRecord::LinkDown,
    ];

    assert_eq!(
        replay_events(&records).as_slice(),
        &[
            DeviceEvent::LinkUp(link),
            DeviceEvent::Tick {
                monotonic_ms: ms(2)
            },
            DeviceEvent::Diagnostics(crate::ParserDiagnostics {
                unmatched_replies: diag_count(crate::CommandKind::RequestIdentity as u64),
                ..crate::ParserDiagnostics::default()
            }),
            DeviceEvent::Telemetry(TelemetryDelta {
                at_ms: ms(90),
                speed: Some(Measured::reported(Speed::from_millimetres_per_second(9),)),
                ..TelemetryDelta::empty(ms(90))
            }),
            DeviceEvent::LinkDown,
        ]
    );
}

#[test]
fn replay_capture_drives_targeted_command_as_underlying_command() {
    let target = crate::RequestTarget::VescCanController {
        controller_id: crate::VescControllerId::new(7),
    };
    let records = [crate::CaptureRecord::targeted_command(
        DeviceCommand::RequestTelemetry,
        target,
    )];

    assert_eq!(
        replay_events(&records).as_slice(),
        &[DeviceEvent::Diagnostics(crate::ParserDiagnostics {
            unmatched_replies: diag_count(crate::CommandKind::RequestTelemetry as u64),
            ..crate::ParserDiagnostics::default()
        })]
    );
}

#[test]
fn targeted_command_survives_notification_chunking_helpers() {
    let target = crate::RequestTarget::VescCanController {
        controller_id: crate::VescControllerId::new(7),
    };
    let record = crate::CaptureRecord::targeted_command(DeviceCommand::RequestTelemetry, target);

    assert_eq!(
        record
            .clone()
            .split_notification_bytes(crate::NotificationChunkLen::from_bytes(1)),
        vec![record.clone()]
    );
    assert_eq!(
        record.clone().split_notification_by_lengths(&[
            crate::NotificationChunkLen::from_bytes(1),
            crate::NotificationChunkLen::from_bytes(2),
        ]),
        vec![record]
    );
}

#[test]
fn one_byte_notification_replay_matches_whole_notification_replay() {
    let channel = GattChannel::from_bytes([0x33; 16]);
    let whole = [crate::CaptureRecord::notification(
        channel,
        vec![1, 2, 3, 0xff],
        ms(10),
    )];
    let one_byte = crate::CaptureRecord::notification(channel, vec![1, 2, 3, 0xff], ms(10))
        .split_notification_bytes(crate::NotificationChunkLen::from_bytes(1));

    assert_eq!(replay_events(&one_byte), replay_events(&whole));
}

#[test]
fn replay_chunk_comparison_ignores_notification_boundaries() {
    let channel = GattChannel::from_bytes([0x66; 16]);
    let records = [crate::CaptureRecord::notification(
        channel,
        vec![1, 2, 3, 0xff],
        ms(10),
    )];

    let comparison = crate::compare_replay_capture_chunks(
        FramedCaptureSession::default,
        &records,
        &[
            crate::NotificationChunkLen::from_bytes(2),
            crate::NotificationChunkLen::from_bytes(1),
        ],
    )
    .expect("bounded replay comparison should fit");

    assert_eq!(
        comparison,
        crate::ReplayChunkComparison {
            whole_semantic_events: crate::SemanticEventCount::from_events(1),
            one_byte_semantic_events: crate::SemanticEventCount::from_events(1),
            arbitrary_semantic_events: crate::SemanticEventCount::from_events(1),
            one_byte_matches: true,
            arbitrary_matches: true,
        }
    );
}

#[test]
fn replay_chunk_comparison_reports_semantic_mismatch() {
    #[derive(Default)]
    struct NotificationLengthSession;

    impl ProtocolSession for NotificationLengthSession {
        fn handle(&mut self, input: SessionInput<'_>, output: &mut Vec<SessionOutput>) {
            let SessionInput::Notification {
                bytes,
                monotonic_ms,
                ..
            } = input
            else {
                return;
            };
            output.push(SessionOutput::Event(DeviceEvent::Telemetry(
                TelemetryDelta {
                    at_ms: monotonic_ms,
                    speed: Some(Measured::reported(Speed::from_millimetres_per_second(
                        i32::try_from(bytes.len()).unwrap_or(0),
                    ))),
                    ..TelemetryDelta::empty(monotonic_ms)
                },
            )));
        }
    }

    let channel = GattChannel::from_bytes([0x77; 16]);
    let records = [crate::CaptureRecord::notification(
        channel,
        vec![1, 2, 3, 4],
        ms(10),
    )];

    let comparison = crate::compare_replay_capture_chunks(
        || NotificationLengthSession,
        &records,
        &[
            crate::NotificationChunkLen::from_bytes(2),
            crate::NotificationChunkLen::from_bytes(2),
        ],
    )
    .expect("bounded replay comparison should fit");

    assert!(!comparison.one_byte_matches);
    assert!(!comparison.arbitrary_matches);
}

#[test]
fn replay_chunk_comparison_reports_output_overflow() {
    #[derive(Default)]
    struct NoisySession;

    impl ProtocolSession for NoisySession {
        fn handle(&mut self, input: SessionInput<'_>, output: &mut Vec<SessionOutput>) {
            let SessionInput::Notification { monotonic_ms, .. } = input else {
                return;
            };

            output.extend((0..=128).map(|offset| {
                SessionOutput::Event(DeviceEvent::Tick {
                    monotonic_ms: ms(monotonic_ms.get().saturating_add(offset)),
                })
            }));
        }
    }

    let channel = GattChannel::from_bytes([0x79; 16]);
    let records = [crate::CaptureRecord::notification(channel, vec![1], ms(10))];

    let error = crate::replay_capture_checked(
        &mut crate::HostSession::new(NoisySession),
        &records,
        crate::ParserLimits::default().max_queued_outputs,
    )
    .expect_err("overflow must not be collapsed into an empty replay");

    assert_eq!(
        error,
        crate::SessionOutputError::OutputOverflow {
            limit: crate::ParserLimits::default().max_queued_outputs,
            actual: crate::ParserQueuedOutputCount::from_outputs(129),
        }
    );
}

#[test]
fn replay_arbitrary_chunk_lengths_are_derived_from_capture_notifications() {
    let channel = GattChannel::from_bytes([0x78; 16]);
    let records = [
        crate::CaptureRecord::Tick {
            monotonic_ms: ms(1),
        },
        crate::CaptureRecord::notification(channel, vec![0; 4], ms(2)),
        crate::CaptureRecord::notification(channel, vec![0; 10], ms(3)),
        crate::CaptureRecord::LinkDown,
    ];

    assert_eq!(
        crate::replay_arbitrary_chunk_lengths(&records),
        vec![
            crate::NotificationChunkLen::from_bytes(2),
            crate::NotificationChunkLen::from_bytes(3),
            crate::NotificationChunkLen::from_bytes(5),
        ]
    );
}

#[test]
fn replay_arbitrary_chunk_lengths_are_empty_without_notifications() {
    assert_eq!(
        crate::replay_arbitrary_chunk_lengths(&[crate::CaptureRecord::Tick {
            monotonic_ms: ms(1)
        }]),
        Vec::<crate::NotificationChunkLen>::new()
    );
}

#[test]
fn notification_boundary_cases_cover_whole_bytewise_arbitrary_and_coalesced_replay() {
    let channel = GattChannel::from_bytes([0x79; 16]);
    let frame_a = [0xaa, 0xbb, 0xcc];
    let frame_b = [0xdd, 0xee];

    let cases = crate::notification_boundary_replay_cases(
        channel,
        &[frame_a.as_slice(), frame_b.as_slice()],
        ms(10),
        &[crate::NotificationChunkLen::from_bytes(2)],
    );

    assert_eq!(
        cases.iter().map(|case| case.name).collect::<Vec<_>>(),
        vec!["whole", "one-byte", "arbitrary", "coalesced"]
    );
    assert_eq!(
        cases
            .iter()
            .map(|case| case.records.len())
            .collect::<Vec<_>>(),
        vec![2, 5, 3, 1]
    );
}

#[test]
fn notification_impairment_cases_cover_noisy_duplicate_missing_and_timeout_replay() {
    let channel = GattChannel::from_bytes([0x7a; 16]);
    let frame = [0xaa, 0xbb, 0xcc, 0xdd, 0xee];

    let cases = crate::notification_impairment_replay_cases(
        channel,
        frame.as_slice(),
        ms(10),
        &[0x00, 0x01],
        ms(99),
    );

    assert_eq!(
        cases.iter().map(|case| case.name).collect::<Vec<_>>(),
        vec![
            "noise-prefix",
            "duplicate-first-chunk",
            "missing-final-byte",
            "timeout-after-partial",
        ]
    );
    assert_eq!(
        cases
            .iter()
            .map(|case| case.records.len())
            .collect::<Vec<_>>(),
        vec![1, 3, 1, 2]
    );
}

proptest! {
    #[test]
    fn arbitrary_chunk_notification_replay_matches_whole_notification_replay(
        payload_prefix in proptest::collection::vec(0u8..0xff, 0..16),
        lengths in proptest::collection::vec(0usize..6, 0..8),
    ) {
        let channel = GattChannel::from_bytes([0x44; 16]);
        let mut payload = payload_prefix;
        payload.push(0xff);
        let whole = [crate::CaptureRecord::notification(channel, payload.clone(), ms(20))];
        let chunk_lengths = lengths
            .into_iter()
            .map(crate::NotificationChunkLen::from_bytes)
            .collect::<Vec<_>>();
        let chunks = crate::CaptureRecord::notification(channel, payload, ms(20))
            .split_notification_by_lengths(&chunk_lengths);

        prop_assert_eq!(replay_events(&chunks), replay_events(&whole));
    }
}

#[test]
fn replay_summary_preserves_output_order() {
    let channel = GattChannel::from_bytes([0x55; 16]);
    let records = [
        crate::CaptureRecord::Tick {
            monotonic_ms: ms(1),
        },
        crate::CaptureRecord::notification(channel, vec![9, 0xff], ms(2)),
        crate::CaptureRecord::Tick {
            monotonic_ms: ms(3),
        },
    ];
    let mut host = crate::HostSession::new(FramedCaptureSession::default());

    assert_eq!(
        crate::replay_capture(&mut host, &records).as_slice(),
        &[
            SessionOutput::Event(DeviceEvent::Tick {
                monotonic_ms: ms(1)
            }),
            SessionOutput::Event(DeviceEvent::Telemetry(TelemetryDelta {
                at_ms: ms(90),
                speed: Some(Measured::reported(Speed::from_millimetres_per_second(9),)),
                ..TelemetryDelta::empty(ms(90))
            })),
            SessionOutput::Event(DeviceEvent::Tick {
                monotonic_ms: ms(3)
            }),
        ]
    );
}

#[test]
fn protocol_family_preserves_wire_codes_canonical_names_and_slugs() {
    let cases = [
        (
            crate::ProtocolFamily::VeteranLeaperkimNosfet,
            1,
            "veteran-leaperkim-nosfet",
            "VeteranLeaperkimNosfet",
            "Veteran/NOSFET",
            crate::ProtocolFamilyDto::VeteranLeaperkimNosfet,
        ),
        (
            crate::ProtocolFamily::BegodeGotway,
            2,
            "begode-gotway",
            "BegodeGotway",
            "Begode/Gotway",
            crate::ProtocolFamilyDto::BegodeGotway,
        ),
        (
            crate::ProtocolFamily::Vesc,
            3,
            "vesc",
            "Vesc",
            "VESC",
            crate::ProtocolFamilyDto::Vesc,
        ),
        (
            crate::ProtocolFamily::Backfire,
            4,
            "backfire",
            "Backfire",
            "Backfire",
            crate::ProtocolFamilyDto::Backfire,
        ),
    ];

    for (family, code, slug, canonical, display, dto) in cases {
        assert_eq!(family.wire_code(), code);
        assert_eq!(family.as_str(), slug);
        assert_eq!(family.canonical_name(), canonical);
        assert_eq!(family.display_name(), display);
        assert_eq!(family.to_string(), display);
        assert_eq!(slug.parse::<crate::ProtocolFamily>(), Ok(family));
        assert_eq!(canonical.parse::<crate::ProtocolFamily>(), Ok(family));
        assert_eq!(crate::ProtocolFamilyDto::from(family), dto);
    }
    assert_eq!(size_of::<crate::ProtocolId>(), 1);
    assert_eq!(size_of::<crate::ProtocolFamily>(), 1);
    assert_eq!(size_of::<Option<crate::ProtocolFamily>>(), 1);
    assert_eq!(
        "unknown-family".parse::<crate::ProtocolFamily>(),
        Err(crate::ParseProtocolFamilyError)
    );
}
