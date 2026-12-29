use super::{
    MobileChargingCommunitySyncStatusDto, MobileChargingContentReport, MobileChargingError,
    MobileChargingSyncOutcome, MobileChargingSyncResult, MobileChargingSyncSummaryDto,
};
use cutout_application::charging::sync as application;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use uuid::Uuid;

/// Credential state observed by the native Keychain adapter.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileChargingSyncCredentialState {
    Missing,
    RegistrationStarted,
    Ready,
    Unreadable,
    DeletionPending,
    Deleted,
}

impl From<MobileChargingSyncCredentialState> for application::CredentialState {
    fn from(state: MobileChargingSyncCredentialState) -> Self {
        match state {
            MobileChargingSyncCredentialState::Missing => Self::Missing,
            MobileChargingSyncCredentialState::RegistrationStarted => Self::RegistrationStarted,
            MobileChargingSyncCredentialState::Ready => Self::Ready,
            MobileChargingSyncCredentialState::Unreadable => Self::Unreadable,
            MobileChargingSyncCredentialState::DeletionPending => Self::DeletionPending,
            MobileChargingSyncCredentialState::Deleted => Self::Deleted,
        }
    }
}

/// Native work selected for the observed credential state.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileChargingRegistrationAdmission {
    BeginRegistration,
    RegisterIdentity,
    Synchronize,
    PublicRefresh,
    RequireExplicitRetry,
}

/// Result selected after reconciling a lost registration claim, failed registration attempt,
/// or public-refresh admission against persisted credential state.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileChargingRegistrationResolution {
    UseReadyCredential,
    RegistrationUncertain,
    DeletionPending,
    Deleted,
    PublicRefresh { result: MobileChargingSyncResult },
}

/// Admission and generation ticket returned by the shared charging operation owner.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileChargingCommunityTicket {
    pub generation: u64,
    pub admission: MobileChargingRegistrationAdmission,
}

/// Coalesced community sync run selected by the shared charging operation owner.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileChargingCommunitySyncPlan {
    pub run_now: bool,
    pub generation: u64,
    pub explicit_retry: bool,
}

#[allow(
    clippy::struct_excessive_bools,
    reason = "Independent sync, retry, and deletion lifecycle flags"
)]
struct CommunityOwnerState {
    reports: HashMap<Uuid, Arc<MobileChargingContentReport>>,
    generation: u64,
    sync_generation: u64,
    sync_in_flight: bool,
    sync_queued: bool,
    retry_queued: bool,
    sync_run_state: MobileChargingSyncRunState,
    sync_status: MobileChargingCommunitySyncStatusDto,
    last_updated_unix_ms: Option<u64>,
    deletion_in_progress: bool,
    deletion_pending: bool,
    deleted: bool,
}

impl Default for CommunityOwnerState {
    fn default() -> Self {
        Self {
            reports: HashMap::new(),
            generation: 0,
            sync_generation: 0,
            sync_in_flight: false,
            sync_queued: false,
            retry_queued: false,
            sync_run_state: MobileChargingSyncRunState::default(),
            sync_status: MobileChargingCommunitySyncStatusDto::NotStarted,
            last_updated_unix_ms: None,
            deletion_in_progress: false,
            deletion_pending: false,
            deleted: false,
        }
    }
}

impl CommunityOwnerState {
    fn owns_sync(&self, generation: u64) -> bool {
        self.sync_in_flight
            && self.sync_generation == generation
            && !self.deletion_in_progress
            && !self.deleted
    }

    fn sync_snapshot(&self) -> MobileChargingSyncSnapshotDto {
        MobileChargingSyncSnapshotDto {
            round: self.sync_run_state.round,
            attempt: self.sync_run_state.attempt,
            pending_count: self.sync_run_state.pending_count,
            downloaded: self.sync_run_state.downloaded,
            uploaded: self.sync_run_state.uploaded,
            status: self.sync_status,
            last_updated_unix_ms: self.last_updated_unix_ms,
        }
    }

    fn start_sync(&mut self, explicit_retry: bool) -> MobileChargingCommunitySyncPlan {
        self.sync_generation = self.sync_generation.wrapping_add(1);
        self.sync_in_flight = true;
        self.sync_queued = false;
        self.sync_status = MobileChargingCommunitySyncStatusDto::Syncing;
        self.sync_run_state = MobileChargingSyncRunState {
            pending_count: self.sync_run_state.pending_count,
            ..MobileChargingSyncRunState::default()
        };
        let retry = std::mem::take(&mut self.retry_queued);
        MobileChargingCommunitySyncPlan {
            run_now: true,
            generation: self.sync_generation,
            explicit_retry: explicit_retry || retry,
        }
    }
}

/// Rust owner for cross-platform admission, cancellation and account-deletion ordering.
#[derive(uniffi::Object, Default)]
pub struct MobileChargingCommunityOwner {
    state: Mutex<CommunityOwnerState>,
}

#[uniffi::export]
impl MobileChargingCommunityOwner {
    #[uniffi::constructor]
    #[must_use]
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Starts native credential work only when its credential state is admitted by Rust.
    pub fn admit_credential(
        &self,
        credential: MobileChargingSyncCredentialState,
        explicit_retry: bool,
    ) -> MobileChargingCommunityTicket {
        let state = self.lock();
        let admission = if state.deleted || state.deletion_in_progress || state.deletion_pending {
            MobileChargingRegistrationAdmission::PublicRefresh
        } else {
            mobile_charging_registration_admission(credential, explicit_retry)
        };
        MobileChargingCommunityTicket {
            generation: state.generation,
            admission,
        }
    }

    /// Keep a single immutable submission per spot until its receipt or account removal.
    ///
    /// # Errors
    /// Rejects invalid inputs and attempts during or after deletion.
    pub fn prepare_report(
        &self,
        spot_id: String,
        message: String,
    ) -> Result<Arc<MobileChargingContentReport>, MobileChargingError> {
        let id = Uuid::parse_str(&spot_id).map_err(|_| MobileChargingError::InvalidIdentifier)?;
        let mut state = self.lock();
        if state.deleted || state.deletion_in_progress || state.deletion_pending {
            return Err(MobileChargingError::Unavailable);
        }
        if let Some(existing) = state.reports.get(&id) {
            return Ok(Arc::clone(existing));
        }
        let report = MobileChargingContentReport::new(spot_id, message)?;
        state.reports.insert(id, Arc::clone(&report));
        Ok(report)
    }

    /// An empty string represents an existing report with no optional note.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI owns boundary strings"
    )]
    pub fn pending_report_message(&self, spot_id: String) -> Option<String> {
        let id = Uuid::parse_str(&spot_id).ok()?;
        self.lock()
            .reports
            .get(&id)
            .map(|report| report.policy.message().unwrap_or_default().to_owned())
    }

    /// A late or duplicate receipt must never remove a replacement operation.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI passes object references by Arc"
    )]
    pub fn accept_report_receipt(
        &self,
        generation: u64,
        report: Arc<MobileChargingContentReport>,
    ) -> bool {
        let mut state = self.lock();
        let id = report.policy.spot_id();
        if state.generation != generation
            || state.deletion_in_progress
            || !state
                .reports
                .get(&id)
                .is_some_and(|pending| Arc::ptr_eq(pending, &report))
        {
            return false;
        }
        state.reports.remove(&id);
        true
    }

    /// Returns a coalesced sync request and its generation, or rejects it during deletion.
    pub fn request_sync(&self, explicit_retry: bool) -> MobileChargingCommunitySyncPlan {
        let mut state = self.lock();
        if state.deleted || state.deletion_in_progress {
            return MobileChargingCommunitySyncPlan {
                run_now: false,
                generation: state.sync_generation,
                explicit_retry: false,
            };
        }
        if state.sync_in_flight {
            state.sync_queued = true;
            state.retry_queued |= explicit_retry;
            return MobileChargingCommunitySyncPlan {
                run_now: false,
                generation: state.sync_generation,
                explicit_retry: state.retry_queued,
            };
        }
        state.start_sync(explicit_retry)
    }

    /// Finish this request. A coalesced follow-up gets its own callback identity and retry budget.
    pub fn next_sync(&self, generation: u64) -> Option<MobileChargingCommunitySyncPlan> {
        let mut state = self.lock();
        if !state.owns_sync(generation) {
            return None;
        }
        state.sync_in_flight = false;
        state.sync_queued.then(|| state.start_sync(false))
    }

    /// Cancels active and optionally queued sync work, invalidating older callbacks.
    pub fn cancel_sync(&self, clear_queued: bool) {
        let mut state = self.lock();
        state.sync_generation = state.sync_generation.wrapping_add(1);
        state.sync_in_flight = false;
        if clear_queued {
            state.sync_queued = false;
            state.retry_queued = false;
        }
    }

    /// Returns the current progress, status, and freshness snapshot for the sync owner.
    #[must_use]
    pub fn sync_snapshot(&self) -> MobileChargingSyncSnapshotDto {
        self.lock().sync_snapshot()
    }

    /// Records a persisted cache timestamp while the supplied generation owns sync.
    pub fn record_sync_last_updated(
        &self,
        generation: u64,
        unix_ms: u64,
    ) -> Option<MobileChargingSyncSnapshotDto> {
        let mut state = self.lock();
        if !state.owns_sync(generation) {
            return None;
        }
        state.last_updated_unix_ms = Some(unix_ms);
        Some(state.sync_snapshot())
    }

    /// Records the authoritative status for the active sync generation.
    ///
    /// When `status` is [`MobileChargingCommunitySyncStatusDto::Synced`] and
    /// `synced_at_unix_ms` is supplied, `last_updated_unix_ms` updates in the
    /// same atomic transition. All other statuses preserve the previous timestamp.
    pub fn finish_sync_round(
        &self,
        generation: u64,
        status: MobileChargingCommunitySyncStatusDto,
        synced_at_unix_ms: Option<u64>,
    ) -> Option<MobileChargingSyncSnapshotDto> {
        let mut state = self.lock();
        if !state.owns_sync(generation) {
            return None;
        }
        state.sync_status = status;
        if let (MobileChargingCommunitySyncStatusDto::Synced, Some(timestamp)) =
            (status, synced_at_unix_ms)
        {
            state.last_updated_unix_ms = Some(timestamp);
        }
        Some(state.sync_snapshot())
    }

    /// Applies a summary only while the supplied generation still owns this sync run.
    pub fn observe_sync_summary(
        &self,
        generation: u64,
        summary: MobileChargingSyncSummaryDto,
    ) -> Option<MobileChargingSyncStep> {
        let mut state = self.lock();
        if !state.owns_sync(generation) {
            return None;
        }
        let step = mobile_charging_sync_observe_summary(state.sync_run_state, summary);
        state.sync_run_state = step.state;
        Some(step)
    }

    /// Applies an error only while the supplied generation still owns this sync run.
    pub fn observe_sync_error(
        &self,
        generation: u64,
        error: MobileChargingError,
    ) -> Option<MobileChargingSyncStep> {
        let mut state = self.lock();
        if !state.owns_sync(generation) {
            return None;
        }
        let step = mobile_charging_sync_observe_error(state.sync_run_state, error);
        state.sync_run_state = step.state;
        Some(step)
    }

    /// Maps a sync failure only while the supplied generation still owns this run.
    pub fn sync_result_for_error(
        &self,
        generation: u64,
        error: MobileChargingError,
    ) -> Option<MobileChargingSyncResult> {
        let state = self.lock();
        state.owns_sync(generation).then(|| result_for_error(error))
    }

    /// Reconciles a lost registration claim against persisted credential state while this sync owns the slot.
    pub fn reconcile_lost_registration_claim(
        &self,
        generation: u64,
        persisted: MobileChargingSyncCredentialState,
    ) -> Option<MobileChargingRegistrationResolution> {
        self.lock()
            .owns_sync(generation)
            .then(|| mobile_charging_reconcile_lost_registration_claim(persisted))
    }

    /// Reconciles a failed registration attempt against persisted credential state while this sync owns the slot.
    pub fn reconcile_registration_failure(
        &self,
        generation: u64,
        persisted: MobileChargingSyncCredentialState,
        error: MobileChargingError,
    ) -> Option<MobileChargingRegistrationResolution> {
        self.lock()
            .owns_sync(generation)
            .then(|| mobile_charging_reconcile_registration_failure(persisted, error))
    }

    /// Maps a public-refresh admission to its user-visible status while this sync owns the slot.
    pub fn reconcile_public_refresh(
        &self,
        generation: u64,
        persisted: MobileChargingSyncCredentialState,
    ) -> Option<MobileChargingRegistrationResolution> {
        self.lock()
            .owns_sync(generation)
            .then(|| mobile_charging_reconcile_public_refresh(persisted))
    }

    /// Reports whether work still belongs to the current account lifecycle.
    pub fn is_current(&self, generation: u64) -> bool {
        let state = self.lock();
        state.generation == generation && !state.deletion_in_progress && !state.deleted
    }

    /// Returns the current account lifecycle generation for read-only native work.
    pub fn current_generation(&self) -> u64 {
        self.lock().generation
    }

    /// Reports whether an account-deletion attempt still owns its deletion fence.
    pub fn is_deletion_current(&self, generation: u64) -> bool {
        let state = self.lock();
        state.generation == generation && state.deletion_in_progress
    }

    /// Reports whether a sync run still owns the current sync generation.
    pub fn is_sync_current(&self, generation: u64) -> bool {
        self.lock().owns_sync(generation)
    }

    /// Invalidates previous work and begins the account deletion fence.
    pub fn begin_deletion(&self) -> u64 {
        let mut state = self.lock();
        state.generation = state.generation.wrapping_add(1);
        state.sync_generation = state.sync_generation.wrapping_add(1);
        state.deletion_in_progress = true;
        state.sync_in_flight = false;
        state.sync_queued = false;
        state.retry_queued = false;
        state.sync_run_state = MobileChargingSyncRunState::default();
        state.generation
    }

    /// Records a completed deletion or a retryable deletion fence for the current attempt.
    pub fn finish_deletion(&self, generation: u64, deleted: bool) -> bool {
        let mut state = self.lock();
        if state.generation != generation || !state.deletion_in_progress {
            return false;
        }
        state.deletion_in_progress = false;
        if deleted {
            state.reports.clear();
            state.sync_run_state = MobileChargingSyncRunState::default();
            state.sync_status = MobileChargingCommunitySyncStatusDto::Deleted;
        } else {
            state.sync_status = MobileChargingCommunitySyncStatusDto::DeletionPending;
        }
        state.deleted = deleted;
        state.deletion_pending = !deleted;
        true
    }

    /// Reopens sync after a deletion failed before the durable deletion fence was written.
    pub fn abort_deletion(&self, generation: u64) -> bool {
        let mut state = self.lock();
        if state.generation != generation || !state.deletion_in_progress {
            return false;
        }
        state.generation = state.generation.wrapping_add(1);
        state.sync_generation = state.sync_generation.wrapping_add(1);
        state.deletion_in_progress = false;
        state.deletion_pending = false;
        true
    }
}

impl std::fmt::Debug for MobileChargingCommunityOwner {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("MobileChargingCommunityOwner")
            .finish_non_exhaustive()
    }
}

impl MobileChargingCommunityOwner {
    fn lock(&self) -> std::sync::MutexGuard<'_, CommunityOwnerState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl From<application::RegistrationAdmission> for MobileChargingRegistrationAdmission {
    fn from(admission: application::RegistrationAdmission) -> Self {
        match admission {
            application::RegistrationAdmission::BeginRegistration => Self::BeginRegistration,
            application::RegistrationAdmission::RegisterIdentity => Self::RegisterIdentity,
            application::RegistrationAdmission::Synchronize => Self::Synchronize,
            application::RegistrationAdmission::PublicRefresh => Self::PublicRefresh,
            application::RegistrationAdmission::RequireExplicitRetry => Self::RequireExplicitRetry,
        }
    }
}

/// Action a native adapter executes for one typed sync decision.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileChargingSyncAction {
    NextRound,
    Retry { after_seconds: u32 },
    Finished { result: MobileChargingSyncResult },
}

impl From<application::SyncAction> for MobileChargingSyncAction {
    fn from(action: application::SyncAction) -> Self {
        match action {
            application::SyncAction::NextRound => Self::NextRound,
            application::SyncAction::Retry { after_seconds } => Self::Retry { after_seconds },
            application::SyncAction::Finished { result } => Self::Finished {
                result: result.into(),
            },
        }
    }
}

/// Progress retained across the bounded run, including request retries.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, uniffi::Record)]
pub struct MobileChargingSyncRunState {
    pub round: u32,
    pub attempt: u32,
    pub pending_count: u32,
    pub downloaded: u32,
    pub uploaded: u32,
}

/// Complete sync progress, status, and cache freshness snapshot owned by [`MobileChargingCommunityOwner`].
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileChargingSyncSnapshotDto {
    pub round: u32,
    pub attempt: u32,
    pub pending_count: u32,
    pub downloaded: u32,
    pub uploaded: u32,
    pub status: MobileChargingCommunitySyncStatusDto,
    pub last_updated_unix_ms: Option<u64>,
}

impl Default for MobileChargingSyncSnapshotDto {
    fn default() -> Self {
        Self {
            round: 0,
            attempt: 0,
            pending_count: 0,
            downloaded: 0,
            uploaded: 0,
            status: MobileChargingCommunitySyncStatusDto::NotStarted,
            last_updated_unix_ms: None,
        }
    }
}

impl From<MobileChargingSyncRunState> for application::SyncRunState {
    fn from(state: MobileChargingSyncRunState) -> Self {
        Self {
            round: state.round,
            attempt: state.attempt,
            pending_count: state.pending_count,
            downloaded: state.downloaded,
            uploaded: state.uploaded,
        }
    }
}

impl From<application::SyncRunState> for MobileChargingSyncRunState {
    fn from(state: application::SyncRunState) -> Self {
        Self {
            round: state.round,
            attempt: state.attempt,
            pending_count: state.pending_count,
            downloaded: state.downloaded,
            uploaded: state.uploaded,
        }
    }
}

/// One policy result and the complete progress snapshot to publish.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileChargingSyncStep {
    pub state: MobileChargingSyncRunState,
    pub action: MobileChargingSyncAction,
}

impl From<application::SyncStep> for MobileChargingSyncStep {
    fn from(step: application::SyncStep) -> Self {
        Self {
            state: step.state.into(),
            action: step.action.into(),
        }
    }
}

impl From<MobileChargingSyncResult> for application::SyncResult {
    fn from(result: MobileChargingSyncResult) -> Self {
        match result {
            MobileChargingSyncResult::Synced => Self::Synced,
            MobileChargingSyncResult::Pending => Self::Pending,
            MobileChargingSyncResult::Conflict => Self::Conflict,
            MobileChargingSyncResult::Rejected => Self::Rejected,
            MobileChargingSyncResult::AuthenticationRequired => Self::AuthenticationRequired,
            MobileChargingSyncResult::Throttled => Self::Throttled,
            MobileChargingSyncResult::Offline => Self::Offline,
            MobileChargingSyncResult::StorageUnavailable => Self::StorageUnavailable,
        }
    }
}

impl From<application::SyncResult> for MobileChargingSyncResult {
    fn from(result: application::SyncResult) -> Self {
        match result {
            application::SyncResult::Synced => Self::Synced,
            application::SyncResult::Pending => Self::Pending,
            application::SyncResult::Conflict => Self::Conflict,
            application::SyncResult::Rejected => Self::Rejected,
            application::SyncResult::AuthenticationRequired => Self::AuthenticationRequired,
            application::SyncResult::Throttled => Self::Throttled,
            application::SyncResult::Offline => Self::Offline,
            application::SyncResult::StorageUnavailable => Self::StorageUnavailable,
        }
    }
}

impl From<MobileChargingSyncOutcome> for application::SyncOutcome {
    fn from(outcome: MobileChargingSyncOutcome) -> Self {
        match outcome {
            MobileChargingSyncOutcome::MoreWork => Self::MoreWork,
            MobileChargingSyncOutcome::Finished { result } => Self::Finished {
                result: result.into(),
            },
        }
    }
}

impl From<MobileChargingSyncSummaryDto> for application::SyncSummary {
    fn from(summary: MobileChargingSyncSummaryDto) -> Self {
        Self {
            pending_count: summary.pending_count,
            downloaded: summary.downloaded,
            uploaded: summary.uploaded,
            outcome: summary.outcome.into(),
        }
    }
}

impl From<MobileChargingError> for application::SyncError {
    fn from(error: MobileChargingError) -> Self {
        match error {
            MobileChargingError::Unauthorized => Self::Unauthorized,
            MobileChargingError::Conflict => Self::Conflict,
            MobileChargingError::Rejected => Self::Rejected,
            MobileChargingError::Throttled => Self::Throttled,
            MobileChargingError::Network => Self::Network,
            MobileChargingError::Unavailable => Self::Unavailable,
            MobileChargingError::InvalidPin
            | MobileChargingError::AccessNoteBlank
            | MobileChargingError::AccessNoteTooLong
            | MobileChargingError::AccessNoteControlCharacter
            | MobileChargingError::InvalidMetadata
            | MobileChargingError::InvalidIdentifier
            | MobileChargingError::InvalidLimit
            | MobileChargingError::NotOwned
            | MobileChargingError::NotFound
            | MobileChargingError::OutboxFull
            | MobileChargingError::StorageFailure => Self::StorageFailure,
        }
    }
}

/// Selects whether native code may register, sync, or refresh public data.
#[uniffi::export]
#[must_use]
pub fn mobile_charging_registration_admission(
    state: MobileChargingSyncCredentialState,
    explicit_retry: bool,
) -> MobileChargingRegistrationAdmission {
    application::registration_admission(state.into(), explicit_retry).into()
}

/// Reconciles a lost registration claim against the latest persisted credential state.
#[uniffi::export]
#[must_use]
pub fn mobile_charging_reconcile_lost_registration_claim(
    persisted: MobileChargingSyncCredentialState,
) -> MobileChargingRegistrationResolution {
    match persisted {
        MobileChargingSyncCredentialState::Ready => {
            MobileChargingRegistrationResolution::UseReadyCredential
        }
        MobileChargingSyncCredentialState::RegistrationStarted
        | MobileChargingSyncCredentialState::Missing => {
            MobileChargingRegistrationResolution::RegistrationUncertain
        }
        MobileChargingSyncCredentialState::DeletionPending => {
            MobileChargingRegistrationResolution::DeletionPending
        }
        MobileChargingSyncCredentialState::Deleted => MobileChargingRegistrationResolution::Deleted,
        MobileChargingSyncCredentialState::Unreadable => {
            MobileChargingRegistrationResolution::PublicRefresh {
                result: MobileChargingSyncResult::StorageUnavailable,
            }
        }
    }
}

/// Reconciles a failed registration attempt against the latest persisted credential state.
#[uniffi::export]
#[must_use]
pub fn mobile_charging_reconcile_registration_failure(
    persisted: MobileChargingSyncCredentialState,
    error: MobileChargingError,
) -> MobileChargingRegistrationResolution {
    match persisted {
        MobileChargingSyncCredentialState::RegistrationStarted => {
            MobileChargingRegistrationResolution::RegistrationUncertain
        }
        MobileChargingSyncCredentialState::DeletionPending => {
            MobileChargingRegistrationResolution::DeletionPending
        }
        MobileChargingSyncCredentialState::Deleted => MobileChargingRegistrationResolution::Deleted,
        MobileChargingSyncCredentialState::Unreadable => {
            MobileChargingRegistrationResolution::PublicRefresh {
                result: MobileChargingSyncResult::StorageUnavailable,
            }
        }
        MobileChargingSyncCredentialState::Missing | MobileChargingSyncCredentialState::Ready => {
            MobileChargingRegistrationResolution::PublicRefresh {
                result: result_for_error(error),
            }
        }
    }
}

/// Maps a public-refresh admission to its terminal sync status.
#[uniffi::export]
#[must_use]
pub fn mobile_charging_reconcile_public_refresh(
    persisted: MobileChargingSyncCredentialState,
) -> MobileChargingRegistrationResolution {
    match persisted {
        MobileChargingSyncCredentialState::Deleted => MobileChargingRegistrationResolution::Deleted,
        MobileChargingSyncCredentialState::DeletionPending => {
            MobileChargingRegistrationResolution::DeletionPending
        }
        MobileChargingSyncCredentialState::Missing
        | MobileChargingSyncCredentialState::RegistrationStarted
        | MobileChargingSyncCredentialState::Ready
        | MobileChargingSyncCredentialState::Unreadable => {
            MobileChargingRegistrationResolution::PublicRefresh {
                result: MobileChargingSyncResult::StorageUnavailable,
            }
        }
    }
}

/// Adds one Rust sync result and selects the next run action.
#[uniffi::export]
#[must_use]
pub fn mobile_charging_sync_observe_summary(
    state: MobileChargingSyncRunState,
    summary: MobileChargingSyncSummaryDto,
) -> MobileChargingSyncStep {
    application::observe_summary(state.into(), summary.into()).into()
}

/// Selects a bounded retry or terminal result while retaining progress.
#[uniffi::export]
#[must_use]
pub fn mobile_charging_sync_observe_error(
    state: MobileChargingSyncRunState,
    error: MobileChargingError,
) -> MobileChargingSyncStep {
    application::observe_error(state.into(), error.into()).into()
}

/// Maps a protocol error to its stable sync result.
#[uniffi::export]
#[must_use]
pub fn mobile_charging_sync_result(error: MobileChargingError) -> MobileChargingSyncResult {
    result_for_error(error)
}

pub(super) fn result_for_error(error: MobileChargingError) -> MobileChargingSyncResult {
    application::result_for_error(error.into()).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_preserve_retry_identity_and_ignore_late_receipts() {
        let owner = MobileChargingCommunityOwner::new();
        let generation = owner.current_generation();
        let spot = Uuid::new_v4().to_string();
        let original = owner.prepare_report(spot.clone(), "first".into()).unwrap();
        let retry = owner
            .prepare_report(spot.to_uppercase(), "changed".into())
            .unwrap();
        assert_eq!(original.operation_id(), retry.operation_id());
        assert_eq!(
            owner.pending_report_message(spot.clone()).as_deref(),
            Some("first")
        );
        assert!(owner.accept_report_receipt(generation, retry));
        let new = owner.prepare_report(spot.clone(), String::new()).unwrap();
        assert!(!owner.accept_report_receipt(generation, original));
        assert_eq!(
            owner.pending_report_message(spot.clone()).as_deref(),
            Some("")
        );
        let deletion = owner.begin_deletion();
        assert!(!owner.accept_report_receipt(generation, new));
        assert!(owner.finish_deletion(deletion, true));
        assert_eq!(owner.pending_report_message(spot.clone()), None);
        assert!(owner.prepare_report(spot, String::new()).is_err());
    }

    #[test]
    fn community_owner_invalidates_credential_and_sync_work_when_deletion_starts() {
        let owner = MobileChargingCommunityOwner::new();
        let credential = owner.admit_credential(MobileChargingSyncCredentialState::Ready, false);
        assert_eq!(
            credential.admission,
            MobileChargingRegistrationAdmission::Synchronize
        );
        assert!(owner.is_current(credential.generation));

        let sync = owner.request_sync(false);
        assert!(sync.run_now);
        assert!(owner.is_current(credential.generation));
        assert!(owner.is_sync_current(sync.generation));
        let deletion_generation = owner.begin_deletion();
        assert!(!owner.is_current(credential.generation));
        assert!(!owner.is_sync_current(sync.generation));
        assert!(!owner.request_sync(true).run_now);
        assert_eq!(
            owner
                .admit_credential(MobileChargingSyncCredentialState::Ready, true)
                .admission,
            MobileChargingRegistrationAdmission::PublicRefresh
        );

        assert!(owner.finish_deletion(deletion_generation, false));
        assert_eq!(
            owner
                .admit_credential(MobileChargingSyncCredentialState::DeletionPending, false)
                .admission,
            MobileChargingRegistrationAdmission::PublicRefresh
        );
        assert!(!owner.finish_deletion(deletion_generation, true));
    }

    #[test]
    fn community_owner_aborts_unmarked_deletion_and_keeps_retry_coalescing_in_rust() {
        let owner = MobileChargingCommunityOwner::new();
        let first = owner.request_sync(false);
        let queued = owner.request_sync(true);
        assert!(first.run_now);
        assert!(!queued.run_now);
        assert!(queued.explicit_retry);
        owner
            .observe_sync_error(first.generation, MobileChargingError::Network)
            .unwrap();
        let next = owner.next_sync(first.generation).expect("queued retry");
        assert!(next.explicit_retry && next.run_now);
        assert_ne!(next.generation, first.generation);
        assert_eq!(
            owner.sync_snapshot(),
            MobileChargingSyncSnapshotDto {
                status: MobileChargingCommunitySyncStatusDto::Syncing,
                ..MobileChargingSyncSnapshotDto::default()
            }
        );
        assert_eq!(owner.next_sync(first.generation), None);
        assert!(
            owner
                .observe_sync_error(first.generation, MobileChargingError::Network)
                .is_none()
        );
        assert!(owner.is_sync_current(next.generation));
        assert_eq!(owner.next_sync(next.generation), None);
        assert!(!owner.is_sync_current(next.generation));
        assert!(
            owner
                .observe_sync_error(next.generation, MobileChargingError::Network)
                .is_none()
        );

        let ticket = owner.admit_credential(MobileChargingSyncCredentialState::Ready, false);
        let deletion_generation = owner.begin_deletion();
        assert!(owner.abort_deletion(deletion_generation));
        assert!(!owner.is_current(ticket.generation));
        let resumed = owner.request_sync(false);
        assert!(resumed.run_now);
        assert!(!owner.finish_deletion(deletion_generation, true));
    }

    #[test]
    fn community_owner_tombstone_never_admits_registration_or_sync() {
        let owner = MobileChargingCommunityOwner::new();
        let generation = owner.begin_deletion();
        assert!(owner.finish_deletion(generation, true));
        assert!(!owner.request_sync(false).run_now);
        assert_eq!(
            owner
                .admit_credential(MobileChargingSyncCredentialState::Missing, true)
                .admission,
            MobileChargingRegistrationAdmission::PublicRefresh
        );
    }

    #[test]
    fn community_owner_sync_snapshots_own_counters_and_retry_decisions() {
        let owner = MobileChargingCommunityOwner::new();
        let plan = owner.request_sync(false);
        let observed = owner
            .observe_sync_summary(
                plan.generation,
                MobileChargingSyncSummaryDto {
                    pending_count: 4,
                    downloaded: 2,
                    uploaded: 3,
                    outcome: MobileChargingSyncOutcome::MoreWork,
                },
            )
            .unwrap();
        assert_eq!(observed.action, MobileChargingSyncAction::NextRound);
        assert_eq!(
            owner.sync_snapshot(),
            MobileChargingSyncSnapshotDto {
                round: observed.state.round,
                attempt: observed.state.attempt,
                pending_count: observed.state.pending_count,
                downloaded: observed.state.downloaded,
                uploaded: observed.state.uploaded,
                status: MobileChargingCommunitySyncStatusDto::Syncing,
                last_updated_unix_ms: None,
            }
        );

        let retry = owner
            .observe_sync_error(plan.generation, MobileChargingError::Network)
            .unwrap();
        assert_eq!(
            retry.action,
            MobileChargingSyncAction::Retry { after_seconds: 1 }
        );
        assert_eq!(
            owner.sync_snapshot(),
            MobileChargingSyncSnapshotDto {
                round: retry.state.round,
                attempt: retry.state.attempt,
                pending_count: retry.state.pending_count,
                downloaded: retry.state.downloaded,
                uploaded: retry.state.uploaded,
                status: MobileChargingCommunitySyncStatusDto::Syncing,
                last_updated_unix_ms: None,
            }
        );
        assert_eq!(retry.state.pending_count, 4);
        assert_eq!(retry.state.downloaded, 2);
        assert_eq!(retry.state.uploaded, 3);
        assert_eq!(
            owner.sync_result_for_error(plan.generation, MobileChargingError::Network),
            Some(MobileChargingSyncResult::Offline)
        );
    }

    #[test]
    fn community_owner_ignores_late_sync_callbacks_after_cancel_or_deletion() {
        let owner = MobileChargingCommunityOwner::new();
        let cancelled = owner.request_sync(false);
        let accepted = owner
            .observe_sync_summary(
                cancelled.generation,
                MobileChargingSyncSummaryDto {
                    pending_count: 7,
                    downloaded: 1,
                    uploaded: 0,
                    outcome: MobileChargingSyncOutcome::MoreWork,
                },
            )
            .unwrap();
        owner.cancel_sync(true);
        assert!(
            owner
                .observe_sync_summary(
                    cancelled.generation,
                    MobileChargingSyncSummaryDto {
                        pending_count: 99,
                        downloaded: 99,
                        uploaded: 99,
                        outcome: MobileChargingSyncOutcome::Finished {
                            result: MobileChargingSyncResult::Synced,
                        },
                    },
                )
                .is_none()
        );
        assert_eq!(
            owner.sync_snapshot(),
            MobileChargingSyncSnapshotDto {
                round: accepted.state.round,
                attempt: accepted.state.attempt,
                pending_count: accepted.state.pending_count,
                downloaded: accepted.state.downloaded,
                uploaded: accepted.state.uploaded,
                status: MobileChargingCommunitySyncStatusDto::Syncing,
                last_updated_unix_ms: None,
            }
        );

        let active = owner.request_sync(false);
        assert_eq!(
            owner.sync_snapshot().pending_count,
            accepted.state.pending_count
        );
        let deletion = owner.begin_deletion();
        assert!(
            owner
                .observe_sync_error(active.generation, MobileChargingError::Network)
                .is_none()
        );
        assert_eq!(
            owner.sync_snapshot(),
            MobileChargingSyncSnapshotDto {
                status: MobileChargingCommunitySyncStatusDto::Syncing,
                ..MobileChargingSyncSnapshotDto::default()
            }
        );
        assert!(owner.finish_deletion(deletion, true));
        assert_eq!(
            owner.sync_snapshot(),
            MobileChargingSyncSnapshotDto {
                status: MobileChargingCommunitySyncStatusDto::Deleted,
                ..MobileChargingSyncSnapshotDto::default()
            }
        );
        assert!(
            owner
                .sync_result_for_error(active.generation, MobileChargingError::Network)
                .is_none()
        );
    }

    #[test]
    fn registration_export_preserves_admission_for_each_credential_state() {
        let cases = [
            (
                MobileChargingSyncCredentialState::Missing,
                false,
                MobileChargingRegistrationAdmission::BeginRegistration,
            ),
            (
                MobileChargingSyncCredentialState::RegistrationStarted,
                false,
                MobileChargingRegistrationAdmission::RequireExplicitRetry,
            ),
            (
                MobileChargingSyncCredentialState::RegistrationStarted,
                true,
                MobileChargingRegistrationAdmission::RegisterIdentity,
            ),
            (
                MobileChargingSyncCredentialState::Ready,
                true,
                MobileChargingRegistrationAdmission::Synchronize,
            ),
            (
                MobileChargingSyncCredentialState::Unreadable,
                false,
                MobileChargingRegistrationAdmission::PublicRefresh,
            ),
            (
                MobileChargingSyncCredentialState::DeletionPending,
                true,
                MobileChargingRegistrationAdmission::PublicRefresh,
            ),
            (
                MobileChargingSyncCredentialState::Deleted,
                true,
                MobileChargingRegistrationAdmission::PublicRefresh,
            ),
        ];

        for (state, explicit_retry, expected) in cases {
            assert_eq!(
                mobile_charging_registration_admission(state, explicit_retry),
                expected
            );
        }
    }

    #[test]
    fn all_mobile_errors_keep_their_existing_sync_result_mapping() {
        let cases = [
            (
                MobileChargingError::Unauthorized,
                MobileChargingSyncResult::AuthenticationRequired,
            ),
            (
                MobileChargingError::Conflict,
                MobileChargingSyncResult::Conflict,
            ),
            (
                MobileChargingError::Rejected,
                MobileChargingSyncResult::Rejected,
            ),
            (
                MobileChargingError::Throttled,
                MobileChargingSyncResult::Throttled,
            ),
            (
                MobileChargingError::Network,
                MobileChargingSyncResult::Offline,
            ),
            (
                MobileChargingError::Unavailable,
                MobileChargingSyncResult::Offline,
            ),
            (
                MobileChargingError::InvalidPin,
                MobileChargingSyncResult::StorageUnavailable,
            ),
            (
                MobileChargingError::AccessNoteBlank,
                MobileChargingSyncResult::StorageUnavailable,
            ),
            (
                MobileChargingError::AccessNoteTooLong,
                MobileChargingSyncResult::StorageUnavailable,
            ),
            (
                MobileChargingError::AccessNoteControlCharacter,
                MobileChargingSyncResult::StorageUnavailable,
            ),
            (
                MobileChargingError::InvalidMetadata,
                MobileChargingSyncResult::StorageUnavailable,
            ),
            (
                MobileChargingError::InvalidIdentifier,
                MobileChargingSyncResult::StorageUnavailable,
            ),
            (
                MobileChargingError::InvalidLimit,
                MobileChargingSyncResult::StorageUnavailable,
            ),
            (
                MobileChargingError::NotOwned,
                MobileChargingSyncResult::StorageUnavailable,
            ),
            (
                MobileChargingError::NotFound,
                MobileChargingSyncResult::StorageUnavailable,
            ),
            (
                MobileChargingError::OutboxFull,
                MobileChargingSyncResult::StorageUnavailable,
            ),
            (
                MobileChargingError::StorageFailure,
                MobileChargingSyncResult::StorageUnavailable,
            ),
        ];

        for (error, expected) in cases {
            assert_eq!(mobile_charging_sync_result(error), expected, "{error:?}");
        }
    }

    #[test]
    fn summary_export_preserves_progress_and_action() {
        let step = mobile_charging_sync_observe_summary(
            MobileChargingSyncRunState {
                round: 1,
                attempt: 1,
                pending_count: 8,
                downloaded: 4,
                uploaded: 3,
            },
            MobileChargingSyncSummaryDto {
                pending_count: 2,
                downloaded: 2,
                uploaded: 5,
                outcome: MobileChargingSyncOutcome::MoreWork,
            },
        );

        assert_eq!(step.state.round, 2);
        assert_eq!(step.state.attempt, 0);
        assert_eq!(step.state.pending_count, 2);
        assert_eq!(step.state.downloaded, 6);
        assert_eq!(step.state.uploaded, 8);
        assert_eq!(step.action, MobileChargingSyncAction::NextRound);
    }

    #[test]
    fn network_error_export_preserves_bounded_retry_and_existing_native_shape() {
        let step = mobile_charging_sync_observe_error(
            MobileChargingSyncRunState {
                attempt: 1,
                pending_count: 3,
                downloaded: 4,
                uploaded: 5,
                ..Default::default()
            },
            MobileChargingError::Network,
        );

        assert_eq!(
            step.action,
            MobileChargingSyncAction::Retry { after_seconds: 2 }
        );
        assert_eq!(step.state.attempt, 2);
        assert_eq!(step.state.pending_count, 3);
        assert_eq!(step.state.downloaded, 4);
        assert_eq!(step.state.uploaded, 5);
    }

    #[test]
    fn overlapping_sync_callers_coalesce_and_preserve_next_sync_and_explicit_retry() {
        let owner = MobileChargingCommunityOwner::new();
        let first = owner.request_sync(false);
        assert!(first.run_now);
        assert!(!first.explicit_retry);

        let overlap_one = owner.request_sync(false);
        assert!(!overlap_one.run_now);
        assert_eq!(overlap_one.generation, first.generation);
        assert!(!overlap_one.explicit_retry);

        let overlap_retry = owner.request_sync(true);
        assert!(!overlap_retry.run_now);
        assert_eq!(overlap_retry.generation, first.generation);
        assert!(overlap_retry.explicit_retry);

        let overlap_after_retry = owner.request_sync(false);
        assert!(!overlap_after_retry.run_now);
        assert!(overlap_after_retry.explicit_retry);

        let observed = owner
            .observe_sync_summary(
                first.generation,
                MobileChargingSyncSummaryDto {
                    pending_count: 5,
                    downloaded: 2,
                    uploaded: 1,
                    outcome: MobileChargingSyncOutcome::Finished {
                        result: MobileChargingSyncResult::Pending,
                    },
                },
            )
            .expect("first sync owns summary");
        assert_eq!(observed.state.pending_count, 5);

        let follow_up = owner.next_sync(first.generation).expect("queued follow-up");
        assert!(follow_up.run_now);
        assert!(follow_up.explicit_retry);
        assert_ne!(follow_up.generation, first.generation);
        assert_eq!(
            owner.sync_snapshot(),
            MobileChargingSyncSnapshotDto {
                pending_count: 5,
                status: MobileChargingCommunitySyncStatusDto::Syncing,
                ..MobileChargingSyncSnapshotDto::default()
            }
        );
        assert_eq!(owner.next_sync(first.generation), None);
        assert_eq!(owner.next_sync(follow_up.generation), None);
        assert!(!owner.is_sync_current(follow_up.generation));
    }

    #[test]
    fn cancel_sync_controls_whether_queued_retry_survives_next_request() {
        let owner = MobileChargingCommunityOwner::new();
        let first = owner.request_sync(false);
        let queued = owner.request_sync(true);
        assert!(!queued.run_now);
        assert!(queued.explicit_retry);

        owner.cancel_sync(false);
        assert!(!owner.is_sync_current(first.generation));
        let resumed = owner.request_sync(false);
        assert!(resumed.run_now);
        assert!(resumed.explicit_retry);
        assert_ne!(resumed.generation, first.generation);

        let queued_again = owner.request_sync(true);
        assert!(!queued_again.run_now);
        owner.cancel_sync(true);
        let fresh = owner.request_sync(false);
        assert!(fresh.run_now);
        assert!(!fresh.explicit_retry);
    }

    #[test]
    fn registration_reconciliation_handles_every_persisted_state() {
        let lost_claim_cases = [
            (
                MobileChargingSyncCredentialState::Ready,
                MobileChargingRegistrationResolution::UseReadyCredential,
            ),
            (
                MobileChargingSyncCredentialState::RegistrationStarted,
                MobileChargingRegistrationResolution::RegistrationUncertain,
            ),
            (
                MobileChargingSyncCredentialState::Missing,
                MobileChargingRegistrationResolution::RegistrationUncertain,
            ),
            (
                MobileChargingSyncCredentialState::DeletionPending,
                MobileChargingRegistrationResolution::DeletionPending,
            ),
            (
                MobileChargingSyncCredentialState::Deleted,
                MobileChargingRegistrationResolution::Deleted,
            ),
            (
                MobileChargingSyncCredentialState::Unreadable,
                MobileChargingRegistrationResolution::PublicRefresh {
                    result: MobileChargingSyncResult::StorageUnavailable,
                },
            ),
        ];
        for (persisted, expected) in lost_claim_cases {
            assert_eq!(
                mobile_charging_reconcile_lost_registration_claim(persisted),
                expected,
                "{persisted:?}"
            );
        }
        assert_registration_failure_and_public_refresh_reconciliation();
    }

    fn assert_registration_failure_and_public_refresh_reconciliation() {
        let failure_cases = [
            (
                MobileChargingSyncCredentialState::RegistrationStarted,
                MobileChargingError::Network,
                MobileChargingRegistrationResolution::RegistrationUncertain,
            ),
            (
                MobileChargingSyncCredentialState::RegistrationStarted,
                MobileChargingError::StorageFailure,
                MobileChargingRegistrationResolution::RegistrationUncertain,
            ),
            (
                MobileChargingSyncCredentialState::DeletionPending,
                MobileChargingError::Network,
                MobileChargingRegistrationResolution::DeletionPending,
            ),
            (
                MobileChargingSyncCredentialState::Deleted,
                MobileChargingError::Unauthorized,
                MobileChargingRegistrationResolution::Deleted,
            ),
            (
                MobileChargingSyncCredentialState::Unreadable,
                MobileChargingError::Network,
                MobileChargingRegistrationResolution::PublicRefresh {
                    result: MobileChargingSyncResult::StorageUnavailable,
                },
            ),
            (
                MobileChargingSyncCredentialState::Missing,
                MobileChargingError::Network,
                MobileChargingRegistrationResolution::PublicRefresh {
                    result: MobileChargingSyncResult::Offline,
                },
            ),
            (
                MobileChargingSyncCredentialState::Ready,
                MobileChargingError::StorageFailure,
                MobileChargingRegistrationResolution::PublicRefresh {
                    result: MobileChargingSyncResult::StorageUnavailable,
                },
            ),
        ];
        for (persisted, error, expected) in failure_cases {
            assert_eq!(
                mobile_charging_reconcile_registration_failure(persisted, error),
                expected,
                "{persisted:?} / {error:?}"
            );
        }
        assert_eq!(
            mobile_charging_reconcile_public_refresh(MobileChargingSyncCredentialState::Deleted),
            MobileChargingRegistrationResolution::Deleted
        );
        assert_eq!(
            mobile_charging_reconcile_public_refresh(
                MobileChargingSyncCredentialState::DeletionPending
            ),
            MobileChargingRegistrationResolution::DeletionPending
        );
        assert_eq!(
            mobile_charging_reconcile_public_refresh(MobileChargingSyncCredentialState::Unreadable),
            MobileChargingRegistrationResolution::PublicRefresh {
                result: MobileChargingSyncResult::StorageUnavailable,
            }
        );
    }

    #[test]
    fn community_owner_fences_registration_reconciliation_to_active_sync_generation() {
        let owner = MobileChargingCommunityOwner::new();
        let sync = owner.request_sync(false);
        assert_eq!(
            owner.reconcile_registration_failure(
                sync.generation,
                MobileChargingSyncCredentialState::RegistrationStarted,
                MobileChargingError::Network,
            ),
            Some(MobileChargingRegistrationResolution::RegistrationUncertain)
        );
        assert_eq!(
            owner.reconcile_lost_registration_claim(
                sync.generation,
                MobileChargingSyncCredentialState::Ready,
            ),
            Some(MobileChargingRegistrationResolution::UseReadyCredential)
        );
        assert_eq!(
            owner.reconcile_public_refresh(
                sync.generation,
                MobileChargingSyncCredentialState::DeletionPending,
            ),
            Some(MobileChargingRegistrationResolution::DeletionPending)
        );

        let deletion = owner.begin_deletion();
        assert_eq!(
            owner.reconcile_registration_failure(
                sync.generation,
                MobileChargingSyncCredentialState::RegistrationStarted,
                MobileChargingError::Network,
            ),
            None
        );
        assert_eq!(
            owner.reconcile_lost_registration_claim(
                sync.generation,
                MobileChargingSyncCredentialState::Ready,
            ),
            None
        );
        assert_eq!(
            owner.reconcile_public_refresh(
                sync.generation,
                MobileChargingSyncCredentialState::Deleted,
            ),
            None
        );
        assert!(owner.finish_deletion(deletion, true));
    }

    #[test]
    fn community_owner_owns_status_and_last_updated_across_sync_rounds() {
        let owner = MobileChargingCommunityOwner::new();
        assert_eq!(
            owner.sync_snapshot(),
            MobileChargingSyncSnapshotDto::default()
        );

        let first = owner.request_sync(false);
        assert_eq!(
            owner.sync_snapshot().status,
            MobileChargingCommunitySyncStatusDto::Syncing
        );
        let observed = owner
            .record_sync_last_updated(first.generation, 1_700_000_000_000)
            .expect("active sync records persisted timestamp");
        assert_eq!(observed.last_updated_unix_ms, Some(1_700_000_000_000));

        // Summary observation must not replace the outer status before finish_sync_round.
        owner
            .observe_sync_summary(
                first.generation,
                MobileChargingSyncSummaryDto {
                    pending_count: 2,
                    downloaded: 3,
                    uploaded: 1,
                    outcome: MobileChargingSyncOutcome::Finished {
                        result: MobileChargingSyncResult::Synced,
                    },
                },
            )
            .unwrap();
        assert_eq!(
            owner.sync_snapshot().status,
            MobileChargingCommunitySyncStatusDto::Syncing
        );

        // Non-synced completions preserve the previously recorded timestamp.
        let offline = owner
            .finish_sync_round(
                first.generation,
                MobileChargingCommunitySyncStatusDto::Offline,
                Some(1_700_000_999_000),
            )
            .expect("active sync finishes with offline");
        assert_eq!(
            offline.status,
            MobileChargingCommunitySyncStatusDto::Offline
        );
        assert_eq!(offline.last_updated_unix_ms, Some(1_700_000_000_000));

        // Synced completion updates timestamp atomically when supplied.
        let synced = owner
            .finish_sync_round(
                first.generation,
                MobileChargingCommunitySyncStatusDto::Synced,
                Some(1_700_000_500_000),
            )
            .expect("active sync finishes with synced");
        assert_eq!(synced.status, MobileChargingCommunitySyncStatusDto::Synced);
        assert_eq!(synced.last_updated_unix_ms, Some(1_700_000_500_000));

        // Persisted readback winning passes None so finish_sync_round preserves it.
        owner
            .record_sync_last_updated(first.generation, 1_700_000_400_000)
            .unwrap();
        let preserved = owner
            .finish_sync_round(
                first.generation,
                MobileChargingCommunitySyncStatusDto::Synced,
                None,
            )
            .expect("active sync preserves persisted timestamp");
        assert_eq!(
            preserved.status,
            MobileChargingCommunitySyncStatusDto::Synced
        );
        assert_eq!(preserved.last_updated_unix_ms, Some(1_700_000_400_000));

        let queued = owner.request_sync(false);
        assert!(!queued.run_now);
        let follow_up = owner.next_sync(first.generation).expect("queued follow-up");
        let follow_up_snapshot = owner.sync_snapshot();
        assert_eq!(
            follow_up_snapshot.status,
            MobileChargingCommunitySyncStatusDto::Syncing
        );
        assert_eq!(follow_up_snapshot.pending_count, 2);
        assert_eq!(
            follow_up_snapshot.last_updated_unix_ms,
            Some(1_700_000_400_000)
        );

        // Stale generation and cancelled runs cannot mutate status or timestamp.
        assert_owner_rejects_stale_round_updates(&owner, first.generation, follow_up_snapshot);
        owner.cancel_sync(true);
        assert_owner_rejects_stale_round_updates(&owner, follow_up.generation, follow_up_snapshot);
    }

    fn assert_owner_rejects_stale_round_updates(
        owner: &MobileChargingCommunityOwner,
        stale_generation: u64,
        expected: MobileChargingSyncSnapshotDto,
    ) {
        assert!(
            owner
                .record_sync_last_updated(stale_generation, 1)
                .is_none()
        );
        assert!(
            owner
                .finish_sync_round(
                    stale_generation,
                    MobileChargingCommunitySyncStatusDto::Conflict,
                    Some(1),
                )
                .is_none()
        );
        assert_eq!(owner.sync_snapshot(), expected);
    }

    #[test]
    fn community_owner_updates_status_on_deletion_outcomes_and_keeps_it_on_abort() {
        let owner = MobileChargingCommunityOwner::new();
        let sync = owner.request_sync(false);
        owner
            .record_sync_last_updated(sync.generation, 1_700_000_111_000)
            .unwrap();
        owner
            .finish_sync_round(
                sync.generation,
                MobileChargingCommunitySyncStatusDto::Pending,
                None,
            )
            .unwrap();
        assert_eq!(owner.next_sync(sync.generation), None);

        let aborted = owner.begin_deletion();
        assert!(owner.abort_deletion(aborted));
        assert_eq!(
            owner.sync_snapshot().status,
            MobileChargingCommunitySyncStatusDto::Pending
        );
        assert_eq!(
            owner.sync_snapshot().last_updated_unix_ms,
            Some(1_700_000_111_000)
        );

        let pending = owner.begin_deletion();
        assert!(owner.finish_deletion(pending, false));
        assert_eq!(
            owner.sync_snapshot().status,
            MobileChargingCommunitySyncStatusDto::DeletionPending
        );

        let deleted = owner.begin_deletion();
        assert!(owner.finish_deletion(deleted, true));
        assert_eq!(
            owner.sync_snapshot(),
            MobileChargingSyncSnapshotDto {
                status: MobileChargingCommunitySyncStatusDto::Deleted,
                last_updated_unix_ms: Some(1_700_000_111_000),
                ..MobileChargingSyncSnapshotDto::default()
            }
        );
    }
}
