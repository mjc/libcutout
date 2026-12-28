const fn ms(value: u64) -> MonotonicTimestamp {
    MonotonicTimestamp::new(value)
}

const fn write_len(value: u16) -> cutout_core::TransportWriteLimit {
    cutout_core::TransportWriteLimit::from_bytes(value)
}

use super::*;
use crate::{
    GearRatioDenominator, MotorPolePairs, REFLOAT_COMMAND_REALTIME_DATA,
    REFLOAT_COMMAND_REALTIME_DATA_IDS, REFLOAT_PACKAGE_INTERFACE_ID, SAMSUNG_50S_PROFILE,
    VESC_MAX_FRAME_LEN, refloat_codec::encode_custom_app_frame,
};
use arrayvec::ArrayVec;
use core::mem::size_of;
use cutout_core::{
    BatteryPageKind, Duration, LinkInfo, Measured, ProtocolTag, RawFieldValue, ReadOnlyResponse,
    RideOperatingState, StationarySettingsPolicy, TelemetryDelta, TransportAction,
    VerificationStatus, WriteMode,
};
use proptest::prelude::*;

const TEST_CHANNEL: GattChannel = GattChannel::from_bytes([0x11; 16]);

struct TestModel;

// This session fixture delegates encoding to the checked Aero adapter.
impl crate::control_wire::Model for TestModel {
    type Protocol = crate::VeteranProtocol;
    type WireDialect = NosfetDialect;
}

impl ProtocolModelSpec for TestModel {
    const MANUFACTURER: cutout_core::ManufacturerKey = cutout_core::ManufacturerKey::new("NOSFET");
    const MODEL: &'static str = "test";
    const PROTOCOL: ProtocolFamily = ProtocolFamily::VeteranLeaperkimNosfet;
}

impl SupportsReadRequests for TestModel {
    type Probe = AeroProbe;

    const READ_CAPABILITIES: Capabilities =
        Capabilities::from_supported_commands([CommandKind::RequestTelemetry]);
    const WRITE_CHANNEL: GattChannel = TEST_CHANNEL;
    const SUBSCRIBE_CHANNEL: GattChannel = TEST_CHANNEL;
    type NotificationDecoder = NoopNotificationDecoder;

    fn encode_read_command(kind: CommandKind) -> Option<RequestDisposition<Self::Probe>> {
        AeroRequestEncoder::encode_command(kind)
    }
}

impl SupportsSettingsWrites for TestModel {
    const WRITE_CAPABILITIES: Capabilities =
        Capabilities::from_supported_commands([CommandKind::SetSetting]);
}

impl SupportsBenignControls for TestModel {
    const CONTROL_CAPABILITIES: Capabilities = Capabilities::from_supported_commands([]);
}

struct SilentSemanticReadbackModel;

impl ProtocolModelSpec for SilentSemanticReadbackModel {
    const MANUFACTURER: cutout_core::ManufacturerKey = cutout_core::ManufacturerKey::new("NOSFET");
    const MODEL: &'static str = "silent-semantic-readback";
    const PROTOCOL: ProtocolFamily = ProtocolFamily::VeteranLeaperkimNosfet;
}

impl SupportsReadRequests for SilentSemanticReadbackModel {
    type Probe = AeroProbe;

    const READ_CAPABILITIES: Capabilities = Capabilities::from_supported_commands([
        CommandKind::RequestBatteryInfo,
        CommandKind::RequestFaultHistory,
        CommandKind::RequestSettings,
    ]);
    const WRITE_CHANNEL: GattChannel = TEST_CHANNEL;
    const SUBSCRIBE_CHANNEL: GattChannel = TEST_CHANNEL;
    type NotificationDecoder = NoopNotificationDecoder;

    fn encode_read_command(_kind: CommandKind) -> Option<RequestDisposition<Self::Probe>> {
        None
    }
}

#[cfg(feature = "dangerous-controls")]
impl SupportsDangerousActuation for TestModel {
    const ACTUATION_CAPABILITIES: Capabilities =
        Capabilities::from_supported_commands([CommandKind::SetRawMotorCurrent]);
}

fn live_aero_frame() -> [u8; 87] {
    hex_literal::hex!(
        "dc5a5c532a7c000000000000ab41001700000cff\
             000000000226021ca8f607801afa000080c80000\
             808080808080022880803080800e310e310e2f0e\
             2f0e300e2a0e320e2e0e300e310e300e2d0e2f0e\
             310e2e9e05e3ad"
    )
}

fn short_aero_frame() -> [u8; 36] {
    let mut frame = [0_u8; 36];
    frame[..4].copy_from_slice(&[0xdc, 0x5a, 0x5c, 0x20]);
    frame
}

fn live_aero_selector_3_frame() -> [u8; 99] {
    hex_literal::hex!(
        "dc5a5c5f2a09000000170000ab6c001700000bea\
             045c00000226021ca8f607801b1f000080c80000\
             808080808080030689065706a20686067c06f700\
             00000000000000000000000e0e0e0200000000a5\
             11000053f401c50000000000bffffaf33f9782"
    )
}

fn live_aero_selector_0_frame() -> [u8; 77] {
    hex_literal::hex!(
        "dc5a5c492a6a000000000000ab41001700000d1b\
             007d00000226021ca8f607801b0a000080c80000\
             808080808080000003f8ffffffffff3211ffae09\
             760dfe0195000000000002000242d923fb"
    )
}

fn live_aero_selector_8_frame() -> [u8; 75] {
    hex_literal::hex!(
        "dc5a5c4729f2000000170000ab6c001700000be9\
             045a00000226021ca8f607801b25000080c80000\
             808080808080080000803200364f371e00000100\
             808028062e7964800080801540e23a"
    )
}

#[test]
fn nosfet_aero_registry_includes_nf2547_bluetooth_name() {
    assert!(
        <NosfetAeroModel as RegisteredModelSpec>::REGISTRY_ENTRY
            .advertised_name_hints
            .contains(&"NF2547")
    );
}

fn live_aero_selector_0_frame_with_selector(selector: u8) -> [u8; 77] {
    let mut frame = live_aero_selector_0_frame();
    frame[VeteranBmsPageEvidence::SELECTOR_OFFSET] = selector;
    let declared_len = usize::from(frame[3]);
    let crc = crc32fast::hash(&frame[..declared_len]);
    frame[declared_len..declared_len + 4].copy_from_slice(&crc.to_be_bytes());
    frame
}

fn live_begode_a_frame() -> [u8; 24] {
    hex_literal::hex!("55aa17750538007602eefb64f4941481000900185a5a5a5a")
}

fn live_begode_b_frame() -> [u8; 24] {
    hex_literal::hex!("55aa000000320000000f003200030502000004185a5a5a5a")
}

fn live_begode_b_imperial_frame() -> [u8; 24] {
    hex_literal::hex!("55aa000000320001000f003200030502000004185a5a5a5a")
}

fn live_begode_bms_summary_frame() -> [u8; 24] {
    hex_literal::hex!("55aa271000000320ff9c0019001a0190000001035a5a5a5a")
}

fn live_begode_bms_cell_page_frame() -> [u8; 24] {
    hex_literal::hex!("55aa0fa00fa10fa20fa30fa40fa50fa60fa702025a5a5a5a")
}

fn live_begode_extra_frame() -> [u8; 24] {
    hex_literal::hex!("55aaff9c0000002affd8000000000000000007185a5a5a5a")
}

fn vesc_selective_values_frame() -> [u8; 28] {
    [
        2, 23, 50, 0, 2, 161, 138, 0, 0, 0, 0, 0, 4, 0, 0, 3, 221, 1, 119, 255, 255, 170, 43, 0,
        20, 45, 58, 3,
    ]
}

fn vesc_voltage_only_frame(deci_volts: i16) -> Vec<u8> {
    let mut payload = vec![50];
    payload.extend_from_slice(&VescValuesMask::VOLTAGE_IN.bits().to_be_bytes());
    payload.extend_from_slice(&deci_volts.to_be_bytes());
    vesc_test_frame(&payload)
}

fn vesc_battery_motor_config_frame(battery_type: u8, cells: u8) -> Vec<u8> {
    let mut payload = vec![14];
    payload.extend_from_slice(&1_470_992_211_u32.to_be_bytes());
    payload.resize(453, 0);
    payload.push(14);
    payload.extend_from_slice(&1.0_f32.to_bits().to_be_bytes());
    payload.extend_from_slice(&0.090_f32.to_bits().to_be_bytes());
    payload.extend_from_slice(&[battery_type, cells]);
    payload.extend_from_slice(&6.0_f32.to_bits().to_be_bytes());
    vesc_test_frame(&payload)
}

fn vesc_test_frame(payload: &[u8]) -> Vec<u8> {
    let mut frame = if let Ok(len) = u8::try_from(payload.len()) {
        vec![2, len]
    } else {
        let mut header = vec![3];
        header.extend_from_slice(&u16::try_from(payload.len()).unwrap().to_be_bytes());
        header
    };
    frame.extend_from_slice(payload);
    frame.extend_from_slice(&crate::wire_crc::crc16_xmodem(payload).to_be_bytes());
    frame.push(3);
    frame
}

#[test]
fn learned_vesc_pack_facts_reject_impossible_voltage_but_explicit_profile_remains_authoritative() {
    let config = vesc_battery_motor_config_frame(0, 3);
    let voltage = vesc_voltage_only_frame(750);

    let mut learned = ReadOnlySession::<VescGenericModel>::default();
    let mut output = Vec::new();
    learned.handle(
        SessionInput::LinkUp(LinkInfo {
            monotonic_ms: ms(0),
            max_write_len: None,
        }),
        &mut output,
    );
    learned.handle(
        SessionInput::Notification {
            service: None,
            channel: VESC_NOTIFY_CHANNEL,
            bytes: &config,
            monotonic_ms: ms(1),
        },
        &mut output,
    );
    let facts = learned
        .motor_configuration()
        .expect("controller config is exposed");
    assert_eq!(facts.series_cells, Some(SeriesCount::new(3)));
    assert_eq!(
        facts.configured_capacity,
        Some(cutout_core::Capacity::from_milliamp_hours(6_000))
    );
    assert_eq!(facts.wheel_diameter_micrometres, Some(90_000));
    assert_eq!(
        facts.rated_pack_energy,
        Some(cutout_core::Energy::from_watt_hours(67))
    );
    learned.handle(
        SessionInput::Notification {
            service: None,
            channel: VESC_NOTIFY_CHANNEL,
            bytes: &voltage,
            monotonic_ms: ms(2),
        },
        &mut output,
    );
    assert_eq!(
        telemetry_events(&output)
            .last()
            .map(|delta| delta.battery_level_estimated),
        Some(cutout_core::TelemetryFieldUpdate::Invalid)
    );

    let explicit = VescBoardProfile::without_geometry()
        .with_vesc_battery_type(crate::VescBatteryType::LiIon, SeriesCount::new(3));
    let mut configured = ReadOnlySession::<VescGenericModel>::with_decoder(
        VescNotificationDecoder::with_board_profile(explicit),
    );
    let mut output = Vec::new();
    configured.handle(
        SessionInput::LinkUp(LinkInfo {
            monotonic_ms: ms(0),
            max_write_len: None,
        }),
        &mut output,
    );
    configured.handle(
        SessionInput::Notification {
            service: None,
            channel: VESC_NOTIFY_CHANNEL,
            bytes: &voltage,
            monotonic_ms: ms(1),
        },
        &mut output,
    );
    assert_eq!(
        telemetry_events(&output)
            .last()
            .map(|delta| delta.battery_level_estimated),
        Some(cutout_core::TelemetryFieldUpdate::Set(Measured::estimated(
            cutout_core::BatteryLevel::from_percent(100)
        )))
    );
}

#[test]
fn vesc_host_discards_estimated_battery_when_series_becomes_unknown() {
    let mut host = cutout_core::HostSession::new(ReadOnlySession::<VescGenericModel>::default());
    host.ingest_link_up(LinkInfo {
        monotonic_ms: ms(0),
        max_write_len: None,
    });
    for (at, bytes) in [
        (1, vesc_battery_motor_config_frame(0, 10)),
        (2, vesc_selective_values_frame().to_vec()),
    ] {
        host.ingest_notification_owned(VESC_NOTIFY_CHANNEL, bytes, ms(at));
    }
    let before = host.current_snapshot();
    assert!(before.battery_level_estimated.is_some());
    assert!(before.voltage.is_some());
    host.ingest_notification_owned(
        VESC_NOTIFY_CHANNEL,
        vesc_battery_motor_config_frame(0, 0),
        ms(3),
    );
    let after = host.current_snapshot();
    assert_eq!(
        after.battery_level_estimated, None,
        "unknown series must retire the previous estimate immediately"
    );
    assert_eq!(after.voltage, before.voltage);
    assert_eq!(after.battery_level_reported, before.battery_level_reported);
}

fn vesc_battery_host() -> cutout_core::HostSession<ReadOnlySession<VescGenericModel>> {
    let mut host = cutout_core::HostSession::new(ReadOnlySession::<VescGenericModel>::default());
    host.ingest_link_up(LinkInfo {
        monotonic_ms: ms(0),
        max_write_len: None,
    });
    host.ingest_notification_owned(
        VESC_NOTIFY_CHANNEL,
        vesc_battery_motor_config_frame(0, 10),
        ms(1),
    );
    host.ingest_notification_owned(
        VESC_NOTIFY_CHANNEL,
        vesc_selective_values_frame().to_vec(),
        ms(2),
    );
    assert!(host.current_snapshot().battery_level_estimated.is_some());
    let _ = host.drain_outputs();
    host
}

fn vesc_motor_setup_frame() -> Vec<u8> {
    let mut payload = vec![91];
    payload.resize(41, 0);
    payload.push(14);
    payload.extend_from_slice(&1.0_f32.to_bits().to_be_bytes());
    payload.extend_from_slice(&0.090_f32.to_bits().to_be_bytes());
    vesc_test_frame(&payload)
}

#[test]
fn vesc_host_invalidates_estimate_only_when_effective_battery_basis_changes() {
    for replacement in [
        vesc_battery_motor_config_frame(0, 0),
        vesc_battery_motor_config_frame(99, 10),
        vesc_battery_motor_config_frame(0, 12),
        vesc_motor_setup_frame(),
    ] {
        let mut host = vesc_battery_host();
        let before = host.current_snapshot();
        host.ingest_notification_owned(VESC_NOTIFY_CHANNEL, replacement, ms(3));
        let after = host.current_snapshot();
        assert_eq!(after.battery_level_estimated, None);
        assert_eq!(after.voltage, before.voltage);
        assert_eq!(after.speed, before.speed);
        assert_eq!(after.speed_observed_at_ms, before.speed_observed_at_ms);
        assert_eq!(after.battery_level_reported, before.battery_level_reported);
        assert_eq!(telemetry_events(&host.drain_outputs()).len(), 1);
    }
    let mut host = vesc_battery_host();
    let before = host.current_snapshot();
    host.ingest_notification_owned(
        VESC_NOTIFY_CHANNEL,
        vesc_battery_motor_config_frame(0, 10),
        ms(3),
    );
    assert_eq!(host.current_snapshot(), before);
    assert_eq!(telemetry_events(&host.drain_outputs()), []);
}

#[test]
fn vesc_host_estimate_invalidation_respects_coalesced_reply_order() {
    let values = vesc_selective_values_frame();
    let changed = vesc_battery_motor_config_frame(0, 12);
    for (first, second, estimate_expected) in [
        (values.to_vec(), changed.clone(), false),
        (changed, values.to_vec(), true),
        (
            vesc_battery_motor_config_frame(0, 0),
            values.to_vec(),
            false,
        ),
        (
            values.to_vec(),
            vesc_battery_motor_config_frame(0, 0),
            false,
        ),
    ] {
        let mut host = vesc_battery_host();
        let mut batch = first;
        batch.extend_from_slice(&second);
        host.ingest_notification_owned(VESC_NOTIFY_CHANNEL, batch, ms(3));
        assert_eq!(
            host.current_snapshot().battery_level_estimated.is_some(),
            estimate_expected
        );
        assert_eq!(
            host.current_snapshot().voltage,
            Some(Measured::reported(Voltage::from_millivolts(37_500)))
        );
        let outputs = host.drain_outputs();
        assert_eq!(telemetry_events(&outputs).len(), 2);
        let events = outputs.iter().fold(
            SemanticEventCount::default(),
            |count, output| match output {
                SessionOutput::NotificationIngest(NotificationIngestOutcome::SemanticEvents {
                    event_count,
                    ..
                }) => count.saturating_add(*event_count),
                _ => count,
            },
        );
        assert_eq!(events, SemanticEventCount::from_events(3));
        assert_eq!(
            outputs
                .iter()
                .filter(|output| matches!(output, SessionOutput::Event(_)))
                .count(),
            3
        );
    }
}

#[test]
fn vesc_host_configured_battery_basis_survives_learned_config_changes() {
    let profile = VescBoardProfile::without_geometry()
        .with_vesc_battery_type(crate::VescBatteryType::LiIon, SeriesCount::new(10));
    let mut host =
        cutout_core::HostSession::new(ReadOnlySession::<VescGenericModel>::with_decoder(
            VescNotificationDecoder::with_board_profile(profile),
        ));
    host.ingest_link_up(LinkInfo {
        monotonic_ms: ms(0),
        max_write_len: None,
    });
    host.ingest_notification_owned(
        VESC_NOTIFY_CHANNEL,
        vesc_selective_values_frame().to_vec(),
        ms(1),
    );
    let before = host.current_snapshot();
    assert!(before.battery_level_estimated.is_some());
    let _ = host.drain_outputs();
    for replacement in [
        vesc_battery_motor_config_frame(0, 0),
        vesc_motor_setup_frame(),
    ] {
        host.ingest_notification_owned(VESC_NOTIFY_CHANNEL, replacement, ms(2));
        assert_eq!(host.current_snapshot(), before);
        assert_eq!(telemetry_events(&host.drain_outputs()), []);
    }
}

#[test]
fn vesc_host_controller_change_without_voltage_retires_battery_estimate() {
    let mut host = vesc_battery_host();
    let before = host.current_snapshot();
    let mut payload = vec![50];
    payload.extend_from_slice(&VescValuesMask::CONTROLLER_ID.bits().to_be_bytes());
    payload.push(21);
    host.ingest_notification_owned(VESC_NOTIFY_CHANNEL, vesc_test_frame(&payload), ms(3));
    let after = host.current_snapshot();
    assert_eq!(after.battery_level_estimated, None);
    assert_eq!(after.voltage, before.voltage);
    assert_eq!(after.speed_observed_at_ms, before.speed_observed_at_ms);
}

fn assert_vesc_battery_projection(
    snapshot: &cutout_core::TelemetrySnapshot,
    before: &cutout_core::TelemetrySnapshot,
    voltage_at: u64,
    speed_at: u64,
) {
    assert_eq!(snapshot.voltage_observed_at_ms, Some(ms(voltage_at)));
    assert_eq!(snapshot.speed_observed_at_ms, Some(ms(speed_at)));
    assert_eq!(
        snapshot.battery_current_observed_at_ms,
        before.battery_current_observed_at_ms
    );
    assert_eq!(
        snapshot.battery_level_reported,
        before.battery_level_reported
    );
    assert_eq!(
        cutout_core::TelemetrySnapshotDto::from(*snapshot).battery_level_estimated,
        snapshot.battery_level_estimated.map(Into::into)
    );
}

#[test]
fn vesc_host_masked_values_preserve_estimate_and_unknown_voltage_clears_it() {
    let mut payload = vec![50];
    payload.extend_from_slice(&VescValuesMask::RPM.bits().to_be_bytes());
    payload.extend_from_slice(&6_000_i32.to_be_bytes());
    let omitted_voltage = vesc_test_frame(&payload);
    let mut payload = vec![50];
    payload.extend_from_slice(&VescValuesMask::VOLTAGE_IN.bits().to_be_bytes());
    payload.extend_from_slice(&400_i16.to_be_bytes());
    let voltage = vesc_test_frame(&payload);

    for (battery_type, cells) in [(0, 0), (99, 10)] {
        let mut host = vesc_battery_host();
        let before = host.current_snapshot();
        host.ingest_notification_owned(VESC_NOTIFY_CHANNEL, omitted_voltage.clone(), ms(3));
        let snapshot = host.current_snapshot();
        assert_eq!(
            snapshot.battery_level_estimated,
            before.battery_level_estimated
        );
        assert_vesc_battery_projection(&snapshot, &before, 2, 3);
        let delta = telemetry_events(&host.drain_outputs())[0];
        assert_eq!(
            delta.battery_level_estimated,
            cutout_core::TelemetryFieldUpdate::Unchanged
        );

        for (at, bytes, voltage_at, speed_at) in [
            (
                4,
                vesc_battery_motor_config_frame(battery_type, cells),
                2,
                3,
            ),
            (5, omitted_voltage.clone(), 2, 5),
            (6, voltage.clone(), 6, 5),
            (7, vesc_battery_motor_config_frame(0, 10), 6, 5),
        ] {
            host.ingest_notification_owned(VESC_NOTIFY_CHANNEL, bytes, ms(at));
            let snapshot = host.current_snapshot();
            assert_eq!(snapshot.battery_level_estimated, None);
            assert_vesc_battery_projection(&snapshot, &before, voltage_at, speed_at);
        }
        let invalidated = host.current_snapshot();
        assert_eq!(
            invalidated.voltage,
            Some(Measured::reported(Voltage::from_millivolts(40_000)))
        );
        host.ingest_notification_owned(VESC_NOTIFY_CHANNEL, voltage.clone(), ms(8));
        let restored = host.current_snapshot();
        assert!(restored.battery_level_estimated.is_some());
        assert_eq!(restored.voltage, invalidated.voltage);
        assert_vesc_battery_projection(&restored, &before, 8, 5);

        host.ingest_notification_owned(VESC_NOTIFY_CHANNEL, omitted_voltage.clone(), ms(9));
        let after = host.current_snapshot();
        assert_eq!(
            after.battery_level_estimated,
            restored.battery_level_estimated
        );
        assert_eq!(after.voltage, restored.voltage);
        assert_vesc_battery_projection(&after, &before, 8, 9);
    }
}

fn vesc_stats_frame() -> [u8; 54] {
    [
        2, 49, 128, 0, 0, 7, 255, 63, 128, 0, 0, 64, 0, 0, 0, 64, 64, 0, 0, 64, 128, 0, 0, 64, 160,
        0, 0, 64, 192, 0, 0, 64, 224, 0, 0, 65, 0, 0, 0, 65, 16, 0, 0, 65, 32, 0, 0, 65, 48, 0, 0,
        213, 206, 3,
    ]
}

const LIVE_VESC_VALUES_CHUNK_0: [u8; 2] = hex_literal::hex!("024a");
const LIVE_VESC_VALUES_CHUNK_1: [u8; 20] =
    hex_literal::hex!("04010b00ea000000000000000000000000000000");
const LIVE_VESC_VALUES_CHUNK_2: [u8; 20] =
    hex_literal::hex!("00000000000000026b0000000000000000000000");
const LIVE_VESC_VALUES_CHUNK_3: [u8; 20] =
    hex_literal::hex!("0000000000fffffffe00000004000036ee861700");
const LIVE_VESC_VALUES_CHUNK_4: [u8; 14] = hex_literal::hex!("000000000000000007ffffffec00");
const LIVE_VESC_VALUES_CHUNK_5: [u8; 3] = hex_literal::hex!("e3be03");

fn live_vesc_values_ble_uart_chunks() -> [&'static [u8]; 6] {
    [
        &LIVE_VESC_VALUES_CHUNK_0,
        &LIVE_VESC_VALUES_CHUNK_1,
        &LIVE_VESC_VALUES_CHUNK_2,
        &LIVE_VESC_VALUES_CHUNK_3,
        &LIVE_VESC_VALUES_CHUNK_4,
        &LIVE_VESC_VALUES_CHUNK_5,
    ]
}

fn refloat_info_frame() -> ArrayVec<u8, VESC_MAX_FRAME_LEN> {
    refloat_info_frame_with_version(1, 3, 0)
}

fn refloat_info_frame_with_version(
    major: u8,
    minor: u8,
    patch: u8,
) -> ArrayVec<u8, VESC_MAX_FRAME_LEN> {
    refloat_info_frame_with_identity("Refloat", 0, major, minor, patch)
}

fn refloat_info_frame_with_identity(
    package_name: &str,
    flags: u8,
    major: u8,
    minor: u8,
    patch: u8,
) -> ArrayVec<u8, VESC_MAX_FRAME_LEN> {
    let mut payload = [0_u8; 60];
    payload[..4].copy_from_slice(&[101, 0, 2, flags]);
    let package_name_bytes = package_name.as_bytes();
    assert!(
        package_name_bytes.len() <= 20,
        "fixture package name fits INFO"
    );
    payload[4..4 + package_name_bytes.len()].copy_from_slice(package_name_bytes);
    payload[24..27].copy_from_slice(&[major, minor, patch]);
    payload[51..55].copy_from_slice(&1_000_u32.to_be_bytes());
    let mut frame = ArrayVec::new();
    crate::refloat_codec::encode_custom_app_frame(&payload, &mut frame).unwrap();
    frame
}

fn refloat_realtime_ids_frame() -> ArrayVec<u8, VESC_MAX_FRAME_LEN> {
    refloat_realtime_ids_frame_with_fields(&["motor.speed", "imu.pitch"])
}

fn refloat_realtime_ids_frame_with_fields(fields: &[&str]) -> ArrayVec<u8, VESC_MAX_FRAME_LEN> {
    let mut payload = ArrayVec::<u8, VESC_MAX_FRAME_LEN>::new();
    payload
        .try_extend_from_slice(&[
            REFLOAT_PACKAGE_INTERFACE_ID,
            REFLOAT_COMMAND_REALTIME_DATA_IDS,
            u8::try_from(fields.len()).expect("fixture field count fits"),
        ])
        .expect("header fits");
    for field in fields {
        append_refloat_string(&mut payload, field);
    }
    payload.try_push(0).expect("runtime count fits");
    custom_app_frame(&payload)
}

fn refloat_realtime_data_frame() -> ArrayVec<u8, VESC_MAX_FRAME_LEN> {
    refloat_realtime_data_frame_with_fault_code(0)
}

fn refloat_realtime_data_frame_with_fault_code(fault_code: u8) -> ArrayVec<u8, VESC_MAX_FRAME_LEN> {
    refloat_realtime_data_frame_with_fields_and_fault_code(&[0x3c00, 0xc000], fault_code)
}

fn refloat_realtime_data_frame_with_fields_and_fault_code(
    values: &[u16],
    fault_code: u8,
) -> ArrayVec<u8, VESC_MAX_FRAME_LEN> {
    let mut payload = ArrayVec::<u8, VESC_MAX_FRAME_LEN>::new();
    payload
        .try_extend_from_slice(&[
            REFLOAT_PACKAGE_INTERFACE_ID,
            REFLOAT_COMMAND_REALTIME_DATA,
            0x4,
            0,
        ])
        .expect("header fits");
    payload
        .try_extend_from_slice(&42_u32.to_be_bytes())
        .expect("time fits");
    payload
        .try_extend_from_slice(&[0x13, 0xc1, 0xa6, 8])
        .expect("state fits");
    for value in values {
        payload
            .try_extend_from_slice(&value.to_be_bytes())
            .expect("realtime values fit");
    }
    payload
        .try_extend_from_slice(&0x0000_0004_u32.to_be_bytes())
        .expect("alerts fit");
    payload
        .try_extend_from_slice(&0_u32.to_be_bytes())
        .expect("alerts fit");
    payload.try_push(fault_code).expect("fault fits");
    custom_app_frame(&payload)
}

fn refloat_all_data_fault_frame(fault_code: u8) -> ArrayVec<u8, VESC_MAX_FRAME_LEN> {
    custom_app_frame(&[REFLOAT_PACKAGE_INTERFACE_ID, 10, 69, fault_code])
}

fn refloat_masked_fault_state_frame() -> ArrayVec<u8, VESC_MAX_FRAME_LEN> {
    let mut payload = ArrayVec::<u8, VESC_MAX_FRAME_LEN>::new();
    payload
        .try_extend_from_slice(&[
            REFLOAT_PACKAGE_INTERFACE_ID,
            crate::refloat_codec::REFLOAT_COMMAND_REALTIME_DATA_MASKED,
            0,
        ])
        .expect("masked header fits");
    payload
        .try_extend_from_slice(&crate::refloat_codec::REFLOAT_RT_MASK1_STATE_FLAGS.to_be_bytes())
        .expect("mask one fits");
    payload
        .try_extend_from_slice(&0_u32.to_be_bytes())
        .expect("mask two fits");
    payload
        .try_extend_from_slice(&1_u32.to_be_bytes())
        .expect("time fits");
    let state_flags = (3_u32 << 24) | (1 << 20) | (1 << 16) | (2 << 8);
    payload
        .try_extend_from_slice(&state_flags.to_be_bytes())
        .expect("state flags fit");
    custom_app_frame(&payload)
}

fn vesc_identity_fault_frame(controller_id: u8, fault_code: Option<u8>) -> Vec<u8> {
    let mut payload = vec![50];
    let mask = if fault_code.is_some() {
        VescValuesMask::CONTROLLER_ID | VescValuesMask::FAULT_CODE
    } else {
        VescValuesMask::CONTROLLER_ID
    };
    payload.extend_from_slice(&mask.bits().to_be_bytes());
    if let Some(fault_code) = fault_code {
        payload.push(fault_code);
    }
    payload.push(controller_id);
    vesc_test_frame(&payload)
}

fn vesc_firmware_info_frame(major: u8, minor: u8) -> Vec<u8> {
    vesc_test_frame(&[0, major, minor, 0])
}

fn vesc_full_firmware_info_frame(
    major: u8,
    minor: u8,
    test_version: u8,
    commit_hash: &str,
    user_commit_hash: &str,
) -> Vec<u8> {
    let mut payload = vec![157, major, minor, test_version];
    payload.extend_from_slice(commit_hash.as_bytes());
    payload.push(0);
    payload.extend_from_slice(user_commit_hash.as_bytes());
    payload.push(0);
    vesc_test_frame(&payload)
}

fn vesc_fault_frame(fault_code: u8) -> Vec<u8> {
    let mut payload = vec![50];
    payload.extend_from_slice(&VescValuesMask::FAULT_CODE.bits().to_be_bytes());
    payload.push(fault_code);
    vesc_test_frame(&payload)
}

fn custom_app_frame(app_data: &[u8]) -> ArrayVec<u8, VESC_MAX_FRAME_LEN> {
    let mut frame = ArrayVec::<u8, VESC_MAX_FRAME_LEN>::new();
    encode_custom_app_frame(app_data, &mut frame).expect("frame encodes");
    frame
}

fn append_refloat_string(payload: &mut ArrayVec<u8, VESC_MAX_FRAME_LEN>, string: &str) {
    payload
        .try_push(u8::try_from(string.len()).expect("fixture string length fits"))
        .expect("string length fits");
    payload
        .try_extend_from_slice(string.as_bytes())
        .expect("string fits");
}

fn telemetry_events(output: &[SessionOutput]) -> Vec<TelemetryDelta> {
    output
        .iter()
        .filter_map(|item| match item {
            SessionOutput::Event(DeviceEvent::Telemetry(delta)) => Some(*delta),
            _ => None,
        })
        .collect()
}

fn read_only_response_events(output: &[SessionOutput]) -> Vec<ReadOnlyResponse> {
    output
        .iter()
        .filter_map(|item| match item {
            SessionOutput::Event(DeviceEvent::ReadOnlyResponse(response)) => Some(response.clone()),
            _ => None,
        })
        .collect()
}

fn available_battery_page(response: &ReadOnlyResponse) -> Option<BatteryPagePayload> {
    match response {
        ReadOnlyResponse::Battery(readback) => readback.page().cloned(),
        _ => None,
    }
}

fn diagnostic_error_events(output: &[SessionOutput]) -> Vec<cutout_core::DiagnosticError> {
    output
        .iter()
        .filter_map(|item| match item {
            SessionOutput::Event(DeviceEvent::DiagnosticError(error)) => Some(*error),
            _ => None,
        })
        .collect()
}

fn diagnostic_counter_events(output: &[SessionOutput]) -> Vec<ParserDiagnostics> {
    output
        .iter()
        .filter_map(|item| match item {
            SessionOutput::Event(DeviceEvent::Diagnostics(diagnostics)) => Some(*diagnostics),
            _ => None,
        })
        .collect()
}

fn notification_ingest_outcomes(output: &[SessionOutput]) -> Vec<NotificationIngestOutcome> {
    output
        .iter()
        .filter_map(|item| match item {
            SessionOutput::NotificationIngest(outcome) => Some(outcome.clone()),
            _ => None,
        })
        .collect()
}

fn aero_bms_body_gap(
    frame: &[u8],
    selector: u8,
    monotonic_ms: MonotonicTimestamp,
) -> NotificationIngestOutcome {
    NotificationIngestOutcome::parser_gap(
        ProtocolFamily::VeteranLeaperkimNosfet,
        VETERAN_DATA_CHANNEL,
        NotificationByteLen::from_bytes(frame.len()),
        monotonic_ms,
        ParserGapEvidence {
            classifier: PayloadClassifier::selector(ProtocolSelector::new(selector)),
            body_len: PayloadBodyLen::from_bytes(frame[47..frame.len() - 4].len()),
            retained_payload: RetainedNotificationPayload::from_bytes(&frame[47..frame.len() - 4]),
        },
    )
}

fn begode_frame_gap(
    frame: &[u8],
    tag: u16,
    monotonic_ms: MonotonicTimestamp,
) -> NotificationIngestOutcome {
    NotificationIngestOutcome::parser_gap(
        ProtocolFamily::BegodeGotway,
        BEGODE_DATA_CHANNEL,
        NotificationByteLen::from_bytes(frame.len()),
        monotonic_ms,
        ParserGapEvidence {
            classifier: PayloadClassifier::tag(ProtocolTag::new(tag)),
            body_len: PayloadBodyLen::from_bytes(frame.len()),
            retained_payload: RetainedNotificationPayload::from_bytes(frame),
        },
    )
}

fn aero_output_for_notification(bytes: &[u8]) -> Vec<SessionOutput> {
    let mut session = ReadOnlySession::<NosfetAeroModel>::default();
    let mut output = Vec::new();

    session.handle(
        SessionInput::LinkUp(LinkInfo {
            monotonic_ms: ms(1),
            max_write_len: Some(write_len(185)),
        }),
        &mut output,
    );
    output.clear();

    session.handle(
        SessionInput::Notification {
            service: None,
            channel: VETERAN_DATA_CHANNEL,
            bytes,
            monotonic_ms: ms(42),
        },
        &mut output,
    );

    output
}

fn aero_output_for_notification_chunks(chunks: &[&[u8]]) -> Vec<SessionOutput> {
    let mut session = ReadOnlySession::<NosfetAeroModel>::default();
    let mut output = Vec::new();

    session.handle(
        SessionInput::LinkUp(LinkInfo {
            monotonic_ms: ms(1),
            max_write_len: Some(write_len(185)),
        }),
        &mut output,
    );
    output.clear();

    for (index, bytes) in chunks.iter().enumerate() {
        session.handle(
            SessionInput::Notification {
                service: None,
                channel: VETERAN_DATA_CHANNEL,
                bytes,
                monotonic_ms: ms(42 + u64::try_from(index).expect("chunk index fits")),
            },
            &mut output,
        );
    }

    output
}

fn falcon_output_for_notification_chunks(chunks: &[&[u8]]) -> Vec<SessionOutput> {
    let mut session = ReadOnlySession::<BegodeFalconModel>::default();
    let mut output = Vec::new();

    session.handle(
        SessionInput::LinkUp(LinkInfo {
            monotonic_ms: ms(1),
            max_write_len: Some(write_len(185)),
        }),
        &mut output,
    );
    for (index, bytes) in chunks.iter().enumerate() {
        session.handle(
            SessionInput::Notification {
                service: None,
                channel: BEGODE_DATA_CHANNEL,
                bytes,
                monotonic_ms: ms(42 + u64::try_from(index).expect("fixture index fits")),
            },
            &mut output,
        );
    }

    output
}

fn vesc_output_for_notification_chunks(chunks: &[&[u8]]) -> Vec<SessionOutput> {
    let mut session = ReadOnlySession::<VescGenericModel>::default();
    let mut output = Vec::new();

    session.handle(
        SessionInput::LinkUp(LinkInfo {
            monotonic_ms: ms(1),
            max_write_len: Some(write_len(185)),
        }),
        &mut output,
    );

    for (index, bytes) in chunks.iter().enumerate() {
        session.handle(
            SessionInput::Notification {
                service: None,
                channel: VESC_NOTIFY_CHANNEL,
                bytes,
                monotonic_ms: ms(42 + u64::try_from(index).expect("chunk index fits")),
            },
            &mut output,
        );
    }

    output
}

fn ingest_vesc_notification_chunks(
    session: &mut ReadOnlySession<VescGenericModel>,
    output: &mut Vec<SessionOutput>,
    chunks: &[&[u8]],
    start_ms: u64,
) {
    for (index, bytes) in chunks.iter().enumerate() {
        session.handle(
            SessionInput::Notification {
                service: None,
                channel: VESC_NOTIFY_CHANNEL,
                bytes,
                monotonic_ms: ms(start_ms.saturating_add(u64::try_from(index).expect("index fits"))),
            },
            output,
        );
    }
}

fn assert_vesc_fragmented_read_only_responses_match(frame: &[u8]) {
    let chunks: Vec<_> = frame.chunks(1).collect();
    let whole_responses = read_only_response_events(&vesc_output_for_notification_chunks(&[frame]));
    let fragmented_responses =
        read_only_response_events(&vesc_output_for_notification_chunks(&chunks));

    assert_eq!(fragmented_responses, whole_responses);
}

fn falcon_telemetry_for_notifications(notifications: &[&[u8]]) -> Vec<TelemetryDelta> {
    let output = falcon_output_for_notification_chunks(notifications);

    telemetry_events(&output)
}

fn assert_falcon_fragmented_read_only_responses_match(frame: &[u8]) {
    let chunks: Vec<_> = frame.chunks(1).collect();
    let whole_responses =
        read_only_response_events(&falcon_output_for_notification_chunks(&[frame]));
    let fragmented_responses =
        read_only_response_events(&falcon_output_for_notification_chunks(&chunks));

    assert_eq!(fragmented_responses, whole_responses);
}

fn read_only_responses_for_notification(bytes: &[u8]) -> Vec<ReadOnlyResponse> {
    let mut session = ReadOnlySession::<NosfetAeroModel>::default();
    let mut output = Vec::new();

    session.handle(
        SessionInput::LinkUp(LinkInfo {
            monotonic_ms: ms(1),
            max_write_len: Some(write_len(185)),
        }),
        &mut output,
    );
    session.handle(
        SessionInput::Notification {
            service: None,
            channel: VETERAN_DATA_CHANNEL,
            bytes,
            monotonic_ms: ms(42),
        },
        &mut output,
    );

    read_only_response_events(&output)
}

fn live_aero_telemetry() -> TelemetryDelta {
    let mut session = ReadOnlySession::<NosfetAeroModel>::default();
    let mut output = Vec::new();

    session.handle(
        SessionInput::LinkUp(LinkInfo {
            monotonic_ms: ms(1),
            max_write_len: Some(write_len(185)),
        }),
        &mut output,
    );
    session.handle(
        SessionInput::Notification {
            service: None,
            channel: VETERAN_DATA_CHANNEL,
            bytes: &live_aero_frame(),
            monotonic_ms: ms(42),
        },
        &mut output,
    );

    telemetry_events(&output)
        .into_iter()
        .next()
        .expect("live Aero notification emits telemetry")
}

#[test]
fn shared_read_only_session_link_up_subscribes_profile_channel() {
    let mut connected = false;
    let mut decoder = NoopNotificationDecoder;
    let mut output = Vec::new();

    handle_read_only_session::<TestModel>(
        &mut connected,
        &mut decoder,
        SessionInput::LinkUp(LinkInfo {
            monotonic_ms: ms(7),
            max_write_len: Some(write_len(185)),
        }),
        &mut output,
    );

    assert!(connected);
    assert!(output.iter().any(|item| matches!(
        item,
        SessionOutput::Transport(TransportAction::Subscribe { channel }) if *channel == TEST_CHANNEL
    )));
}

#[test]
fn begode_malformed_frame_emits_detailed_and_aggregate_diagnostics() {
    let mut session = ReadOnlySession::<BegodeFalconModel>::default();
    let mut output = Vec::new();
    session.handle(
        SessionInput::LinkUp(LinkInfo {
            monotonic_ms: ms(1),
            max_write_len: Some(write_len(185)),
        }),
        &mut output,
    );

    let mut malformed = live_begode_a_frame();
    malformed[20] = 0;
    session.handle(
        SessionInput::Notification {
            service: None,
            channel: BEGODE_DATA_CHANNEL,
            bytes: &malformed,
            monotonic_ms: ms(42),
        },
        &mut output,
    );

    assert_eq!(
        diagnostic_error_events(&output),
        vec![cutout_core::DiagnosticError::from_parser_error(
            ParserError::MalformedFrame
        )]
    );
    assert_eq!(
        diagnostic_counter_events(&output)
            .last()
            .map(|diagnostics| diagnostics.malformed_frames),
        Some(cutout_core::ParserDiagnosticCount::from_events(1))
    );
}

#[test]
fn shared_read_only_session_accepts_matching_notifications_when_connected() {
    let mut connected = true;
    let mut decoder = NoopNotificationDecoder;
    let mut output = Vec::new();

    handle_read_only_session::<TestModel>(
        &mut connected,
        &mut decoder,
        SessionInput::Notification {
            service: None,
            channel: TEST_CHANNEL,
            bytes: &[0x01, 0x02, 0x03],
            monotonic_ms: ms(11),
        },
        &mut output,
    );

    assert!(output.iter().any(|item| matches!(
        item,
        SessionOutput::NotificationIngest(NotificationIngestOutcome::Ignored {
            evidence,
            reason: cutout_core::IgnoredNotificationReason::AcceptedButUnmapped,
        }) if evidence.family == Some(TestModel::PROTOCOL)
                && evidence.channel == TEST_CHANNEL
                && evidence.monotonic_ms == ms(11)
                && evidence.len == NotificationByteLen::from_bytes(3)
    )));
}

#[test]
fn shared_read_only_session_reports_wrong_channel_with_model_family() {
    let mut connected = true;
    let mut decoder = NoopNotificationDecoder;
    let mut output = Vec::new();
    let wrong_channel = GattChannel::from_bytes([0xDD; 16]);

    handle_read_only_session::<TestModel>(
        &mut connected,
        &mut decoder,
        SessionInput::Notification {
            service: None,
            channel: wrong_channel,
            bytes: &[0x01, 0x02, 0x03, 0x04],
            monotonic_ms: ms(12),
        },
        &mut output,
    );

    assert_eq!(
        notification_ingest_outcomes(&output),
        vec![NotificationIngestOutcome::wrong_channel_for_family_bytes(
            TestModel::PROTOCOL,
            wrong_channel,
            &[0x01, 0x02, 0x03, 0x04],
            ms(12),
        )]
    );
}

#[test]
fn shared_read_only_session_ignores_notifications_when_disconnected() {
    let mut connected = false;
    let mut decoder = NoopNotificationDecoder;
    let mut output = Vec::new();

    handle_read_only_session::<TestModel>(
        &mut connected,
        &mut decoder,
        SessionInput::Notification {
            service: None,
            channel: TEST_CHANNEL,
            bytes: &[0x01, 0x02, 0x03],
            monotonic_ms: ms(11),
        },
        &mut output,
    );

    assert_eq!(output.len(), 0);
}

#[test]
fn configured_session_constructors_remain_const() {
    let read_only = const { ReadOnlySession::<TestModel>::with_decoder(NoopNotificationDecoder) };
    let benign = const { BenignControlSession::<TestModel>::with_decoder(NoopNotificationDecoder) };
    let settings = const {
        StationarySettingsWriteSession::<TestModel>::with_decoder(NoopNotificationDecoder)
    };

    assert!(!read_only.connected);
    assert!(!benign.read_only.connected);
    assert!(!settings.read_only.connected);
}

#[test]
fn read_only_session_shells_remain_small() {
    assert!(
        size_of::<ReadOnlySession<BegodeFalconModel>>() <= 64,
        "Falcon shell is {} bytes",
        size_of::<ReadOnlySession<BegodeFalconModel>>()
    );
    assert!(size_of::<ReadOnlySession<NosfetAeroModel>>() <= 288);
}

#[test]
fn begode_falcon_session_emits_live_a_telemetry() {
    let live_a = live_begode_a_frame();
    let telemetry = falcon_telemetry_for_notifications(&[&live_a]);

    assert_eq!(telemetry.len(), 1);
    assert_eq!(
        telemetry[0].voltage.map(|value| value.value.get()),
        Some(90_075)
    );
    assert_eq!(
        telemetry[0].speed.map(|value| value.value.get()),
        Some(13_360)
    );
    assert_eq!(
        telemetry[0].distance.map(|value| value.value.get()),
        Some(750_000)
    );
}

#[test]
fn falcon_live_a_phase_current_does_not_become_pack_power_and_extra_reports_signed_battery_current()
{
    let live_a = live_begode_a_frame();
    let extra = live_begode_extra_frame();
    let deltas = falcon_telemetry_for_notifications(&[&live_a, &extra]);

    assert_eq!(deltas.len(), 2);
    assert_eq!(
        deltas[0]
            .motor_current
            .map(|reading| reading.value.as_milliamps()),
        Some(-11_800)
    );
    assert_eq!(deltas[0].power, None);
    assert_eq!(
        deltas[1].battery_current.map(|reading| reading.value),
        Some(cutout_core::BatteryCurrent::current_in(1_000))
    );
    assert_eq!(deltas[1].power, None);
}

#[test]
fn falcon_snapshot_distinguishes_omitted_invalid_and_valid_pwm() {
    let live_a = live_begode_a_frame();
    let mut snapshot = cutout_core::TelemetrySnapshot::default();
    let frames = [40_i16, 3277, -3277, -20].map(|raw| {
        let mut extra = live_begode_extra_frame();
        extra[8..10].copy_from_slice(&raw.to_be_bytes());
        extra
    });
    let notifications: Vec<&[u8]> = frames
        .iter()
        .flat_map(|extra| [extra.as_slice(), live_a.as_slice()])
        .collect();
    let deltas = falcon_telemetry_for_notifications(&notifications);
    assert_eq!(deltas.len(), 8);
    for (delta, expected) in deltas.into_iter().zip([
        Some(400),
        Some(400),
        None,
        None,
        None,
        None,
        Some(-200),
        Some(-200),
    ]) {
        snapshot.apply_delta(delta);
        assert_eq!(
            snapshot.pwm.map(|value| value.value.as_permille()),
            expected
        );
        assert_eq!(snapshot.at_ms, Some(delta.at_ms));
        let projected = cutout_core::TelemetryDeltaDto::from(delta);
        assert_eq!(projected.pwm, delta.pwm.map(Into::into));
    }
}

#[test]
fn falcon_live_a_does_not_publish_firmware_settings_as_pwm() {
    let live_a = live_begode_a_frame();
    let telemetry = falcon_telemetry_for_notifications(&[&live_a]);
    assert_eq!(telemetry.len(), 1);
    assert_eq!(
        telemetry[0].pwm,
        cutout_core::TelemetryFieldUpdate::Unchanged
    );
}

#[test]
fn falcon_extra_pwm_uses_whole_percent_wire_units() {
    for percent in [-100_i16, -40, 0, 40, 100] {
        let mut extra = live_begode_extra_frame();
        extra[8..10].copy_from_slice(&percent.to_be_bytes());
        let live_a = live_begode_a_frame();
        let telemetry = falcon_telemetry_for_notifications(&[&extra, &live_a]);
        assert_eq!(telemetry.len(), 2);
        assert_eq!(
            telemetry[0].pwm,
            cutout_core::TelemetryFieldUpdate::Set(Measured {
                verification: VerificationStatus::SourceVerified,
                ..Measured::reported(cutout_core::DutyCycle::from_permille(percent * 10))
            })
        );
        assert_eq!(
            telemetry[1].pwm,
            cutout_core::TelemetryFieldUpdate::Unchanged,
            "Live A must not overwrite the dedicated PWM reading"
        );
    }
}

#[test]
fn falcon_live_a_binds_beeper_readback_without_inventing_a_value() {
    for level in [0_u8, 1, 9, 10, 255] {
        let mut live_a = live_begode_a_frame();
        live_a[17] = level;
        let output = falcon_output_for_notification_chunks(&[&live_a]);
        let observations: Vec<_> = read_only_response_events(&output)
            .into_iter()
            .filter_map(|response| match response {
                ReadOnlyResponse::Settings(settings) => Some(settings),
                _ => None,
            })
            .flat_map(|settings| {
                crate::device_settings::falcon_control_profile().normalize_readback(settings)
            })
            .filter(|observation| observation.id == cutout_core::SettingId::BeeperVolumeLevel)
            .collect();
        assert_eq!(
            observations.len(),
            1,
            "present raw field must survive admission"
        );
        let expected = (1..=9).contains(&level).then(|| Measured {
            verification: VerificationStatus::SourceVerified,
            ..Measured::reported(cutout_core::DeviceSettingValue::Number(i32::from(level)))
        });
        assert_eq!(observations[0].value, expected);
    }
}

#[test]
fn begode_falcon_live_a_retains_complete_frame_evidence() {
    let live_a = live_begode_a_frame();
    let output = falcon_output_for_notification_chunks(&[live_a.as_slice()]);
    let outcomes = notification_ingest_outcomes(&output);

    assert_eq!(
        outcomes,
        vec![
            begode_frame_gap(live_a.as_slice(), 0x00, ms(42)),
            NotificationIngestOutcome::semantic_events(
                ProtocolFamily::BegodeGotway,
                BEGODE_DATA_CHANNEL,
                NotificationByteLen::from_bytes(live_a.len()),
                ms(42),
                SemanticEventCount::from_events(2),
            ),
        ]
    );
    assert_eq!(telemetry_events(&output).len(), 1);
}

#[test]
fn begode_falcon_session_can_use_explicit_100v_pack_profile() {
    let live_a = live_begode_a_frame();
    let mut session = ReadOnlySession::<BegodeFalconModel>::with_decoder(
        BegodeNotificationDecoder::with_pack_voltage_profile(
            BegodePackVoltageProfile::Begode100VFullCharge,
        ),
    );
    let mut output = Vec::new();

    session.handle(
        SessionInput::LinkUp(LinkInfo {
            monotonic_ms: ms(1),
            max_write_len: Some(write_len(185)),
        }),
        &mut output,
    );
    session.handle(
        SessionInput::Notification {
            service: None,
            channel: BEGODE_DATA_CHANNEL,
            bytes: &live_a,
            monotonic_ms: ms(42),
        },
        &mut output,
    );

    let telemetry = telemetry_events(&output);
    assert_eq!(telemetry.len(), 1);
    assert_eq!(
        telemetry[0].voltage.map(|value| value.value.get()),
        Some(90_075)
    );
}

#[test]
fn begode_falcon_decoder_default_uses_explicit_target_voltage_profile() {
    let decoder = BegodeNotificationDecoder::default();

    assert_eq!(
        decoder.pack_voltage_profile(),
        begode_falcon_target_voltage_profile()
    );
}

#[test]
fn oversized_vesc_notification_emits_diagnostic_without_panicking() {
    let bytes = vec![0; VESC_MAX_FRAME_LEN + 1];

    let output = vesc_output_for_notification_chunks(&[bytes.as_slice()]);

    assert_eq!(
        diagnostic_error_events(&output),
        vec![cutout_core::DiagnosticError::from_parser_error(
            ParserError::MalformedFrame,
        )]
    );
}

#[test]
fn oversized_vesc_notification_resets_decoder_before_next_frame() {
    let prefix = [0x03, 0x03, 0xfa, 0x04];
    let oversized = vec![0; VESC_MAX_FRAME_LEN + 1];
    let values = vesc_selective_values_frame();

    let output = vesc_output_for_notification_chunks(&[&prefix, oversized.as_slice(), &values]);

    assert!(
        read_only_response_events(&output)
            .iter()
            .any(|response| matches!(response, ReadOnlyResponse::RawTelemetry(_))),
        "a valid VESC frame must decode after an oversized discarded frame"
    );
}

#[test]
fn generic_vesc_model_session_requests_subscription_on_link_up() {
    let mut session = ReadOnlySession::<VescGenericModel>::default();
    let mut output = Vec::new();

    session.handle(
        SessionInput::LinkUp(LinkInfo {
            monotonic_ms: ms(1),
            max_write_len: Some(write_len(185)),
        }),
        &mut output,
    );

    assert_eq!(
        output,
        vec![
            SessionOutput::Event(DeviceEvent::LinkUp(LinkInfo {
                monotonic_ms: ms(1),
                max_write_len: Some(write_len(185)),
            })),
            SessionOutput::Transport(TransportAction::Subscribe {
                channel: VESC_NOTIFY_CHANNEL,
            }),
        ]
    );
}

fn queued_application_query() -> (VescNotificationDecoder, cutout_core::ApplicationQueryWrite) {
    let mut decoder = VescNotificationDecoder::default();
    let mut output = Vec::new();
    decoder.on_read_command(CommandKind::RequestTelemetry, &mut output);
    let query = output
        .iter()
        .find_map(|output| match output {
            SessionOutput::Transport(TransportAction::Write { bytes, .. }) => {
                bytes.application_query()
            }
            _ => None,
        })
        .expect("one typed application query");
    (decoder, query)
}

#[test]
fn application_query_response_window_starts_at_final_native_fragment() {
    let (mut decoder, query) = queued_application_query();
    decoder.advance_application_query_deadlines(ms(3_000));
    assert_eq!(
        decoder.refloat_discovery.application(),
        VescApplicationDiscovery::Pending
    );
    assert!(decoder.application_query_is_current(query.id, ms(3_000)));
    assert!(decoder.record_application_query_transport(
        query.id,
        0,
        2,
        cutout_core::ApplicationQueryTransportStatus::Submitted,
        ms(3_000)
    ));
    decoder.advance_application_query_deadlines(ms(4_000));
    assert_eq!(
        decoder.refloat_discovery.application(),
        VescApplicationDiscovery::Pending
    );
    assert!(decoder.record_application_query_transport(
        query.id,
        1,
        2,
        cutout_core::ApplicationQueryTransportStatus::Submitted,
        ms(4_000)
    ));
    decoder.advance_application_query_deadlines(ms(5_999));
    assert_eq!(
        decoder.refloat_discovery.application(),
        VescApplicationDiscovery::Pending
    );
    decoder.advance_application_query_deadlines(ms(6_000));
    assert_eq!(
        decoder.refloat_discovery.application(),
        VescApplicationDiscovery::Absent
    );
}

#[test]
fn application_query_known_unsent_and_partial_expiry_never_become_absent() {
    for submitted in [false, true] {
        let (mut decoder, query) = queued_application_query();
        if submitted {
            assert!(decoder.record_application_query_transport(
                query.id,
                0,
                2,
                cutout_core::ApplicationQueryTransportStatus::Submitted,
                ms(1_000)
            ));
        }
        decoder.advance_application_query_deadlines(ms(5_000));
        assert_eq!(
            decoder.refloat_discovery.application(),
            VescApplicationDiscovery::Pending
        );
        assert_eq!(
            decoder.application_query_state(),
            if submitted {
                VescApplicationQueryState::PartialUncertain {
                    query_id: query.id.get(),
                }
            } else {
                VescApplicationQueryState::KnownUnsent {
                    query_id: query.id.get(),
                }
            }
        );
        assert!(!decoder.application_query_is_current(query.id, ms(5_000)));
    }
}

#[test]
fn application_query_rejection_retains_partial_submission_evidence() {
    for submitted in [false, true] {
        let (mut decoder, query) = queued_application_query();
        if submitted {
            decoder.record_application_query_transport(
                query.id,
                0,
                2,
                cutout_core::ApplicationQueryTransportStatus::Submitted,
                ms(1_000),
            );
        }
        decoder.record_application_query_transport(
            query.id,
            1,
            2,
            cutout_core::ApplicationQueryTransportStatus::Rejected,
            ms(1_001),
        );
        decoder.advance_application_query_deadlines(ms(20_000));
        assert_eq!(
            decoder.refloat_discovery.application(),
            VescApplicationDiscovery::Pending
        );
        assert_eq!(
            decoder.application_query_state(),
            if submitted {
                VescApplicationQueryState::PartialUncertain {
                    query_id: query.id.get(),
                }
            } else {
                VescApplicationQueryState::KnownUnsent {
                    query_id: query.id.get(),
                }
            }
        );
    }
}

#[test]
fn application_query_late_actual_submission_replaces_false_known_unsent_claim() {
    let (mut decoder, query) = queued_application_query();
    decoder.advance_application_query_deadlines(ms(5_000));
    assert_eq!(
        decoder.application_query_state(),
        VescApplicationQueryState::KnownUnsent {
            query_id: query.id.get()
        }
    );
    assert!(decoder.record_application_query_transport(
        query.id,
        0,
        1,
        cutout_core::ApplicationQueryTransportStatus::Submitted,
        ms(5_001)
    ));
    assert_eq!(
        decoder.application_query_state(),
        VescApplicationQueryState::PartialUncertain {
            query_id: query.id.get()
        }
    );
    assert!(!decoder.application_query_is_current(query.id, ms(5_001)));
    assert_eq!(decoder.application_query_deadline(), None);
    decoder.advance_application_query_deadlines(ms(20_000));
    assert_eq!(
        decoder.refloat_discovery.application(),
        VescApplicationDiscovery::Pending
    );
}

#[test]
fn application_query_partial_identity_replacement_does_not_automatically_retry() {
    let (mut decoder, query) = queued_application_query();
    decoder.record_application_query_transport(
        query.id,
        0,
        2,
        cutout_core::ApplicationQueryTransportStatus::Submitted,
        ms(1),
    );
    decoder.retire_application_query_for_identity_replacement();
    let mut output = Vec::new();
    decoder.on_tick(ms(100), &mut output);
    assert_eq!(
        decoder.application_query_state(),
        VescApplicationQueryState::PartialUncertain {
            query_id: query.id.get()
        }
    );
    assert!(!output.iter().any(|item| match item {
        SessionOutput::Transport(TransportAction::Write { bytes, .. }) =>
            bytes.application_query().is_some(),
        _ => false,
    }));
    decoder.reset();
    decoder.on_read_command(CommandKind::RequestTelemetry, &mut output);
    assert!(decoder.application_query_is_current(
        cutout_core::ApplicationQueryId::new(query.id.get() + 1),
        ms(1)
    ));
}

#[test]
fn application_query_submitted_or_expired_identity_replacement_requires_reconnect() {
    for expire_first in [false, true] {
        let (mut decoder, query) = queued_application_query();
        decoder.record_application_query_transport(
            query.id,
            0,
            1,
            cutout_core::ApplicationQueryTransportStatus::Submitted,
            ms(1),
        );
        decoder.observe_vesc_reply(
            &VescReadOnlyReply::FirmwareInfo {
                major: 7,
                minor: 0,
                build: crate::VescFirmwareBuildEvidence::default(),
            },
            ms(1),
        );
        assert_eq!(
            decoder.application_query_state(),
            VescApplicationQueryState::AwaitingResponse {
                query_id: query.id.get(),
                submitted_at_ms: 1,
                response_deadline_ms: 2_001,
            },
            "initial firmware evidence must not count as replacement"
        );
        if expire_first {
            decoder.advance_application_query_deadlines(ms(2_001));
            assert_eq!(
                decoder.refloat_discovery.application(),
                VescApplicationDiscovery::Absent
            );
        }
        decoder.observe_vesc_reply(
            &VescReadOnlyReply::FirmwareInfo {
                major: 7,
                minor: 1,
                build: crate::VescFirmwareBuildEvidence::default(),
            },
            ms(2_002),
        );
        assert_eq!(
            decoder.refloat_discovery.application(),
            VescApplicationDiscovery::Pending
        );
        assert_eq!(
            decoder.application_query_state(),
            VescApplicationQueryState::PartialUncertain {
                query_id: query.id.get()
            }
        );
        let mut output = Vec::new();
        decoder.on_tick(ms(3_000), &mut output);
        assert!(!output.iter().any(|item| match item {
            SessionOutput::Transport(TransportAction::Write { bytes, .. }) =>
                bytes.application_query().is_some(),
            _ => false,
        }));
        decoder.handle_notification(
            ProtocolFamily::Vesc,
            VESC_NOTIFY_CHANNEL,
            refloat_info_frame().as_slice(),
            ms(3_001),
            &mut output,
        );
        assert_eq!(
            decoder.refloat_discovery.application(),
            VescApplicationDiscovery::Refloat,
            "fresh validated passive evidence can identify Refloat in the current attempt"
        );
        assert_eq!(
            decoder.application_query_state(),
            VescApplicationQueryState::PartialUncertain {
                query_id: query.id.get()
            },
            "passive evidence must not reopen or complete the retired query"
        );
    }
}

#[test]
fn application_query_late_positive_preserves_submitted_timeout_as_a_separate_fact() {
    let (mut decoder, query) = queued_application_query();
    decoder.record_application_query_transport(
        query.id,
        0,
        1,
        cutout_core::ApplicationQueryTransportStatus::Submitted,
        ms(1),
    );
    decoder.advance_application_query_deadlines(ms(2_001));
    let timeout = VescApplicationQueryState::ResponseExpired {
        query_id: query.id.get(),
    };
    assert_eq!(decoder.application_query_state(), timeout);
    let mut output = Vec::new();
    decoder.handle_notification(
        ProtocolFamily::Vesc,
        VESC_NOTIFY_CHANNEL,
        refloat_info_frame().as_slice(),
        ms(2_002),
        &mut output,
    );
    assert_eq!(
        decoder.refloat_discovery.application(),
        VescApplicationDiscovery::Refloat
    );
    assert_eq!(decoder.application_query_state(), timeout);
    assert_eq!(decoder.application_query_deadline(), None);
}

#[test]
fn float_info_v1_resolves_float_and_polls_alldata_not_refloat_masked() {
    let (mut decoder, _query) = queued_application_query();
    let float_v1 = custom_app_frame(&[REFLOAT_PACKAGE_INTERFACE_ID, 0, 20, 1, 2]);
    let mut output = Vec::new();
    decoder.handle_notification(
        ProtocolFamily::Vesc,
        VESC_NOTIFY_CHANNEL,
        float_v1.as_slice(),
        ms(10),
        &mut output,
    );
    assert_eq!(
        decoder.refloat_discovery.application(),
        VescApplicationDiscovery::Float
    );

    output.clear();
    decoder.now_ms = 1_000;
    decoder.poll_if_due(&mut output);
    let mut expected_alldata = ArrayVec::<u8, VESC_MAX_FRAME_LEN>::new();
    crate::encode_refloat_request(RefloatReadOnlyRequest::AllData, &mut expected_alldata)
        .expect("encode alldata");
    assert!(output.iter().any(|item| match item {
        SessionOutput::Transport(TransportAction::Write { bytes, .. }) => {
            bytes.as_slice() == expected_alldata.as_slice()
        }
        _ => false,
    }));
    let mut masked = ArrayVec::<u8, VESC_MAX_FRAME_LEN>::new();
    crate::encode_refloat_request(RefloatReadOnlyRequest::RealtimeDataMasked, &mut masked)
        .expect("encode masked");
    assert!(output.iter().all(|item| match item {
        SessionOutput::Transport(TransportAction::Write { bytes, .. }) => {
            bytes.as_slice() != masked.as_slice()
        }
        _ => true,
    }));

    // Refloat v1.0.x reports led_type=3 for external LEDs and stays Refloat.
    let (mut refloat_decoder, _query) = queued_application_query();
    let refloat_v1 = custom_app_frame(&[REFLOAT_PACKAGE_INTERFACE_ID, 0, 10, 1, 3]);
    let mut refloat_out = Vec::new();
    refloat_decoder.handle_notification(
        ProtocolFamily::Vesc,
        VESC_NOTIFY_CHANNEL,
        refloat_v1.as_slice(),
        ms(10),
        &mut refloat_out,
    );
    assert_eq!(
        refloat_decoder.refloat_discovery.application(),
        VescApplicationDiscovery::Refloat
    );
}

#[test]
fn application_query_duplicate_receipt_cannot_extend_response_deadline() {
    let (mut decoder, query) = queued_application_query();
    assert!(decoder.record_application_query_transport(
        query.id,
        0,
        1,
        cutout_core::ApplicationQueryTransportStatus::Submitted,
        ms(3_000)
    ));
    assert!(!decoder.record_application_query_transport(
        query.id,
        0,
        1,
        cutout_core::ApplicationQueryTransportStatus::Submitted,
        ms(4_000)
    ));
    decoder.advance_application_query_deadlines(ms(5_000));
    assert_eq!(
        decoder.refloat_discovery.application(),
        VescApplicationDiscovery::Absent
    );
}

#[test]
fn application_query_retired_identity_rejects_old_write_and_receipts() {
    let (mut decoder, old) = queued_application_query();
    decoder.reset();
    let mut output = Vec::new();
    decoder.on_read_command(CommandKind::RequestTelemetry, &mut output);
    let current = output
        .iter()
        .find_map(|output| match output {
            SessionOutput::Transport(TransportAction::Write { bytes, .. }) => {
                bytes.application_query()
            }
            _ => None,
        })
        .expect("new query after replacement");
    assert_ne!(current.id, old.id);
    assert!(!decoder.application_query_is_current(old.id, ms(1)));
    assert!(!decoder.record_application_query_transport(
        old.id,
        0,
        1,
        cutout_core::ApplicationQueryTransportStatus::Submitted,
        ms(1)
    ));
    assert!(decoder.application_query_is_current(current.id, ms(1)));
}

fn acknowledge_application_query(
    session: &mut ReadOnlySession<VescGenericModel>,
    output: &[SessionOutput],
    at: u64,
) {
    let query = output
        .iter()
        .find_map(|item| match item {
            SessionOutput::Transport(TransportAction::Write { bytes, .. }) => {
                bytes.application_query()
            }
            _ => None,
        })
        .expect("application query was emitted");
    assert!(session.record_application_query_transport(
        query.id,
        0,
        1,
        cutout_core::ApplicationQueryTransportStatus::Submitted,
        ms(at)
    ));
}

#[test]
fn generic_vesc_bounds_refloat_discovery_and_then_polls_only_standard_values() {
    let mut session = ReadOnlySession::<VescGenericModel>::default();
    let mut output = Vec::new();
    session.handle(
        SessionInput::LinkUp(LinkInfo {
            monotonic_ms: ms(0),
            max_write_len: None,
        }),
        &mut output,
    );
    output.clear();
    session.handle(
        SessionInput::Command(DeviceCommand::RequestTelemetry),
        &mut output,
    );
    assert_eq!(
        output.len(),
        2,
        "one bounded Refloat discovery query and standard values"
    );
    acknowledge_application_query(&mut session, &output, 0);
    for at in [100, 1_000, 2_000, 2_100] {
        output.clear();
        session.handle(
            SessionInput::Tick {
                monotonic_ms: ms(at),
            },
            &mut output,
        );
        let mut expected = Vec::new();
        if at == 2_100 {
            expected.push(SessionOutput::Transport(TransportAction::Write {
                channel: VESC_WRITE_CHANNEL,
                bytes: WritePayload::try_from_slice(&[2, 1, 14, 225, 206, 3])
                    .expect("VESC motor config request fits"),
                mode: WriteMode::WithoutResponse,
            }));
        }
        expected.extend([
            SessionOutput::Transport(TransportAction::Write {
                channel: VESC_WRITE_CHANNEL,
                bytes: WritePayload::try_from_slice(&[2, 1, 4, 64, 132, 3])
                    .expect("standard values frame"),
                mode: WriteMode::WithoutResponse,
            }),
            SessionOutput::Event(DeviceEvent::Tick {
                monotonic_ms: ms(at),
            }),
        ]);
        assert_eq!(
            output, expected,
            "no repeated custom-app or implicit config traffic at {at}"
        );
    }
    assert_eq!(
        session.application_discovery(),
        VescApplicationDiscovery::Absent
    );
}

#[test]
fn generic_vesc_session_starts_bounded_application_discovery_with_standard_values() {
    let mut session = ReadOnlySession::<VescGenericModel>::default();
    let mut output = Vec::new();
    session.handle(
        SessionInput::LinkUp(LinkInfo {
            monotonic_ms: ms(0),
            max_write_len: None,
        }),
        &mut output,
    );
    output.clear();

    session.handle(
        SessionInput::Command(DeviceCommand::RequestTelemetry),
        &mut output,
    );

    let mut expected_query = WritePayload::try_from_slice(&[2, 5, 36, 101, 0, 2, 0, 2, 71, 3])
        .expect("Refloat info request fits");
    expected_query.set_application_query(cutout_core::ApplicationQueryWrite {
        id: cutout_core::ApplicationQueryId::new(1),
        submit_before: ms(5_000),
    });
    assert_eq!(
        output,
        vec![
            SessionOutput::Transport(TransportAction::Write {
                channel: VESC_WRITE_CHANNEL,
                bytes: expected_query,
                mode: WriteMode::WithoutResponse,
            }),
            SessionOutput::Transport(TransportAction::Write {
                channel: VESC_WRITE_CHANNEL,
                bytes: WritePayload::try_from_slice(&[2, 1, 4, 64, 132, 3])
                    .expect("VESC values request fits"),
                mode: WriteMode::WithoutResponse,
            }),
        ]
    );
}

#[test]
fn generic_vesc_session_writes_stats_request_for_diagnostics() {
    let mut session = ReadOnlySession::<VescGenericModel>::default();
    let mut output = Vec::new();
    session.handle(
        SessionInput::LinkUp(LinkInfo {
            monotonic_ms: ms(0),
            max_write_len: None,
        }),
        &mut output,
    );
    output.clear();

    session.handle(
        SessionInput::Command(DeviceCommand::RequestDiagnostics),
        &mut output,
    );

    assert_eq!(
        output,
        vec![SessionOutput::Transport(TransportAction::Write {
            channel: VESC_WRITE_CHANNEL,
            bytes: WritePayload::try_from_slice(&[2, 3, 128, 4, 21, 181, 10, 3])
                .expect("VESC stats request fits"),
            mode: WriteMode::WithoutResponse,
        })]
    );
}

#[test]
fn generic_vesc_session_rejects_actuation_without_writes() {
    let mut session = ReadOnlySession::<VescGenericModel>::default();
    let mut output = Vec::new();

    session.handle(
        SessionInput::Command(DeviceCommand::SetRawMotorCurrent {
            current: cutout_core::PhaseCurrent::from_milliamps(1),
        }),
        &mut output,
    );

    assert_eq!(output.len(), 0);
}

#[test]
fn generic_vesc_session_emits_values_telemetry_and_preserves_raw_readback() {
    let output = vesc_output_for_notification_chunks(&[&vesc_selective_values_frame()]);

    let telemetry = telemetry_events(&output);
    let delta = telemetry.last().expect("VESC values telemetry");
    assert_eq!(delta.at_ms, ms(42));
    assert_eq!(
        delta.voltage,
        Some(Measured::reported(Voltage::from_millivolts(37_500),))
    );
    assert_eq!(
        delta.battery_current,
        Some(Measured::reported(
            cutout_core::BatteryCurrent::current_out(40)
        ))
    );
    assert_eq!(delta.motor_current, None);
    assert_eq!(delta.controller_temperature, None);
    assert_eq!(
        delta.motor_temperature,
        Some(Measured::reported(Temperature::from_millicelsius(0)))
    );
    assert_eq!(delta.speed, None);

    let responses = read_only_response_events(&output);
    let ReadOnlyResponse::RawTelemetry(raw) = responses.last().expect("VESC values raw telemetry")
    else {
        panic!("expected raw telemetry response");
    };
    assert_eq!(
        raw.fields[0],
        RawFieldValue::new(VESC_RAW_ERPM_FIELD_ID, 989)
    );
    assert_eq!(
        raw.fields[1],
        RawFieldValue::new(VESC_RAW_TACHOMETER_FIELD_ID, -21_973)
    );
    assert_eq!(
        raw.fields[2],
        RawFieldValue::new(VESC_RAW_CONTROLLER_ID_FIELD_ID, 20)
    );
    assert_eq!(
        raw.fields[3],
        RawFieldValue::new(VESC_RAW_CURRENT_FAULT_CODE_FIELD_ID, 0)
    );
    assert_eq!(raw.fields.len(), 4);
    assert_eq!(raw.float_fields.len(), 0);
}

#[test]
fn generic_vesc_fragmented_values_preserves_read_only_responses() {
    assert_vesc_fragmented_read_only_responses_match(&vesc_selective_values_frame());
}

#[test]
fn generic_vesc_session_decodes_live_full_values_ble_uart_fragments() {
    let output = vesc_output_for_notification_chunks(&live_vesc_values_ble_uart_chunks());

    let telemetry = telemetry_events(&output);
    let delta = telemetry.last().expect("VESC live values telemetry");
    assert_eq!(
        delta.voltage,
        Some(Measured::reported(Voltage::from_millivolts(61_900),))
    );
    // The captured full Values packet reports zero input current; a measured
    // zero is distinct from a selective packet that omits the field.
    assert_eq!(
        delta.battery_current,
        Some(Measured::reported(cutout_core::BatteryCurrent::Zero))
    );
    assert_eq!(
        delta.motor_current,
        Some(Measured::reported(
            cutout_core::PhaseCurrent::from_milliamps(0)
        ))
    );
    assert_eq!(
        delta.controller_temperature,
        Some(Measured::reported(Temperature::from_millicelsius(26_700)))
    );
    assert_eq!(
        delta.motor_temperature,
        Some(Measured::reported(Temperature::from_millicelsius(23_400)))
    );
    assert_eq!(
        delta.pwm,
        cutout_core::TelemetryFieldUpdate::Set(Measured::reported(
            cutout_core::DutyCycle::from_permille(0)
        ))
    );

    let responses = read_only_response_events(&output);
    let ReadOnlyResponse::RawTelemetry(raw) =
        responses.last().expect("VESC live values raw telemetry")
    else {
        panic!("expected raw telemetry response");
    };
    assert_eq!(raw.fields[0], RawFieldValue::new(VESC_RAW_ERPM_FIELD_ID, 0));
    assert_eq!(
        raw.fields[1],
        RawFieldValue::new(VESC_RAW_TACHOMETER_FIELD_ID, -2)
    );
    assert_eq!(raw.float_fields.len(), 0);
    assert_eq!(
        raw.fields[2],
        RawFieldValue::new(VESC_RAW_CONTROLLER_ID_FIELD_ID, 23)
    );
    assert_eq!(
        raw.fields[3],
        RawFieldValue::new(VESC_RAW_CURRENT_FAULT_CODE_FIELD_ID, 0)
    );
}

#[test]
fn generic_vesc_session_decodes_refloat_realtime_custom_app_frames() {
    let output = vesc_output_for_notification_chunks(&[
        refloat_realtime_ids_frame().as_slice(),
        refloat_realtime_data_frame().as_slice(),
    ]);

    let telemetry = telemetry_events(&output);
    let delta = telemetry.last().expect("Refloat realtime telemetry");
    assert_eq!(
        delta.speed,
        Some(Measured::reported(
            cutout_core::Speed::from_millimetres_per_second(278)
        ))
    );
    assert_eq!(
        delta.pitch,
        Some(Measured::reported(cutout_core::Angle::from_millidegrees(
            -2_000
        )))
    );
    assert_eq!(
        delta.battery_current, None,
        "default VESC sessions must not claim battery current without explicit profile evidence"
    );
    assert_eq!(
        vesc_request_count(&output),
        0,
        "notifications must not spawn unpaced polling loops"
    );
}

#[test]
fn generic_vesc_session_preserves_refloat_realtime_and_all_data_fault_bytes() {
    for fault_code in [0, 0x2a] {
        let realtime = refloat_realtime_data_frame_with_fault_code(fault_code);
        let realtime_output = vesc_output_for_notification_chunks(&[
            refloat_realtime_ids_frame().as_slice(),
            realtime.as_slice(),
        ]);
        let realtime_delta = telemetry_events(&realtime_output)
            .into_iter()
            .find(|delta| delta.refloat_fault_code != cutout_core::TelemetryFieldUpdate::Unchanged)
            .expect("Refloat realtime fault delta");
        assert_eq!(
            realtime_delta.refloat_fault_code,
            cutout_core::TelemetryFieldUpdate::Set(fault_code)
        );
    }

    let all_data = refloat_all_data_fault_frame(0x35);
    let all_data_output = vesc_output_for_notification_chunks(&[all_data.as_slice()]);
    let all_data_delta = telemetry_events(&all_data_output)
        .into_iter()
        .find(|delta| delta.refloat_fault_code != cutout_core::TelemetryFieldUpdate::Unchanged)
        .expect("Refloat all-data fault delta");
    assert_eq!(
        all_data_delta.refloat_fault_code,
        cutout_core::TelemetryFieldUpdate::Set(0x35)
    );
}

#[test]
fn generic_vesc_session_clears_warning_sources_when_controller_changes_in_place() {
    let original = vesc_identity_fault_frame(1, Some(0x2a));
    let replacement = vesc_identity_fault_frame(2, None);
    let output = vesc_output_for_notification_chunks(&[&original, &replacement]);
    let mut snapshot = cutout_core::TelemetrySnapshot::default();
    for delta in telemetry_events(&output) {
        snapshot.apply_delta(delta);
    }

    assert_eq!(snapshot.vesc_fault_state(), None);
    assert_eq!(
        snapshot.refloat_warning_source(),
        Some(cutout_core::RideWarning::None)
    );
    assert_eq!(snapshot.refloat_fault_code(), None);
    assert_eq!(
        snapshot.ride_stop_reason,
        Some(cutout_core::RideStopReason::None)
    );
    assert!(matches!(
        snapshot.ride_warning,
        None | Some(cutout_core::RideWarning::None)
    ));
}

#[test]
fn generic_vesc_session_keeps_new_controller_fault_across_firmware_and_id_orderings() {
    let old_firmware = vesc_firmware_info_frame(6, 1);
    let new_firmware = vesc_firmware_info_frame(6, 2);
    let old_controller = vesc_identity_fault_frame(1, None);
    let new_controller = vesc_identity_fault_frame(2, None);
    let fault = vesc_fault_frame(0x2a);

    let id_first = vesc_output_for_notification_chunks(&[
        old_firmware.as_slice(),
        old_controller.as_slice(),
        new_controller.as_slice(),
        fault.as_slice(),
        new_firmware.as_slice(),
    ]);
    let firmware_first = vesc_output_for_notification_chunks(&[
        old_firmware.as_slice(),
        old_controller.as_slice(),
        new_firmware.as_slice(),
        fault.as_slice(),
        new_controller.as_slice(),
    ]);

    for output in [id_first, firmware_first] {
        let mut snapshot = cutout_core::TelemetrySnapshot::default();
        for delta in telemetry_events(&output) {
            snapshot.apply_delta(delta);
        }
        assert_eq!(
            snapshot.vesc_fault_state(),
            Some(cutout_core::VescControllerFaultState {
                raw_code: 0x2a,
                warning: Some(cutout_core::RideWarning::Unknown),
            })
        );
        assert_eq!(
            snapshot.ride_warning,
            Some(cutout_core::RideWarning::Unknown)
        );
    }
}

#[test]
fn generic_vesc_session_compares_reported_firmware_build_identity_without_omission_clears() {
    let original = vesc_full_firmware_info_frame(7, 1, 2, "abc123", "userhash");
    let same = vesc_full_firmware_info_frame(7, 1, 2, "abc123", "userhash");
    let changed_test = vesc_full_firmware_info_frame(7, 1, 3, "abc123", "userhash");
    let released_test = vesc_full_firmware_info_frame(7, 1, 0, "abc123", "userhash");
    let changed_hash = vesc_full_firmware_info_frame(7, 1, 2, "def456", "userhash");
    let changed_user_hash = vesc_full_firmware_info_frame(7, 1, 2, "abc123", "otheruser");
    let omitted_build_fields = vesc_firmware_info_frame(7, 1);
    let explicitly_empty_hashes = vesc_full_firmware_info_frame(7, 1, 2, "", "");
    let explicit_empty_to_nonempty_conflict = vesc_full_firmware_info_frame(7, 1, 2, "abc123", "");
    let fault = vesc_fault_frame(0x2a);

    let same_signature = vesc_output_for_notification_chunks(&[
        original.as_slice(),
        fault.as_slice(),
        same.as_slice(),
    ]);
    let omitted_fields = vesc_output_for_notification_chunks(&[
        original.as_slice(),
        fault.as_slice(),
        omitted_build_fields.as_slice(),
    ]);
    let empty_then_omitted = vesc_output_for_notification_chunks(&[
        explicitly_empty_hashes.as_slice(),
        fault.as_slice(),
        omitted_build_fields.as_slice(),
    ]);
    for output in [same_signature, omitted_fields, empty_then_omitted] {
        let mut snapshot = cutout_core::TelemetrySnapshot::default();
        for delta in telemetry_events(&output) {
            snapshot.apply_delta(delta);
        }
        assert_eq!(
            snapshot.vesc_fault_state().map(|state| state.raw_code),
            Some(0x2a),
            "same, empty, or omitted build evidence must retain current warning evidence"
        );
    }

    for replacement in [changed_test, released_test, changed_hash, changed_user_hash] {
        let output = vesc_output_for_notification_chunks(&[
            original.as_slice(),
            fault.as_slice(),
            replacement.as_slice(),
        ]);
        let mut snapshot = cutout_core::TelemetrySnapshot::default();
        for delta in telemetry_events(&output) {
            snapshot.apply_delta(delta);
        }
        assert_eq!(
            snapshot.vesc_fault_state(),
            None,
            "a changed reported build signature replaces the controller identity"
        );
    }

    let empty_to_nonempty = vesc_output_for_notification_chunks(&[
        explicitly_empty_hashes.as_slice(),
        fault.as_slice(),
        omitted_build_fields.as_slice(),
        explicit_empty_to_nonempty_conflict.as_slice(),
    ]);
    let mut snapshot = cutout_core::TelemetrySnapshot::default();
    for delta in telemetry_events(&empty_to_nonempty) {
        snapshot.apply_delta(delta);
    }
    assert_eq!(
        snapshot.vesc_fault_state(),
        None,
        "an explicitly empty reported hash conflicts with a later non-empty hash"
    );
}

#[test]
fn generic_vesc_session_merges_version_and_build_evidence_without_losing_later_conflicts() {
    let version_only = vesc_firmware_info_frame(7, 1);
    let build = vesc_full_firmware_info_frame(7, 1, 2, "abc123", "userhash");
    let conflicting_build = vesc_full_firmware_info_frame(7, 1, 2, "abc123", "otheruser");
    let fault = vesc_fault_frame(0x2a);
    let output = vesc_output_for_notification_chunks(&[
        version_only.as_slice(),
        build.as_slice(),
        fault.as_slice(),
        version_only.as_slice(),
        conflicting_build.as_slice(),
    ]);

    let mut snapshot = cutout_core::TelemetrySnapshot::default();
    for delta in telemetry_events(&output) {
        snapshot.apply_delta(delta);
    }
    assert_eq!(
        snapshot.vesc_fault_state(),
        None,
        "version-only replies must not erase reported hashes before a later build conflict"
    );
}

#[test]
fn generic_vesc_firmware_version_keeps_unreported_patch_unknown() {
    let output = vesc_output_for_notification_chunks(&[vesc_firmware_info_frame(7, 1).as_slice()]);
    let responses = read_only_response_events(&output);
    let ReadOnlyResponse::Firmware(firmware) = responses[0] else {
        panic!("expected firmware response");
    };
    assert_eq!(firmware.firmware_patch, None);
}

#[test]
fn generic_vesc_session_clears_refloat_evidence_when_application_changes_in_place() {
    let replacement_info = refloat_info_frame_with_version(1, 4, 0);
    let fault = refloat_realtime_data_frame_with_fault_code(0x2a);
    let output = vesc_output_for_notification_chunks(&[
        refloat_info_frame().as_slice(),
        refloat_realtime_ids_frame().as_slice(),
        fault.as_slice(),
        replacement_info.as_slice(),
    ]);
    let mut snapshot = cutout_core::TelemetrySnapshot::default();
    for delta in telemetry_events(&output) {
        snapshot.apply_delta(delta);
    }

    assert_eq!(
        snapshot.refloat_warning_source(),
        Some(cutout_core::RideWarning::None)
    );
    assert_eq!(snapshot.refloat_fault_code(), None);
    assert_eq!(
        snapshot.ride_stop_reason,
        Some(cutout_core::RideStopReason::None)
    );
    assert!(matches!(
        snapshot.ride_warning,
        None | Some(cutout_core::RideWarning::None)
    ));
}

#[test]
fn generic_vesc_session_invalidates_refloat_descriptors_on_package_replacement() {
    let replacement_info = refloat_info_frame_with_version(1, 4, 0);
    let old_fault = refloat_realtime_data_frame_with_fault_code(0x2a);
    let new_ids =
        refloat_realtime_ids_frame_with_fields(&["motor.speed", "imu.pitch", "motor.current"]);
    let stale_fault =
        refloat_realtime_data_frame_with_fields_and_fault_code(&[0x3c00, 0xc000, 0x4000], 0x56);
    let new_fault =
        refloat_realtime_data_frame_with_fields_and_fault_code(&[0x3c00, 0xc000, 0x4000], 0x35);
    let mut session = ReadOnlySession::<VescGenericModel>::default();
    let mut output = Vec::new();
    session.handle(
        SessionInput::LinkUp(LinkInfo {
            monotonic_ms: ms(1),
            max_write_len: Some(write_len(185)),
        }),
        &mut output,
    );
    ingest_vesc_notification_chunks(
        &mut session,
        &mut output,
        &[
            refloat_info_frame().as_slice(),
            refloat_realtime_ids_frame().as_slice(),
            old_fault.as_slice(),
            replacement_info.as_slice(),
            stale_fault.as_slice(),
        ],
        42,
    );

    let mut snapshot = cutout_core::TelemetrySnapshot::default();
    for delta in telemetry_events(&output) {
        snapshot.apply_delta(delta);
    }
    assert_eq!(
        snapshot.refloat_fault_code(),
        None,
        "the changed-layout frame before new field ids must not decode using stale descriptors"
    );

    let output_start = output.len();
    ingest_vesc_notification_chunks(
        &mut session,
        &mut output,
        &[new_ids.as_slice(), new_fault.as_slice()],
        90,
    );
    for delta in telemetry_events(output.get(output_start..).expect("output slice exists")) {
        snapshot.apply_delta(delta);
    }
    assert_eq!(snapshot.refloat_fault_code(), Some(0x35));
    assert_eq!(
        snapshot.refloat_warning_source(),
        Some(cutout_core::RideWarning::Wheelslip)
    );
}

#[test]
fn generic_vesc_session_ignores_refloat_info_echo_flag_changes() {
    let fault = refloat_realtime_data_frame_with_fault_code(0x2a);
    let output = vesc_output_for_notification_chunks(&[
        refloat_info_frame().as_slice(),
        refloat_realtime_ids_frame().as_slice(),
        fault.as_slice(),
        refloat_info_frame_with_identity("Refloat", 1, 1, 3, 0).as_slice(),
    ]);

    let mut snapshot = cutout_core::TelemetrySnapshot::default();
    for delta in telemetry_events(&output) {
        snapshot.apply_delta(delta);
    }
    assert_eq!(snapshot.refloat_fault_code(), Some(0x2a));
    assert_ne!(
        snapshot.refloat_warning_source(),
        Some(cutout_core::RideWarning::None),
        "same-identity INFO must not emit a clear delta"
    );
}

#[test]
fn generic_vesc_session_retires_provisional_refloat_evidence_when_app_is_incompatible() {
    let fault = refloat_realtime_data_frame_with_fault_code(0x2a);
    let incompatible_info = refloat_info_frame_with_identity("Other", 0, 1, 0, 0);
    let output = vesc_output_for_notification_chunks(&[
        refloat_realtime_ids_frame().as_slice(),
        fault.as_slice(),
        incompatible_info.as_slice(),
    ]);

    let mut snapshot = cutout_core::TelemetrySnapshot::default();
    for delta in telemetry_events(&output) {
        snapshot.apply_delta(delta);
    }
    assert_eq!(snapshot.refloat_fault_code(), None);
    assert_eq!(
        snapshot.refloat_warning_source(),
        Some(cutout_core::RideWarning::None)
    );
    assert_eq!(
        snapshot.ride_stop_reason,
        Some(cutout_core::RideStopReason::None)
    );
}

#[test]
fn generic_vesc_session_suppresses_delayed_refloat_replies_after_incompatible_info() {
    let initial_fault = refloat_realtime_data_frame_with_fault_code(0x2a);
    let delayed_realtime_fault = refloat_realtime_data_frame_with_fault_code(0x46);
    let delayed_masked_fault = refloat_masked_fault_state_frame();
    let delayed_all_data_fault = refloat_all_data_fault_frame(0x45);
    let other_info = refloat_info_frame_with_identity("Other", 0, 1, 0, 0);
    let output = vesc_output_for_notification_chunks(&[
        refloat_info_frame().as_slice(),
        refloat_realtime_ids_frame().as_slice(),
        initial_fault.as_slice(),
        other_info.as_slice(),
        refloat_realtime_ids_frame().as_slice(),
        delayed_realtime_fault.as_slice(),
        delayed_masked_fault.as_slice(),
        delayed_all_data_fault.as_slice(),
        other_info.as_slice(),
    ]);

    let ingest_outcomes = notification_ingest_outcomes(&output);
    let expected_event_counts = [0, 0, 1, 1, 0, 0, 0, 0, 0];
    assert_eq!(ingest_outcomes.len(), expected_event_counts.len());
    for (outcome, expected_count) in ingest_outcomes.iter().zip(expected_event_counts) {
        assert!(matches!(
            outcome,
            NotificationIngestOutcome::SemanticEvents { event_count, .. }
                if *event_count == SemanticEventCount::from_events(expected_count)
        ));
    }

    let mut snapshot = cutout_core::TelemetrySnapshot::default();
    for delta in telemetry_events(&output) {
        snapshot.apply_delta(delta);
    }
    assert_eq!(
        snapshot.refloat_warning_source(),
        Some(cutout_core::RideWarning::None)
    );
    assert_eq!(snapshot.refloat_fault_code(), None);
    assert_eq!(
        snapshot.ride_stop_reason,
        Some(cutout_core::RideStopReason::None)
    );
}

#[test]
fn generic_vesc_session_retires_provisional_fault_after_oversized_reset() {
    let provisional_fault = refloat_all_data_fault_frame(0x35);
    let oversized = vec![0; MAX_VESC_NOTIFICATION_BATCH_BYTES + 1];
    let incompatible_info = refloat_info_frame_with_identity("Other", 0, 1, 0, 0);
    let output = vesc_output_for_notification_chunks(&[
        provisional_fault.as_slice(),
        oversized.as_slice(),
        incompatible_info.as_slice(),
    ]);

    let mut snapshot = cutout_core::TelemetrySnapshot::default();
    for delta in telemetry_events(&output) {
        snapshot.apply_delta(delta);
    }
    assert_eq!(snapshot.refloat_fault_code(), None);
    assert_eq!(
        snapshot.refloat_warning_source(),
        Some(cutout_core::RideWarning::None)
    );
    assert_eq!(
        snapshot.ride_stop_reason,
        Some(cutout_core::RideStopReason::None)
    );
    assert!(matches!(
        snapshot.ride_warning,
        None | Some(cutout_core::RideWarning::None)
    ));
}

#[test]
fn generic_vesc_session_reenables_refloat_telemetry_after_compatible_info() {
    let other_info = refloat_info_frame_with_identity("Other", 0, 1, 0, 0);
    let replacement_info = refloat_info_frame_with_version(1, 4, 0);
    let delayed_fault = refloat_all_data_fault_frame(0x45);
    let compatible_fault = refloat_all_data_fault_frame(0x49);
    let output = vesc_output_for_notification_chunks(&[
        refloat_info_frame().as_slice(),
        other_info.as_slice(),
        delayed_fault.as_slice(),
        replacement_info.as_slice(),
        compatible_fault.as_slice(),
    ]);

    let mut snapshot = cutout_core::TelemetrySnapshot::default();
    for delta in telemetry_events(&output) {
        snapshot.apply_delta(delta);
    }
    assert_eq!(snapshot.refloat_fault_code(), Some(0x49));
    assert_eq!(
        snapshot.refloat_warning_source(),
        Some(cutout_core::RideWarning::Error)
    );
}

#[test]
fn generic_vesc_session_preserves_info_identity_across_oversized_reset() {
    let oversized = vec![0; MAX_VESC_NOTIFICATION_BATCH_BYTES + 1];
    let replacement_info = refloat_info_frame_with_version(1, 4, 0);
    let stale_layout_fault =
        refloat_realtime_data_frame_with_fields_and_fault_code(&[0x3c00, 0xc000, 0x4000], 0x56);
    let new_ids =
        refloat_realtime_ids_frame_with_fields(&["motor.speed", "imu.pitch", "motor.current"]);
    let new_fault =
        refloat_realtime_data_frame_with_fields_and_fault_code(&[0x3c00, 0xc000, 0x4000], 0x35);
    let mut session = ReadOnlySession::<VescGenericModel>::default();
    let mut output = Vec::new();
    session.handle(
        SessionInput::LinkUp(LinkInfo {
            monotonic_ms: ms(1),
            max_write_len: Some(write_len(185)),
        }),
        &mut output,
    );
    ingest_vesc_notification_chunks(
        &mut session,
        &mut output,
        &[refloat_info_frame().as_slice()],
        10,
    );
    ingest_vesc_notification_chunks(&mut session, &mut output, &[oversized.as_slice()], 20);
    ingest_vesc_notification_chunks(
        &mut session,
        &mut output,
        &[
            refloat_realtime_ids_frame().as_slice(),
            replacement_info.as_slice(),
            stale_layout_fault.as_slice(),
        ],
        30,
    );

    let mut snapshot = cutout_core::TelemetrySnapshot::default();
    for delta in telemetry_events(&output) {
        snapshot.apply_delta(delta);
    }
    assert_eq!(
        snapshot.refloat_fault_code(),
        None,
        "the pre-reset INFO identity must invalidate old-layout descriptors after replacement"
    );

    let output_start = output.len();
    ingest_vesc_notification_chunks(
        &mut session,
        &mut output,
        &[new_ids.as_slice(), new_fault.as_slice()],
        50,
    );
    for delta in telemetry_events(output.get(output_start..).expect("output slice exists")) {
        snapshot.apply_delta(delta);
    }
    assert_eq!(snapshot.refloat_fault_code(), Some(0x35));
}

#[test]
fn generic_vesc_session_recovers_mixed_noise_and_frames() {
    let vesc = vesc_selective_values_frame();
    let refloat_ids = refloat_realtime_ids_frame();
    let refloat_data = refloat_realtime_data_frame();
    let mut mixed = vec![0xa5, 0x5a, 0x00];
    mixed.extend_from_slice(&vesc);
    mixed.extend_from_slice(&refloat_ids);
    mixed.extend_from_slice(&refloat_data);

    let output = vesc_output_for_notification_chunks(&[mixed.as_slice()]);

    assert!(
        read_only_response_events(&output)
            .iter()
            .any(|response| matches!(response, ReadOnlyResponse::RawTelemetry(_))),
        "the VESC frame survives noise and a coalesced Refloat frame"
    );
    assert!(
        telemetry_events(&output)
            .iter()
            .any(|delta| delta.speed.is_some()),
        "the Refloat stream remains usable after the mixed frame"
    );
}

#[test]
fn generic_vesc_session_reports_corrupt_frame_before_following_valid_frame() {
    let valid = vesc_selective_values_frame();
    let mut corrupt = valid;
    let checksum_index = corrupt.len() - 2;
    corrupt[checksum_index] ^= 0xff;

    let mut trailing = corrupt[3..].to_vec();
    trailing.extend_from_slice(&valid);
    let output = vesc_output_for_notification_chunks(&[&corrupt[..3], &trailing]);

    assert!(
        read_only_response_events(&output)
            .iter()
            .any(|response| matches!(response, ReadOnlyResponse::RawTelemetry(_))),
        "the valid reply after a corrupt frame must still reach telemetry"
    );
    assert_eq!(
        output
            .iter()
            .filter(|item| matches!(item, SessionOutput::Event(DeviceEvent::DiagnosticError(_))))
            .count(),
        1,
        "the corrupt frame must remain visible alongside the valid reply"
    );
}

#[test]
fn generic_vesc_session_reports_corrupt_refloat_frame_and_keeps_following_telemetry() {
    let ids = refloat_realtime_ids_frame();
    let valid = refloat_realtime_data_frame();
    let mut corrupt = valid.clone();
    let checksum_index = corrupt.len() - 2;
    corrupt[checksum_index] ^= 0xff;

    let mut trailing = corrupt[3..].to_vec();
    trailing.extend_from_slice(&valid);
    let output = vesc_output_for_notification_chunks(&[ids.as_slice(), &corrupt[..3], &trailing]);

    assert!(
        telemetry_events(&output)
            .iter()
            .any(|delta| delta.speed.is_some()),
        "valid Refloat telemetry after a corrupt frame must still be emitted"
    );
    assert_eq!(
        diagnostic_error_events(&output).len(),
        1,
        "the corrupt Refloat frame must remain visible alongside telemetry"
    );
}

#[test]
fn generic_vesc_session_bounds_coalesced_notification_dispatch() {
    let frame = vesc_selective_values_frame();
    let max_batch_bytes = VESC_MAX_FRAME_LEN * 16;
    let frame_count = max_batch_bytes / frame.len() + 1;
    let mut notification = Vec::with_capacity(frame_count * frame.len());
    for _ in 0..frame_count {
        notification.extend_from_slice(&frame);
    }

    let output = vesc_output_for_notification_chunks(&[&notification]);

    assert_eq!(
        diagnostic_error_events(&output).len(),
        1,
        "an oversized coalesced callback must be rejected with one bounded diagnostic"
    );
}

#[test]
fn generic_vesc_session_drains_large_bounded_coalesced_batch() {
    let frame = vesc_selective_values_frame();
    let frame_count = (VESC_MAX_FRAME_LEN * 16) / frame.len();
    let mut notification = Vec::with_capacity(frame_count * frame.len());
    for _ in 0..frame_count {
        notification.extend_from_slice(&frame);
    }

    let output = vesc_output_for_notification_chunks(&[&notification]);

    assert_eq!(
        read_only_response_events(&output).len(),
        frame_count,
        "every supported reply in the bounded callback must be dispatched"
    );
}

#[test]
fn generic_vesc_session_keeps_noisy_split_vesc_frame() {
    let vesc = vesc_selective_values_frame();
    let split_at = 5;
    let mut first = vec![0xa5, 0x5a];
    first.extend_from_slice(&vesc[..split_at]);

    let output = vesc_output_for_notification_chunks(&[first.as_slice(), &vesc[split_at..]]);

    assert!(
        read_only_response_events(&output)
            .iter()
            .any(|response| matches!(response, ReadOnlyResponse::RawTelemetry(_))),
        "a generic VESC frame split after leading noise must survive"
    );
}

#[test]
fn application_query_recovers_info_sharing_a_notification_with_fragmented_values() {
    let values = live_vesc_values_ble_uart_chunks().concat();
    let info = refloat_info_frame();
    for split in [1, 2, 4, values.len() - 1] {
        for info_bytes in [1, 2, 3, 8, info.len()] {
            let (mut decoder, query) = queued_application_query();
            assert!(decoder.record_application_query_transport(
                query.id,
                0,
                1,
                cutout_core::ApplicationQueryTransportStatus::Submitted,
                ms(1),
            ));
            let shared = [&values[split..], &info[..info_bytes]].concat();
            let mut output = Vec::new();
            for chunk in [&values[..split], &shared, &info[info_bytes..]] {
                if !chunk.is_empty() {
                    decoder.handle_notification(
                        ProtocolFamily::Vesc,
                        VESC_NOTIFY_CHANNEL,
                        chunk,
                        ms(20),
                        &mut output,
                    );
                }
            }
            decoder.advance_application_query_deadlines(ms(2_001));
            assert_eq!(
                decoder.refloat_discovery.application(),
                VescApplicationDiscovery::Refloat,
                "values split at {split}, shared {info_bytes} INFO bytes"
            );
            assert_eq!(
                decoder.application_query_state(),
                VescApplicationQueryState::Resolved
            );
            assert!(
                read_only_response_events(&output)
                    .iter()
                    .any(|response| matches!(response, ReadOnlyResponse::RawTelemetry(_)))
            );
        }
    }
}

#[test]
fn split_long_motor_config_preserves_following_refloat_frames() {
    let config = vesc_battery_motor_config_frame(0, 10);
    let ids = refloat_realtime_ids_frame();
    let data = refloat_realtime_data_frame();
    for split in [1, 3, 20, config.len() - 1] {
        let shared = [&config[split..], &ids, &data].concat();
        let output = vesc_output_for_notification_chunks(&[&config[..split], &shared]);
        assert!(
            telemetry_events(&output)
                .iter()
                .any(|delta| delta.speed.is_some() && delta.pitch.is_some())
        );
    }
}

#[test]
fn generic_vesc_session_keeps_split_vesc_frame_before_refloat_reply() {
    let vesc = vesc_selective_values_frame();
    let refloat_ids = refloat_realtime_ids_frame();
    let split_at = 4;
    let mut remainder = Vec::with_capacity(vesc.len() - split_at + refloat_ids.len());
    remainder.extend_from_slice(&vesc[split_at..]);
    remainder.extend_from_slice(&refloat_ids);

    let output = vesc_output_for_notification_chunks(&[&vesc[..split_at], &remainder]);

    assert!(
        read_only_response_events(&output)
            .iter()
            .any(|response| matches!(response, ReadOnlyResponse::RawTelemetry(_))),
        "the split generic VESC frame must survive a following Refloat reply"
    );
    assert!(
        telemetry_events(&output)
            .iter()
            .all(|delta| delta.speed.is_none() && delta.pitch.is_none()),
        "field-id discovery alone must not fabricate Refloat telemetry"
    );
}

#[test]
fn generic_vesc_session_does_not_poison_generic_stream_with_split_refloat_frame() {
    let refloat_ids = refloat_realtime_ids_frame();
    let generic = vesc_selective_values_frame();
    let output = vesc_output_for_notification_chunks(&[
        &refloat_ids[..2],
        &refloat_ids[2..],
        generic.as_slice(),
    ]);

    assert!(
        telemetry_events(&output)
            .iter()
            .all(|delta| delta.speed.is_none() && delta.pitch.is_none()),
        "field-id discovery alone must not fabricate Refloat telemetry"
    );
    assert!(
        read_only_response_events(&output)
            .iter()
            .any(|response| matches!(response, ReadOnlyResponse::RawTelemetry(_))),
        "a split Refloat frame must not poison the following generic VESC reply"
    );
}

#[test]
fn generic_vesc_session_keeps_trailing_generic_frame_after_split_refloat_frame() {
    let refloat_ids = refloat_realtime_ids_frame();
    let generic = vesc_selective_values_frame();
    let split_at = 2;
    let mut remainder = Vec::with_capacity(refloat_ids.len() - split_at + generic.len());
    remainder.extend_from_slice(&refloat_ids[split_at..]);
    remainder.extend_from_slice(&generic);

    let output =
        vesc_output_for_notification_chunks(&[&refloat_ids[..split_at], remainder.as_slice()]);

    assert!(
        read_only_response_events(&output)
            .iter()
            .any(|response| matches!(response, ReadOnlyResponse::RawTelemetry(_))),
        "a generic VESC frame coalesced after a split Refloat frame must survive"
    );
}

#[test]
fn qualified_refloat_polling_recovers_missing_descriptors_and_paces_overlap() {
    let mut session = ReadOnlySession::<VescGenericModel>::default();
    let mut output = Vec::new();
    session.handle(
        SessionInput::LinkUp(LinkInfo {
            monotonic_ms: ms(0),
            max_write_len: None,
        }),
        &mut output,
    );
    session.handle(
        SessionInput::Command(DeviceCommand::RequestTelemetry),
        &mut output,
    );
    assert_eq!(vesc_request_count(&output), 2);
    output.clear();
    session.handle(
        SessionInput::Notification {
            service: None,
            channel: VESC_NOTIFY_CHANNEL,
            bytes: refloat_info_frame().as_slice(),
            monotonic_ms: ms(25),
        },
        &mut output,
    );
    session.handle(
        SessionInput::Notification {
            service: None,
            channel: VESC_NOTIFY_CHANNEL,
            bytes: &vesc_selective_values_frame(),
            monotonic_ms: ms(50),
        },
        &mut output,
    );
    session.handle(
        SessionInput::Tick {
            monotonic_ms: ms(100),
        },
        &mut output,
    );
    assert_eq!(
        vesc_request_count(&output),
        3,
        "validated Refloat polls its missing descriptors and config alongside standard values"
    );
    output.clear();
    session.handle(
        SessionInput::Command(DeviceCommand::RequestTelemetry),
        &mut output,
    );
    session.handle(
        SessionInput::Tick {
            monotonic_ms: ms(199),
        },
        &mut output,
    );
    assert_eq!(
        vesc_request_count(&output),
        0,
        "manual overlap cannot bypass cadence"
    );
    session.handle(
        SessionInput::Tick {
            monotonic_ms: ms(200),
        },
        &mut output,
    );
    assert_eq!(
        vesc_request_count(&output),
        2,
        "motor config retries are throttled instead of flooding every 100ms"
    );
}

#[test]
fn refloat_v1_3_polls_masked_realtime_falls_back_to_alldata_and_throttles_motor_config() {
    let mut masked_expected = ArrayVec::new();
    VescReadOnlyCodec::encode_request(
        VescReadOnlyRequest::Refloat(RefloatReadOnlyRequest::RealtimeDataMasked),
        &mut masked_expected,
    )
    .unwrap();
    let mut alldata_expected = ArrayVec::new();
    VescReadOnlyCodec::encode_request(
        VescReadOnlyRequest::Refloat(RefloatReadOnlyRequest::AllData),
        &mut alldata_expected,
    )
    .unwrap();
    let mut mcconf_expected = ArrayVec::new();
    VescReadOnlyCodec::encode_request(VescReadOnlyRequest::MotorConfig, &mut mcconf_expected)
        .unwrap();
    let mut mcconf_temp_expected = ArrayVec::new();
    VescReadOnlyCodec::encode_request(
        VescReadOnlyRequest::MotorSetupConfig,
        &mut mcconf_temp_expected,
    )
    .unwrap();

    let has_write = |items: &[SessionOutput], expected: &[u8]| {
        items.iter().any(|item| {
            matches!(
                item,
                SessionOutput::Transport(TransportAction::Write { bytes, .. })
                    if bytes.as_slice() == expected
            )
        })
    };

    // Refloat 1.3.0 starts with RealtimeDataMasked (cmd 33) and falls back to AllData (cmd 10)
    // if masked replies do not arrive, while throttling MotorConfig retries to 2 seconds and
    // switching to MotorSetupConfig after two attempts.
    let mut session = ReadOnlySession::<VescGenericModel>::default();
    let mut output = Vec::new();
    session.handle(
        SessionInput::LinkUp(LinkInfo {
            monotonic_ms: ms(0),
            max_write_len: None,
        }),
        &mut output,
    );
    session.handle(
        SessionInput::Command(DeviceCommand::RequestTelemetry),
        &mut output,
    );
    output.clear();
    session.handle(
        SessionInput::Notification {
            service: None,
            channel: VESC_NOTIFY_CHANNEL,
            bytes: refloat_info_frame().as_slice(),
            monotonic_ms: ms(10),
        },
        &mut output,
    );
    output.clear();

    // First 5 polls use RealtimeDataMasked; only the first poll sends MotorConfig.
    for (index, at) in [100_u64, 200, 300, 400, 500].into_iter().enumerate() {
        output.clear();
        session.handle(
            SessionInput::Tick {
                monotonic_ms: ms(at),
            },
            &mut output,
        );
        assert!(has_write(&output, masked_expected.as_slice()));
        assert_eq!(has_write(&output, mcconf_expected.as_slice()), index == 0);
    }

    // 6th poll falls back to AllData (cmd 10, mode 3).
    output.clear();
    session.handle(
        SessionInput::Tick {
            monotonic_ms: ms(600),
        },
        &mut output,
    );
    assert!(has_write(&output, alldata_expected.as_slice()));
    assert!(!has_write(&output, mcconf_expected.as_slice()));

    // At 2_100ms, second MotorConfig retry fires; at 4_100ms, it falls back to MotorSetupConfig.
    output.clear();
    session.handle(
        SessionInput::Tick {
            monotonic_ms: ms(2_100),
        },
        &mut output,
    );
    assert!(has_write(&output, mcconf_expected.as_slice()));

    output.clear();
    session.handle(
        SessionInput::Tick {
            monotonic_ms: ms(4_100),
        },
        &mut output,
    );
    assert!(has_write(&output, mcconf_temp_expected.as_slice()));
}

#[test]
fn refloat_v1_2_polls_alldata_immediately() {
    let mut alldata_expected = ArrayVec::new();
    VescReadOnlyCodec::encode_request(
        VescReadOnlyRequest::Refloat(RefloatReadOnlyRequest::AllData),
        &mut alldata_expected,
    )
    .unwrap();
    let mut info_1_2 = [0_u8; 60];
    info_1_2[..4].copy_from_slice(&[101, 0, 2, 0]);
    info_1_2[4..11].copy_from_slice(b"Refloat");
    info_1_2[24..27].copy_from_slice(&[1, 2, 1]);
    info_1_2[51..55].copy_from_slice(&1_000_u32.to_be_bytes());
    let mut info_1_2_frame = ArrayVec::new();
    crate::refloat_codec::encode_custom_app_frame(&info_1_2, &mut info_1_2_frame).unwrap();

    let mut legacy_session = ReadOnlySession::<VescGenericModel>::default();
    let mut legacy_output = Vec::new();
    legacy_session.handle(
        SessionInput::LinkUp(LinkInfo {
            monotonic_ms: ms(0),
            max_write_len: None,
        }),
        &mut legacy_output,
    );
    legacy_session.handle(
        SessionInput::Command(DeviceCommand::RequestTelemetry),
        &mut legacy_output,
    );
    legacy_session.handle(
        SessionInput::Notification {
            service: None,
            channel: VESC_NOTIFY_CHANNEL,
            bytes: info_1_2_frame.as_slice(),
            monotonic_ms: ms(10),
        },
        &mut legacy_output,
    );
    legacy_output.clear();
    legacy_session.handle(
        SessionInput::Tick {
            monotonic_ms: ms(100),
        },
        &mut legacy_output,
    );
    assert!(legacy_output.iter().any(|item| {
        matches!(
            item,
            SessionOutput::Transport(TransportAction::Write { bytes, .. })
                if bytes.as_slice() == alldata_expected.as_slice()
        )
    }));
}

#[test]
fn generic_vesc_delayed_replies_do_not_multiply_polling_and_reconnect_rediscovers() {
    let mut session = ReadOnlySession::<VescGenericModel>::default();
    let mut output = Vec::new();
    session.handle(
        SessionInput::LinkUp(LinkInfo {
            monotonic_ms: ms(0),
            max_write_len: None,
        }),
        &mut output,
    );
    session.handle(
        SessionInput::Command(DeviceCommand::RequestTelemetry),
        &mut output,
    );
    output.clear();
    session.handle(
        SessionInput::Notification {
            service: None,
            channel: VESC_NOTIFY_CHANNEL,
            bytes: refloat_info_frame().as_slice(),
            monotonic_ms: ms(25),
        },
        &mut output,
    );
    for at in [50, 75] {
        session.handle(
            SessionInput::Notification {
                service: None,
                channel: VESC_NOTIFY_CHANNEL,
                bytes: refloat_realtime_ids_frame().as_slice(),
                monotonic_ms: ms(at),
            },
            &mut output,
        );
    }
    assert_eq!(
        vesc_request_count(&output),
        0,
        "late/duplicate descriptors must not spawn request loops"
    );
    session.handle(
        SessionInput::Tick {
            monotonic_ms: ms(100),
        },
        &mut output,
    );
    assert_eq!(vesc_request_count(&output), 3);
    output.clear();
    for at in [110, 120] {
        session.handle(
            SessionInput::Notification {
                service: None,
                channel: VESC_NOTIFY_CHANNEL,
                bytes: refloat_realtime_data_frame().as_slice(),
                monotonic_ms: ms(at),
            },
            &mut output,
        );
    }
    assert_eq!(telemetry_events(&output).len(), 2);
    assert_eq!(
        vesc_request_count(&output),
        0,
        "replies must not restart polling deadlines"
    );
    session.handle(SessionInput::LinkDown, &mut output);
    output.clear();
    session.handle(
        SessionInput::Tick {
            monotonic_ms: ms(500),
        },
        &mut output,
    );
    session.handle(
        SessionInput::Command(DeviceCommand::RequestTelemetry),
        &mut output,
    );
    assert_eq!(
        vesc_request_count(&output),
        0,
        "disconnected generations must issue no writes"
    );
    session.handle(
        SessionInput::LinkUp(LinkInfo {
            monotonic_ms: ms(1_000),
            max_write_len: None,
        }),
        &mut output,
    );
    session.handle(
        SessionInput::Command(DeviceCommand::RequestTelemetry),
        &mut output,
    );
    let mut expected = ArrayVec::new();
    VescReadOnlyCodec::encode_request(
        VescReadOnlyRequest::Refloat(RefloatReadOnlyRequest::Info),
        &mut expected,
    )
    .unwrap();
    assert!(output.iter().any(|item| matches!(item, SessionOutput::Transport(TransportAction::Write { bytes, .. }) if bytes.as_slice() == expected.as_slice())), "new connection must rediscover descriptors");
}

fn vesc_request_count(output: &[SessionOutput]) -> usize {
    output
        .iter()
        .filter(|item| {
            matches!(
                item,
                SessionOutput::Transport(TransportAction::Write { .. })
            )
        })
        .count()
}

#[test]
fn generic_vesc_session_repolls_refloat_after_a_missed_reply() {
    let mut session = ReadOnlySession::<VescGenericModel>::default();
    let mut output = Vec::new();
    session.handle(
        SessionInput::LinkUp(LinkInfo {
            monotonic_ms: ms(0),
            max_write_len: Some(write_len(20)),
        }),
        &mut output,
    );
    session.handle(
        SessionInput::Command(DeviceCommand::RequestTelemetry),
        &mut output,
    );
    output.clear();
    session.handle(
        SessionInput::Notification {
            service: None,
            channel: VESC_NOTIFY_CHANNEL,
            bytes: refloat_info_frame().as_slice(),
            monotonic_ms: ms(1),
        },
        &mut output,
    );
    session.handle(
        SessionInput::Notification {
            service: None,
            channel: VESC_NOTIFY_CHANNEL,
            bytes: refloat_realtime_ids_frame().as_slice(),
            monotonic_ms: ms(1),
        },
        &mut output,
    );
    output.clear();
    session.handle(
        SessionInput::Tick {
            monotonic_ms: ms(101),
        },
        &mut output,
    );
    let mut expected = ArrayVec::new();
    VescReadOnlyCodec::encode_request(
        VescReadOnlyRequest::Refloat(RefloatReadOnlyRequest::RealtimeData),
        &mut expected,
    )
    .unwrap();
    assert!(
        output.iter().any(|item| matches!(
            item,
            SessionOutput::Transport(TransportAction::Write { bytes, .. })
                if bytes.as_slice() == expected.as_slice()
        )),
        "a missed realtime reply must not stop the qualified Refloat stream"
    );
}

#[test]
fn generic_vesc_values_after_reconnect_preserve_bounded_application_discovery() {
    let mut session = ReadOnlySession::<VescGenericModel>::default();
    let mut output = Vec::new();
    session.handle(
        SessionInput::LinkUp(LinkInfo {
            monotonic_ms: ms(0),
            max_write_len: Some(write_len(20)),
        }),
        &mut output,
    );
    session.handle(
        SessionInput::Command(DeviceCommand::RequestTelemetry),
        &mut output,
    );
    output.clear();
    session.handle(
        SessionInput::Notification {
            service: None,
            channel: VESC_NOTIFY_CHANNEL,
            bytes: refloat_realtime_ids_frame().as_slice(),
            monotonic_ms: ms(1),
        },
        &mut output,
    );
    session.handle(
        SessionInput::Notification {
            service: None,
            channel: VESC_NOTIFY_CHANNEL,
            bytes: refloat_realtime_data_frame().as_slice(),
            monotonic_ms: ms(2),
        },
        &mut output,
    );
    assert!(
        telemetry_events(&output)
            .iter()
            .any(|delta| delta.pitch.is_some())
    );

    session.handle(SessionInput::LinkDown, &mut output);
    output.clear();
    session.handle(
        SessionInput::LinkUp(LinkInfo {
            monotonic_ms: ms(1_000),
            max_write_len: Some(write_len(20)),
        }),
        &mut output,
    );
    session.handle(
        SessionInput::Command(DeviceCommand::RequestTelemetry),
        &mut output,
    );
    acknowledge_application_query(&mut session, &output, 1_000);
    output.clear();
    session.handle(
        SessionInput::Notification {
            service: None,
            channel: VESC_NOTIFY_CHANNEL,
            bytes: &vesc_selective_values_frame(),
            monotonic_ms: ms(1_001),
        },
        &mut output,
    );
    assert!(
        telemetry_events(&output)
            .iter()
            .all(|delta| delta.pitch.is_none() && delta.footpad.is_none()),
        "generic VESC values may refresh retained voltage but not Refloat fields"
    );
    output.clear();
    session.handle(
        SessionInput::Tick {
            monotonic_ms: ms(1_100),
        },
        &mut output,
    );
    assert_eq!(
        vesc_request_count(&output),
        1,
        "discovery is queried once per connection"
    );
    assert_eq!(
        session.application_discovery(),
        VescApplicationDiscovery::Pending
    );
    session.handle(
        SessionInput::Tick {
            monotonic_ms: ms(3_000),
        },
        &mut output,
    );
    assert_eq!(
        session.application_discovery(),
        VescApplicationDiscovery::Absent
    );
}

#[test]
fn generic_vesc_current_fault_code_stays_raw_telemetry_not_fault_history() {
    let mut output = Vec::new();
    push_vesc_reply(
        &VescReadOnlyReply::Values(VescValuesTelemetry {
            controller_temperature: Temperature::from_millicelsius(0),
            motor_temperature: Temperature::from_millicelsius(0),
            motor_current: cutout_core::PhaseCurrent::from_milliamps(0),
            rpm: cutout_core::RotationalSpeed::from_erpm(0),
            voltage: Voltage::from_millivolts(0),
            input_current: cutout_core::ReportedBatteryCurrent::from_milliamps(0),
            tachometer: cutout_core::TachometerReading::from_counts(0),
            tachometer_absolute: cutout_core::TachometerReading::from_counts(0),
            controller_id: cutout_core::VescControllerId::new(7),
            fault_code: crate::VescFaultCode::AbsOverCurrent,
            status: crate::VescStatus::new(0),
            present_fields: VescValuesMask::all(),
            ..VescValuesTelemetry::default()
        }),
        ms(42),
        None,
        false,
        &mut output,
    );

    let responses = read_only_response_events(&output);
    assert!(
        responses
            .iter()
            .all(|response| !matches!(response, ReadOnlyResponse::FaultHistory(_)))
    );
    assert_eq!(
        telemetry_events(&output)
            .last()
            .expect("VESC values telemetry")
            .vesc_fault,
        cutout_core::TelemetryFieldUpdate::Set(cutout_core::VescControllerFaultState {
            raw_code: 4,
            warning: Some(cutout_core::RideWarning::Error),
        }),
        "the current value fault retains its raw code and source-local warning"
    );
    let Some(raw) = responses.iter().find_map(|response| match response {
        ReadOnlyResponse::RawTelemetry(raw) => Some(raw),
        _ => None,
    }) else {
        panic!("expected VESC raw telemetry response");
    };
    assert_eq!(
        raw.fields[3],
        RawFieldValue::new(VESC_RAW_CURRENT_FAULT_CODE_FIELD_ID, 4)
    );
}

#[test]
fn generic_vesc_current_fault_code_maps_clear_and_unknown_live_warnings() {
    let mut values = VescValuesTelemetry {
        fault_code: crate::VescFaultCode::None,
        present_fields: VescValuesMask::FAULT_CODE,
        ..VescValuesTelemetry::default()
    };

    assert_eq!(
        vesc_values_to_delta(&values, ms(100), None, false).vesc_fault,
        cutout_core::TelemetryFieldUpdate::Set(cutout_core::VescControllerFaultState {
            raw_code: 0,
            warning: None,
        }),
        "a present zero code is retained as an explicit controller-source clear"
    );

    values.fault_code = crate::VescFaultCode::Other(42);
    assert_eq!(
        vesc_values_to_delta(&values, ms(101), None, false).vesc_fault,
        cutout_core::TelemetryFieldUpdate::Set(cutout_core::VescControllerFaultState {
            raw_code: 42,
            warning: Some(cutout_core::RideWarning::Unknown),
        }),
        "unrecognized fault codes retain both their raw code and unknown warning"
    );

    values.present_fields = VescValuesMask::empty();
    assert_eq!(
        vesc_values_to_delta(&values, ms(102), None, false).vesc_fault,
        cutout_core::TelemetryFieldUpdate::Unchanged,
        "an omitted selective field must leave the current warning unchanged"
    );
}

#[test]
fn generic_vesc_fault_and_refloat_warning_survive_interleaved_session_replies() {
    let vesc_fault = vesc_values_to_delta(
        &VescValuesTelemetry {
            fault_code: crate::VescFaultCode::AbsOverCurrent,
            present_fields: VescValuesMask::FAULT_CODE,
            ..VescValuesTelemetry::default()
        },
        ms(100),
        None,
        false,
    );
    let refloat_warning = crate::RefloatRealtimeData {
        mask: 0,
        extra_flags: 0,
        time_ticks: 0,
        package_state: 3,
        package_mode: 0,
        footpad_state: 0,
        charging: false,
        fatal_error: None,
        darkride: false,
        wheelslip: false,
        stop_condition: 0,
        sat: 0,
        beep_reason: 6,
        values: ArrayVec::new(),
        runtime_values: ArrayVec::new(),
        charging_current: None,
        charging_voltage: None,
        active_alert_mask_low: None,
        active_alert_mask_high: None,
        firmware_fault_code: None,
    }
    .to_delta(ms(101), false);

    assert_eq!(
        refloat_warning.refloat_warning,
        Some(cutout_core::RideWarning::DutyPushback)
    );
    for vesc_first in [true, false] {
        let mut snapshot = cutout_core::TelemetrySnapshot::default();
        if vesc_first {
            snapshot.apply_delta(vesc_fault);
            snapshot.apply_delta(refloat_warning);
        } else {
            snapshot.apply_delta(refloat_warning);
            snapshot.apply_delta(vesc_fault);
        }
        assert_eq!(snapshot.ride_warning, Some(cutout_core::RideWarning::Error));
        assert_eq!(
            snapshot.vesc_fault_state().map(|fault| fault.raw_code),
            Some(4)
        );
        assert_eq!(
            snapshot.refloat_warning_source(),
            Some(cutout_core::RideWarning::DutyPushback)
        );

        snapshot.apply_delta(TelemetryDelta {
            refloat_warning: Some(cutout_core::RideWarning::None),
            ..TelemetryDelta::empty(ms(102))
        });
        assert_eq!(snapshot.ride_warning, Some(cutout_core::RideWarning::Error));
        let mut package_again = refloat_warning;
        package_again.at_ms = ms(103);
        snapshot.apply_delta(package_again);
        snapshot.apply_delta(vesc_values_to_delta(
            &VescValuesTelemetry {
                fault_code: crate::VescFaultCode::None,
                present_fields: VescValuesMask::FAULT_CODE,
                ..VescValuesTelemetry::default()
            },
            ms(104),
            None,
            false,
        ));
        assert_eq!(
            snapshot.vesc_fault_state().map(|fault| fault.raw_code),
            Some(0)
        );
        assert_eq!(
            snapshot.ride_warning,
            Some(cutout_core::RideWarning::DutyPushback)
        );
        snapshot.apply_delta(TelemetryDelta {
            refloat_warning: Some(cutout_core::RideWarning::None),
            ..TelemetryDelta::empty(ms(105))
        });
        assert_eq!(snapshot.ride_warning, Some(cutout_core::RideWarning::None));
    }
}

#[test]
fn generic_vesc_selective_values_do_not_invent_absent_telemetry() {
    let board_profile = VescBoardProfile::new(
        MotorPolePairs::new(1),
        GearRatioDenominator::new(1),
        cutout_core::Distance::from_millimetres(60),
    );
    let mut output = Vec::new();

    push_vesc_reply(
        &VescReadOnlyReply::Values(VescValuesTelemetry {
            rpm: cutout_core::RotationalSpeed::from_erpm(1_000),
            present_fields: VescValuesMask::RPM,
            ..VescValuesTelemetry::default()
        }),
        ms(42),
        Some(board_profile),
        false,
        &mut output,
    );

    let telemetry = telemetry_events(&output);
    let delta = telemetry.last().expect("selective VESC telemetry");
    assert!(delta.speed.is_some());
    assert_eq!(delta.voltage, None);
    assert_eq!(delta.battery_current, None);
    assert_eq!(delta.motor_current, None);
    assert_eq!(delta.controller_temperature, None);
    assert_eq!(delta.motor_temperature, None);

    let responses = read_only_response_events(&output);
    let raw = responses
        .iter()
        .find_map(|response| match response {
            ReadOnlyResponse::RawTelemetry(raw) => Some(raw),
            _ => None,
        })
        .expect("selective VESC raw telemetry");
    assert_eq!(
        raw.fields.as_slice(),
        &[RawFieldValue::new(VESC_RAW_ERPM_FIELD_ID, 1_000)]
    );
}

#[test]
fn user_drivetrain_preserves_pack_facts_and_does_not_replace_refloat_geometry() {
    let reported = VescBoardProfile::new(
        MotorPolePairs::new(1),
        GearRatioDenominator::new(1),
        cutout_core::Distance::from_millimetres(60),
    )
    .with_vesc_battery_type(crate::VescBatteryType::LiIon, SeriesCount::new(12));
    let mut decoder = VescNotificationDecoder::with_board_profile(reported);
    let user = cutout_core::VescDrivetrain::parse("90", "7", "2.5").unwrap();
    decoder.user_drivetrain = Some(VescUserDrivetrain::Live(user));
    decoder.refloat_discovery.observed = Some(VescApplicationDiscovery::Refloat);
    assert_eq!(decoder.board_profile(), Some(reported));
    decoder.refloat_discovery.observed = Some(VescApplicationDiscovery::Absent);
    let local = decoder.board_profile().unwrap();
    assert_eq!(local, reported.with_speed_geometry(user.geometry()));
    assert_eq!(local.battery_profile, reported.battery_profile);
    assert_eq!(local.charge_profile, None);
}

#[test]
fn standard_vesc_reported_input_current_does_not_require_geometry_or_pack_model() {
    let mut values = VescValuesTelemetry {
        present_fields: VescValuesMask::AVG_CURRENT_INPUT,
        ..VescValuesTelemetry::default()
    };
    for (raw, expected) in [
        (1_250, BatteryCurrent::current_out(1_250)),
        (-2_500, BatteryCurrent::current_in(2_500)),
        (0, BatteryCurrent::Zero),
    ] {
        values.input_current = cutout_core::ReportedBatteryCurrent::from_milliamps(raw);
        let delta = vesc_values_to_delta(&values, ms(42), None, false);
        assert_eq!(delta.battery_current, Some(Measured::reported(expected)));
        assert_eq!(
            delta.battery_level_estimated,
            cutout_core::TelemetryFieldUpdate::Unchanged
        );
        assert_eq!(delta.speed, None);
    }
    values.present_fields = VescValuesMask::RPM;
    assert_eq!(
        vesc_values_to_delta(&values, ms(43), None, false).battery_current,
        None
    );
}

#[test]
fn generic_vesc_session_emits_calculated_speed_when_board_profile_is_explicit() {
    let decoder = VescNotificationDecoder::with_board_profile(VescBoardProfile::new(
        MotorPolePairs::new(1),
        GearRatioDenominator::new(1),
        cutout_core::Distance::from_millimetres(60),
    ));
    let mut session = ReadOnlySession::<VescGenericModel>::with_decoder(decoder);
    let mut output = Vec::new();

    session.handle(
        SessionInput::LinkUp(LinkInfo {
            monotonic_ms: ms(1),
            max_write_len: Some(write_len(185)),
        }),
        &mut output,
    );
    session.handle(
        SessionInput::Notification {
            service: None,
            channel: VESC_NOTIFY_CHANNEL,
            bytes: &vesc_selective_values_frame(),
            monotonic_ms: ms(42),
        },
        &mut output,
    );

    let telemetry = telemetry_events(&output);
    let delta = telemetry.last().expect("VESC values telemetry");
    assert_eq!(
        delta.speed,
        Some(Measured::calculated(
            cutout_core::Speed::from_millimetres_per_second(989)
        ))
    );

    let responses = read_only_response_events(&output);
    let ReadOnlyResponse::RawTelemetry(raw) = responses.last().expect("VESC values raw telemetry")
    else {
        panic!("expected raw telemetry response");
    };
    assert_eq!(
        raw.fields[0],
        RawFieldValue::new(VESC_RAW_ERPM_FIELD_ID, 989)
    );
}

#[test]
fn generic_vesc_session_emits_estimated_battery_level_when_profile_has_voltage_curve() {
    let board_profile = VescBoardProfile::new(
        MotorPolePairs::new(1),
        GearRatioDenominator::new(1),
        cutout_core::Distance::from_millimetres(60),
    )
    .with_battery_profile(&SAMSUNG_50S_PROFILE, SeriesCount::new(10));
    let decoder = VescNotificationDecoder::with_board_profile(board_profile);
    let mut session = ReadOnlySession::<VescGenericModel>::with_decoder(decoder);
    let mut output = Vec::new();

    session.handle(
        SessionInput::LinkUp(LinkInfo {
            monotonic_ms: ms(1),
            max_write_len: Some(write_len(185)),
        }),
        &mut output,
    );
    session.handle(
        SessionInput::Notification {
            service: None,
            channel: VESC_NOTIFY_CHANNEL,
            bytes: &vesc_selective_values_frame(),
            monotonic_ms: ms(42),
        },
        &mut output,
    );

    let telemetry = telemetry_events(&output);
    let delta = telemetry.last().expect("VESC values telemetry");
    assert_eq!(
        delta.battery_level_estimated,
        cutout_core::TelemetryFieldUpdate::Set(Measured::estimated(
            SAMSUNG_50S_PROFILE.estimate_level_from_pack_voltage(
                Voltage::from_millivolts(37_500),
                SeriesCount::new(10),
            )
        ))
    );
}

#[test]
fn generic_vesc_session_emits_battery_current_when_profile_reports_it() {
    let board_profile = VescBoardProfile::new(
        MotorPolePairs::new(1),
        GearRatioDenominator::new(1),
        cutout_core::Distance::from_millimetres(60),
    )
    .with_reported_battery_current();
    let mut output = Vec::new();

    push_vesc_reply(
        &VescReadOnlyReply::Values(VescValuesTelemetry {
            controller_temperature: Temperature::from_millicelsius(0),
            motor_temperature: Temperature::from_millicelsius(0),
            motor_current: cutout_core::PhaseCurrent::from_milliamps(0),
            rpm: cutout_core::RotationalSpeed::from_erpm(0),
            voltage: Voltage::from_millivolts(37_500),
            input_current: cutout_core::ReportedBatteryCurrent::from_milliamps(0),
            tachometer: cutout_core::TachometerReading::from_counts(0),
            tachometer_absolute: cutout_core::TachometerReading::from_counts(0),
            controller_id: cutout_core::VescControllerId::new(7),
            fault_code: crate::VescFaultCode::None,
            status: crate::VescStatus::new(0),
            present_fields: VescValuesMask::all(),
            ..VescValuesTelemetry::default()
        }),
        ms(42),
        Some(board_profile),
        false,
        &mut output,
    );

    let telemetry = telemetry_events(&output);
    let delta = telemetry.last().expect("VESC values telemetry");
    assert_eq!(
        delta.battery_current,
        Some(Measured::reported(BatteryCurrent::Zero))
    );
}

#[test]
fn vesc_current_projection_normalizes_both_signs_and_preserves_raw_values() {
    let profile = VescBoardProfile::new(
        MotorPolePairs::new(1),
        GearRatioDenominator::new(1),
        cutout_core::Distance::from_millimetres(60),
    )
    .with_reported_battery_current();
    let mut values = VescValuesTelemetry {
        input_current: cutout_core::ReportedBatteryCurrent::from_milliamps(1_250),
        present_fields: VescValuesMask::AVG_CURRENT_INPUT,
        ..VescValuesTelemetry::default()
    };

    let discharge = vesc_values_to_delta(&values, ms(1), Some(profile), false);
    assert_eq!(
        discharge.battery_current.map(|current| current.value),
        Some(BatteryCurrent::current_out(1_250))
    );
    assert_eq!(values.input_current.as_milliamps(), 1_250);

    values.input_current = cutout_core::ReportedBatteryCurrent::from_milliamps(-2_500);
    let regeneration = vesc_values_to_delta(&values, ms(2), Some(profile), false);
    assert_eq!(
        regeneration.battery_current.map(|current| current.value),
        Some(BatteryCurrent::current_in(2_500))
    );
    assert_eq!(values.input_current.as_milliamps(), -2_500);

    assert_eq!(
        vesc_values_to_delta(&values, ms(3), None, false).battery_current,
        Some(Measured::reported(BatteryCurrent::current_in(2_500))),
        "a present DC input-current field does not require drivetrain or pack geometry"
    );
    values.present_fields = VescValuesMask::RPM;
    assert_eq!(
        vesc_values_to_delta(&values, ms(4), None, false).battery_current,
        None,
        "a selective packet must not publish an unselected current field"
    );
}

#[test]
fn generic_vesc_session_maps_stats_to_diagnostics_readback() {
    let output = vesc_output_for_notification_chunks(&[&vesc_stats_frame()]);

    let responses = read_only_response_events(&output);
    let ReadOnlyResponse::Diagnostics(diagnostics) =
        responses.last().expect("VESC stats diagnostics")
    else {
        panic!("expected diagnostics response");
    };
    assert_eq!(
        diagnostics.details[0].expect("speed avg").field,
        RawFieldValue::new(VESC_RAW_STATS_SPEED_AVG_FIELD_ID, 1_000)
    );
    assert_eq!(
        diagnostics.details[1].expect("power avg").field,
        RawFieldValue::new(VESC_RAW_STATS_POWER_AVG_FIELD_ID, 3_000)
    );
    assert_eq!(
        diagnostics.details[2].expect("current avg").field,
        RawFieldValue::new(VESC_RAW_STATS_CURRENT_AVG_FIELD_ID, 5_000)
    );
    assert_eq!(
        diagnostics.details[3].expect("count time").field,
        RawFieldValue::new(VESC_RAW_STATS_COUNT_TIME_FIELD_ID, 11_000)
    );
}

#[test]
fn generic_vesc_stats_diagnostics_preserve_selective_presence() {
    let diagnostics = vesc_stats_to_diagnostics(VescStatsTelemetry {
        present_fields: VescStatsMask::SPEED_AVG,
        speed_avg: cutout_core::Speed::from_millimetres_per_second(1_250),
        ..VescStatsTelemetry::default()
    });

    assert!(diagnostics.details[0].is_some());
    assert!(diagnostics.details[1..].iter().all(Option::is_none));
}

#[test]
fn generic_vesc_fragmented_stats_preserves_read_only_responses() {
    assert_vesc_fragmented_read_only_responses_match(&vesc_stats_frame());
}

#[test]
fn begode_falcon_session_keeps_metric_live_b_values_metric() {
    let live_b = live_begode_b_frame();
    let telemetry = falcon_telemetry_for_notifications(&[&live_b]);

    assert_eq!(telemetry.len(), 1);
    assert_eq!(
        telemetry[0].distance.map(|value| value.value.get()),
        Some(50_000)
    );
}

#[test]
fn begode_falcon_fragmented_live_b_preserves_read_only_responses() {
    let live_b = live_begode_b_frame();

    assert_falcon_fragmented_read_only_responses_match(live_b.as_slice());
}

#[test]
fn begode_falcon_live_b_retains_complete_frame_evidence() {
    let live_b = live_begode_b_frame();
    let output = falcon_output_for_notification_chunks(&[live_b.as_slice()]);
    let outcomes = notification_ingest_outcomes(&output);

    assert_eq!(
        outcomes,
        vec![
            begode_frame_gap(live_b.as_slice(), 0x04, ms(42)),
            NotificationIngestOutcome::semantic_events(
                ProtocolFamily::BegodeGotway,
                BEGODE_DATA_CHANNEL,
                NotificationByteLen::from_bytes(live_b.len()),
                ms(42),
                SemanticEventCount::from_events(3),
            ),
        ]
    );
    assert_eq!(telemetry_events(&output).len(), 1);
    assert_eq!(read_only_response_events(&output).len(), 2);
}

#[test]
fn begode_falcon_extra_telemetry_retains_complete_frame_evidence() {
    let extra = live_begode_extra_frame();
    let output = falcon_output_for_notification_chunks(&[extra.as_slice()]);
    let outcomes = notification_ingest_outcomes(&output);

    assert_eq!(
        outcomes,
        vec![
            begode_frame_gap(extra.as_slice(), 0x07, ms(42)),
            NotificationIngestOutcome::semantic_events(
                ProtocolFamily::BegodeGotway,
                BEGODE_DATA_CHANNEL,
                NotificationByteLen::from_bytes(extra.len()),
                ms(42),
                SemanticEventCount::from_events(1),
            ),
        ]
    );
    assert_eq!(telemetry_events(&output).len(), 1);
}

#[test]
fn standard_falcon_retains_bms_shaped_frames_without_publishing_measurements() {
    let frames = [
        hex_literal::hex!("55aa004b000003d90000000013880000000001005a5a5a5a"),
        hex_literal::hex!("55aa0000000000000000000000000000000002005a5a5a5a"),
        hex_literal::hex!("55aa0000000000000000000000000000000003005a5a5a5a"),
        live_begode_bms_summary_frame(),
        live_begode_bms_cell_page_frame(),
    ];
    for frame in frames {
        for split in 1..frame.len() {
            let output = falcon_output_for_notification_chunks(&[&frame[..split], &frame[split..]]);
            assert_eq!(telemetry_events(&output).len(), 0);
            assert_eq!(read_only_response_events(&output).len(), 0);
            assert!(
                notification_ingest_outcomes(&output).contains(&begode_frame_gap(
                    &frame,
                    u16::from(frame[18]),
                    ms(43)
                ),)
            );
        }
    }
}

#[test]
fn begode_falcon_bms_summary_retains_complete_frame_evidence() {
    let summary = live_begode_bms_summary_frame();
    let output = falcon_output_for_notification_chunks(&[summary.as_slice()]);
    let outcomes = notification_ingest_outcomes(&output);

    assert_eq!(
        outcomes,
        vec![begode_frame_gap(summary.as_slice(), 0x01, ms(42))]
    );
    assert_eq!(read_only_response_events(&output).len(), 0);
    assert_eq!(telemetry_events(&output).len(), 0);
}

#[test]
fn begode_falcon_bms_cell_page_retains_complete_frame_evidence() {
    let cell_page = live_begode_bms_cell_page_frame();
    let output = falcon_output_for_notification_chunks(&[cell_page.as_slice()]);
    let outcomes = notification_ingest_outcomes(&output);

    assert_eq!(
        outcomes,
        vec![begode_frame_gap(cell_page.as_slice(), 0x02, ms(42))]
    );
    assert_eq!(read_only_response_events(&output).len(), 0);
    assert_eq!(telemetry_events(&output).len(), 0);
}

#[test]
fn begode_falcon_session_applies_imperial_live_b_to_following_live_a() {
    let live_b = live_begode_b_imperial_frame();
    let live_a = live_begode_a_frame();
    let telemetry = falcon_telemetry_for_notifications(&[&live_b, &live_a]);

    assert_eq!(telemetry.len(), 2);
    assert_eq!(
        telemetry[0].distance.map(|value| value.value.get()),
        Some(80_467)
    );
    assert_eq!(
        telemetry[1].speed.map(|value| value.value.get()),
        Some(21_500)
    );
    assert_eq!(
        telemetry[1].distance.map(|value| value.value.get()),
        Some(1_207_008)
    );
}

#[test]
fn begode_falcon_session_resets_imperial_unit_state_on_reconnect() {
    let live_b = live_begode_b_imperial_frame();
    let live_a = live_begode_a_frame();
    let mut session = ReadOnlySession::<BegodeFalconModel>::default();
    let mut output = Vec::new();

    session.handle(
        SessionInput::LinkUp(LinkInfo {
            monotonic_ms: ms(1),
            max_write_len: Some(write_len(185)),
        }),
        &mut output,
    );
    session.handle(
        SessionInput::Notification {
            service: None,
            channel: BEGODE_DATA_CHANNEL,
            bytes: &live_b,
            monotonic_ms: ms(2),
        },
        &mut output,
    );
    session.handle(SessionInput::LinkDown, &mut output);
    session.handle(
        SessionInput::LinkUp(LinkInfo {
            monotonic_ms: ms(3),
            max_write_len: Some(write_len(185)),
        }),
        &mut output,
    );
    session.handle(
        SessionInput::Notification {
            service: None,
            channel: BEGODE_DATA_CHANNEL,
            bytes: &live_a,
            monotonic_ms: ms(4),
        },
        &mut output,
    );

    let telemetry = telemetry_events(&output);
    assert_eq!(
        telemetry
            .last()
            .and_then(|delta| delta.speed.map(|value| value.value.get())),
        Some(13_360)
    );
    assert_eq!(
        telemetry
            .last()
            .and_then(|delta| delta.distance.map(|value| value.value.get())),
        Some(750_000)
    );
}

#[test]
fn nosfet_aero_session_emits_voltage_from_live_fixture_notification() {
    assert_eq!(
        live_aero_telemetry().voltage,
        Some(Measured::reported(Voltage::from_millivolts(108_760),))
    );
}

#[test]
fn nosfet_aero_session_emits_estimated_battery_level_from_live_fixture_notification() {
    assert_eq!(
        live_aero_telemetry().battery_level_estimated,
        cutout_core::TelemetryFieldUpdate::Set(Measured::estimated(
            cutout_core::BatteryLevel::from_percent(47)
        ))
    );
}

#[test]
fn nosfet_aero_session_emits_fixed_header_telemetry_from_live_fixture_notification() {
    let telemetry = live_aero_telemetry();

    assert_eq!(
        telemetry.speed,
        Some(Measured::reported(
            cutout_core::Speed::from_millimetres_per_second(0)
        ))
    );
    assert_eq!(telemetry.battery_current, None);
    assert_eq!(telemetry.motor_current, None);
    assert_eq!(telemetry.power, None);
    assert_eq!(
        telemetry.controller_temperature,
        Some(Measured::reported(Temperature::from_millicelsius(33_270)))
    );
    assert_eq!(
        telemetry.pwm,
        cutout_core::TelemetryFieldUpdate::Set(Measured::reported(
            cutout_core::DutyCycle::from_permille(0)
        ))
    );
    assert_eq!(
        telemetry.distance,
        Some(Measured::reported(cutout_core::Distance::from_millimetres(
            1_551_169_000
        )))
    );
    assert_eq!(
        telemetry.pitch,
        Some(Measured::reported(cutout_core::Angle::from_millidegrees(
            69_060
        )))
    );
}

#[test]
fn nosfet_aero_session_emits_fixed_header_read_only_responses_from_live_fixture_notification() {
    let mut session = ReadOnlySession::<NosfetAeroModel>::default();
    let mut output = Vec::new();

    session.handle(
        SessionInput::LinkUp(LinkInfo {
            monotonic_ms: ms(1),
            max_write_len: Some(write_len(185)),
        }),
        &mut output,
    );
    session.handle(
        SessionInput::Notification {
            service: None,
            channel: VETERAN_DATA_CHANNEL,
            bytes: &live_aero_frame(),
            monotonic_ms: ms(42),
        },
        &mut output,
    );

    let responses = read_only_response_events(&output);
    assert_eq!(responses.len(), 5);

    let ReadOnlyResponse::Firmware(firmware) = responses[0] else {
        panic!("expected firmware response");
    };
    assert_eq!(firmware.firmware_major, Some(Measured::reported(43)));
    assert_eq!(firmware.firmware_minor, Some(Measured::reported(2)));
    assert_eq!(firmware.firmware_patch, Some(Measured::reported(54)));

    let fields: Vec<_> = responses[1..]
        .iter()
        .flat_map(|response| match response {
            ReadOnlyResponse::Settings(settings) => settings.entries(),
            _ => [None; 18],
        })
        .flatten()
        .map(|entry| entry.field)
        .collect();
    assert!(fields.contains(&RawFieldValue::new(crate::VETERAN_FIELD_PEDALS_MODE, 1_920,)));
    assert!(
        responses.iter().any(
            |response| available_battery_page(response).is_some_and(|payload| payload
                .page()
                .selector
                == ProtocolSelector::new(2)
                && payload.page().kind == BatteryPageKind::CellVoltage)
        )
    );
}

#[test]
fn nosfet_aero_session_emits_typed_bms_temperature_page_response() {
    let responses = read_only_responses_for_notification(&live_aero_selector_3_frame());

    assert!(
        responses.iter().any(
            |response| available_battery_page(response).is_some_and(|payload| payload
                .page()
                .selector
                == ProtocolSelector::new(3)
                && payload.page().kind == BatteryPageKind::Temperature
                && payload.page().verification == VerificationStatus::HardwareVerified
                && payload
                    .battery()
                    .temperature
                    .is_some_and(|temperature| temperature.value.get() == 16_730)
                && payload.temperatures()[5]
                    .is_some_and(|temperature| temperature.value == 17_830))
        )
    );
}

#[test]
fn nosfet_aero_session_emits_typed_bms_cell_page_response() {
    let responses = read_only_responses_for_notification(&live_aero_frame());

    let Some(BatteryPagePayload::CellVoltage(page)) = responses
        .iter()
        .find_map(available_battery_page)
        .filter(|payload| payload.page().selector == ProtocolSelector::new(2))
    else {
        panic!("expected selector 2 cell-voltage page");
    };

    assert_eq!(page.page.kind, BatteryPageKind::CellVoltage);
    assert_eq!(page.page.verification, VerificationStatus::HardwareVerified);
    assert_eq!(page.cell_voltages.len(), 15);
    assert_eq!(page.cell_voltages[0], Voltage::from_millivolts(3633));
    assert_eq!(page.cell_voltages[14], Voltage::from_millivolts(3630));
}

#[test]
fn nosfet_aero_session_emits_metadata_bms_current_response() {
    let responses = read_only_responses_for_notification(&live_aero_selector_0_frame());

    assert!(
        responses.iter().any(
            |response| available_battery_page(response).is_some_and(|payload| payload
                .page()
                .selector
                == ProtocolSelector::new(0)
                && payload.page().kind == BatteryPageKind::Metadata
                && payload.page().verification == VerificationStatus::HardwareVerified
                && payload.battery().current.is_none()
                && payload.bms_pack_currents()
                    == Some(cutout_core::BmsPackCurrents::reported(
                        BatteryCurrent::current_out(20),
                        BatteryCurrent::current_out(20)
                    )))
        )
    );
}

#[test]
fn veteran_bms_metadata_payload_preserves_two_distinct_pack_currents() {
    let currents = [
        cutout_core::ReportedBatteryCurrent::from_centiamps(i32::from(i16::MIN)),
        cutout_core::ReportedBatteryCurrent::from_centiamps(i32::from(i16::MAX)),
    ];
    let payload = veteran_bms_metadata_payload(VeteranBmsMetadataPage {
        selector: ProtocolSelector::new(4),
        currents,
    });

    let battery = payload.battery();
    assert_eq!(payload.page().kind, BatteryPageKind::Metadata);
    assert_eq!(battery.current, None);
    assert_eq!(currents[0].as_milliamps(), i32::from(i16::MIN) * 10);
    assert_eq!(currents[1].as_milliamps(), i32::from(i16::MAX) * 10);
    assert_eq!(
        payload.bms_pack_currents(),
        Some(cutout_core::BmsPackCurrents::reported(
            BatteryCurrent::current_in(327_680),
            BatteryCurrent::current_out(327_670)
        ))
    );
}

fn live_aero_metadata_frame_with_currents(
    selector: u8,
    offset_16_centiamps: i16,
    pack_currents_centiamps: [i16; 2],
) -> [u8; 77] {
    let mut frame = live_aero_selector_0_frame();
    frame[16..18].copy_from_slice(&offset_16_centiamps.to_be_bytes());
    frame[VeteranBmsPageEvidence::SELECTOR_OFFSET] = selector;
    let offset = crate::VETERAN_BMS_PACK_CURRENT_VALUES_OFFSET;
    frame[offset..offset + 2].copy_from_slice(&pack_currents_centiamps[0].to_be_bytes());
    frame[offset + 2..offset + 4].copy_from_slice(&pack_currents_centiamps[1].to_be_bytes());
    let declared_len = usize::from(frame[3]);
    let crc = crc32fast::hash(&frame[..declared_len]);
    frame[declared_len..declared_len + 4].copy_from_slice(&crc.to_be_bytes());
    frame
}

fn live_aero_cell_page_1_with_offset_16_current(offset_16_centiamps: i16) -> [u8; 87] {
    let mut frame = live_aero_frame();
    frame[16..18].copy_from_slice(&offset_16_centiamps.to_be_bytes());
    frame[VeteranBmsPageEvidence::SELECTOR_OFFSET] = 1;
    let declared_len = usize::from(frame[3]);
    let crc = crc32fast::hash(&frame[..declared_len]);
    frame[declared_len..declared_len + 4].copy_from_slice(&crc.to_be_bytes());
    frame
}

#[test]
fn nosfet_aero_smart_bms_metadata_currents_sum_with_positive_is_out_and_cell_page_preserves_snapshot()
 {
    let charging_page_0 = live_aero_metadata_frame_with_currents(0, 0, [-116, -114]);
    let charging_page_4 = live_aero_metadata_frame_with_currents(4, 0, [-116, -114]);
    let discharging_page_0 = live_aero_metadata_frame_with_currents(0, 0, [8, 7]);
    let discharging_page_4 = live_aero_metadata_frame_with_currents(4, 0, [8, 7]);
    let cell_page_1 = live_aero_cell_page_1_with_offset_16_current(1_234);

    for frame in [charging_page_0, charging_page_4] {
        let output = aero_output_for_notification(&frame);
        let telemetry = telemetry_events(&output);
        assert_eq!(telemetry.len(), 1);
        assert_eq!(
            telemetry[0].battery_current,
            Some(Measured::reported(BatteryCurrent::current_in(2_300)))
        );
        assert_eq!(
            telemetry[0].power,
            Some(Measured::calculated(cutout_core::Power::from_milliwatts(
                -249_734
            )))
        );
    }

    for frame in [discharging_page_0, discharging_page_4] {
        let output = aero_output_for_notification(&frame);
        let telemetry = telemetry_events(&output);
        assert_eq!(telemetry.len(), 1);
        assert_eq!(
            telemetry[0].battery_current,
            Some(Measured::reported(BatteryCurrent::current_out(150)))
        );
        assert_eq!(
            telemetry[0].power,
            Some(Measured::calculated(cutout_core::Power::from_milliwatts(
                16_287
            )))
        );
    }

    let mut session = ReadOnlySession::<NosfetAeroModel>::default();
    let mut output = Vec::new();
    session.handle(
        SessionInput::LinkUp(LinkInfo {
            monotonic_ms: ms(1),
            max_write_len: Some(write_len(185)),
        }),
        &mut output,
    );
    output.clear();
    session.handle(
        SessionInput::Notification {
            service: None,
            channel: VETERAN_DATA_CHANNEL,
            bytes: &charging_page_0,
            monotonic_ms: ms(10),
        },
        &mut output,
    );
    let mut snapshot = cutout_core::TelemetrySnapshot::default();
    for delta in telemetry_events(&output) {
        snapshot.apply_delta(delta);
    }
    output.clear();

    session.handle(
        SessionInput::Notification {
            service: None,
            channel: VETERAN_DATA_CHANNEL,
            bytes: &cell_page_1,
            monotonic_ms: ms(20),
        },
        &mut output,
    );
    let cell_telemetry = telemetry_events(&output);
    assert_eq!(cell_telemetry.len(), 1);
    assert_eq!(cell_telemetry[0].battery_current, None);
    assert_eq!(cell_telemetry[0].power, None);
    for delta in cell_telemetry {
        snapshot.apply_delta(delta);
    }
    assert_eq!(
        snapshot.battery_current,
        Some(Measured::reported(BatteryCurrent::current_in(2_300)))
    );
    assert_eq!(snapshot.battery_current_observed_at_ms, Some(ms(10)));
    assert_eq!(
        snapshot.power,
        Some(Measured::calculated(cutout_core::Power::from_milliwatts(
            -249_734
        )))
    );
}

#[test]
fn nosfet_aero_session_does_not_emit_reserved_bms_page_as_raw_response() {
    let responses = read_only_responses_for_notification(&live_aero_selector_8_frame());

    assert!(
        responses.iter().all(
            |response| !available_battery_page(response).is_some_and(|payload| payload
                .page()
                .selector
                == ProtocolSelector::new(8)
                && payload.page().kind == BatteryPageKind::Raw)
        )
    );
}

#[test]
fn nosfet_aero_session_reports_partial_frame_as_buffered_ingest() {
    let frame = live_aero_selector_0_frame();
    let output = aero_output_for_notification(&frame[..20]);
    let outcomes = notification_ingest_outcomes(&output);

    assert_eq!(
        outcomes,
        vec![NotificationIngestOutcome::buffered_fragment(
            ProtocolFamily::VeteranLeaperkimNosfet,
            VETERAN_DATA_CHANNEL,
            NotificationByteLen::from_bytes(20),
            ms(42),
        )]
    );
    assert_eq!(telemetry_events(&output).len(), 0);
    assert_eq!(read_only_response_events(&output).len(), 0);
}

#[test]
fn nosfet_aero_session_reports_complete_frame_as_semantic_ingest() {
    let frame = live_aero_selector_0_frame();
    let output = aero_output_for_notification(&frame);
    let outcomes = notification_ingest_outcomes(&output);

    assert_eq!(
        outcomes,
        vec![
            NotificationIngestOutcome::semantic_events(
                ProtocolFamily::VeteranLeaperkimNosfet,
                VETERAN_DATA_CHANNEL,
                NotificationByteLen::from_bytes(frame.len()),
                ms(42),
                SemanticEventCount::from_events(5),
            ),
            aero_bms_body_gap(&frame, 0, ms(42)),
        ]
    );
    assert_ne!(telemetry_events(&output).len(), 0);
    assert_ne!(read_only_response_events(&output).len(), 0);
}

#[test]
fn nosfet_aero_session_reports_selector_8_as_known_reserved_ingest() {
    let frame = live_aero_selector_8_frame();
    let output = aero_output_for_notification(&frame);
    let outcomes = notification_ingest_outcomes(&output);

    assert_eq!(
        outcomes,
        vec![NotificationIngestOutcome::known_reserved(
            ProtocolFamily::VeteranLeaperkimNosfet,
            VETERAN_DATA_CHANNEL,
            NotificationByteLen::from_bytes(frame.len()),
            ms(42),
            ReservedPayloadEvidence {
                classifier: PayloadClassifier::selector(ProtocolSelector::new(8)),
                body_len: PayloadBodyLen::from_bytes(24),
                retained_payload: RetainedNotificationPayload::from_bytes(
                    &frame[47..frame.len() - 4],
                ),
                verification: VerificationStatus::HardwareVerified,
            },
        )]
    );
    assert_ne!(read_only_response_events(&output).len(), 0);
}

#[test]
fn nosfet_aero_session_reports_unknown_bms_selector_as_parser_gap() {
    let frame = live_aero_selector_0_frame_with_selector(9);
    let output = aero_output_for_notification(&frame);
    let outcomes = notification_ingest_outcomes(&output);

    assert_eq!(
        outcomes,
        vec![NotificationIngestOutcome::parser_gap(
            ProtocolFamily::VeteranLeaperkimNosfet,
            VETERAN_DATA_CHANNEL,
            NotificationByteLen::from_bytes(frame.len()),
            ms(42),
            ParserGapEvidence {
                classifier: PayloadClassifier::selector(ProtocolSelector::new(9)),
                body_len: PayloadBodyLen::from_bytes(26),
                retained_payload: RetainedNotificationPayload::from_bytes(
                    &frame[47..frame.len() - 4],
                ),
            },
        )]
    );
    assert!(read_only_response_events(&output).iter().all(|response| {
        !available_battery_page(response).is_some_and(|payload| {
            payload.page().selector == ProtocolSelector::new(9)
                && payload.page().kind == BatteryPageKind::Raw
        })
    }));
}

#[test]
fn nosfet_aero_session_reports_bad_crc_as_parser_diagnostic_ingest() {
    let mut frame = live_aero_selector_0_frame();
    let last = frame.last_mut().expect("fixture is nonempty");
    *last ^= 0xff;

    let output = aero_output_for_notification(&frame);
    let outcomes = notification_ingest_outcomes(&output);

    assert_eq!(
        outcomes,
        vec![NotificationIngestOutcome::parser_diagnostic(
            ProtocolFamily::VeteranLeaperkimNosfet,
            VETERAN_DATA_CHANNEL,
            NotificationByteLen::from_bytes(frame.len()),
            ms(42),
            ParserError::BadChecksum,
        )]
    );
    assert!(
        diagnostic_error_events(&output)
            .iter()
            .any(|error| error.kind == cutout_core::DiagnosticErrorKind::BadChecksum)
    );
}

#[test]
fn nosfet_aero_decoder_reports_oversized_frame_as_parser_diagnostic_ingest() {
    let mut decoder = VeteranNotificationDecoder {
        reassembler: VeteranFrameReassembler::saturated_candidate_for_test(),
        command_mode: VeteranCommandModeDetector::default(),
        ..VeteranNotificationDecoder::default()
    };
    let mut output = Vec::new();

    decoder.handle_notification(
        ProtocolFamily::VeteranLeaperkimNosfet,
        VETERAN_DATA_CHANNEL,
        &[0x80],
        ms(42),
        &mut output,
    );

    let error = ParserError::OversizedFrame {
        claimed: cutout_core::ParserFrameLen::from_bytes(crate::MAX_VETERAN_FRAME_LEN + 1),
        max: cutout_core::ParserFrameLen::from_bytes(crate::MAX_VETERAN_FRAME_LEN),
    };
    assert_eq!(
        notification_ingest_outcomes(&output),
        vec![NotificationIngestOutcome::parser_diagnostic(
            ProtocolFamily::VeteranLeaperkimNosfet,
            VETERAN_DATA_CHANNEL,
            NotificationByteLen::from_bytes(1),
            ms(42),
            error,
        )]
    );
    assert!(
        diagnostic_error_events(&output)
            .iter()
            .any(|event| event.kind == cutout_core::DiagnosticErrorKind::OversizedFrame)
    );
}

#[test]
fn nosfet_aero_decoder_reports_seeking_bytes_for_investigation() {
    let output = aero_output_for_notification(&[0x00]);

    assert_eq!(
        notification_ingest_outcomes(&output),
        vec![NotificationIngestOutcome::seeking_frame_boundary(
            ProtocolFamily::VeteranLeaperkimNosfet,
            VETERAN_DATA_CHANNEL,
            &[0x00],
            ms(42),
        )]
    );
}

#[test]
fn nosfet_aero_session_reports_one_byte_fragments_as_buffered_until_complete() {
    let frame = live_aero_selector_0_frame();
    let chunks: Vec<_> = frame.chunks(1).collect();
    let output = aero_output_for_notification_chunks(&chunks);
    let outcomes = notification_ingest_outcomes(&output);

    assert_eq!(outcomes.len(), frame.len() + 1);
    assert!(
        outcomes[..outcomes.len() - 2]
            .iter()
            .all(|outcome| matches!(outcome, NotificationIngestOutcome::BufferedFragment(_)))
    );
    let completed_at = ms(42 + u64::try_from(frame.len()).expect("fixture length fits") - 1);
    assert_eq!(
        outcomes[outcomes.len() - 2],
        NotificationIngestOutcome::semantic_events(
            ProtocolFamily::VeteranLeaperkimNosfet,
            VETERAN_DATA_CHANNEL,
            NotificationByteLen::from_bytes(frame.len()),
            completed_at,
            SemanticEventCount::from_events(5),
        )
    );
    assert_eq!(
        outcomes.last().cloned(),
        Some(aero_bms_body_gap(&frame, 0, completed_at))
    );
}

#[test]
fn nosfet_aero_fragmented_replay_preserves_read_only_responses() {
    let frame = live_aero_selector_0_frame();
    let chunks: Vec<_> = frame.chunks(1).collect();
    let whole_responses = read_only_response_events(&aero_output_for_notification(&frame));
    let fragmented_responses =
        read_only_response_events(&aero_output_for_notification_chunks(&chunks));

    assert_eq!(fragmented_responses, whole_responses);
}

#[test]
fn nosfet_aero_session_retains_bms_bodies_for_selectors_zero_through_eight() {
    for selector in 0..=8 {
        let frame = live_aero_selector_0_frame_with_selector(selector);
        let output = aero_output_for_notification(&frame);
        let outcomes = notification_ingest_outcomes(&output);

        if selector == 8 {
            assert_eq!(outcomes.len(), 1, "selector {selector}");
        } else {
            assert_eq!(outcomes.len(), 2, "selector {selector}");
        }
        match (selector, outcomes[0].clone()) {
            (
                8,
                NotificationIngestOutcome::KnownReserved {
                    payload,
                    notification,
                },
            ) => {
                assert_eq!(notification.family, ProtocolFamily::VeteranLeaperkimNosfet);
                assert_eq!(
                    payload.classifier,
                    PayloadClassifier::selector(ProtocolSelector::new(8))
                );
                assert_eq!(payload.body_len, PayloadBodyLen::from_bytes(26));
                assert_eq!(payload.verification, VerificationStatus::HardwareVerified);
            }
            (0..=7, NotificationIngestOutcome::SemanticEvents { notification, .. }) => {
                assert_eq!(notification.family, ProtocolFamily::VeteranLeaperkimNosfet);
            }
            (_, outcome) => {
                panic!("selector {selector} produced unexpected outcome {outcome:?}")
            }
        }
        if selector != 8 {
            assert_eq!(outcomes[1], aero_bms_body_gap(&frame, selector, ms(42)));
        }
    }
}

#[test]
fn nosfet_aero_session_reports_each_complete_coalesced_frame_outcome() {
    let semantic_frame = live_aero_selector_0_frame();
    let reserved_frame = live_aero_selector_8_frame();
    let mut coalesced = Vec::with_capacity(semantic_frame.len() + reserved_frame.len());
    coalesced.extend_from_slice(&semantic_frame);
    coalesced.extend_from_slice(&reserved_frame);

    let output = aero_output_for_notification(&coalesced);
    let outcomes = notification_ingest_outcomes(&output);

    assert_eq!(
        outcomes,
        vec![
            NotificationIngestOutcome::semantic_events(
                ProtocolFamily::VeteranLeaperkimNosfet,
                VETERAN_DATA_CHANNEL,
                NotificationByteLen::from_bytes(semantic_frame.len()),
                ms(42),
                SemanticEventCount::from_events(5),
            ),
            aero_bms_body_gap(&semantic_frame, 0, ms(42)),
            NotificationIngestOutcome::known_reserved(
                ProtocolFamily::VeteranLeaperkimNosfet,
                VETERAN_DATA_CHANNEL,
                NotificationByteLen::from_bytes(reserved_frame.len()),
                ms(42),
                ReservedPayloadEvidence {
                    classifier: PayloadClassifier::selector(ProtocolSelector::new(8)),
                    body_len: PayloadBodyLen::from_bytes(24),
                    retained_payload: RetainedNotificationPayload::from_bytes(
                        &reserved_frame[47..reserved_frame.len() - 4],
                    ),
                    verification: VerificationStatus::HardwareVerified,
                },
            ),
        ]
    );
}

proptest! {
    #[test]
    fn nosfet_aero_session_fragmentation_outcomes_end_in_same_semantic_result(
        chunk_sizes in proptest::collection::vec(1usize..20, 1..32),
    ) {
        let frame = live_aero_selector_0_frame();
        let mut chunks = Vec::new();
        let mut offset = 0usize;
        let mut size_index = 0usize;

        while offset < frame.len() {
            let size = chunk_sizes[size_index % chunk_sizes.len()];
            let end = offset.saturating_add(size).min(frame.len());
            chunks.push(&frame[offset..end]);
            offset = end;
            size_index += 1;
        }

        let output = aero_output_for_notification_chunks(&chunks);
        let outcomes = notification_ingest_outcomes(&output);

        prop_assert_eq!(outcomes.len(), chunks.len() + 1);
        prop_assert!(outcomes[..outcomes.len() - 2]
            .iter()
            .all(|outcome| matches!(outcome, NotificationIngestOutcome::BufferedFragment(_))));
        let completed_at = ms(42 + u64::try_from(chunks.len()).expect("chunk count fits") - 1);
        prop_assert_eq!(
            outcomes[outcomes.len() - 2].clone(),
            NotificationIngestOutcome::semantic_events(
                ProtocolFamily::VeteranLeaperkimNosfet,
                VETERAN_DATA_CHANNEL,
                NotificationByteLen::from_bytes(frame.len()),
                completed_at,
                SemanticEventCount::from_events(5),
            )
        );
        prop_assert_eq!(
            outcomes.last().cloned(),
            Some(aero_bms_body_gap(&frame, 0, completed_at))
        );
        prop_assert_eq!(
            read_only_response_events(&output),
            read_only_response_events(&aero_output_for_notification(&frame))
        );
    }
}

#[test]
fn read_only_session_identity_comes_from_model_spec() {
    assert_eq!(
        ReadOnlySession::<NosfetAeroModel>::manufacturer(),
        cutout_core::ManufacturerKey::new("NOSFET")
    );
    assert_eq!(
        ReadOnlySession::<NosfetAeroModel>::protocol(),
        ProtocolFamily::VeteranLeaperkimNosfet
    );
    assert_eq!(ReadOnlySession::<NosfetAeroModel>::model(), "NOSFET Aero");

    assert_eq!(
        ReadOnlySession::<BegodeFalconModel>::manufacturer(),
        cutout_core::ManufacturerKey::new("Begode")
    );
    assert_eq!(
        ReadOnlySession::<BegodeFalconModel>::protocol(),
        ProtocolFamily::BegodeGotway
    );
    assert_eq!(ReadOnlySession::<BegodeFalconModel>::model(), "Falcon");
}

#[test]
fn generic_read_only_session_uses_model_capabilities() {
    assert_eq!(
        ReadOnlySession::<TestModel>::capabilities(),
        Capabilities::from_supported_commands([CommandKind::RequestTelemetry])
    );
}

#[test]
fn model_specs_expose_read_only_operation_class() {
    assert_eq!(
        NosfetAeroModel::READ_OPERATION.safety_class(),
        SafetyClass::ReadOnly
    );
    assert_eq!(
        BegodeFalconModel::READ_OPERATION.safety_class(),
        SafetyClass::ReadOnly
    );
}

#[test]
fn read_only_operation_traits_preserve_model_capabilities() {
    assert_eq!(
        <NosfetAeroModel as SupportsReadRequests>::READ_CAPABILITIES,
        ReadOnlySession::<NosfetAeroModel>::capabilities()
    );
    assert_eq!(
        <BegodeFalconModel as SupportsReadRequests>::READ_CAPABILITIES,
        ReadOnlySession::<BegodeFalconModel>::capabilities()
    );
}

#[test]
fn write_and_actuation_operations_have_distinct_safety_classes() {
    assert_eq!(
        SettingsWriteOperation.safety_class(),
        SafetyClass::StationaryOnly
    );
    assert_eq!(
        BenignControlOperation.safety_class(),
        SafetyClass::BenignControl
    );
    assert_eq!(
        DangerousActuationOperation.safety_class(),
        SafetyClass::Actuation
    );
}

#[test]
fn read_only_gate_accepts_supported_read_commands() {
    assert_eq!(
        gate_read_only_command::<NosfetAeroModel>(DeviceCommand::RequestSettings),
        ReadOnlyCommandGate::SupportedRead(CommandKind::RequestSettings)
    );
    assert_eq!(
        gate_read_only_command::<BegodeFalconModel>(DeviceCommand::RequestIdentity),
        ReadOnlyCommandGate::SupportedRead(CommandKind::RequestIdentity)
    );
}

#[test]
fn read_only_gate_rejects_unsupported_read_commands() {
    assert_eq!(
        gate_read_only_command::<BegodeFalconModel>(DeviceCommand::RequestFaultHistory),
        ReadOnlyCommandGate::Unsupported(CommandKind::RequestFaultHistory)
    );
    assert_eq!(
        gate_read_only_command::<NosfetAeroModel>(DeviceCommand::RequestFaultHistory),
        ReadOnlyCommandGate::Unsupported(CommandKind::RequestFaultHistory)
    );
}

#[test]
fn read_only_gate_rejects_write_control_and_actuation_commands() {
    assert_eq!(
        gate_read_only_command::<NosfetAeroModel>(DeviceCommand::SetLights(
            cutout_core::LightState::On
        )),
        ReadOnlyCommandGate::Unsupported(CommandKind::SetLights)
    );
    assert_eq!(
        gate_read_only_command::<NosfetAeroModel>(DeviceCommand::SoundHorn),
        ReadOnlyCommandGate::Unsupported(CommandKind::SoundHorn)
    );
    assert_eq!(
        gate_read_only_command::<NosfetAeroModel>(DeviceCommand::SetRawMotorCurrent {
            current: cutout_core::PhaseCurrent::from_milliamps(1)
        }),
        ReadOnlyCommandGate::Unsupported(CommandKind::SetRawMotorCurrent)
    );
}

#[test]
fn aero_benign_control_session_refuses_unverified_generic_lights() {
    let mut session = BenignControlSession::<NosfetAeroModel>::default();
    let mut output = Vec::new();

    session.handle(
        SessionInput::Command(DeviceCommand::SetLights(cutout_core::LightState::On)),
        &mut output,
    );

    assert!(output.iter().all(|item| !matches!(
        item,
        SessionOutput::Transport(TransportAction::Write { .. })
    )));
}

#[test]
fn aero_session_latches_ascii_from_complete_packets_and_resets_on_reconnect() {
    let mut session = BenignControlSession::<NosfetAeroModel>::default();
    let mut output = Vec::new();
    session.handle(
        SessionInput::LinkUp(LinkInfo {
            monotonic_ms: ms(1),
            max_write_len: None,
        }),
        &mut output,
    );
    for at in [2, 3] {
        session.handle(
            SessionInput::Notification {
                service: None,
                channel: VETERAN_DATA_CHANNEL,
                bytes: &short_aero_frame(),
                monotonic_ms: ms(at),
            },
            &mut output,
        );
    }
    output.clear();
    session.handle(SessionInput::Command(DeviceCommand::SoundHorn), &mut output);
    assert!(output.iter().any(|item| matches!(
        item,
        SessionOutput::Transport(TransportAction::Write { bytes, .. })
            if bytes.as_slice() == b"OLDCMDb"
    )));

    session.handle(SessionInput::LinkDown, &mut output);
    session.handle(
        SessionInput::LinkUp(LinkInfo {
            monotonic_ms: ms(4),
            max_write_len: None,
        }),
        &mut output,
    );
    output.clear();
    session.handle(SessionInput::Command(DeviceCommand::SoundHorn), &mut output);
    assert!(output.iter().any(|item| matches!(
        item,
        SessionOutput::Transport(TransportAction::Write { bytes, .. })
            if bytes.as_slice() == hex_literal::hex!("4c6b41700e0080808001ca87e66f")
    )));
}

#[test]
fn aero_session_ignores_tiny_complete_frames_when_selecting_command_mode() {
    let mut session = BenignControlSession::<NosfetAeroModel>::default();
    let mut output = Vec::new();
    session.handle(
        SessionInput::LinkUp(LinkInfo {
            monotonic_ms: ms(1),
            max_write_len: None,
        }),
        &mut output,
    );
    for at in [2, 3] {
        session.handle(
            SessionInput::Notification {
                service: None,
                channel: VETERAN_DATA_CHANNEL,
                bytes: b"\xdc\x5a\x5c\x01\xaa",
                monotonic_ms: ms(at),
            },
            &mut output,
        );
    }
    output.clear();
    session.handle(SessionInput::Command(DeviceCommand::SoundHorn), &mut output);
    assert!(output.iter().any(|item| matches!(
        item,
        SessionOutput::Transport(TransportAction::Write { bytes, .. })
            if bytes.as_slice() == hex_literal::hex!("4c6b41700e0080808001ca87e66f")
    )));
}

#[test]
fn aero_benign_setting_writes_without_a_stationary_arm() {
    let mut session = StationarySettingsWriteSession::<NosfetAeroModel>::default();
    let mut output = Vec::new();
    session.handle(
        SessionInput::Command(DeviceCommand::SetSetting {
            id: cutout_core::SettingId::DisplayBrightness,
            value: cutout_core::DeviceSettingValue::Number(50),
        }),
        &mut output,
    );
    assert!(output.iter().any(|item| matches!(
        item,
        SessionOutput::Transport(TransportAction::Write { .. })
    )));
    output.clear();
    session.handle(
        SessionInput::Command(DeviceCommand::SetSetting {
            id: cutout_core::SettingId::HighSpeedMode,
            value: cutout_core::DeviceSettingValue::Boolean(true),
        }),
        &mut output,
    );
    assert!(output.iter().any(|item| matches!(
        item,
        SessionOutput::Event(DeviceEvent::ControlRefusal(ControlRefusal {
            reason: ControlRefusalReason::MissingArm,
            ..
        }))
    )));
}

#[test]
fn aero_stationary_settings_session_writes_documented_pedal_mode() {
    let mut session = StationarySettingsWriteSession::<NosfetAeroModel>::default();
    let mut output = Vec::new();
    session.arm(
        StationarySettingsPolicy {
            model: NosfetAeroModel::MODEL,
            arm_duration: Duration::from_milliseconds(100),
        }
        .arm(RideOperatingState::Parked, ms(10))
        .expect("parked state arms settings writes"),
    );
    session.handle(
        SessionInput::Tick {
            monotonic_ms: ms(10),
        },
        &mut output,
    );
    session.handle(
        SessionInput::Command(DeviceCommand::SetSetting {
            id: cutout_core::SettingId::RidingPreset,
            value: cutout_core::DeviceSettingValue::Choice(0),
        }),
        &mut output,
    );

    assert!(output.iter().any(|item| matches!(
        item,
        SessionOutput::Transport(TransportAction::Write { bytes, .. })
            if bytes.as_slice() == hex_literal::hex!("4c6b41700c01800346e935ac")
    )));
}

#[test]
fn aero_stationary_settings_session_writes_documented_trip_reset() {
    let mut session = StationarySettingsWriteSession::<NosfetAeroModel>::default();
    let mut output = Vec::new();
    session.arm(
        StationarySettingsPolicy {
            model: NosfetAeroModel::MODEL,
            arm_duration: Duration::from_milliseconds(100),
        }
        .arm(RideOperatingState::Parked, ms(10))
        .expect("parked state arms settings writes"),
    );
    session.handle(
        SessionInput::Tick {
            monotonic_ms: ms(10),
        },
        &mut output,
    );
    session.handle(
        SessionInput::Command(DeviceCommand::InvokeAction(
            cutout_core::DeviceActionRequest {
                id: cutout_core::DeviceActionId::ResetTripMeter,
                step: cutout_core::DeviceActionStep::Invoke,
            },
        )),
        &mut output,
    );

    assert!(output.iter().any(|item| matches!(
        item,
        SessionOutput::Transport(TransportAction::Write { bytes, .. })
            if bytes.as_slice() == b"CLEARMETER"
    )));
}

#[test]
fn aero_stationary_settings_session_schedules_tlt_pwt_alm_and_ang() {
    let cases = [
        (
            DeviceCommand::SetSetting {
                id: cutout_core::SettingId::TiltbackSpeed,
                value: cutout_core::DeviceSettingValue::Number(530),
            },
            *b"LdAp",
            12,
            53,
        ),
        (
            DeviceCommand::SetSetting {
                id: cutout_core::SettingId::PwmTiltback,
                value: cutout_core::DeviceSettingValue::Number(64),
            },
            *b"LdAp",
            13,
            64,
        ),
        (
            DeviceCommand::SetSetting {
                id: cutout_core::SettingId::LateralTiltLimit,
                value: cutout_core::DeviceSettingValue::Number(55),
            },
            *b"LkAp",
            17,
            55,
        ),
        (
            DeviceCommand::SetSetting {
                id: cutout_core::SettingId::SpeedAlarmThreshold,
                value: cutout_core::DeviceSettingValue::Number(560),
            },
            *b"LkAp",
            12,
            56,
        ),
        (
            DeviceCommand::SetSetting {
                id: cutout_core::SettingId::PedalAngle,
                value: cutout_core::DeviceSettingValue::Number(-12),
            },
            *b"LkAp",
            11,
            244,
        ),
    ];

    for (command, magic, value_index, expected_value) in cases {
        let mut session = StationarySettingsWriteSession::<NosfetAeroModel>::default();
        let mut output = Vec::new();
        session.arm(
            StationarySettingsPolicy {
                model: NosfetAeroModel::MODEL,
                arm_duration: Duration::from_milliseconds(100),
            }
            .arm(RideOperatingState::Parked, ms(10))
            .expect("parked state arms settings writes"),
        );
        session.handle(SessionInput::Command(command), &mut output);

        let bytes = output.iter().find_map(|item| match item {
            SessionOutput::Transport(TransportAction::Write { bytes, .. }) => {
                Some(bytes.as_slice())
            }
            _ => None,
        });
        let bytes = bytes.expect("Aero setting should schedule a transport write");
        assert_eq!(&bytes[..4], &magic);
        assert_eq!(bytes[value_index], expected_value);
    }
}

#[test]
fn aero_lateral_tilt_session_sends_one_source_backed_frame() {
    let mut session = StationarySettingsWriteSession::<NosfetAeroModel>::default();
    let mut output = Vec::new();
    session.arm(
        StationarySettingsPolicy {
            model: NosfetAeroModel::MODEL,
            arm_duration: Duration::from_milliseconds(100),
        }
        .arm(RideOperatingState::Parked, ms(10))
        .expect("parked state arms settings writes"),
    );
    session.handle(
        SessionInput::Command(DeviceCommand::SetSetting {
            id: cutout_core::SettingId::LateralTiltLimit,
            value: cutout_core::DeviceSettingValue::Number(55),
        }),
        &mut output,
    );
    assert!(matches!(
        output.as_slice(),
        [SessionOutput::Transport(TransportAction::Write {
            bytes,
            mode: WriteMode::WithoutResponse,
            ..
        })]
            if bytes.as_slice() == hex_literal::hex!(
                "4c6b41701601808080808080808080808037aef39e07"
            )
    ));

    output.clear();
    session.handle(
        SessionInput::Tick {
            monotonic_ms: ms(10),
        },
        &mut output,
    );
    assert!(output.iter().all(|item| !matches!(
        item,
        SessionOutput::Transport(TransportAction::Write { .. })
    )));
}

#[test]
fn aero_stationary_settings_session_schedules_single_high_beam_write() {
    let mut session = StationarySettingsWriteSession::<NosfetAeroModel>::default();
    let mut output = Vec::new();
    session.arm(
        StationarySettingsPolicy {
            model: NosfetAeroModel::MODEL,
            arm_duration: Duration::from_milliseconds(100),
        }
        .arm(RideOperatingState::Parked, ms(10))
        .expect("parked state arms settings writes"),
    );
    session.handle(
        SessionInput::Tick {
            monotonic_ms: ms(10),
        },
        &mut output,
    );
    output.clear();

    session.handle(
        SessionInput::Command(DeviceCommand::SetSetting {
            id: cutout_core::SettingId::HighBeam,
            value: cutout_core::DeviceSettingValue::Boolean(true),
        }),
        &mut output,
    );
    assert!(matches!(
        output.as_slice(),
        [SessionOutput::Transport(TransportAction::Write { bytes, .. })]
            if bytes.as_slice() == b"SetLightON"
    ));

    output.clear();
    session.handle(
        SessionInput::Tick {
            monotonic_ms: ms(10),
        },
        &mut output,
    );
    assert!(output.iter().all(|item| !matches!(
        item,
        SessionOutput::Transport(TransportAction::Write { .. })
    )));
}

#[test]
fn falcon_stationary_settings_session_writes_documented_pedal_mode() {
    let mut session = StationarySettingsWriteSession::<BegodeFalconModel>::default();
    let mut output = Vec::new();
    session.arm(
        StationarySettingsPolicy {
            model: BegodeFalconModel::MODEL,
            arm_duration: Duration::from_milliseconds(100),
        }
        .arm(RideOperatingState::Parked, ms(10))
        .expect("parked state arms settings writes"),
    );
    session.handle(
        SessionInput::Tick {
            monotonic_ms: ms(10),
        },
        &mut output,
    );
    session.handle(
        SessionInput::Command(DeviceCommand::SetSetting {
            id: cutout_core::SettingId::PedalMode,
            value: cutout_core::DeviceSettingValue::Choice(0),
        }),
        &mut output,
    );

    assert!(output.iter().any(|item| matches!(
        item,
        SessionOutput::Transport(TransportAction::Write { bytes, .. })
            if bytes.as_slice() == b"h"
    )));
}

#[test]
fn falcon_stationary_settings_session_writes_documented_roll_angle() {
    let mut session = StationarySettingsWriteSession::<BegodeFalconModel>::default();
    let mut output = Vec::new();
    session.arm(
        StationarySettingsPolicy {
            model: BegodeFalconModel::MODEL,
            arm_duration: Duration::from_milliseconds(100),
        }
        .arm(RideOperatingState::Parked, ms(10))
        .expect("parked state arms settings writes"),
    );
    session.handle(
        SessionInput::Tick {
            monotonic_ms: ms(10),
        },
        &mut output,
    );
    session.handle(
        SessionInput::Command(DeviceCommand::SetSetting {
            id: cutout_core::SettingId::RollAngleMode,
            value: cutout_core::DeviceSettingValue::Choice(2),
        }),
        &mut output,
    );

    assert!(output.iter().any(|item| matches!(
        item,
        SessionOutput::Transport(TransportAction::Write { bytes, .. })
            if bytes.as_slice() == b"<"
    )));
}

#[test]
fn falcon_stationary_settings_session_writes_documented_speed_alarm_mode() {
    let mut session = StationarySettingsWriteSession::<BegodeFalconModel>::default();
    let mut output = Vec::new();
    session.arm(
        StationarySettingsPolicy {
            model: BegodeFalconModel::MODEL,
            arm_duration: Duration::from_milliseconds(100),
        }
        .arm(RideOperatingState::Parked, ms(10))
        .expect("parked state arms settings writes"),
    );
    session.handle(
        SessionInput::Tick {
            monotonic_ms: ms(10),
        },
        &mut output,
    );
    session.handle(
        SessionInput::Command(DeviceCommand::SetSetting {
            id: cutout_core::SettingId::SpeedAlarmMode,
            value: cutout_core::DeviceSettingValue::Choice(1),
        }),
        &mut output,
    );

    assert!(output.iter().any(|item| matches!(
        item,
        SessionOutput::Transport(TransportAction::Write { bytes, .. })
            if bytes.as_slice() == b"u"
    )));
}

#[test]
fn falcon_stationary_settings_session_schedules_w_sequence_on_ticks() {
    let mut session = StationarySettingsWriteSession::<BegodeFalconModel>::default();
    let mut output = Vec::new();
    session.arm(
        StationarySettingsPolicy {
            model: BegodeFalconModel::MODEL,
            arm_duration: Duration::from_milliseconds(1_000),
        }
        .arm(RideOperatingState::Parked, ms(10))
        .expect("parked state arms settings writes"),
    );
    session.handle(
        SessionInput::Tick {
            monotonic_ms: ms(10),
        },
        &mut output,
    );
    output.clear();

    session.handle(
        SessionInput::Command(DeviceCommand::SetSetting {
            id: cutout_core::SettingId::MaximumSpeed,
            value: cutout_core::DeviceSettingValue::Number(300),
        }),
        &mut output,
    );
    assert!(matches!(
        output.as_slice(),
        [SessionOutput::Transport(TransportAction::Write { bytes, .. })]
            if bytes.as_slice() == b"W"
    ));

    output.clear();
    session.handle(
        SessionInput::Tick {
            monotonic_ms: ms(109),
        },
        &mut output,
    );
    assert!(output.iter().all(|item| !matches!(
        item,
        SessionOutput::Transport(TransportAction::Write { .. })
    )));

    for (at, expected) in [(110, b"Y"), (310, b"3"), (510, b"0"), (710, b"b")] {
        output.clear();
        session.handle(
            SessionInput::Tick {
                monotonic_ms: ms(at),
            },
            &mut output,
        );
        assert!(output.iter().any(|item| matches!(
            item,
            SessionOutput::Transport(TransportAction::Write { bytes, .. })
                if bytes.as_slice() == expected
        )));
    }
}

#[test]
fn expired_stationary_arm_cancels_pending_sequence_without_writing() {
    let mut session = StationarySettingsWriteSession::<BegodeFalconModel>::default();
    let mut output = Vec::new();
    session.arm(
        StationarySettingsPolicy {
            model: BegodeFalconModel::MODEL,
            arm_duration: Duration::from_milliseconds(100),
        }
        .arm(RideOperatingState::Parked, ms(10))
        .expect("parked state arms settings writes"),
    );
    session.handle(
        SessionInput::Tick {
            monotonic_ms: ms(10),
        },
        &mut output,
    );
    output.clear();

    session.handle(
        SessionInput::Command(DeviceCommand::SetSetting {
            id: cutout_core::SettingId::MaximumSpeed,
            value: cutout_core::DeviceSettingValue::Number(300),
        }),
        &mut output,
    );
    output.clear();

    session.handle(
        SessionInput::Tick {
            monotonic_ms: ms(111),
        },
        &mut output,
    );
    assert!(output.iter().all(|item| !matches!(
        item,
        SessionOutput::Transport(TransportAction::Write { .. })
    )));

    output.clear();
    session.handle(
        SessionInput::Tick {
            monotonic_ms: ms(1_000),
        },
        &mut output,
    );
    assert!(output.iter().all(|item| !matches!(
        item,
        SessionOutput::Transport(TransportAction::Write { .. })
    )));
}

#[test]
fn renewing_an_arm_does_not_extend_a_pending_sequence_deadline() {
    let policy = StationarySettingsPolicy {
        model: BegodeFalconModel::MODEL,
        arm_duration: Duration::from_milliseconds(105),
    };
    let delayed_command = DeviceCommand::SetSetting {
        id: cutout_core::SettingId::MaximumSpeed,
        value: cutout_core::DeviceSettingValue::Number(300),
    };

    // Control: without expiration/cancellation interference, the 100ms-delayed follow-up write runs at 112ms (< 115ms expiry).
    let mut control = StationarySettingsWriteSession::<BegodeFalconModel>::default();
    let mut control_outputs = Vec::new();
    control.arm(
        policy
            .arm(RideOperatingState::Parked, ms(10))
            .expect("stationary"),
    );
    control.handle(SessionInput::Command(delayed_command), &mut control_outputs);
    control_outputs.clear();
    control.handle(
        SessionInput::Tick {
            monotonic_ms: ms(112),
        },
        &mut control_outputs,
    );
    assert!(control_outputs.iter().any(|output| matches!(
        output,
        SessionOutput::Transport(TransportAction::Write { .. })
    )));

    // Under test: renewing the arm at t = 50ms must not extend the t = 10ms arm's 115ms sequence deadline.
    let mut session = StationarySettingsWriteSession::<BegodeFalconModel>::default();
    let mut outputs = Vec::new();
    session.arm(
        policy
            .arm(RideOperatingState::Parked, ms(10))
            .expect("stationary"),
    );
    session.handle(SessionInput::Command(delayed_command), &mut outputs);
    session.arm(
        policy
            .arm(RideOperatingState::Parked, ms(50))
            .expect("stationary"),
    );
    outputs.clear();
    session.handle(
        SessionInput::Tick {
            monotonic_ms: ms(116),
        },
        &mut outputs,
    );
    assert!(outputs.iter().all(|output| !matches!(
        output,
        SessionOutput::Transport(TransportAction::Write { .. })
    )));
}

#[test]
fn moving_telemetry_cancels_pending_settings_frames() {
    let mut session = StationarySettingsWriteSession::<NosfetAeroModel>::default();
    let mut outputs = Vec::new();
    session.handle(
        SessionInput::LinkUp(LinkInfo {
            monotonic_ms: ms(1),
            max_write_len: Some(write_len(185)),
        }),
        &mut outputs,
    );
    session.arm(
        NosfetAeroModel::arm_settings_write(RideOperatingState::Parked, None, ms(10))
            .expect("stationary"),
    );
    session.handle(
        SessionInput::Command(DeviceCommand::SetSetting {
            id: cutout_core::SettingId::HighBeam,
            value: cutout_core::DeviceSettingValue::Boolean(true),
        }),
        &mut outputs,
    );
    let mut frame = live_aero_frame();
    frame[6..8].copy_from_slice(&20_u16.to_be_bytes());
    let length = usize::from(frame[3]);
    let crc = crc32fast::hash(&frame[..length]);
    frame[length..].copy_from_slice(&crc.to_be_bytes());
    session.handle(
        SessionInput::Notification {
            service: None,
            channel: VETERAN_DATA_CHANNEL,
            bytes: &frame,
            monotonic_ms: ms(11),
        },
        &mut outputs,
    );
    outputs.clear();
    session.handle(
        SessionInput::Tick {
            monotonic_ms: ms(12),
        },
        &mut outputs,
    );
    assert!(outputs.iter().all(|output| !matches!(
        output,
        SessionOutput::Transport(TransportAction::Write { .. })
    )));
    outputs.clear();
    session.handle(
        SessionInput::Command(DeviceCommand::InvokeAction(
            cutout_core::DeviceActionRequest {
                id: cutout_core::DeviceActionId::GyroCalibration,
                step: cutout_core::DeviceActionStep::PrepareGyroCalibration,
            },
        )),
        &mut outputs,
    );
    assert!(
        matches!(outputs.as_slice(), [SessionOutput::Event(DeviceEvent::ControlRefusal(refusal))] if refusal.reason == ControlRefusalReason::MissingArm)
    );
}

#[test]
fn aero_settings_arm_uses_the_connected_wheel_speed_window() {
    let at = ms(10);
    let threshold = cutout_core::CONNECTED_WHEEL_MOVEMENT_THRESHOLD.as_millimetres_per_second();
    for raw_speed in [-threshold, threshold] {
        assert!(
            NosfetAeroModel::arm_settings_write(
                RideOperatingState::Riding,
                Some(cutout_core::Speed::from_millimetres_per_second(raw_speed)),
                at,
            )
            .is_some()
        );
    }
    for raw_speed in [-threshold - 1, threshold + 1] {
        assert!(
            NosfetAeroModel::arm_settings_write(
                RideOperatingState::Riding,
                Some(cutout_core::Speed::from_millimetres_per_second(raw_speed)),
                at,
            )
            .is_none()
        );
    }
    assert!(
        BegodeFalconModel::arm_settings_write(
            RideOperatingState::Riding,
            Some(cutout_core::Speed::from_millimetres_per_second(1)),
            at,
        )
        .is_none()
    );
}

#[test]
fn stationary_settings_session_requires_fresh_stationary_arm() {
    let mut session = StationarySettingsWriteSession::<TestModel>::default();
    let mut output = Vec::new();
    let command = DeviceCommand::SetSetting {
        id: cutout_core::SettingId::RidingPreset,
        value: cutout_core::DeviceSettingValue::Choice(0),
    };

    session.handle(SessionInput::Command(command), &mut output);

    assert_eq!(
        output,
        vec![SessionOutput::Event(DeviceEvent::ControlRefusal(
            ControlRefusal {
                command: CommandKind::SetSetting,
                safety_class: SafetyClass::StationaryOnly,
                reason: ControlRefusalReason::MissingArm,
            }
        ))]
    );

    let arm = StationarySettingsPolicy {
        model: TestModel::MODEL,
        arm_duration: Duration::from_milliseconds(100),
    }
    .arm(RideOperatingState::Standing, MonotonicTimestamp::new(10))
    .expect("standing state arms settings writes");
    session.arm(arm);
    assert_eq!(session.monotonic_ms, MonotonicTimestamp::new(10));
    session.handle(
        SessionInput::Tick {
            monotonic_ms: MonotonicTimestamp::new(10),
        },
        &mut output,
    );
    session.handle(SessionInput::Command(command), &mut output);

    assert!(output.iter().any(|item| matches!(
        item,
        SessionOutput::Transport(TransportAction::Write { bytes, .. })
            if bytes.as_slice() == hex_literal::hex!("4c6b41700c01800346e935ac")
    )));

    session.handle(
        SessionInput::Tick {
            monotonic_ms: MonotonicTimestamp::new(111),
        },
        &mut output,
    );
    session.handle(SessionInput::Command(command), &mut output);
    assert!(matches!(
        output.last(),
        Some(SessionOutput::Event(DeviceEvent::ControlRefusal(
            ControlRefusal {
                reason: ControlRefusalReason::ExpiredArm,
                ..
            }
        )))
    ));

    session.arm(
        StationarySettingsPolicy {
            model: TestModel::MODEL,
            arm_duration: Duration::from_milliseconds(100),
        }
        .arm(RideOperatingState::Parked, MonotonicTimestamp::new(120))
        .expect("parked state arms settings writes"),
    );
    session.handle(SessionInput::LinkDown, &mut output);
    session.handle(SessionInput::Command(command), &mut output);
    assert!(matches!(
        output.last(),
        Some(SessionOutput::Event(DeviceEvent::ControlRefusal(
            ControlRefusal {
                reason: ControlRefusalReason::MissingArm,
                ..
            }
        )))
    ));
}

#[test]
fn falcon_benign_control_session_writes_source_backed_light_state() {
    let mut session = BenignControlSession::<BegodeFalconModel>::default();
    let mut output = Vec::new();

    session.handle(
        SessionInput::Command(DeviceCommand::SetLights(cutout_core::LightState::Off)),
        &mut output,
    );

    assert!(output.iter().any(|item| matches!(
        item,
        SessionOutput::Transport(TransportAction::Write { bytes, .. })
            if bytes.as_slice() == b"E"
    )));
}

#[test]
fn unverified_taillight_control_is_refused_without_writes() {
    let mut session = BenignControlSession::<BegodeFalconModel>::default();
    let mut output = Vec::new();

    session.handle(
        SessionInput::Command(DeviceCommand::SetTaillight(cutout_core::LightState::On)),
        &mut output,
    );

    assert_eq!(
        output,
        vec![SessionOutput::Event(DeviceEvent::ControlRefusal(
            ControlRefusal {
                command: CommandKind::SetTaillight,
                safety_class: SafetyClass::BenignControl,
                reason: ControlRefusalReason::UnsupportedCommand,
            }
        ))]
    );
}

#[test]
fn unverified_acceleration_assist_is_refused_without_writes() {
    let mut session = BenignControlSession::<NosfetAeroModel>::default();
    let mut output = Vec::new();

    session.handle(
        SessionInput::Command(DeviceCommand::SetSetting {
            id: cutout_core::SettingId::AccelerationAssist,
            value: cutout_core::DeviceSettingValue::Boolean(true),
        }),
        &mut output,
    );

    assert_eq!(
        output,
        vec![SessionOutput::Event(DeviceEvent::ControlRefusal(
            ControlRefusal {
                command: CommandKind::SetSetting,
                safety_class: SafetyClass::StationaryOnly,
                reason: ControlRefusalReason::UnsupportedCommand,
            }
        ))]
    );
}

#[test]
fn benign_control_session_preserves_read_requests_and_refuses_unsupported_controls() {
    let mut session = BenignControlSession::<BegodeFalconModel>::default();
    let mut output = Vec::new();

    session.handle(
        SessionInput::Command(DeviceCommand::RequestIdentity),
        &mut output,
    );
    session.handle(SessionInput::Command(DeviceCommand::SoundHorn), &mut output);

    assert!(output.iter().any(|item| matches!(
        item,
        SessionOutput::Transport(TransportAction::Write { bytes, .. })
            if bytes.as_slice() == b"N"
    )));
    assert!(output.iter().any(|item| matches!(
        item,
        SessionOutput::Event(DeviceEvent::ControlRefusal(refusal))
            if refusal.command == CommandKind::SoundHorn
    )));
}

#[test]
fn falcon_read_only_session_writes_identity_request_bytes() {
    let mut session = ReadOnlySession::<BegodeFalconModel>::default();
    let mut output = Vec::new();

    session.handle(
        SessionInput::Command(DeviceCommand::RequestIdentity),
        &mut output,
    );

    assert_eq!(
        output,
        vec![SessionOutput::Transport(TransportAction::Write {
            channel: BEGODE_DATA_CHANNEL,
            bytes: WritePayload::try_from_slice(b"N").expect("fixture payload fits"),
            mode: WriteMode::WithoutResponse,
        })]
    );
}

#[test]
fn falcon_read_only_session_writes_firmware_request_bytes() {
    let mut session = ReadOnlySession::<BegodeFalconModel>::default();
    let mut output = Vec::new();

    session.handle(
        SessionInput::Command(DeviceCommand::RequestFirmwareInfo),
        &mut output,
    );

    assert_eq!(
        output,
        vec![SessionOutput::Transport(TransportAction::Write {
            channel: BEGODE_DATA_CHANNEL,
            bytes: WritePayload::try_from_slice(b"V").expect("fixture payload fits"),
            mode: WriteMode::WithoutResponse,
        })]
    );
}

#[test]
fn falcon_read_only_session_keeps_passive_requests_write_free() {
    let mut session = ReadOnlySession::<BegodeFalconModel>::default();
    let mut output = Vec::new();

    session.handle(
        SessionInput::Command(DeviceCommand::RequestTelemetry),
        &mut output,
    );
    session.handle(
        SessionInput::Command(DeviceCommand::RequestBatteryInfo),
        &mut output,
    );

    assert!(
        output
            .iter()
            .all(|item| !matches!(item, SessionOutput::Transport(_)))
    );
    assert_eq!(
        output,
        vec![SessionOutput::Event(DeviceEvent::read_only_response(
            ReadOnlyResponse::Battery(BatteryReadback::unavailable())
        ))]
    );
}

#[test]
fn generic_vesc_session_reports_unsupported_battery_readback_without_writes() {
    let mut session = ReadOnlySession::<VescGenericModel>::default();
    let mut output = Vec::new();

    session.handle(
        SessionInput::Command(DeviceCommand::RequestBatteryInfo),
        &mut output,
    );

    assert!(
        output
            .iter()
            .all(|item| !matches!(item, SessionOutput::Transport(_)))
    );
    assert_eq!(
        output,
        vec![SessionOutput::Event(DeviceEvent::read_only_response(
            ReadOnlyResponse::Battery(BatteryReadback::unsupported())
        ))]
    );
}

#[test]
fn falcon_read_only_session_reports_unsupported_fault_history_without_writes() {
    let mut session = ReadOnlySession::<BegodeFalconModel>::default();
    let mut output = Vec::new();

    session.handle(
        SessionInput::Command(DeviceCommand::RequestFaultHistory),
        &mut output,
    );

    assert!(
        output
            .iter()
            .all(|item| !matches!(item, SessionOutput::Transport(_)))
    );
    assert_eq!(
        output,
        vec![SessionOutput::Event(DeviceEvent::read_only_response(
            ReadOnlyResponse::FaultHistory(cutout_core::FaultHistoryReadback::unsupported())
        ))]
    );
}

#[test]
fn aero_passive_fault_history_reports_unsupported_fault_history_without_writes() {
    let mut session = ReadOnlySession::<NosfetAeroModel>::default();
    let mut output = Vec::new();

    session.handle(
        SessionInput::Command(DeviceCommand::RequestFaultHistory),
        &mut output,
    );

    assert!(
        output
            .iter()
            .all(|item| !matches!(item, SessionOutput::Transport(_)))
    );
    assert_eq!(
        output,
        vec![SessionOutput::Event(DeviceEvent::read_only_response(
            ReadOnlyResponse::FaultHistory(cutout_core::FaultHistoryReadback::unsupported())
        ))]
    );
}

#[test]
fn read_only_session_reports_unavailable_semantic_readbacks_when_encoder_has_no_request() {
    let mut session = ReadOnlySession::<SilentSemanticReadbackModel>::default();
    let mut output = Vec::new();

    session.handle(
        SessionInput::Command(DeviceCommand::RequestBatteryInfo),
        &mut output,
    );
    session.handle(
        SessionInput::Command(DeviceCommand::RequestFaultHistory),
        &mut output,
    );
    session.handle(
        SessionInput::Command(DeviceCommand::RequestSettings),
        &mut output,
    );

    assert!(
        output
            .iter()
            .all(|item| !matches!(item, SessionOutput::Transport(_)))
    );
    assert_eq!(
        output,
        vec![
            SessionOutput::Event(DeviceEvent::read_only_response(ReadOnlyResponse::Battery(
                BatteryReadback::unavailable()
            ))),
            SessionOutput::Event(DeviceEvent::read_only_response(
                ReadOnlyResponse::FaultHistory(cutout_core::FaultHistoryReadback::unavailable())
            )),
            SessionOutput::Event(DeviceEvent::read_only_response(ReadOnlyResponse::Settings(
                cutout_core::SettingsReadback::unavailable()
            ))),
        ]
    );
}

#[test]
fn aero_passive_settings_reports_unavailable_settings_without_writes() {
    let mut session = ReadOnlySession::<NosfetAeroModel>::default();
    let mut output = Vec::new();

    session.handle(
        SessionInput::Command(DeviceCommand::RequestSettings),
        &mut output,
    );

    assert!(
        output
            .iter()
            .all(|item| !matches!(item, SessionOutput::Transport(_)))
    );
    assert_eq!(
        output,
        vec![SessionOutput::Event(DeviceEvent::read_only_response(
            ReadOnlyResponse::Settings(cutout_core::SettingsReadback::unavailable())
        ))]
    );
}

#[test]
fn aero_passive_battery_reports_unavailable_battery_without_writes() {
    let mut session = ReadOnlySession::<NosfetAeroModel>::default();
    let mut output = Vec::new();

    session.handle(
        SessionInput::Command(DeviceCommand::RequestBatteryInfo),
        &mut output,
    );

    assert!(
        output
            .iter()
            .all(|item| !matches!(item, SessionOutput::Transport(_)))
    );
    assert_eq!(
        output,
        vec![SessionOutput::Event(DeviceEvent::read_only_response(
            ReadOnlyResponse::Battery(BatteryReadback::unavailable())
        ))]
    );
}

#[test]
fn read_only_session_never_emits_transport_for_unsupported_commands() {
    let mut session = ReadOnlySession::<NosfetAeroModel>::default();
    let mut output = Vec::new();

    session.handle(
        SessionInput::Command(DeviceCommand::SetRawMotorCurrent {
            current: cutout_core::PhaseCurrent::from_milliamps(1),
        }),
        &mut output,
    );

    assert!(
        output
            .iter()
            .all(|item| !matches!(item, SessionOutput::Transport(_)))
    );
}

#[cfg(feature = "dangerous-controls")]
#[test]
fn dangerous_control_session_refuses_missing_arm_without_transport() {
    let mut session =
        DangerousControlSession::<TestModel>::new(cutout_core::DangerousActuationPolicy {
            model: TestModel::MODEL,
            max_current: cutout_core::PhaseCurrent::from_milliamps(5_000),
            arm_duration: Duration::from_milliseconds(1_000),
        });
    let mut output = Vec::new();

    session.handle(
        SessionInput::Command(DeviceCommand::SetRawMotorCurrent {
            current: cutout_core::PhaseCurrent::from_milliamps(1_000),
        }),
        &mut output,
    );

    assert!(
        output
            .iter()
            .all(|item| !matches!(item, SessionOutput::Transport(_)))
    );
    assert_eq!(
        output,
        vec![SessionOutput::Event(DeviceEvent::ControlRefusal(
            ControlRefusal {
                command: CommandKind::SetRawMotorCurrent,
                safety_class: SafetyClass::Actuation,
                reason: ControlRefusalReason::MissingArm,
            }
        ))]
    );
}

#[cfg(feature = "dangerous-controls")]
#[test]
fn dangerous_control_session_refuses_expired_arm_without_transport() {
    let policy = cutout_core::DangerousActuationPolicy {
        model: TestModel::MODEL,
        max_current: cutout_core::PhaseCurrent::from_milliamps(5_000),
        arm_duration: Duration::from_milliseconds(1_000),
    };
    let mut session = DangerousControlSession::<TestModel>::new(policy);
    let mut output = Vec::new();

    session.arm(policy.arm(ms(10)));
    session.handle(
        SessionInput::Tick {
            monotonic_ms: ms(1_011),
        },
        &mut output,
    );
    session.handle(
        SessionInput::Command(DeviceCommand::SetRawMotorCurrent {
            current: cutout_core::PhaseCurrent::from_milliamps(1_000),
        }),
        &mut output,
    );

    assert!(
        output
            .iter()
            .all(|item| !matches!(item, SessionOutput::Transport(_)))
    );
    assert!(
        output.contains(&SessionOutput::Event(DeviceEvent::ControlRefusal(
            ControlRefusal {
                command: CommandKind::SetRawMotorCurrent,
                safety_class: SafetyClass::Actuation,
                reason: ControlRefusalReason::ExpiredArm,
            }
        )))
    );
}

#[cfg(feature = "dangerous-controls")]
#[test]
fn dangerous_control_session_refuses_wrong_model_arm_without_transport() {
    let policy = cutout_core::DangerousActuationPolicy {
        model: TestModel::MODEL,
        max_current: cutout_core::PhaseCurrent::from_milliamps(5_000),
        arm_duration: Duration::from_milliseconds(1_000),
    };
    let wrong_model_policy = cutout_core::DangerousActuationPolicy {
        model: "other model",
        max_current: cutout_core::PhaseCurrent::from_milliamps(5_000),
        arm_duration: Duration::from_milliseconds(1_000),
    };
    let mut session = DangerousControlSession::<TestModel>::new(policy);
    let mut output = Vec::new();

    session.arm(wrong_model_policy.arm(ms(10)));
    session.handle(
        SessionInput::Tick {
            monotonic_ms: ms(42),
        },
        &mut output,
    );
    session.handle(
        SessionInput::Command(DeviceCommand::SetRawMotorCurrent {
            current: cutout_core::PhaseCurrent::from_milliamps(1_000),
        }),
        &mut output,
    );

    assert!(
        output
            .iter()
            .all(|item| !matches!(item, SessionOutput::Transport(_)))
    );
    assert!(
        output.contains(&SessionOutput::Event(DeviceEvent::ControlRefusal(
            ControlRefusal {
                command: CommandKind::SetRawMotorCurrent,
                safety_class: SafetyClass::Actuation,
                reason: ControlRefusalReason::WrongModel,
            }
        )))
    );
}

#[cfg(feature = "dangerous-controls")]
#[test]
fn dangerous_control_session_refuses_over_current_without_transport() {
    let policy = cutout_core::DangerousActuationPolicy {
        model: TestModel::MODEL,
        max_current: cutout_core::PhaseCurrent::from_milliamps(5_000),
        arm_duration: Duration::from_milliseconds(1_000),
    };
    let mut session = DangerousControlSession::<TestModel>::new(policy);
    let mut output = Vec::new();

    session.arm(policy.arm(ms(10)));
    session.handle(
        SessionInput::Tick {
            monotonic_ms: ms(42),
        },
        &mut output,
    );
    session.handle(
        SessionInput::Command(DeviceCommand::SetRawMotorCurrent {
            current: cutout_core::PhaseCurrent::from_milliamps(5_001),
        }),
        &mut output,
    );

    assert!(
        output
            .iter()
            .all(|item| !matches!(item, SessionOutput::Transport(_)))
    );
    assert!(
        output.contains(&SessionOutput::Event(DeviceEvent::ControlRefusal(
            ControlRefusal {
                command: CommandKind::SetRawMotorCurrent,
                safety_class: SafetyClass::Actuation,
                reason: ControlRefusalReason::CurrentLimitExceeded,
            }
        )))
    );
}
