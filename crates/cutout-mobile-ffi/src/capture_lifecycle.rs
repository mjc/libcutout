//! Capture lifecycle through the existing session-state owner.

use crate::{
    CutoutSessionStateHandle, MobileCaptureFinishOutcomeDto, MobileCaptureIntegrityDto,
    MobileCaptureJsonlExportDto, MobileCaptureLabelActionDto, MobileCaptureLabelDto,
    MobileCaptureSubmissionSourceDto, MobileCaptureWriteOutcomeDto, MobileCaptureWriterStatusDto,
    MobileConnectionAttemptTokenDto, capture_labels::ActiveCaptureLabels,
};
use cutout_application::session::{CaptureWriteDecision, CaptureWriterOutcome};
use cutout_core::{
    CaptureAttemptSnapshot, CaptureCompletionDisposition, CaptureFinishToken, CaptureGeneration,
    CaptureOrigin, CaptureStage, CaptureTransportOwnership, CaptureTransportRelease,
};
use std::{
    collections::BTreeMap,
    path::Path,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{SystemTime, UNIX_EPOCH},
};

macro_rules! capture_enum {
    ($mobile:ident, $core:ident, $($variant:ident),+ $(,)?) => {
        /// Binding representation of the shared capture lifecycle vocabulary.
        #[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
        pub enum $mobile { $($variant),+ }
        impl From<$core> for $mobile {
            fn from(value: $core) -> Self { match value { $($core::$variant => Self::$variant),+ } }
        }
        impl From<$mobile> for $core {
            fn from(value: $mobile) -> Self { match value { $($mobile::$variant => Self::$variant),+ } }
        }
    };
}

capture_enum!(MobileCaptureOriginDto, CaptureOrigin, Automatic, Manual);
capture_enum!(
    MobileCaptureTransportOwnershipDto,
    CaptureTransportOwnership,
    Borrowed,
    CaptureOwned
);
capture_enum!(
    MobileCaptureStageDto,
    CaptureStage,
    Starting,
    Recording,
    Saving,
    SaveFailed,
    Finalizing,
    Saved,
    Failed
);

/// Rust's decision for how the session should handle one capture-writer result.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileCaptureWriteDecisionDto {
    /// Keep processing the session; the writer accepted the event.
    Continue,
    /// Metadata admission rejected the event, but the writer remains usable.
    Rejected,
    /// Evidence was lost at bounded admission, but the writer remains usable.
    AdmissionLost,
    /// The current writer failed and native failure effects should run.
    FailWriter,
    /// The result did not belong to an active writer of the current capture attempt.
    StaleFailure,
}

impl From<CaptureWriteDecision> for MobileCaptureWriteDecisionDto {
    fn from(value: CaptureWriteDecision) -> Self {
        match value {
            CaptureWriteDecision::Continue => Self::Continue,
            CaptureWriteDecision::Rejected => Self::Rejected,
            CaptureWriteDecision::AdmissionLost => Self::AdmissionLost,
            CaptureWriteDecision::FailWriter => Self::FailWriter,
            CaptureWriteDecision::StaleFailure => Self::StaleFailure,
        }
    }
}
impl From<MobileCaptureWriteDecisionDto> for CaptureWriteDecision {
    fn from(value: MobileCaptureWriteDecisionDto) -> Self {
        match value {
            MobileCaptureWriteDecisionDto::Continue => Self::Continue,
            MobileCaptureWriteDecisionDto::Rejected => Self::Rejected,
            MobileCaptureWriteDecisionDto::AdmissionLost => Self::AdmissionLost,
            MobileCaptureWriteDecisionDto::FailWriter => Self::FailWriter,
            MobileCaptureWriteDecisionDto::StaleFailure => Self::StaleFailure,
        }
    }
}

/// Durability receipt for one flush; observation loss is tracked separately.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileCaptureFlushOutcomeDto {
    /// All evidence preceding the admitted barrier is durable.
    Flushed,
    /// The healthy writer rejected this control request; retry is possible.
    Rejected,
    /// The writer failed or an admitted barrier has no valid durable receipt.
    Failed {
        /// First fatal writer cause.
        message: String,
    },
}

/// Rust's decision about transport cleanup after one capture flush.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileCaptureTransportReleaseDto {
    /// The flush was rejected or failed, so retry ownership remains active.
    Rejected,
    /// Writer finalization may continue without releasing a transport.
    WriterOnly,
    /// Release exactly the connection attempt created for this capture.
    ReleaseOwnedTransport {
        /// Connection identity retained when capture ownership was admitted.
        connection_attempt: MobileConnectionAttemptTokenDto,
    },
}

impl From<libcutout_persistence::CaptureFlushOutcome> for MobileCaptureFlushOutcomeDto {
    fn from(outcome: libcutout_persistence::CaptureFlushOutcome) -> Self {
        match outcome {
            libcutout_persistence::CaptureFlushOutcome::Flushed => Self::Flushed,
            libcutout_persistence::CaptureFlushOutcome::Rejected => Self::Rejected,
            libcutout_persistence::CaptureFlushOutcome::Failed { message } => {
                Self::Failed { message }
            }
        }
    }
}

fn apply_writer_health(
    handle: &CutoutSessionStateHandle,
    generation: Option<MobileCaptureGenerationDto>,
    fatal: bool,
    healthy: MobileCaptureWriteDecisionDto,
) -> MobileCaptureWriteDecisionDto {
    handle
        .lock_inner()
        .apply_capture_writer_health(generation.map(Into::into), fatal, healthy.into())
        .into()
}

/// One Rust-issued writer attempt, not a connection or device identity.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileCaptureGenerationDto {
    /// Monotonic session-local generation.
    pub value: u64,
}

impl From<MobileCaptureGenerationDto> for CaptureGeneration {
    fn from(value: MobileCaptureGenerationDto) -> Self {
        Self::new(value.value)
    }
}
impl From<CaptureGeneration> for MobileCaptureGenerationDto {
    fn from(value: CaptureGeneration) -> Self {
        Self { value: value.get() }
    }
}

/// Generation-fenced projection, including failures before recording begins.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileCaptureAttemptDto {
    /// Writer identity.
    pub generation: MobileCaptureGenerationDto,
    /// Connection ownership intent.
    pub origin: MobileCaptureOriginDto,
    /// Current lifecycle stage.
    pub stage: MobileCaptureStageDto,
}

impl From<CaptureAttemptSnapshot> for MobileCaptureAttemptDto {
    fn from(value: CaptureAttemptSnapshot) -> Self {
        Self {
            generation: value.generation.into(),
            origin: value.origin.into(),
            stage: value.stage.into(),
        }
    }
}

/// One atomic lifecycle/admission publication for the native session and UI.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileCaptureLifecycleSnapshotDto {
    /// Most recent attempt, absent before the first request.
    pub attempt: Option<MobileCaptureAttemptDto>,
    /// Generation that can still accept capture events or finish operations.
    pub active_generation: Option<MobileCaptureGenerationDto>,
    /// Whether the active writer is inside save or finalization.
    pub is_finishing: bool,
    /// Rust-authorized manual finish action for the current attempt.
    pub finish_availability: MobileCaptureFinishAvailabilityDto,
    /// Whether a writer slot can be reserved.
    pub can_start: bool,
    /// Whether ordinary pairing may retire automatic evidence and connect.
    pub can_pair: bool,
}

/// Manual finish action derived from the authoritative capture stage and origin.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileCaptureFinishAvailabilityDto {
    Unavailable,
    Stop,
    Retry,
}

/// One admitted asynchronous save; stale captures and stale retries are rejected.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileCaptureFinishTokenDto {
    /// Capture identity.
    pub generation: MobileCaptureGenerationDto,
    /// Save retry identity.
    pub operation: u64,
}

impl From<CaptureFinishToken> for MobileCaptureFinishTokenDto {
    fn from(value: CaptureFinishToken) -> Self {
        Self {
            generation: value.generation().into(),
            operation: value.operation(),
        }
    }
}
impl From<MobileCaptureFinishTokenDto> for CaptureFinishToken {
    fn from(value: MobileCaptureFinishTokenDto) -> Self {
        Self::new(value.generation.into(), value.operation)
    }
}

#[uniffi::export]
impl CutoutSessionStateHandle {
    /// Reads admission without copying unrelated telemetry or settings.
    pub fn capture_lifecycle_snapshot(&self) -> MobileCaptureLifecycleSnapshotDto {
        let snapshot = self.lock_inner().capture_snapshot();
        let active_generation = snapshot
            .attempt
            .filter(|attempt| match attempt.stage {
                CaptureStage::Recording
                | CaptureStage::Saving
                | CaptureStage::SaveFailed
                | CaptureStage::Finalizing => true,
                _ => false,
            })
            .map(|attempt| MobileCaptureGenerationDto::from(attempt.generation));
        let is_finishing = snapshot.attempt.is_some_and(|attempt| match attempt.stage {
            CaptureStage::Saving | CaptureStage::Finalizing => true,
            _ => false,
        });
        let finish_availability = match snapshot.attempt {
            Some(attempt)
                if attempt.origin == CaptureOrigin::Manual
                    && attempt.stage == CaptureStage::Recording =>
            {
                MobileCaptureFinishAvailabilityDto::Stop
            }
            Some(attempt)
                if attempt.origin == CaptureOrigin::Manual
                    && attempt.stage == CaptureStage::SaveFailed =>
            {
                MobileCaptureFinishAvailabilityDto::Retry
            }
            _ => MobileCaptureFinishAvailabilityDto::Unavailable,
        };
        MobileCaptureLifecycleSnapshotDto {
            attempt: snapshot.attempt.map(Into::into),
            active_generation,
            is_finishing,
            finish_availability,
            can_start: snapshot.can_start,
            can_pair: snapshot.can_pair,
        }
    }

    /// Reserves an attempt before invoking the existing writer constructor.
    pub fn begin_capture(
        &self,
        origin: MobileCaptureOriginDto,
    ) -> Option<MobileCaptureGenerationDto> {
        self.lock_inner()
            .begin_capture(origin.into(), CaptureTransportOwnership::Borrowed, None)
            .map(Into::into)
    }

    /// Admits a capture together with its native transport-creation observation.
    pub fn begin_consented_capture(
        &self,
        origin: MobileCaptureOriginDto,
        transport_ownership: MobileCaptureTransportOwnershipDto,
        connection_attempt: Option<MobileConnectionAttemptTokenDto>,
    ) -> Option<MobileCaptureGenerationDto> {
        if !crate::diagnostic_consent::admits_capture_origin(origin) {
            return None;
        }
        self.lock_inner()
            .begin_capture(
                origin.into(),
                transport_ownership.into(),
                connection_attempt.map(Into::into),
            )
            .map(Into::into)
    }

    /// Reports successful writer creation, never just the user's intent to start.
    pub fn capture_writer_started(&self, generation: MobileCaptureGenerationDto) -> bool {
        self.lock_inner().capture_writer_started(generation.into())
    }

    /// Reports a failed constructor for its reserved attempt.
    pub fn capture_writer_start_failed(&self, generation: MobileCaptureGenerationDto) -> bool {
        self.lock_inner()
            .capture_writer_start_failed(generation.into())
    }

    /// Claims a save operation before native asynchronous work.
    pub fn begin_capture_finish(
        &self,
        generation: MobileCaptureGenerationDto,
    ) -> Option<MobileCaptureFinishTokenDto> {
        self.lock_inner()
            .begin_capture_finish(generation.into())
            .map(Into::into)
    }

    /// Authorizes transport release only for this capture's successful save flush.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI enum inputs are owned"
    )]
    pub fn finish_capture_flush(
        &self,
        token: MobileCaptureFinishTokenDto,
        outcome: MobileCaptureFlushOutcomeDto,
    ) -> MobileCaptureTransportReleaseDto {
        let succeeded = match outcome {
            MobileCaptureFlushOutcomeDto::Flushed => true,
            MobileCaptureFlushOutcomeDto::Rejected
            | MobileCaptureFlushOutcomeDto::Failed { .. } => false,
        };
        match self
            .lock_inner()
            .finish_capture_flush(token.into(), succeeded)
        {
            CaptureTransportRelease::Rejected => MobileCaptureTransportReleaseDto::Rejected,
            CaptureTransportRelease::WriterOnly => MobileCaptureTransportReleaseDto::WriterOnly,
            CaptureTransportRelease::ReleaseOwnedTransport(attempt) => {
                MobileCaptureTransportReleaseDto::ReleaseOwnedTransport {
                    connection_attempt: (&attempt).into(),
                }
            }
        }
    }

    /// Interprets one flush receipt without native queue or writer-health policy.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI enum inputs are owned"
    )]
    pub fn apply_capture_flush_outcome(
        &self,
        generation: Option<MobileCaptureGenerationDto>,
        outcome: MobileCaptureFlushOutcomeDto,
    ) -> MobileCaptureWriteDecisionDto {
        match outcome {
            MobileCaptureFlushOutcomeDto::Flushed => apply_writer_health(
                self,
                generation,
                false,
                MobileCaptureWriteDecisionDto::Continue,
            ),
            MobileCaptureFlushOutcomeDto::Rejected => apply_writer_health(
                self,
                generation,
                false,
                MobileCaptureWriteDecisionDto::Rejected,
            ),
            MobileCaptureFlushOutcomeDto::Failed { .. } => apply_writer_health(
                self,
                generation,
                true,
                MobileCaptureWriteDecisionDto::Continue,
            ),
        }
    }

    /// Applies authoritative writer health; counters and diagnostic text do not prove failure.
    #[allow(clippy::needless_pass_by_value)]
    pub fn apply_capture_writer_status(
        &self,
        generation: Option<MobileCaptureGenerationDto>,
        status: MobileCaptureWriterStatusDto,
    ) -> MobileCaptureWriteDecisionDto {
        apply_writer_health(
            self,
            generation,
            status.failed,
            MobileCaptureWriteDecisionDto::Continue,
        )
    }

    /// Marks failed evidence without letting a later counter update clear it.
    pub fn capture_writer_failed(&self, generation: MobileCaptureGenerationDto) -> bool {
        self.lock_inner().capture_writer_failed(generation.into())
    }

    /// Applies a writer result to the Rust-owned capture lifecycle.
    pub fn apply_capture_write_outcome(
        &self,
        generation: Option<MobileCaptureGenerationDto>,
        outcome: MobileCaptureWriteOutcomeDto,
    ) -> MobileCaptureWriteDecisionDto {
        let outcome = match outcome {
            MobileCaptureWriteOutcomeDto::Accepted => CaptureWriterOutcome::Accepted,
            MobileCaptureWriteOutcomeDto::Rejected => CaptureWriterOutcome::Rejected,
            MobileCaptureWriteOutcomeDto::AdmissionLost { .. } => {
                CaptureWriterOutcome::AdmissionLost
            }
            MobileCaptureWriteOutcomeDto::Failed => CaptureWriterOutcome::Failed,
        };
        self.lock_inner()
            .apply_capture_write_outcome(generation.map(Into::into), outcome)
            .into()
    }

    /// Detaches active ownership while the consumed writer finishes.
    pub fn retire_capture_writer(&self, generation: MobileCaptureGenerationDto) -> bool {
        self.lock_inner().retire_capture_writer(generation.into())
    }

    /// Consumes one owned terminal receipt, preserving current state for retired writers.
    pub fn complete_capture_writer(
        &self,
        generation: MobileCaptureGenerationDto,
        completion: crate::MobileCaptureCompletionDto,
        prior_write_outcome: MobileCaptureWriteOutcomeDto,
    ) -> crate::MobileCaptureCompletionDecisionDto {
        match completion.finish {
            MobileCaptureFinishOutcomeDto::NotStarted
            | MobileCaptureFinishOutcomeDto::Finalizing => {
                return crate::MobileCaptureCompletionDecisionDto::Rejected;
            }
            MobileCaptureFinishOutcomeDto::ArtifactAvailable { .. }
            | MobileCaptureFinishOutcomeDto::DatabaseFinished { .. }
            | MobileCaptureFinishOutcomeDto::Failed { .. } => {}
        }
        let succeeded =
            crate::capture_completion::completion_succeeded(&completion, prior_write_outcome);
        let disposition = self
            .lock_inner()
            .complete_capture_writer(generation.into(), succeeded);
        match disposition {
            CaptureCompletionDisposition::Rejected => {
                crate::MobileCaptureCompletionDecisionDto::Rejected
            }
            CaptureCompletionDisposition::CurrentAttempt
            | CaptureCompletionDisposition::HistoricalAttempt => {
                crate::capture_completion::publication_for_completion(
                    completion,
                    prior_write_outcome,
                )
            }
        }
    }
}

/// Display identity captured for one recording session.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileCaptureDeviceIdentityDto {
    /// Platform-scoped Bluetooth identifier.
    pub platform_identifier: String,
    /// Human-readable device title.
    pub title: String,
    /// Advertised Bluetooth name when known.
    pub advertised_name: Option<String>,
}

/// Live capture writer progress owned by Rust.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileCaptureProgressDto {
    /// Elapsed recording duration in milliseconds.
    pub elapsed_milliseconds: u64,
    /// Total notifications recorded for the active generation.
    pub notification_count: u64,
    /// Bytes written to the capture output.
    pub file_size_bytes: u64,
    /// Messages currently waiting in the writer queue.
    pub queued_message_count: u64,
    /// Optional diagnostic writer message.
    pub writer_error: Option<String>,
    /// Whether the writer has entered a failed state.
    pub writer_failed: bool,
    /// Messages dropped due to bounded admission.
    pub dropped_message_count: u64,
}

/// Terminal artifact outcome classified for completed live captures.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileCaptureArtifactOutcomeDto {
    /// Complete capture with a saved file artifact.
    Saved,
    /// Complete durable capture stored without a file export.
    StoredWithoutExport,
    /// Durable capture missing one or more dropped messages.
    Incomplete {
        /// Count of dropped messages before finalization.
        dropped_messages: u64,
    },
    /// Durable capture whose completeness could not be established.
    IntegrityUnknown,
    /// Capture failed before durable completion.
    Failed,
}

/// Completed live-capture artifact projection ordered newest first.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileCaptureCompletedArtifactDto {
    /// Writer generation that produced this artifact.
    pub generation: MobileCaptureGenerationDto,
    /// Exported artifact path, or retained requested path for failed captures.
    pub file_path: Option<String>,
    /// Wall-clock start timestamp in Unix milliseconds.
    pub started_at_unix_ms: i64,
    /// Device identity captured for this generation.
    pub device: Option<MobileCaptureDeviceIdentityDto>,
    /// Whether this capture originated from a manual user action.
    pub is_user_initiated: bool,
    /// Last writer progress received before completion.
    pub progress: Option<MobileCaptureProgressDto>,
    /// Classified terminal outcome.
    pub outcome: MobileCaptureArtifactOutcomeDto,
    /// Durable submission identity when authorized by Rust completion.
    pub submission_source: Option<MobileCaptureSubmissionSourceDto>,
}

/// Structured live capture status before native localization.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileCaptureRecordingStatusDto {
    /// Writer started locally with an output file name.
    RecordingLocally {
        /// Basename of the active capture file.
        file_name: String,
    },
    /// Recording is active with optional label, notification count, and file name.
    Recording {
        /// Most recently changed capture label, if any.
        label: Option<MobileCaptureLabelDto>,
        /// Notifications recorded for this generation.
        notification_count: u64,
        /// Basename of the active capture file, if known.
        file_name: Option<String>,
    },
    /// A capture label interval started.
    LabelStarted {
        /// Label that was started.
        label: MobileCaptureLabelDto,
        /// Notifications recorded when the label started.
        notification_count: u64,
        /// Basename of the active capture file, if known.
        file_name: Option<String>,
    },
    /// A capture label interval stopped.
    LabelStopped {
        /// Label that was stopped.
        label: MobileCaptureLabelDto,
        /// Notifications recorded when the label stopped.
        notification_count: u64,
        /// Basename of the active capture file, if known.
        file_name: Option<String>,
    },
    /// Capture finished with a saved file artifact.
    Saved {
        /// Basename of the saved artifact file.
        file_name: String,
    },
    /// Capture finished durably without a file artifact.
    Stored,
    /// Capture failed.
    Failed,
}

/// Privacy-preserving summary status for the live capture header.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileCaptureSummaryKindDto {
    /// Capture or save failed.
    SaveFailed,
    /// Writer is currently finalizing.
    Saving,
    /// Recording is active and has received notifications.
    Receiving,
    /// Recording is active and waiting for the first notification.
    Waiting,
}

/// Atomic Rust projection for the live capture screen and completed artifact list.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileCaptureFeatureSnapshotDto {
    /// Underlying authoritative session lifecycle snapshot.
    pub lifecycle: MobileCaptureLifecycleSnapshotDto,
    /// Generation currently bound to the live presentation.
    pub presented_generation: Option<MobileCaptureGenerationDto>,
    /// Classified live capture status, if any.
    pub status: Option<MobileCaptureRecordingStatusDto>,
    /// Privacy-preserving summary status for the recording header.
    pub recording_summary: MobileCaptureSummaryKindDto,
    /// Latest writer progress for the presented recording.
    pub progress: Option<MobileCaptureProgressDto>,
    /// Active labels in start order.
    pub active_labels: Vec<MobileCaptureLabelDto>,
    /// Most recent annotation error for the presented recording.
    pub annotation_error: Option<crate::MobileCaptureAnnotationError>,
    /// Device kind/description staged when the recording started.
    pub device_kind: Option<String>,
    /// Display identity of the captured device.
    pub device: Option<MobileCaptureDeviceIdentityDto>,
    /// Basename of the active capture file, if known.
    pub file_name: Option<String>,
    /// Total notifications recorded for the presented generation.
    pub notification_count: u64,
    /// Most recently changed capture label for the presented generation.
    pub label: Option<MobileCaptureLabelDto>,
    /// Completed capture artifacts ordered newest first and deduplicated by generation.
    pub completed: Vec<MobileCaptureCompletedArtifactDto>,
    /// Whether label annotation actions are currently allowed.
    pub can_annotate: bool,
}

#[derive(Clone, Debug)]
struct PendingStartContext {
    device: Option<MobileCaptureDeviceIdentityDto>,
    description: Option<String>,
    is_user_initiated: bool,
}

#[derive(Clone, Debug)]
struct ActiveRecordingEntry {
    requested_file_path: String,
    started_at_unix_ms: i64,
    device: Option<MobileCaptureDeviceIdentityDto>,
    is_user_initiated: bool,
    progress: Option<MobileCaptureProgressDto>,
}

#[derive(Debug, Default)]
struct CaptureFeatureState {
    recording_status: Option<MobileCaptureRecordingStatusDto>,
    presented_generation: Option<MobileCaptureGenerationDto>,
    progress: Option<MobileCaptureProgressDto>,
    labels: ActiveCaptureLabels,
    device_kind: Option<String>,
    device: Option<MobileCaptureDeviceIdentityDto>,
    file_name: Option<String>,
    notification_count: u64,
    pending_start: Option<PendingStartContext>,
    accepted_starts: BTreeMap<u64, PendingStartContext>,
    recordings: BTreeMap<u64, ActiveRecordingEntry>,
    completed: Vec<MobileCaptureCompletedArtifactDto>,
}

fn latest_generation_in(
    lifecycle: &MobileCaptureLifecycleSnapshotDto,
) -> Option<MobileCaptureGenerationDto> {
    lifecycle.attempt.as_ref().map(|attempt| attempt.generation)
}

fn is_writable_active_generation(
    lifecycle: &MobileCaptureLifecycleSnapshotDto,
    generation: MobileCaptureGenerationDto,
) -> bool {
    lifecycle.active_generation == Some(generation) && !lifecycle.is_finishing
}

fn file_name_from_path(path: &str) -> Option<String> {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return None;
    }
    Path::new(trimmed)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
}

fn current_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| {
            i64::try_from(duration.as_millis()).unwrap_or(i64::MAX)
        })
}

impl CaptureFeatureState {
    fn reset_presentation(&mut self) {
        self.recording_status = None;
        self.progress = None;
        self.labels.reset();
        self.file_name = None;
        self.notification_count = 0;
        self.device_kind = None;
        self.device = None;
    }

    fn effective_status(
        &self,
        lifecycle: &MobileCaptureLifecycleSnapshotDto,
    ) -> Option<MobileCaptureRecordingStatusDto> {
        let latest = latest_generation_in(lifecycle);
        let stage = lifecycle.attempt.as_ref().map(|attempt| attempt.stage);
        // A rejected startup belongs to the setup error, not to the previous artifact.
        if stage == Some(MobileCaptureStageDto::Failed)
            && latest != self.presented_generation
            && let Some(prior_status) = self.recording_status.clone()
        {
            return Some(prior_status);
        }
        match stage {
            Some(MobileCaptureStageDto::Failed | MobileCaptureStageDto::SaveFailed) => {
                Some(MobileCaptureRecordingStatusDto::Failed)
            }
            Some(MobileCaptureStageDto::Saved) => Some(match self.file_name.clone() {
                Some(name) => MobileCaptureRecordingStatusDto::Saved { file_name: name },
                None => MobileCaptureRecordingStatusDto::Stored,
            }),
            Some(
                MobileCaptureStageDto::Starting
                | MobileCaptureStageDto::Recording
                | MobileCaptureStageDto::Saving
                | MobileCaptureStageDto::Finalizing,
            )
            | None => self.recording_status.clone(),
        }
    }

    fn snapshot(
        &self,
        lifecycle: MobileCaptureLifecycleSnapshotDto,
    ) -> MobileCaptureFeatureSnapshotDto {
        let status = self.effective_status(&lifecycle);
        let recording_summary = if status == Some(MobileCaptureRecordingStatusDto::Failed) {
            MobileCaptureSummaryKindDto::SaveFailed
        } else if lifecycle.is_finishing {
            MobileCaptureSummaryKindDto::Saving
        } else if self.notification_count > 0 {
            MobileCaptureSummaryKindDto::Receiving
        } else {
            MobileCaptureSummaryKindDto::Waiting
        };
        let can_annotate = lifecycle.active_generation.is_some() && !lifecycle.is_finishing;
        MobileCaptureFeatureSnapshotDto {
            lifecycle,
            presented_generation: self.presented_generation,
            status,
            recording_summary,
            progress: self.progress.clone(),
            active_labels: self.labels.active().to_vec(),
            annotation_error: self.labels.error(),
            device_kind: self.device_kind.clone(),
            device: self.device.clone(),
            file_name: self.file_name.clone(),
            notification_count: self.notification_count,
            label: self.labels.last_label(),
            completed: self.completed.clone(),
            can_annotate,
        }
    }

    fn update_recording_status(&mut self) {
        let next = MobileCaptureRecordingStatusDto::Recording {
            label: self.labels.last_label(),
            notification_count: self.notification_count,
            file_name: self.file_name.clone(),
        };
        if self.recording_status.as_ref() != Some(&next) {
            self.recording_status = Some(next);
        }
    }

    fn complete(
        &mut self,
        lifecycle: &MobileCaptureLifecycleSnapshotDto,
        generation: MobileCaptureGenerationDto,
        outcome: MobileCaptureArtifactOutcomeDto,
        file_path: Option<&str>,
        submission_source: Option<MobileCaptureSubmissionSourceDto>,
        preserve_requested_file: bool,
    ) -> bool {
        self.accepted_starts.remove(&generation.value);
        let mut changed = false;
        if let Some(recording) = self.recordings.remove(&generation.value)
            && !self
                .completed
                .iter()
                .any(|item| item.generation == generation)
        {
            let resolved_path = file_path.map(str::to_owned).or(if preserve_requested_file {
                Some(recording.requested_file_path)
            } else {
                None
            });
            self.completed.insert(
                0,
                MobileCaptureCompletedArtifactDto {
                    generation,
                    file_path: resolved_path,
                    started_at_unix_ms: recording.started_at_unix_ms,
                    device: recording.device,
                    is_user_initiated: recording.is_user_initiated,
                    progress: recording.progress,
                    outcome,
                    submission_source,
                },
            );
            changed = true;
        }
        if self.presented_generation == Some(generation)
            && latest_generation_in(lifecycle) == Some(generation)
        {
            if outcome == MobileCaptureArtifactOutcomeDto::Failed {
                self.recording_status = Some(MobileCaptureRecordingStatusDto::Failed);
            } else {
                let resolved_name = file_path.and_then(file_name_from_path);
                self.file_name.clone_from(&resolved_name);
                self.recording_status = Some(match resolved_name {
                    Some(name) => MobileCaptureRecordingStatusDto::Saved { file_name: name },
                    None => MobileCaptureRecordingStatusDto::Stored,
                });
            }
            self.labels.clear();
            changed = true;
        }
        changed
    }
}

/// Rust owner for live capture presentation metadata, active label projection,
/// pending/accepted starts, and completed-artifact ordering and deduplication.
#[derive(uniffi::Object)]
pub struct MobileCaptureFeatureOwner {
    session_state: Arc<CutoutSessionStateHandle>,
    state: Mutex<CaptureFeatureState>,
}

impl std::fmt::Debug for MobileCaptureFeatureOwner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MobileCaptureFeatureOwner")
            .finish_non_exhaustive()
    }
}

impl MobileCaptureFeatureOwner {
    fn lock_state(&self) -> MutexGuard<'_, CaptureFeatureState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[uniffi::export]
impl MobileCaptureFeatureOwner {
    /// Creates a live capture feature owner backed by the shared session handle.
    #[uniffi::constructor]
    #[must_use]
    pub fn new(session_state: Arc<CutoutSessionStateHandle>) -> Arc<Self> {
        Arc::new(Self {
            session_state,
            state: Mutex::default(),
        })
    }

    /// Reads an atomic projection combining authoritative session lifecycle and live metadata.
    #[must_use]
    pub fn snapshot(&self) -> MobileCaptureFeatureSnapshotDto {
        let lifecycle = self.session_state.capture_lifecycle_snapshot();
        self.lock_state().snapshot(lifecycle)
    }

    /// Stages metadata for an upcoming start attempt and returns the previous attempt generation.
    #[must_use]
    pub fn stage_pending_start(
        &self,
        device: Option<MobileCaptureDeviceIdentityDto>,
        description: Option<String>,
    ) -> Option<MobileCaptureGenerationDto> {
        let previous = latest_generation_in(&self.session_state.capture_lifecycle_snapshot());
        self.lock_state().pending_start = Some(PendingStartContext {
            device,
            description,
            is_user_initiated: false,
        });
        previous
    }

    /// Commits staged start metadata only when a new generation was admitted by Rust.
    pub fn finish_pending_start(
        &self,
        accepted: bool,
        previous_generation: Option<MobileCaptureGenerationDto>,
    ) {
        let lifecycle = self.session_state.capture_lifecycle_snapshot();
        let mut state = self.lock_state();
        if accepted
            && let Some(mut staged) = state.pending_start.take()
            && let Some(attempt) = lifecycle.attempt
            && Some(attempt.generation) != previous_generation
        {
            staged.is_user_initiated = attempt.origin == MobileCaptureOriginDto::Manual;
            state
                .accepted_starts
                .insert(attempt.generation.value, staged);
        } else {
            state.pending_start = None;
        }
    }

    /// Refreshes the displayed device identity when the platform identifier matches.
    pub fn update_device(&self, device: MobileCaptureDeviceIdentityDto) -> bool {
        let lifecycle = self.session_state.capture_lifecycle_snapshot();
        let mut state = self.lock_state();
        if state
            .device
            .as_ref()
            .is_none_or(|current| current.platform_identifier != device.platform_identifier)
        {
            return false;
        }
        if let Some(active_gen) = lifecycle.active_generation
            && let Some(recording) = state.recordings.get_mut(&active_gen.value)
        {
            recording.device = Some(device.clone());
        }
        state.device = Some(device);
        true
    }

    /// Authorizes a label transition against the active, non-finishing capture generation.
    #[must_use]
    pub fn admit_label_action(
        &self,
        action: MobileCaptureLabelActionDto,
    ) -> Option<MobileCaptureGenerationDto> {
        let lifecycle = self.session_state.capture_lifecycle_snapshot();
        let active_gen = lifecycle.active_generation?;
        if lifecycle.is_finishing {
            return None;
        }
        if self.lock_state().labels.can_apply(action) {
            Some(active_gen)
        } else {
            None
        }
    }

    /// Applies an accepted label change when the generation is still active and writable.
    pub fn record_label_change_succeeded(
        &self,
        generation: MobileCaptureGenerationDto,
        action: MobileCaptureLabelActionDto,
        active_labels: Vec<MobileCaptureLabelDto>,
    ) -> bool {
        let lifecycle = self.session_state.capture_lifecycle_snapshot();
        if !is_writable_active_generation(&lifecycle, generation) {
            return false;
        }
        let mut state = self.lock_state();
        let changed = state.labels.apply_success(action, active_labels);
        let notification_count = state.notification_count;
        let file_name = state.file_name.clone();
        state.recording_status = Some(match action {
            MobileCaptureLabelActionDto::Start { .. } => {
                MobileCaptureRecordingStatusDto::LabelStarted {
                    label: changed,
                    notification_count,
                    file_name,
                }
            }
            MobileCaptureLabelActionDto::Stop { .. } => {
                MobileCaptureRecordingStatusDto::LabelStopped {
                    label: changed,
                    notification_count,
                    file_name,
                }
            }
        });
        true
    }

    /// Records a label error without discarding previously admitted active labels.
    pub fn record_label_change_failed(
        &self,
        generation: MobileCaptureGenerationDto,
        error: crate::MobileCaptureAnnotationError,
    ) -> bool {
        let lifecycle = self.session_state.capture_lifecycle_snapshot();
        if !is_writable_active_generation(&lifecycle, generation) {
            return false;
        }
        self.lock_state().labels.apply_failure(error);
        true
    }

    /// Clears the current annotation error without modifying active labels.
    pub fn dismiss_annotation_error(&self) {
        self.lock_state().labels.dismiss_error();
    }

    /// Clears the projected active labels and annotation error.
    pub fn clear_labels(&self) {
        self.lock_state().labels.clear();
    }

    /// Records writer start for a generation; returns `true` when it becomes the presented capture.
    #[expect(
        clippy::needless_pass_by_value,
        reason = "UniFFI owns String arguments at this boundary"
    )]
    pub fn apply_started(&self, generation: MobileCaptureGenerationDto, file_path: String) -> bool {
        let lifecycle = self.session_state.capture_lifecycle_snapshot();
        let mut state = self.lock_state();
        let staged = state.accepted_starts.remove(&generation.value);
        let is_current = lifecycle.active_generation == Some(generation);
        if !is_current && staged.is_none() {
            return false;
        }
        let resolved_context = if is_current {
            staged.or_else(|| state.pending_start.clone())
        } else {
            staged
        };
        let started_as_manual = if is_current {
            lifecycle
                .attempt
                .as_ref()
                .is_some_and(|attempt| attempt.origin == MobileCaptureOriginDto::Manual)
        } else {
            resolved_context
                .as_ref()
                .is_some_and(|context| context.is_user_initiated)
        };
        let already_completed = state
            .completed
            .iter()
            .any(|item| item.generation == generation);
        if is_current || !already_completed {
            state.recordings.insert(
                generation.value,
                ActiveRecordingEntry {
                    requested_file_path: file_path.clone(),
                    started_at_unix_ms: current_unix_ms(),
                    device: resolved_context
                        .as_ref()
                        .and_then(|context| context.device.clone()),
                    is_user_initiated: started_as_manual,
                    progress: None,
                },
            );
        }
        if !is_current {
            return false;
        }
        state.reset_presentation();
        state.presented_generation = Some(generation);
        state.device = resolved_context
            .as_ref()
            .and_then(|context| context.device.clone());
        state.device_kind = resolved_context.and_then(|context| context.description);
        state.pending_start = None;
        let resolved_name = file_name_from_path(&file_path);
        state.file_name.clone_from(&resolved_name);
        state.recording_status = Some(MobileCaptureRecordingStatusDto::RecordingLocally {
            file_name: resolved_name.unwrap_or_default(),
        });
        true
    }

    /// Increments the notification count when the callback belongs to the active generation.
    pub fn apply_notification_recorded(&self, generation: MobileCaptureGenerationDto) -> bool {
        let lifecycle = self.session_state.capture_lifecycle_snapshot();
        if lifecycle.active_generation != Some(generation) {
            return false;
        }
        let mut state = self.lock_state();
        state.notification_count = state.notification_count.saturating_add(1);
        state.update_recording_status();
        true
    }

    /// Updates writer progress when the callback belongs to the active generation.
    pub fn apply_progress(
        &self,
        generation: MobileCaptureGenerationDto,
        progress: MobileCaptureProgressDto,
    ) -> bool {
        let lifecycle = self.session_state.capture_lifecycle_snapshot();
        if lifecycle.active_generation != Some(generation) {
            return false;
        }
        let mut state = self.lock_state();
        let notification_count = progress.notification_count;
        let current_device = state.device.clone();
        if let Some(recording) = state.recordings.get_mut(&generation.value) {
            recording.progress = Some(progress.clone());
            recording.device = current_device;
        }
        state.progress = Some(progress);
        state.notification_count = notification_count;
        state.update_recording_status();
        true
    }

    /// Records a file-based terminal completion, deduplicating repeated callbacks.
    #[expect(
        clippy::needless_pass_by_value,
        reason = "UniFFI owns String arguments at this boundary"
    )]
    pub fn apply_finished(
        &self,
        generation: MobileCaptureGenerationDto,
        file_path: String,
        artifact_id: Option<String>,
    ) -> bool {
        let lifecycle = self.session_state.capture_lifecycle_snapshot();
        let submission_source =
            artifact_id.map(|id| MobileCaptureSubmissionSourceDto::RecordedArtifact { id });
        self.lock_state().complete(
            &lifecycle,
            generation,
            MobileCaptureArtifactOutcomeDto::Saved,
            Some(&file_path),
            submission_source,
            false,
        )
    }

    /// Records a database-backed terminal completion, preserving integrity and export outcomes.
    pub fn apply_database_finished(
        &self,
        generation: MobileCaptureGenerationDto,
        outcome: MobileCaptureFinishOutcomeDto,
    ) -> bool {
        let MobileCaptureFinishOutcomeDto::DatabaseFinished {
            live_capture_id,
            integrity,
            jsonl_export,
            ..
        } = outcome
        else {
            return false;
        };
        let export_path = match jsonl_export {
            MobileCaptureJsonlExportDto::Available { artifact } => Some(artifact.path),
            MobileCaptureJsonlExportDto::NotAttempted
            | MobileCaptureJsonlExportDto::Failed { .. } => None,
        };
        let artifact_outcome = match integrity {
            MobileCaptureIntegrityDto::Complete => {
                if export_path.is_some() {
                    MobileCaptureArtifactOutcomeDto::Saved
                } else {
                    MobileCaptureArtifactOutcomeDto::StoredWithoutExport
                }
            }
            MobileCaptureIntegrityDto::Incomplete { dropped_messages } => {
                MobileCaptureArtifactOutcomeDto::Incomplete { dropped_messages }
            }
            MobileCaptureIntegrityDto::Unknown => MobileCaptureArtifactOutcomeDto::IntegrityUnknown,
        };
        let lifecycle = self.session_state.capture_lifecycle_snapshot();
        self.lock_state().complete(
            &lifecycle,
            generation,
            artifact_outcome,
            export_path.as_deref(),
            Some(MobileCaptureSubmissionSourceDto::LiveCapture {
                id: live_capture_id,
            }),
            false,
        )
    }

    /// Records a writer failure without inventing a durable submission identity.
    pub fn apply_failed(&self, generation: MobileCaptureGenerationDto) -> bool {
        let lifecycle = self.session_state.capture_lifecycle_snapshot();
        self.lock_state().complete(
            &lifecycle,
            generation,
            MobileCaptureArtifactOutcomeDto::Failed,
            None,
            None,
            true,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lifecycle_snapshot_projects_active_generation_finishing_and_manual_finish_action() {
        let handle = CutoutSessionStateHandle::new();
        let generation = handle
            .begin_capture(MobileCaptureOriginDto::Manual)
            .unwrap();
        let starting = handle.capture_lifecycle_snapshot();
        assert_eq!(starting.active_generation, None);
        assert_eq!(
            starting.finish_availability,
            MobileCaptureFinishAvailabilityDto::Unavailable
        );
        assert!(handle.capture_writer_started(generation));

        let recording = handle.capture_lifecycle_snapshot();
        assert_eq!(recording.active_generation, Some(generation));
        assert!(!recording.is_finishing);
        assert_eq!(
            recording.finish_availability,
            MobileCaptureFinishAvailabilityDto::Stop
        );

        handle.apply_capture_write_outcome(Some(generation), MobileCaptureWriteOutcomeDto::Failed);
        let failed = handle.capture_lifecycle_snapshot();
        assert_eq!(failed.active_generation, Some(generation));
        assert_eq!(
            failed.finish_availability,
            MobileCaptureFinishAvailabilityDto::Retry
        );
    }

    #[test]
    fn writer_failure_does_not_invalidate_a_verified_connection() {
        let handle = CutoutSessionStateHandle::new();
        let generation = handle
            .begin_capture(MobileCaptureOriginDto::Automatic)
            .unwrap();
        assert!(handle.capture_writer_started(generation));

        let snapshot = handle.begin_connection_attempt("A".into(), 10);
        let token = snapshot.token.unwrap();
        handle.connection_link_established(token.clone());
        {
            let mut inner = handle.lock_inner();
            assert!(inner.finish_detection(&token.clone().into(), true));
        }
        let connection_before = handle.connection_attempt_snapshot();

        assert!(handle.capture_writer_failed(generation));

        assert_eq!(handle.connection_attempt_snapshot(), connection_before);
        assert!(handle.verified_connection_attempt_is_current(token));
        assert_eq!(
            handle.capture_lifecycle_snapshot().attempt.unwrap().stage,
            MobileCaptureStageDto::SaveFailed
        );
    }

    #[test]
    fn borrowed_capture_remains_borrowed_after_record_only_transition() {
        let handle = CutoutSessionStateHandle::new();
        let connection = handle.begin_connection_attempt("borrowed".into(), 1);
        let token = connection.token.unwrap();
        let generation = handle
            .begin_consented_capture(
                MobileCaptureOriginDto::Manual,
                MobileCaptureTransportOwnershipDto::Borrowed,
                Some(token.clone()),
            )
            .unwrap();
        assert!(handle.capture_writer_started(generation));
        handle.set_device_connection_intent(crate::DeviceConnectionIntentDto::RecordOnly);
        assert_eq!(
            handle
                .expire_connection_attempt(token.clone(), 20_000)
                .readiness,
            crate::MobileConnectionReadinessDto::RecordOnly
        );
        let finish = handle.begin_capture_finish(generation).unwrap();
        assert_eq!(
            handle.finish_capture_flush(finish, MobileCaptureFlushOutcomeDto::Flushed),
            MobileCaptureTransportReleaseDto::WriterOnly
        );
        assert!(handle.connection_attempt_is_current(token));
    }

    #[test]
    fn capture_owned_manual_attempt_is_admitted_without_verified_protocol_readiness() {
        let handle = CutoutSessionStateHandle::new();
        handle.set_device_connection_intent(crate::DeviceConnectionIntentDto::RecordOnly);
        let connection = handle.begin_connection_attempt("unsupported".into(), 1);
        let token = connection.token.unwrap();
        assert_eq!(
            connection.readiness,
            crate::MobileConnectionReadinessDto::Pending
        );
        let generation = handle
            .begin_consented_capture(
                MobileCaptureOriginDto::Manual,
                MobileCaptureTransportOwnershipDto::CaptureOwned,
                Some(token.clone()),
            )
            .unwrap();
        assert!(handle.capture_writer_started(generation));
        let finish = handle.begin_capture_finish(generation).unwrap();
        assert_eq!(
            handle.finish_capture_flush(finish, MobileCaptureFlushOutcomeDto::Flushed),
            MobileCaptureTransportReleaseDto::ReleaseOwnedTransport {
                connection_attempt: token,
            }
        );
    }

    #[test]
    fn stale_borrowed_observation_is_rejected_without_reserving_generation() {
        let handle = CutoutSessionStateHandle::new();
        let stale = handle
            .begin_connection_attempt("old".into(), 1)
            .token
            .unwrap();
        handle.begin_connection_attempt("current".into(), 2);

        assert!(
            handle
                .begin_consented_capture(
                    MobileCaptureOriginDto::Manual,
                    MobileCaptureTransportOwnershipDto::Borrowed,
                    Some(stale),
                )
                .is_none()
        );
        let fixture = handle
            .begin_consented_capture(
                MobileCaptureOriginDto::Manual,
                MobileCaptureTransportOwnershipDto::Borrowed,
                None,
            )
            .unwrap();
        assert_eq!(fixture.value, 1);
    }

    #[test]
    fn capture_write_outcomes_use_the_rust_owned_writer_lifecycle() {
        let handle = CutoutSessionStateHandle::new();
        let generation = handle
            .begin_capture(MobileCaptureOriginDto::Manual)
            .unwrap();
        assert!(handle.capture_writer_started(generation));

        assert_eq!(
            handle.apply_capture_write_outcome(
                Some(generation),
                MobileCaptureWriteOutcomeDto::Accepted
            ),
            MobileCaptureWriteDecisionDto::Continue
        );
        assert_eq!(
            handle.apply_capture_write_outcome(
                Some(generation),
                MobileCaptureWriteOutcomeDto::Rejected
            ),
            MobileCaptureWriteDecisionDto::Rejected
        );
        assert_eq!(
            handle.apply_capture_write_outcome(
                Some(generation),
                MobileCaptureWriteOutcomeDto::AdmissionLost {
                    dropped_messages: 65
                }
            ),
            MobileCaptureWriteDecisionDto::AdmissionLost
        );
        assert_eq!(
            handle.capture_lifecycle_snapshot().attempt.unwrap().stage,
            MobileCaptureStageDto::Recording
        );
        assert_eq!(
            handle.apply_capture_write_outcome(
                Some(generation),
                MobileCaptureWriteOutcomeDto::Failed
            ),
            MobileCaptureWriteDecisionDto::FailWriter
        );
        assert_eq!(
            handle.capture_lifecycle_snapshot().attempt.unwrap().stage,
            MobileCaptureStageDto::SaveFailed
        );
    }

    #[test]
    fn capture_write_failure_without_its_generation_is_stale() {
        let handle = CutoutSessionStateHandle::new();

        assert_eq!(
            handle.apply_capture_write_outcome(None, MobileCaptureWriteOutcomeDto::Failed),
            MobileCaptureWriteDecisionDto::StaleFailure
        );
        assert!(handle.capture_lifecycle_snapshot().attempt.is_none());
    }

    #[test]
    fn shared_handle_keeps_capture_admission_across_connection_changes() {
        let owner = CutoutSessionStateHandle::new();
        let generation = owner.begin_capture(MobileCaptureOriginDto::Manual).unwrap();
        assert!(owner.capture_writer_started(generation));
        owner.begin_connection_attempt("wheel-a".into(), 0);
        let snapshot = owner.capture_lifecycle_snapshot();
        assert!(!snapshot.can_start);
        assert!(!snapshot.can_pair);
        assert_eq!(snapshot.attempt.unwrap().generation, generation);
        owner.retire_capture_writer(generation);
        owner.complete_capture_writer(
            generation,
            crate::MobileCaptureCompletionDto {
                finish: MobileCaptureFinishOutcomeDto::Failed {
                    message: "writer failed".into(),
                },
                database_publication_succeeded: None,
            },
            MobileCaptureWriteOutcomeDto::Accepted,
        );
        assert!(owner.capture_lifecycle_snapshot().can_start);
    }

    #[test]
    fn camera_media_provenance_requires_the_generation_that_is_current_at_completion() {
        let owner = CutoutSessionStateHandle::new();
        let first = owner.begin_capture(MobileCaptureOriginDto::Manual).unwrap();
        assert!(owner.capture_writer_started(first));

        assert!(
            owner
                .record_camera_media_provenance(camera_media_provenance(first))
                .is_ok()
        );
        assert_eq!(owner.camera_media_provenance().len(), 1);

        assert!(owner.retire_capture_writer(first));
        assert_eq!(
            owner.complete_capture_writer(
                first,
                crate::MobileCaptureCompletionDto {
                    finish: MobileCaptureFinishOutcomeDto::DatabaseFinished {
                        live_capture_id: "capture-a".into(),
                        integrity: MobileCaptureIntegrityDto::Complete,
                        jsonl_export: MobileCaptureJsonlExportDto::NotAttempted,
                        status: MobileCaptureWriterStatusDto::default(),
                    },
                    database_publication_succeeded: None,
                },
                MobileCaptureWriteOutcomeDto::Accepted,
            ),
            crate::MobileCaptureCompletionDecisionDto::PublishDatabase {
                outcome: MobileCaptureFinishOutcomeDto::DatabaseFinished {
                    live_capture_id: "capture-a".into(),
                    integrity: MobileCaptureIntegrityDto::Complete,
                    jsonl_export: MobileCaptureJsonlExportDto::NotAttempted,
                    status: MobileCaptureWriterStatusDto::default(),
                },
                database_publication_failed: false,
            }
        );
        let current = owner.begin_capture(MobileCaptureOriginDto::Manual).unwrap();
        assert!(owner.capture_writer_started(current));

        assert_eq!(
            owner.record_camera_media_provenance(camera_media_provenance(first)),
            Err(crate::MobileCameraMediaProvenanceError::StaleCaptureGeneration)
        );
        assert_eq!(owner.camera_media_provenance().len(), 1);
        assert!(
            owner
                .record_camera_media_provenance(camera_media_provenance(current))
                .is_ok()
        );
        assert_eq!(owner.camera_media_provenance().len(), 2);
    }

    #[test]
    fn feature_owner_rejects_late_label_and_progress_callbacks() {
        let session = CutoutSessionStateHandle::new();
        let owner = MobileCaptureFeatureOwner::new(Arc::clone(&session));
        let first = session
            .begin_capture(MobileCaptureOriginDto::Manual)
            .unwrap();
        assert!(session.capture_writer_started(first));
        assert!(owner.apply_started(first, "/tmp/first.jsonl".into()));

        let action = MobileCaptureLabelActionDto::Start {
            label: MobileCaptureLabelDto::Ride,
        };
        assert_eq!(owner.admit_label_action(action), Some(first));
        assert!(owner.record_label_change_succeeded(
            first,
            action,
            vec![MobileCaptureLabelDto::Ride],
        ));
        assert!(owner.apply_notification_recorded(first));
        assert_eq!(owner.snapshot().notification_count, 1);

        assert!(session.retire_capture_writer(first));
        let second = session
            .begin_capture(MobileCaptureOriginDto::Manual)
            .unwrap();
        assert!(session.capture_writer_started(second));
        assert!(owner.apply_started(second, "/tmp/second.jsonl".into()));

        assert!(!owner.record_label_change_succeeded(
            first,
            action,
            vec![MobileCaptureLabelDto::Ride],
        ));
        assert!(
            !owner.record_label_change_failed(
                first,
                crate::MobileCaptureAnnotationError::WriterFailed,
            )
        );
        assert!(!owner.apply_notification_recorded(first));
        assert!(!owner.apply_progress(
            first,
            MobileCaptureProgressDto {
                elapsed_milliseconds: 1_000,
                notification_count: 99,
                file_size_bytes: 512,
                queued_message_count: 0,
                writer_error: None,
                writer_failed: false,
                dropped_message_count: 0,
            },
        ));

        let snap = owner.snapshot();
        assert_eq!(snap.presented_generation, Some(second));
        assert_eq!(snap.active_labels, []);
        assert_eq!(snap.annotation_error, None);
        assert_eq!(snap.notification_count, 0);
        assert_eq!(snap.file_name.as_deref(), Some("second.jsonl"));
    }

    #[test]
    fn feature_owner_deduplicates_completed_artifacts_and_preserves_order() {
        let session = CutoutSessionStateHandle::new();
        let owner = MobileCaptureFeatureOwner::new(Arc::clone(&session));
        let first_device = MobileCaptureDeviceIdentityDto {
            platform_identifier: "dev-a".into(),
            title: "Wheel A".into(),
            advertised_name: Some("GotWay_A".into()),
        };
        let prev = owner.stage_pending_start(Some(first_device.clone()), Some("first".into()));
        let first = session
            .begin_capture(MobileCaptureOriginDto::Manual)
            .unwrap();
        assert!(session.capture_writer_started(first));
        owner.finish_pending_start(true, prev);
        assert!(owner.apply_started(first, "/tmp/first.jsonl".into()));

        assert!(session.retire_capture_writer(first));
        let second = session
            .begin_capture(MobileCaptureOriginDto::Automatic)
            .unwrap();
        assert!(session.capture_writer_started(second));
        assert!(owner.apply_started(second, "/tmp/second.jsonl".into()));

        assert!(owner.apply_finished(first, "/tmp/first.jsonl".into(), Some("art-1".into())));
        assert!(!owner.apply_finished(first, "/tmp/first.jsonl".into(), Some("art-1".into())));
        assert!(!owner.apply_failed(first));

        let after_first = owner.snapshot();
        assert_eq!(after_first.completed.len(), 1);
        assert_eq!(after_first.completed[0].generation, first);
        assert_eq!(after_first.completed[0].device, Some(first_device));
        assert!(after_first.completed[0].is_user_initiated);
        assert_eq!(
            after_first.completed[0].submission_source,
            Some(MobileCaptureSubmissionSourceDto::RecordedArtifact { id: "art-1".into() })
        );
        assert_eq!(after_first.presented_generation, Some(second));

        assert!(session.retire_capture_writer(second));
        assert!(owner.apply_database_finished(
            second,
            MobileCaptureFinishOutcomeDto::DatabaseFinished {
                live_capture_id: "live-2".into(),
                integrity: MobileCaptureIntegrityDto::Incomplete {
                    dropped_messages: 3,
                },
                jsonl_export: MobileCaptureJsonlExportDto::Failed {
                    message: "disk full".into(),
                },
                status: MobileCaptureWriterStatusDto::default(),
            },
        ));
        let after_second = owner.snapshot();
        assert_eq!(after_second.completed.len(), 2);
        assert_eq!(after_second.completed[0].generation, second);
        assert_eq!(after_second.completed[1].generation, first);
        assert_eq!(
            after_second.completed[0].outcome,
            MobileCaptureArtifactOutcomeDto::Incomplete {
                dropped_messages: 3,
            }
        );
        assert_eq!(after_second.completed[0].file_path, None);
        assert_eq!(
            after_second.completed[0].submission_source,
            Some(MobileCaptureSubmissionSourceDto::LiveCapture {
                id: "live-2".into()
            })
        );
    }

    #[test]
    fn feature_owner_keeps_previous_status_on_rejected_startup_and_updates_matching_device() {
        let session = CutoutSessionStateHandle::new();
        let owner = MobileCaptureFeatureOwner::new(Arc::clone(&session));
        let initial_device = MobileCaptureDeviceIdentityDto {
            platform_identifier: "dev-a".into(),
            title: "Wheel A".into(),
            advertised_name: Some("Old".into()),
        };
        let prev = owner.stage_pending_start(Some(initial_device), None);
        let first = session
            .begin_capture(MobileCaptureOriginDto::Manual)
            .unwrap();
        assert!(session.capture_writer_started(first));
        owner.finish_pending_start(true, prev);
        assert!(owner.apply_started(first, "/tmp/saved.jsonl".into()));

        assert!(!owner.update_device(MobileCaptureDeviceIdentityDto {
            platform_identifier: "dev-b".into(),
            title: "Other".into(),
            advertised_name: None,
        }));
        assert!(owner.update_device(MobileCaptureDeviceIdentityDto {
            platform_identifier: "dev-a".into(),
            title: "Wheel A".into(),
            advertised_name: Some("Refreshed".into()),
        }));
        assert!(session.retire_capture_writer(first));
        assert!(owner.apply_finished(first, "/tmp/saved.jsonl".into(), None));
        assert_eq!(
            owner.snapshot().completed[0]
                .device
                .as_ref()
                .and_then(|d| d.advertised_name.as_deref()),
            Some("Refreshed")
        );

        let failed_prev = owner.stage_pending_start(None, Some("new".into()));
        let second = session
            .begin_capture(MobileCaptureOriginDto::Manual)
            .unwrap();
        assert!(session.capture_writer_start_failed(second));
        owner.finish_pending_start(false, failed_prev);
        assert!(!owner.apply_failed(second));
        let snap = owner.snapshot();
        assert_eq!(
            snap.status,
            Some(MobileCaptureRecordingStatusDto::Saved {
                file_name: "saved.jsonl".into()
            })
        );
        assert_eq!(snap.completed.len(), 1);
    }

    #[test]
    fn feature_owner_summary_and_label_error_survive_progress_and_reset_on_new_start() {
        let session = CutoutSessionStateHandle::new();
        let owner = MobileCaptureFeatureOwner::new(Arc::clone(&session));
        let first = session
            .begin_capture(MobileCaptureOriginDto::Manual)
            .unwrap();
        assert!(session.capture_writer_started(first));
        assert!(owner.apply_started(first, "/tmp/private.jsonl".into()));
        assert_eq!(
            owner.snapshot().recording_summary,
            MobileCaptureSummaryKindDto::Waiting
        );
        assert!(owner.record_label_change_failed(
            first,
            crate::MobileCaptureAnnotationError::AdmissionLost {
                dropped_messages: 4
            },
        ));
        assert!(owner.apply_progress(
            first,
            MobileCaptureProgressDto {
                elapsed_milliseconds: 2_000,
                notification_count: 5,
                file_size_bytes: 1_024,
                queued_message_count: 1,
                writer_error: None,
                writer_failed: false,
                dropped_message_count: 4,
            },
        ));
        let mid = owner.snapshot();
        assert_eq!(
            mid.recording_summary,
            MobileCaptureSummaryKindDto::Receiving
        );
        assert_eq!(
            mid.annotation_error,
            Some(crate::MobileCaptureAnnotationError::AdmissionLost {
                dropped_messages: 4
            })
        );
        assert_eq!(mid.notification_count, 5);
        assert_eq!(
            owner.admit_label_action(MobileCaptureLabelActionDto::Start {
                label: MobileCaptureLabelDto::Ride
            }),
            Some(first)
        );
        assert!(session.begin_capture_finish(first).is_some());
        assert_eq!(
            owner.snapshot().recording_summary,
            MobileCaptureSummaryKindDto::Saving
        );
        assert!(!owner.snapshot().can_annotate);

        assert!(session.retire_capture_writer(first));
        let second = session
            .begin_capture(MobileCaptureOriginDto::Manual)
            .unwrap();
        assert!(session.capture_writer_started(second));
        assert!(owner.apply_started(second, "/tmp/next.jsonl".into()));
        let reset = owner.snapshot();
        assert_eq!(reset.progress, None);
        assert_eq!(reset.annotation_error, None);
        assert_eq!(reset.notification_count, 0);
        assert_eq!(reset.active_labels, []);
        assert_eq!(
            reset.recording_summary,
            MobileCaptureSummaryKindDto::Waiting
        );
    }

    fn camera_media_provenance(
        generation: MobileCaptureGenerationDto,
    ) -> crate::MobileCameraMediaProvenanceInput {
        crate::MobileCameraMediaProvenanceInput {
            capture_generation: generation,
            source: crate::MobileCameraSourceKindDto::Fixture,
            camera_path: "A:\\Novatek\\Movie\\clip.TS".into(),
            size_bytes: 42,
            camera_timecode: 7,
            camera_time: "2025/01/01 00:00:00".into(),
            ride_capture_file_name: format!("ride-{}.pevcap", generation.value),
            captured_at_monotonic_ms: 100,
            captured_at_wall_clock_ms: 200,
            clock_uncertainty: crate::MobileCameraClockUncertaintyDto::Unknown,
        }
    }
}
