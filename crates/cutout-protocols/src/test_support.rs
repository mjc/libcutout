//! Shared behavioral test harness for PEV protocol decoders and frame reassemblers.
//!
//! Every protocol family can run the standard edge-case matrix (1-byte fragmentation,
//! BLE 20-byte MTU chunking, coalesced bursts, corrupt checksum/garbage recovery,
//! disconnect `reset()`, and `valid -> omitted -> invalid -> valid` retention) through
//! these helpers.

use cutout_core::{
    ControlRefusalReason, DeviceCommand, DeviceEvent, GattChannel, HostSession, LightState,
    MonotonicTimestamp, ProtocolFamily, ProtocolSession, SessionInput, SessionOutput,
    TelemetryDelta,
};

use crate::protocols::{GenericReadOnlySession, ReadOnlyProtocolCodec};
use crate::{NotificationBufferState, ReadOnlyNotificationDecoder};

/// Runs a `ReadOnlyProtocolCodec` over a sequence of notification chunks and returns
/// all emitted `DeviceEvent`s with timestamps normalized to 0.
#[allow(dead_code)]
pub(crate) fn collect_codec_events<C: ReadOnlyProtocolCodec>(
    codec: &mut C,
    channel: GattChannel,
    service: Option<GattChannel>,
    chunks: &[&[u8]],
) -> Vec<DeviceEvent> {
    let mut events = Vec::new();
    for (index, chunk) in chunks.iter().enumerate() {
        let mut out = Vec::new();
        let ts = MonotonicTimestamp::new(100 + u64::try_from(index).unwrap_or(0));
        codec.ingest_notification(channel, service, chunk, ts, &mut out);
        for item in out {
            if let SessionOutput::Event(event) = item {
                events.push(event);
            }
        }
    }
    strip_timestamps(events)
}

/// Runs the full standard behavioral matrix on any streaming `ReadOnlyProtocolCodec`:
/// 1-byte chunking, 20-byte MTU chunking, 3x coalesced burst, garbage+corrupt recovery,
/// `reset()` partial-buffer discard, and refusal of write/control commands.
#[allow(dead_code)]
pub(crate) fn assert_streaming_codec_matrix<C: ReadOnlyProtocolCodec + Default>(
    channel: GattChannel,
    service: Option<GattChannel>,
    valid_frame: &[u8],
    corrupt_frame: &[u8],
) -> Vec<DeviceEvent> {
    let whole = collect_codec_events(&mut C::default(), channel, service, &[valid_frame]);
    assert_ne!(
        whole.len(),
        0,
        "valid golden frame must emit at least one semantic event"
    );

    let single_bytes: Vec<&[u8]> = valid_frame.chunks(1).collect();
    let by_byte = collect_codec_events(&mut C::default(), channel, service, &single_bytes);
    assert_eq!(
        by_byte, whole,
        "1-byte fragmentation must match whole frame"
    );

    let mtu_chunks: Vec<&[u8]> = valid_frame.chunks(20).collect();
    let by_mtu = collect_codec_events(&mut C::default(), channel, service, &mtu_chunks);
    assert_eq!(
        by_mtu, whole,
        "20-byte BLE MTU fragmentation must match whole frame"
    );

    let mut burst = Vec::with_capacity(valid_frame.len() * 3);
    burst.extend_from_slice(valid_frame);
    burst.extend_from_slice(valid_frame);
    burst.extend_from_slice(valid_frame);
    let burst_events = collect_codec_events(&mut C::default(), channel, service, &[&burst]);
    assert_eq!(
        burst_events.len(),
        whole.len() * 3,
        "3x coalesced burst must decode all 3 frames"
    );

    let mut noisy = Vec::new();
    noisy.extend_from_slice(&[0xff, 0x00, 0x13, 0x37, 0x99]);
    noisy.extend_from_slice(corrupt_frame);
    noisy.extend_from_slice(valid_frame);
    let recovered: Vec<_> = collect_codec_events(&mut C::default(), channel, service, &[&noisy])
        .into_iter()
        .filter(|e| {
            !matches!(
                e,
                DeviceEvent::Diagnostics(_) | DeviceEvent::DiagnosticError(_)
            )
        })
        .collect();
    assert_eq!(
        recovered, whole,
        "decoder must recover from leading garbage + corrupt frame and decode following valid frame"
    );

    let mut reset_codec = C::default();
    let half = valid_frame.len() / 2;
    let _ = collect_codec_events(&mut reset_codec, channel, service, &[&valid_frame[..half]]);
    reset_codec.reset();
    let after_reset = collect_codec_events(&mut reset_codec, channel, service, &[valid_frame]);
    assert_eq!(
        after_reset, whole,
        "valid frame after reset() must decode cleanly"
    );

    let mut session = GenericReadOnlySession::<C>::default();
    let mut cmd_out = Vec::new();
    session.handle(
        SessionInput::Command(DeviceCommand::SetLights(LightState::On)),
        &mut cmd_out,
    );
    assert!(
        cmd_out.iter().any(|out| matches!(
            out,
            SessionOutput::Event(DeviceEvent::ControlRefusal(refusal))
                if refusal.reason == ControlRefusalReason::UnsupportedCommand
        )),
        "read-only protocol session must refuse write/control commands"
    );

    whole
}

/// Collects only `DeviceEvent` outputs produced while feeding a sequence of notification chunks.
pub(crate) fn collect_events<D: ReadOnlyNotificationDecoder>(
    decoder: &mut D,
    family: ProtocolFamily,
    channel: GattChannel,
    chunks: &[&[u8]],
    start_ms: u64,
) -> Vec<DeviceEvent> {
    let mut all_events = Vec::new();
    for (index, chunk) in chunks.iter().enumerate() {
        let mut sink = Vec::new();
        let ts = MonotonicTimestamp::new(start_ms + u64::try_from(index).unwrap_or(0));
        decoder.handle_notification(family, channel, chunk, ts, &mut sink);
        for output in sink {
            if let SessionOutput::Event(event) = output {
                all_events.push(event);
            }
        }
    }
    all_events
}

/// Feeds a single golden frame whole, byte-by-byte, and in 20-byte BLE MTU chunks,
/// asserting that all three produce the exact same semantic `DeviceEvent`s (normalized
/// to timestamp 0 for comparison).
pub(crate) fn assert_fragmentation_matches_whole_frame<D: ReadOnlyNotificationDecoder + Default>(
    family: ProtocolFamily,
    channel: GattChannel,
    frame: &[u8],
) -> Vec<DeviceEvent> {
    let whole = strip_timestamps(collect_events(
        &mut D::default(),
        family,
        channel,
        &[frame],
        100,
    ));
    assert!(
        !whole.is_empty(),
        "golden frame must emit at least one semantic event"
    );

    let single_bytes: Vec<&[u8]> = frame.chunks(1).collect();
    let byte_by_byte = strip_timestamps(collect_events(
        &mut D::default(),
        family,
        channel,
        &single_bytes,
        100,
    ));
    assert_eq!(
        byte_by_byte, whole,
        "1-byte chunking must match whole-frame decoding"
    );

    let mtu_chunks: Vec<&[u8]> = frame.chunks(20).collect();
    let by_mtu = strip_timestamps(collect_events(
        &mut D::default(),
        family,
        channel,
        &mtu_chunks,
        100,
    ));
    assert_eq!(
        by_mtu, whole,
        "20-byte BLE MTU chunking must match whole-frame decoding"
    );

    whole
}

/// Feeds `count` back-to-back copies of `frame` inside a single notification and asserts
/// that every copy decodes cleanly without dropping trailing frames.
pub(crate) fn assert_coalesced_burst_decodes_all<D: ReadOnlyNotificationDecoder + Default>(
    family: ProtocolFamily,
    channel: GattChannel,
    frame: &[u8],
    count: usize,
) {
    let single = strip_timestamps(collect_events(
        &mut D::default(),
        family,
        channel,
        &[frame],
        100,
    ));
    let mut burst = Vec::with_capacity(frame.len() * count);
    for _ in 0..count {
        burst.extend_from_slice(frame);
    }
    let decoded = strip_timestamps(collect_events(
        &mut D::default(),
        family,
        channel,
        &[&burst],
        100,
    ));
    assert_eq!(
        decoded.len(),
        single.len() * count,
        "coalesced burst of {count} frames must decode every frame"
    );
}

/// Prefixes leading garbage bytes and a corrupted frame immediately before a valid frame,
/// asserting that the corrupt frame does not prevent the subsequent valid frame from decoding.
pub(crate) fn assert_recovers_after_garbage_and_corrupt<
    D: ReadOnlyNotificationDecoder + Default,
>(
    family: ProtocolFamily,
    channel: GattChannel,
    corrupt_frame: &[u8],
    valid_frame: &[u8],
) {
    let expected = strip_timestamps(collect_events(
        &mut D::default(),
        family,
        channel,
        &[valid_frame],
        100,
    ));
    assert_ne!(
        expected.len(),
        0,
        "valid frame must emit at least one semantic event"
    );

    let mut corrupt_stream = Vec::new();
    corrupt_stream.extend_from_slice(&[0xff, 0x00, 0x13, 0x37, 0x99]);
    corrupt_stream.extend_from_slice(corrupt_frame);

    let events = strip_timestamps(collect_events(
        &mut D::default(),
        family,
        channel,
        &[&corrupt_stream, valid_frame],
        100,
    ));
    let non_diagnostic: Vec<_> = events
        .into_iter()
        .filter(|e| {
            !matches!(
                e,
                DeviceEvent::Diagnostics(_) | DeviceEvent::DiagnosticError(_)
            )
        })
        .collect();
    assert_eq!(
        non_diagnostic, expected,
        "decoder must recover from leading garbage and a corrupt frame and decode the following valid frame"
    );
}

/// Feeds a partial prefix of `frame`, calls `reset()`, and verifies a subsequent full
/// `frame` decodes cleanly with `NotificationBufferState::Empty` (or `Unknown`).
pub(crate) fn assert_reset_discards_partial_buffer<D: ReadOnlyNotificationDecoder + Default>(
    family: ProtocolFamily,
    channel: GattChannel,
    frame: &[u8],
) {
    assert!(frame.len() >= 2, "frame must have at least 2 bytes");
    let expected = strip_timestamps(collect_events(
        &mut D::default(),
        family,
        channel,
        &[frame],
        100,
    ));

    let mut decoder = D::default();
    let half = frame.len() / 2;
    let _ = collect_events(&mut decoder, family, channel, &[&frame[..half]], 100);
    decoder.reset();
    let buffer_state = decoder.notification_buffer_state();
    assert!(
        matches!(
            buffer_state,
            NotificationBufferState::Empty | NotificationBufferState::Unknown
        ),
        "reset() must not leave buffer state Buffered"
    );

    let after = strip_timestamps(collect_events(&mut decoder, family, channel, &[frame], 200));
    assert_eq!(
        after, expected,
        "valid frame after reset() must decode cleanly"
    );
}

/// Minimal test reactor that emits scripted `TelemetryDelta` frames to verify
/// `HostSession` retention across `valid -> omitted -> invalid -> valid`.
#[allow(dead_code)]
pub(crate) struct ScriptedTelemetrySession {
    next_delta: Option<TelemetryDelta>,
}

#[allow(dead_code)]
impl ScriptedTelemetrySession {
    pub(crate) fn new() -> Self {
        Self { next_delta: None }
    }

    pub(crate) fn push_delta(
        host: &mut HostSession<Self>,
        delta: TelemetryDelta,
        channel: GattChannel,
    ) {
        let ts = delta.at_ms;
        host.session_mut().next_delta = Some(delta);
        host.ingest(SessionInput::Notification {
            channel,
            service: None,
            bytes: &[],
            monotonic_ms: ts,
        });
    }
}

impl ProtocolSession for ScriptedTelemetrySession {
    fn handle(&mut self, _input: SessionInput<'_>, output: &mut Vec<SessionOutput>) {
        if let Some(delta) = self.next_delta.take() {
            output.push(SessionOutput::Event(DeviceEvent::Telemetry(delta)));
        }
    }
}

fn strip_timestamps(events: Vec<DeviceEvent>) -> Vec<DeviceEvent> {
    events
        .into_iter()
        .map(|event| match event {
            DeviceEvent::Telemetry(mut delta) => {
                delta.at_ms = MonotonicTimestamp::new(0);
                DeviceEvent::Telemetry(delta)
            }
            other => other,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BEGODE_DATA_CHANNEL, BegodeNotificationDecoder};

    fn begode_live_a_frame() -> [u8; 24] {
        // 55 AA | voltage 6720 (0x1A40) | speed 0 | trip 0 | current 0 | temp 0 | pwm 0 | ... | tag 0x00 | sub 0x00 | 5A 5A 5A 5A
        let mut frame = [0_u8; 24];
        frame[0] = 0x55;
        frame[1] = 0xaa;
        frame[2] = 0x1a;
        frame[3] = 0x40;
        frame[20] = 0x5a;
        frame[21] = 0x5a;
        frame[22] = 0x5a;
        frame[23] = 0x5a;
        frame
    }

    #[test]
    fn harness_verifies_begode_fragmentation_burst_recovery_and_reset() {
        let valid = begode_live_a_frame();
        assert_fragmentation_matches_whole_frame::<BegodeNotificationDecoder>(
            ProtocolFamily::BegodeGotway,
            BEGODE_DATA_CHANNEL,
            &valid,
        );
        assert_coalesced_burst_decodes_all::<BegodeNotificationDecoder>(
            ProtocolFamily::BegodeGotway,
            BEGODE_DATA_CHANNEL,
            &valid,
            3,
        );
        let mut corrupt = valid;
        corrupt[23] = 0x00;
        assert_recovers_after_garbage_and_corrupt::<BegodeNotificationDecoder>(
            ProtocolFamily::BegodeGotway,
            BEGODE_DATA_CHANNEL,
            &corrupt,
            &valid,
        );
        assert_reset_discards_partial_buffer::<BegodeNotificationDecoder>(
            ProtocolFamily::BegodeGotway,
            BEGODE_DATA_CHANNEL,
            &valid,
        );
    }
}
