//! Rust-owned protocol probe timing, service disambiguation, and unresolved disconnect routing.

use cutout_core::{
    ConnectionReadiness, DeviceConnectionIntent, DeviceIdentityState, GattChannel, ProtocolFamily,
    VehicleKind,
};
use cutout_protocols::{
    DeviceSessionIdentity, NORDIC_UART_SERVICE_CHANNEL, ProtocolFamilyState,
    SHARED_FFE0_SERVICE_CHANNEL,
};

fn resolved_protocol_family(state: ProtocolFamilyState) -> Option<ProtocolFamily> {
    match state {
        ProtocolFamilyState::Unknown | ProtocolFamilyState::Conflict => None,
        ProtocolFamilyState::VeteranLeaperkimNosfet => Some(ProtocolFamily::VeteranLeaperkimNosfet),
        ProtocolFamilyState::BegodeGotway => Some(ProtocolFamily::BegodeGotway),
        ProtocolFamilyState::Vesc => Some(ProtocolFamily::Vesc),
        ProtocolFamilyState::Backfire => Some(ProtocolFamily::Backfire),
        ProtocolFamilyState::Catalog(id) => Some(ProtocolFamily::Catalog(id)),
    }
}

use crate::{
    CutoutSessionStateHandle, MobileConnectionAttemptSnapshotDto, MobileConnectionAttemptTokenDto,
    MobileDetectionActionDto, MobileDetectionEventDto, MobileDetectionOutcomeDto,
    MobileMonotonicMillisDto, MobileSessionOutputDto, MobileTransportWriteLimitDto,
    MonotonicTimestamp, vesc_identification_requests,
};

/// Native BLE lifecycle events that ask Rust for the next protocol-probe action.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileProtocolProbeEventDto {
    /// A VESC notify characteristic became ready (subscribing succeeded or was already notifying).
    VescChannelReady,
    /// Protocol detection started after service/characteristic discovery.
    WindowStarted,
    /// The previously scheduled silence timer expired.
    SilenceTimeout,
}

/// Rust-authorized next step for protocol probing on the active attempt.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileProtocolProbeActionDto {
    /// Stale, replaced, non-pending, or inapplicable probe event. Take no action.
    Ignored,
    /// Transmit the Rust-generated VESC identification frames, then re-arm silence timeout.
    SendVescIdentification {
        /// Encoded write outputs to execute on the native transport.
        requests: Vec<MobileSessionOutputDto>,
        /// Milliseconds to wait before emitting [`MobileProtocolProbeEventDto::SilenceTimeout`].
        recheck_after_ms: u64,
    },
    /// Keep waiting without transmitting; arm silence timeout for `recheck_after_ms`.
    Wait {
        /// Milliseconds to wait before emitting [`MobileProtocolProbeEventDto::SilenceTimeout`].
        recheck_after_ms: u64,
    },
    /// Advance the attempt's detection state using `event`.
    AdvanceDetection {
        /// Rust-selected detection event (`Evidence`, `ProbeFinished`, or `Deadline`).
        event: MobileDetectionEventDto,
    },
}

/// Native routing authorized after Rust processes a physical link loss.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileDisconnectActionDto {
    /// Token did not match the current attempt; ignore this callback.
    Ignored,
    /// Pending first-use identification dropped; enter unresolved capture-only mode.
    EnterCaptureOnly,
    /// Proceed with standard transport termination and recovery policy.
    TerminateAndRecover,
}

/// Combined result of recording link loss and routing unresolved disconnect handling.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileDisconnectRoutingDto {
    /// Next host action authorized by Rust.
    pub action: MobileDisconnectActionDto,
    /// Updated connection attempt snapshot after processing link loss.
    pub snapshot: MobileConnectionAttemptSnapshotDto,
}

fn preferred_service_for_identity(
    protocol_family: Option<ProtocolFamily>,
    vehicle_kind: Option<VehicleKind>,
) -> Option<GattChannel> {
    match protocol_family {
        Some(ProtocolFamily::Vesc) => Some(NORDIC_UART_SERVICE_CHANNEL),
        Some(ProtocolFamily::VeteranLeaperkimNosfet | ProtocolFamily::BegodeGotway) => {
            Some(SHARED_FFE0_SERVICE_CHANNEL)
        }
        Some(ProtocolFamily::Backfire | ProtocolFamily::Catalog(_)) => None,
        None => match vehicle_kind {
            Some(VehicleKind::ElectricUnicycle) => Some(SHARED_FFE0_SERVICE_CHANNEL),
            Some(
                VehicleKind::Onewheel
                | VehicleKind::Eskate
                | VehicleKind::Scooter
                | VehicleKind::Ebike
                | VehicleKind::Emoto
                | VehicleKind::Unknown,
            )
            | None => None,
        },
    }
}

fn single_matching_service_index(
    candidate_services: &[Vec<u8>],
    preferred: GattChannel,
) -> Option<u32> {
    let target = preferred.as_bytes();
    let mut matched = None;
    for (index, service) in candidate_services.iter().enumerate() {
        if service.as_slice() == target.as_slice() {
            if matched.is_some() {
                return None;
            }
            matched = u32::try_from(index).ok();
        }
    }
    matched
}

fn to_mobile_detection_action(
    action: cutout_core::ConnectionDetectionAction,
) -> MobileDetectionActionDto {
    match action {
        cutout_core::ConnectionDetectionAction::Ignored => MobileDetectionActionDto::Ignored,
        cutout_core::ConnectionDetectionAction::Pending => MobileDetectionActionDto::Pending,
        cutout_core::ConnectionDetectionAction::Verified => MobileDetectionActionDto::Verified,
        cutout_core::ConnectionDetectionAction::Retry => MobileDetectionActionDto::Retry,
        cutout_core::ConnectionDetectionAction::RecordOnly => MobileDetectionActionDto::RecordOnly,
    }
}

#[uniffi::export]
impl CutoutSessionStateHandle {
    /// Returns the next Rust-owned probe action for a pending connection attempt.
    ///
    /// Both iOS and Android share this decision so silent VESC identification retries,
    /// silence timeouts clamped to the whole-attempt deadline, and detection transitions
    /// stay identical across platforms. Stale or non-pending tokens return `Ignored`.
    #[must_use]
    pub fn next_protocol_probe_action(
        &self,
        token: MobileConnectionAttemptTokenDto,
        event: MobileProtocolProbeEventDto,
        vesc_notify_active: bool,
        has_discovery_subscriptions: bool,
        now_ms: u64,
        max_write_len: Option<MobileTransportWriteLimitDto>,
    ) -> MobileProtocolProbeActionDto {
        let core_token = token.into();
        let (deadline_ms, unresolved_family) = {
            let inner = self.lock_inner();
            if !inner.session_state().connection.is_pending(&core_token) {
                return MobileProtocolProbeActionDto::Ignored;
            }
            let deadline_ms = inner
                .session_state()
                .connection
                .snapshot()
                .deadline
                .map(MonotonicTimestamp::get);
            let unresolved_family =
                resolved_protocol_family(inner.detector_resolution().protocol).is_none();
            (deadline_ms, unresolved_family)
        };

        if deadline_ms.is_some_and(|deadline| now_ms >= deadline) {
            return MobileProtocolProbeActionDto::AdvanceDetection {
                event: MobileDetectionEventDto::Deadline,
            };
        }

        let timeout_ms = DeviceIdentityState::PROBE_RESPONSE_TIMEOUT.as_milliseconds();
        let recheck_after_ms = deadline_ms.map_or(timeout_ms, |deadline| {
            deadline.saturating_sub(now_ms).min(timeout_ms)
        });

        let send_vesc = || MobileProtocolProbeActionDto::SendVescIdentification {
            requests: vesc_identification_requests(
                MobileMonotonicMillisDto {
                    milliseconds: now_ms,
                },
                max_write_len,
            ),
            recheck_after_ms,
        };

        match event {
            MobileProtocolProbeEventDto::VescChannelReady => {
                if !vesc_notify_active {
                    MobileProtocolProbeActionDto::Ignored
                } else if unresolved_family {
                    send_vesc()
                } else {
                    MobileProtocolProbeActionDto::AdvanceDetection {
                        event: MobileDetectionEventDto::Evidence,
                    }
                }
            }
            MobileProtocolProbeEventDto::WindowStarted => {
                if vesc_notify_active && unresolved_family {
                    send_vesc()
                } else if vesc_notify_active || has_discovery_subscriptions {
                    MobileProtocolProbeActionDto::Wait { recheck_after_ms }
                } else {
                    MobileProtocolProbeActionDto::Ignored
                }
            }
            MobileProtocolProbeEventDto::SilenceTimeout => {
                if vesc_notify_active && unresolved_family {
                    send_vesc()
                } else {
                    MobileProtocolProbeActionDto::AdvanceDetection {
                        event: MobileDetectionEventDto::ProbeFinished,
                    }
                }
            }
        }
    }

    /// Service UUID preferred when a characteristic UUID appears under more than one service.
    ///
    /// Consults protocol-owned channel rules (such as Backfire `F1F2` -> `F1F0`) first, then
    /// the current session's resolved protocol family or vehicle kind.
    #[must_use]
    pub fn preferred_subscription_service(&self, channel: Vec<u8>) -> Option<Vec<u8>> {
        let Ok(channel_bytes) = <[u8; 16]>::try_from(channel) else {
            return None;
        };
        let channel = GattChannel::from_bytes(channel_bytes);
        if let Some(service) = cutout_protocols::preferred_subscription_service(&channel) {
            return Some(service.as_bytes().to_vec());
        }
        let inner = self.lock_inner();
        let snapshot = inner.snapshot();
        let protocol_family = snapshot
            .identity
            .map(|identity| identity.protocol)
            .or_else(|| resolved_protocol_family(inner.detector_resolution().protocol));
        let vehicle_kind = snapshot.identity.map(DeviceSessionIdentity::vehicle_kind);
        preferred_service_for_identity(protocol_family, vehicle_kind)
            .map(|service| service.as_bytes().to_vec())
    }

    /// Selects the winning service index among characteristics sharing `channel`.
    ///
    /// Rejects stale attempt tokens. Protocol-restricted channels (such as Backfire `F1F2`)
    /// only match their required service even when a single candidate is present. Other
    /// channels accept a unique candidate or disambiguate duplicates using the active
    /// attempt's resolved protocol family or vehicle kind.
    #[must_use]
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI exports owned sequences."
    )]
    pub fn select_characteristic_service(
        &self,
        token: MobileConnectionAttemptTokenDto,
        channel: Vec<u8>,
        candidate_services: Vec<Vec<u8>>,
    ) -> Option<u32> {
        let Ok(channel_bytes) = <[u8; 16]>::try_from(channel) else {
            return None;
        };
        if candidate_services.is_empty() {
            return None;
        }
        let core_token = token.into();
        let channel = GattChannel::from_bytes(channel_bytes);
        let required_service = cutout_protocols::preferred_subscription_service(&channel);

        let inner = self.lock_inner();
        if !inner.session_state().connection.is_current(&core_token) {
            return None;
        }
        if let Some(required) = required_service {
            return single_matching_service_index(&candidate_services, required);
        }
        if candidate_services.len() == 1 {
            return Some(0);
        }
        let snapshot = inner.snapshot();
        let protocol_family = snapshot
            .identity
            .map(|identity| identity.protocol)
            .or_else(|| resolved_protocol_family(inner.detector_resolution().protocol));
        let vehicle_kind = snapshot.identity.map(DeviceSessionIdentity::vehicle_kind);
        let preferred = preferred_service_for_identity(protocol_family, vehicle_kind)?;
        single_matching_service_index(&candidate_services, preferred)
    }

    /// Routes unresolved protocol detection to retry, capture-only, or ignored in Rust.
    ///
    /// Pending attempts advance via `ProbeFinished`. Already `RecordOnly` attempts keep
    /// retrying when the connection intent requires recovery, or remain capture-only. When
    /// no active attempt exists and `token` is `None`, first-use unresolved discovery sets
    /// `RecordOnly` intent so capture can proceed. Stale tokens and verified attempts are
    /// ignored.
    pub fn resolve_unresolved_detection(
        &self,
        token: Option<MobileConnectionAttemptTokenDto>,
        now_ms: u64,
    ) -> MobileDetectionOutcomeDto {
        let outcome = {
            let mut inner = self.lock_inner();
            let action = match token {
                Some(token) => {
                    let core_token = token.into();
                    let connection = &inner.session_state().connection;
                    if !connection.is_current(&core_token) {
                        MobileDetectionActionDto::Ignored
                    } else if connection.is_pending(&core_token) {
                        inner.resolve(&core_token, true, MonotonicTimestamp::new(now_ms));
                        to_mobile_detection_action(
                            inner.session_state().detection_action(&core_token),
                        )
                    } else if connection.snapshot().readiness == ConnectionReadiness::RecordOnly {
                        to_mobile_detection_action(
                            inner.session_state().detection_action(&core_token),
                        )
                    } else {
                        MobileDetectionActionDto::Ignored
                    }
                }
                None => {
                    if inner.session_state().connection.snapshot().token.is_some() {
                        MobileDetectionActionDto::Ignored
                    } else if inner.session_state().should_retry_identification() {
                        MobileDetectionActionDto::Retry
                    } else {
                        inner.set_connection_intent(DeviceConnectionIntent::RecordOnly);
                        MobileDetectionActionDto::RecordOnly
                    }
                }
            };
            MobileDetectionOutcomeDto {
                action,
                session: inner.snapshot().into(),
            }
        };
        if outcome.action != MobileDetectionActionDto::Ignored {
            self.signal_battery_estimator_projection_changed();
        }
        outcome
    }

    /// Records link loss for `token` and decides between unresolved capture-only and recovery.
    ///
    /// Rejects stale/replaced attempt tokens with [`MobileDisconnectActionDto::Ignored`].
    pub fn connection_link_down_with_routing(
        &self,
        token: MobileConnectionAttemptTokenDto,
    ) -> MobileDisconnectRoutingDto {
        let core_token = token.into();
        let routing = {
            let mut inner = self.lock_inner();
            if !inner.session_state().connection.is_current(&core_token) {
                return MobileDisconnectRoutingDto {
                    action: MobileDisconnectActionDto::Ignored,
                    snapshot: inner.session_state().connection.snapshot().into(),
                };
            }
            let was_pending = inner.session_state().connection.snapshot().readiness
                == ConnectionReadiness::Pending;
            let should_retry = inner.session_state().should_retry_identification();
            inner.link_down(&core_token);
            let action = if was_pending && !should_retry {
                MobileDisconnectActionDto::EnterCaptureOnly
            } else {
                MobileDisconnectActionDto::TerminateAndRecover
            };
            MobileDisconnectRoutingDto {
                action,
                snapshot: inner.session_state().connection.snapshot().into(),
            }
        };
        self.signal_battery_estimator_projection_changed();
        routing
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        DeviceConnectionIntentDto, MobileConnectionTransportStateDto, MobileSessionOutputKindDto,
    };
    use cutout_protocols::{
        BACKFIRE_SERVICE_CHANNEL, BACKFIRE_TELEMETRY_CHANNEL, SHARED_FFE1_DATA_CHANNEL,
        SHARED_FFF0_SERVICE_CHANNEL, VESC_NOTIFY_CHANNEL,
    };

    const VESC_FW_REPLY: [u8; 25] = [
        2, 20, 157, 7, 1, 2, 97, 98, 99, 49, 50, 51, 0, 117, 115, 101, 114, 104, 97, 115, 104, 0,
        38, 208, 3,
    ];

    fn veteran_frame() -> Vec<u8> {
        let mut frame = vec![0_u8; 42];
        frame[0..4].copy_from_slice(&[0xdc, 0x5a, 0x5c, 38]);
        frame[28..30].copy_from_slice(&[0xa7, 0xf8]);
        frame
    }

    fn decoy_service(tag: u8) -> Vec<u8> {
        vec![
            0xaa, 0xbb, 0xcc, tag, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0x80, 0x5f, 0x9b,
            0x34, 0xfb,
        ]
    }

    #[test]
    fn silent_vesc_probe_reprobes_until_deadline_then_advances_deadline() {
        let handle = CutoutSessionStateHandle::new();
        let snapshot = handle.begin_connection_attempt("vesc-a".into(), 100);
        let token = snapshot.token.expect("attempt token");
        assert_eq!(snapshot.deadline_ms, Some(15_100));
        handle.connection_link_established(token.clone());

        assert_eq!(
            handle.next_protocol_probe_action(
                token.clone(),
                MobileProtocolProbeEventDto::WindowStarted,
                false,
                true,
                100,
                Some(MobileTransportWriteLimitDto { bytes: 20 }),
            ),
            MobileProtocolProbeActionDto::Wait {
                recheck_after_ms: 2_000,
            }
        );

        let MobileProtocolProbeActionDto::SendVescIdentification {
            requests,
            recheck_after_ms,
        } = handle.next_protocol_probe_action(
            token.clone(),
            MobileProtocolProbeEventDto::VescChannelReady,
            true,
            true,
            150,
            Some(MobileTransportWriteLimitDto { bytes: 20 }),
        )
        else {
            panic!("ready VESC channel should request identification");
        };
        assert_eq!(recheck_after_ms, 2_000);
        let expected_requests = vesc_identification_requests(
            MobileMonotonicMillisDto { milliseconds: 150 },
            Some(MobileTransportWriteLimitDto { bytes: 20 }),
        );
        assert_ne!(expected_requests, [] as [MobileSessionOutputDto; 0]);
        assert_eq!(requests, expected_requests);
        assert!(
            requests
                .iter()
                .any(|output| output.kind == MobileSessionOutputKindDto::Write)
        );

        // Continued silence keeps resending VESC identification frames.
        let MobileProtocolProbeActionDto::SendVescIdentification {
            requests: reprobe_requests,
            recheck_after_ms: reprobe_delay,
        } = handle.next_protocol_probe_action(
            token.clone(),
            MobileProtocolProbeEventDto::SilenceTimeout,
            true,
            true,
            2_150,
            Some(MobileTransportWriteLimitDto { bytes: 20 }),
        )
        else {
            panic!("continued VESC silence should reprobe");
        };
        assert_eq!(reprobe_delay, 2_000);
        let expected_reprobe = vesc_identification_requests(
            MobileMonotonicMillisDto {
                milliseconds: 2_150,
            },
            Some(MobileTransportWriteLimitDto { bytes: 20 }),
        );
        assert_eq!(reprobe_requests, expected_reprobe);

        // Near the whole-attempt deadline, recheck delay clamps to remaining budget.
        let MobileProtocolProbeActionDto::SendVescIdentification {
            recheck_after_ms: clamped_delay,
            ..
        } = handle.next_protocol_probe_action(
            token.clone(),
            MobileProtocolProbeEventDto::SilenceTimeout,
            true,
            true,
            14_150,
            Some(MobileTransportWriteLimitDto { bytes: 20 }),
        )
        else {
            panic!("silence before deadline should reprobe with clamped timer");
        };
        assert_eq!(clamped_delay, 950);
        assert_silent_vesc_deadline_and_late_silence(&handle, token);
    }

    fn assert_silent_vesc_deadline_and_late_silence(
        handle: &CutoutSessionStateHandle,
        token: MobileConnectionAttemptTokenDto,
    ) {
        // At or after the whole-attempt deadline, stop reprobing and emit Deadline.
        assert_eq!(
            handle.next_protocol_probe_action(
                token.clone(),
                MobileProtocolProbeEventDto::SilenceTimeout,
                true,
                true,
                15_100,
                Some(MobileTransportWriteLimitDto { bytes: 20 }),
            ),
            MobileProtocolProbeActionDto::AdvanceDetection {
                event: MobileDetectionEventDto::Deadline,
            }
        );

        let outcome = handle.advance_connection_detection(
            token.clone(),
            MobileDetectionEventDto::Deadline,
            15_100,
        );
        assert_eq!(outcome.action, MobileDetectionActionDto::RecordOnly);

        // Late silence callback after resolution is ignored.
        assert_eq!(
            handle.next_protocol_probe_action(
                token,
                MobileProtocolProbeEventDto::SilenceTimeout,
                true,
                true,
                16_000,
                Some(MobileTransportWriteLimitDto { bytes: 20 }),
            ),
            MobileProtocolProbeActionDto::Ignored
        );
    }

    #[test]
    fn probe_stops_reprobing_when_vesc_notify_inactive_or_protocol_resolved() {
        let handle = CutoutSessionStateHandle::new();
        let token = handle
            .begin_connection_attempt("vesc-b".into(), 0)
            .token
            .unwrap();
        handle.connection_link_established(token.clone());

        assert_eq!(
            handle.next_protocol_probe_action(
                token.clone(),
                MobileProtocolProbeEventDto::WindowStarted,
                false,
                false,
                10,
                None,
            ),
            MobileProtocolProbeActionDto::Ignored
        );
        assert_eq!(
            handle.next_protocol_probe_action(
                token.clone(),
                MobileProtocolProbeEventDto::VescChannelReady,
                false,
                true,
                10,
                None,
            ),
            MobileProtocolProbeActionDto::Ignored
        );
        assert_eq!(
            handle.next_protocol_probe_action(
                token.clone(),
                MobileProtocolProbeEventDto::SilenceTimeout,
                false,
                true,
                2_000,
                None,
            ),
            MobileProtocolProbeActionDto::AdvanceDetection {
                event: MobileDetectionEventDto::ProbeFinished,
            }
        );

        // Once a VESC frame resolves protocol_family, do not resend identification frames.
        let _ = handle.observe_connection_notification(token.clone(), VESC_FW_REPLY.to_vec());
        assert_eq!(
            handle.next_protocol_probe_action(
                token.clone(),
                MobileProtocolProbeEventDto::VescChannelReady,
                true,
                true,
                2_100,
                None,
            ),
            MobileProtocolProbeActionDto::AdvanceDetection {
                event: MobileDetectionEventDto::Evidence,
            }
        );
        assert_eq!(
            handle.next_protocol_probe_action(
                token.clone(),
                MobileProtocolProbeEventDto::SilenceTimeout,
                true,
                true,
                2_200,
                None,
            ),
            MobileProtocolProbeActionDto::AdvanceDetection {
                event: MobileDetectionEventDto::ProbeFinished,
            }
        );

        // Late notification/timer after verification is ignored.
        let outcome = handle.advance_connection_detection(
            token.clone(),
            MobileDetectionEventDto::Evidence,
            2_201,
        );
        assert_eq!(outcome.action, MobileDetectionActionDto::Verified);
        assert_eq!(
            handle.next_protocol_probe_action(
                token,
                MobileProtocolProbeEventDto::SilenceTimeout,
                true,
                true,
                4_200,
                None,
            ),
            MobileProtocolProbeActionDto::Ignored
        );
    }

    #[test]
    fn window_started_with_active_vesc_notify_sends_immediately() {
        let handle = CutoutSessionStateHandle::new();
        let token = handle
            .begin_connection_attempt("vesc-ready".into(), 500)
            .token
            .unwrap();
        handle.connection_link_established(token.clone());

        let MobileProtocolProbeActionDto::SendVescIdentification {
            requests,
            recheck_after_ms,
        } = handle.next_protocol_probe_action(
            token,
            MobileProtocolProbeEventDto::WindowStarted,
            true,
            true,
            500,
            Some(MobileTransportWriteLimitDto { bytes: 20 }),
        )
        else {
            panic!("active VESC notify at window start should send identification immediately");
        };
        assert_eq!(recheck_after_ms, 2_000);
        let expected_requests = vesc_identification_requests(
            MobileMonotonicMillisDto { milliseconds: 500 },
            Some(MobileTransportWriteLimitDto { bytes: 20 }),
        );
        assert_ne!(expected_requests, [] as [MobileSessionOutputDto; 0]);
        assert_eq!(requests, expected_requests);
    }

    #[test]
    fn replaced_attempt_rejects_late_probe_service_and_disconnect_callbacks() {
        let handle = CutoutSessionStateHandle::new();
        let old = handle
            .begin_connection_attempt("device-a".into(), 100)
            .token
            .unwrap();
        handle.connection_link_established(old.clone());
        let current = handle
            .begin_connection_attempt("device-b".into(), 200)
            .token
            .unwrap();
        handle.connection_link_established(current.clone());

        assert_eq!(
            handle.next_protocol_probe_action(
                old.clone(),
                MobileProtocolProbeEventDto::SilenceTimeout,
                true,
                true,
                2_100,
                None,
            ),
            MobileProtocolProbeActionDto::Ignored
        );
        assert_eq!(
            handle.select_characteristic_service(
                old.clone(),
                SHARED_FFE1_DATA_CHANNEL.as_bytes().to_vec(),
                vec![SHARED_FFE0_SERVICE_CHANNEL.as_bytes().to_vec()],
            ),
            None
        );
        assert_eq!(
            handle
                .resolve_unresolved_detection(Some(old.clone()), 2_200)
                .action,
            MobileDetectionActionDto::Ignored
        );
        assert_eq!(
            handle.connection_link_down_with_routing(old).action,
            MobileDisconnectActionDto::Ignored
        );

        let snap = handle.connection_attempt_snapshot();
        assert_eq!(snap.token, Some(current));
        assert_eq!(snap.readiness, crate::MobileConnectionReadinessDto::Pending);
        assert_eq!(snap.transport, MobileConnectionTransportStateDto::Connected);
    }

    #[test]
    fn service_disambiguation_handles_backfire_vesc_euc_and_ambiguity() {
        let handle = CutoutSessionStateHandle::new();
        let token = handle
            .begin_connection_attempt("multi-service".into(), 10)
            .token
            .unwrap();
        handle.connection_link_established(token.clone());

        let backfire_notify = BACKFIRE_TELEMETRY_CHANNEL.as_bytes().to_vec();
        let f1f0 = BACKFIRE_SERVICE_CHANNEL.as_bytes().to_vec();
        let shared_fff0 = SHARED_FFF0_SERVICE_CHANNEL.as_bytes().to_vec();
        let ffe0 = SHARED_FFE0_SERVICE_CHANNEL.as_bytes().to_vec();
        let ffe1 = SHARED_FFE1_DATA_CHANNEL.as_bytes().to_vec();
        let nus = NORDIC_UART_SERVICE_CHANNEL.as_bytes().to_vec();
        let vesc_notify = VESC_NOTIFY_CHANNEL.as_bytes().to_vec();
        let decoy_a = decoy_service(0x01);
        let decoy_b = decoy_service(0x02);

        // Backfire F1F2 is strictly restricted to F1F0.
        assert_eq!(
            handle.preferred_subscription_service(backfire_notify.clone()),
            Some(f1f0.clone())
        );
        assert_eq!(
            handle.select_characteristic_service(
                token.clone(),
                backfire_notify.clone(),
                vec![shared_fff0.clone(), f1f0.clone()],
            ),
            Some(1)
        );
        assert_eq!(
            handle.select_characteristic_service(
                token.clone(),
                backfire_notify.clone(),
                vec![f1f0.clone(), shared_fff0.clone()],
            ),
            Some(0)
        );
        assert_eq!(
            handle.select_characteristic_service(
                token.clone(),
                backfire_notify.clone(),
                vec![shared_fff0]
            ),
            None
        );
        assert_eq!(
            handle.select_characteristic_service(
                token.clone(),
                backfire_notify,
                vec![f1f0.clone(), f1f0],
            ),
            None
        );

        // Unidentified non-restricted channel: unique match succeeds, duplicates stay ambiguous.
        assert_eq!(handle.preferred_subscription_service(ffe1.clone()), None);
        assert_eq!(
            handle.select_characteristic_service(
                token.clone(),
                ffe1.clone(),
                vec![decoy_a.clone()],
            ),
            Some(0)
        );
        assert_eq!(
            handle.select_characteristic_service(
                token.clone(),
                ffe1.clone(),
                vec![decoy_a.clone(), decoy_b.clone()],
            ),
            None
        );

        // Malformed channel UUID is rejected.
        assert_eq!(handle.preferred_subscription_service(vec![1, 2, 3]), None);
        assert_eq!(
            handle.select_characteristic_service(token.clone(), vec![1, 2, 3], vec![ffe0.clone()]),
            None
        );
        assert_vesc_and_euc_service_disambiguation(
            &handle,
            token,
            vesc_notify,
            nus,
            ffe1,
            ffe0,
            decoy_a,
            decoy_b,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn assert_vesc_and_euc_service_disambiguation(
        handle: &CutoutSessionStateHandle,
        token: MobileConnectionAttemptTokenDto,
        vesc_notify: Vec<u8>,
        nus: Vec<u8>,
        ffe1: Vec<u8>,
        ffe0: Vec<u8>,
        decoy_a: Vec<u8>,
        decoy_b: Vec<u8>,
    ) {
        // Once VESC protocol evidence arrives, duplicate UUIDs prefer Nordic UART Service.
        let _ = handle.observe_connection_notification(token.clone(), VESC_FW_REPLY.to_vec());
        assert_eq!(
            handle.preferred_subscription_service(vesc_notify.clone()),
            Some(nus.clone())
        );
        assert_eq!(
            handle.select_characteristic_service(
                token.clone(),
                vesc_notify.clone(),
                vec![decoy_a.clone(), nus.clone()],
            ),
            Some(1)
        );
        assert_eq!(
            handle.select_characteristic_service(
                token.clone(),
                vesc_notify.clone(),
                vec![nus.clone(), decoy_a.clone()],
            ),
            Some(0)
        );
        assert_eq!(
            handle.select_characteristic_service(
                token.clone(),
                vesc_notify.clone(),
                vec![decoy_a.clone(), decoy_b],
            ),
            None
        );
        assert_eq!(
            handle.select_characteristic_service(token, vesc_notify, vec![nus.clone(), nus]),
            None
        );

        // New EUC attempt prefers FFE0 for duplicate UUIDs once Veteran evidence arrives.
        let euc_token = handle
            .begin_connection_attempt("euc-wheel".into(), 50)
            .token
            .unwrap();
        handle.connection_link_established(euc_token.clone());
        let _ = handle.observe_connection_notification(euc_token.clone(), veteran_frame());
        assert_eq!(
            handle.preferred_subscription_service(ffe1.clone()),
            Some(ffe0.clone())
        );
        assert_eq!(
            handle.select_characteristic_service(
                euc_token.clone(),
                ffe1.clone(),
                vec![decoy_a.clone(), ffe0.clone()]
            ),
            Some(1)
        );
        assert_eq!(
            handle.select_characteristic_service(euc_token, ffe1, vec![ffe0, decoy_a]),
            Some(0)
        );
    }

    #[test]
    fn unresolved_disconnect_routing_distinguishes_retry_and_capture_only() {
        // First-use pending disconnect enters capture-only mode.
        let handle = CutoutSessionStateHandle::new();
        handle.set_device_connection_intent(DeviceConnectionIntentDto::Use);
        let first_use = handle
            .begin_connection_attempt("unknown-1".into(), 10)
            .token
            .unwrap();
        handle.connection_link_established(first_use.clone());
        let capture_routing = handle.connection_link_down_with_routing(first_use);
        assert_eq!(
            capture_routing.action,
            MobileDisconnectActionDto::EnterCaptureOnly
        );
        assert_eq!(
            capture_routing.snapshot.readiness,
            crate::MobileConnectionReadinessDto::RecordOnly
        );
        assert_eq!(
            capture_routing.snapshot.transport,
            MobileConnectionTransportStateDto::Disconnected
        );

        // Reconnect-intent pending disconnect routes to terminate and recover.
        let retry_handle = CutoutSessionStateHandle::new();
        retry_handle.set_device_connection_intent(DeviceConnectionIntentDto::Reconnect);
        let retry_token = retry_handle
            .begin_connection_attempt("wheel-r".into(), 20)
            .token
            .unwrap();
        retry_handle.connection_link_established(retry_token.clone());
        let retry_routing = retry_handle.connection_link_down_with_routing(retry_token);
        assert_eq!(
            retry_routing.action,
            MobileDisconnectActionDto::TerminateAndRecover
        );
        assert_eq!(
            retry_routing.snapshot.readiness,
            crate::MobileConnectionReadinessDto::RecordOnly
        );

        // Verified disconnect routes to terminate and recover with Failed readiness.
        let verified_handle = CutoutSessionStateHandle::new();
        let verified_token = verified_handle
            .begin_connection_attempt("vesc-v".into(), 30)
            .token
            .unwrap();
        verified_handle.connection_link_established(verified_token.clone());
        let _ = verified_handle
            .observe_connection_notification(verified_token.clone(), VESC_FW_REPLY.to_vec());
        assert_eq!(
            verified_handle
                .advance_connection_detection(
                    verified_token.clone(),
                    MobileDetectionEventDto::Evidence,
                    31,
                )
                .action,
            MobileDetectionActionDto::Verified
        );
        let verified_routing =
            verified_handle.connection_link_down_with_routing(verified_token.clone());
        assert_eq!(
            verified_routing.action,
            MobileDisconnectActionDto::TerminateAndRecover
        );
        assert_eq!(
            verified_routing.snapshot.readiness,
            crate::MobileConnectionReadinessDto::Failed
        );
        assert_eq!(
            verified_handle
                .resolve_unresolved_detection(Some(verified_token), 40)
                .action,
            MobileDetectionActionDto::Ignored
        );
    }

    #[test]
    fn resolve_unresolved_detection_routes_pending_expired_verified_and_missing_tokens() {
        // No token on first-use discovery sets RecordOnly intent.
        let handle = CutoutSessionStateHandle::new();
        handle.set_device_connection_intent(DeviceConnectionIntentDto::Use);
        assert_eq!(
            handle.resolve_unresolved_detection(None, 100).action,
            MobileDetectionActionDto::RecordOnly
        );
        assert!(handle.is_record_only_connection());

        // No token with Reconnect intent routes to Retry.
        handle.set_device_connection_intent(DeviceConnectionIntentDto::Reconnect);
        assert_eq!(
            handle.resolve_unresolved_detection(None, 101).action,
            MobileDetectionActionDto::Retry
        );

        // Pending attempt with Reconnect intent routes to Retry and missing token is ignored.
        let token = handle
            .begin_connection_attempt("wheel-z".into(), 200)
            .token
            .unwrap();
        assert_eq!(
            handle.resolve_unresolved_detection(None, 210).action,
            MobileDetectionActionDto::Ignored
        );
        assert_eq!(
            handle
                .resolve_unresolved_detection(Some(token.clone()), 220)
                .action,
            MobileDetectionActionDto::Retry
        );
        // Second call while already RecordOnly with Reconnect intent still routes to Retry.
        assert_eq!(
            handle
                .resolve_unresolved_detection(Some(token.clone()), 230)
                .action,
            MobileDetectionActionDto::Retry
        );

        // Switching to Use intent routes already RecordOnly attempt to RecordOnly.
        handle.set_device_connection_intent(DeviceConnectionIntentDto::Use);
        assert_eq!(
            handle.resolve_unresolved_detection(Some(token), 240).action,
            MobileDetectionActionDto::RecordOnly
        );

        // Verified attempt ignores late unresolved detection.
        let v_token = handle
            .begin_connection_attempt("vesc-verified".into(), 300)
            .token
            .unwrap();
        handle.connection_link_established(v_token.clone());
        let _ = handle.observe_connection_notification(v_token.clone(), VESC_FW_REPLY.to_vec());
        assert_eq!(
            handle
                .advance_connection_detection(
                    v_token.clone(),
                    MobileDetectionEventDto::Evidence,
                    301,
                )
                .action,
            MobileDetectionActionDto::Verified
        );
        assert_eq!(
            handle
                .resolve_unresolved_detection(Some(v_token), 302)
                .action,
            MobileDetectionActionDto::Ignored
        );
    }
}
