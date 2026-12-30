//! End-to-end live detection, session creation, collision, subscription, and PEVCAP
//! integration proofs for registered read-only catalog PEV protocols.

use cutout_core::{
    ConnectionReadiness, CutoutSessionState, GattChannel, GattFingerprint, GattRoles,
    MonotonicTimestamp, OwnedSessionInput, ProtocolFamily, ProtocolId,
    VehicleClassificationRequirement, VehicleKind, VerificationStatus,
};
use cutout_protocols::{
    BACKFIRE_SERVICE_CHANNEL, BACKFIRE_TELEMETRY_CHANNEL, BEGODE_FRAME_LEN, CatalogProtocolSession,
    DeviceConnectionSession, DeviceDetectionEvent, DeviceDetectionSession, DeviceSession,
    NORDIC_UART_NOTIFY_CHANNEL, NORDIC_UART_SERVICE_CHANNEL, ProtocolFamilyState,
    discovery_subscription_channels,
    protocols::{
        ReadOnlyProtocolCodec,
        bms::{
            ennoid::{ENNOID_NOTIFY_CHANNEL, ENNOID_SERVICE_CHANNEL, VESC_COMM_BMS_GET_VALUES},
            jbd::{JBD_NOTIFY_CHANNEL, JBD_SERVICE_CHANNEL},
        },
        kingsong::{KINGSONG_DATA_CHANNEL, KINGSONG_SERVICE_CHANNEL},
        shimano_steps::{SHIMANO_STEPS_NOTIFY_CHANNEL, SHIMANO_STEPS_SERVICE_CHANNEL},
        stark_varg::{
            STARK_BATTERY_SERVICE, STARK_DRIVE_SERVICE, STARK_SOC_CHANNEL, STARK_SPEED_RPM_CHANNEL,
            STARK_STATUS_CHANNEL, STARK_STATUS_SERVICE,
        },
        tuya_ble::{TUYA_A201_NOTIFY_CHANNEL, TUYA_FD50_NOTIFY_CHANNEL, TuyaBleTransportCodec},
        vesc_float::{
            FLOAT_CMD_GET_RTDATA, FLOAT_PACKAGE_INTERFACE_ID, VESC_COMM_CUSTOM_APP_DATA,
            VESC_FLOAT_NOTIFY_CHANNEL, VESC_FLOAT_SERVICE_CHANNEL, encode_vesc_frame,
        },
        xbot::{XBOT_NOTIFY_CHANNEL, XBOT_SERVICE_CHANNEL, XBOT_VARIANT3_XOR_KEY},
        zydtech::{ZYDTECH_NOTIFY_CHANNEL, ZYDTECH_SERVICE_CHANNEL},
    },
};

const ZYDTECH_GOLDEN_EPF1: [u8; 25] = [
    0xaf, 0x00, 0x19, 0x01, 0x02, 0x30, 0x00, 0x00, 0x00, 0x00, 0x01, 0x70, 0x00, 0x00, 0x18, 0x00,
    0x01, 0x10, 0x00, 0x01, 0x10, 0x0c, 0x02, 0x06, 0x0c,
];

fn jbd_checksum(data: &[u8]) -> u16 {
    let sum = data
        .iter()
        .fold(0_u16, |acc, &byte| acc.wrapping_add(u16::from(byte)));
    0_u16.wrapping_sub(sum)
}

const BACKFIRE_FRAME: [u8; 25] =
    hex_literal::hex!("ac001901014600000000b8a700070000000100036e8000f488");

const BEGODE_LIVE_A: [u8; BEGODE_FRAME_LEN] =
    hex_literal::hex!("55aa17750538007602eefb64f4941481000900185a5a5a5a");

const VESC_VALUES: [u8; 28] = [
    2, 23, 50, 0, 2, 161, 138, 0, 0, 0, 0, 0, 4, 0, 0, 3, 221, 1, 119, 255, 255, 170, 43, 0, 20,
    45, 58, 3,
];

fn notify_fp(service: GattChannel, characteristic: GattChannel) -> GattFingerprint {
    GattFingerprint {
        service,
        characteristic,
        roles: GattRoles::empty().with_notify(),
        verification: VerificationStatus::SourceVerified,
    }
}

fn kingsong_live_a9_frame() -> [u8; 20] {
    let mut frame = [0_u8; 20];
    frame[0] = 0xaa;
    frame[1] = 0x55;
    // 67.20 V (6720 cV LE)
    frame[2..4].copy_from_slice(&6720_u16.to_le_bytes());
    // 24.50 km/h (2450 ckm/h LE)
    frame[4..6].copy_from_slice(&2450_u16.to_le_bytes());
    // Odometer 12345 m (high16, low16 LE)
    frame[6..8].copy_from_slice(&0_u16.to_le_bytes());
    frame[8..10].copy_from_slice(&12_345_u16.to_le_bytes());
    // Current 12.50 A
    frame[10..12].copy_from_slice(&1250_u16.to_le_bytes());
    // Temp 34.50 C
    frame[12..14].copy_from_slice(&3450_u16.to_le_bytes());
    frame[16] = 0xa9;
    frame[17] = 0x14;
    frame[18] = 0x5a;
    frame[19] = 0x5a;
    frame
}

fn jbd_basic_info_frame() -> Vec<u8> {
    let mut body = vec![0_u8; 23];
    body[0..2].copy_from_slice(&5040_u16.to_be_bytes()); // 50.40 V
    body[2..4].copy_from_slice(&(-500_i16).to_be_bytes()); // -5.00 A (discharge)
    body[4..6].copy_from_slice(&1200_u16.to_be_bytes()); // 12.00 Ah
    body[6..8].copy_from_slice(&1500_u16.to_be_bytes()); // 15.00 Ah
    body[19] = 80; // 80% SOC
    body[21] = 14; // 14S
    body[22] = 0; // 0 NTCs
    let mut frame = vec![0xdd, 0x03, 0x00, 23];
    frame.extend_from_slice(&body);
    let checksum = jbd_checksum(&frame[2..]);
    frame.extend_from_slice(&checksum.to_be_bytes());
    frame.push(0x77);
    frame
}

fn ennoid_bms_frame() -> Vec<u8> {
    let mut payload = vec![VESC_COMM_BMS_GET_VALUES];
    for scaled in [
        75_600_000_i32,  // v_tot (75.6 V * 1e6)
        0_i32,           // v_charge
        -12_500_000_i32, // i_in (-12.5 A discharge * 1e6)
        0_i32,           // i_in_ic
        1_200_i32,       // ah_cnt
        90_000_i32,      // wh_cnt
    ] {
        payload.extend_from_slice(&scaled.to_be_bytes());
    }
    payload.push(2); // 2 cells
    payload.extend_from_slice(&4200_i16.to_be_bytes());
    payload.extend_from_slice(&4195_i16.to_be_bytes());
    payload.extend(core::iter::repeat_n(0_u8, 2)); // per-cell balancing flags
    payload.push(1); // 1 temp
    payload.extend_from_slice(&3150_i16.to_be_bytes()); // 31.50 C
    payload.extend_from_slice(&2800_i16.to_be_bytes()); // temp_ic
    payload.extend_from_slice(&2700_i16.to_be_bytes()); // temp_pcb
    payload.extend_from_slice(&4500_i16.to_be_bytes()); // hum_pcb
    payload.extend_from_slice(&3150_i16.to_be_bytes()); // temp_cells_max
    payload.extend_from_slice(&850_i16.to_be_bytes()); // 85% SOC (0.85 * 1e3)
    payload.extend_from_slice(&980_i16.to_be_bytes()); // 98% SOH (0.98 * 1e3)
    encode_vesc_frame(&payload).expect("encode ennoid frame")
}

fn vesc_float_info_frame() -> Vec<u8> {
    use cutout_protocols::VESC_COMM_CUSTOM_APP_DATA;
    use cutout_protocols::protocols::vesc_float::{FLOAT_CMD_GET_INFO, FLOAT_PACKAGE_INTERFACE_ID};
    // Real Float package INFO v1: version_tenths=20 (v2.0), build=1, led_type=2 (external module).
    let body = vec![
        VESC_COMM_CUSTOM_APP_DATA,
        FLOAT_PACKAGE_INTERFACE_ID,
        FLOAT_CMD_GET_INFO,
        20,
        1,
        2,
    ];
    encode_vesc_frame(&body).expect("encode float info")
}

fn vesc_float_rtdata_frame() -> Vec<u8> {
    let mut body = vec![
        VESC_COMM_CUSTOM_APP_DATA,
        FLOAT_PACKAGE_INTERFACE_ID,
        FLOAT_CMD_GET_RTDATA,
    ];
    // pid_value, pitch_angle, roll_angle
    for val in [1.5_f32, -0.3_f32, 0.0_f32] {
        body.extend_from_slice(&val.to_be_bytes());
    }
    body.push((2 << 4) | 1); // sat=TILTBACK_NONE, state=RUNNING
    body.push(2); // switch_compat=BOTH
    // adc1, adc2, setpoint, atr, braketilt, torquetilt, turntilt, inputtilt,
    // true_pitch, atr_filtered_current, acc_diff, booster, motor_current, throttle
    for val in [
        3.1_f32, 3.2_f32, 0.2_f32, 0.5_f32, 0.0_f32, 0.1_f32, 0.0_f32, 0.0_f32, 0.4_f32, 4.0_f32,
        0.0_f32, 0.0_f32, 24.5_f32, 0.0_f32,
    ] {
        body.extend_from_slice(&val.to_be_bytes());
    }
    encode_vesc_frame(&body).expect("encode float rtdata")
}

#[test]
fn kingsong_split_ble_chunks_resolve_through_connection_session_into_live_telemetry() {
    let mut connection = DeviceConnectionSession::default();
    connection.begin_attempt("ks-18xl".to_owned(), MonotonicTimestamp::new(100));
    let token = connection
        .snapshot()
        .connection
        .token
        .expect("attempt token");
    connection.session_state_mut().connection.connected(&token);

    let gatt = [notify_fp(KINGSONG_SERVICE_CHANNEL, KINGSONG_DATA_CHANNEL)];
    let _ = connection.observe_for_attempt(&token, DeviceDetectionEvent::Gatt { gatt: &gatt });

    let frame = kingsong_live_a9_frame();
    // Split 20-byte frame across two 10-byte BLE notifications.
    let first = connection
        .observe_for_attempt(
            &token,
            DeviceDetectionEvent::NotificationOnChannel {
                channel: KINGSONG_DATA_CHANNEL,
                service: Some(KINGSONG_SERVICE_CHANNEL),
                bytes: &frame[..10],
            },
        )
        .expect("current attempt");
    assert_eq!(first.protocol, ProtocolFamilyState::Unknown);

    let second = connection
        .observe_for_attempt(
            &token,
            DeviceDetectionEvent::NotificationOnChannel {
                channel: KINGSONG_DATA_CHANNEL,
                service: Some(KINGSONG_SERVICE_CHANNEL),
                bytes: &frame[10..],
            },
        )
        .expect("current attempt");
    assert_eq!(
        second.protocol,
        ProtocolFamilyState::Catalog(ProtocolId::KINGSONG)
    );

    connection.resolve(&token, false, MonotonicTimestamp::new(120));
    let snapshot = connection.snapshot();
    assert_eq!(snapshot.connection.readiness, ConnectionReadiness::Verified);
    let identity = snapshot.identity.expect("verified identity");
    assert_eq!(
        identity.protocol,
        ProtocolFamily::Catalog(ProtocolId::KINGSONG)
    );
    assert_eq!(identity.vehicle_kind(), VehicleKind::ElectricUnicycle);

    let link_step = connection
        .ingest(
            &token,
            &OwnedSessionInput::LinkUp {
                monotonic_ms: MonotonicTimestamp::new(130),
                max_write_len: None,
            },
        )
        .expect("link step");
    assert!(link_step.telemetry.voltage.is_none());

    // Live ingress passes ONLY chunk 2 (never needing the entire frame re-sent after LinkUp).
    let step = connection
        .ingest(
            &token,
            &OwnedSessionInput::Notification {
                channel: KINGSONG_DATA_CHANNEL,
                service: Some(KINGSONG_SERVICE_CHANNEL),
                bytes: frame[10..].to_vec(),
                monotonic_ms: MonotonicTimestamp::new(140),
            },
        )
        .expect("verified session step");
    assert_eq!(
        step.telemetry.voltage.as_ref().map(|v| v.value),
        Some(cutout_core::Voltage::from_millivolts(67_200))
    );
}

#[test]
fn shared_f1f0_distinguishes_zydtech_and_backfire_cleanly() {
    let gatt = [notify_fp(ZYDTECH_SERVICE_CHANNEL, ZYDTECH_NOTIFY_CHANNEL)];
    assert_eq!(ZYDTECH_SERVICE_CHANNEL, BACKFIRE_SERVICE_CHANNEL);
    assert_eq!(ZYDTECH_NOTIFY_CHANNEL, BACKFIRE_TELEMETRY_CHANNEL);

    // Zydtech frame admits zydtech-epf1, never Backfire.
    let mut state_zyd = CutoutSessionState::default();
    let mut detector_zyd = DeviceDetectionSession::new();
    let _ = detector_zyd.observe(&mut state_zyd, DeviceDetectionEvent::Gatt { gatt: &gatt });
    let res_zyd = detector_zyd.observe(
        &mut state_zyd,
        DeviceDetectionEvent::NotificationOnChannel {
            channel: ZYDTECH_NOTIFY_CHANNEL,
            service: Some(ZYDTECH_SERVICE_CHANNEL),
            bytes: &ZYDTECH_GOLDEN_EPF1,
        },
    );
    assert_eq!(
        res_zyd.protocol,
        ProtocolFamilyState::Catalog(ProtocolId::ZYDTECH_EPF1)
    );
    let device_zyd = DeviceSession::from_detection(&res_zyd).expect("zydtech device session");
    assert_eq!(device_zyd.identity().vehicle_kind(), VehicleKind::Scooter);

    // Backfire frame admits Backfire, never zydtech-epf1.
    let mut state_bf = CutoutSessionState::default();
    let mut detector_bf = DeviceDetectionSession::new();
    let _ = detector_bf.observe(&mut state_bf, DeviceDetectionEvent::Gatt { gatt: &gatt });
    let res_bf = detector_bf.observe(
        &mut state_bf,
        DeviceDetectionEvent::NotificationOnChannel {
            channel: BACKFIRE_TELEMETRY_CHANNEL,
            service: Some(BACKFIRE_SERVICE_CHANNEL),
            bytes: &BACKFIRE_FRAME,
        },
    );
    assert_eq!(res_bf.protocol, ProtocolFamilyState::Backfire);
}

#[test]
fn jbd_stark_shimano_and_ennoid_resolve_through_device_detection_and_session() {
    // 1. JBD Smart BMS (StandaloneBms -> VehicleKind::Unknown)
    let mut state = CutoutSessionState::default();
    let mut detector = DeviceDetectionSession::new();
    let jbd_gatt = [notify_fp(JBD_SERVICE_CHANNEL, JBD_NOTIFY_CHANNEL)];
    let _ = detector.observe(&mut state, DeviceDetectionEvent::Gatt { gatt: &jbd_gatt });
    let res = detector.observe(
        &mut state,
        DeviceDetectionEvent::NotificationOnChannel {
            channel: JBD_NOTIFY_CHANNEL,
            service: Some(JBD_SERVICE_CHANNEL),
            bytes: &jbd_basic_info_frame(),
        },
    );
    assert_eq!(
        res.protocol,
        ProtocolFamilyState::Catalog(ProtocolId::JBD_BMS)
    );
    let jbd_session = DeviceSession::from_detection(&res).expect("jbd session");
    assert_eq!(jbd_session.identity().vehicle_kind(), VehicleKind::Unknown);

    // 2. Stark VARG E-Moto requires cross-characteristic corroboration (SOC + Speed/RPM or Status)
    let mut state = CutoutSessionState::default();
    let mut detector = DeviceDetectionSession::new();
    let stark_gatt = [
        notify_fp(STARK_BATTERY_SERVICE, STARK_SOC_CHANNEL),
        notify_fp(STARK_DRIVE_SERVICE, STARK_SPEED_RPM_CHANNEL),
        notify_fp(STARK_STATUS_SERVICE, STARK_STATUS_CHANNEL),
    ];
    let _ = detector.observe(&mut state, DeviceDetectionEvent::Gatt { gatt: &stark_gatt });
    let mut stark_speed_rpm = [0_u8; 4];
    stark_speed_rpm[0..2].copy_from_slice(&320_i16.to_le_bytes());
    stark_speed_rpm[2..4].copy_from_slice(&1000_i16.to_le_bytes());
    let uncorroborated = detector.observe(
        &mut state,
        DeviceDetectionEvent::NotificationOnChannel {
            channel: STARK_SPEED_RPM_CHANNEL,
            service: Some(STARK_DRIVE_SERVICE),
            bytes: &stark_speed_rpm,
        },
    );
    assert_eq!(uncorroborated.protocol, ProtocolFamilyState::Unknown);

    let res = detector.observe(
        &mut state,
        DeviceDetectionEvent::NotificationOnChannel {
            channel: STARK_SOC_CHANNEL,
            service: Some(STARK_BATTERY_SERVICE),
            bytes: &850_u16.to_le_bytes(),
        },
    );
    assert_eq!(
        res.protocol,
        ProtocolFamilyState::Catalog(ProtocolId::STARK_VARG)
    );
    let stark_session = DeviceSession::from_detection(&res).expect("stark session");
    assert_eq!(
        stark_session.identity().protocol,
        ProtocolFamily::Catalog(ProtocolId::STARK_VARG)
    );

    // 3. ENNOID VESC-BMS on NUS (0x60 COMM_BMS_GET_VALUES does not collide with standard VESC)
    let mut state = CutoutSessionState::default();
    let mut detector = DeviceDetectionSession::new();
    let nus_gatt = [notify_fp(ENNOID_SERVICE_CHANNEL, ENNOID_NOTIFY_CHANNEL)];
    let _ = detector.observe(&mut state, DeviceDetectionEvent::Gatt { gatt: &nus_gatt });
    let res = detector.observe(
        &mut state,
        DeviceDetectionEvent::NotificationOnChannel {
            channel: ENNOID_NOTIFY_CHANNEL,
            service: Some(ENNOID_SERVICE_CHANNEL),
            bytes: &ennoid_bms_frame(),
        },
    );
    assert_eq!(
        res.protocol,
        ProtocolFamilyState::Catalog(ProtocolId::ENNOID_VESC_BMS)
    );
}

#[test]
fn stark_varg_soc_plus_status_and_jikong_passive_cell_status_resolve() {
    use cutout_protocols::protocols::bms::jikong::{
        JIKONG_DATA_CHANNEL, JIKONG_FRAME_CELL_STATUS, JIKONG_RX_FRAME_LEN, JIKONG_SERVICE_CHANNEL,
    };

    // Stark VARG SOC + 18-byte Status (without Speed/RPM) corroborates and resolves.
    let mut state2 = CutoutSessionState::default();
    let mut detector2 = DeviceDetectionSession::new();
    let stark_gatt = [
        notify_fp(STARK_BATTERY_SERVICE, STARK_SOC_CHANNEL),
        notify_fp(STARK_DRIVE_SERVICE, STARK_SPEED_RPM_CHANNEL),
        notify_fp(STARK_STATUS_SERVICE, STARK_STATUS_CHANNEL),
    ];
    let _ = detector2.observe(
        &mut state2,
        DeviceDetectionEvent::Gatt { gatt: &stark_gatt },
    );
    let soc_first = detector2.observe(
        &mut state2,
        DeviceDetectionEvent::NotificationOnChannel {
            channel: STARK_SOC_CHANNEL,
            service: Some(STARK_BATTERY_SERVICE),
            bytes: &850_u16.to_le_bytes(),
        },
    );
    assert_eq!(soc_first.protocol, ProtocolFamilyState::Unknown);
    let mut status_bytes = [0_u8; 18];
    status_bytes[10] = 1;
    let status_second = detector2.observe(
        &mut state2,
        DeviceDetectionEvent::NotificationOnChannel {
            channel: STARK_STATUS_CHANNEL,
            service: Some(STARK_STATUS_SERVICE),
            bytes: &status_bytes,
        },
    );
    assert_eq!(
        status_second.protocol,
        ProtocolFamilyState::Catalog(ProtocolId::STARK_VARG)
    );

    // Jikong JK02 passive 0x02 cell-status frame resolves jikong-bms before 0x03 DeviceInfo.
    let mut jk_state = CutoutSessionState::default();
    let mut jk_detector = DeviceDetectionSession::new();
    let jk_gatt = [notify_fp(JIKONG_SERVICE_CHANNEL, JIKONG_DATA_CHANNEL)];
    let _ = jk_detector.observe(&mut jk_state, DeviceDetectionEvent::Gatt { gatt: &jk_gatt });
    let mut jk_frame = [0_u8; JIKONG_RX_FRAME_LEN];
    jk_frame[0..4].copy_from_slice(&[0x55, 0xaa, 0xeb, 0x90]);
    jk_frame[4] = JIKONG_FRAME_CELL_STATUS;
    jk_frame[299] = jk_frame[..299].iter().fold(0_u8, |a, &b| a.wrapping_add(b));
    let jk_res = jk_detector.observe(
        &mut jk_state,
        DeviceDetectionEvent::NotificationOnChannel {
            channel: JIKONG_DATA_CHANNEL,
            service: Some(JIKONG_SERVICE_CHANNEL),
            bytes: &jk_frame,
        },
    );
    assert_eq!(
        jk_res.protocol,
        ProtocolFamilyState::Catalog(ProtocolId::JIKONG_BMS)
    );
}

#[test]
fn shimano_steps_requires_two_frame_corroboration_before_resolving() {
    let mut state = CutoutSessionState::default();
    let mut detector = DeviceDetectionSession::new();
    let shimano_gatt = [notify_fp(
        SHIMANO_STEPS_SERVICE_CHANNEL,
        SHIMANO_STEPS_NOTIFY_CHANNEL,
    )];
    let _ = detector.observe(
        &mut state,
        DeviceDetectionEvent::Gatt {
            gatt: &shimano_gatt,
        },
    );
    let mut shimano_frame = [0_u8; 10];
    shimano_frame[1] = 2; // Trail
    shimano_frame[2..4].copy_from_slice(&234_u16.to_le_bytes());
    shimano_frame[4] = 3;
    shimano_frame[5] = 78;
    let first_shimano = detector.observe(
        &mut state,
        DeviceDetectionEvent::NotificationOnChannel {
            channel: SHIMANO_STEPS_NOTIFY_CHANNEL,
            service: Some(SHIMANO_STEPS_SERVICE_CHANNEL),
            bytes: &shimano_frame,
        },
    );
    assert_eq!(first_shimano.protocol, ProtocolFamilyState::Unknown);
    let res = detector.observe(
        &mut state,
        DeviceDetectionEvent::NotificationOnChannel {
            channel: SHIMANO_STEPS_NOTIFY_CHANNEL,
            service: Some(SHIMANO_STEPS_SERVICE_CHANNEL),
            bytes: &shimano_frame,
        },
    );
    assert_eq!(
        res.protocol,
        ProtocolFamilyState::Catalog(ProtocolId::SHIMANO_STEPS)
    );
    let shimano_session = DeviceSession::from_detection(&res).expect("shimano session");
    assert_eq!(
        shimano_session.identity().vehicle_kind(),
        VehicleKind::Ebike
    );
}

#[test]
fn vesc_plus_vesc_float_remains_vesc_without_false_conflict() {
    let mut state = CutoutSessionState::default();
    let mut detector = DeviceDetectionSession::new();
    let nus_gatt = [notify_fp(
        NORDIC_UART_SERVICE_CHANNEL,
        NORDIC_UART_NOTIFY_CHANNEL,
    )];
    let _ = detector.observe(&mut state, DeviceDetectionEvent::Gatt { gatt: &nus_gatt });

    let first = detector.observe(
        &mut state,
        DeviceDetectionEvent::NotificationOnChannel {
            channel: NORDIC_UART_NOTIFY_CHANNEL,
            service: Some(NORDIC_UART_SERVICE_CHANNEL),
            bytes: &VESC_VALUES,
        },
    );
    assert_eq!(first.protocol, ProtocolFamilyState::Vesc);

    let second = detector.observe(
        &mut state,
        DeviceDetectionEvent::NotificationOnChannel {
            channel: VESC_FLOAT_NOTIFY_CHANNEL,
            service: Some(VESC_FLOAT_SERVICE_CHANNEL),
            bytes: &vesc_float_rtdata_frame(),
        },
    );
    assert_eq!(second.protocol, ProtocolFamilyState::Vesc);
}

#[test]
fn catalog_detection_fails_closed_without_channel_across_rediscovery_and_on_conflict() {
    let ks_frame = kingsong_live_a9_frame();

    // 1. Channel-less Notification never admits catalog protocols.
    let mut state = CutoutSessionState::default();
    let mut detector = DeviceDetectionSession::new();
    let gatt = [notify_fp(KINGSONG_SERVICE_CHANNEL, KINGSONG_DATA_CHANNEL)];
    let _ = detector.observe(&mut state, DeviceDetectionEvent::Gatt { gatt: &gatt });
    let res = detector.observe(
        &mut state,
        DeviceDetectionEvent::Notification { bytes: &ks_frame },
    );
    assert_eq!(res.protocol, ProtocolFamilyState::Unknown);

    // 2. GATT rediscovery retires buffered half-frame probes so split halves cannot combine.
    let _ = detector.observe(
        &mut state,
        DeviceDetectionEvent::NotificationOnChannel {
            channel: KINGSONG_DATA_CHANNEL,
            service: Some(KINGSONG_SERVICE_CHANNEL),
            bytes: &ks_frame[..10],
        },
    );
    let _ = detector.observe(&mut state, DeviceDetectionEvent::Gatt { gatt: &gatt });
    let after_rediscovery = detector.observe(
        &mut state,
        DeviceDetectionEvent::NotificationOnChannel {
            channel: KINGSONG_DATA_CHANNEL,
            service: Some(KINGSONG_SERVICE_CHANNEL),
            bytes: &ks_frame[10..],
        },
    );
    assert_eq!(after_rediscovery.protocol, ProtocolFamilyState::Unknown);

    // 3. Contradictory wire evidence (KingSong followed by Begode) transitions to Conflict.
    let resolved = detector.observe(
        &mut state,
        DeviceDetectionEvent::NotificationOnChannel {
            channel: KINGSONG_DATA_CHANNEL,
            service: Some(KINGSONG_SERVICE_CHANNEL),
            bytes: &ks_frame,
        },
    );
    assert_eq!(
        resolved.protocol,
        ProtocolFamilyState::Catalog(ProtocolId::KINGSONG)
    );
    let conflict = detector.observe(
        &mut state,
        DeviceDetectionEvent::NotificationOnChannel {
            channel: KINGSONG_DATA_CHANNEL,
            service: Some(KINGSONG_SERVICE_CHANNEL),
            bytes: &BEGODE_LIVE_A,
        },
    );
    assert_eq!(conflict.protocol, ProtocolFamilyState::Conflict);
    assert!(DeviceSession::from_detection(&conflict).is_none());
}

#[test]
fn discovery_subscription_channels_includes_pinned_catalog_notify_bindings() {
    let jbd = notify_fp(JBD_SERVICE_CHANNEL, JBD_NOTIFY_CHANNEL);
    let shimano = notify_fp(SHIMANO_STEPS_SERVICE_CHANNEL, SHIMANO_STEPS_NOTIFY_CHANNEL);
    let indicate_only_jbd = GattFingerprint {
        service: JBD_SERVICE_CHANNEL,
        characteristic: JBD_NOTIFY_CHANNEL,
        roles: GattRoles::empty().with_indicate(),
        verification: VerificationStatus::SourceVerified,
    };

    assert_eq!(
        discovery_subscription_channels(&[indicate_only_jbd]),
        Vec::new()
    );
    let subscribed = discovery_subscription_channels(&[jbd, shimano]);
    assert_eq!(
        subscribed,
        vec![JBD_NOTIFY_CHANNEL, SHIMANO_STEPS_NOTIFY_CHANNEL]
    );
}

#[test]
fn unknown_vehicle_kind_catalog_protocol_supports_user_classification_selection() {
    let mut connection = DeviceConnectionSession::default();
    connection.begin_attempt("jbd-pack".to_owned(), MonotonicTimestamp::new(10));
    let token = connection.snapshot().connection.token.expect("token");
    connection.session_state_mut().connection.connected(&token);
    let gatt = [notify_fp(JBD_SERVICE_CHANNEL, JBD_NOTIFY_CHANNEL)];
    let _ = connection.observe_for_attempt(&token, DeviceDetectionEvent::Gatt { gatt: &gatt });
    let _ = connection.observe_for_attempt(
        &token,
        DeviceDetectionEvent::NotificationOnChannel {
            channel: JBD_NOTIFY_CHANNEL,
            service: Some(JBD_SERVICE_CHANNEL),
            bytes: &jbd_basic_info_frame(),
        },
    );
    connection.resolve(&token, false, MonotonicTimestamp::new(20));

    let unresolved_kind = connection.snapshot().identity.expect("jbd identity");
    assert_eq!(unresolved_kind.vehicle_kind(), VehicleKind::Unknown);
    assert_eq!(
        unresolved_kind.classification_requirement,
        VehicleClassificationRequirement::UserSelectionRequired
    );
    let selection = connection
        .prepare_vehicle_kind_selection(&token, VehicleKind::Ebike)
        .expect("unknown-kind catalog protocol must accept user classification");
    assert!(connection.apply_vehicle_kind_selection(selection));
    let resolved_kind = connection.snapshot().identity.expect("resolved identity");
    assert_eq!(resolved_kind.vehicle_kind(), VehicleKind::Ebike);
    assert_eq!(
        resolved_kind.classification_requirement,
        VehicleClassificationRequirement::Resolved
    );

    // Protocols with an inherent VehicleKind (like KingSong EUC) reject user overrides.
    let mut ks_conn = DeviceConnectionSession::default();
    ks_conn.begin_attempt("ks-unit".to_owned(), MonotonicTimestamp::new(10));
    let ks_token = ks_conn.snapshot().connection.token.expect("ks token");
    ks_conn.session_state_mut().connection.connected(&ks_token);
    let ks_gatt = [notify_fp(KINGSONG_SERVICE_CHANNEL, KINGSONG_DATA_CHANNEL)];
    let _ = ks_conn.observe_for_attempt(&ks_token, DeviceDetectionEvent::Gatt { gatt: &ks_gatt });
    let _ = ks_conn.observe_for_attempt(
        &ks_token,
        DeviceDetectionEvent::NotificationOnChannel {
            channel: KINGSONG_DATA_CHANNEL,
            service: Some(KINGSONG_SERVICE_CHANNEL),
            bytes: &kingsong_live_a9_frame(),
        },
    );
    ks_conn.resolve(&ks_token, false, MonotonicTimestamp::new(20));
    assert_eq!(
        ks_conn
            .snapshot()
            .identity
            .expect("ks identity")
            .classification_requirement,
        VehicleClassificationRequirement::Resolved
    );
    assert!(
        ks_conn
            .prepare_vehicle_kind_selection(&ks_token, VehicleKind::Scooter)
            .is_none()
    );
}

#[test]
fn xbot_catalog_session_decodes_variant3_xor_frames_and_tuya_subscribes_both_channels() {
    let mut raw = [0x55, 0xaa, 0x04, 0x20, 0x61, 0x06, 0x18, 0x10, 0x00, 0x00];
    let sum: u16 = raw[2..8].iter().map(|&b| u16::from(b)).sum();
    raw[8..10].copy_from_slice(&(!sum).to_le_bytes());
    let xor_bytes: Vec<u8> = raw.iter().map(|&b| b ^ XBOT_VARIANT3_XOR_KEY).collect();

    let mut session = CatalogProtocolSession::by_id("xbot-v3").expect("xbot catalog session");
    let _ = session.ingest_checked(&OwnedSessionInput::Notification {
        channel: XBOT_NOTIFY_CHANNEL,
        service: Some(XBOT_SERVICE_CHANNEL),
        bytes: xor_bytes,
        monotonic_ms: MonotonicTimestamp::new(50),
    });
    assert_eq!(
        session.current_snapshot().voltage.map(|v| v.value),
        Some(cutout_core::Voltage::from_millivolts(41_200))
    );

    let tuya = TuyaBleTransportCodec::default();
    assert_eq!(
        tuya.subscribe_channels(),
        &[TUYA_FD50_NOTIFY_CHANNEL, TUYA_A201_NOTIFY_CHANNEL]
    );
}

#[test]
fn paired_gatt_bindings_coexistence_and_link_up_filtering_work_without_conflicts() {
    use cutout_core::TransportAction;
    use cutout_protocols::protocols::{
        ble_cycling::{
            BLE_CPS_MEASUREMENT_CHANNEL, BLE_CSC_MEASUREMENT_CHANNEL, BLE_CSC_SERVICE_CHANNEL,
        },
        fiido::{FIIDO_ADULT_SERVICE_CHANNEL, FIIDO_AIR_NOTIFY_CHANNEL},
        find_protocol_descriptor,
    };

    // 1. Multi-profile descriptors reject mismatched service/channel Cartesian combinations.
    let fiido = find_protocol_descriptor("fiido-ebike").expect("fiido descriptor");
    assert!(!fiido.allows_notify_pair(FIIDO_ADULT_SERVICE_CHANNEL, FIIDO_AIR_NOTIFY_CHANNEL));

    // 2. LinkUp filters multi-service Subscribe actions to channels actually exposed by GATT.
    let mut ble_conn = DeviceConnectionSession::default();
    ble_conn.begin_attempt("csc-only".to_owned(), MonotonicTimestamp::new(10));
    let csc_token = ble_conn.snapshot().connection.token.expect("csc token");
    ble_conn
        .session_state_mut()
        .connection
        .connected(&csc_token);
    let csc_only_gatt = [notify_fp(
        BLE_CSC_SERVICE_CHANNEL,
        BLE_CSC_MEASUREMENT_CHANNEL,
    )];
    let _ = ble_conn.observe_for_attempt(
        &csc_token,
        DeviceDetectionEvent::Gatt {
            gatt: &csc_only_gatt,
        },
    );
    // Two 7-byte CSC wheel measurements establish wheel delta speed and resolve ble-cycling-sensors.
    let csc_1 = [0x01, 1, 0, 0, 0, 0, 4];
    let csc_2 = [0x01, 2, 0, 0, 0, 0, 8];
    let first_csc = ble_conn
        .observe_for_attempt(
            &csc_token,
            DeviceDetectionEvent::NotificationOnChannel {
                channel: BLE_CSC_MEASUREMENT_CHANNEL,
                service: Some(BLE_CSC_SERVICE_CHANNEL),
                bytes: &csc_1,
            },
        )
        .expect("first csc observation");
    assert_eq!(first_csc.protocol, ProtocolFamilyState::Unknown);
    let csc_res = ble_conn
        .observe_for_attempt(
            &csc_token,
            DeviceDetectionEvent::NotificationOnChannel {
                channel: BLE_CSC_MEASUREMENT_CHANNEL,
                service: Some(BLE_CSC_SERVICE_CHANNEL),
                bytes: &csc_2,
            },
        )
        .expect("csc detection");
    assert_eq!(
        csc_res.protocol,
        ProtocolFamilyState::Catalog(ProtocolId::BLE_CYCLING_SENSORS)
    );
    ble_conn.resolve(&csc_token, false, MonotonicTimestamp::new(20));
    let link_step = ble_conn
        .ingest(
            &csc_token,
            &OwnedSessionInput::LinkUp {
                monotonic_ms: MonotonicTimestamp::new(30),
                max_write_len: None,
            },
        )
        .expect("link up step");
    let subscribed: Vec<GattChannel> = link_step
        .result
        .outputs
        .iter()
        .filter_map(|out| match out {
            cutout_core::SessionOutput::Transport(TransportAction::Subscribe { channel }) => {
                Some(*channel)
            }
            _ => None,
        })
        .collect();
    assert_eq!(subscribed, vec![BLE_CSC_MEASUREMENT_CHANNEL]);
    assert!(!subscribed.contains(&BLE_CPS_MEASUREMENT_CHANNEL));
}

#[test]
fn vesc_float_before_vesc_promotes_without_conflict() {
    use cutout_core::{ProtocolSession, SessionInput, SessionOutput};
    use cutout_protocols::GenericReadOnlySession;
    use cutout_protocols::protocols::vesc_float::{
        FloatMessage, VescFloatCodec, decode_float_payload,
    };

    let rt_frame = vesc_float_rtdata_frame();
    let rt_payload = &rt_frame[2..rt_frame.len() - 3];
    let Some(FloatMessage::Realtime(rt)) = decode_float_payload(rt_payload) else {
        panic!("expected decoded VESC Float realtime message");
    };
    assert_eq!(rt.motor_current_a, Some(24.5));
    let mut positive_session = GenericReadOnlySession::<VescFloatCodec>::default();
    let mut positive_out = Vec::new();
    positive_session.handle(
        SessionInput::Notification {
            channel: VESC_FLOAT_NOTIFY_CHANNEL,
            service: Some(VESC_FLOAT_SERVICE_CHANNEL),
            bytes: &rt_frame,
            monotonic_ms: MonotonicTimestamp::new(5),
        },
        &mut positive_out,
    );
    assert!(positive_out.iter().any(|item| match item {
        SessionOutput::Event(cutout_core::DeviceEvent::Telemetry(delta)) =>
            delta.motor_current.map(|v| v.value.as_milliamps()) == Some(24_500),
        _ => false,
    }));

    // 3. Confirmed vesc-float arriving BEFORE standard VESC converges to Vesc instead of Conflict;
    //    RTDATA alone must not admit vesc-float without GET_INFO confirmation.
    let mut vesc_state = CutoutSessionState::default();
    let mut vesc_det = DeviceDetectionSession::new();
    let nus_gatt = [notify_fp(
        NORDIC_UART_SERVICE_CHANNEL,
        NORDIC_UART_NOTIFY_CHANNEL,
    )];
    let _ = vesc_det.observe(
        &mut vesc_state,
        DeviceDetectionEvent::Gatt { gatt: &nus_gatt },
    );
    let rt_only = vesc_det.observe(
        &mut vesc_state,
        DeviceDetectionEvent::NotificationOnChannel {
            channel: VESC_FLOAT_NOTIFY_CHANNEL,
            service: Some(VESC_FLOAT_SERVICE_CHANNEL),
            bytes: &rt_frame,
        },
    );
    assert_eq!(rt_only.protocol, ProtocolFamilyState::Unknown);

    let after_info = vesc_det.observe(
        &mut vesc_state,
        DeviceDetectionEvent::NotificationOnChannel {
            channel: VESC_FLOAT_NOTIFY_CHANNEL,
            service: Some(VESC_FLOAT_SERVICE_CHANNEL),
            bytes: &vesc_float_info_frame(),
        },
    );
    assert_eq!(
        after_info.protocol,
        ProtocolFamilyState::Catalog(ProtocolId::VESC_FLOAT)
    );
    let promoted = vesc_det.observe(
        &mut vesc_state,
        DeviceDetectionEvent::NotificationOnChannel {
            channel: NORDIC_UART_NOTIFY_CHANNEL,
            service: Some(NORDIC_UART_SERVICE_CHANNEL),
            bytes: &VESC_VALUES,
        },
    );
    assert_eq!(promoted.protocol, ProtocolFamilyState::Vesc);
}

struct FarDriverTestFrames {
    e8_discharge: [u8; 16],
    e8_regen: [u8; 16],
    ee_phase: [u8; 16],
    d6_temp: [u8; 16],
    f4_motor_soc: [u8; 16],
    write_echo: [u8; 16],
    syscmd: [u8; 16],
}

fn fardriver_test_frames() -> FarDriverTestFrames {
    use cutout_protocols::protocols::fardriver::{FARDRIVER_RX_FLAGS, FarDriverRecord};

    let mut discharge_data = [0_u8; 12];
    discharge_data[0..2].copy_from_slice(&724_u16.to_le_bytes()); // 72.4 V
    discharge_data[2..4].copy_from_slice(&999_i16.to_le_bytes()); // ignored per_mille
    discharge_data[4..6].copy_from_slice(&160_i16.to_le_bytes()); // +40.0 A discharge
    let e8_discharge = FarDriverRecord::encode(FARDRIVER_RX_FLAGS | 1, discharge_data); // 0x81

    let mut regen_data = [0_u8; 12];
    regen_data[0..2].copy_from_slice(&720_u16.to_le_bytes()); // 72.0 V
    regen_data[4..6].copy_from_slice(&(-80_i16).to_le_bytes()); // -20.0 A regen
    let e8_regen = FarDriverRecord::encode(FARDRIVER_RX_FLAGS | 8, regen_data); // 0x88 (repeat 0xE8)

    let mut ee_data = [0_u8; 12];
    ee_data[4..7].copy_from_slice(&[0x00, 0x01, 0x00]); // phase A: 31.25 A
    ee_data[7..10].copy_from_slice(&[0x00, 0x06, 0x40]); // phase C: 78.125 A
    let ee_phase = FarDriverRecord::encode(FARDRIVER_RX_FLAGS | 2, ee_data); // 0x82

    let mut d6_data = [0_u8; 12];
    d6_data[10..12].copy_from_slice(&47_i16.to_le_bytes()); // 47 C MOSFET
    let d6_temp = FarDriverRecord::encode(0xb3, d6_data); // ID 51 (0x33)

    let mut f4_data = [0_u8; 12];
    f4_data[0..2].copy_from_slice(&68_i16.to_le_bytes()); // 68 C motor
    f4_data[3] = 84; // 84% SOC
    let f4_motor_soc = FarDriverRecord::encode(0xb5, f4_data); // ID 53 (0x35)

    // Non-RX headers (host write echo 0x41, SysCmd 0xC1) must not corroborate or resolve.
    let write_echo = FarDriverRecord::encode(0x41, discharge_data);
    let syscmd = FarDriverRecord::encode(0xc1, discharge_data);

    FarDriverTestFrames {
        e8_discharge,
        e8_regen,
        ee_phase,
        d6_temp,
        f4_motor_soc,
        write_echo,
        syscmd,
    }
}

#[test]
fn fardriver_ffe0_ffec_resolves_without_conflicts() {
    use cutout_protocols::protocols::fardriver::{
        FARDRIVER_DATA_CHANNEL, FARDRIVER_SERVICE_CHANNEL,
    };

    let frames = fardriver_test_frames();

    let mut state = CutoutSessionState::default();
    let mut detector = DeviceDetectionSession::new();
    let gatt = [notify_fp(FARDRIVER_SERVICE_CHANNEL, FARDRIVER_DATA_CHANNEL)];
    let _ = detector.observe(&mut state, DeviceDetectionEvent::Gatt { gatt: &gatt });

    for non_rx in [frames.write_echo, frames.syscmd] {
        let res = detector.observe(
            &mut state,
            DeviceDetectionEvent::NotificationOnChannel {
                channel: FARDRIVER_DATA_CHANNEL,
                service: Some(FARDRIVER_SERVICE_CHANNEL),
                bytes: &non_rx,
            },
        );
        assert_eq!(res.protocol, ProtocolFamilyState::Unknown);
    }

    let first_rx = detector.observe(
        &mut state,
        DeviceDetectionEvent::NotificationOnChannel {
            channel: FARDRIVER_DATA_CHANNEL,
            service: Some(FARDRIVER_SERVICE_CHANNEL),
            bytes: &frames.e8_discharge,
        },
    );
    assert_eq!(first_rx.protocol, ProtocolFamilyState::Unknown);

    let second_rx = detector.observe(
        &mut state,
        DeviceDetectionEvent::NotificationOnChannel {
            channel: FARDRIVER_DATA_CHANNEL,
            service: Some(FARDRIVER_SERVICE_CHANNEL),
            bytes: &frames.e8_regen,
        },
    );
    assert_eq!(
        second_rx.protocol,
        ProtocolFamilyState::Catalog(ProtocolId::FARDRIVER)
    );

    for frame in [frames.ee_phase, frames.d6_temp, frames.f4_motor_soc] {
        let res = detector.observe(
            &mut state,
            DeviceDetectionEvent::NotificationOnChannel {
                channel: FARDRIVER_DATA_CHANNEL,
                service: Some(FARDRIVER_SERVICE_CHANNEL),
                bytes: &frame,
            },
        );
        assert_eq!(
            res.protocol,
            ProtocolFamilyState::Catalog(ProtocolId::FARDRIVER)
        );
    }

    let detected_session = DeviceSession::from_detection(&second_rx).expect("fardriver session");
    assert_eq!(
        detected_session.identity().protocol,
        ProtocolFamily::Catalog(ProtocolId::FARDRIVER)
    );
    assert_eq!(
        detected_session.identity().vehicle_kind(),
        VehicleKind::Unknown
    );
}

#[test]
fn fardriver_catalog_session_decodes_read_only_telemetry_and_refuses_writes() {
    use cutout_core::{
        BatteryCurrent, ControlRefusalReason, DeviceCommand, DeviceEvent, LightState,
        SessionOutput, ValueSource,
    };
    use cutout_protocols::protocols::fardriver::{
        FARDRIVER_DATA_CHANNEL, FARDRIVER_SERVICE_CHANNEL,
    };

    let frames = fardriver_test_frames();

    let mut session =
        CatalogProtocolSession::by_id("fardriver").expect("fardriver catalog session");
    let _ = session.ingest_checked(&OwnedSessionInput::Notification {
        channel: FARDRIVER_DATA_CHANNEL,
        service: Some(FARDRIVER_SERVICE_CHANNEL),
        bytes: frames.e8_discharge.to_vec(),
        monotonic_ms: MonotonicTimestamp::new(10),
    });
    let discharge_snap = session.current_snapshot();
    assert_eq!(
        discharge_snap.voltage.map(|v| v.value.as_millivolts()),
        Some(72_400)
    );
    assert_eq!(
        discharge_snap.battery_current.map(|c| c.value),
        Some(BatteryCurrent::current_out(40_000))
    );
    assert_eq!(
        discharge_snap.power.map(|p| p.value.as_milliwatts()),
        Some(2_896_000)
    );
    assert_eq!(
        discharge_snap.power.map(|p| p.source),
        Some(ValueSource::Calculated)
    );

    let _ = session.ingest_checked(&OwnedSessionInput::Notification {
        channel: FARDRIVER_DATA_CHANNEL,
        service: Some(FARDRIVER_SERVICE_CHANNEL),
        bytes: frames.e8_regen.to_vec(),
        monotonic_ms: MonotonicTimestamp::new(20),
    });
    let regen_snap = session.current_snapshot();
    assert_eq!(
        regen_snap.voltage.map(|v| v.value.as_millivolts()),
        Some(72_000)
    );
    assert_eq!(
        regen_snap.battery_current.map(|c| c.value),
        Some(BatteryCurrent::current_in(20_000))
    );
    assert_eq!(
        regen_snap.power.map(|p| p.value.as_milliwatts()),
        Some(-1_440_000)
    );

    for (ms, frame) in [
        (30, frames.ee_phase),
        (40, frames.d6_temp),
        (50, frames.f4_motor_soc),
    ] {
        let _ = session.ingest_checked(&OwnedSessionInput::Notification {
            channel: FARDRIVER_DATA_CHANNEL,
            service: Some(FARDRIVER_SERVICE_CHANNEL),
            bytes: frame.to_vec(),
            monotonic_ms: MonotonicTimestamp::new(ms),
        });
    }
    let full_snap = session.current_snapshot();
    assert_eq!(
        full_snap.motor_current.map(|c| c.value.as_milliamps()),
        Some(78_125)
    );
    assert_eq!(
        full_snap
            .controller_temperature
            .map(|t| t.value.as_millicelsius()),
        Some(47_000)
    );
    assert_eq!(
        full_snap
            .motor_temperature
            .map(|t| t.value.as_millicelsius()),
        Some(68_000)
    );
    assert_eq!(
        full_snap
            .battery_level_reported
            .map(|b| b.value.as_percent()),
        Some(84)
    );

    let cmd_step = session.ingest_typed(&OwnedSessionInput::Command(DeviceCommand::SetLights(
        LightState::On,
    )));
    assert!(cmd_step.error.is_some());
    assert!(cmd_step.outputs.iter().any(|item| match item {
        SessionOutput::Event(DeviceEvent::ControlRefusal(refusal)) => {
            refusal.reason == ControlRefusalReason::UnsupportedCommand
        }
        _ => false,
    }));
}
