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
    Select {
        identifier: String,
    },
    QueueSaved {
        identifier: String,
    },
    CancelSaved {
        revision: u64,
    },
    Identify {
        identifier: String,
    },
    Retry {
        identifier: String,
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
            MobileLinkEventDto::Select { identifier } => Self::Select { identifier },
            MobileLinkEventDto::QueueSaved { identifier } => Self::QueueSaved(identifier),
            MobileLinkEventDto::CancelSaved { revision } => Self::CancelSaved(revision),
            MobileLinkEventDto::Identify { identifier } => Self::Identify(identifier),
            MobileLinkEventDto::Retry { identifier } => Self::Retry(identifier),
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
            LinkDiagnostic::SessionFailed(message) => Self::SessionFailed { message: message },
            LinkDiagnostic::ConnectFailed(message) => Self::ConnectFailed { message: message },
            LinkDiagnostic::ServiceDiscoveryFailed(message) => {
                Self::ServiceDiscoveryFailed { message: message }
            }
            LinkDiagnostic::CharacteristicDiscoveryFailed(message) => {
                Self::CharacteristicDiscoveryFailed { message: message }
            }
            LinkDiagnostic::NotificationFailed(message) => {
                Self::NotificationFailed { message: message }
            }
            LinkDiagnostic::NotificationIngestFailed(message) => {
                Self::NotificationIngestFailed { message: message }
            }
            LinkDiagnostic::Unavailable(raw) => Self::Unavailable { raw: raw },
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
pub struct MobileLinkViewDto {
    pub stage: MobileLinkStageDto,
    pub platform_identifier: Option<String>,
    pub can_auto_pair: bool,
    pub selection_revision: u64,
    pub pending_saved_identifier: Option<String>,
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

impl MobileLinkViewDto {
    fn read(inner: &crate::MobileSessionState, effect: LinkEffect) -> Self {
        let view = inner.session_state().link_view();
        Self {
            stage: view.stage.into(),
            selection_revision: inner.session_state().connection.selection_revision(),
            pending_saved_identifier: inner
                .session_state()
                .connection
                .pending_saved_identifier()
                .map(str::to_owned),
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

    pub fn set_saved_link(&self, identifier: Option<String>) {
        self.lock_inner().link_preferences_mut().saved_identifier = identifier;
    }

    pub fn remember_link_name(&self, identifier: String, name: String) {
        self.lock_inner()
            .link_preferences_mut()
            .names
            .insert(identifier.to_ascii_lowercase(), name);
    }

    pub fn link_name(&self, identifier: String) -> Option<String> {
        self.lock_inner()
            .session_state()
            .connection
            .preferences()
            .names
            .get(&identifier.to_ascii_lowercase())
            .cloned()
    }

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
