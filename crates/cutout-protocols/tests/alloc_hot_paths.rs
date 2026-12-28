#![cfg_attr(test, allow(clippy::disallowed_macros))]
#![allow(unsafe_code)]

#[path = "../../../tests/support/allocation_counter.rs"]
mod allocation_counter;

use allocation_counter::assert_no_allocations;

use cutout_core::{
    CommandKind, DeviceEvent, LinkInfo, MonotonicTimestamp, ProtocolSession, SessionInput,
    SessionOutput, TransportWriteLimit,
};
use cutout_protocols::{
    BEGODE_DATA_CHANNEL, BEGODE_FRAME_LEN, BegodeFalconModel, BegodeFrameParseResult,
    BegodeFrameReassembler, BegodeNotificationDecoder, BenignControlSession, FalconRequestEncoder,
    NosfetAeroModel, ReadOnlyModelSpec, ReadOnlySession, RefloatStreamDecoder, RefloatStreamResult,
    VESC_NOTIFY_CHANNEL, VETERAN_DATA_CHANNEL, VescGenericModel, VescNotificationDecoder,
    VescReadOnlyStreamDecoder, VescReadOnlyStreamResult, VescRequestEncoder,
};

const REFLOAT_IDS_FRAME: &[u8] = &[
    2, 35, 36, 101, 32, 2, 11, 109, 111, 116, 111, 114, 46, 115, 112, 101, 101, 100, 8, 105, 109,
    117, 46, 114, 111, 108, 108, 1, 8, 115, 101, 116, 112, 111, 105, 110, 116, 88, 149, 3,
];

const fn ms(value: u64) -> MonotonicTimestamp {
    MonotonicTimestamp::new(value)
}

const fn write_len(value: u16) -> TransportWriteLimit {
    TransportWriteLimit::from_bytes(value)
}

const LIVE_AERO_SELECTOR_0: [u8; 87] = hex_literal::hex!(
    "dc5a5c532a7c000000000000ab41001700000cff\
     000000000226021ca8f607801afa000080c80000\
     808080808080022880803080800e310e310e2f0e\
     2f0e300e2a0e320e2e0e300e310e300e2d0e2f0e\
     310e2e9e05e3ad"
);
const BEGODE_LIVE_A: [u8; BEGODE_FRAME_LEN] =
    hex_literal::hex!("55aa17750538007602eefb64f4941481000900185a5a5a5a");
const VESC_VALUES: [u8; 28] = [
    2, 23, 50, 0, 2, 161, 138, 0, 0, 0, 0, 0, 4, 0, 0, 3, 221, 1, 119, 255, 255, 170, 43, 0, 20,
    45, 58, 3,
];

fn linked_session<M>() -> (ReadOnlySession<M>, Vec<SessionOutput>)
where
    M: Default + ReadOnlyModelSpec,
    ReadOnlySession<M>: ProtocolSession,
{
    let mut session = ReadOnlySession::<M>::default();
    let mut output = Vec::with_capacity(16);
    session.handle(
        SessionInput::LinkUp(LinkInfo {
            monotonic_ms: ms(1),
            max_write_len: Some(write_len(185)),
        }),
        &mut output,
    );
    output.clear();
    (session, output)
}

#[test]
fn allocation_hot_paths_do_not_allocate() {
    veteran_parser_owned_results_do_not_allocate();
    fragmented_coalesced_aero_responses_do_not_allocate();
    begode_parser_owned_results_do_not_allocate();
    vesc_parser_owned_results_do_not_allocate();
    assert_no_allocations("read request encoding", || {
        assert!(FalconRequestEncoder::encode_command(CommandKind::RequestIdentity).is_some());
        assert!(VescRequestEncoder::encode_command(CommandKind::RequestTelemetry).is_some());
        assert!(VescRequestEncoder::encode_command(CommandKind::RequestDiagnostics).is_some());
    });
    let mut decoder = RefloatStreamDecoder::new();
    assert_no_allocations("Refloat parser owned result", || {
        let result = decoder
            .feed_result(REFLOAT_IDS_FRAME, |_| {})
            .expect("fixture frame decodes");
        assert_eq!(
            result,
            RefloatStreamResult::Replies {
                count: 1,
                malformed_frames: false,
            }
        );
    });
}

fn veteran_parser_owned_results_do_not_allocate() {
    let mut veteran = ReadOnlySession::<NosfetAeroModel>::default();
    let mut veteran_output = Vec::with_capacity(8);
    veteran.handle(
        SessionInput::LinkUp(LinkInfo {
            monotonic_ms: ms(1),
            max_write_len: Some(write_len(185)),
        }),
        &mut veteran_output,
    );
    veteran_output.clear();
    assert_no_allocations("Veteran partial frame", || {
        veteran.handle(
            SessionInput::Notification {
                service: None,
                channel: VETERAN_DATA_CHANNEL,
                bytes: &LIVE_AERO_SELECTOR_0[..20],
                monotonic_ms: ms(2),
            },
            &mut veteran_output,
        );
        veteran_output.clear();
    });

    let (mut veteran, mut veteran_output) = linked_session::<NosfetAeroModel>();
    assert_no_allocations("Veteran complete frame", || {
        veteran.handle(
            SessionInput::Notification {
                service: None,
                channel: VETERAN_DATA_CHANNEL,
                bytes: &LIVE_AERO_SELECTOR_0,
                monotonic_ms: ms(3),
            },
            &mut veteran_output,
        );
        veteran_output.clear();
    });
    assert_no_allocations("Veteran sustained complete frames", || {
        for at in 4..36 {
            veteran.handle(
                SessionInput::Notification {
                    service: None,
                    channel: VETERAN_DATA_CHANNEL,
                    bytes: &LIVE_AERO_SELECTOR_0,
                    monotonic_ms: ms(at),
                },
                &mut veteran_output,
            );
            assert_ne!(veteran_output, [] as [SessionOutput; 0]);
            veteran_output.clear();
        }
    });
    let mut reserved = LIVE_AERO_SELECTOR_0;
    reserved[60] = 8;
    let (mut veteran, mut veteran_output) = linked_session::<NosfetAeroModel>();
    assert_no_allocations("Veteran reserved frame", || {
        veteran.handle(
            SessionInput::Notification {
                service: None,
                channel: VETERAN_DATA_CHANNEL,
                bytes: &reserved,
                monotonic_ms: ms(4),
            },
            &mut veteran_output,
        );
        veteran_output.clear();
    });

    let mut gap = LIVE_AERO_SELECTOR_0;
    gap[60] = 9;
    let (mut veteran, mut veteran_output) = linked_session::<NosfetAeroModel>();
    assert_no_allocations("Veteran parser gap", || {
        veteran.handle(
            SessionInput::Notification {
                service: None,
                channel: VETERAN_DATA_CHANNEL,
                bytes: &gap,
                monotonic_ms: ms(5),
            },
            &mut veteran_output,
        );
        veteran_output.clear();
    });
}

fn fragmented_coalesced_aero_responses_do_not_allocate() {
    let (mut session, mut output) = linked_session::<NosfetAeroModel>();
    output.reserve(32);
    let frame = LIVE_AERO_SELECTOR_0.as_slice();
    let split = frame.len() - 1;
    let continuation = [&frame[split..], frame, frame].concat();
    assert_no_allocations("partial frame plus coalesced Aero frames", || {
        for iteration in 0..32 {
            session.handle(
                SessionInput::Notification {
                    service: None,
                    channel: VETERAN_DATA_CHANNEL,
                    bytes: &frame[..split],
                    monotonic_ms: ms(2 + iteration * 2),
                },
                &mut output,
            );
            output.clear();
            session.handle(
                SessionInput::Notification {
                    service: None,
                    channel: VETERAN_DATA_CHANNEL,
                    bytes: &continuation,
                    monotonic_ms: ms(3 + iteration * 2),
                },
                &mut output,
            );
            let responses = output
                .iter()
                .filter(|item| {
                    matches!(item, SessionOutput::Event(DeviceEvent::ReadOnlyResponse(_)))
                })
                .count();
            assert_eq!(responses, 15);
            output.clear();
        }
    });
}

fn begode_parser_owned_results_do_not_allocate() {
    let mut begode_reassembler = BegodeFrameReassembler::default();
    assert_no_allocations("Begode fixed-frame parser", || {
        for (offset, byte) in BEGODE_LIVE_A.iter().copied().enumerate() {
            let result = begode_reassembler
                .feed_byte_result_at(byte, ms(offset as u64))
                .expect("Begode fixture parses");
            if let BegodeFrameParseResult::Complete(_) = result {
                break;
            }
        }
    });

    let (mut begode, mut begode_output) = linked_session::<BegodeFalconModel>();
    assert_no_allocations("Begode notification session", || {
        begode.handle(
            SessionInput::Notification {
                service: None,
                channel: BEGODE_DATA_CHANNEL,
                bytes: &BEGODE_LIVE_A,
                monotonic_ms: ms(6),
            },
            &mut begode_output,
        );
        begode_output.clear();
    });
}

fn vesc_parser_owned_results_do_not_allocate() {
    let mut vesc_decoder = VescReadOnlyStreamDecoder::new();
    assert_no_allocations("VESC stream reply parser", || {
        let result = vesc_decoder
            .feed_result(&VESC_VALUES)
            .expect("VESC fixture parses");
        assert!(matches!(result, VescReadOnlyStreamResult::Replies { .. }));
    });

    let (mut vesc, mut vesc_output) = linked_session::<VescGenericModel>();
    assert_no_allocations("VESC notification session", || {
        vesc.handle(
            SessionInput::Notification {
                service: None,
                channel: VESC_NOTIFY_CHANNEL,
                bytes: &VESC_VALUES,
                monotonic_ms: ms(7),
            },
            &mut vesc_output,
        );
        vesc_output.clear();
    });
}

#[test]
fn configured_sessions_do_not_allocate() {
    let mut vesc =
        ReadOnlySession::<VescGenericModel>::with_decoder(VescNotificationDecoder::default());
    let mut vesc_output = Vec::with_capacity(8);
    vesc.handle(
        SessionInput::LinkUp(LinkInfo {
            monotonic_ms: ms(1),
            max_write_len: Some(write_len(185)),
        }),
        &mut vesc_output,
    );
    vesc_output.clear();
    assert_no_allocations("configured VESC notification session", || {
        vesc.handle(
            SessionInput::Notification {
                service: None,
                channel: VESC_NOTIFY_CHANNEL,
                bytes: &VESC_VALUES,
                monotonic_ms: ms(2),
            },
            &mut vesc_output,
        );
        assert_ne!(vesc_output, [] as [SessionOutput; 0]);
        vesc_output.clear();
    });

    let mut begode = BenignControlSession::<BegodeFalconModel>::with_decoder(
        BegodeNotificationDecoder::default(),
    );
    let mut begode_output = Vec::with_capacity(8);
    begode.handle(
        SessionInput::LinkUp(LinkInfo {
            monotonic_ms: ms(3),
            max_write_len: Some(write_len(185)),
        }),
        &mut begode_output,
    );
    begode_output.clear();
    assert_no_allocations("configured Begode notification session", || {
        begode.handle(
            SessionInput::Notification {
                service: None,
                channel: BEGODE_DATA_CHANNEL,
                bytes: &BEGODE_LIVE_A,
                monotonic_ms: ms(4),
            },
            &mut begode_output,
        );
        assert_ne!(begode_output, [] as [SessionOutput; 0]);
        begode_output.clear();
    });
}

fn linked_generic_session<C>(
    codec: C,
) -> (
    cutout_protocols::GenericReadOnlySession<C>,
    Vec<SessionOutput>,
)
where
    C: cutout_protocols::ReadOnlyProtocolCodec,
{
    let mut session = cutout_protocols::GenericReadOnlySession::new(codec);
    let mut output = Vec::with_capacity(32);
    session.handle(
        SessionInput::LinkUp(LinkInfo {
            monotonic_ms: ms(1),
            max_write_len: Some(write_len(185)),
        }),
        &mut output,
    );
    output.clear();
    (session, output)
}

fn has_semantic_event(output: &[SessionOutput]) -> bool {
    output
        .iter()
        .any(|item| matches!(item, SessionOutput::Event(_)))
}

fn assert_generic_session_zero_alloc<C>(
    label: &str,
    codec: C,
    channel: cutout_core::GattChannel,
    service: Option<cutout_core::GattChannel>,
    frame: &[u8],
    split_streaming: bool,
) where
    C: cutout_protocols::ReadOnlyProtocolCodec,
{
    let (mut session, mut output) = linked_generic_session(codec);
    let split = frame.len() / 2;
    assert_no_allocations(label, || {
        if split_streaming && split > 0 && split < frame.len() {
            session.handle(
                SessionInput::Notification {
                    service,
                    channel,
                    bytes: &frame[..split],
                    monotonic_ms: ms(2),
                },
                &mut output,
            );
            session.handle(
                SessionInput::Notification {
                    service,
                    channel,
                    bytes: &frame[split..],
                    monotonic_ms: ms(3),
                },
                &mut output,
            );
            assert!(
                has_semantic_event(&output),
                "{label}: split frame emitted no semantic event"
            );
            output.clear();
        }
        for i in 0..8_u64 {
            session.handle(
                SessionInput::Notification {
                    service,
                    channel,
                    bytes: frame,
                    monotonic_ms: ms(10 + i),
                },
                &mut output,
            );
            assert!(
                has_semantic_event(&output),
                "{label}: full frame emitted no semantic event"
            );
            output.clear();
        }
    });
}

fn array_payload<const N: usize>(slice: &[u8]) -> arrayvec::ArrayVec<u8, N> {
    let mut out = arrayvec::ArrayVec::new();
    out.try_extend_from_slice(slice).expect("fixture fits");
    out
}

#[test]
fn expanded_euc_codecs_do_not_allocate() {
    use cutout_protocols::protocols::{
        inmotion_v1::{
            CAN_ID_FAST_INFO, INMOTION_V1_NOTIFY_CHANNEL, INMOTION_V1_NOTIFY_SERVICE,
            InMotionV1Codec, InMotionV1Frame,
        },
        inmotion_v2::{
            INMOTION_V2_NOTIFY_CHANNEL, INMOTION_V2_SERVICE_CHANNEL, InMotionV2Codec,
            InMotionV2Frame,
        },
        kingsong::{KINGSONG_DATA_CHANNEL, KINGSONG_SERVICE_CHANNEL, KingSongCodec},
    };

    // KingSong live 0xA9 frame (20 bytes, trailer 5A 5A 5A 5A).
    let mut ks = [0_u8; 20];
    ks[0] = 0xaa;
    ks[1] = 0x55;
    ks[2..4].copy_from_slice(&8240_u16.to_le_bytes());
    ks[4..6].copy_from_slice(&2150_i16.to_le_bytes());
    ks[6..10].copy_from_slice(&123_456_u32.to_le_bytes());
    ks[10..12].copy_from_slice(&1100_i16.to_le_bytes());
    ks[12..14].copy_from_slice(&3500_i16.to_le_bytes());
    ks[16] = 0xa9;
    ks[17] = 0x14;
    ks[18] = 0x5a;
    ks[19] = 0x5a;
    assert_generic_session_zero_alloc(
        "KingSong live frame",
        KingSongCodec::default(),
        KINGSONG_DATA_CHANNEL,
        Some(KINGSONG_SERVICE_CHANNEL),
        &ks,
        true,
    );

    // InMotion V2 realtime 0x04 frame containing 0xA5 escape bytes.
    let mut im2_body = [0_u8; 32];
    im2_body[0] = 0x04;
    im2_body[1..3].copy_from_slice(&0x20a5_u16.to_le_bytes());
    im2_body[3..5].copy_from_slice(&1250_i16.to_le_bytes());
    im2_body[5..7].copy_from_slice(&2400_i16.to_le_bytes());
    im2_body[13..15].copy_from_slice(&78_u16.to_le_bytes());
    let im2 = InMotionV2Frame {
        flag: 0x14,
        payload: array_payload(&im2_body),
    }
    .encode()
    .expect("encode im2");
    assert_generic_session_zero_alloc(
        "InMotion V2 realtime frame",
        InMotionV2Codec::default(),
        INMOTION_V2_NOTIFY_CHANNEL,
        Some(INMOTION_V2_SERVICE_CHANNEL),
        &im2,
        true,
    );

    // InMotion V1 fast-info frame containing escape bytes.
    let mut im1_body = [0_u8; 8];
    im1_body[0..2].copy_from_slice(&1850_i16.to_le_bytes());
    im1_body[2..4].copy_from_slice(&0x1faa_u16.to_le_bytes());
    im1_body[4..6].copy_from_slice(&0x02a5_i16.to_le_bytes());
    im1_body[6..8].copy_from_slice(&0x0d55_i16.to_le_bytes());
    let im1 = InMotionV1Frame {
        can_id: CAN_ID_FAST_INFO,
        payload: array_payload(&im1_body),
        format: 0x01,
        command_ordinal: 0x00,
    }
    .encode_ordinary()
    .expect("encode im1");
    assert_generic_session_zero_alloc(
        "InMotion V1 fast info frame",
        InMotionV1Codec::default(),
        INMOTION_V1_NOTIFY_CHANNEL,
        Some(INMOTION_V1_NOTIFY_SERVICE),
        &im1,
        true,
    );
}

#[test]
fn expanded_ninebot_euc_codecs_do_not_allocate() {
    use cutout_protocols::protocols::{
        ninebot_one::{
            NINEBOT_ONE_DATA_CHANNEL, NINEBOT_ONE_SERVICE_CHANNEL, NinebotOneCodec, NinebotOneFrame,
        },
        ninebot_z::{
            ADDR_CONTROLLER, NINEBOT_Z_NOTIFY_CHANNEL, NINEBOT_Z_SERVICE_CHANNEL, NinebotZCodec,
            NinebotZFrame,
        },
    };

    // Ninebot One live 0xB0 frame.
    let mut nb1_payload = [0_u8; 32];
    nb1_payload[10..12].copy_from_slice(&78_u16.to_le_bytes());
    nb1_payload[12..14].copy_from_slice(&1920_i16.to_le_bytes());
    nb1_payload[24..26].copy_from_slice(&5860_u16.to_le_bytes());
    let nb1 = NinebotOneFrame {
        addr: 0x09,
        cmd: 0x04,
        reg: 0xb0,
        payload: array_payload(&nb1_payload),
    }
    .encode()
    .expect("encode nb1");
    assert_generic_session_zero_alloc(
        "Ninebot One live frame",
        NinebotOneCodec::default(),
        NINEBOT_ONE_DATA_CHANNEL,
        Some(NINEBOT_ONE_SERVICE_CHANNEL),
        &nb1,
        true,
    );

    // Ninebot Z live 0xB0 frame.
    let nbz = NinebotZFrame {
        src: ADDR_CONTROLLER,
        dst: 0x3e,
        cmd: 0x04,
        reg: 0xb0,
        payload: array_payload(&nb1_payload),
    }
    .encode()
    .expect("encode nbz");
    assert_generic_session_zero_alloc(
        "Ninebot Z live frame",
        NinebotZCodec::default(),
        NINEBOT_Z_NOTIFY_CHANNEL,
        Some(NINEBOT_Z_SERVICE_CHANNEL),
        &nbz,
        true,
    );
}

#[test]
fn expanded_onewheel_and_float_codecs_do_not_allocate() {
    use cutout_protocols::protocols::{
        onewheel_fm::{
            ONEWHEEL_FM_BATTERY_VOLTAGE_CHANNEL, ONEWHEEL_FM_SERVICE_CHANNEL, OnewheelFmCodec,
        },
        vesc_float::{
            FLOAT_CMD_GET_RTDATA, FLOAT_PACKAGE_INTERFACE_ID, VESC_COMM_CUSTOM_APP_DATA,
            VESC_FLOAT_NOTIFY_CHANNEL, VESC_FLOAT_SERVICE_CHANNEL, VescFloatCodec,
            encode_vesc_frame,
        },
    };

    // VESC Float realtime frame (72-byte float.c GET_RTDATA layout).
    let mut float_body = vec![
        VESC_COMM_CUSTOM_APP_DATA,
        FLOAT_PACKAGE_INTERFACE_ID,
        FLOAT_CMD_GET_RTDATA,
    ];
    for val in [1.5_f32, -0.3_f32, 0.0_f32] {
        float_body.extend_from_slice(&val.to_be_bytes());
    }
    float_body.push((2 << 4) | 1); // sat=TILTBACK_NONE, state=RUNNING
    float_body.push(2); // switch_compat=BOTH
    for val in [
        3.1_f32, 3.2_f32, 0.2_f32, 0.5_f32, 0.0_f32, 0.1_f32, 0.0_f32, 0.0_f32, 0.4_f32, 4.0_f32,
        0.0_f32, 0.0_f32, 24.5_f32, 0.0_f32,
    ] {
        float_body.extend_from_slice(&val.to_be_bytes());
    }
    let float_frame = encode_vesc_frame(&float_body).expect("encode float");
    assert_generic_session_zero_alloc(
        "VESC Float realtime frame",
        VescFloatCodec::default(),
        VESC_FLOAT_NOTIFY_CHANNEL,
        Some(VESC_FLOAT_SERVICE_CHANNEL),
        &float_frame,
        true,
    );

    // Onewheel FM legacy unlocked voltage notification.
    assert_generic_session_zero_alloc(
        "Onewheel FM legacy voltage",
        OnewheelFmCodec::default(),
        ONEWHEEL_FM_BATTERY_VOLTAGE_CHANNEL,
        Some(ONEWHEEL_FM_SERVICE_CHANNEL),
        &618_u16.to_be_bytes(),
        false,
    );
}

#[test]
fn expanded_scooter_codecs_do_not_allocate() {
    use cutout_protocols::protocols::{
        ninebot_es::{
            ES_ADDR_ESC, NINEBOT_ES_NOTIFY_CHANNEL, NINEBOT_ES_SERVICE_CHANNEL, NinebotEsCodec,
            NinebotEsFrame,
        },
        xiaomi_m365::{
            M365_NOTIFY_CHANNEL, M365_REPLY_ESC, M365_SERVICE_CHANNEL, M365Frame, XiaomiM365Codec,
        },
        zydtech::{ZYDTECH_NOTIFY_CHANNEL, ZYDTECH_SERVICE_CHANNEL, ZydtechCodec},
    };

    // Xiaomi M365 ESC live 0xB0.
    let mut esc_payload = [0_u8; 26];
    esc_payload[10..12].copy_from_slice(&74_u16.to_le_bytes());
    esc_payload[12..14].copy_from_slice(&21_500_i16.to_le_bytes());
    esc_payload[24..26].copy_from_slice(&340_i16.to_le_bytes());
    let m365 = M365Frame {
        addr: M365_REPLY_ESC,
        cmd: 0x01,
        reg: 0xb0,
        payload: array_payload(&esc_payload),
    }
    .encode()
    .expect("encode m365");
    assert_generic_session_zero_alloc(
        "Xiaomi M365 ESC live",
        XiaomiM365Codec::default(),
        M365_NOTIFY_CHANNEL,
        Some(M365_SERVICE_CHANNEL),
        &m365,
        true,
    );

    // Ninebot ES live 0xB0.
    let es = NinebotEsFrame {
        src: ES_ADDR_ESC,
        dst: 0x3e,
        cmd: 0x04,
        reg: 0xb0,
        payload: array_payload(&esc_payload),
    }
    .encode()
    .expect("encode es");
    assert_generic_session_zero_alloc(
        "Ninebot ES live",
        NinebotEsCodec::default(),
        NINEBOT_ES_NOTIFY_CHANNEL,
        Some(NINEBOT_ES_SERVICE_CHANNEL),
        &es,
        true,
    );

    // Zydtech ePF-1 golden vector.
    let zyd: [u8; 25] = [
        0xaf, 0x00, 0x19, 0x01, 0x02, 0x30, 0x00, 0x00, 0x00, 0x00, 0x01, 0x70, 0x00, 0x00, 0x18,
        0x00, 0x01, 0x10, 0x00, 0x01, 0x10, 0x0c, 0x02, 0x06, 0x0c,
    ];
    assert_generic_session_zero_alloc(
        "Zydtech ePF-1 report",
        ZydtechCodec::default(),
        ZYDTECH_NOTIFY_CHANNEL,
        Some(ZYDTECH_SERVICE_CHANNEL),
        &zyd,
        true,
    );
}

#[test]
fn expanded_clone_scooter_and_bridge_codecs_do_not_allocate() {
    use cutout_protocols::protocols::{
        bridges::robogotchi::{
            ROBOGOTCHI_LOGGER_NOTIFY_CHANNEL, ROBOGOTCHI_SERVICE_CHANNEL, RobogotchiCodec,
            RobogotchiFrame,
        },
        lenzod::{LENZOD_NOTIFY_CHANNEL, LENZOD_SERVICE_CHANNEL, LenzodCodec, LenzodFrame},
        xbot::{
            XBOT_NOTIFY_CHANNEL, XBOT_SERVICE_CHANNEL, XBOT_VARIANT3_DEST, XBOT_VARIANT3_READ_CMD,
            XBOT_VARIANT3_XOR_KEY, XbotCodec, XbotFrame, XbotWireMode,
        },
    };

    // LENZOD speed tag.
    let lenzod = LenzodFrame {
        tag: 0x0a,
        args: array_payload(&18_450_u16.to_be_bytes()),
    }
    .encode()
    .expect("encode lenzod");
    assert_generic_session_zero_alloc(
        "LENZOD speed frame",
        LenzodCodec::default(),
        LENZOD_NOTIFY_CHANNEL,
        Some(LENZOD_SERVICE_CHANNEL),
        &lenzod,
        true,
    );

    // XBOT Variant 3 both plaintext and XOR-masked (0x34).
    let xbot_xor = XbotFrame {
        dst: XBOT_VARIANT3_DEST,
        cmd: XBOT_VARIANT3_READ_CMD,
        reg: 0x06,
        payload: array_payload(&4120_u16.to_le_bytes()),
    }
    .encode(XbotWireMode::XorKey(XBOT_VARIANT3_XOR_KEY))
    .expect("encode xbot xor");
    assert_generic_session_zero_alloc(
        "XBOT Variant 3 XOR frame",
        XbotCodec::with_mode(XbotWireMode::XorKey(XBOT_VARIANT3_XOR_KEY)),
        XBOT_NOTIFY_CHANNEL,
        Some(XBOT_SERVICE_CHANNEL),
        &xbot_xor,
        true,
    );

    // Robogotchi bridge status frame.
    let robo = RobogotchiFrame {
        version: 1,
        msg_type: 0x01,
        payload: array_payload(&[0, 11, 2, 1, 0x13, 0x88]),
    }
    .encode()
    .expect("encode robogotchi");
    assert_generic_session_zero_alloc(
        "Robogotchi bridge status",
        RobogotchiCodec::default(),
        ROBOGOTCHI_LOGGER_NOTIFY_CHANNEL,
        Some(ROBOGOTCHI_SERVICE_CHANNEL),
        &robo,
        true,
    );
}

#[test]
fn expanded_ebike_and_cycling_codecs_do_not_allocate() {
    use cutout_protocols::protocols::{
        ble_cycling::{
            BLE_CPS_MEASUREMENT_CHANNEL, BLE_CPS_SERVICE_CHANNEL, BleCyclingSensorCodec,
        },
        mahle::{MAHLE_NOTIFY_CHANNEL, MahleCodec},
        shimano_steps::{
            SHIMANO_STEPS_NOTIFY_CHANNEL, SHIMANO_STEPS_SERVICE_CHANNEL, ShimanoStepsCodec,
        },
        tenways::{TENWAYS_NOTIFY_CHANNEL, TENWAYS_SERVICE_CHANNEL, TenwaysCodec, TenwaysRxFrame},
    };

    // BLE Cycling Power Measurement (240 W).
    let cps = [0x00, 0x00, 0xf0, 0x00];
    assert_generic_session_zero_alloc(
        "BLE CPS power",
        BleCyclingSensorCodec::default(),
        BLE_CPS_MEASUREMENT_CHANNEL,
        Some(BLE_CPS_SERVICE_CHANNEL),
        &cps,
        false,
    );

    // Shimano STEPS 10-byte live frame.
    let mut steps = [0_u8; 10];
    steps[1] = 2;
    steps[2..4].copy_from_slice(&234_u16.to_le_bytes());
    assert_generic_session_zero_alloc(
        "Shimano STEPS live",
        ShimanoStepsCodec::default(),
        SHIMANO_STEPS_NOTIFY_CHANNEL,
        Some(SHIMANO_STEPS_SERVICE_CHANNEL),
        &steps,
        false,
    );

    // Tenways RX telemetry frame.
    let mut tenways_payload = vec![0x07, 0x03, 76];
    tenways_payload.extend_from_slice(&245_u16.to_be_bytes());
    tenways_payload.push(2);
    tenways_payload.extend_from_slice(&125_u16.to_be_bytes());
    tenways_payload.extend_from_slice(&[0x00, 0x10, 0xe1]);
    let tenways = TenwaysRxFrame::encode_rx(&tenways_payload).expect("encode tenways");
    assert_generic_session_zero_alloc(
        "Tenways CGO600 RX",
        TenwaysCodec::default(),
        TENWAYS_NOTIFY_CHANNEL,
        Some(TENWAYS_SERVICE_CHANNEL),
        &tenways,
        true,
    );

    // Mahle v200 protocol handshake ($P200) + 20-byte telemetry frame.
    let mut mahle_frame = [0_u8; 20];
    mahle_frame[0..2].copy_from_slice(b"$M");
    mahle_frame[2] = 81;
    mahle_frame[3..5].copy_from_slice(&3840_u16.to_be_bytes());
    mahle_frame[5..7].copy_from_slice(&215_u16.to_be_bytes());
    let (mut mahle_session, mut mahle_out) = linked_generic_session(MahleCodec::default());
    assert_no_allocations("Mahle v200 handshake and telemetry", || {
        mahle_session.handle(
            SessionInput::Notification {
                service: None,
                channel: MAHLE_NOTIFY_CHANNEL,
                bytes: b"$P200",
                monotonic_ms: ms(2),
            },
            &mut mahle_out,
        );
        mahle_out.clear();
        for i in 0..8_u64 {
            mahle_session.handle(
                SessionInput::Notification {
                    service: None,
                    channel: MAHLE_NOTIFY_CHANNEL,
                    bytes: &mahle_frame,
                    monotonic_ms: ms(10 + i),
                },
                &mut mahle_out,
            );
            assert!(
                has_semantic_event(&mahle_out),
                "Mahle v200 emitted no semantic event"
            );
            mahle_out.clear();
        }
    });
}

#[test]
fn expanded_fiido_and_protobuf_ebike_codecs_do_not_allocate() {
    use cutout_protocols::protocols::{
        bosch_ldi::{BOSCH_LDI_NOTIFY_CHANNEL, BOSCH_LDI_SERVICE_CHANNEL, BoschLdiCodec},
        cowboy::{COWBOY_NOTIFY_CHANNEL, COWBOY_SERVICE_CHANNEL, CowboyCodec},
        fiido::{
            FIIDO_ADULT_NOTIFY_CHANNEL, FIIDO_ADULT_SERVICE_CHANNEL, FiidoCodec, FiidoRxFrame,
        },
    };

    // Fiido RX battery status.
    let fiido = FiidoRxFrame {
        addr: 0x01,
        payload: array_payload(&[0x10, 0x18, 0xfe, 0xa2, 84, 65]),
    }
    .encode_rx()
    .expect("encode fiido");
    assert_generic_session_zero_alloc(
        "Fiido battery status",
        FiidoCodec::default(),
        FIIDO_ADULT_NOTIFY_CHANNEL,
        Some(FIIDO_ADULT_SERVICE_CHANNEL),
        &fiido,
        true,
    );

    // Bosch LDI & Cowboy protobuf wire frames (field 1 = speed 245, field 3 = SOC 82).
    let proto_frame = [0x08, 0xf5, 0x01, 0x18, 0x52];
    assert_generic_session_zero_alloc(
        "Bosch LDI protobuf",
        BoschLdiCodec::default(),
        BOSCH_LDI_NOTIFY_CHANNEL,
        Some(BOSCH_LDI_SERVICE_CHANNEL),
        &proto_frame,
        false,
    );
    assert_generic_session_zero_alloc(
        "Cowboy protobuf",
        CowboyCodec::default(),
        COWBOY_NOTIFY_CHANNEL,
        Some(COWBOY_SERVICE_CHANNEL),
        &proto_frame,
        false,
    );
}

#[test]
fn expanded_emoto_and_controller_codecs_do_not_allocate() {
    use cutout_protocols::protocols::{
        fardriver::{
            FARDRIVER_DATA_CHANNEL, FARDRIVER_SERVICE_CHANNEL, FarDriverCodec, FarDriverRecord,
        },
        stark_varg::{STARK_DRIVE_SERVICE, STARK_SPEED_RPM_CHANNEL, StarkVargCodec},
        zero_gen3::{
            ZERO_GEN3_DATA_NOTIFY_CHANNEL, ZERO_GEN3_SERVICE_CHANNEL, ZERO_PACKET_LIVE_DATA,
            ZeroGen3Codec, ZeroGen3Packet,
        },
    };

    // Stark VARG speed/RPM notification.
    let stark = [0x90, 0x01, 0x20, 0x03];
    assert_generic_session_zero_alloc(
        "Stark VARG speed/RPM",
        StarkVargCodec::default(),
        STARK_SPEED_RPM_CHANNEL,
        Some(STARK_DRIVE_SERVICE),
        &stark,
        false,
    );

    // Zero Gen3 live packet (ZeroBLE LiveDataPacket.kt layout: 39+ bytes).
    let mut zero_payload = [0_u8; 40];
    zero_payload[0..4].copy_from_slice(&1_000_u32.to_le_bytes());
    zero_payload[10..12].copy_from_slice(&8_550_i16.to_le_bytes());
    zero_payload[38] = 72;
    let zero =
        ZeroGen3Packet::encode(ZERO_PACKET_LIVE_DATA, 0, &zero_payload).expect("encode zero");
    assert_generic_session_zero_alloc(
        "Zero Gen3 live packet",
        ZeroGen3Codec::default(),
        ZERO_GEN3_DATA_NOTIFY_CHANNEL,
        Some(ZERO_GEN3_SERVICE_CHANNEL),
        &zero,
        true,
    );

    // FarDriver 16-byte RX records (flags == 2, header & 0xC0 == 0x80) on (0xFFE0, 0xFFEC).
    let mut motion_data = [0_u8; 12];
    motion_data[0] = 0b0010_0101;
    motion_data[6..8].copy_from_slice(&1234_u16.to_le_bytes());
    let motion_frame = FarDriverRecord::encode(0x80, motion_data);
    let (mut motion_session, mut motion_output) = linked_generic_session(FarDriverCodec::default());
    assert_no_allocations("FarDriver 0xE2 motion record", || {
        motion_session.handle(
            SessionInput::Notification {
                service: Some(FARDRIVER_SERVICE_CHANNEL),
                channel: FARDRIVER_DATA_CHANNEL,
                bytes: &motion_frame[..8],
                monotonic_ms: ms(2),
            },
            &mut motion_output,
        );
        motion_session.handle(
            SessionInput::Notification {
                service: Some(FARDRIVER_SERVICE_CHANNEL),
                channel: FARDRIVER_DATA_CHANNEL,
                bytes: &motion_frame[8..],
                monotonic_ms: ms(3),
            },
            &mut motion_output,
        );
        assert_eq!(motion_output, []);
        assert_eq!(motion_session.codec().last_measure_speed(), Some(1234));
        for i in 0..8_u64 {
            motion_session.handle(
                SessionInput::Notification {
                    service: Some(FARDRIVER_SERVICE_CHANNEL),
                    channel: FARDRIVER_DATA_CHANNEL,
                    bytes: &motion_frame,
                    monotonic_ms: ms(10 + i),
                },
                &mut motion_output,
            );
            assert_eq!(motion_output, []);
        }
    });
}

#[test]
fn fardriver_telemetry_blocks_do_not_allocate() {
    use cutout_protocols::protocols::fardriver::{
        FARDRIVER_DATA_CHANNEL, FARDRIVER_SERVICE_CHANNEL, FarDriverCodec, FarDriverRecord,
    };

    let mut electrical_data = [0_u8; 12];
    electrical_data[0..2].copy_from_slice(&724_u16.to_le_bytes());
    electrical_data[4..6].copy_from_slice(&160_i16.to_le_bytes());
    let electrical_frame = FarDriverRecord::encode(0x81, electrical_data);
    assert_generic_session_zero_alloc(
        "FarDriver 0xE8 electrical record",
        FarDriverCodec::default(),
        FARDRIVER_DATA_CHANNEL,
        Some(FARDRIVER_SERVICE_CHANNEL),
        &electrical_frame,
        true,
    );

    let mut phase_data = [0_u8; 12];
    phase_data[4..7].copy_from_slice(&[0x00, 0x01, 0x00]);
    phase_data[7..10].copy_from_slice(&[0x00, 0x06, 0x40]);
    let phase_frame = FarDriverRecord::encode(0x82, phase_data);
    assert_generic_session_zero_alloc(
        "FarDriver 0xEE phase current record",
        FarDriverCodec::default(),
        FARDRIVER_DATA_CHANNEL,
        Some(FARDRIVER_SERVICE_CHANNEL),
        &phase_frame,
        true,
    );

    let mut mos_temp_data = [0_u8; 12];
    mos_temp_data[10..12].copy_from_slice(&47_i16.to_le_bytes());
    let mos_temp_frame = FarDriverRecord::encode(0xb3, mos_temp_data);
    assert_generic_session_zero_alloc(
        "FarDriver 0xD6 MOSFET temperature record",
        FarDriverCodec::default(),
        FARDRIVER_DATA_CHANNEL,
        Some(FARDRIVER_SERVICE_CHANNEL),
        &mos_temp_frame,
        true,
    );

    let mut motor_soc_data = [0_u8; 12];
    motor_soc_data[0..2].copy_from_slice(&68_i16.to_le_bytes());
    motor_soc_data[3] = 84;
    let motor_soc_frame = FarDriverRecord::encode(0xb5, motor_soc_data);
    assert_generic_session_zero_alloc(
        "FarDriver 0xF4 motor temp and SOC record",
        FarDriverCodec::default(),
        FARDRIVER_DATA_CHANNEL,
        Some(FARDRIVER_SERVICE_CHANNEL),
        &motor_soc_frame,
        true,
    );
}

#[test]
fn expanded_standalone_bms_serial_codecs_do_not_allocate() {
    use cutout_protocols::protocols::bms::{
        daly::{DALY_NOTIFY_CHANNEL, DALY_SERVICE_CHANNEL, DalyBmsCodec},
        jbd::{JBD_CMD_BASIC_INFO, JBD_NOTIFY_CHANNEL, JBD_SERVICE_CHANNEL, JbdBmsCodec},
        jikong::{
            JIKONG_DATA_CHANNEL, JIKONG_FRAME_CELL_STATUS, JIKONG_RX_FRAME_LEN,
            JIKONG_SERVICE_CHANNEL, JikongBmsCodec, Jk02Layout,
        },
    };

    // JBD BMS 0x03 basic info frame.
    let mut jbd_payload = [0_u8; 27];
    jbd_payload[0..2].copy_from_slice(&5040_u16.to_be_bytes());
    jbd_payload[19] = 85;
    jbd_payload[22] = 2;
    jbd_payload[23..25].copy_from_slice(&2981_u16.to_be_bytes());
    jbd_payload[25..27].copy_from_slice(&3006_u16.to_be_bytes());
    let mut jbd = vec![0xdd, JBD_CMD_BASIC_INFO, 0x00, 27];
    jbd.extend_from_slice(&jbd_payload);
    let jbd_sum: u16 = jbd[2..]
        .iter()
        .fold(0_u16, |a, &b| a.wrapping_add(u16::from(b)));
    let jbd_crc = jbd_sum.wrapping_neg().to_be_bytes();
    jbd.extend_from_slice(&jbd_crc);
    jbd.push(0x77);
    assert_generic_session_zero_alloc(
        "JBD BMS basic info",
        JbdBmsCodec::default(),
        JBD_NOTIFY_CHANNEL,
        Some(JBD_SERVICE_CHANNEL),
        &jbd,
        true,
    );

    // Daly BMS D2 live frame (124-byte payload).
    let mut daly = vec![0xd2, 0x03, 124];
    let mut daly_body = [0_u8; 124];
    daly_body[80..82].copy_from_slice(&592_u16.to_be_bytes());
    daly_body[82..84].copy_from_slice(&30_000_u16.to_be_bytes());
    daly_body[84..86].copy_from_slice(&765_u16.to_be_bytes());
    daly.extend_from_slice(&daly_body);
    let mut daly_crc = 0xffff_u16;
    for &b in &daly {
        daly_crc ^= u16::from(b);
        for _ in 0..8 {
            daly_crc = if (daly_crc & 1) != 0 {
                (daly_crc >> 1) ^ 0xa001
            } else {
                daly_crc >> 1
            };
        }
    }
    daly.extend_from_slice(&daly_crc.to_le_bytes());
    assert_generic_session_zero_alloc(
        "Daly BMS D2 live",
        DalyBmsCodec::default(),
        DALY_NOTIFY_CHANNEL,
        Some(DALY_SERVICE_CHANNEL),
        &daly,
        true,
    );

    // Jikong JK02 300-byte cell status frame.
    let mut jk = [0_u8; JIKONG_RX_FRAME_LEN];
    jk[0..4].copy_from_slice(&[0x55, 0xaa, 0xeb, 0x90]);
    jk[4] = JIKONG_FRAME_CELL_STATUS;
    jk[150..154].copy_from_slice(&74_400_u32.to_le_bytes());
    jk[173] = 88;
    jk[299] = jk[..299].iter().fold(0_u8, |a, &b| a.wrapping_add(b));
    assert_generic_session_zero_alloc(
        "Jikong JK02 300-byte frame",
        JikongBmsCodec::with_layout(Jk02Layout::Cells32S),
        JIKONG_DATA_CHANNEL,
        Some(JIKONG_SERVICE_CHANNEL),
        &jk,
        true,
    );
}

#[test]
fn expanded_standalone_bms_extended_codecs_do_not_allocate() {
    use cutout_protocols::protocols::{
        bms::{
            ant::{ANT_CMD_STATUS, ANT_DATA_CHANNEL, ANT_SERVICE_CHANNEL, AntBmsCodec},
            ennoid::{
                ENNOID_NOTIFY_CHANNEL, ENNOID_SERVICE_CHANNEL, EnnoidBmsCodec,
                VESC_COMM_BMS_GET_VALUES,
            },
            greenway::{
                GREENWAY_DATA_CHANNEL, GREENWAY_REG_VOLTAGE, GREENWAY_SERVICE_CHANNEL,
                GreenwayBmsCodec,
            },
        },
        vesc_float::encode_vesc_frame,
    };

    // ANT BMS status frame.
    let mut ant = vec![0_u8; 90];
    ant[0..2].copy_from_slice(&[0x7e, 0xa1]);
    ant[2] = ANT_CMD_STATUS | 0x10;
    ant[5] = 84;
    ant[8] = 1;
    ant[9] = 1;
    ant[34..36].copy_from_slice(&3800_u16.to_le_bytes());
    ant[42..44].copy_from_slice(&4560_u16.to_le_bytes());
    let mut ant_crc = 0xffff_u16;
    for &b in &ant[1..] {
        ant_crc ^= u16::from(b);
        for _ in 0..8 {
            ant_crc = if (ant_crc & 1) != 0 {
                (ant_crc >> 1) ^ 0xa001
            } else {
                ant_crc >> 1
            };
        }
    }
    ant.extend_from_slice(&ant_crc.to_le_bytes());
    ant.extend_from_slice(&[0xaa, 0x55]);
    assert_generic_session_zero_alloc(
        "ANT BMS status",
        AntBmsCodec::default(),
        ANT_DATA_CHANNEL,
        Some(ANT_SERVICE_CHANNEL),
        &ant,
        true,
    );

    // Greenway BMS voltage frame.
    let mut gw = vec![0x47, 0x16, 0x01, GREENWAY_REG_VOLTAGE, 4];
    gw.extend_from_slice(&67_200_u32.to_le_bytes());
    gw.push(gw.iter().fold(0_u8, |a, &b| a.wrapping_add(b)));
    assert_generic_session_zero_alloc(
        "Greenway BMS voltage",
        GreenwayBmsCodec::default(),
        GREENWAY_DATA_CHANNEL,
        Some(GREENWAY_SERVICE_CHANNEL),
        &gw,
        true,
    );

    // ENNOID VESC-BMS COMM_BMS_GET_VALUES frame (scaled integers per vesc_bms_fw).
    let mut ennoid_payload = vec![VESC_COMM_BMS_GET_VALUES];
    for scaled in [
        75_600_000_i32,
        0_i32,
        -12_500_000_i32,
        -12_500_000_i32,
        1_200_i32,
        90_000_i32,
    ] {
        ennoid_payload.extend_from_slice(&scaled.to_be_bytes());
    }
    ennoid_payload.push(4);
    for mv in [4180_i16, 4181, 4182, 4183] {
        ennoid_payload.extend_from_slice(&mv.to_be_bytes());
    }
    ennoid_payload.extend(core::iter::repeat_n(0_u8, 4));
    ennoid_payload.push(1);
    ennoid_payload.extend_from_slice(&2650_i16.to_be_bytes());
    ennoid_payload.extend_from_slice(&2800_i16.to_be_bytes());
    ennoid_payload.extend_from_slice(&2700_i16.to_be_bytes());
    ennoid_payload.extend_from_slice(&4500_i16.to_be_bytes());
    ennoid_payload.extend_from_slice(&2650_i16.to_be_bytes());
    ennoid_payload.extend_from_slice(&880_i16.to_be_bytes());
    ennoid_payload.extend_from_slice(&990_i16.to_be_bytes());
    let ennoid = encode_vesc_frame(&ennoid_payload).expect("encode ennoid");
    assert_generic_session_zero_alloc(
        "ENNOID VESC-BMS values",
        EnnoidBmsCodec::default(),
        ENNOID_NOTIFY_CHANNEL,
        Some(ENNOID_SERVICE_CHANNEL),
        &ennoid,
        true,
    );
}

#[test]
fn tuya_ble_transport_hot_path_does_not_allocate() {
    // Two consecutive Tuya BLE Transport multi-fragment frames (FD50).
    let tuya_frag0: [u8; 7] = [0x00, 0x05, 0x31, 0xaa, 0xbb, 0xcc, 0xdd];
    let tuya_frag1: [u8; 2] = [0x01, 0xee];
    let tuya_frame2_frag0: [u8; 7] = [0x00, 0x05, 0x32, 0x11, 0x22, 0x33, 0x44];
    let tuya_frame2_frag1: [u8; 2] = [0x01, 0x55];
    let mut tuya = cutout_protocols::GenericReadOnlySession::new(
        cutout_protocols::protocols::tuya_ble::TuyaBleTransportCodec::default(),
    );
    let mut tuya_output = Vec::with_capacity(8);
    tuya.handle(
        SessionInput::LinkUp(LinkInfo {
            monotonic_ms: ms(1),
            max_write_len: Some(write_len(185)),
        }),
        &mut tuya_output,
    );
    tuya_output.clear();
    assert_no_allocations("Tuya BLE transport fragments", || {
        tuya.handle(
            SessionInput::Notification {
                channel: cutout_protocols::protocols::tuya_ble::TUYA_FD50_NOTIFY_CHANNEL,
                service: Some(cutout_protocols::protocols::tuya_ble::TUYA_FD50_SERVICE_CHANNEL),
                bytes: &tuya_frag0,
                monotonic_ms: ms(2),
            },
            &mut tuya_output,
        );
        tuya.handle(
            SessionInput::Notification {
                channel: cutout_protocols::protocols::tuya_ble::TUYA_FD50_NOTIFY_CHANNEL,
                service: Some(cutout_protocols::protocols::tuya_ble::TUYA_FD50_SERVICE_CHANNEL),
                bytes: &tuya_frag1,
                monotonic_ms: ms(3),
            },
            &mut tuya_output,
        );
        tuya_output.clear();
        tuya.handle(
            SessionInput::Notification {
                channel: cutout_protocols::protocols::tuya_ble::TUYA_FD50_NOTIFY_CHANNEL,
                service: Some(cutout_protocols::protocols::tuya_ble::TUYA_FD50_SERVICE_CHANNEL),
                bytes: &tuya_frame2_frag0,
                monotonic_ms: ms(4),
            },
            &mut tuya_output,
        );
        tuya.handle(
            SessionInput::Notification {
                channel: cutout_protocols::protocols::tuya_ble::TUYA_FD50_NOTIFY_CHANNEL,
                service: Some(cutout_protocols::protocols::tuya_ble::TUYA_FD50_SERVICE_CHANNEL),
                bytes: &tuya_frame2_frag1,
                monotonic_ms: ms(5),
            },
            &mut tuya_output,
        );
    });
    let frame = tuya
        .codec()
        .last_frame()
        .expect("second Tuya frame completed");
    assert_eq!(frame.frame_seq, 2);
    assert_eq!(frame.body.as_slice(), &[0x11, 0x22, 0x33, 0x44, 0x55]);
    assert_eq!(
        cutout_protocols::ReadOnlyProtocolCodec::silent_detection_evidence_count(tuya.codec()),
        2
    );
}
