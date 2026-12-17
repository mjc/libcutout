//! Conservative protocol evidence used when admitting captured notifications.

use cutout_core::{
    ConnectionReadiness, ConnectionTransportState, DeviceEvent, NotificationIngestOutcome,
    ProtocolFamily, ReadOnlyResponse, SessionOutput, Speed, ValueQualityDto, ValueSourceDto,
};

use crate::{
    DeviceConnectionStep, NotificationFramingEvidence, VETERAN_DATA_CHANNEL, VeteranFrame,
};

/// Evidence established for a notification by the protocol session owner.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum NotificationCaptureEvidence {
    /// The notification must retain its complete observation evidence.
    #[default]
    Unclassified,
    /// One complete telemetry frame supplied fresh stationary wheel speed.
    StationaryTelemetry,
}

/// Classifies whether a notification proves a fresh stationary Veteran telemetry frame.
///
/// The notification must be a single complete frame on the Veteran data channel,
/// decoded by the matching verified connection at the supplied timestamp. Other
/// framing, parser output, speed sources, and event combinations remain unclassified.
#[must_use]
pub fn capture_notification_evidence(
    is_notification: bool,
    channel: &[u8],
    bytes: &[u8],
    monotonic_ms: u64,
    step: &DeviceConnectionStep,
) -> NotificationCaptureEvidence {
    if !is_notification
        || step.notification_framing != NotificationFramingEvidence::EmptyBoundaries
        || step.result.error.is_some()
        || step.session.connection.readiness != ConnectionReadiness::Verified
        || step.session.connection.transport != ConnectionTransportState::Connected
        || step.session.connection.token.is_none()
        || step
            .session
            .identity
            .is_none_or(|identity| identity.protocol != ProtocolFamily::VeteranLeaperkimNosfet)
        || channel != VETERAN_DATA_CHANNEL.as_bytes()
    {
        return NotificationCaptureEvidence::Unclassified;
    }

    let Ok(frame) = VeteranFrame::try_from_slice(bytes) else {
        return NotificationCaptureEvidence::Unclassified;
    };
    if frame
        .as_slice()
        .get(46)
        .is_some_and(|selector| *selector != 0)
    {
        return NotificationCaptureEvidence::Unclassified;
    }

    let Some(speed) = step.telemetry.speed else {
        return NotificationCaptureEvidence::Unclassified;
    };
    if step
        .telemetry
        .speed_observed_at_ms
        .map(|at| at.milliseconds)
        != Some(monotonic_ms)
        || speed.source != ValueSourceDto::Reported
        || speed.quality != ValueQualityDto::Known
        || Speed::from_millimetres_per_second(speed.value).is_moving()
    {
        return NotificationCaptureEvidence::Unclassified;
    }

    let mut telemetry_events = 0;
    let mut complete_frames = 0;
    for output in &step.result.outputs {
        match output {
            SessionOutput::Event(DeviceEvent::Telemetry(delta))
                if delta.speed.is_some_and(|measured| {
                    measured.value.as_millimetres_per_second() == speed.value
                }) =>
            {
                telemetry_events += 1;
            }
            SessionOutput::Event(DeviceEvent::ReadOnlyResponse(
                ReadOnlyResponse::Firmware(_)
                | ReadOnlyResponse::Settings(_)
                | ReadOnlyResponse::RawTelemetry(_),
            )) => {}
            SessionOutput::NotificationIngest(NotificationIngestOutcome::SemanticEvents {
                ..
            }) => complete_frames += 1,
            _ => return NotificationCaptureEvidence::Unclassified,
        }
    }

    if telemetry_events == 1 && complete_frames == 1 {
        NotificationCaptureEvidence::StationaryTelemetry
    } else {
        NotificationCaptureEvidence::Unclassified
    }
}
