//! End-to-end live detection, session creation, collision, subscription, and PEVCAP
//! integration proofs for registered read-only catalog PEV protocols.

use cutout_core::{
    ConnectionReadiness, CutoutSessionState, GattChannel, GattFingerprint, GattRoles,
    MonotonicMillisDto, MonotonicTimestamp, ProtocolFamily, ProtocolId, SessionInputDto,
    VehicleKind, VerificationStatus,
};
use cutout_protocols::{
    BACKFIRE_SERVICE_CHANNEL, BACKFIRE_TELEMETRY_CHANNEL, BEGODE_FRAME_LEN,
    DeviceConnectionSession, DeviceDetectionEvent, DeviceDetectionSession, DeviceSession,
    NORDIC_UART_NOTIFY_CHANNEL, NORDIC_UART_SERVICE_CHANNEL, ProtocolFamilyState,
    discovery_subscription_channels,
    protocols::{
        bms::{
            ennoid::{ENNOID_NOTIFY_CHANNEL, ENNOID_SERVICE_CHANNEL, VESC_COMM_BMS_GET_VALUES},
            jbd::{JBD_NOTIFY_CHANNEL, JBD_SERVICE_CHANNEL},
        },
        kingsong::{KINGSONG_DATA_CHANNEL, KINGSONG_SERVICE_CHANNEL},
        shimano_steps::{SHIMANO_STEPS_NOTIFY_CHANNEL, SHIMANO_STEPS_SERVICE_CHANNEL},
        stark_varg::{STARK_DRIVE_SERVICE, STARK_SPEED_RPM_CHANNEL},
        vesc_float::{
            FLOAT_CMD_GET_RTDATA, FLOAT_PACKAGE_INTERFACE_ID, VESC_COMM_CUSTOM_APP_DATA,
            VESC_FLOAT_NOTIFY_CHANNEL, VESC_FLOAT_SERVICE_CHANNEL, encode_vesc_frame,
        },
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
    payload.extend_from_slice(&75.6_f32.to_be_bytes()); // v_tot
    payload.extend_from_slice(&0.0_f32.to_be_bytes()); // v_charge
    payload.extend_from_slice(&(-12.5_f32).to_be_bytes()); // i_in (discharge)
    payload.extend_from_slice(&0.0_f32.to_be_bytes()); // i_in_ic
    payload.extend_from_slice(&1.2_f32.to_be_bytes()); // ah_cnt
    payload.extend_from_slice(&90.0_f32.to_be_bytes()); // wh_cnt
    payload.push(2); // 2 cells
    payload.extend_from_slice(&4200_i16.to_be_bytes());
    payload.extend_from_slice(&4195_i16.to_be_bytes());
    payload.push(1); // 1 temp
    payload.extend_from_slice(&3150_i16.to_be_bytes()); // 31.50 C
    payload.extend_from_slice(&0.85_f32.to_be_bytes()); // 85% SOC
    payload.extend_from_slice(&0.98_f32.to_be_bytes()); // 98% SOH
    encode_vesc_frame(&payload).expect("encode ennoid frame")
}

fn vesc_float_rtdata_frame() -> Vec<u8> {
    let mut body = vec![
        VESC_COMM_CUSTOM_APP_DATA,
        FLOAT_PACKAGE_INTERFACE_ID,
        FLOAT_CMD_GET_RTDATA,
        0x02, // running
        0x03, // both footpads
        0x00, // beep
    ];
    for val in [
        1.5_f32, -0.3_f32, 0.0_f32, 0.2_f32, 0.5_f32, 0.0_f32, 0.1_f32, 3.1_f32, 3.2_f32, 0.42_f32,
        75.6_f32, 24.5_f32,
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
        ProtocolFamilyState::Catalog(ProtocolId::new("kingsong"))
    );

    connection.resolve(&token, false, MonotonicTimestamp::new(120));
    let snapshot = connection.snapshot();
    assert_eq!(snapshot.connection.readiness, ConnectionReadiness::Verified);
    let identity = snapshot.identity.expect("verified identity");
    assert_eq!(
        identity.protocol,
        ProtocolFamily::Catalog(ProtocolId::new("kingsong"))
    );
    assert_eq!(identity.vehicle_kind(), VehicleKind::ElectricUnicycle);

    let _ = connection.ingest(
        &token,
        &SessionInputDto::LinkUp {
            monotonic_ms: MonotonicMillisDto { milliseconds: 130 },
            max_write_len: None,
        },
    );
    let step = connection
        .ingest(
            &token,
            &SessionInputDto::Notification {
                channel: KINGSONG_DATA_CHANNEL.as_bytes(),
                service: Some(KINGSONG_SERVICE_CHANNEL.as_bytes()),
                bytes: frame.to_vec(),
                monotonic_ms: MonotonicMillisDto { milliseconds: 140 },
            },
        )
        .expect("verified session step");
    assert_eq!(
        step.telemetry.voltage.as_ref().map(|v| v.value),
        Some(67_200)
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
        ProtocolFamilyState::Catalog(ProtocolId::new("zydtech-epf1"))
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
        ProtocolFamilyState::Catalog(ProtocolId::new("jbd-bms"))
    );
    let jbd_session = DeviceSession::from_detection(&res).expect("jbd session");
    assert_eq!(jbd_session.identity().vehicle_kind(), VehicleKind::Unknown);

    // 2. Stark VARG E-Moto (speed_deci_kph + rpm LE i16 pair on 2000/2001)
    let mut state = CutoutSessionState::default();
    let mut detector = DeviceDetectionSession::new();
    let stark_gatt = [notify_fp(STARK_DRIVE_SERVICE, STARK_SPEED_RPM_CHANNEL)];
    let _ = detector.observe(&mut state, DeviceDetectionEvent::Gatt { gatt: &stark_gatt });
    let mut stark_speed_rpm = [0_u8; 4];
    stark_speed_rpm[0..2].copy_from_slice(&320_i16.to_le_bytes());
    stark_speed_rpm[2..4].copy_from_slice(&1000_i16.to_le_bytes());
    let res = detector.observe(
        &mut state,
        DeviceDetectionEvent::NotificationOnChannel {
            channel: STARK_SPEED_RPM_CHANNEL,
            service: Some(STARK_DRIVE_SERVICE),
            bytes: &stark_speed_rpm,
        },
    );
    assert_eq!(
        res.protocol,
        ProtocolFamilyState::Catalog(ProtocolId::new("stark-varg"))
    );
    let stark_session = DeviceSession::from_detection(&res).expect("stark session");
    assert_eq!(
        stark_session.identity().protocol,
        ProtocolFamily::Catalog(ProtocolId::new("stark-varg"))
    );

    // 3. Shimano STEPS Ebike (requires 2 frames to corroborate, proving stateful probe!)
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
    let _ = detector.observe(
        &mut state,
        DeviceDetectionEvent::NotificationOnChannel {
            channel: SHIMANO_STEPS_NOTIFY_CHANNEL,
            service: Some(SHIMANO_STEPS_SERVICE_CHANNEL),
            bytes: &shimano_frame,
        },
    );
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
        ProtocolFamilyState::Catalog(ProtocolId::new("shimano-steps"))
    );
    let shimano_session = DeviceSession::from_detection(&res).expect("shimano session");
    assert_eq!(
        shimano_session.identity().vehicle_kind(),
        VehicleKind::Ebike
    );

    // 4. ENNOID VESC-BMS on NUS (0x60 COMM_BMS_GET_VALUES does not collide with standard VESC)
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
        ProtocolFamilyState::Catalog(ProtocolId::new("ennoid-vesc-bms"))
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
        ProtocolFamilyState::Catalog(ProtocolId::new("kingsong"))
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
