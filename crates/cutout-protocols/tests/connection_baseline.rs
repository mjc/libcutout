use std::fmt::Write as _;
use std::fs;
use std::io::Cursor;
use std::path::Path;

use cutout_core::{
    ConnectionReadiness, MonotonicTimestamp, OwnedSessionInput, PevcapDirection, PevcapEncoding,
    PevcapEvent, PevcapReader, SessionOutput, TransportAction,
};
use cutout_protocols::{DeviceConnectionSession, DeviceDetectionEvent};

const MAX_TICKS_PER_GAP: usize = 200;

struct Case {
    name: &'static str,
    jsonl: &'static str,
}

const CASES: &[Case] = &[
    Case {
        name: "aero-veteran-live",
        jsonl: include_str!("../../cutout-cli/fixtures/pevcap/aero-veteran-live.jsonl"),
    },
    Case {
        name: "vesc-refloat-live",
        jsonl: include_str!("../../cutout-cli/fixtures/pevcap/vesc-refloat-live.jsonl"),
    },
    Case {
        name: "falcon-begode-banner",
        jsonl: include_str!("../../cutout-cli/fixtures/pevcap/falcon-begode-banner.jsonl"),
    },
    Case {
        name: "falcon-riding-60s",
        jsonl: include_str!("../../cutout-cli/fixtures/pevcap/falcon-riding-60s.jsonl"),
    },
    Case {
        name: "nf2557-disconnect-reconnect-fixed",
        jsonl: include_str!(
            "../fixtures/nosfet-aero/pevcap/nf2557-disconnect-reconnect-fixed.pevcap.jsonl"
        ),
    },
];

#[test]
fn connection_baseline() {
    for case in CASES {
        let actual = replay(case);
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/connection-baseline")
            .join(format!("{}.txt", case.name));
        if std::env::var("UPDATE_BASELINE").as_deref() == Ok("1") {
            fs::create_dir_all(path.parent().expect("baseline parent"))
                .expect("create baseline directory");
            fs::write(&path, &actual).expect("write baseline");
            continue;
        }
        let expected = fs::read_to_string(&path).unwrap_or_else(|error| {
            panic!(
                "missing baseline {}: {error}; first different line 1\nactual: {}",
                case.name,
                actual.lines().next().unwrap_or("<empty>")
            )
        });
        if expected != actual {
            let line = expected
                .lines()
                .zip(actual.lines())
                .position(|(left, right)| left != right)
                .map_or_else(
                    || expected.lines().count().min(actual.lines().count()) + 1,
                    |index| index + 1,
                );
            let want = expected.lines().nth(line - 1).unwrap_or("<end of file>");
            let got = actual.lines().nth(line - 1).unwrap_or("<end of file>");
            panic!(
                "baseline {} differs at line {line}\nexpected: {want}\nactual:   {got}",
                case.name
            );
        }
    }
}

#[test]
fn falcon_probe_expiry_window_is_before_attempt_deadline() {
    let (mut session, token, final_expiry) = prepared_falcon_riding_detection();
    while let Some(expiry) = session
        .detector()
        .next_probe_expiry(session.session_state())
    {
        if expiry == final_expiry {
            break;
        }
        let _ = session.expire_pending_probes(&token, expiry);
    }
    session.resolve(
        &token,
        true,
        MonotonicTimestamp::new(final_expiry.get() - 1),
    );
    assert_eq!(
        session.snapshot().connection.readiness,
        ConnectionReadiness::Pending
    );
    let _ = session.expire_pending_probes(&token, final_expiry);
    session.resolve(&token, true, final_expiry);
    assert_eq!(
        session.snapshot().connection.readiness,
        ConnectionReadiness::Verified
    );

    let (mut late, late_token, _) = prepared_falcon_riding_detection();
    late.resolve(&late_token, true, MonotonicTimestamp::new(15_000));
    assert_eq!(
        late.snapshot().connection.readiness,
        ConnectionReadiness::RecordOnly
    );
}

fn prepared_falcon_riding_detection() -> (
    DeviceConnectionSession,
    cutout_core::ConnectionAttemptToken,
    MonotonicTimestamp,
) {
    let mut reader = PevcapReader::new(
        Cursor::new(
            include_str!("../../cutout-cli/fixtures/pevcap/falcon-riding-60s.jsonl").as_bytes(),
        ),
        PevcapEncoding::Jsonl,
    )
    .expect("Falcon capture decodes");
    let gatt = reader.header().gatt_fingerprints.clone();
    let mut records = Vec::new();
    while let Some(event) = reader.next_event().expect("valid PEVCAP event") {
        if let PevcapEvent::Record(record) = event {
            records.push(record);
        }
    }
    let start = records.first().expect("capture has records").monotonic_ms;
    let mut session = DeviceConnectionSession::default();
    session.begin_attempt("peer".to_owned(), start);
    let token = session.snapshot().connection.token.expect("attempt token");
    assert!(session.session_state_mut().connection.connected(&token));
    let _ = session.observe_for_attempt(&token, DeviceDetectionEvent::Gatt { gatt: &gatt });
    for record in &records {
        match record.direction {
            PevcapDirection::Outbound => {
                if let Some(probe) =
                    cutout_protocols::begode_probe_for_request_payload(&record.bytes)
                {
                    let _ = session.observe_probe_write_at(&token, probe, record.monotonic_ms);
                }
            }
            PevcapDirection::Inbound => {
                let _ = session.observe_for_attempt(
                    &token,
                    DeviceDetectionEvent::NotificationOnChannel {
                        channel: record.characteristic,
                        service: record.service,
                        bytes: &record.bytes,
                    },
                );
                session.resolve(&token, false, record.monotonic_ms);
            }
            PevcapDirection::LinkUp | PevcapDirection::LinkDown => {}
        }
    }
    let synthetic_m = MonotonicTimestamp::new(
        records
            .last()
            .expect("capture has records")
            .monotonic_ms
            .get()
            + 1,
    );
    let _ =
        session.observe_probe_write_at(&token, cutout_core::PendingProbe::BegodeImu, synthetic_m);
    let final_expiry = MonotonicTimestamp::new(synthetic_m.get().saturating_add(2_001));
    (session, token, final_expiry)
}

#[allow(
    clippy::too_many_lines,
    reason = "Keeping the event ordering in one replay loop makes each trace auditable."
)]
fn replay(case: &Case) -> String {
    let mut reader = PevcapReader::new(Cursor::new(case.jsonl.as_bytes()), PevcapEncoding::Jsonl)
        .expect("PEVCAP fixture should decode");
    let fingerprints = reader.header().gatt_fingerprints.clone();
    let write_limit = reader.header().write_limit;
    let mut output = String::new();
    let mut session = DeviceConnectionSession::default();
    let mut token = None;
    let mut gatt_sent = false;
    let mut live_link_sent = false;
    let mut verified_at = None;
    let mut verification_times = Vec::new();
    let mut steps = 0usize;
    let mut previous_time = 0u64;
    let mut reconnect_time_shift = 0u64;
    let mut last_notification: Option<(
        cutout_core::GattChannel,
        Option<cutout_core::GattChannel>,
        Vec<u8>,
    )> = None;
    let mut first_speed = None;
    let mut last_speed = None;
    let mut highest_abs_speed = None;
    let mut skipped_steps = 0usize;

    let mut records = Vec::new();
    while let Some(event) = reader.next_event().expect("valid PEVCAP event") {
        if let PevcapEvent::Record(record) = event {
            records.push(record);
        }
    }
    let mut seen_speed = None;
    let mut synthetic_reconnect_done = false;
    for (record_index, record) in records.iter().enumerate() {
        let source_time = record.monotonic_ms;
        let at = MonotonicTimestamp::new(source_time.get().saturating_add(reconnect_time_shift));
        if token.is_none() {
            session.begin_attempt("peer".to_owned(), at);
            token = session.snapshot().connection.token;
            let current = token.as_ref().expect("attempt token");
            session.session_state_mut().connection.connected(current);
        }
        let current = token.as_ref().expect("attempt token");
        while let Some(expiry) = session
            .detector()
            .next_probe_expiry(session.session_state())
            .filter(|expiry| *expiry <= at)
        {
            let _ = session.expire_pending_probes(current, expiry);
            log_step(
                &mut output,
                &mut steps,
                "synthetic_probe_expired",
                expiry,
                &mut session,
                current,
                None,
            );
            if session
                .detector()
                .next_probe_expiry(session.session_state())
                .is_none()
            {
                session.resolve(current, true, expiry);
                if session.snapshot().connection.readiness == ConnectionReadiness::Verified {
                    if verified_at.is_none() {
                        verified_at = Some(expiry.get());
                        verification_times.push(expiry.get());
                    }
                    if !live_link_sent {
                        if let Some(step) =
                            session.ingest(current, &first_link_input(expiry, write_limit))
                        {
                            log_step(
                                &mut output,
                                &mut steps,
                                "synthetic_link_up_after_verify",
                                expiry,
                                &mut session,
                                current,
                                Some(&step),
                            );
                        }
                        live_link_sent = true;
                    }
                    log_step(
                        &mut output,
                        &mut steps,
                        "synthetic_detection_finished",
                        expiry,
                        &mut session,
                        current,
                        None,
                    );
                }
            }
        }
        if session.snapshot().connection.readiness == ConnectionReadiness::Verified {
            let mut ticks = 0usize;
            while let Some(wake) = session
                .next_wakeup_at(current, true)
                .filter(|wake| *wake <= at)
            {
                ticks += 1;
                assert!(
                    ticks <= MAX_TICKS_PER_GAP,
                    "{} hit the per-gap tick limit before record at {}",
                    case.name,
                    at.get()
                );
                let tick_input = OwnedSessionInput::Tick { monotonic_ms: wake };
                if let Some(step) = session.ingest(current, &tick_input) {
                    let speed = step.telemetry.speed.map(|value| value.value.get());
                    remember_speed(&mut first_speed, &mut last_speed, speed);
                    remember_highest_abs_speed(&mut highest_abs_speed, speed);
                    seen_speed = speed.or(seen_speed);
                    log_step(
                        &mut output,
                        &mut steps,
                        "tick",
                        wake,
                        &mut session,
                        current,
                        Some(&step),
                    );
                }
            }
        }
        if !gatt_sent && !fingerprints.is_empty() {
            let resolution = session.observe_for_attempt(
                current,
                DeviceDetectionEvent::Gatt {
                    gatt: &fingerprints,
                },
            );
            log_step(
                &mut output,
                &mut steps,
                "gatt",
                at,
                &mut session,
                current,
                None,
            );
            gatt_sent = true;
            let _ = resolution;
        }

        match record.direction {
            PevcapDirection::LinkUp => {
                if session.snapshot().connection.readiness == ConnectionReadiness::Verified {
                    if let Some(step) = session.ingest(
                        current,
                        &OwnedSessionInput::LinkUp {
                            monotonic_ms: at,
                            max_write_len: record.link_max_write_len.or(write_limit),
                        },
                    ) {
                        log_step(
                            &mut output,
                            &mut steps,
                            "link_up",
                            at,
                            &mut session,
                            current,
                            Some(&step),
                        );
                    }
                    live_link_sent = true;
                } else {
                    let _ = session.session_state_mut().connection.connected(current);
                    log_step(
                        &mut output,
                        &mut steps,
                        "link_up_pending",
                        at,
                        &mut session,
                        current,
                        None,
                    );
                }
            }
            PevcapDirection::LinkDown => {
                let (next, retry_at) = drop_and_admit_retry(
                    &mut session,
                    &mut output,
                    &mut steps,
                    current,
                    at,
                    last_notification.as_ref(),
                    false,
                    case.name,
                );
                token = Some(next);
                gatt_sent = false;
                live_link_sent = false;
                verified_at = None;
                let current = token.as_ref().expect("retry token");
                log_step(
                    &mut output,
                    &mut steps,
                    "synthetic_retry_admitted_connected",
                    retry_at,
                    &mut session,
                    current,
                    None,
                );
            }
            PevcapDirection::Inbound => {
                let current = token.as_ref().expect("attempt token");
                // iOS `receiveAcceptedNotification` calls `observeDetectionNotification`
                // before checking `isDetectingProtocol`; successful promotion falls through
                // to `ingestAcceptedLiveNotification` with the same bytes in that callback.
                let _ = session.observe_for_attempt(
                    current,
                    DeviceDetectionEvent::NotificationOnChannel {
                        channel: record.characteristic,
                        service: record.service,
                        bytes: &record.bytes,
                    },
                );
                // Pending-only detector observations in the first capture pass are counted,
                // while the baseline keeps only the later state transition or emitted data.
                if session.snapshot().connection.readiness == ConnectionReadiness::Pending {
                    skipped_steps += 1;
                } else {
                    log_step(
                        &mut output,
                        &mut steps,
                        "notification_observe",
                        at,
                        &mut session,
                        current,
                        None,
                    );
                }
                session.resolve(current, false, at);
                if session.snapshot().connection.readiness == ConnectionReadiness::Pending {
                    skipped_steps += 1;
                } else {
                    log_step(
                        &mut output,
                        &mut steps,
                        "resolve_detection",
                        at,
                        &mut session,
                        current,
                        None,
                    );
                }
                if session.snapshot().connection.readiness == ConnectionReadiness::Verified {
                    if verified_at.is_none() {
                        verified_at = Some(at.get());
                        verification_times.push(at.get());
                    }
                    if !live_link_sent {
                        if let Some(step) = session.ingest(
                            current,
                            &OwnedSessionInput::LinkUp {
                                monotonic_ms: at,
                                max_write_len: write_limit,
                            },
                        ) {
                            log_step(
                                &mut output,
                                &mut steps,
                                "link_up_after_verify",
                                at,
                                &mut session,
                                current,
                                Some(&step),
                            );
                        }
                        live_link_sent = true;
                    }
                    last_notification =
                        Some((record.characteristic, record.service, record.bytes.to_vec()));
                    if let Some(step) = session.ingest(
                        current,
                        &OwnedSessionInput::Notification {
                            channel: record.characteristic,
                            service: record.service,
                            bytes: record.bytes.to_vec(),
                            monotonic_ms: at,
                        },
                    ) {
                        let speed = step.telemetry.speed.map(|value| value.value.get());
                        remember_speed(&mut first_speed, &mut last_speed, speed);
                        remember_highest_abs_speed(&mut highest_abs_speed, speed);
                        seen_speed = speed.or(seen_speed);
                        log_step(
                            &mut output,
                            &mut steps,
                            "notification_ingest",
                            at,
                            &mut session,
                            current,
                            Some(&step),
                        );
                    }
                }
            }
            PevcapDirection::Outbound => {
                // Captured app writes are historical inputs, never engine outputs.
                if let Some(probe) =
                    cutout_protocols::begode_probe_for_request_payload(&record.bytes)
                {
                    let _ = session.observe_probe_write_at(current, probe, at);
                    log_step(
                        &mut output,
                        &mut steps,
                        "probe_write_observed",
                        at,
                        &mut session,
                        current,
                        None,
                    );
                }
                log_step(
                    &mut output,
                    &mut steps,
                    "outbound_ignored",
                    at,
                    &mut session,
                    current,
                    None,
                );
            }
        }
        previous_time = at.get();
        if case.name == "nf2557-disconnect-reconnect-fixed"
            && !synthetic_reconnect_done
            && record_index + 1 >= records.len() / 2
            && verified_at.is_some()
            && seen_speed.is_some()
        {
            // The source capture contains one LinkUp and no LinkDown. This deterministic
            // reconnect is synthetic and is inserted after a complete captured notification,
            // once the first half has verified and supplied telemetry.
            {
                let current = token.as_ref().expect("attempt token");
                let (next, retry_at) = drop_and_admit_retry(
                    &mut session,
                    &mut output,
                    &mut steps,
                    current,
                    at,
                    last_notification.as_ref(),
                    true,
                    case.name,
                );
                token = Some(next);
                reconnect_time_shift = retry_at.get().saturating_sub(source_time.get());
                let current = token.as_ref().expect("retry token");
                log_step(
                    &mut output,
                    &mut steps,
                    "synthetic_retry_admitted_connected",
                    retry_at,
                    &mut session,
                    current,
                    None,
                );
                gatt_sent = false;
                live_link_sent = false;
                verified_at = None;
                synthetic_reconnect_done = true;
            }
        }
    }
    if case.name == "falcon-riding-60s" {
        let current = token.as_ref().expect("attempt token");
        // The capture ends before the app's final Begode probe. Its observed N and V
        // writes are retained as recorded; M is the next query admitted after that trace.
        let imu_probe = MonotonicTimestamp::new(previous_time.saturating_add(1));
        let _ = session.observe_probe_write_at(
            current,
            cutout_core::PendingProbe::BegodeImu,
            imu_probe,
        );
        log_step(
            &mut output,
            &mut steps,
            "synthetic_probe_write_observed",
            imu_probe,
            &mut session,
            current,
            None,
        );
        while let Some(expiry) = session
            .detector()
            .next_probe_expiry(session.session_state())
        {
            let _ = session.expire_pending_probes(current, expiry);
            log_step(
                &mut output,
                &mut steps,
                "synthetic_probe_expired",
                expiry,
                &mut session,
                current,
                None,
            );
            if session
                .detector()
                .next_probe_expiry(session.session_state())
                .is_none()
            {
                session.resolve(current, true, expiry);
                if session.snapshot().connection.readiness == ConnectionReadiness::Verified {
                    verified_at = Some(expiry.get());
                    verification_times.push(expiry.get());
                    if let Some(step) =
                        session.ingest(current, &first_link_input(expiry, write_limit))
                    {
                        log_step(
                            &mut output,
                            &mut steps,
                            "synthetic_link_up_after_verify",
                            expiry,
                            &mut session,
                            current,
                            Some(&step),
                        );
                    }
                    log_step(
                        &mut output,
                        &mut steps,
                        "synthetic_detection_finished",
                        expiry,
                        &mut session,
                        current,
                        None,
                    );
                }
            }
        }
    }
    if case.name.starts_with("falcon-") {
        let current = token.as_ref().expect("attempt token");
        assert_eq!(
            session.snapshot().connection.readiness,
            ConnectionReadiness::Verified,
            "{} should verify after all recorded and app-admitted probes expire",
            case.name
        );
        // Both captures verify too late to cover live telemetry, so replay all notifications
        // again at later synthetic times. Keep only state or output changes in this second
        // pass, and count identical observations as skipped steps.
        let first_record_time = records.first().expect("capture has records").monotonic_ms;
        let replay_start = previous_time.max(verified_at.expect("verification time")) + 1;
        let mut previous_view = String::new();
        for record in records
            .iter()
            .filter(|record| record.direction == PevcapDirection::Inbound)
        {
            let at = MonotonicTimestamp::new(
                replay_start + record.monotonic_ms.get() - first_record_time.get(),
            );
            let _ = session.observe_for_attempt(
                current,
                DeviceDetectionEvent::NotificationOnChannel {
                    channel: record.characteristic,
                    service: record.service,
                    bytes: &record.bytes,
                },
            );
            session.resolve(current, false, at);
            if session.snapshot().connection.readiness != ConnectionReadiness::Verified {
                skipped_steps += 1;
                continue;
            }
            if let Some(step) = session.ingest(
                current,
                &OwnedSessionInput::Notification {
                    channel: record.characteristic,
                    service: record.service,
                    bytes: record.bytes.to_vec(),
                    monotonic_ms: at,
                },
            ) {
                let speed = step.telemetry.speed.map(|value| value.value.get());
                remember_speed(&mut first_speed, &mut last_speed, speed);
                remember_highest_abs_speed(&mut highest_abs_speed, speed);
                let current_view = format!(
                    "{}:{:?}:{:?}:{:?}:{:?}:{}",
                    readiness(session.snapshot().connection.readiness),
                    step.telemetry.speed.map(|v| v.value.get()),
                    step.telemetry.voltage.map(|v| v.value.get()),
                    step.telemetry
                        .battery_level_estimated
                        .map(|v| v.value.get()),
                    session
                        .next_wakeup_at(current, true)
                        .map(MonotonicTimestamp::as_milliseconds),
                    output_signature(&step)
                );
                if current_view == previous_view {
                    skipped_steps += 1;
                } else {
                    log_step(
                        &mut output,
                        &mut steps,
                        "synthetic_notification_ingest",
                        at,
                        &mut session,
                        current,
                        Some(&step),
                    );
                    previous_view = current_view;
                }
            }
        }
    }
    if case.name == "aero-veteran-live" || case.name == "vesc-refloat-live" {
        let start = previous_time;
        let end = start.saturating_add(5_000);
        let mut ticks = 0usize;
        while let Some(wake) = token
            .as_ref()
            .and_then(|t| session.next_wakeup_at(t, true))
            .filter(|wake| *wake <= MonotonicTimestamp::new(end))
        {
            ticks += 1;
            assert!(
                ticks <= MAX_TICKS_PER_GAP,
                "{} hit the quiet-period tick limit",
                case.name
            );
            let current = token.as_ref().expect("attempt token");
            if let Some(step) =
                session.ingest(current, &OwnedSessionInput::Tick { monotonic_ms: wake })
            {
                let speed = step.telemetry.speed.map(|value| value.value.get());
                remember_speed(&mut first_speed, &mut last_speed, speed);
                remember_highest_abs_speed(&mut highest_abs_speed, speed);
                seen_speed = speed.or(seen_speed);
                log_step(
                    &mut output,
                    &mut steps,
                    "synthetic_quiet_tick",
                    wake,
                    &mut session,
                    current,
                    Some(&step),
                );
            }
        }
    }
    assert!(
        verified_at.is_some(),
        "{} never verified a device",
        case.name
    );
    assert!(
        first_speed.is_some(),
        "{} never produced a speed",
        case.name
    );
    assert_ne!(
        last_field(&output, "voltage="),
        "none",
        "{} never produced a voltage",
        case.name
    );
    if case.name == "vesc-refloat-live" {
        assert_eq!(
            session
                .snapshot()
                .identity
                .map(|identity| protocol(identity.protocol)),
            Some("vesc")
        );
        // The realtime response in this capture decodes a real speed value; preserve it as
        // observed rather than inferring wheel geometry or telemetry from the capture label.
    }
    writeln!(output, "summary steps={steps} skipped_steps={skipped_steps} verified_at={} protocol={} vehicle={} speed_first={} speed_last={} speed_highest_abs={} voltage={} battery={} synthetic_retry_time_shift_ms={reconnect_time_shift}",
        if verification_times.is_empty() { "none".to_owned() } else { verification_times.iter().map(u64::to_string).collect::<Vec<_>>().join(",") },
        session.snapshot().identity.map_or("none", |i| protocol(i.protocol)),
        session.snapshot().identity.map_or("none", |i| vehicle(i.vehicle_kind())),
        first_speed.map_or_else(|| "none".to_owned(), format_speed),
        last_speed.map_or_else(|| "none".to_owned(), format_speed),
        highest_abs_speed.map_or_else(|| "none".to_owned(), format_speed),
        last_field(&output, "voltage="),
        last_field(&output, "battery=" )).unwrap();
    output
}

fn first_link_input(
    at: MonotonicTimestamp,
    max_write_len: Option<cutout_core::TransportWriteLimit>,
) -> OwnedSessionInput {
    OwnedSessionInput::LinkUp {
        monotonic_ms: at,
        max_write_len,
    }
}

fn output_signature(step: &cutout_protocols::DeviceConnectionStep) -> String {
    step.result
        .outputs
        .iter()
        .map(|output| match output {
            SessionOutput::Transport(TransportAction::Subscribe { channel }) => {
                format!("subscribe:{}", channel_hex(*channel))
            }
            SessionOutput::Transport(TransportAction::Write {
                channel,
                mode,
                bytes,
            }) => format!("write:{}:{mode:?}:{}", channel_hex(*channel), bytes.len()),
            SessionOutput::Transport(TransportAction::Disconnect) => "disconnect".to_owned(),
            SessionOutput::Event(event) => match event {
                cutout_core::DeviceEvent::LinkUp(_) => "event:LinkUp".to_owned(),
                cutout_core::DeviceEvent::LinkDown => "event:LinkDown".to_owned(),
                cutout_core::DeviceEvent::Tick { .. } => "event:Tick".to_owned(),
                cutout_core::DeviceEvent::Telemetry(_) => "event:Telemetry".to_owned(),
                cutout_core::DeviceEvent::ReadOnlyResponse(_) => {
                    "event:ReadOnlyResponse".to_owned()
                }
                cutout_core::DeviceEvent::ControlRefusal(_) => "event:ControlRefusal".to_owned(),
                cutout_core::DeviceEvent::Diagnostics(_) => "event:Diagnostics".to_owned(),
                cutout_core::DeviceEvent::DiagnosticError(_) => "event:DiagnosticError".to_owned(),
            },
            SessionOutput::NotificationIngest(_) => "notification_ingest".to_owned(),
        })
        .collect::<Vec<_>>()
        .join(",")
}

#[allow(
    clippy::too_many_arguments,
    reason = "One replay helper keeps captured and synthetic link loss behavior identical."
)]
fn drop_and_admit_retry(
    session: &mut DeviceConnectionSession,
    output: &mut String,
    steps: &mut usize,
    token: &cutout_core::ConnectionAttemptToken,
    at: MonotonicTimestamp,
    last_notification: Option<&(
        cutout_core::GattChannel,
        Option<cutout_core::GattChannel>,
        Vec<u8>,
    )>,
    synthetic: bool,
    case: &str,
) -> (cutout_core::ConnectionAttemptToken, MonotonicTimestamp) {
    session.link_down(token);
    log_step(
        output,
        steps,
        if synthetic {
            "synthetic_link_down"
        } else {
            "link_down"
        },
        at,
        session,
        token,
        None,
    );
    if let Some((channel, service, bytes)) = last_notification {
        let rejected = session.ingest(
            token,
            &OwnedSessionInput::Notification {
                channel: *channel,
                service: *service,
                bytes: bytes.clone(),
                monotonic_ms: at,
            },
        );
        log_step(
            output,
            steps,
            "synthetic_stale_notification_rejected",
            at,
            session,
            token,
            None,
        );
        assert!(
            rejected.is_none(),
            "link-down must reject input with the old token"
        );
    }
    let retry = session
        .session_state_mut()
        .connection
        .request_retry(token, at, 0);
    let retry = match retry {
        cutout_core::ConnectionRetryDecision::Scheduled(retry) => retry,
        other => panic!("{case} retry was not scheduled: {other:?}"),
    };
    let retry_at = retry.deadline();
    let next = session
        .admit_retry(retry.token(), retry_at)
        .expect("admit retry at Rust deadline");
    assert!(session.session_state_mut().connection.connected(&next));
    (next, retry_at)
}

fn remember_speed(first: &mut Option<i32>, last: &mut Option<i32>, value: Option<i32>) {
    if let Some(value) = value {
        first.get_or_insert(value);
        *last = Some(value);
    }
}
fn remember_highest_abs_speed(highest: &mut Option<i32>, value: Option<i32>) {
    if let Some(value) = value {
        let magnitude = value.abs();
        if highest.is_none_or(|previous| magnitude > previous) {
            *highest = Some(magnitude);
        }
    }
}
fn format_speed(value: i32) -> String {
    format!("{value}mmps")
}
fn last_field(output: &str, key: &str) -> String {
    output
        .lines()
        .rev()
        .find_map(|line| {
            line.split_whitespace().find_map(|field| {
                field
                    .strip_prefix(key)
                    .filter(|value| *value != "none")
                    .map(str::to_owned)
            })
        })
        .unwrap_or_else(|| "none".to_owned())
}

fn log_step(
    output: &mut String,
    steps: &mut usize,
    kind: &str,
    at: MonotonicTimestamp,
    session: &mut DeviceConnectionSession,
    token: &cutout_core::ConnectionAttemptToken,
    step: Option<&cutout_protocols::DeviceConnectionStep>,
) {
    *steps += 1;
    let snapshot = session.snapshot();
    let identity = snapshot.identity;
    let telemetry = step.map_or_else(
        || session.session_state().current_telemetry(),
        |s| s.telemetry,
    );
    let mut outputs = Vec::new();
    if let Some(step) = step {
        // The native app submits engine-owned query writes and reports the receipt to Rust.
        // Simulate successful submission of only these engine outputs; captured Outbound records
        // remain ignored and never stand in for current engine output.
        for item in &step.result.outputs {
            match item {
                SessionOutput::Transport(TransportAction::Subscribe { channel }) => {
                    outputs.push(format!("subscribe:{}", channel_hex(*channel)));
                }
                SessionOutput::Transport(TransportAction::Write {
                    channel,
                    bytes,
                    mode,
                }) => outputs.push(format!(
                    "write:{}:{mode:?}:{}",
                    channel_hex(*channel),
                    hex::encode(bytes.as_slice())
                )),
                SessionOutput::Transport(TransportAction::Disconnect) => {
                    outputs.push("disconnect".to_owned());
                }
                SessionOutput::Event(event) => outputs.push(format!(
                    "event:{}",
                    match event {
                        cutout_core::DeviceEvent::LinkUp(_) => "LinkUp",
                        cutout_core::DeviceEvent::LinkDown => "LinkDown",
                        cutout_core::DeviceEvent::Tick { .. } => "Tick",
                        cutout_core::DeviceEvent::Telemetry(_) => "Telemetry",
                        cutout_core::DeviceEvent::ReadOnlyResponse(_) => "ReadOnlyResponse",
                        cutout_core::DeviceEvent::ControlRefusal(_) => "ControlRefusal",
                        cutout_core::DeviceEvent::Diagnostics(_) => "Diagnostics",
                        cutout_core::DeviceEvent::DiagnosticError(_) => "DiagnosticError",
                    }
                )),
                SessionOutput::NotificationIngest(_) => {
                    outputs.push("notification_ingest".to_owned());
                }
            }
            if let SessionOutput::Transport(TransportAction::Write { bytes, .. }) = item
                && let Some(query) = bytes.application_query()
            {
                let _ = session.mark_application_query_transport(
                    token,
                    query.id.get(),
                    0,
                    1,
                    cutout_core::ApplicationQueryTransportStatus::Submitted,
                    at,
                );
            }
        }
    }
    let wake = session
        .next_wakeup_at(token, true)
        .map_or_else(|| "none".to_owned(), |t| t.get().to_string());
    writeln!(output, "step={steps:04} t={} input={} readiness={} protocol={} vehicle={} outputs=[{}] wake={} speed={} voltage={} battery={}",
        at.get(), kind, readiness(snapshot.connection.readiness), identity.map_or("none", |i| protocol(i.protocol)), identity.map_or("none", |i| vehicle(i.vehicle_kind())), outputs.join(","), wake,
        telemetry.speed.map_or_else(|| "none".to_owned(), |v| v.value.get().to_string()),
        telemetry.voltage.map_or_else(|| "none".to_owned(), |v| v.value.get().to_string()),
        telemetry.battery_level_estimated.map_or_else(|| "none".to_owned(), |v| v.value.get().to_string())).unwrap();
}

fn channel_hex(channel: cutout_core::GattChannel) -> String {
    hex::encode(channel.as_bytes())
}
fn readiness(value: ConnectionReadiness) -> &'static str {
    match value {
        ConnectionReadiness::Disconnected => "disconnected",
        ConnectionReadiness::Pending => "pending",
        ConnectionReadiness::Verified => "verified",
        ConnectionReadiness::RecordOnly => "record_only",
        ConnectionReadiness::Failed => "failed",
        ConnectionReadiness::Conflicted => "conflicted",
    }
}
fn protocol(value: cutout_core::ProtocolFamily) -> &'static str {
    match value {
        cutout_core::ProtocolFamily::VeteranLeaperkimNosfet => "aero",
        cutout_core::ProtocolFamily::Vesc => "vesc",
        cutout_core::ProtocolFamily::BegodeGotway => "begode",
        _ => "other",
    }
}
fn vehicle(value: cutout_core::VehicleKind) -> &'static str {
    match value {
        cutout_core::VehicleKind::ElectricUnicycle => "euc",
        cutout_core::VehicleKind::Onewheel => "onewheel",
        cutout_core::VehicleKind::Scooter => "scooter",
        cutout_core::VehicleKind::Eskate => "skateboard",
        cutout_core::VehicleKind::Ebike => "ebike",
        cutout_core::VehicleKind::Emoto => "emoto",
        cutout_core::VehicleKind::Unknown => "unknown",
    }
}
