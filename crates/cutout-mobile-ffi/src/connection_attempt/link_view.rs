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
        allow_repeat: bool,
    },
    Identify {
        identifier: String,
    },
    Retry {
        identifier: String,
    },
    Clear,
    AutoPair {
        allowed: bool,
    },
    Progress {
        connection: MobileConnectionAttemptSnapshotDto,
        stage: MobileLinkStageDto,
    },
}

impl From<MobileLinkEventDto> for LinkEvent {
    fn from(event: MobileLinkEventDto) -> Self {
        match event {
            MobileLinkEventDto::Select {
                identifier,
                allow_repeat,
            } => Self::Select {
                identifier,
                allow_repeat,
            },
            MobileLinkEventDto::Identify { identifier } => Self::Identify(identifier),
            MobileLinkEventDto::Retry { identifier } => Self::Retry(identifier),
            MobileLinkEventDto::Clear => Self::Clear,
            MobileLinkEventDto::AutoPair { allowed } => Self::AutoPair(allowed),
            MobileLinkEventDto::Progress { connection, stage } => Self::Progress {
                generation: connection.generation,
                token: connection.token.map(Into::into),
                stage: stage.into(),
            },
        }
    }
}

/// Renderable state and its identity come from the same lock acquisition.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileLinkViewDto {
    pub stage: MobileLinkStageDto,
    pub platform_identifier: Option<String>,
    pub can_auto_pair: bool,
    pub session: MobileDeviceSessionSnapshotDto,
    pub accepted: bool,
    pub disconnect_unidentified: bool,
}

impl MobileLinkViewDto {
    fn read(inner: &crate::MobileSessionState, effect: LinkEffect) -> Self {
        let view = inner.session_state().connection.link_view();
        Self {
            stage: view.stage.into(),
            platform_identifier: view.platform_identifier.clone(),
            can_auto_pair: view.can_auto_pair(),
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

    /// Return the result for this event before any subsequent callback can intervene.
    pub fn apply_link_event(&self, event: MobileLinkEventDto) -> MobileLinkViewDto {
        let mut inner = self.lock_inner();
        let effect = inner.apply_link_event(event.into());
        MobileLinkViewDto::read(&inner, effect)
    }
}
