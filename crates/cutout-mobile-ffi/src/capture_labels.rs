//! Mechanical mobile mappings for the shared capture annotation vocabulary.
use cutout_core::{CaptureLabelState, CaptureLabelTransition, CaptureSessionLabel};
use std::sync::{Arc, Mutex, PoisonError};

/// One requested change to the active writer's capture labels.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileCaptureLabelActionDto {
    /// Start a label, closing any exclusive predecessor atomically.
    Start { label: MobileCaptureLabelDto },
    /// Stop a label that is currently active.
    Stop { label: MobileCaptureLabelDto },
}

/// A label request was not recorded; prior admitted labels remain unchanged.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error, uniffi::Error)]
pub enum MobileCaptureAnnotationError {
    /// This capture cannot fit the change and every required closing boundary.
    #[error("capture annotation capacity reached")]
    CapacityReached,
    /// The requested capture no longer owns a recording writer.
    #[error("capture is not recording")]
    NotRecording,
    /// Bounded queue admission lost this metadata update; the writer remains usable.
    #[error("capture annotation admission lost {dropped_messages} messages")]
    AdmissionLost {
        /// Metadata messages not retained by the capture queue.
        dropped_messages: u64,
    },
    /// The writer could not accept the metadata update.
    #[error("capture writer rejected the annotation")]
    WriterFailed,
}

macro_rules! capture_labels {
    ($($name:ident),+ $(,)?) => {
        /// Typed capture label. Display names belong to the native localization catalog.
        #[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
        pub enum MobileCaptureLabelDto { $( $name, )+ }
        impl From<MobileCaptureLabelDto> for CaptureSessionLabel {
            fn from(label: MobileCaptureLabelDto) -> Self {
                match label { $( MobileCaptureLabelDto::$name => Self::$name, )+ }
            }
        }
        impl From<CaptureSessionLabel> for MobileCaptureLabelDto {
            fn from(label: CaptureSessionLabel) -> Self {
                match label { $( CaptureSessionLabel::$name => Self::$name, )+ }
            }
        }
    };
}
capture_labels!(
    PoweredOnStationary,
    RollingForward,
    RollingBackward,
    LiftedWheel,
    Charging,
    HeadlightToggled,
    Horn,
    RideModeChange,
    AlarmChange,
    BmsScreen,
    DisconnectReconnect,
    PowerCycle,
    Ride,
    Balancing,
    LowBeamOn,
    LowBeamOff,
    HighBeamOn,
    HighBeamOff,
    PedalsHard,
    PedalsMedium,
    PedalsSoft,
    ResetTrip,
    SoftwareLock,
    SoftwareUnlock,
    TiltbackSpeed,
    AlarmSpeed,
    AngleAdjustment,
    RideMode,
    PwmPercent,
    PedalHardness,
    DisplayBrightness,
    DynamicAssist,
    PedalDipCompensation,
    LateralCutoff,
    VoltageCorrection,
    DisplayUnits,
    BrakeOverpressureAlarm,
    BeeperVolume,
    RollAngleMode,
    LedPattern
);

/// Returns the stable annotation/localization key from the Rust vocabulary.
#[uniffi::export]
#[must_use]
pub fn capture_label_slug(label: MobileCaptureLabelDto) -> String {
    CaptureSessionLabel::from(label).slug().to_owned()
}

/// Tests observation exclusivity without duplicating policy in mobile code.
#[uniffi::export]
#[must_use]
pub fn capture_labels_are_mutually_exclusive(
    left: MobileCaptureLabelDto,
    right: MobileCaptureLabelDto,
) -> bool {
    CaptureSessionLabel::from(left).is_mutually_exclusive(right.into())
}

/// Capture annotation interval state, independent of localization and view lifetime.
#[derive(Debug, Default, uniffi::Object)]
pub struct MobileCaptureLabels {
    inner: Mutex<CaptureLabelState>,
}

#[uniffi::export]
impl MobileCaptureLabels {
    /// Creates an empty set of intervals for one capture presentation owner.
    #[uniffi::constructor]
    #[must_use]
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Returns zero, one, or two ordered annotation values; duplicates are no-ops.
    pub fn start(&self, label: MobileCaptureLabelDto) -> Vec<String> {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .start(label.into())
            .map(CaptureLabelTransition::annotation_value)
            .collect()
    }

    /// Returns an annotation only when the interval was active.
    pub fn stop(&self, label: MobileCaptureLabelDto) -> Option<String> {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .stop(label.into())
            .map(CaptureLabelTransition::annotation_value)
    }

    /// Current active labels in start order.
    #[must_use]
    pub fn active(&self) -> Vec<MobileCaptureLabelDto> {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .active()
            .iter()
            .copied()
            .map(Into::into)
            .collect()
    }
}

#[cfg(test)]
impl MobileCaptureLabels {
    /// Closes active intervals and returns their ordered stop annotations.
    fn close_intervals(&self) -> Vec<String> {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .close()
            .map(CaptureLabelTransition::annotation_value)
            .collect()
    }
}

/// Rust-owned active label projection, last changed label, and annotation error state.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct ActiveCaptureLabels {
    active: Vec<MobileCaptureLabelDto>,
    last_label: Option<MobileCaptureLabelDto>,
    error: Option<MobileCaptureAnnotationError>,
}

impl ActiveCaptureLabels {
    pub(crate) fn can_apply(&self, action: MobileCaptureLabelActionDto) -> bool {
        match action {
            MobileCaptureLabelActionDto::Start { label } => !self.active.contains(&label),
            MobileCaptureLabelActionDto::Stop { label } => self.active.contains(&label),
        }
    }

    pub(crate) fn apply_success(
        &mut self,
        action: MobileCaptureLabelActionDto,
        returned_labels: Vec<MobileCaptureLabelDto>,
    ) -> MobileCaptureLabelDto {
        let changed = match action {
            MobileCaptureLabelActionDto::Start { label }
            | MobileCaptureLabelActionDto::Stop { label } => label,
        };
        let mut deduped = Vec::with_capacity(returned_labels.len());
        for entry in returned_labels {
            if !deduped.contains(&entry) {
                deduped.push(entry);
            }
        }
        self.active = deduped;
        self.last_label = Some(changed);
        self.error = None;
        changed
    }

    pub(crate) fn apply_failure(&mut self, error: MobileCaptureAnnotationError) {
        self.error = Some(error);
    }

    pub(crate) fn dismiss_error(&mut self) {
        self.error = None;
    }

    pub(crate) fn clear(&mut self) {
        self.active.clear();
        self.error = None;
    }

    pub(crate) fn reset(&mut self) {
        self.active.clear();
        self.last_label = None;
        self.error = None;
    }

    pub(crate) fn active(&self) -> &[MobileCaptureLabelDto] {
        &self.active
    }

    pub(crate) fn last_label(&self) -> Option<MobileCaptureLabelDto> {
        self.last_label
    }

    pub(crate) fn error(&self) -> Option<MobileCaptureAnnotationError> {
        self.error
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_capture_labels_deduplicate_and_preserve_error_rules() {
        let mut state = ActiveCaptureLabels::default();
        assert!(state.can_apply(MobileCaptureLabelActionDto::Start {
            label: MobileCaptureLabelDto::LowBeamOn
        }));
        assert!(!state.can_apply(MobileCaptureLabelActionDto::Stop {
            label: MobileCaptureLabelDto::LowBeamOn
        }));

        let started = state.apply_success(
            MobileCaptureLabelActionDto::Start {
                label: MobileCaptureLabelDto::LowBeamOn,
            },
            vec![
                MobileCaptureLabelDto::LowBeamOn,
                MobileCaptureLabelDto::LowBeamOn,
            ],
        );
        assert_eq!(started, MobileCaptureLabelDto::LowBeamOn);
        assert_eq!(state.active(), &[MobileCaptureLabelDto::LowBeamOn]);
        assert_eq!(state.last_label(), Some(MobileCaptureLabelDto::LowBeamOn));
        assert_eq!(state.error(), None);
        assert!(!state.can_apply(MobileCaptureLabelActionDto::Start {
            label: MobileCaptureLabelDto::LowBeamOn
        }));
        assert!(state.can_apply(MobileCaptureLabelActionDto::Stop {
            label: MobileCaptureLabelDto::LowBeamOn
        }));

        state.apply_failure(MobileCaptureAnnotationError::CapacityReached);
        assert_eq!(state.active(), &[MobileCaptureLabelDto::LowBeamOn]);
        assert_eq!(
            state.error(),
            Some(MobileCaptureAnnotationError::CapacityReached)
        );

        state.apply_success(
            MobileCaptureLabelActionDto::Stop {
                label: MobileCaptureLabelDto::LowBeamOn,
            },
            Vec::new(),
        );
        assert_eq!(state.active(), []);
        assert_eq!(state.last_label(), Some(MobileCaptureLabelDto::LowBeamOn));
        assert_eq!(state.error(), None);

        state.apply_failure(MobileCaptureAnnotationError::AdmissionLost {
            dropped_messages: 2,
        });
        state.clear();
        assert_eq!(state.active(), []);
        assert_eq!(state.error(), None);
        assert_eq!(state.last_label(), Some(MobileCaptureLabelDto::LowBeamOn));

        state.reset();
        assert_eq!(state.last_label(), None);
    }

    #[test]
    fn capture_label_closure_returns_every_stop_through_ffi() {
        let labels = MobileCaptureLabels::new();
        assert_eq!(labels.start(MobileCaptureLabelDto::Ride), ["ride_start"]);
        assert_eq!(
            labels.start(MobileCaptureLabelDto::Balancing),
            ["balancing_start"]
        );
        assert_eq!(labels.close_intervals(), ["ride_stop", "balancing_stop"]);
        assert_eq!(labels.active().len(), 0);
        assert_eq!(labels.close_intervals().len(), 0);
        assert!(!capture_labels_are_mutually_exclusive(
            MobileCaptureLabelDto::LowBeamOn,
            MobileCaptureLabelDto::LowBeamOn
        ));
        assert!(capture_labels_are_mutually_exclusive(
            MobileCaptureLabelDto::LowBeamOn,
            MobileCaptureLabelDto::LowBeamOff
        ));
    }
}
