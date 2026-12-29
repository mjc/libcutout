//! Immutable native connection projection, owned by the Rust attempt lifecycle.
use crate::{
    CutoutSessionStateHandle, MobileConnectionAttemptSnapshotDto, MobileDeviceSessionSnapshotDto,
};
use cutout_core::{LinkEffect, LinkEvent, LinkStage};

/// Progress is independent of the current tab or navigation stack.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileLinkStageDto {
    Starting,
    Scanning,
    PermissionDenied,
    Unavailable,
    Identified,
    Connecting,
    Discovering,
    Subscribing,
    Live,
    Failed,
    Retrying,
    Capturing,
}

impl From<LinkStage> for MobileLinkStageDto {
    fn from(stage: LinkStage) -> Self {
        match stage {
            LinkStage::Starting => Self::Starting,
            LinkStage::Scanning => Self::Scanning,
            LinkStage::PermissionDenied => Self::PermissionDenied,
            LinkStage::Unavailable => Self::Unavailable,
            LinkStage::Identified => Self::Identified,
            LinkStage::Connecting => Self::Connecting,
            LinkStage::Discovering => Self::Discovering,
            LinkStage::Subscribing => Self::Subscribing,
            LinkStage::Live => Self::Live,
            LinkStage::Failed => Self::Failed,
            LinkStage::Retrying => Self::Retrying,
            LinkStage::Capturing => Self::Capturing,
        }
    }
}

impl From<MobileLinkStageDto> for LinkStage {
    fn from(stage: MobileLinkStageDto) -> Self {
        match stage {
            MobileLinkStageDto::Starting => Self::Starting,
            MobileLinkStageDto::Scanning => Self::Scanning,
            MobileLinkStageDto::PermissionDenied => Self::PermissionDenied,
            MobileLinkStageDto::Unavailable => Self::Unavailable,
            MobileLinkStageDto::Identified => Self::Identified,
            MobileLinkStageDto::Connecting => Self::Connecting,
            MobileLinkStageDto::Discovering => Self::Discovering,
            MobileLinkStageDto::Subscribing => Self::Subscribing,
            MobileLinkStageDto::Live => Self::Live,
            MobileLinkStageDto::Failed => Self::Failed,
            MobileLinkStageDto::Retrying => Self::Retrying,
            MobileLinkStageDto::Capturing => Self::Capturing,
        }
    }
}

/// Inputs to the shared attempt owner. Presentation never supplies verified identity.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileLinkEventDto {
    Drain {
        replace: bool,
    },
    Select {
        identifier: String,
    },
    QueueSaved {
        identifier: String,
        now_ms: u64,
        timeout_ms: Option<u64>,
    },
    CancelSaved {
        revision: u64,
    },
    SavedTimeout {
        revision: u64,
    },
    Identify {
        identifier: String,
    },
    Retry {
        token: u64,
    },
    Clear,
    RestorationStarted,
    RestorationFinished,
    Refused,
    ScanUpdated,
    Progress {
        connection: MobileConnectionAttemptSnapshotDto,
        stage: MobileLinkStageDto,
    },
}

impl From<MobileLinkEventDto> for LinkEvent {
    fn from(event: MobileLinkEventDto) -> Self {
        match event {
            MobileLinkEventDto::Drain { replace } => Self::Drain(if replace {
                cutout_core::DrainAction::Replace
            } else {
                cutout_core::DrainAction::Stop
            }),
            MobileLinkEventDto::Select { identifier } => Self::Select { identifier },
            MobileLinkEventDto::QueueSaved {
                identifier,
                now_ms,
                timeout_ms,
            } => Self::QueueSaved {
                identifier,
                now: cutout_core::MonotonicTimestamp::new(now_ms),
                timeout_ms: timeout_ms.unwrap_or(cutout_core::SAVED_CONNECT_DISCOVERY_TIMEOUT_MS),
            },
            MobileLinkEventDto::CancelSaved { revision } => Self::CancelSaved(revision),
            MobileLinkEventDto::SavedTimeout { revision } => Self::SavedTimeout(revision),
            MobileLinkEventDto::Identify { identifier } => Self::Identify(identifier),
            MobileLinkEventDto::Retry { token } => {
                Self::Retry(cutout_core::ConnectionRetryToken::new(token))
            }
            MobileLinkEventDto::Clear => Self::Clear,
            MobileLinkEventDto::RestorationStarted => Self::RestorationStarted,
            MobileLinkEventDto::RestorationFinished => Self::RestorationFinished,
            MobileLinkEventDto::Refused => Self::Refused,
            MobileLinkEventDto::ScanUpdated => Self::ScanUpdated,
            MobileLinkEventDto::Progress { connection, stage } => Self::Progress {
                generation: connection.generation,
                revision: connection.revision,
                token: connection.token.map(Into::into),
                stage: stage.into(),
            },
        }
    }
}

use crate::{
    DiscoveryConnectionRoute, DiscoveryElectricUnicycleModel, MobileConnectionRetryDto,
    MobileProtocolFamilyDto,
};
use cutout_core::{LinkDiagnostic, LinkFamily, LinkLabel};

#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileLinkLabelDto {
    pub title: String,
    pub route: Option<DiscoveryConnectionRoute>,
    pub family: Option<MobileProtocolFamilyDto>,
}

impl From<MobileLinkLabelDto> for LinkLabel {
    fn from(value: MobileLinkLabelDto) -> Self {
        Self {
            title: value.title,
            route: value.route.map(|route| match route {
                DiscoveryConnectionRoute::ElectricUnicycle => {
                    cutout_core::DiscoveryConnectionRoute::ElectricUnicycle
                }
                DiscoveryConnectionRoute::Onewheel => {
                    cutout_core::DiscoveryConnectionRoute::Onewheel
                }
                DiscoveryConnectionRoute::Eskate => cutout_core::DiscoveryConnectionRoute::Eskate,
                DiscoveryConnectionRoute::Scooter => cutout_core::DiscoveryConnectionRoute::Scooter,
            }),
            family: value.family.map(Into::into),
        }
    }
}

impl From<LinkLabel> for MobileLinkLabelDto {
    fn from(value: LinkLabel) -> Self {
        Self {
            title: value.title,
            route: value.route.map(Into::into),
            family: value.family.map(Into::into),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileLinkDiagnosticDto {
    Unavailable {
        raw: i32,
    },
    Connecting {
        model: DiscoveryElectricUnicycleModel,
    },
    MissingNotifyChannel,
    MissingWriteChannel,
    SessionFailed {
        message: String,
    },
    ConnectFailed {
        message: String,
    },
    ServiceDiscoveryFailed {
        message: String,
    },
    CharacteristicDiscoveryFailed {
        message: String,
    },
    NotificationFailed {
        message: String,
    },
    NotificationIngestFailed {
        message: String,
    },
    TimedOut,
    MalformedResponse,
    ConflictingEvidence,
    Unsupported,
}
impl From<LinkFamily> for MobileProtocolFamilyDto {
    fn from(value: LinkFamily) -> Self {
        match value {
            LinkFamily::VeteranLeaperkimNosfet => Self::VeteranLeaperkimNosfet,
            LinkFamily::BegodeGotway => Self::BegodeGotway,
            LinkFamily::Vesc => Self::Vesc,
            LinkFamily::Backfire => Self::Backfire,
            LinkFamily::Catalog => Self::Catalog,
        }
    }
}
impl From<MobileProtocolFamilyDto> for LinkFamily {
    fn from(value: MobileProtocolFamilyDto) -> Self {
        match value {
            MobileProtocolFamilyDto::VeteranLeaperkimNosfet => Self::VeteranLeaperkimNosfet,
            MobileProtocolFamilyDto::BegodeGotway => Self::BegodeGotway,
            MobileProtocolFamilyDto::Vesc => Self::Vesc,
            MobileProtocolFamilyDto::Backfire => Self::Backfire,
            MobileProtocolFamilyDto::Catalog => Self::Catalog,
        }
    }
}
impl From<LinkDiagnostic> for MobileLinkDiagnosticDto {
    fn from(value: LinkDiagnostic) -> Self {
        match value {
            LinkDiagnostic::MissingNotifyChannel => Self::MissingNotifyChannel,
            LinkDiagnostic::MissingWriteChannel => Self::MissingWriteChannel,
            LinkDiagnostic::TimedOut => Self::TimedOut,
            LinkDiagnostic::MalformedResponse => Self::MalformedResponse,
            LinkDiagnostic::ConflictingEvidence => Self::ConflictingEvidence,
            LinkDiagnostic::Unsupported => Self::Unsupported,
            LinkDiagnostic::SessionFailed(message) => Self::SessionFailed { message },
            LinkDiagnostic::ConnectFailed(message) => Self::ConnectFailed { message },
            LinkDiagnostic::ServiceDiscoveryFailed(message) => {
                Self::ServiceDiscoveryFailed { message }
            }
            LinkDiagnostic::CharacteristicDiscoveryFailed(message) => {
                Self::CharacteristicDiscoveryFailed { message }
            }
            LinkDiagnostic::NotificationFailed(message) => Self::NotificationFailed { message },
            LinkDiagnostic::NotificationIngestFailed(message) => {
                Self::NotificationIngestFailed { message }
            }
            LinkDiagnostic::Unavailable(raw) => Self::Unavailable { raw },
            LinkDiagnostic::Connecting(model) => Self::Connecting {
                model: model.into(),
            },
        }
    }
}
impl From<MobileLinkDiagnosticDto> for LinkDiagnostic {
    fn from(value: MobileLinkDiagnosticDto) -> Self {
        match value {
            MobileLinkDiagnosticDto::MissingNotifyChannel => Self::MissingNotifyChannel,
            MobileLinkDiagnosticDto::MissingWriteChannel => Self::MissingWriteChannel,
            MobileLinkDiagnosticDto::TimedOut => Self::TimedOut,
            MobileLinkDiagnosticDto::MalformedResponse => Self::MalformedResponse,
            MobileLinkDiagnosticDto::ConflictingEvidence => Self::ConflictingEvidence,
            MobileLinkDiagnosticDto::Unsupported => Self::Unsupported,
            MobileLinkDiagnosticDto::SessionFailed { message } => Self::SessionFailed(message),
            MobileLinkDiagnosticDto::ConnectFailed { message } => Self::ConnectFailed(message),
            MobileLinkDiagnosticDto::ServiceDiscoveryFailed { message } => {
                Self::ServiceDiscoveryFailed(message)
            }
            MobileLinkDiagnosticDto::CharacteristicDiscoveryFailed { message } => {
                Self::CharacteristicDiscoveryFailed(message)
            }
            MobileLinkDiagnosticDto::NotificationFailed { message } => {
                Self::NotificationFailed(message)
            }
            MobileLinkDiagnosticDto::NotificationIngestFailed { message } => {
                Self::NotificationIngestFailed(message)
            }
            MobileLinkDiagnosticDto::Unavailable { raw } => Self::Unavailable(raw),
            MobileLinkDiagnosticDto::Connecting { model } => Self::Connecting(match model {
                DiscoveryElectricUnicycleModel::Aero => {
                    cutout_core::DiscoveryElectricUnicycleModel::Aero
                }
                DiscoveryElectricUnicycleModel::Falcon => {
                    cutout_core::DiscoveryElectricUnicycleModel::Falcon
                }
            }),
        }
    }
}
/// Renderable state and its identity come from the same lock acquisition.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "UniFFI record exposes independent link presentation flags"
)]
pub struct MobileLinkViewDto {
    pub stage: MobileLinkStageDto,
    pub platform_identifier: Option<String>,
    /// Current explicit target, falling back to the saved link preference.
    pub selected_identifier: Option<String>,
    pub can_auto_pair: bool,
    pub draining: bool,
    pub selection_revision: u64,
    pub pending_saved_identifier: Option<String>,
    pub pending_saved_deadline_ms: Option<u64>,
    pub label: Option<MobileLinkLabelDto>,
    pub diagnostic: Option<MobileLinkDiagnosticDto>,
    pub retry: Option<MobileConnectionRetryDto>,
    pub saved_identifier: Option<String>,
    pub auto_connect: bool,
    pub unavailable_selection: bool,
    pub session: MobileDeviceSessionSnapshotDto,
    pub accepted: bool,
    pub disconnect_unidentified: bool,
}

/// Rust-owned connect control state for one saved garage vehicle.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileGarageActionStateDto {
    Connect,
    Connecting,
    Connected,
    Saved,
    Retry,
}

/// Project the control from the same published link as the surrounding screen.
#[uniffi::export]
#[must_use]
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI owns boundary strings"
)]
pub fn mobile_garage_action_state(
    stage: Option<MobileLinkStageDto>,
    active_identifier: Option<String>,
    identifier: String,
) -> MobileGarageActionStateDto {
    garage_action_state(
        stage.unwrap_or(MobileLinkStageDto::Starting),
        active_identifier.as_deref(),
        &identifier,
    )
}

/// Only enabled Garage controls may issue a connection intent.
#[uniffi::export]
#[must_use]
pub fn mobile_garage_action_enabled(action: MobileGarageActionStateDto) -> bool {
    match action {
        MobileGarageActionStateDto::Connect | MobileGarageActionStateDto::Retry => true,
        _ => false,
    }
}

fn garage_action_state(
    stage: MobileLinkStageDto,
    active_identifier: Option<&str>,
    identifier: &str,
) -> MobileGarageActionStateDto {
    let matches_active =
        active_identifier.is_some_and(|active| active.eq_ignore_ascii_case(identifier));
    if !matches_active {
        return if stage == MobileLinkStageDto::Live {
            MobileGarageActionStateDto::Saved
        } else {
            MobileGarageActionStateDto::Connect
        };
    }
    match stage {
        MobileLinkStageDto::Live => MobileGarageActionStateDto::Connected,
        MobileLinkStageDto::Failed => MobileGarageActionStateDto::Retry,
        MobileLinkStageDto::Identified
        | MobileLinkStageDto::Connecting
        | MobileLinkStageDto::Discovering
        | MobileLinkStageDto::Subscribing
        | MobileLinkStageDto::Retrying => MobileGarageActionStateDto::Connecting,
        MobileLinkStageDto::Starting
        | MobileLinkStageDto::Scanning
        | MobileLinkStageDto::PermissionDenied
        | MobileLinkStageDto::Unavailable
        | MobileLinkStageDto::Capturing => MobileGarageActionStateDto::Connect,
    }
}

impl MobileLinkViewDto {
    fn read(inner: &crate::MobileSessionState, effect: LinkEffect) -> Self {
        let view = inner.session_state().link_view();
        Self {
            stage: view.stage.into(),
            selected_identifier: view.platform_identifier.clone().or_else(|| {
                inner
                    .session_state()
                    .connection
                    .preferences()
                    .saved_identifier
                    .clone()
            }),
            draining: view.drain.is_some(),
            selection_revision: inner.session_state().connection.selection_revision(),
            pending_saved_identifier: inner
                .session_state()
                .connection
                .pending_saved_identifier()
                .map(str::to_owned),
            pending_saved_deadline_ms: inner
                .session_state()
                .connection
                .saved_wait_deadline()
                .map(cutout_core::MonotonicTimestamp::get),
            can_auto_pair: view.can_auto_pair(),
            platform_identifier: view.platform_identifier,
            unavailable_selection: view.unavailable_selection,
            label: view.label.map(Into::into),
            diagnostic: view.diagnostic.map(Into::into),
            retry: inner
                .session_state()
                .connection
                .scheduled_retry()
                .map(Into::into),
            saved_identifier: inner
                .session_state()
                .connection
                .preferences()
                .saved_identifier
                .clone(),
            auto_connect: inner.session_state().connection.preferences().auto_connect,
            session: inner.snapshot().into(),
            accepted: effect != LinkEffect::Ignored,
            disconnect_unidentified: effect == LinkEffect::DisconnectUnidentified,
        }
    }
}

#[uniffi::export]
impl CutoutSessionStateHandle {
    /// A read never starts or resets a connection.
    pub fn link_view(&self) -> MobileLinkViewDto {
        MobileLinkViewDto::read(&self.lock_inner(), LinkEffect::Applied)
    }

    /// Borrowed recordings keep their verified Ride. Only an owned capture
    /// or a first-use fallback changes how the transport handles notifications.
    pub fn is_record_only_connection(&self) -> bool {
        self.lock_inner()
            .session_state()
            .is_record_only_connection()
    }

    pub fn configure_link(&self, auto_connect: bool, permits_restoration: bool) {
        let mut inner = self.lock_inner();
        let prefs = inner.link_preferences_mut();
        prefs.auto_connect = auto_connect;
        prefs.permits_restoration = permits_restoration;
    }

    pub fn set_link_auto_connect(&self, enabled: bool) {
        self.lock_inner().link_preferences_mut().auto_connect = enabled;
    }

    /// Retire the old decoder and retain the last admitted target under one lock.
    pub fn finish_transport_drain(&self) -> Option<String> {
        self.clear_bms_snapshot();
        let target = {
            let mut inner = self.lock_inner();
            let view = inner.session_state().connection.link_view();
            let replacement = if view.drain == Some(cutout_core::DrainAction::Replace) {
                view.platform_identifier.clone()
            } else {
                None
            };
            inner.disconnect();
            if let Some(identifier) = replacement.as_ref() {
                inner.observe_link(
                    LinkEvent::Select {
                        identifier: identifier.clone(),
                    },
                    None,
                    None,
                );
            }
            replacement
        };
        self.signal_battery_estimator_projection_changed();
        target
    }

    pub fn set_saved_link(&self, identifier: Option<String>) -> u64 {
        let mut inner = self.lock_inner();
        let prefs = inner.link_preferences_mut();
        prefs.saved_identifier = identifier;
        prefs.selection.replace()
    }

    pub fn saved_link_write_is_current(&self, revision: u64) -> bool {
        self.lock_inner()
            .session_state()
            .connection
            .preferences()
            .selection
            .current(revision)
    }

    pub fn begin_saved_link_load(&self) -> Option<u64> {
        self.lock_inner().link_preferences_mut().selection.begin()
    }

    pub fn complete_saved_link_load(
        &self,
        revision: u64,
        success: bool,
        identifier: Option<String>,
    ) -> bool {
        let mut inner = self.lock_inner();
        let prefs = inner.link_preferences_mut();
        if !prefs.selection.complete(revision, success) {
            return false;
        }
        if success {
            prefs.saved_identifier = identifier;
        }
        true
    }

    pub fn select_cockpit_scope(
        &self,
        identity: String,
        lookup: crate::MobileVehicleKindDto,
        presentation: Option<crate::MobileVehicleKindDto>,
    ) -> MobileCockpitScopeChangeDto {
        let (identity_changed, changed) = self.lock_inner().link_preferences_mut().cockpit.select(
            identity,
            lookup.into(),
            presentation.map(Into::into),
        );
        MobileCockpitScopeChangeDto {
            identity_changed,
            changed,
        }
    }

    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI exports own boundary strings"
    )]
    pub fn cockpit_scope_matches(
        &self,
        identity: String,
        lookup: crate::MobileVehicleKindDto,
    ) -> bool {
        self.lock_inner()
            .session_state()
            .connection
            .preferences()
            .cockpit
            .matches(&identity, lookup.into())
    }

    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI exports own boundary strings"
    )]
    pub fn remember_link_name(&self, identifier: String, name: String) {
        self.lock_inner()
            .link_preferences_mut()
            .names
            .insert(identifier.to_ascii_lowercase(), name);
    }

    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI exports own boundary strings"
    )]
    pub fn link_name(&self, identifier: String) -> Option<String> {
        self.lock_inner()
            .session_state()
            .connection
            .preferences()
            .names
            .get(&identifier.to_ascii_lowercase())
            .cloned()
    }

    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI exports own boundary vectors"
    )]
    pub fn automatic_link_target(&self, available: Vec<String>) -> Option<String> {
        let inner = self.lock_inner();
        let state = inner.session_state();
        if state.connection.intent == cutout_core::DeviceConnectionIntent::RecordOnly {
            return None;
        }
        state
            .connection
            .automatic_target(&available)
            .map(str::to_owned)
    }

    pub fn observe_link(
        &self,
        event: MobileLinkEventDto,
        label: Option<MobileLinkLabelDto>,
        diagnostic: Option<MobileLinkDiagnosticDto>,
    ) -> MobileLinkViewDto {
        let mut inner = self.lock_inner();
        let effect = inner.observe_link(
            event.into(),
            label.map(Into::into),
            diagnostic.map(Into::into),
        );
        MobileLinkViewDto::read(&inner, effect)
    }

    /// Return the result for this event before any subsequent callback can intervene.
    pub fn apply_link_event(&self, event: MobileLinkEventDto) -> MobileLinkViewDto {
        self.observe_link(event, None, None)
    }
}

/// Preference reload and reset decisions taken atomically with the active cockpit scope.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileCockpitScopeChangeDto {
    pub identity_changed: bool,
    pub changed: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn garage_connect_intents_are_disabled_during_an_active_ride() {
        for stage in [
            MobileLinkStageDto::Live,
            MobileLinkStageDto::Connecting,
            MobileLinkStageDto::Failed,
        ] {
            let action =
                mobile_garage_action_state(Some(stage), Some("board".into()), "BOARD".into());
            assert_eq!(
                mobile_garage_action_enabled(action),
                stage == MobileLinkStageDto::Failed
            );
        }
        assert!(!mobile_garage_action_enabled(
            MobileGarageActionStateDto::Saved
        ));
        assert!(mobile_garage_action_enabled(mobile_garage_action_state(
            None,
            None,
            "board".into()
        )));
    }

    #[test]
    fn garage_action_states_follow_the_rust_link_stage_and_identifier() {
        let cases = [
            (
                MobileLinkStageDto::Starting,
                MobileGarageActionStateDto::Connect,
            ),
            (
                MobileLinkStageDto::Scanning,
                MobileGarageActionStateDto::Connect,
            ),
            (
                MobileLinkStageDto::PermissionDenied,
                MobileGarageActionStateDto::Connect,
            ),
            (
                MobileLinkStageDto::Unavailable,
                MobileGarageActionStateDto::Connect,
            ),
            (
                MobileLinkStageDto::Identified,
                MobileGarageActionStateDto::Connecting,
            ),
            (
                MobileLinkStageDto::Connecting,
                MobileGarageActionStateDto::Connecting,
            ),
            (
                MobileLinkStageDto::Discovering,
                MobileGarageActionStateDto::Connecting,
            ),
            (
                MobileLinkStageDto::Subscribing,
                MobileGarageActionStateDto::Connecting,
            ),
            (
                MobileLinkStageDto::Retrying,
                MobileGarageActionStateDto::Connecting,
            ),
            (
                MobileLinkStageDto::Live,
                MobileGarageActionStateDto::Connected,
            ),
            (
                MobileLinkStageDto::Failed,
                MobileGarageActionStateDto::Retry,
            ),
            (
                MobileLinkStageDto::Capturing,
                MobileGarageActionStateDto::Connect,
            ),
        ];
        for (stage, expected) in cases {
            assert_eq!(
                garage_action_state(stage, Some("device-a"), "DEVICE-A"),
                expected
            );
            assert_eq!(
                garage_action_state(stage, Some("device-a"), "device-b"),
                if stage == MobileLinkStageDto::Live {
                    MobileGarageActionStateDto::Saved
                } else {
                    MobileGarageActionStateDto::Connect
                }
            );
        }
    }

    #[test]
    fn selected_identifier_prefers_the_active_rust_link_then_saved_preference() {
        let session = CutoutSessionStateHandle::new();
        assert_eq!(session.link_view().selected_identifier, None);

        session.set_saved_link(Some("saved-device".into()));
        assert_eq!(
            session.link_view().selected_identifier.as_deref(),
            Some("saved-device")
        );

        session.apply_link_event(MobileLinkEventDto::Select {
            identifier: "active-device".into(),
        });
        assert_eq!(
            session.link_view().selected_identifier.as_deref(),
            Some("active-device")
        );
    }

    #[test]
    fn transport_drain_preserves_only_the_latest_explicit_target() {
        let session = CutoutSessionStateHandle::new();
        for stop in [true, false] {
            session.begin_connection_attempt("old".into(), 1);
            for device in ["next", "final"] {
                assert!(
                    session
                        .apply_link_event(MobileLinkEventDto::Select {
                            identifier: device.into()
                        })
                        .accepted
                );
                session.apply_link_event(MobileLinkEventDto::Drain { replace: true });
            }
            if stop {
                session.apply_link_event(MobileLinkEventDto::Drain { replace: false });
            }
            let expected = (!stop).then_some("final");
            assert_eq!(session.finish_transport_drain().as_deref(), expected);
            assert_eq!(session.link_view().platform_identifier.as_deref(), expected);
            assert!(!session.link_view().draining);
        }
    }
}
