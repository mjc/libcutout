//! Shared, user-confirmed bulk capture submission.

use super::super::{PevcapCaptureCursor, QueryLimit, StoredPevcapCapture, normalization};
use super::{
    CaptureSubmissionError, CaptureSubmissionLocalPayloadState, CaptureSubmissionProgress,
    CaptureSubmissionSource, CaptureSubmissionStatus, CaptureSubmissionTransferError,
    CaptureSubmissionTransport, LiveCaptureId, LiveCaptureIntegrity, LiveCaptureState,
    PevcapEncoding, RideDatabase, validate_live_capture_submission_provenance,
};
use crate::CaptureArtifactId;
use cutout_core::{
    CaptureAttachments, CaptureEvidenceManifest, CaptureSubmissionCategories,
    CaptureSubmissionIntegrity, CaptureSubmissionOrigin, CaptureSubmissionPayloadSummary,
    PevcapEncoding as CoreEncoding, validate_capture_submission,
};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::{
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

/// Whether a source can be admitted by a reviewed batch.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CaptureSubmissionBatchEligibility {
    /// A durable inactive capture with a valid payload.
    Eligible,
    /// The source already has a matching durable submission receipt.
    AlreadySubmitted,
    /// The source is still being written.
    Active,
    /// The source contains no observations.
    Empty,
    /// The source exceeds the existing supported upload bound.
    TooLarge,
    /// The source failed strict full-stream validation.
    Corrupt,
    /// The managed source is not available for a bounded read.
    Unavailable,
    /// The row is listed, and its payload has not been read yet.
    Checking,
}

/// Kind of the selected source; aliases collapse onto the canonical source identity.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CaptureSubmissionBatchSourceKind {
    /// Inactive database-backed recording, including interrupted sessions.
    LiveCapture,
    /// Canonical imported capture retained in SQLite.
    RecordedArtifact,
    /// Recognized app-owned legacy original file.
    ManagedFile,
}

/// One terminal or in-flight batch event for a canonical source.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CaptureSubmissionBatchItemPhase {
    /// A source is currently being processed.
    Current,
    /// A valid durable receipt is retained.
    Sent,
    /// Local cleanup is durably complete.
    Cleaned,
    /// The current source failed.
    Failed,
    /// The source was not admitted.
    Skipped,
    /// Admission stopped after cancellation was requested.
    Cancelled,
}

/// Candidate disclosure for the immutable review shown before Send.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CaptureSubmissionBatchCandidate {
    /// Stable source identity used for explicit selection.
    pub source_artifact_id: String,
    /// Source kind used by the shared persistence owner.
    pub source_kind: CaptureSubmissionBatchSourceKind,
    /// Safe user-facing source label.
    pub display_name: String,
    /// Whether this candidate can be admitted.
    pub eligibility: CaptureSubmissionBatchEligibility,
    /// Raw source digest when known from bounded validation.
    pub source_sha256: Option<String>,
    /// Raw source byte count, before optional saved context.
    pub source_bytes: u64,
    /// Exact transfer digest for a previously prepared operation.
    pub transfer_sha256: Option<String>,
    /// Exact transfer byte count for a previously prepared operation.
    pub transfer_bytes: Option<u64>,
    /// Source or prepared-operation recording origin.
    pub origin: CaptureSubmissionOrigin,
    /// Source or prepared-operation completeness.
    pub integrity: CaptureSubmissionIntegrity,
    /// Categories found by full-stream validation, when supported.
    pub categories: Option<CaptureSubmissionCategories>,
    /// Saved note and screenshot count disclosed before Send.
    pub evidence: Option<CaptureEvidenceManifest>,
    /// Persisted operation state and receipt, if already prepared.
    pub status: Option<CaptureSubmissionStatus>,
    /// Typed reason for a non-eligible row.
    pub skip_reason: Option<CaptureSubmissionBatchEligibility>,
    /// Recognized file/database aliases collapsed into this source row.
    pub alias_count: u64,
}

#[derive(Clone, Debug)]
enum PlannedSource {
    LiveCapture {
        id: LiveCaptureId,
        #[allow(
            dead_code,
            reason = "retained for deferred capture preview reconciliation"
        )]
        digest: String,
        #[allow(
            dead_code,
            reason = "retained for deferred capture preview reconciliation"
        )]
        bytes: u64,
        status_fingerprint: Option<String>,
        evidence_fingerprint: String,
    },
    RecordedArtifact {
        locator: CaptureSubmissionSource,
        digest: String,
        bytes: u64,
        encoding: CoreEncoding,
        status_fingerprint: Option<String>,
        evidence_fingerprint: String,
    },
    CanonicalCapture {
        locator: CaptureSubmissionSource,
        digest: String,
        bytes: u64,
        encoding: CoreEncoding,
        status_fingerprint: Option<String>,
        evidence_fingerprint: String,
    },
    ManagedFile {
        path: PathBuf,
        root: PathBuf,
        fingerprint: normalization::FileFingerprint,
        digest: String,
        bytes: u64,
        encoding: CoreEncoding,
        status_fingerprint: Option<String>,
        evidence_fingerprint: String,
    },
}

/// In-memory reviewed inventory; it contains no payload snapshots.
#[derive(Clone, Debug)]
pub struct CaptureSubmissionBatchPlan {
    candidates: Arc<Vec<CaptureSubmissionBatchCandidate>>,
    sources: Arc<HashMap<String, PlannedSource>>,
    managed_aliases: Arc<HashMap<String, Vec<ManagedFileLocator>>>,
    database_path: PathBuf,
    cancelled: Arc<AtomicBool>,
    running: Arc<AtomicBool>,
}

#[derive(Clone, Debug)]
struct ManagedFileLocator {
    path: PathBuf,
    root: PathBuf,
    fingerprint: normalization::FileFingerprint,
    digest: String,
    bytes: u64,
}

impl CaptureSubmissionBatchPlan {
    /// Candidate metadata reviewed by the user.
    #[must_use]
    pub fn candidates(&self) -> &[CaptureSubmissionBatchCandidate] {
        &self.candidates
    }

    /// Stops admission after the current source finishes.
    pub fn request_cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }
}

/// Progress associated with one canonical source.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CaptureSubmissionBatchProgress {
    /// Stable source identity.
    pub source_artifact_id: String,
    /// Current durable milestone.
    pub phase: CaptureSubmissionBatchItemPhase,
    /// Stable operation identity, if preparation completed.
    pub operation_id: Option<String>,
    /// Current persisted status, including pending local cleanup.
    pub status: Option<CaptureSubmissionStatus>,
    /// Typed reason for a failure or skip.
    pub reason: Option<CaptureSubmissionBatchEligibility>,
    /// Number of selected sources.
    pub total: usize,
    /// Sources with durable receipts.
    pub sent: usize,
    /// Sources with durable local cleanup complete.
    pub cleaned: usize,
    /// Sources that failed.
    pub failed: usize,
    /// Sources skipped.
    pub skipped: usize,
    /// Sources left unadmitted after cancellation.
    pub cancelled: usize,
    /// 1-based position of this source in the selected batch.
    pub current: usize,
    /// Bytes streamed for the current source, when transport has started.
    pub bytes_sent: Option<u64>,
    /// Exact immutable transfer size for the current source.
    pub total_bytes: Option<u64>,
}

/// Aggregate result for one explicit batch invocation.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CaptureSubmissionBatchSummary {
    /// Sources with validated durable receipts, including those already cleaned.
    pub sent: usize,
    /// Subset of sent sources whose local payload cleanup completed.
    pub cleaned: usize,
    /// Sources that failed.
    pub failed: usize,
    /// Stable source IDs that failed and can be reviewed again for an explicit retry.
    pub failed_source_artifact_ids: Vec<String>,
    /// Sources skipped by eligibility or user selection.
    pub skipped: usize,
    /// Sources left unadmitted after cancellation.
    pub cancelled: usize,
    /// Canonical source IDs whose receipt is durable while local cleanup remains pending.
    pub pending_cleanup_source_artifact_ids: Vec<String>,
}

/// Synchronous observer for one source-level batch event.
pub type CaptureSubmissionBatchProgressCallback =
    Arc<dyn Fn(CaptureSubmissionBatchProgress) + Send + Sync>;

impl RideDatabase {
    /// Builds a local-only, read-only inventory for one explicit review.
    ///
    /// # Errors
    ///
    /// Returns an error when a database query or filesystem operation fails.
    pub fn review_capture_submission_batch(
        &self,
        managed_capture_directories: &[PathBuf],
    ) -> Result<CaptureSubmissionBatchPlan, CaptureSubmissionError> {
        self.review_capture_submission_batch_with_updates(
            managed_capture_directories,
            Arc::new(AtomicBool::new(false)),
            &|_| {},
        )
    }

    /// Lists captures from stored rows. Payload bytes are read once, when that capture is sent.
    /// `cancel` stops the inventory. `on_candidate` runs once per listed row.
    ///
    /// # Errors
    ///
    /// Returns an error when a history page cannot be read. A full command queue is waited
    /// out. One session whose stored header cannot be decoded, one imported capture whose
    /// stored row cannot be decoded, and one managed file whose submission row cannot be
    /// read stay on that row. A capture that already has a durable send receipt is omitted.
    /// Maintenance deletes that live session after its payload is gone.
    pub fn review_capture_submission_batch_with_updates(
        &self,
        managed_capture_directories: &[PathBuf],
        cancel: Arc<AtomicBool>,
        on_candidate: &dyn Fn(&CaptureSubmissionBatchCandidate),
    ) -> Result<CaptureSubmissionBatchPlan, CaptureSubmissionError> {
        let mut send = NoCommittedSend;
        self.review_capture_submission_batch_with_sender(
            managed_capture_directories,
            cancel,
            on_candidate,
            &mut send,
        )
    }

    /// Same inventory as [`Self::review_capture_submission_batch_with_updates`].
    /// When `send` is armed, captures already listed upload before the next
    /// inventory page. The body is the stored recording. The service checks it.
    ///
    /// # Errors
    ///
    /// Returns an error when a history page cannot be read. A send failure stays
    /// on that capture and the scan continues.
    pub fn review_capture_submission_batch_with_sender(
        &self,
        managed_capture_directories: &[PathBuf],
        cancel: Arc<AtomicBool>,
        on_candidate: &dyn Fn(&CaptureSubmissionBatchCandidate),
        send: &mut dyn CommittedReviewSend,
    ) -> Result<CaptureSubmissionBatchPlan, CaptureSubmissionError> {
        review(
            self,
            managed_capture_directories,
            cancel,
            on_candidate,
            send,
        )
    }

    /// Sends only reviewed candidate identities, in one shared serial owner.
    ///
    /// # Errors
    ///
    /// Returns an error when the plan is invalid or sending cannot be prepared.
    pub async fn send_capture_submission_batch<T: CaptureSubmissionTransport>(
        &self,
        plan: &CaptureSubmissionBatchPlan,
        selected_source_artifact_ids: &[String],
        account_id: &str,
        token: &str,
        transport: &T,
        progress: CaptureSubmissionBatchProgressCallback,
    ) -> Result<CaptureSubmissionBatchSummary, CaptureSubmissionError> {
        send_selected(
            BatchSender::new(self, plan, account_id, token, transport, progress),
            selected_source_artifact_ids,
        )
        .await
    }
}

const BATCH_HISTORY_PAGE_SIZE: u32 = 100;
const FILE_HASH_CHUNK_BYTES: usize = 64 * 1024;

#[derive(Default)]
struct ReviewInventory {
    candidates: Vec<CaptureSubmissionBatchCandidate>,
    sources: HashMap<String, PlannedSource>,
    source_indices: HashMap<String, usize>,
    canonical_digests: HashMap<String, String>,
    managed_aliases: HashMap<String, Vec<ManagedFileLocator>>,
    previews: Vec<DeferredPreview>,
}

struct DeferredLivePreview {
    source_id: String,
    id: LiveCaptureId,
    entry: super::LiveCaptureHistoryEntry,
    status: Option<CaptureSubmissionStatus>,
    evidence: CaptureAttachments,
}

struct DeferredCanonicalPreview {
    source_id: String,
    capture: StoredPevcapCapture,
    evidence: CaptureAttachments,
    digest: String,
}

#[allow(dead_code, reason = "retained for deferred capture preview path")]
enum DeferredPreview {
    Live(Box<DeferredLivePreview>),
    Canonical(Box<DeferredCanonicalPreview>),
}

struct ReviewNotify<'a> {
    cancel: &'a AtomicBool,
    on_candidate: &'a dyn Fn(&CaptureSubmissionBatchCandidate),
}

/// Uploads eligible captures while review is still reading the rest.
///
/// `armed` is false until the user confirms Send all. `complete` runs after the
/// scan has no further rows and reports whether Send all arrived during the
/// last flush.
pub trait CommittedReviewSend {
    /// True after the user confirms Send all.
    fn armed(&self) -> bool;

    /// Polled between pages of the capture currently being read.
    ///
    /// Send all returns true so captures already accepted upload before that
    /// read continues. The default follows [`Self::armed`].
    fn yield_preview(&mut self) -> bool {
        self.armed()
    }

    /// Changes when Send all is confirmed, so the last flush can see that confirmation.
    fn arm_generation(&self) -> u64;

    /// Uploads these eligible captures and returns that batch's summary.
    fn send(
        &mut self,
        database: &RideDatabase,
        plan: &CaptureSubmissionBatchPlan,
        source_ids: &[String],
    ) -> CaptureSubmissionBatchSummary;

    /// Marks the scan finished.
    ///
    /// Returns true when Send all arrived during the flush that just completed.
    fn complete(&mut self, flushed_generation: u64) -> bool;
}

struct NoCommittedSend;

impl CommittedReviewSend for NoCommittedSend {
    fn armed(&self) -> bool {
        false
    }

    fn arm_generation(&self) -> u64 {
        0
    }

    fn send(
        &mut self,
        _database: &RideDatabase,
        _plan: &CaptureSubmissionBatchPlan,
        _source_ids: &[String],
    ) -> CaptureSubmissionBatchSummary {
        CaptureSubmissionBatchSummary::default()
    }

    fn complete(&mut self, _flushed_generation: u64) -> bool {
        false
    }
}

fn review(
    database: &RideDatabase,
    managed_capture_directories: &[PathBuf],
    cancel: Arc<AtomicBool>,
    on_candidate: &dyn Fn(&CaptureSubmissionBatchCandidate),
    send: &mut dyn CommittedReviewSend,
) -> Result<CaptureSubmissionBatchPlan, CaptureSubmissionError> {
    let limit = QueryLimit::new(BATCH_HISTORY_PAGE_SIZE)?;
    let mut inventory = ReviewInventory::default();
    let mut dispatched = HashSet::new();
    let notify = ReviewNotify {
        cancel: cancel.as_ref(),
        on_candidate,
    };

    collect_live_history(
        database,
        limit,
        &mut inventory,
        &notify,
        &cancel,
        &mut dispatched,
        send,
    )?;
    collect_canonical_history(
        database,
        limit,
        &mut inventory,
        &notify,
        &cancel,
        &mut dispatched,
        send,
    )?;
    finish_previews(
        database,
        &mut inventory,
        &notify,
        &cancel,
        &mut dispatched,
        send,
    );
    if !cancel.load(Ordering::Acquire) {
        collect_managed_files(
            database,
            managed_capture_directories,
            &mut inventory,
            &notify,
        )?;
        flush_committed(database, &inventory, &cancel, &mut dispatched, send);
    }
    let mut generation = send.arm_generation();
    loop {
        flush_committed(database, &inventory, &cancel, &mut dispatched, send);
        if !send.complete(generation) {
            break;
        }
        generation = send.arm_generation();
    }

    // Stopping the scan leaves the captures already accepted sendable.
    // Stop during a send sets this flag again.
    cancel.store(false, Ordering::Release);
    inventory
        .candidates
        .sort_by(|left, right| left.source_artifact_id.cmp(&right.source_artifact_id));
    Ok(CaptureSubmissionBatchPlan {
        candidates: Arc::new(inventory.candidates),
        sources: Arc::new(inventory.sources),
        managed_aliases: Arc::new(inventory.managed_aliases),
        database_path: database.path.as_ref().clone(),
        cancelled: cancel,
        running: Arc::new(AtomicBool::new(false)),
    })
}

fn wait_for_queue<T>(
    cancel: &AtomicBool,
    mut operation: impl FnMut() -> Result<T, CaptureSubmissionError>,
) -> Result<Option<T>, CaptureSubmissionError> {
    loop {
        if cancel.load(Ordering::Acquire) {
            return Ok(None);
        }
        match operation() {
            Err(CaptureSubmissionError::Storage(super::StorageError::QueueFull)) => {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            Ok(value) => return Ok(Some(value)),
            Err(error) => return Err(error),
        }
    }
}

fn publish(candidate: &CaptureSubmissionBatchCandidate, notify: &ReviewNotify<'_>) {
    (notify.on_candidate)(candidate);
}

/// Queue pressure is retried by [`wait_for_queue`]. Any other outcome stays with the row.
fn row_result<T>(
    result: Result<T, CaptureSubmissionError>,
) -> Result<Result<T, CaptureSubmissionError>, CaptureSubmissionError> {
    match result {
        Err(CaptureSubmissionError::Storage(super::StorageError::QueueFull)) => Err(
            CaptureSubmissionError::Storage(super::StorageError::QueueFull),
        ),
        other => Ok(other),
    }
}

#[allow(
    clippy::too_many_lines,
    reason = "live history review coordinates paging, evidence checks, and streaming dispatch"
)]
fn collect_live_history(
    database: &RideDatabase,
    limit: QueryLimit,
    inventory: &mut ReviewInventory,
    notify: &ReviewNotify<'_>,
    cancel_flag: &Arc<AtomicBool>,
    dispatched: &mut HashSet<String>,
    send: &mut dyn CommittedReviewSend,
) -> Result<(), CaptureSubmissionError> {
    let mut live_cursor = None;
    loop {
        let Some(page) = wait_for_queue(notify.cancel, || {
            database
                .list_live_capture_history(live_cursor.clone(), limit)
                .map_err(Into::into)
        })?
        else {
            break;
        };
        for entry in page.captures {
            if notify.cancel.load(Ordering::Acquire) {
                return Ok(());
            }
            let source_id = entry.submission.source_artifact_id.clone();
            if entry.submission.source != CaptureSubmissionSource::LiveCapture(entry.id) {
                return Err(CaptureSubmissionError::InvalidCapture);
            }
            if inventory.source_indices.contains_key(&source_id) {
                continue;
            }
            let status = entry.submission.status.clone();
            if status.as_ref().is_some_and(valid_receipt) {
                continue;
            }
            if let Some(status) = status.as_ref()
                && sha256_digest(&status.metadata.sha256)
            {
                let digest = status.metadata.sha256.clone();
                let Some(covered) = wait_for_queue(notify.cancel, || {
                    row_result(
                        database
                            .digest_has_valid_receipt(&digest)
                            .map_err(Into::into),
                    )
                })?
                else {
                    return Ok(());
                };
                if covered.unwrap_or(false) {
                    continue;
                }
            }
            let fingerprint = status_fingerprint(status.as_ref());
            let Some(evidence_read) = wait_for_queue(notify.cancel, || {
                row_result(
                    database.capture_evidence(CaptureSubmissionSource::LiveCapture(entry.id)),
                )
            })?
            else {
                return Ok(());
            };
            let (evidence, evidence_failure) = match evidence_read {
                Ok(evidence) => (evidence, None),
                Err(_) => (
                    CaptureAttachments::default(),
                    Some(CaptureSubmissionBatchEligibility::Unavailable),
                ),
            };
            let already_submitted = status.as_ref().is_some_and(valid_receipt);
            let failure = if evidence_failure.is_some() {
                Some(CaptureSubmissionBatchEligibility::Unavailable)
            } else if already_submitted {
                None
            } else if entry.state == LiveCaptureState::Active {
                Some(CaptureSubmissionBatchEligibility::Active)
            } else if entry.event_count == 0 {
                Some(CaptureSubmissionBatchEligibility::Empty)
            } else if entry.stored_bytes > cutout_core::MAX_CAPTURE_SUBMISSION_BYTES {
                Some(CaptureSubmissionBatchEligibility::TooLarge)
            } else {
                match validate_live_capture_submission_provenance(&entry) {
                    Ok(()) => None,
                    Err(error) => Some(map_preview_error(&error)),
                }
            };
            let candidate = candidate_for_live(
                source_id.clone(),
                &entry,
                status.clone(),
                &evidence,
                None,
                failure,
            );
            let source = PlannedSource::LiveCapture {
                id: entry.id,
                digest: String::new(),
                bytes: entry.stored_bytes,
                status_fingerprint: fingerprint,
                evidence_fingerprint: evidence_fingerprint(&evidence),
            };
            let index = inventory.candidates.len();
            inventory.source_indices.insert(source_id.clone(), index);
            inventory.sources.insert(source_id, source);
            publish(&candidate, notify);
            inventory.candidates.push(candidate);
        }
        for unread in page.unreadable {
            let source_id = unread.id.to_string();
            if inventory.source_indices.contains_key(&source_id) {
                continue;
            }
            let candidate = unavailable_candidate(
                &source_id,
                CaptureSubmissionBatchSourceKind::LiveCapture,
                &source_id,
                unread.stored_bytes,
            );
            let index = inventory.candidates.len();
            inventory.source_indices.insert(source_id, index);
            publish(&candidate, notify);
            inventory.candidates.push(candidate);
        }
        flush_committed(database, inventory, cancel_flag, dispatched, send);
        live_cursor = page.next_cursor;
        if live_cursor.is_none() || notify.cancel.load(Ordering::Acquire) {
            break;
        }
    }

    Ok(())
}

fn collect_canonical_history(
    database: &RideDatabase,
    limit: QueryLimit,
    inventory: &mut ReviewInventory,
    notify: &ReviewNotify<'_>,
    cancel_flag: &Arc<AtomicBool>,
    dispatched: &mut HashSet<String>,
    send: &mut dyn CommittedReviewSend,
) -> Result<(), CaptureSubmissionError> {
    let mut capture_cursor: Option<PevcapCaptureCursor> = None;
    loop {
        let Some(page) = wait_for_queue(notify.cancel, || {
            database
                .list_pevcap_captures(capture_cursor, limit)
                .map_err(Into::into)
        })?
        else {
            break;
        };
        for capture in page.captures {
            if notify.cancel.load(Ordering::Acquire) {
                return Ok(());
            }
            collect_canonical_capture(database, &capture, inventory, notify)?;
        }
        for unread in page.unreadable {
            let source_id = unread.artifact_digest;
            if inventory.source_indices.contains_key(&source_id) {
                continue;
            }
            let candidate = unavailable_candidate(
                &source_id,
                CaptureSubmissionBatchSourceKind::RecordedArtifact,
                "Imported capture",
                unread.artifact_size,
            );
            let index = inventory.candidates.len();
            inventory.source_indices.insert(source_id, index);
            publish(&candidate, notify);
            inventory.candidates.push(candidate);
        }
        flush_committed(database, inventory, cancel_flag, dispatched, send);
        capture_cursor = page.next_cursor;
        if capture_cursor.is_none() || notify.cancel.load(Ordering::Acquire) {
            break;
        }
    }

    Ok(())
}

fn collect_canonical_capture(
    database: &RideDatabase,
    capture: &StoredPevcapCapture,
    inventory: &mut ReviewInventory,
    notify: &ReviewNotify<'_>,
) -> Result<(), CaptureSubmissionError> {
    let ReviewInventory {
        candidates,
        sources,
        source_indices,
        canonical_digests,
        ..
    } = inventory;
    let source_id = capture.submission.source_artifact_id.clone();
    let locator = capture.submission.source;
    let digest = capture.artifact_digest.clone();
    if let Some(index) = source_indices.get(&source_id).copied() {
        candidates[index].alias_count += 1;
        canonical_digests.insert(digest, source_id);
        return Ok(());
    }
    let status = capture.submission.status.clone();
    if status.as_ref().is_some_and(valid_receipt) {
        return Ok(());
    }
    let source = if capture.recording.is_some() {
        PlannedSource::RecordedArtifact {
            locator,
            digest: digest.clone(),
            bytes: capture.artifact_size,
            encoding: capture.encoding,
            status_fingerprint: status_fingerprint(status.as_ref()),
            evidence_fingerprint: String::new(),
        }
    } else {
        PlannedSource::CanonicalCapture {
            locator,
            digest: digest.clone(),
            bytes: capture.artifact_size,
            encoding: capture.encoding,
            status_fingerprint: status_fingerprint(status.as_ref()),
            evidence_fingerprint: String::new(),
        }
    };
    let Some(evidence_read) = wait_for_queue(notify.cancel, || {
        row_result(database.capture_evidence(locator))
    })?
    else {
        return Ok(());
    };
    let (evidence, evidence_failure) = match evidence_read {
        Ok(evidence) => (evidence, None),
        Err(_) => (
            CaptureAttachments::default(),
            Some(CaptureSubmissionBatchEligibility::Unavailable),
        ),
    };
    let source = planned_source_with_evidence(source, &evidence);
    let already_submitted = status.as_ref().is_some_and(valid_receipt);
    let failure = if evidence_failure.is_some() {
        evidence_failure
    } else if already_submitted {
        None
    } else if capture.record_count == 0 {
        Some(CaptureSubmissionBatchEligibility::Empty)
    } else if capture.artifact_size > cutout_core::MAX_CAPTURE_SUBMISSION_BYTES {
        Some(CaptureSubmissionBatchEligibility::TooLarge)
    } else {
        None
    };
    let candidate =
        candidate_for_imported(source_id.clone(), capture, status, &evidence, None, failure);
    canonical_digests.insert(digest, source_id.clone());
    source_indices.insert(source_id.clone(), candidates.len());
    sources.insert(source_id, source);
    publish(&candidate, notify);
    candidates.push(candidate);
    Ok(())
}

fn planned_source_with_evidence(
    source: PlannedSource,
    evidence: &CaptureAttachments,
) -> PlannedSource {
    let evidence_fingerprint = evidence_fingerprint(evidence);
    match source {
        PlannedSource::RecordedArtifact {
            locator,
            digest,
            bytes,
            encoding,
            status_fingerprint,
            ..
        } => PlannedSource::RecordedArtifact {
            locator,
            digest,
            bytes,
            encoding,
            status_fingerprint,
            evidence_fingerprint,
        },
        PlannedSource::CanonicalCapture {
            locator,
            digest,
            bytes,
            encoding,
            status_fingerprint,
            ..
        } => PlannedSource::CanonicalCapture {
            locator,
            digest,
            bytes,
            encoding,
            status_fingerprint,
            evidence_fingerprint,
        },
        source => source,
    }
}

fn snapshot_plan(
    database: &RideDatabase,
    inventory: &ReviewInventory,
    cancel: &Arc<AtomicBool>,
) -> CaptureSubmissionBatchPlan {
    CaptureSubmissionBatchPlan {
        candidates: Arc::new(inventory.candidates.clone()),
        sources: Arc::new(inventory.sources.clone()),
        managed_aliases: Arc::new(inventory.managed_aliases.clone()),
        database_path: database.path.as_ref().clone(),
        cancelled: Arc::clone(cancel),
        running: Arc::new(AtomicBool::new(false)),
    }
}

fn flush_committed(
    database: &RideDatabase,
    inventory: &ReviewInventory,
    cancel: &Arc<AtomicBool>,
    dispatched: &mut HashSet<String>,
    send: &mut dyn CommittedReviewSend,
) {
    if !send.armed() || cancel.load(Ordering::Acquire) {
        return;
    }
    let source_ids = inventory
        .candidates
        .iter()
        .filter(|candidate| {
            candidate.eligibility == CaptureSubmissionBatchEligibility::Eligible
                && !dispatched.contains(&candidate.source_artifact_id)
        })
        .map(|candidate| candidate.source_artifact_id.clone())
        .collect::<Vec<_>>();
    if source_ids.is_empty() {
        return;
    }
    let plan = snapshot_plan(database, inventory, cancel);
    let _summary = send.send(database, &plan, &source_ids);
    dispatched.extend(source_ids);
}

fn has_unsent_eligible(inventory: &ReviewInventory, sent: &HashSet<String>) -> bool {
    inventory.candidates.iter().any(|candidate| {
        candidate.eligibility == CaptureSubmissionBatchEligibility::Eligible
            && !sent.contains(&candidate.source_artifact_id)
    })
}

fn unsent_eligible_count(inventory: &ReviewInventory, sent: &HashSet<String>) -> usize {
    inventory
        .candidates
        .iter()
        .filter(|candidate| {
            candidate.eligibility == CaptureSubmissionBatchEligibility::Eligible
                && !sent.contains(&candidate.source_artifact_id)
        })
        .count()
}

enum PreviewBody {
    Ready(ReviewedPayload),
    /// Send all became ready, or Stop was requested, before this payload read finished.
    Paused,
}

enum PreviewControl {
    Leave,
    Retry { made_progress: bool },
    Done,
}

fn finish_previews(
    database: &RideDatabase,
    inventory: &mut ReviewInventory,
    notify: &ReviewNotify<'_>,
    cancel: &Arc<AtomicBool>,
    dispatched: &mut HashSet<String>,
    send: &mut dyn CommittedReviewSend,
) {
    let jobs = std::mem::take(&mut inventory.previews);
    'jobs: for job in jobs {
        let mut accept_pause = true;
        loop {
            if notify.cancel.load(Ordering::Acquire) {
                break 'jobs;
            }
            // Captures already accepted start uploading before the next payload read.
            flush_committed(database, inventory, cancel, dispatched, send);
            if notify.cancel.load(Ordering::Acquire) {
                break 'jobs;
            }
            let control = match &job {
                DeferredPreview::Live(job) => preview_live_job(
                    database,
                    inventory,
                    notify,
                    cancel,
                    dispatched,
                    send,
                    accept_pause,
                    job,
                ),
                DeferredPreview::Canonical(job) => preview_canonical_job(
                    database,
                    inventory,
                    notify,
                    cancel,
                    dispatched,
                    send,
                    accept_pause,
                    job,
                ),
            };
            match control {
                PreviewControl::Leave => break 'jobs,
                PreviewControl::Retry { made_progress } => {
                    if !made_progress {
                        accept_pause = false;
                    }
                    if notify.cancel.load(Ordering::Acquire) {
                        break 'jobs;
                    }
                }
                PreviewControl::Done => {
                    flush_committed(database, inventory, cancel, dispatched, send);
                    break;
                }
            }
        }
    }
}

fn pause_current_preview(
    notify: &ReviewNotify<'_>,
    inventory: &ReviewInventory,
    dispatched: &HashSet<String>,
    send: &mut dyn CommittedReviewSend,
    accept_pause: bool,
) -> bool {
    notify.cancel.load(Ordering::Acquire)
        || (accept_pause && has_unsent_eligible(inventory, dispatched) && send.yield_preview())
}

fn note_paused_read(
    database: &RideDatabase,
    inventory: &ReviewInventory,
    cancel: &Arc<AtomicBool>,
    dispatched: &mut HashSet<String>,
    send: &mut dyn CommittedReviewSend,
) -> PreviewControl {
    if cancel.load(Ordering::Acquire) {
        return PreviewControl::Leave;
    }
    let before = unsent_eligible_count(inventory, dispatched);
    flush_committed(database, inventory, cancel, dispatched, send);
    if cancel.load(Ordering::Acquire) {
        return PreviewControl::Leave;
    }
    PreviewControl::Retry {
        made_progress: unsent_eligible_count(inventory, dispatched) < before,
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "preview step threads review state, cancellation, and streaming sender"
)]
fn preview_live_job(
    database: &RideDatabase,
    inventory: &mut ReviewInventory,
    notify: &ReviewNotify<'_>,
    cancel: &Arc<AtomicBool>,
    dispatched: &mut HashSet<String>,
    send: &mut dyn CommittedReviewSend,
    accept_pause: bool,
    job: &DeferredLivePreview,
) -> PreviewControl {
    let read = wait_for_queue(notify.cancel, || {
        read_live_preview(database, job.id, &job.evidence, &mut || {
            pause_current_preview(notify, inventory, dispatched, send, accept_pause)
        })
    });
    match read {
        Ok(None) => PreviewControl::Leave,
        Ok(Some(PreviewBody::Paused)) => {
            note_paused_read(database, inventory, cancel, dispatched, send)
        }
        Ok(Some(PreviewBody::Ready(summary))) => {
            apply_live_preview(
                inventory,
                notify,
                job.source_id.clone(),
                &job.entry,
                job.status.clone(),
                &job.evidence,
                Ok(summary),
            );
            PreviewControl::Done
        }
        Err(error) => {
            apply_live_preview(
                inventory,
                notify,
                job.source_id.clone(),
                &job.entry,
                job.status.clone(),
                &job.evidence,
                Err(map_preview_error(&error)),
            );
            PreviewControl::Done
        }
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "preview step threads review state, cancellation, and streaming sender"
)]
fn preview_canonical_job(
    database: &RideDatabase,
    inventory: &mut ReviewInventory,
    notify: &ReviewNotify<'_>,
    cancel: &Arc<AtomicBool>,
    dispatched: &mut HashSet<String>,
    send: &mut dyn CommittedReviewSend,
    accept_pause: bool,
    job: &DeferredCanonicalPreview,
) -> PreviewControl {
    let read = wait_for_queue(notify.cancel, || {
        read_canonical_preview(
            database,
            &job.digest,
            job.capture.artifact_size,
            job.capture.encoding,
            &job.evidence,
            &mut || pause_current_preview(notify, inventory, dispatched, send, accept_pause),
        )
    });
    match read {
        Ok(None) => PreviewControl::Leave,
        Ok(Some(PreviewBody::Paused)) => {
            note_paused_read(database, inventory, cancel, dispatched, send)
        }
        Ok(Some(PreviewBody::Ready(summary))) => {
            let preview = if summary.summary.bytes != job.capture.artifact_size
                || summary.summary.sha256 != job.digest
            {
                Err(CaptureSubmissionBatchEligibility::Corrupt)
            } else {
                Ok(summary)
            };
            apply_imported_preview(
                inventory,
                notify,
                job.source_id.clone(),
                &job.capture,
                &job.evidence,
                preview,
            );
            PreviewControl::Done
        }
        Err(error) => {
            apply_imported_preview(
                inventory,
                notify,
                job.source_id.clone(),
                &job.capture,
                &job.evidence,
                Err(map_preview_error(&error)),
            );
            PreviewControl::Done
        }
    }
}

fn apply_live_preview(
    inventory: &mut ReviewInventory,
    notify: &ReviewNotify<'_>,
    source_id: String,
    entry: &super::LiveCaptureHistoryEntry,
    status: Option<CaptureSubmissionStatus>,
    evidence: &CaptureAttachments,
    preview: Result<ReviewedPayload, CaptureSubmissionBatchEligibility>,
) {
    let Some(index) = inventory.source_indices.get(&source_id).copied() else {
        return;
    };
    let (summary, failure) = match preview {
        Ok(summary) => (Some(summary), None),
        Err(failure) => (None, Some(failure)),
    };
    let mut candidate = candidate_for_live(
        source_id.clone(),
        entry,
        status,
        evidence,
        summary.as_ref(),
        failure,
    );
    candidate.alias_count = inventory.candidates[index].alias_count;
    if let Some(digest) = candidate.source_sha256.clone() {
        inventory
            .canonical_digests
            .insert(digest.clone(), source_id.clone());
        let updated = match inventory.sources.get(&source_id) {
            Some(PlannedSource::LiveCapture {
                id,
                status_fingerprint,
                evidence_fingerprint,
                ..
            }) => Some(PlannedSource::LiveCapture {
                id: *id,
                digest,
                bytes: candidate.source_bytes,
                status_fingerprint: status_fingerprint.clone(),
                evidence_fingerprint: evidence_fingerprint.clone(),
            }),
            _ => None,
        };
        if let Some(updated) = updated {
            inventory.sources.insert(source_id, updated);
        }
    }
    inventory.candidates[index] = candidate;
    publish(&inventory.candidates[index], notify);
}

fn apply_imported_preview(
    inventory: &mut ReviewInventory,
    notify: &ReviewNotify<'_>,
    source_id: String,
    capture: &StoredPevcapCapture,
    evidence: &CaptureAttachments,
    preview: Result<ReviewedPayload, CaptureSubmissionBatchEligibility>,
) {
    let Some(index) = inventory.source_indices.get(&source_id).copied() else {
        return;
    };
    let status = capture.submission.status.clone();
    let (summary, failure) = match preview {
        Ok(summary) => (Some(summary), None),
        Err(failure) => (None, Some(failure)),
    };
    let mut candidate = candidate_for_imported(
        source_id,
        capture,
        status,
        evidence,
        summary.as_ref(),
        failure,
    );
    candidate.alias_count = inventory.candidates[index].alias_count;
    inventory.candidates[index] = candidate;
    publish(&inventory.candidates[index], notify);
}

fn collect_managed_files(
    database: &RideDatabase,
    managed_capture_directories: &[PathBuf],
    inventory: &mut ReviewInventory,
    notify: &ReviewNotify<'_>,
) -> Result<(), CaptureSubmissionError> {
    let mut file_digests = HashMap::<String, String>::new();
    for root in managed_capture_directories {
        let Some((canonical_root, is_export_root)) = validated_root(root)? else {
            continue;
        };
        let mut paths = Vec::new();
        let Ok(entries) = fs::read_dir(&canonical_root) else {
            continue;
        };
        for entry in entries {
            let Ok(entry) = entry else {
                continue;
            };
            paths.push(entry.path());
        }
        paths.sort();
        for path in paths {
            let Some(kind) = super::super::capture_file_dedup::managed_capture_file_kind(
                path.file_name().unwrap_or_default(),
            ) else {
                continue;
            };
            if kind != super::super::capture_file_dedup::CaptureFileKind::ManagedOriginal {
                continue;
            }
            if is_export_root {
                continue;
            }
            collect_managed_file(
                database,
                path,
                canonical_root.clone(),
                inventory,
                &mut file_digests,
                notify,
            )?;
            if notify.cancel.load(Ordering::Acquire) {
                return Ok(());
            }
        }
    }

    Ok(())
}

fn collect_managed_file(
    database: &RideDatabase,
    path: PathBuf,
    root: PathBuf,
    inventory: &mut ReviewInventory,
    file_digests: &mut HashMap<String, String>,
    notify: &ReviewNotify<'_>,
) -> Result<(), CaptureSubmissionError> {
    let before_len = inventory.candidates.len();
    let Some((fingerprint, digest)) = inspect_managed_file(&path, &mut inventory.candidates) else {
        if let Some(added) = inventory.candidates.get(before_len..) {
            for candidate in added {
                publish(candidate, notify);
            }
        }
        return Ok(());
    };
    let locator = ManagedFileLocator {
        path,
        root,
        fingerprint,
        digest: digest.clone(),
        bytes: fingerprint.len(),
    };
    if let Some(source_id) = inventory.canonical_digests.get(&digest).cloned() {
        register_managed_alias(&source_id, locator, inventory);
        return Ok(());
    }
    if let Some(source_id) = file_digests.get(&digest).cloned() {
        register_managed_alias(&source_id, locator, inventory);
        return Ok(());
    }
    add_managed_capture_candidate(database, locator, inventory, file_digests, notify)
}

fn inspect_managed_file(
    path: &Path,
    candidates: &mut Vec<CaptureSubmissionBatchCandidate>,
) -> Option<(normalization::FileFingerprint, String)> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
        Err(_) => {
            candidates.push(unavailable_file_candidate(path));
            return None;
        }
    };
    if !metadata.file_type().is_file() || metadata.file_type().is_symlink() {
        candidates.push(unavailable_file_candidate(path));
        return None;
    }
    let fingerprint = normalization::FileFingerprint::from_metadata(&metadata);
    let Ok(mut file) = File::open(path) else {
        candidates.push(unavailable_file_candidate(path));
        return None;
    };
    let Ok(opened) = file.metadata() else {
        candidates.push(unavailable_file_candidate(path));
        return None;
    };
    if !normalization::same_file_identity(
        fingerprint,
        normalization::FileFingerprint::from_metadata(&opened),
    ) {
        candidates.push(unavailable_file_candidate(path));
        return None;
    }
    let Ok(digest) = hash_file(&mut file, fingerprint.len()) else {
        candidates.push(unavailable_file_candidate(path));
        return None;
    };
    if let Ok(true) = file_path_still_matches(path, &file, fingerprint) {
        Some((fingerprint, digest))
    } else {
        candidates.push(unavailable_file_candidate(path));
        None
    }
}

fn register_managed_alias(
    source_id: &str,
    locator: ManagedFileLocator,
    inventory: &mut ReviewInventory,
) {
    if let Some(index) = inventory.source_indices.get(source_id).copied() {
        inventory.candidates[index].alias_count += 1;
    }
    inventory
        .managed_aliases
        .entry(source_id.to_owned())
        .or_default()
        .push(locator);
}

fn receipt_authorizes_managed_file(
    database: &RideDatabase,
    locator: &ManagedFileLocator,
    notify: &ReviewNotify<'_>,
) -> Result<bool, CaptureSubmissionError> {
    let Some(authorized) = wait_for_queue(notify.cancel, || {
        row_result(
            database
                .managed_capture_file_removal_authorized(&locator.digest, locator.bytes)
                .map_err(CaptureSubmissionError::Storage),
        )
    })?
    else {
        return Ok(true);
    };
    Ok(authorized.unwrap_or(false))
}

fn add_managed_capture_candidate(
    database: &RideDatabase,
    locator: ManagedFileLocator,
    inventory: &mut ReviewInventory,
    file_digests: &mut HashMap<String, String>,
    notify: &ReviewNotify<'_>,
) -> Result<(), CaptureSubmissionError> {
    let artifact_id = super::legacy_capture_artifact_id(&locator.digest)?;
    let source_id = artifact_id.to_string();
    let Some(status_read) = wait_for_queue(notify.cancel, || {
        row_result(
            database.capture_submission(CaptureSubmissionSource::RecordedArtifact(artifact_id)),
        )
    })?
    else {
        return Ok(());
    };
    let Ok(status) = status_read else {
        let candidate = unavailable_file_candidate(&locator.path);
        publish(&candidate, notify);
        inventory.candidates.push(candidate);
        return Ok(());
    };
    if status.as_ref().is_some_and(valid_receipt) {
        return Ok(());
    }
    if receipt_authorizes_managed_file(database, &locator, notify)? {
        return Ok(());
    }
    let evidence = CaptureAttachments::default();
    let preview = if locator.bytes > cutout_core::MAX_CAPTURE_SUBMISSION_BYTES {
        Err(CaptureSubmissionBatchEligibility::TooLarge)
    } else {
        inspect_payload(&locator.path, CoreEncoding::Jsonl, &evidence)
            .map_err(|error| map_preview_error(&error))
    };
    let (summary, failure) = match preview {
        Ok(summary) => (Some(summary), None),
        Err(failure) => (None, Some(failure)),
    };
    let candidate = candidate_for_file(
        source_id.clone(),
        &locator.path,
        locator.bytes,
        &locator.digest,
        status.clone(),
        summary.as_ref(),
        failure,
    );
    let status_fingerprint = status_fingerprint(status.as_ref());
    inventory.sources.insert(
        source_id.clone(),
        PlannedSource::ManagedFile {
            path: locator.path.clone(),
            root: locator.root.clone(),
            fingerprint: locator.fingerprint,
            digest: locator.digest.clone(),
            bytes: locator.bytes,
            encoding: CoreEncoding::Jsonl,
            status_fingerprint,
            evidence_fingerprint: evidence_fingerprint(&evidence),
        },
    );
    inventory
        .managed_aliases
        .insert(source_id.clone(), vec![locator.clone()]);
    file_digests.insert(locator.digest, source_id.clone());
    inventory
        .source_indices
        .insert(source_id, inventory.candidates.len());
    publish(&candidate, notify);
    inventory.candidates.push(candidate);
    Ok(())
}

fn candidate_for_live(
    source_artifact_id: String,
    entry: &super::LiveCaptureHistoryEntry,
    status: Option<CaptureSubmissionStatus>,
    evidence: &CaptureAttachments,
    preview: Option<&ReviewedPayload>,
    failure: Option<CaptureSubmissionBatchEligibility>,
) -> CaptureSubmissionBatchCandidate {
    let origin = status.as_ref().map_or_else(
        || {
            entry
                .recording
                .as_ref()
                .map_or(CaptureSubmissionOrigin::Unknown, |recording| {
                    recording.origin.into()
                })
        },
        |status| status.metadata.origin,
    );
    let integrity = status.as_ref().map_or_else(
        || submission_integrity(entry.integrity),
        |status| status.metadata.integrity,
    );
    candidate_from_parts(
        CandidateMetadata {
            source_artifact_id,
            source_kind: CaptureSubmissionBatchSourceKind::LiveCapture,
            display_name: entry.platform_identifier.clone(),
            source_bytes: preview.map_or(entry.stored_bytes, |preview| preview.summary.bytes),
            origin,
            integrity,
        },
        evidence,
        preview,
        status,
        failure,
    )
}

fn candidate_for_imported(
    source_artifact_id: String,
    capture: &StoredPevcapCapture,
    status: Option<CaptureSubmissionStatus>,
    evidence: &CaptureAttachments,
    preview: Option<&ReviewedPayload>,
    failure: Option<CaptureSubmissionBatchEligibility>,
) -> CaptureSubmissionBatchCandidate {
    let origin = status.as_ref().map_or_else(
        || {
            capture
                .recording
                .as_ref()
                .map_or(CaptureSubmissionOrigin::Unknown, |recording| {
                    recording.origin.into()
                })
        },
        |status| status.metadata.origin,
    );
    let integrity = status
        .as_ref()
        .map_or(CaptureSubmissionIntegrity::Unknown, |status| {
            status.metadata.integrity
        });
    candidate_from_parts(
        CandidateMetadata {
            source_artifact_id,
            source_kind: CaptureSubmissionBatchSourceKind::RecordedArtifact,
            display_name: capture.recording.as_ref().map_or_else(
                || "Imported capture".to_owned(),
                |recording| recording.platform_identifier.clone(),
            ),
            source_bytes: capture.artifact_size,
            origin,
            integrity,
        },
        evidence,
        preview,
        status,
        failure,
    )
}

fn candidate_for_file(
    source_artifact_id: String,
    path: &Path,
    bytes: u64,
    digest: &str,
    status: Option<CaptureSubmissionStatus>,
    preview: Option<&ReviewedPayload>,
    failure: Option<CaptureSubmissionBatchEligibility>,
) -> CaptureSubmissionBatchCandidate {
    let evidence = CaptureAttachments::default();
    let mut candidate = candidate_from_parts(
        CandidateMetadata {
            source_artifact_id,
            source_kind: CaptureSubmissionBatchSourceKind::ManagedFile,
            display_name: path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("Managed capture")
                .to_owned(),
            source_bytes: bytes,
            origin: CaptureSubmissionOrigin::Unknown,
            integrity: CaptureSubmissionIntegrity::Unknown,
        },
        &evidence,
        preview,
        status,
        failure,
    );
    candidate.source_sha256 = Some(digest.to_owned());
    candidate
}

fn unavailable_candidate(
    source_artifact_id: &str,
    source_kind: CaptureSubmissionBatchSourceKind,
    display_name: &str,
    stored_bytes: u64,
) -> CaptureSubmissionBatchCandidate {
    CaptureSubmissionBatchCandidate {
        source_artifact_id: source_artifact_id.to_owned(),
        source_kind,
        display_name: display_name.to_owned(),
        eligibility: CaptureSubmissionBatchEligibility::Unavailable,
        source_sha256: None,
        source_bytes: stored_bytes,
        transfer_sha256: None,
        transfer_bytes: None,
        origin: CaptureSubmissionOrigin::Unknown,
        integrity: CaptureSubmissionIntegrity::Unknown,
        categories: None,
        evidence: None,
        status: None,
        skip_reason: Some(CaptureSubmissionBatchEligibility::Unavailable),
        alias_count: 0,
    }
}

fn unavailable_file_candidate(path: &Path) -> CaptureSubmissionBatchCandidate {
    let label = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("Managed capture")
        .to_owned();
    let source_artifact_id = format!(
        "unavailable-managed:{}",
        hex::encode(Sha256::digest(
            path.as_os_str().to_string_lossy().as_bytes()
        ))
    );
    CaptureSubmissionBatchCandidate {
        source_artifact_id,
        source_kind: CaptureSubmissionBatchSourceKind::ManagedFile,
        display_name: label,
        eligibility: CaptureSubmissionBatchEligibility::Unavailable,
        source_sha256: None,
        source_bytes: 0,
        transfer_sha256: None,
        transfer_bytes: None,
        origin: CaptureSubmissionOrigin::Unknown,
        integrity: CaptureSubmissionIntegrity::Unknown,
        categories: None,
        evidence: None,
        status: None,
        skip_reason: Some(CaptureSubmissionBatchEligibility::Unavailable),
        alias_count: 0,
    }
}

struct CandidateMetadata {
    source_artifact_id: String,
    source_kind: CaptureSubmissionBatchSourceKind,
    display_name: String,
    source_bytes: u64,
    origin: CaptureSubmissionOrigin,
    integrity: CaptureSubmissionIntegrity,
}

fn candidate_from_parts(
    metadata: CandidateMetadata,
    evidence: &CaptureAttachments,
    preview: Option<&ReviewedPayload>,
    status: Option<CaptureSubmissionStatus>,
    failure: Option<CaptureSubmissionBatchEligibility>,
) -> CaptureSubmissionBatchCandidate {
    let evidence_manifest = if let Some(reviewed) = preview {
        CaptureEvidenceManifest::new(
            reviewed.summary.sha256.clone(),
            reviewed.summary.bytes,
            evidence,
        )
        .ok()
    } else if evidence.is_empty() {
        None
    } else {
        // The note is already stored. Its size can be shown before the capture bytes are read.
        CaptureEvidenceManifest::new(String::new(), 0, evidence).ok()
    };
    let already_submitted = status.as_ref().is_some_and(valid_receipt);
    let eligibility = if already_submitted {
        CaptureSubmissionBatchEligibility::AlreadySubmitted
    } else if status
        .as_ref()
        .is_some_and(|status| !status.can_start_transfer())
    {
        CaptureSubmissionBatchEligibility::Unavailable
    } else {
        failure.unwrap_or(CaptureSubmissionBatchEligibility::Eligible)
    };
    let transfer_sha256 = status
        .as_ref()
        .map(|status| status.metadata.sha256.clone())
        .or_else(|| preview.map(|reviewed| reviewed.transfer_sha256.clone()));
    let transfer_bytes = status
        .as_ref()
        .map(|status| status.metadata.bytes)
        .or_else(|| preview.map(|reviewed| reviewed.transfer_bytes));
    let source_sha256 = preview.map(|reviewed| reviewed.summary.sha256.clone());
    let categories = if let Some(reviewed) = preview {
        let mut categories = reviewed.summary.categories;
        categories.notes |= !evidence.note.is_empty();
        Some(categories)
    } else if evidence.note.is_empty() {
        None
    } else {
        let categories = CaptureSubmissionCategories {
            notes: true,
            ..CaptureSubmissionCategories::default()
        };
        Some(categories)
    };
    CaptureSubmissionBatchCandidate {
        source_artifact_id: metadata.source_artifact_id,
        source_kind: metadata.source_kind,
        display_name: metadata.display_name,
        eligibility,
        source_sha256,
        source_bytes: metadata.source_bytes,
        transfer_sha256,
        transfer_bytes,
        origin: metadata.origin,
        integrity: metadata.integrity,
        categories,
        evidence: status
            .as_ref()
            .and_then(|status| status.metadata.evidence.clone())
            .or(evidence_manifest),
        status,
        skip_reason: (eligibility != CaptureSubmissionBatchEligibility::Eligible)
            .then_some(eligibility),
        alias_count: 0,
    }
}

fn submission_integrity(integrity: LiveCaptureIntegrity) -> CaptureSubmissionIntegrity {
    match integrity {
        LiveCaptureIntegrity::Complete => CaptureSubmissionIntegrity::Complete,
        LiveCaptureIntegrity::Incomplete { dropped_messages } => {
            CaptureSubmissionIntegrity::Incomplete { dropped_messages }
        }
        LiveCaptureIntegrity::Unknown => CaptureSubmissionIntegrity::Unknown,
    }
}

fn valid_receipt(status: &CaptureSubmissionStatus) -> bool {
    super::status_has_valid_receipt(status)
}

fn sha256_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn map_preview_error(error: &CaptureSubmissionError) -> CaptureSubmissionBatchEligibility {
    match error {
        CaptureSubmissionError::TooLarge => CaptureSubmissionBatchEligibility::TooLarge,
        CaptureSubmissionError::NotFinished => CaptureSubmissionBatchEligibility::Empty,
        CaptureSubmissionError::NotFound | CaptureSubmissionError::ProvenanceUnavailable => {
            CaptureSubmissionBatchEligibility::Unavailable
        }
        CaptureSubmissionError::InvalidCapture | CaptureSubmissionError::InvalidEvidence(_) => {
            CaptureSubmissionBatchEligibility::Corrupt
        }
        CaptureSubmissionError::AlreadyReceipted => {
            CaptureSubmissionBatchEligibility::AlreadySubmitted
        }
        CaptureSubmissionError::WrongAccount
        | CaptureSubmissionError::InvalidState
        | CaptureSubmissionError::Storage(_) => CaptureSubmissionBatchEligibility::Unavailable,
    }
}

fn read_live_preview(
    database: &RideDatabase,
    id: LiveCaptureId,
    evidence: &CaptureAttachments,
    should_pause: &mut dyn FnMut() -> bool,
) -> Result<PreviewBody, CaptureSubmissionError> {
    let directory = tempfile::tempdir().map_err(super::StorageError::from)?;
    let path = directory.path().join("review.jsonl");
    let exported = database
        .export_live_capture_pausing(id, &path, should_pause)
        .map_err(|_| CaptureSubmissionError::NotFound)?;
    let Some(_) = exported else {
        return Ok(PreviewBody::Paused);
    };
    if should_pause() {
        return Ok(PreviewBody::Paused);
    }
    Ok(PreviewBody::Ready(inspect_payload(
        &path,
        CoreEncoding::Jsonl,
        evidence,
    )?))
}

fn read_canonical_preview(
    database: &RideDatabase,
    digest: &str,
    expected_bytes: u64,
    encoding: PevcapEncoding,
    evidence: &CaptureAttachments,
    should_pause: &mut dyn FnMut() -> bool,
) -> Result<PreviewBody, CaptureSubmissionError> {
    let directory = tempfile::tempdir().map_err(super::StorageError::from)?;
    let path = directory.path().join("review.pevcap");
    let exported = database.export_pevcap_capture_pausing(digest, &path, should_pause)?;
    let Some(_) = exported else {
        return Ok(PreviewBody::Paused);
    };
    if should_pause() {
        return Ok(PreviewBody::Paused);
    }
    let reviewed = inspect_payload(&path, encoding, evidence)?;
    if reviewed.summary.bytes != expected_bytes || reviewed.summary.sha256 != digest {
        return Err(CaptureSubmissionError::InvalidCapture);
    }
    Ok(PreviewBody::Ready(reviewed))
}

#[allow(dead_code, reason = "retained for deferred capture preview path")]
fn preview_live_capture(
    database: &RideDatabase,
    id: LiveCaptureId,
    evidence: &CaptureAttachments,
) -> Result<ReviewedPayload, CaptureSubmissionError> {
    let directory = tempfile::tempdir().map_err(super::StorageError::from)?;
    let path = directory.path().join("review.jsonl");
    database
        .export_live_capture(id, &path)
        .map_err(|_| CaptureSubmissionError::NotFound)?;
    inspect_payload(&path, CoreEncoding::Jsonl, evidence)
}

#[allow(dead_code, reason = "retained for deferred capture preview path")]
fn preview_canonical_capture(
    database: &RideDatabase,
    digest: &str,
    expected_bytes: u64,
    encoding: PevcapEncoding,
    evidence: &CaptureAttachments,
) -> Result<ReviewedPayload, CaptureSubmissionError> {
    let directory = tempfile::tempdir().map_err(super::StorageError::from)?;
    let path = directory.path().join("review.pevcap");
    database.export_pevcap_capture(digest, &path)?;
    let reviewed = inspect_payload(&path, encoding, evidence)?;
    if reviewed.summary.bytes != expected_bytes || reviewed.summary.sha256 != digest {
        return Err(CaptureSubmissionError::InvalidCapture);
    }
    Ok(reviewed)
}

#[derive(Clone, Debug)]
struct ReviewedPayload {
    summary: CaptureSubmissionPayloadSummary,
    transfer_sha256: String,
    transfer_bytes: u64,
}

fn inspect_payload(
    path: &Path,
    encoding: CoreEncoding,
    evidence: &CaptureAttachments,
) -> Result<ReviewedPayload, CaptureSubmissionError> {
    evidence.validate()?;
    let summary = validate_capture_submission(
        File::open(path).map_err(super::StorageError::from)?,
        encoding,
    )
    .map_err(|_| CaptureSubmissionError::InvalidCapture)?;
    let evidence_json = if evidence.is_empty() {
        None
    } else {
        Some(serde_json::to_vec(evidence).map_err(|_| CaptureSubmissionError::InvalidCapture)?)
    };
    let mut digest = Sha256::new();
    let mut file = File::open(path).map_err(super::StorageError::from)?;
    let mut buffer = vec![0; FILE_HASH_CHUNK_BYTES];
    let mut bytes = 0_u64;
    loop {
        let count = file.read(&mut buffer).map_err(super::StorageError::from)?;
        if count == 0 {
            break;
        }
        bytes = bytes
            .checked_add(u64::try_from(count).map_err(|_| CaptureSubmissionError::InvalidCapture)?)
            .ok_or(CaptureSubmissionError::InvalidCapture)?;
        digest.update(&buffer[..count]);
    }
    if bytes != summary.bytes || hex::encode(digest.clone().finalize()) != summary.sha256 {
        return Err(CaptureSubmissionError::InvalidCapture);
    }
    let transfer_bytes = checked_transfer_size(
        bytes,
        evidence_json.as_ref().map_or(0, |json| json.len() as u64),
    )?;
    if let Some(json) = evidence_json {
        digest.update(json);
    }
    Ok(ReviewedPayload {
        summary,
        transfer_sha256: hex::encode(digest.finalize()),
        transfer_bytes,
    })
}

fn checked_transfer_size(
    source_bytes: u64,
    evidence_bytes: u64,
) -> Result<u64, CaptureSubmissionError> {
    let transfer_bytes = source_bytes
        .checked_add(evidence_bytes)
        .ok_or(CaptureSubmissionError::TooLarge)?;
    if transfer_bytes > cutout_core::MAX_CAPTURE_SUBMISSION_BYTES {
        return Err(CaptureSubmissionError::TooLarge);
    }
    Ok(transfer_bytes)
}

fn validated_root(path: &Path) -> Result<Option<(PathBuf, bool)>, CaptureSubmissionError> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(super::StorageError::from(error).into()),
    };
    if !metadata.file_type().is_dir() || metadata.file_type().is_symlink() {
        return Ok(None);
    }
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    let is_export_root = match name {
        "CaptureExports" | "diagnostic-exports" => true,
        "Documents" | "DiagnosticCaptures" => false,
        _ => return Ok(None),
    };
    let Ok(canonical) = fs::canonicalize(path) else {
        return Ok(None);
    };
    Ok(Some((canonical, is_export_root)))
}

fn hash_file(file: &mut File, expected_bytes: u64) -> Result<String, std::io::Error> {
    let mut digest = Sha256::new();
    let mut buffer = vec![0; FILE_HASH_CHUNK_BYTES];
    let mut bytes = 0_u64;
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        bytes = bytes.saturating_add(u64::try_from(count).unwrap_or(u64::MAX));
        digest.update(&buffer[..count]);
    }
    if bytes != expected_bytes {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "managed capture changed while hashing",
        ));
    }
    Ok(hex::encode(digest.finalize()))
}

fn file_path_still_matches(
    path: &Path,
    file: &File,
    fingerprint: normalization::FileFingerprint,
) -> Result<bool, CaptureSubmissionError> {
    let descriptor = file.metadata().map_err(super::StorageError::from)?;
    let path_metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(super::StorageError::from(error).into()),
    };
    Ok(path_metadata.file_type().is_file()
        && !path_metadata.file_type().is_symlink()
        && normalization::same_file_identity(
            fingerprint,
            normalization::FileFingerprint::from_metadata(&descriptor),
        )
        && normalization::same_file_identity(
            fingerprint,
            normalization::FileFingerprint::from_metadata(&path_metadata),
        ))
}

fn status_fingerprint(status: Option<&CaptureSubmissionStatus>) -> Option<String> {
    status
        .and_then(|status| serde_json::to_vec(status).ok())
        .map(|bytes| hex::encode(Sha256::digest(bytes)))
}

fn evidence_fingerprint(evidence: &CaptureAttachments) -> String {
    serde_json::to_vec(evidence).map_or_else(
        |_| String::new(),
        |bytes| hex::encode(Sha256::digest(bytes)),
    )
}

struct BatchSender<'a, T> {
    database: &'a RideDatabase,
    plan: &'a CaptureSubmissionBatchPlan,
    account_id: &'a str,
    token: &'a str,
    transport: &'a T,
    progress: CaptureSubmissionBatchProgressCallback,
    total: usize,
    /// 1-based index of the source currently being admitted.
    position: usize,
    summary: CaptureSubmissionBatchSummary,
}

impl<'a, T: CaptureSubmissionTransport> BatchSender<'a, T> {
    fn new(
        database: &'a RideDatabase,
        plan: &'a CaptureSubmissionBatchPlan,
        account_id: &'a str,
        token: &'a str,
        transport: &'a T,
        progress: CaptureSubmissionBatchProgressCallback,
    ) -> Self {
        Self {
            database,
            plan,
            account_id,
            token,
            transport,
            progress,
            total: 0,
            position: 0,
            summary: CaptureSubmissionBatchSummary::default(),
        }
    }

    fn emit(
        &self,
        source_id: &str,
        phase: CaptureSubmissionBatchItemPhase,
        status: Option<CaptureSubmissionStatus>,
        reason: Option<CaptureSubmissionBatchEligibility>,
    ) {
        (self.progress)(CaptureSubmissionBatchProgress {
            source_artifact_id: source_id.to_owned(),
            phase,
            operation_id: status.as_ref().map(|status| status.operation_id.clone()),
            status,
            reason,
            total: self.total,
            sent: self.summary.sent,
            cleaned: self.summary.cleaned,
            failed: self.summary.failed,
            skipped: self.summary.skipped,
            cancelled: self.summary.cancelled,
            current: self.position,
            bytes_sent: None,
            total_bytes: None,
        });
    }

    fn cancel_remaining(&mut self, source_ids: &[String]) {
        for source_id in source_ids {
            self.position = self.position.saturating_add(1);
            self.summary.cancelled += 1;
            self.emit(
                source_id,
                CaptureSubmissionBatchItemPhase::Cancelled,
                None,
                None,
            );
        }
    }

    fn mark_failed(&mut self, source_id: &str, status: Option<CaptureSubmissionStatus>) {
        self.summary.failed += 1;
        self.summary
            .failed_source_artifact_ids
            .push(source_id.to_owned());
        self.emit(
            source_id,
            CaptureSubmissionBatchItemPhase::Failed,
            status,
            Some(CaptureSubmissionBatchEligibility::Unavailable),
        );
    }

    fn handle_already_submitted(&mut self, source_id: &str) {
        let status = candidate_source(self.plan, source_id)
            .and_then(|source| self.database.capture_submission(source).ok().flatten());
        if !status.as_ref().is_some_and(valid_receipt) {
            self.mark_failed(source_id, status);
            return;
        }
        let Some(status) = status else {
            self.mark_failed(source_id, None);
            return;
        };
        let file_cleaned =
            remove_managed_file_after_receipt(self.database, self.plan, source_id, Some(&status));
        self.summary.sent += 1;
        self.finish_receipted_item(source_id, status, file_cleaned);
    }

    fn finish_receipted_item(
        &mut self,
        source_id: &str,
        status: CaptureSubmissionStatus,
        file_cleaned: bool,
    ) {
        if status.local_payload_state == CaptureSubmissionLocalPayloadState::Removed && file_cleaned
        {
            self.summary.cleaned += 1;
            self.emit(
                source_id,
                CaptureSubmissionBatchItemPhase::Cleaned,
                Some(status),
                None,
            );
        } else {
            self.summary
                .pending_cleanup_source_artifact_ids
                .push(source_id.to_owned());
            self.emit(
                source_id,
                CaptureSubmissionBatchItemPhase::Sent,
                Some(status),
                Some(CaptureSubmissionBatchEligibility::AlreadySubmitted),
            );
        }
    }

    fn send_success(&mut self, source_id: &str, status: CaptureSubmissionStatus) {
        self.summary.sent += 1;
        let file_cleaned =
            remove_managed_file_after_receipt(self.database, self.plan, source_id, Some(&status));
        self.retire_duplicate_managed_files(&status);
        self.finish_receipted_item(source_id, status, file_cleaned);
    }

    /// A Documents export of a capture is not hashed during review. Once this
    /// receipt exists, that file is the same bytes and can be removed.
    fn retire_duplicate_managed_files(&self, status: &CaptureSubmissionStatus) {
        let mut digests = vec![status.metadata.sha256.as_str()];
        if let Some(evidence) = &status.metadata.evidence {
            digests.push(evidence.capture_sha256.as_str());
        }
        if let Some(source_sha256) = status.metadata.provenance.source_sha256.as_deref() {
            digests.push(source_sha256);
        }
        for source in self.plan.sources.values() {
            let PlannedSource::ManagedFile {
                path,
                root,
                digest,
                bytes,
                ..
            } = source
            else {
                continue;
            };
            if !digests.contains(&digest.as_str()) {
                continue;
            }
            let _ = super::super::capture_file_dedup::remove_managed_original_after_receipt(
                self.database,
                root,
                path,
                digest,
                *bytes,
            );
        }
    }

    fn wait_for_budget(&self) {
        // Persistence tests poll once. The installed app waits out the service budget
        // and still notices Stop about once a second.
        if cfg!(test) {
            return;
        }
        for _ in 0..60 {
            if self.plan.cancelled.load(Ordering::Acquire) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
    }

    async fn send_one(&mut self, source_id: &str, candidate: &CaptureSubmissionBatchCandidate) {
        if candidate.eligibility == CaptureSubmissionBatchEligibility::AlreadySubmitted {
            self.handle_already_submitted(source_id);
            return;
        }
        if candidate.eligibility != CaptureSubmissionBatchEligibility::Eligible {
            self.summary.skipped += 1;
            self.emit(
                source_id,
                CaptureSubmissionBatchItemPhase::Skipped,
                candidate.status.clone(),
                candidate.skip_reason,
            );
            return;
        }
        if let Some(PlannedSource::ManagedFile {
            path,
            root,
            digest,
            bytes,
            ..
        }) = self.plan.sources.get(source_id)
            && self
                .database
                .digest_has_valid_receipt(digest)
                .unwrap_or(false)
        {
            let _ = super::super::capture_file_dedup::remove_managed_original_after_receipt(
                self.database,
                root,
                path,
                digest,
                *bytes,
            );
            self.summary.skipped += 1;
            self.emit(
                source_id,
                CaptureSubmissionBatchItemPhase::Skipped,
                None,
                Some(CaptureSubmissionBatchEligibility::AlreadySubmitted),
            );
            return;
        }
        self.emit(
            source_id,
            CaptureSubmissionBatchItemPhase::Current,
            candidate.status.clone(),
            None,
        );
        let mut operation_id: Option<String> = None;
        loop {
            if operation_id.is_some() && self.plan.cancelled.load(Ordering::Acquire) {
                return;
            }
            let result = if let Some(id) = operation_id.clone() {
                self.retry_throttled_send(source_id, &id).await
            } else {
                prepare_and_send_one(self, source_id, candidate).await
            };
            match result {
                Ok(status) if valid_receipt(&status) => {
                    self.send_success(source_id, status);
                    return;
                }
                Ok(status) if status.failure == Some(CaptureSubmissionTransferError::Throttled) => {
                    operation_id = Some(status.operation_id.clone());
                    self.emit(
                        source_id,
                        CaptureSubmissionBatchItemPhase::Current,
                        Some(status),
                        None,
                    );
                    self.wait_for_budget();
                }
                Ok(status) => {
                    self.mark_failed(source_id, Some(status));
                    return;
                }
                Err(CaptureSubmissionError::AlreadyReceipted) => {
                    self.summary.skipped += 1;
                    self.emit(
                        source_id,
                        CaptureSubmissionBatchItemPhase::Skipped,
                        None,
                        Some(CaptureSubmissionBatchEligibility::AlreadySubmitted),
                    );
                    return;
                }
                Err(_) => {
                    let status = candidate_source(self.plan, source_id)
                        .and_then(|source| self.database.capture_submission(source).ok().flatten());
                    self.mark_failed(source_id, status);
                    return;
                }
            }
        }
    }

    async fn retry_throttled_send(
        &self,
        source_id: &str,
        operation_id: &str,
    ) -> Result<CaptureSubmissionStatus, CaptureSubmissionError> {
        let progress = BatchProgressEmitter {
            callback: Arc::clone(&self.progress),
            source_artifact_id: source_id.to_owned(),
            total: self.total,
            position: self.position,
            summary: self.summary.clone(),
        };
        self.database
            .send_capture_submission_with_progress(
                operation_id,
                self.account_id,
                self.token,
                self.transport,
                Arc::new(move |send_progress| progress.emit_upload(&send_progress)),
            )
            .await
    }
}

async fn send_selected<T: CaptureSubmissionTransport>(
    mut sender: BatchSender<'_, T>,
    selected_source_artifact_ids: &[String],
) -> Result<CaptureSubmissionBatchSummary, CaptureSubmissionError> {
    if sender.database.path.as_ref() != &sender.plan.database_path {
        return Err(CaptureSubmissionError::InvalidState);
    }
    sender
        .plan
        .running
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .map_err(|_| CaptureSubmissionError::InvalidState)?;
    let _run_guard = BatchRunGuard(Arc::clone(&sender.plan.running));
    let candidates = sender
        .plan
        .candidates
        .iter()
        .map(|candidate| (candidate.source_artifact_id.as_str(), candidate))
        .collect::<HashMap<_, _>>();
    let mut seen = HashSet::new();
    if selected_source_artifact_ids
        .iter()
        .any(|id| !candidates.contains_key(id.as_str()) || !seen.insert(id.as_str()))
    {
        return Err(CaptureSubmissionError::InvalidState);
    }
    let mut selected = sender
        .plan
        .candidates
        .iter()
        .filter(|candidate| seen.contains(candidate.source_artifact_id.as_str()))
        .map(|candidate| candidate.source_artifact_id.clone())
        .collect::<Vec<_>>();
    // Stored captures go out before a loose file of the same bytes, so the
    // file is recognized from the receipt instead of being parsed and uploaded.
    selected.sort_by_key(|id| match sender.plan.sources.get(id) {
        Some(PlannedSource::ManagedFile { .. }) => 1_u8,
        _ => 0_u8,
    });
    sender.total = selected.len();
    let mut index = 0;
    while index < selected.len() {
        if sender.plan.cancelled.load(Ordering::Acquire) {
            sender.cancel_remaining(&selected[index..]);
            break;
        }
        let source_id = &selected[index];
        sender.position = index + 1;
        sender
            .send_one(source_id, candidates[source_id.as_str()])
            .await;
        index += 1;
    }
    Ok(sender.summary)
}

struct BatchRunGuard(Arc<AtomicBool>);

impl Drop for BatchRunGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

async fn prepare_and_send_one<T: CaptureSubmissionTransport>(
    sender: &BatchSender<'_, T>,
    source_id: &str,
    candidate: &CaptureSubmissionBatchCandidate,
) -> Result<CaptureSubmissionStatus, CaptureSubmissionError> {
    let prepared = prepare_planned_source(sender, source_id, candidate)?;
    let operation_id = prepared.operation_id.clone();
    let progress = BatchProgressEmitter {
        callback: Arc::clone(&sender.progress),
        source_artifact_id: source_id.to_owned(),
        total: sender.total,
        position: sender.position,
        summary: sender.summary.clone(),
    };
    sender
        .database
        .send_capture_submission_with_progress(
            &operation_id,
            sender.account_id,
            sender.token,
            sender.transport,
            Arc::new(move |send_progress| progress.emit_upload(&send_progress)),
        )
        .await
}

fn prepare_planned_source<T: CaptureSubmissionTransport>(
    sender: &BatchSender<'_, T>,
    source_id: &str,
    candidate: &CaptureSubmissionBatchCandidate,
) -> Result<CaptureSubmissionStatus, CaptureSubmissionError> {
    let database = sender.database;
    let plan = sender.plan;
    let planned = plan
        .sources
        .get(source_id)
        .ok_or(CaptureSubmissionError::InvalidState)?;
    let source = candidate_source(plan, source_id).ok_or(CaptureSubmissionError::InvalidState)?;
    let current_status = database.capture_submission(source)?;
    if status_fingerprint(current_status.as_ref()) != planned_status_fingerprint(planned) {
        return Err(CaptureSubmissionError::InvalidCapture);
    }
    let external_evidence_unavailable = match planned {
        PlannedSource::ManagedFile { .. } => true,
        PlannedSource::LiveCapture { .. }
        | PlannedSource::RecordedArtifact { .. }
        | PlannedSource::CanonicalCapture { .. } => false,
    };
    let current_evidence = if external_evidence_unavailable {
        CaptureAttachments::default()
    } else {
        database.capture_evidence(source)?
    };
    if evidence_fingerprint(&current_evidence) != planned_evidence_fingerprint(planned) {
        return Err(CaptureSubmissionError::InvalidCapture);
    }
    let prepared = match planned {
        PlannedSource::LiveCapture { id, .. } => {
            database.prepare_capture_submission(CaptureSubmissionSource::LiveCapture(*id))?
        }
        PlannedSource::RecordedArtifact { locator, .. }
        | PlannedSource::CanonicalCapture { locator, .. } => {
            database.prepare_capture_submission(*locator)?
        }
        PlannedSource::ManagedFile {
            path,
            root,
            fingerprint,
            digest,
            bytes,
            encoding,
            ..
        } => {
            let metadata = fs::symlink_metadata(path).map_err(super::StorageError::from)?;
            if !metadata.file_type().is_file()
                || metadata.file_type().is_symlink()
                || !normalization::same_file_identity(
                    *fingerprint,
                    normalization::FileFingerprint::from_metadata(&metadata),
                )
                || !path.starts_with(root)
            {
                return Err(CaptureSubmissionError::InvalidCapture);
            }
            let mut file = File::open(path).map_err(super::StorageError::from)?;
            if hash_file(&mut file, *bytes).map_err(super::StorageError::from)? != *digest
                || !file_path_still_matches(path, &file, *fingerprint)?
            {
                return Err(CaptureSubmissionError::InvalidCapture);
            }
            database.prepare_legacy_capture_submission(path, digest, *encoding)?
        }
    };
    validate_transfer_snapshot(candidate, &prepared)?;
    Ok(prepared)
}

fn validate_transfer_snapshot(
    candidate: &CaptureSubmissionBatchCandidate,
    prepared: &CaptureSubmissionStatus,
) -> Result<(), CaptureSubmissionError> {
    let digest_matches = candidate
        .transfer_sha256
        .as_ref()
        .is_none_or(|digest| digest == &prepared.metadata.sha256);
    let bytes_match = candidate
        .transfer_bytes
        .is_none_or(|bytes| bytes == prepared.metadata.bytes);
    if digest_matches && bytes_match {
        Ok(())
    } else {
        Err(CaptureSubmissionError::InvalidCapture)
    }
}

fn candidate_source(
    plan: &CaptureSubmissionBatchPlan,
    source_id: &str,
) -> Option<CaptureSubmissionSource> {
    match plan.sources.get(source_id)? {
        PlannedSource::LiveCapture { id, .. } => Some(CaptureSubmissionSource::LiveCapture(*id)),
        PlannedSource::RecordedArtifact { locator, .. }
        | PlannedSource::CanonicalCapture { locator, .. } => Some(*locator),
        PlannedSource::ManagedFile { .. } => CaptureArtifactId::parse(source_id)
            .ok()
            .map(CaptureSubmissionSource::RecordedArtifact),
    }
}

fn remove_managed_file_after_receipt(
    database: &RideDatabase,
    plan: &CaptureSubmissionBatchPlan,
    source_id: &str,
    status: Option<&CaptureSubmissionStatus>,
) -> bool {
    let Some(status) = status.filter(|status| valid_receipt(status)) else {
        return false;
    };
    if plan
        .managed_aliases
        .get(source_id)
        .is_none_or(Vec::is_empty)
    {
        return true;
    }
    if !plan.sources.contains_key(source_id) {
        return false;
    }
    let source_digest = status
        .metadata
        .provenance
        .source_sha256
        .as_deref()
        .or_else(|| {
            status
                .metadata
                .evidence
                .as_ref()
                .map(|manifest| manifest.capture_sha256.as_str())
        })
        .or_else(|| {
            (status.metadata.provenance.transformation
                == cutout_core::CaptureSubmissionTransformation::DatabaseExportMusicExcluded)
                .then_some(status.metadata.sha256.as_str())
        });
    let mut cleaned = true;
    for alias in plan.managed_aliases.get(source_id).into_iter().flatten() {
        if !alias.path.starts_with(&alias.root) || source_digest != Some(alias.digest.as_str()) {
            cleaned = false;
            continue;
        }
        let metadata = match fs::symlink_metadata(&alias.path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => {
                cleaned = false;
                continue;
            }
        };
        if !metadata.file_type().is_file()
            || metadata.file_type().is_symlink()
            || !normalization::same_file_identity(
                alias.fingerprint,
                normalization::FileFingerprint::from_metadata(&metadata),
            )
        {
            cleaned = false;
            continue;
        }
        match super::super::capture_file_dedup::remove_managed_original_after_receipt(
            database,
            &alias.root,
            &alias.path,
            &alias.digest,
            alias.bytes,
        ) {
            Ok(removed) => cleaned &= removed,
            Err(_) => cleaned = false,
        }
    }
    cleaned
}

fn planned_status_fingerprint(source: &PlannedSource) -> Option<String> {
    match source {
        PlannedSource::LiveCapture {
            status_fingerprint, ..
        }
        | PlannedSource::RecordedArtifact {
            status_fingerprint, ..
        }
        | PlannedSource::CanonicalCapture {
            status_fingerprint, ..
        }
        | PlannedSource::ManagedFile {
            status_fingerprint, ..
        } => status_fingerprint.clone(),
    }
}

fn planned_evidence_fingerprint(source: &PlannedSource) -> String {
    match source {
        PlannedSource::LiveCapture {
            evidence_fingerprint,
            ..
        }
        | PlannedSource::RecordedArtifact {
            evidence_fingerprint,
            ..
        }
        | PlannedSource::CanonicalCapture {
            evidence_fingerprint,
            ..
        }
        | PlannedSource::ManagedFile {
            evidence_fingerprint,
            ..
        } => evidence_fingerprint.clone(),
    }
}

struct BatchProgressEmitter {
    callback: CaptureSubmissionBatchProgressCallback,
    source_artifact_id: String,
    total: usize,
    position: usize,
    summary: CaptureSubmissionBatchSummary,
}

impl BatchProgressEmitter {
    fn emit_upload(&self, progress: &CaptureSubmissionProgress) {
        (self.callback)(CaptureSubmissionBatchProgress {
            source_artifact_id: self.source_artifact_id.clone(),
            phase: CaptureSubmissionBatchItemPhase::Current,
            operation_id: Some(progress.operation_id.clone()),
            status: None,
            reason: None,
            total: self.total,
            sent: self.summary.sent,
            cleaned: self.summary.cleaned,
            failed: self.summary.failed,
            skipped: self.summary.skipped,
            cancelled: self.summary.cancelled,
            current: self.position,
            bytes_sent: Some(progress.bytes_sent),
            total_bytes: Some(progress.total_bytes),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::*;
    use crate::capture_writer::{LIVE_CAPTURE_EXPORT_PAGE_SIZE, LIVE_EXPORT_PAGES_READ};
    use crate::{CaptureMetadata, CaptureWriteOutcome, CaptureWriter, CaptureWriterFinish};
    use cutout_core::{
        CaptureOrigin, GattChannel, MonotonicTimestamp, PevcapRecord, WallClockUnixTimestamp,
    };
    use rusqlite::Connection;
    use std::{
        future::Future,
        io::Read,
        path::Path,
        sync::{
            Arc, Mutex,
            atomic::{AtomicBool, AtomicUsize, Ordering},
        },
        task::{Context, Poll, Waker},
    };

    const ACCOUNT: &str = "3a61d30c-669a-4a98-8b76-ddbb2b766e14";

    fn ready<F: Future>(future: F) -> F::Output {
        let waker = Waker::noop();
        let mut context = Context::from_waker(waker);
        match Box::pin(future).as_mut().poll(&mut context) {
            Poll::Ready(value) => value,
            Poll::Pending => panic!("test transport unexpectedly pending"),
        }
    }

    fn finished_capture(database: &RideDatabase, directory: &Path, byte: u8) -> LiveCaptureId {
        let writer = CaptureWriter::start_with_database(
            directory.join(format!("capture-{byte}.jsonl")),
            WallClockUnixTimestamp::new(1_700_000_000_000 + u64::from(byte)),
            "unknown-device",
            None,
            &CaptureMetadata {
                advertised_services: vec![],
                gatt_fingerprints: vec![],
                resolved_identity: None,
                annotations: vec![],
            },
            database.clone(),
        )
        .unwrap();
        assert_eq!(
            writer.try_send_record(PevcapRecord::inbound_notification(
                MonotonicTimestamp::new(1),
                GattChannel::from_bytes([0x11; 16]),
                GattChannel::from_bytes([0x22; 16]),
                vec![byte],
            )),
            CaptureWriteOutcome::Accepted,
        );
        let CaptureWriterFinish::DatabaseFinished {
            live_capture_id,
            receipt,
            ..
        } = writer.finish_without_export().unwrap()
        else {
            panic!("database completion required");
        };
        database
            .retain_finished_database_capture(
                &receipt,
                CaptureOrigin::Manual,
                None,
                WallClockUnixTimestamp::new(1_700_000_001_000),
            )
            .unwrap();
        live_capture_id
    }

    fn finished_capture_with_events(
        database: &RideDatabase,
        directory: &Path,
        byte: u8,
        events: u32,
    ) -> LiveCaptureId {
        let writer = CaptureWriter::start_with_database(
            directory.join(format!("capture-{byte}-{events}.jsonl")),
            WallClockUnixTimestamp::new(1_700_000_000_000 + u64::from(byte)),
            "unknown-device",
            None,
            &CaptureMetadata {
                advertised_services: vec![],
                gatt_fingerprints: vec![],
                resolved_identity: None,
                annotations: vec![],
            },
            database.clone(),
        )
        .unwrap();
        for index in 0..events {
            assert_eq!(
                writer.try_send_record(PevcapRecord::inbound_notification(
                    MonotonicTimestamp::new(u64::from(index) + 1),
                    GattChannel::from_bytes([0x11; 16]),
                    GattChannel::from_bytes([0x22; 16]),
                    vec![byte],
                )),
                CaptureWriteOutcome::Accepted,
            );
        }
        let CaptureWriterFinish::DatabaseFinished {
            live_capture_id,
            receipt,
            ..
        } = writer.finish_without_export().unwrap()
        else {
            panic!("database completion required");
        };
        database
            .retain_finished_database_capture(
                &receipt,
                CaptureOrigin::Manual,
                None,
                WallClockUnixTimestamp::new(1_700_000_001_000),
            )
            .unwrap();
        live_capture_id
    }

    fn finished_capture_without_provenance(
        database: &RideDatabase,
        directory: &Path,
        byte: u8,
    ) -> (LiveCaptureId, Box<crate::SavedDatabaseCapture>) {
        let writer = CaptureWriter::start_with_database(
            directory.join(format!("capture-unpublished-{byte}.jsonl")),
            WallClockUnixTimestamp::new(1_700_000_100_000 + u64::from(byte)),
            "unknown-device",
            None,
            &CaptureMetadata {
                advertised_services: vec![],
                gatt_fingerprints: vec![],
                resolved_identity: None,
                annotations: vec![],
            },
            database.clone(),
        )
        .unwrap();
        assert_eq!(
            writer.try_send_record(PevcapRecord::inbound_notification(
                MonotonicTimestamp::new(1),
                GattChannel::from_bytes([0x11; 16]),
                GattChannel::from_bytes([0x22; 16]),
                vec![byte],
            )),
            CaptureWriteOutcome::Accepted,
        );
        let CaptureWriterFinish::DatabaseFinished {
            live_capture_id,
            receipt,
            ..
        } = writer.finish_without_export().unwrap()
        else {
            panic!("database completion required");
        };
        (live_capture_id, receipt)
    }

    #[derive(Default)]
    struct BatchTransport {
        uploads: AtomicUsize,
        fail_next: Mutex<bool>,
        throttle_once: AtomicBool,
        invalid_receipt: AtomicBool,
        deletes: AtomicUsize,
        after_upload: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    }

    impl CaptureSubmissionTransport for BatchTransport {
        fn upload<'a>(
            &'a self,
            operation_id: &'a str,
            _token: &'a str,
            metadata: &'a CaptureSubmissionMetadata,
            mut payload: CaptureSubmissionPayload,
        ) -> CaptureSubmissionFuture<'a, CaptureSubmissionReceipt> {
            Box::pin(async move {
                let mut bytes = Vec::new();
                payload
                    .read_to_end(&mut bytes)
                    .map_err(|_| CaptureSubmissionTransferError::InvalidCapture)?;
                if bytes.len() as u64 != metadata.bytes {
                    return Err(CaptureSubmissionTransferError::InvalidCapture);
                }
                self.uploads.fetch_add(1, Ordering::AcqRel);
                if self.throttle_once.swap(false, Ordering::AcqRel) {
                    return Err(CaptureSubmissionTransferError::Throttled);
                }
                if std::mem::take(&mut *self.fail_next.lock().unwrap()) {
                    return Err(CaptureSubmissionTransferError::Network);
                }
                if let Some(after_upload) = self.after_upload.lock().unwrap().take() {
                    after_upload();
                }
                let mut receipt = CaptureSubmissionReceipt {
                    operation_id: operation_id.to_owned(),
                    sha256: metadata.sha256.clone(),
                    bytes: metadata.bytes,
                    received_at_milliseconds: 1_700_000_002_000,
                };
                if self.invalid_receipt.load(Ordering::Acquire) {
                    receipt.sha256 = "0".repeat(64);
                }
                Ok(receipt)
            })
        }

        fn receipt<'a>(
            &'a self,
            _operation_id: &'a str,
            _token: &'a str,
        ) -> CaptureSubmissionFuture<'a, Option<CaptureSubmissionReceipt>> {
            Box::pin(async { Ok(None) })
        }

        fn delete<'a>(
            &'a self,
            _operation_id: &'a str,
            _token: &'a str,
        ) -> CaptureSubmissionFuture<'a, ()> {
            Box::pin(async move {
                self.deletes.fetch_add(1, Ordering::AcqRel);
                Ok(())
            })
        }
    }

    #[test]
    fn review_lists_captures_before_reading_their_payloads() {
        let directory = tempfile::tempdir().unwrap();
        let database = RideDatabase::open(&directory.path().join("ride.sqlite")).unwrap();
        finished_capture(&database, directory.path(), 7);
        let seen = Mutex::new(Vec::new());
        let plan = database
            .review_capture_submission_batch_with_updates(
                &[],
                Arc::new(AtomicBool::new(false)),
                &|candidate| seen.lock().unwrap().push(candidate.eligibility),
            )
            .unwrap();
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            &[CaptureSubmissionBatchEligibility::Eligible]
        );
        let candidate = plan.candidates().first().expect("reviewed capture");
        assert_eq!(
            candidate.eligibility,
            CaptureSubmissionBatchEligibility::Eligible
        );
        assert!(candidate.transfer_sha256.is_none());
        assert!(candidate.source_bytes > 0);
        database.shutdown().unwrap();
    }

    #[test]
    fn review_keeps_going_when_a_stored_header_cannot_be_read() {
        let directory = tempfile::tempdir().unwrap();
        let database = RideDatabase::open(&directory.path().join("ride.sqlite")).unwrap();
        finished_capture(&database, directory.path(), 9);
        let unreadable = database
            .begin_live_capture(b"{}".to_vec(), 1_700_000_300_000)
            .unwrap();
        database
            .finish_live_capture(unreadable, 1_700_000_300_001)
            .unwrap();
        let plan = database.review_capture_submission_batch(&[]).unwrap();
        let candidates = plan.candidates();
        assert!(candidates.iter().any(|candidate| {
            candidate.eligibility == CaptureSubmissionBatchEligibility::Eligible
                && candidate.transfer_sha256.is_none()
        }));
        assert!(candidates.iter().any(|candidate| {
            candidate.source_artifact_id == unreadable.to_string()
                && candidate.eligibility == CaptureSubmissionBatchEligibility::Unavailable
                && candidate.transfer_sha256.is_none()
        }));
        database.shutdown().unwrap();
    }

    #[test]
    fn review_keeps_going_when_an_imported_capture_cannot_be_read() {
        let directory = tempfile::tempdir().unwrap();
        let database_path = directory.path().join("ride.sqlite");
        let database = RideDatabase::open(&database_path).unwrap();
        finished_capture(&database, directory.path(), 4);
        let digest = import_one_capture(&database, &directory.path().join("import.jsonl"));
        database.shutdown().unwrap();

        let connection = Connection::open(&database_path).unwrap();
        let source_id = "22222222-2222-4222-8222-222222222222";
        let operation_id = "11111111-1111-4111-8111-111111111111";
        let status = format!(
            "{{\"operation_id\":\"{operation_id}\",\"metadata\":{{\"sha256\":\"{digest}\",\"provenance\":{{\"source_artifact_id\":\"{source_id}\"}}}}}}"
        );
        connection
            .execute(
                "INSERT INTO capture_submissions
                    (source_artifact_id, operation_id, snapshot_digest, status_json)
                 VALUES (?1, ?2, ?3, ?4)",
                rusqlite::params![source_id, operation_id, digest, status],
            )
            .unwrap();
        drop(connection);

        let database = RideDatabase::open(&database_path).unwrap();
        let plan = database.review_capture_submission_batch(&[]).unwrap();
        let candidates = plan.candidates();
        assert!(candidates.iter().any(|candidate| {
            candidate.eligibility == CaptureSubmissionBatchEligibility::Eligible
                && candidate.transfer_sha256.is_none()
        }));
        assert!(candidates.iter().any(|candidate| {
            candidate.source_artifact_id == digest
                && candidate.eligibility == CaptureSubmissionBatchEligibility::Unavailable
                && candidate.transfer_sha256.is_none()
        }));
        database.shutdown().unwrap();
    }

    #[test]
    fn review_continues_when_one_import_has_two_source_identities() {
        let directory = tempfile::tempdir().unwrap();
        let database_path = directory.path().join("ride.sqlite");
        let database = RideDatabase::open(&database_path).unwrap();
        let live_id = finished_capture(&database, directory.path(), 4);
        let digest = import_one_capture(&database, &directory.path().join("import.jsonl"));
        database.shutdown().unwrap();

        let connection = Connection::open(&database_path).unwrap();
        insert_second_owner(&connection, &digest, "33333333-3333-4333-8333-333333333333");
        insert_second_owner(&connection, &digest, "34343434-3434-4434-8434-343434343434");
        let bare = "d".repeat(64);
        connection
            .execute(
                "INSERT INTO pevcap_imports (artifact_digest, artifact_path, outcome, artifact_size,
                 record_count, location_count, imported_at_ms)
                 VALUES (?1, '/not-opened', 'capture_only', 1, 0, 0, 1)",
                [&bare],
            )
            .unwrap();
        insert_second_owner(&connection, &bare, "44444444-4444-4444-8444-444444444444");
        insert_second_owner(&connection, &bare, "55555555-5555-4555-8555-555555555555");
        drop(connection);

        let database = RideDatabase::open(&database_path).unwrap();
        let plan = database
            .review_capture_submission_batch(&[])
            .expect("two identities on one import must not abort review");
        let source_id = live_source_id(&plan, live_id);
        let candidate = plan
            .candidates()
            .iter()
            .find(|candidate| candidate.source_artifact_id == source_id)
            .expect("live capture remains in the review");
        assert_eq!(
            candidate.eligibility,
            CaptureSubmissionBatchEligibility::Eligible
        );
        assert!(candidate.transfer_sha256.is_none());
        database.shutdown().unwrap();
    }

    #[test]
    fn review_omits_a_live_capture_already_sent_under_another_identity() {
        let directory = tempfile::tempdir().unwrap();
        let database_path = directory.path().join("ride.sqlite");
        let database = RideDatabase::open(&database_path).unwrap();
        let live_id = finished_capture(&database, directory.path(), 5);
        let prepared = database
            .prepare_capture_submission(CaptureSubmissionSource::LiveCapture(live_id))
            .unwrap();
        database.shutdown().unwrap();

        let connection = Connection::open(&database_path).unwrap();
        let mut status: serde_json::Value = connection
            .query_row(
                "SELECT status_json FROM capture_submissions WHERE operation_id = ?1",
                [&prepared.operation_id],
                |row| row.get::<_, String>(0),
            )
            .map(|json| serde_json::from_str(&json).unwrap())
            .unwrap();
        let second_source = "00000000-0000-4000-8000-0000000000f1";
        let second_operation = "00000000-0000-4000-8000-0000000000f2";
        status["operation_id"] = serde_json::json!(second_operation);
        status["metadata"]["provenance"]["source_artifact_id"] = serde_json::json!(second_source);
        status["phase"] = serde_json::json!("sent");
        status["local_payload_state"] = serde_json::json!("removed");
        status["receipt"] = serde_json::json!({
            "operation_id": second_operation,
            "sha256": prepared.metadata.sha256,
            "bytes": prepared.metadata.bytes,
            "received_at_milliseconds": 1_700_000_000_000_u64
        });
        connection
            .execute(
                "INSERT INTO capture_submissions
                    (source_artifact_id, operation_id, snapshot_digest, evidence_json, status_json)
                 SELECT ?1, ?2, snapshot_digest, evidence_json, ?3
                 FROM capture_submissions WHERE operation_id = ?4",
                rusqlite::params![
                    second_source,
                    second_operation,
                    status.to_string(),
                    prepared.operation_id
                ],
            )
            .unwrap();
        drop(connection);

        let database = RideDatabase::open(&database_path).unwrap();
        let history = database
            .list_live_capture_history(None, QueryLimit::new(10).unwrap())
            .unwrap();
        let entry = history
            .captures
            .iter()
            .find(|capture| capture.id == live_id)
            .expect("the unsent session stays in the library");
        let source_id = entry.submission.source_artifact_id.clone();
        let plan = database
            .review_capture_submission_batch(&[])
            .expect("a receipt under another identity must not abort review");
        assert!(
            plan.candidates()
                .iter()
                .all(|candidate| candidate.source_artifact_id != source_id),
            "bytes that already have a receipt must not be offered again"
        );
        assert!(plan.candidates().iter().all(|candidate| {
            candidate.eligibility != CaptureSubmissionBatchEligibility::Eligible
        }));
        database.shutdown().unwrap();
    }

    fn insert_second_owner(connection: &Connection, digest: &str, source_artifact_id: &str) {
        let operation_id = format!("66666666-6666-4666-8666-{}", &source_artifact_id[24..]);
        let status = serde_json::json!({
            "operation_id": operation_id,
            "metadata": {
                "evidence": null,
                "sha256": digest,
                "bytes": 1,
                "encoding": "jsonl",
                "origin": "unknown",
                "integrity": "unknown",
                "provenance": {
                    "source_artifact_id": source_artifact_id,
                    "live_capture_id": null,
                    "source_sha256": digest,
                    "transformation": "unmodified"
                }
            },
            "categories": {
                "device_identifiers": false,
                "location": false,
                "notes": false,
                "annotations": false,
                "settings_observations": false
            },
            "phase": "retryable",
            "local_payload_state": "retained",
            "account_id": null,
            "receipt": null,
            "failure": null,
            "revision": 0
        });
        connection
            .execute(
                "INSERT INTO capture_submissions
                    (source_artifact_id, operation_id, snapshot_digest, status_json)
                 VALUES (?1, ?2, ?3, ?4)",
                rusqlite::params![source_artifact_id, operation_id, digest, status.to_string()],
            )
            .unwrap();
        connection
            .execute(
                "INSERT OR IGNORE INTO capture_submission_source_aliases
                    (artifact_digest, source_artifact_id) VALUES (?1, ?2)",
                rusqlite::params![digest, source_artifact_id],
            )
            .unwrap();
    }

    fn import_one_capture(database: &RideDatabase, source_path: &Path) -> String {
        let header = cutout_core::PevcapHeader::new(
            WallClockUnixTimestamp::new(1234),
            "legacy-wheel",
            None,
            &[],
            &[],
            None,
            None,
            "test",
            [0; 32],
            &[],
        )
        .unwrap();
        let record = PevcapRecord::inbound_notification(
            MonotonicTimestamp::new(1),
            GattChannel::from_bytes([0x11; 16]),
            GattChannel::from_bytes([0x22; 16]),
            vec![0xff, 0x00, 0xa5],
        );
        let mut bytes = header.to_jsonl_line().unwrap().into_bytes();
        bytes.push(b'\n');
        bytes.extend_from_slice(&record.to_jsonl_line().unwrap().into_bytes());
        bytes.push(b'\n');
        fs::write(source_path, &bytes).unwrap();
        let preview = database
            .preflight_pevcap(source_path, PevcapEncoding::Jsonl)
            .unwrap();
        let imported = database
            .confirm_pevcap_import(&preview, 1_700_000_001_000)
            .unwrap();
        imported.artifact_digest
    }

    #[test]
    fn review_stops_payload_reads_when_cancelled() {
        let directory = tempfile::tempdir().unwrap();
        let database = RideDatabase::open(&directory.path().join("ride.sqlite")).unwrap();
        finished_capture(&database, directory.path(), 8);
        let cancel = Arc::new(AtomicBool::new(false));
        let seen = Mutex::new(Vec::new());
        let cancel_for_callback = Arc::clone(&cancel);
        let plan = database
            .review_capture_submission_batch_with_updates(&[], cancel, &|candidate| {
                seen.lock().unwrap().push(candidate.eligibility);
                if candidate.eligibility == CaptureSubmissionBatchEligibility::Eligible {
                    cancel_for_callback.store(true, Ordering::Release);
                }
            })
            .unwrap();
        let eligibilities = seen.lock().unwrap().clone();
        assert_eq!(
            eligibilities,
            vec![CaptureSubmissionBatchEligibility::Eligible]
        );
        assert_eq!(
            plan.candidates()
                .first()
                .expect("listed capture")
                .eligibility,
            CaptureSubmissionBatchEligibility::Eligible
        );
        assert!(plan.candidates()[0].transfer_sha256.is_none());
        database.shutdown().unwrap();
    }

    #[test]
    fn review_stopped_after_one_eligible_capture_can_still_send_it() {
        let directory = tempfile::tempdir().unwrap();
        let database = RideDatabase::open(&directory.path().join("ride.sqlite")).unwrap();
        finished_capture(&database, directory.path(), 11);
        finished_capture(&database, directory.path(), 12);
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = Arc::clone(&cancel);
        let plan = database
            .review_capture_submission_batch_with_updates(&[], cancel, &|candidate| {
                if candidate.eligibility == CaptureSubmissionBatchEligibility::Eligible {
                    stop.store(true, Ordering::Release);
                }
            })
            .unwrap();
        let selected = eligible_ids(&plan);
        assert_eq!(selected.len(), 1);
        let transport = BatchTransport::default();
        let result = ready(database.send_capture_submission_batch(
            &plan,
            &selected,
            ACCOUNT,
            "token",
            &transport,
            Arc::new(|_| {}),
        ))
        .unwrap();
        assert_eq!(result.sent, 1);
        assert_eq!(result.cancelled, 0);
        assert_eq!(transport.uploads.load(Ordering::Acquire), 1);
        database.shutdown().unwrap();
    }

    #[test]
    fn send_all_during_review_includes_captures_checked_later() {
        struct SendAll {
            armed: Arc<AtomicBool>,
            transport: BatchTransport,
            sent_while_another_was_checking: bool,
        }
        impl CommittedReviewSend for SendAll {
            fn armed(&self) -> bool {
                self.armed.load(Ordering::Acquire)
            }

            fn arm_generation(&self) -> u64 {
                u64::from(self.armed())
            }

            fn send(
                &mut self,
                database: &RideDatabase,
                plan: &CaptureSubmissionBatchPlan,
                source_ids: &[String],
            ) -> CaptureSubmissionBatchSummary {
                if plan.candidates().iter().any(|candidate| {
                    candidate.eligibility == CaptureSubmissionBatchEligibility::Checking
                }) {
                    self.sent_while_another_was_checking = true;
                }
                ready(database.send_capture_submission_batch(
                    plan,
                    source_ids,
                    ACCOUNT,
                    "token",
                    &self.transport,
                    Arc::new(|_| {}),
                ))
                .unwrap()
            }

            fn complete(&mut self, _flushed_generation: u64) -> bool {
                false
            }
        }
        let directory = tempfile::tempdir().unwrap();
        let database = RideDatabase::open(&directory.path().join("ride.sqlite")).unwrap();
        finished_capture(&database, directory.path(), 21);
        finished_capture(&database, directory.path(), 22);
        let armed = Arc::new(AtomicBool::new(false));
        let arm = Arc::clone(&armed);
        let mut sender = SendAll {
            armed: Arc::clone(&armed),
            transport: BatchTransport::default(),
            sent_while_another_was_checking: false,
        };
        let plan = database
            .review_capture_submission_batch_with_sender(
                &[],
                Arc::new(AtomicBool::new(false)),
                &|candidate| {
                    if candidate.eligibility == CaptureSubmissionBatchEligibility::Eligible {
                        arm.store(true, Ordering::Release);
                    }
                },
                &mut sender,
            )
            .unwrap();
        assert_eq!(sender.transport.uploads.load(Ordering::Acquire), 2);
        assert_eq!(eligible_ids(&plan).len(), 2);
        assert!(
            plan.candidates()
                .iter()
                .all(|candidate| candidate.eligibility
                    == CaptureSubmissionBatchEligibility::Eligible)
        );
        database.shutdown().unwrap();
    }

    #[test]
    fn send_all_during_a_payload_read_uploads_captures_already_eligible() {
        struct SendDuringRead {
            armed: bool,
            transport: BatchTransport,
            sent_while_another_was_checking: bool,
            pages_before: usize,
            pages_at_first_send: Option<usize>,
        }
        impl CommittedReviewSend for SendDuringRead {
            fn armed(&self) -> bool {
                self.armed
            }

            fn yield_preview(&mut self) -> bool {
                self.armed = true;
                true
            }

            fn arm_generation(&self) -> u64 {
                u64::from(self.armed)
            }

            fn send(
                &mut self,
                database: &RideDatabase,
                plan: &CaptureSubmissionBatchPlan,
                source_ids: &[String],
            ) -> CaptureSubmissionBatchSummary {
                if self.pages_at_first_send.is_none() {
                    self.pages_at_first_send = Some(
                        LIVE_EXPORT_PAGES_READ
                            .load(Ordering::Acquire)
                            .saturating_sub(self.pages_before),
                    );
                }
                if plan.candidates().iter().any(|candidate| {
                    candidate.eligibility == CaptureSubmissionBatchEligibility::Checking
                }) {
                    self.sent_while_another_was_checking = true;
                }
                ready(database.send_capture_submission_batch(
                    plan,
                    source_ids,
                    ACCOUNT,
                    "token",
                    &self.transport,
                    Arc::new(|_| {}),
                ))
                .unwrap()
            }

            fn complete(&mut self, _flushed_generation: u64) -> bool {
                false
            }
        }
        let directory = tempfile::tempdir().unwrap();
        let database = RideDatabase::open(&directory.path().join("ride.sqlite")).unwrap();
        // Older, so the history page reads it after the one-event capture.
        finished_capture_with_events(
            &database,
            directory.path(),
            10,
            LIVE_CAPTURE_EXPORT_PAGE_SIZE + 1,
        );
        finished_capture(&database, directory.path(), 40);
        let pages_before = LIVE_EXPORT_PAGES_READ.load(Ordering::Acquire);
        let mut sender = SendDuringRead {
            armed: true,
            transport: BatchTransport::default(),
            sent_while_another_was_checking: false,
            pages_before,
            pages_at_first_send: None,
        };
        let plan = database
            .review_capture_submission_batch_with_sender(
                &[],
                Arc::new(AtomicBool::new(false)),
                &|_| {},
                &mut sender,
            )
            .unwrap();
        assert!(!sender.sent_while_another_was_checking);
        assert_eq!(sender.pages_at_first_send, Some(0));
        assert_eq!(sender.transport.uploads.load(Ordering::Acquire), 2);
        assert_eq!(eligible_ids(&plan).len(), 2);
        assert!(
            plan.candidates()
                .iter()
                .all(|candidate| candidate.eligibility
                    != CaptureSubmissionBatchEligibility::Checking)
        );
        database.shutdown().unwrap();
    }

    fn live_source_id(plan: &CaptureSubmissionBatchPlan, id: LiveCaptureId) -> String {
        plan.sources
            .iter()
            .find_map(|(source_id, source)| match source {
                PlannedSource::LiveCapture { id: live_id, .. } if *live_id == id => {
                    Some(source_id.clone())
                }
                _ => None,
            })
            .expect("live capture is in the review plan")
    }

    fn receipted_session_is_retired(database: &RideDatabase, id: LiveCaptureId) -> bool {
        for _ in 0..50 {
            let history = database
                .list_live_capture_history(None, QueryLimit::new(100).unwrap())
                .unwrap();
            let listed = history.captures.iter().any(|capture| capture.id == id)
                || history.unreadable.iter().any(|capture| capture.id == id);
            if !listed && history.next_cursor.is_none() {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        false
    }

    fn eligible_ids(plan: &CaptureSubmissionBatchPlan) -> Vec<String> {
        plan.candidates()
            .iter()
            .filter(|candidate| {
                candidate.eligibility == CaptureSubmissionBatchEligibility::Eligible
            })
            .map(|candidate| candidate.source_artifact_id.clone())
            .collect()
    }

    #[test]
    fn batch_review_sends_finished_capture_without_writer_provenance() {
        let directory = tempfile::tempdir().unwrap();
        let database = RideDatabase::open(&directory.path().join("ride.sqlite")).unwrap();
        let (first_id, _) = finished_capture_without_provenance(&database, directory.path(), 71);
        let (second_id, _) = finished_capture_without_provenance(&database, directory.path(), 72);
        let source_ids = [first_id.to_string(), second_id.to_string()];

        let plan = database.review_capture_submission_batch(&[]).unwrap();
        for source_id in &source_ids {
            let candidate = plan
                .candidates()
                .iter()
                .find(|candidate| candidate.source_artifact_id == *source_id)
                .expect("finished live capture remains visible for review");
            assert_eq!(
                candidate.eligibility,
                CaptureSubmissionBatchEligibility::Eligible
            );
            assert_eq!(candidate.origin, CaptureSubmissionOrigin::Unknown);
            assert!(candidate.source_bytes > 0);
            assert!(candidate.skip_reason.is_none());
        }

        let transport = BatchTransport::default();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let record = Arc::clone(&seen);
        let result = ready(database.send_capture_submission_batch(
            &plan,
            &source_ids,
            ACCOUNT,
            "token",
            &transport,
            Arc::new(move |progress| {
                record.lock().unwrap().push(progress.current);
            }),
        ))
        .unwrap();
        assert_eq!(result.sent, 2);
        assert_eq!(result.failed, 0);
        assert_eq!(result.skipped, 0);
        assert_eq!(transport.uploads.load(Ordering::Acquire), 2);
        let positions = seen.lock().unwrap().clone();
        assert!(positions.contains(&1) && positions.contains(&2));
        assert!(positions.iter().all(|position| (1..=2).contains(position)));
        database.shutdown().unwrap();
    }

    #[test]
    fn batch_retries_throttled_upload_before_counting_a_failure() {
        let directory = tempfile::tempdir().unwrap();
        let database = RideDatabase::open(&directory.path().join("ride.sqlite")).unwrap();
        finished_capture(&database, directory.path(), 81);
        let plan = database.review_capture_submission_batch(&[]).unwrap();
        let selected = eligible_ids(&plan);
        assert_eq!(
            selected.len(),
            1,
            "retained capture is reviewed as eligible"
        );
        let transport = BatchTransport {
            throttle_once: AtomicBool::new(true),
            ..BatchTransport::default()
        };
        let result = ready(database.send_capture_submission_batch(
            &plan,
            &selected,
            ACCOUNT,
            "token",
            &transport,
            Arc::new(|_| {}),
        ))
        .unwrap();
        assert_eq!(result.sent, 1);
        assert_eq!(result.failed, 0);
        assert_eq!(transport.uploads.load(Ordering::Acquire), 2);
        database.shutdown().unwrap();
    }

    #[test]
    fn batch_review_keeps_nonempty_interruption_with_unknown_provenance_eligible() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("ride.sqlite");
        let database = RideDatabase::open(&path).unwrap();
        let header = cutout_core::PevcapHeader::new(
            WallClockUnixTimestamp::new(1_700_000_200_000),
            "interrupted-wheel",
            None,
            &[],
            &[],
            None,
            None,
            "test",
            [0; 32],
            &[],
        )
        .unwrap();
        let id = database
            .begin_live_capture(
                header.to_jsonl_line().unwrap().into_bytes(),
                1_700_000_200_000,
            )
            .unwrap();
        database
            .append_live_capture_event(
                id,
                crate::LiveCaptureEventKind::Notification,
                1,
                None,
                None,
                PevcapRecord::inbound_notification(
                    MonotonicTimestamp::new(1),
                    GattChannel::from_bytes([0x11; 16]),
                    GattChannel::from_bytes([0x22; 16]),
                    vec![72],
                )
                .to_jsonl_line()
                .unwrap()
                .into_bytes(),
            )
            .unwrap();
        database.shutdown().unwrap();

        let reopened = RideDatabase::open(&path).unwrap();
        let plan = reopened.review_capture_submission_batch(&[]).unwrap();
        let candidate = plan
            .candidates()
            .iter()
            .find(|candidate| candidate.source_artifact_id == id.to_string())
            .expect("interrupted capture is retained in review");
        assert_eq!(
            candidate.eligibility,
            CaptureSubmissionBatchEligibility::Eligible
        );
        assert_eq!(candidate.origin, CaptureSubmissionOrigin::Unknown);
        assert_eq!(candidate.integrity, CaptureSubmissionIntegrity::Unknown);
        reopened.shutdown().unwrap();
    }

    fn exported_capture_bytes(
        database: &RideDatabase,
        directory: &Path,
        id: LiveCaptureId,
        label: &str,
    ) -> Vec<u8> {
        let path = directory.join(format!("export-{label}-{id}.jsonl"));
        database.export_live_capture(id, &path).unwrap();
        fs::read(path).unwrap()
    }

    fn cancelled_and_rejected_sources(
        database: &RideDatabase,
        directory: &Path,
    ) -> (
        (LiveCaptureId, CaptureSubmissionStatus),
        (LiveCaptureId, CaptureSubmissionStatus),
    ) {
        let cancelled_source = finished_capture(database, directory, 0x61);
        let cancelled_prepared = database
            .prepare_capture_submission(CaptureSubmissionSource::LiveCapture(cancelled_source))
            .unwrap();
        let cancelled = ready(database.cancel_capture_submission(
            &cancelled_prepared.operation_id,
            None,
            &BatchTransport::default(),
        ))
        .unwrap();
        assert_eq!(cancelled.phase, CaptureSubmissionPhase::Cancelled);

        let rejected_source = finished_capture(database, directory, 0x62);
        let rejected_prepared = database
            .prepare_capture_submission(CaptureSubmissionSource::LiveCapture(rejected_source))
            .unwrap();
        let reject_transport = BatchTransport::default();
        reject_transport
            .invalid_receipt
            .store(true, Ordering::Release);
        let rejected = ready(database.send_capture_submission(
            &rejected_prepared.operation_id,
            ACCOUNT,
            "secret",
            &reject_transport,
        ))
        .unwrap();
        assert_eq!(rejected.phase, CaptureSubmissionPhase::Rejected);

        ((cancelled_source, cancelled), (rejected_source, rejected))
    }

    #[test]
    fn batch_mixed_failure_and_success_keeps_failed_bytes_and_never_deletes_server_copies() {
        let directory = tempfile::tempdir().unwrap();
        let database = RideDatabase::open(&directory.path().join("ride.sqlite")).unwrap();
        let first = finished_capture(&database, directory.path(), 0x31);
        let second = finished_capture(&database, directory.path(), 0x32);
        let plan = database
            .review_capture_submission_batch(&[])
            .expect("review is local-only");
        let selected = eligible_ids(&plan);
        assert_eq!(selected.len(), 2, "{:#?}", plan.candidates());

        let transport = BatchTransport {
            fail_next: Mutex::new(true),
            ..BatchTransport::default()
        };
        let result = ready(database.send_capture_submission_batch(
            &plan,
            &selected,
            ACCOUNT,
            "secret",
            &transport,
            Arc::new(|_| {}),
        ))
        .unwrap();

        assert_eq!(result.failed, 1);
        assert_eq!(result.sent, 1);
        assert_eq!(result.failed_source_artifact_ids, vec![selected[0].clone()]);
        assert_eq!(transport.uploads.load(Ordering::Acquire), 2);
        assert_eq!(transport.deletes.load(Ordering::Acquire), 0);
        for id in [first, second] {
            let status = database
                .capture_submission(CaptureSubmissionSource::LiveCapture(id))
                .unwrap()
                .expect("selected capture has durable status");
            if status.phase == CaptureSubmissionPhase::Sent {
                assert!(status.receipt.is_some());
                assert_eq!(
                    status.local_payload_state,
                    CaptureSubmissionLocalPayloadState::Removed
                );
            } else {
                assert_eq!(
                    status.local_payload_state,
                    CaptureSubmissionLocalPayloadState::Retained
                );
                assert!(status.receipt.is_none());
            }
        }
        database.shutdown().unwrap();
    }

    #[test]
    fn inventory_does_not_send_and_retry_after_reopen_reuses_the_durable_operation() {
        let directory = tempfile::tempdir().unwrap();
        let database_path = directory.path().join("ride.sqlite");
        let database = RideDatabase::open(&database_path).unwrap();
        let source = finished_capture(&database, directory.path(), 0x41);
        let transport = BatchTransport {
            fail_next: Mutex::new(true),
            ..BatchTransport::default()
        };

        let plan = database.review_capture_submission_batch(&[]).unwrap();
        assert_eq!(transport.uploads.load(Ordering::Acquire), 0);
        let selected = eligible_ids(&plan);
        let failed = ready(database.send_capture_submission_batch(
            &plan,
            &selected,
            ACCOUNT,
            "secret",
            &transport,
            Arc::new(|_| {}),
        ))
        .unwrap();
        assert_eq!(failed.failed, 1);
        let original = database
            .capture_submission(CaptureSubmissionSource::LiveCapture(source))
            .unwrap()
            .unwrap();
        let stale_confirmation = ready(database.send_capture_submission_batch(
            &plan,
            &selected,
            ACCOUNT,
            "secret",
            &transport,
            Arc::new(|_| {}),
        ))
        .unwrap();
        assert_eq!(stale_confirmation.failed, 1);
        assert_eq!(transport.uploads.load(Ordering::Acquire), 1);
        let after_stale_confirmation = database
            .capture_submission(CaptureSubmissionSource::LiveCapture(source))
            .unwrap()
            .unwrap();
        assert_eq!(original.operation_id, after_stale_confirmation.operation_id);
        assert_eq!(original.phase, after_stale_confirmation.phase);
        database.shutdown().unwrap();

        let reopened = RideDatabase::open(&database_path).unwrap();
        let retry_plan = reopened.review_capture_submission_batch(&[]).unwrap();
        assert_eq!(transport.uploads.load(Ordering::Acquire), 1);
        let retried = ready(reopened.send_capture_submission_batch(
            &retry_plan,
            &eligible_ids(&retry_plan),
            ACCOUNT,
            "secret",
            &transport,
            Arc::new(|_| {}),
        ))
        .unwrap();
        let recovered = reopened
            .capture_submission(CaptureSubmissionSource::LiveCapture(source))
            .unwrap()
            .unwrap();
        assert_eq!(retried.failed, 0);
        assert_eq!(original.operation_id, recovered.operation_id);
        assert_eq!(transport.uploads.load(Ordering::Acquire), 2);
        assert!(recovered.receipt.is_some());
        reopened.shutdown().unwrap();
    }

    #[test]
    fn already_removed_source_without_managed_aliases_is_counted_cleaned_not_pending() {
        let directory = tempfile::tempdir().unwrap();
        let database = RideDatabase::open(&directory.path().join("ride.sqlite")).unwrap();
        let source = finished_capture(&database, directory.path(), 0x45);
        let first_plan = database.review_capture_submission_batch(&[]).unwrap();
        let selected = eligible_ids(&first_plan);
        let first = ready(database.send_capture_submission_batch(
            &first_plan,
            &selected,
            ACCOUNT,
            "secret",
            &BatchTransport::default(),
            Arc::new(|_| {}),
        ))
        .unwrap();
        assert_eq!(first.sent, 1);

        assert!(receipted_session_is_retired(&database, source));

        let retry_plan = database.review_capture_submission_batch(&[]).unwrap();
        assert!(
            retry_plan
                .candidates()
                .iter()
                .all(|candidate| !candidate.status.as_ref().is_some_and(valid_receipt)),
            "a receipted capture is deleted from review"
        );
        assert!(
            database
                .list_live_capture_history(None, QueryLimit::new(10).unwrap())
                .unwrap()
                .captures
                .is_empty(),
            "the receipted live session is deleted"
        );
        let connection = Connection::open(directory.path().join("ride.sqlite")).unwrap();
        let receipts: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM capture_submissions
                 WHERE json_type(status_json, '$.receipt') = 'object'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(
            receipts, 1,
            "the send receipt stays after the session is deleted"
        );
        database.shutdown().unwrap();
    }

    #[test]
    fn reviewed_receipt_is_omitted_from_the_next_review() {
        let directory = tempfile::tempdir().unwrap();
        let database_path = directory.path().join("ride.sqlite");
        let database = RideDatabase::open(&database_path).unwrap();
        let _source = finished_capture(&database, directory.path(), 0x46);
        let initial_plan = database.review_capture_submission_batch(&[]).unwrap();
        let selected = eligible_ids(&initial_plan);
        let initial = ready(database.send_capture_submission_batch(
            &initial_plan,
            &selected,
            ACCOUNT,
            "secret",
            &BatchTransport::default(),
            Arc::new(|_| {}),
        ))
        .unwrap();
        assert_eq!(initial.sent, 1);

        let reviewed = database.review_capture_submission_batch(&[]).unwrap();
        assert!(
            reviewed
                .candidates()
                .iter()
                .all(|candidate| !candidate.status.as_ref().is_some_and(valid_receipt)),
            "a capture with a send receipt is not offered again"
        );
        let connection = Connection::open(&database_path).unwrap();
        let receipts: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM capture_submissions
                 WHERE json_type(status_json, '$.receipt') = 'object'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(receipts, 1, "the send receipt stays in the submission row");
        database.shutdown().unwrap();
    }

    #[test]
    fn receipted_capture_is_deleted_while_an_unsent_capture_stays_sendable() {
        let directory = tempfile::tempdir().unwrap();
        let database = RideDatabase::open(&directory.path().join("ride.sqlite")).unwrap();
        let sent_id = finished_capture(&database, directory.path(), 0x51);
        let unsent_id = finished_capture(&database, directory.path(), 0x52);
        let plan = database.review_capture_submission_batch(&[]).unwrap();
        let sent_source = live_source_id(&plan, sent_id);
        let unsent_source = live_source_id(&plan, unsent_id);
        let sent = ready(database.send_capture_submission_batch(
            &plan,
            std::slice::from_ref(&sent_source),
            ACCOUNT,
            "secret",
            &BatchTransport::default(),
            Arc::new(|_| {}),
        ))
        .unwrap();
        assert_eq!(sent.sent, 1);
        assert!(receipted_session_is_retired(&database, sent_id));

        let again = database.review_capture_submission_batch(&[]).unwrap();
        assert!(
            again
                .candidates()
                .iter()
                .all(|candidate| candidate.source_artifact_id != sent_source)
        );
        let unsent = again
            .candidates()
            .iter()
            .find(|candidate| candidate.source_artifact_id == unsent_source)
            .expect("unsent capture stays in review");
        assert_eq!(
            unsent.eligibility,
            CaptureSubmissionBatchEligibility::Eligible
        );
        assert!(unsent.transfer_sha256.is_none());
        let history = database
            .list_live_capture_history(None, QueryLimit::new(10).unwrap())
            .unwrap();
        assert_eq!(history.captures.len(), 1);
        assert_eq!(history.captures[0].id, unsent_id);
        database.shutdown().unwrap();
    }

    #[test]
    fn reviewed_cancelled_source_can_be_sent_and_rejected_source_stays_unavailable() {
        let directory = tempfile::tempdir().unwrap();
        let database_path = directory.path().join("ride.sqlite");
        let database = RideDatabase::open(&database_path).unwrap();
        let ((cancelled_source, cancelled), (rejected_source, rejected)) =
            cancelled_and_rejected_sources(&database, directory.path());
        let rejected_bytes =
            exported_capture_bytes(&database, directory.path(), rejected_source, "before");

        let plan = database.review_capture_submission_batch(&[]).unwrap();
        let cancelled_candidate = plan
            .candidates()
            .iter()
            .find(|candidate| {
                candidate
                    .status
                    .as_ref()
                    .is_some_and(|status| status.operation_id == cancelled.operation_id)
            })
            .unwrap();
        let rejected_candidate = plan
            .candidates()
            .iter()
            .find(|candidate| {
                candidate
                    .status
                    .as_ref()
                    .is_some_and(|status| status.operation_id == rejected.operation_id)
            })
            .unwrap();
        assert_eq!(
            cancelled_candidate.status.as_ref().unwrap().phase,
            CaptureSubmissionPhase::Cancelled
        );
        assert_eq!(
            cancelled_candidate.eligibility,
            CaptureSubmissionBatchEligibility::Eligible
        );
        assert_eq!(
            rejected_candidate.status.as_ref().unwrap().phase,
            CaptureSubmissionPhase::Rejected
        );
        assert_eq!(
            rejected_candidate.eligibility,
            CaptureSubmissionBatchEligibility::Unavailable
        );

        let transport = BatchTransport::default();
        let selected = vec![
            cancelled_candidate.source_artifact_id.clone(),
            rejected_candidate.source_artifact_id.clone(),
        ];
        let result = ready(database.send_capture_submission_batch(
            &plan,
            &selected,
            ACCOUNT,
            "secret",
            &transport,
            Arc::new(|_| {}),
        ))
        .unwrap();
        assert_eq!(result.sent, 1);
        assert_eq!(result.skipped, 1);
        assert_eq!(result.failed, 0);
        assert_eq!(transport.uploads.load(Ordering::Acquire), 1);
        assert_eq!(
            result.pending_cleanup_source_artifact_ids,
            vec![cancelled_candidate.source_artifact_id.clone()]
        );
        let resent = database
            .capture_submission(CaptureSubmissionSource::LiveCapture(cancelled_source))
            .unwrap()
            .unwrap();
        assert_ne!(resent.operation_id, cancelled.operation_id);
        assert_eq!(resent.phase, CaptureSubmissionPhase::Sent);
        assert!(resent.receipt.is_some());
        assert_ne!(
            resent.local_payload_state,
            CaptureSubmissionLocalPayloadState::Retained
        );
        let rejected_current = database
            .capture_submission(CaptureSubmissionSource::LiveCapture(rejected_source))
            .unwrap()
            .unwrap();
        assert_eq!(rejected_current.operation_id, rejected.operation_id);
        assert_eq!(rejected_current.phase, rejected.phase);
        assert_eq!(
            rejected_current.local_payload_state,
            CaptureSubmissionLocalPayloadState::Retained
        );
        assert_eq!(
            exported_capture_bytes(&database, directory.path(), rejected_source, "after"),
            rejected_bytes
        );
        database.shutdown().unwrap();
    }

    #[test]
    fn fresh_batch_review_keeps_retryable_operation_eligible_and_stable() {
        let directory = tempfile::tempdir().unwrap();
        let database = RideDatabase::open(&directory.path().join("ride.sqlite")).unwrap();
        let source = finished_capture(&database, directory.path(), 0x63);
        let prepared = database
            .prepare_capture_submission(CaptureSubmissionSource::LiveCapture(source))
            .unwrap();
        let failed_transport = BatchTransport::default();
        *failed_transport.fail_next.lock().unwrap() = true;
        let retryable = ready(database.send_capture_submission(
            &prepared.operation_id,
            ACCOUNT,
            "secret",
            &failed_transport,
        ))
        .unwrap();
        assert_eq!(retryable.phase, CaptureSubmissionPhase::Retryable);

        let plan = database.review_capture_submission_batch(&[]).unwrap();
        let candidate = plan
            .candidates()
            .iter()
            .find(|candidate| {
                candidate
                    .status
                    .as_ref()
                    .is_some_and(|status| status.operation_id == retryable.operation_id)
            })
            .unwrap();
        assert_eq!(
            candidate.eligibility,
            CaptureSubmissionBatchEligibility::Eligible
        );
        let result = ready(database.send_capture_submission_batch(
            &plan,
            std::slice::from_ref(&candidate.source_artifact_id),
            ACCOUNT,
            "secret",
            &BatchTransport::default(),
            Arc::new(|_| {}),
        ))
        .unwrap();
        assert_eq!(result.sent, 1);
        let current = database
            .capture_submission(CaptureSubmissionSource::LiveCapture(source))
            .unwrap()
            .unwrap();
        assert_eq!(current.phase, CaptureSubmissionPhase::Sent);
        assert_eq!(current.operation_id, retryable.operation_id);
        database.shutdown().unwrap();
    }

    #[test]
    fn source_under_limit_with_evidence_over_limit_is_typed_too_large_and_not_uploaded() {
        let max = cutout_core::MAX_CAPTURE_SUBMISSION_BYTES;
        assert!(max > 2);
        assert!(matches!(
            checked_transfer_size(max - 1, 2),
            Err(CaptureSubmissionError::TooLarge)
        ));
        assert_eq!(checked_transfer_size(max - 2, 2).unwrap(), max);

        let directory = tempfile::tempdir().unwrap();
        let database = RideDatabase::open(&directory.path().join("ride.sqlite")).unwrap();
        let source = finished_capture(&database, directory.path(), 0x47);
        let reviewed = database.review_capture_submission_batch(&[]).unwrap();
        let mut candidate = reviewed.candidates()[0].clone();
        candidate.eligibility = CaptureSubmissionBatchEligibility::TooLarge;
        candidate.skip_reason = Some(CaptureSubmissionBatchEligibility::TooLarge);
        candidate.transfer_bytes = Some(max + 1);
        let source_id = candidate.source_artifact_id.clone();
        let oversized = CaptureSubmissionBatchPlan {
            candidates: Arc::new(vec![candidate]),
            sources: Arc::clone(&reviewed.sources),
            managed_aliases: Arc::clone(&reviewed.managed_aliases),
            database_path: reviewed.database_path.clone(),
            cancelled: Arc::new(AtomicBool::new(false)),
            running: Arc::new(AtomicBool::new(false)),
        };
        let transport = BatchTransport::default();
        let result = ready(database.send_capture_submission_batch(
            &oversized,
            &[source_id],
            ACCOUNT,
            "secret",
            &transport,
            Arc::new(|_| {}),
        ))
        .unwrap();

        assert_eq!(result.sent, 0);
        assert_eq!(result.failed, 0);
        assert_eq!(result.skipped, 1);
        assert_eq!(transport.uploads.load(Ordering::Acquire), 0);
        assert!(
            database
                .capture_submission(CaptureSubmissionSource::LiveCapture(source))
                .unwrap()
                .is_none()
        );
        database.shutdown().unwrap();
    }

    #[test]
    fn invalid_receipt_keeps_local_payload_and_does_not_count_as_sent() {
        let directory = tempfile::tempdir().unwrap();
        let database = RideDatabase::open(&directory.path().join("ride.sqlite")).unwrap();
        let source = finished_capture(&database, directory.path(), 0x49);
        let plan = database.review_capture_submission_batch(&[]).unwrap();
        let transport = BatchTransport {
            invalid_receipt: AtomicBool::new(true),
            ..BatchTransport::default()
        };

        let result = ready(database.send_capture_submission_batch(
            &plan,
            &eligible_ids(&plan),
            ACCOUNT,
            "secret",
            &transport,
            Arc::new(|_| {}),
        ))
        .unwrap();

        assert_eq!(result.sent, 0);
        assert_eq!(result.cleaned, 0);
        assert_eq!(result.failed, 1);
        assert_eq!(transport.deletes.load(Ordering::Acquire), 0);
        let status = database
            .capture_submission(CaptureSubmissionSource::LiveCapture(source))
            .unwrap()
            .unwrap();
        assert!(status.receipt.is_none());
        assert_eq!(
            status.local_payload_state,
            CaptureSubmissionLocalPayloadState::Retained
        );
        database.shutdown().unwrap();
    }

    #[test]
    fn review_includes_all_inactive_history_pages() {
        let directory = tempfile::tempdir().unwrap();
        let database = RideDatabase::open(&directory.path().join("ride.sqlite")).unwrap();
        for byte in 0..101_u8 {
            finished_capture(&database, directory.path(), byte);
        }
        let plan = database.review_capture_submission_batch(&[]).unwrap();
        assert_eq!(plan.candidates().len(), 101);
        assert!(
            plan.candidates()
                .iter()
                .all(|candidate| candidate.eligibility
                    == CaptureSubmissionBatchEligibility::Eligible)
        );
        database.shutdown().unwrap();
    }

    #[test]
    fn valid_managed_file_is_reviewed_once_and_all_exact_aliases_are_removed_after_receipt() {
        let directory = tempfile::tempdir().unwrap();
        let documents = directory.path().join("Documents");
        fs::create_dir_all(&documents).unwrap();
        let source_database = RideDatabase::open(&directory.path().join("source.sqlite")).unwrap();
        let source = finished_capture(&source_database, directory.path(), 0x71);
        let first = documents
            .join("cutout-btle-capture-1700000000000-00000000-0000-4000-8000-000000000071.jsonl");
        let second = documents
            .join("cutout-btle-capture-1700000000000-00000000-0000-4000-8000-000000000072.jsonl");
        source_database.export_live_capture(source, &first).unwrap();
        fs::copy(&first, &second).unwrap();
        source_database.shutdown().unwrap();
        let database = RideDatabase::open(&directory.path().join("ride.sqlite")).unwrap();

        let plan = database
            .review_capture_submission_batch(std::slice::from_ref(&documents))
            .unwrap();
        assert_eq!(plan.candidates().len(), 1);
        let candidate = &plan.candidates()[0];
        assert_eq!(
            candidate.source_kind,
            CaptureSubmissionBatchSourceKind::ManagedFile
        );
        assert_eq!(
            candidate.eligibility,
            CaptureSubmissionBatchEligibility::Eligible
        );
        assert_eq!(candidate.origin, CaptureSubmissionOrigin::Unknown);
        assert_eq!(candidate.integrity, CaptureSubmissionIntegrity::Unknown);
        assert_eq!(candidate.alias_count, 1);
        assert!(candidate.transfer_sha256.is_some());
        assert!(candidate.transfer_bytes.is_some());

        let result = ready(database.send_capture_submission_batch(
            &plan,
            std::slice::from_ref(&candidate.source_artifact_id),
            ACCOUNT,
            "secret",
            &BatchTransport::default(),
            Arc::new(|_| {}),
        ))
        .unwrap();
        assert_eq!(result.sent, 1, "{result:#?}");
        let source_id = CaptureArtifactId::parse(&candidate.source_artifact_id).unwrap();
        let status = database
            .capture_submission(CaptureSubmissionSource::RecordedArtifact(source_id))
            .unwrap()
            .unwrap();
        assert!(!first.exists());
        assert!(!second.exists());
        assert_eq!(result.sent, 1);
        assert_eq!(
            result.pending_cleanup_source_artifact_ids,
            vec![candidate.source_artifact_id.clone()]
        );
        assert!(valid_receipt(&status));
        assert_eq!(
            status.local_payload_state,
            CaptureSubmissionLocalPayloadState::Removed
        );
        database.shutdown().unwrap();
    }

    #[test]
    fn published_legacy_file_reservation_is_adopted_after_reopen_and_receipt_cleans_original() {
        let directory = tempfile::tempdir().unwrap();
        let documents = directory.path().join("Documents");
        fs::create_dir_all(&documents).unwrap();
        let source_database = RideDatabase::open(&directory.path().join("source.sqlite")).unwrap();
        let source = finished_capture(&source_database, directory.path(), 0x73);
        let original = documents
            .join("cutout-btle-capture-1700000000000-00000000-0000-4000-8000-000000000073.jsonl");
        source_database
            .export_live_capture(source, &original)
            .unwrap();
        source_database.shutdown().unwrap();

        let database_path = directory.path().join("ride.sqlite");
        let database = RideDatabase::open(&database_path).unwrap();
        let metadata = fs::metadata(&original).unwrap();
        let size = metadata.len();
        let digest = hash_file(&mut File::open(&original).unwrap(), size).unwrap();
        let interrupted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = database.prepare_legacy_capture_submission_with_hook(
                &original,
                &digest,
                PevcapEncoding::Jsonl,
                || panic!("simulate interruption after canonical publication"),
            );
        }));
        assert!(interrupted.is_err());
        let connection = Connection::open(&database_path).unwrap();
        let reserved_operation_id: String = connection
            .query_row(
                "SELECT operation_id FROM capture_submission_reservations
                 WHERE source_sha256 = ?1 AND source_size = ?2",
                rusqlite::params![digest, i64::try_from(size).unwrap()],
                |row| row.get(0),
            )
            .unwrap();
        drop(connection);
        database.shutdown().unwrap();

        let reopened = RideDatabase::open(&database_path).unwrap();
        let plan = reopened
            .review_capture_submission_batch(std::slice::from_ref(&documents))
            .unwrap();
        assert_eq!(plan.candidates().len(), 1, "{:#?}", plan.candidates());
        assert_eq!(
            plan.candidates()[0].eligibility,
            CaptureSubmissionBatchEligibility::Eligible
        );
        assert_eq!(plan.candidates()[0].alias_count, 1);
        let source_id = plan.candidates()[0].source_artifact_id.clone();
        let result = ready(reopened.send_capture_submission_batch(
            &plan,
            std::slice::from_ref(&source_id),
            ACCOUNT,
            "secret",
            &BatchTransport::default(),
            Arc::new(|_| {}),
        ))
        .unwrap();
        assert_eq!(result.sent, 1);
        let status = reopened
            .capture_submission(candidate_source(&plan, &source_id).unwrap())
            .unwrap()
            .expect("prepared status retains reservation's operation");
        assert_eq!(status.operation_id, reserved_operation_id);
        assert!(
            !reopened
                .managed_capture_file_submission_reserved(&digest, size)
                .unwrap()
        );
        assert!(
            !original.exists(),
            "valid receipt retires the managed original"
        );
        reopened.shutdown().unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn managed_root_symlink_swap_after_review_preserves_receipted_original() {
        use std::os::unix::fs::symlink;

        let directory = tempfile::tempdir().unwrap();
        let documents = directory.path().join("Documents");
        fs::create_dir_all(&documents).unwrap();
        let source_database = RideDatabase::open(&directory.path().join("source.sqlite")).unwrap();
        let source = finished_capture(&source_database, directory.path(), 0x73);
        let managed = documents
            .join("cutout-btle-capture-1700000000000-00000000-0000-4000-8000-000000000073.jsonl");
        source_database
            .export_live_capture(source, &managed)
            .unwrap();
        source_database.shutdown().unwrap();

        let database = RideDatabase::open(&directory.path().join("ride.sqlite")).unwrap();
        let plan = database
            .review_capture_submission_batch(std::slice::from_ref(&documents))
            .unwrap();
        let candidate = &plan.candidates()[0];
        assert_eq!(
            candidate.source_kind,
            CaptureSubmissionBatchSourceKind::ManagedFile
        );
        let moved = directory.path().join("Documents-reviewed");
        let root_for_callback = documents.clone();
        let moved_for_callback = moved.clone();
        let transport = BatchTransport {
            after_upload: Mutex::new(Some(Box::new(move || {
                fs::rename(&root_for_callback, &moved_for_callback).unwrap();
                symlink(&moved_for_callback, &root_for_callback).unwrap();
            }))),
            ..BatchTransport::default()
        };
        let result = ready(database.send_capture_submission_batch(
            &plan,
            std::slice::from_ref(&candidate.source_artifact_id),
            ACCOUNT,
            "secret",
            &transport,
            Arc::new(|_| {}),
        ))
        .unwrap();
        assert_eq!(result.sent, 1);
        assert_eq!(result.cleaned, 0);
        assert_eq!(
            result.pending_cleanup_source_artifact_ids,
            vec![candidate.source_artifact_id.clone()]
        );
        assert!(moved.join(managed.file_name().unwrap()).exists());
        let status = database
            .capture_submission(CaptureSubmissionSource::RecordedArtifact(
                CaptureArtifactId::parse(&candidate.source_artifact_id).unwrap(),
            ))
            .unwrap()
            .unwrap();
        assert!(valid_receipt(&status));
        database.shutdown().unwrap();
    }

    #[test]
    fn evidence_bearing_live_receipt_authorizes_only_the_matching_raw_file_alias() {
        let directory = tempfile::tempdir().unwrap();
        let database = RideDatabase::open(&directory.path().join("ride.sqlite")).unwrap();
        let documents = directory.path().join("Documents");
        fs::create_dir_all(&documents).unwrap();
        let source = finished_capture(&database, directory.path(), 0x74);
        let managed = documents
            .join("cutout-btle-capture-1700000000000-00000000-0000-4000-8000-000000000074.jsonl");
        database.export_live_capture(source, &managed).unwrap();
        let evidence = CaptureAttachments {
            note: "reviewed context".to_owned(),
            screenshots: Vec::new(),
        };
        database
            .save_capture_evidence(CaptureSubmissionSource::LiveCapture(source), evidence)
            .unwrap();
        let raw_bytes = fs::metadata(&managed).unwrap().len();
        let raw_digest = hash_file(&mut File::open(&managed).unwrap(), raw_bytes).unwrap();
        let plan = database
            .review_capture_submission_batch(std::slice::from_ref(&documents))
            .unwrap();
        let candidate = plan
            .candidates()
            .iter()
            .find(|candidate| {
                candidate.source_kind == CaptureSubmissionBatchSourceKind::LiveCapture
            })
            .expect("live capture is listed from its stored row");
        assert!(
            candidate
                .evidence
                .as_ref()
                .is_some_and(|evidence| evidence.note_bytes > 0)
        );
        let source_id = candidate.source_artifact_id.clone();
        let result = ready(database.send_capture_submission_batch(
            &plan,
            std::slice::from_ref(&source_id),
            ACCOUNT,
            "secret",
            &BatchTransport::default(),
            Arc::new(|_| {}),
        ))
        .unwrap();
        assert_eq!(result.sent, 1);
        assert!(!managed.exists());
        assert!(
            database
                .managed_capture_file_removal_authorized(&raw_digest, raw_bytes)
                .unwrap()
        );
        assert!(
            !database
                .managed_capture_file_removal_authorized(&raw_digest, raw_bytes + 1)
                .unwrap()
        );
        assert!(
            !database
                .managed_capture_file_removal_authorized(&"0".repeat(64), raw_bytes)
                .unwrap()
        );
        database.shutdown().unwrap();
    }

    #[test]
    fn changed_evidence_since_review_fails_before_network_admission() {
        let directory = tempfile::tempdir().unwrap();
        let database = RideDatabase::open(&directory.path().join("ride.sqlite")).unwrap();
        let capture = finished_capture(&database, directory.path(), 0x61);
        let plan = database.review_capture_submission_batch(&[]).unwrap();
        let id = plan.candidates()[0].source_artifact_id.clone();
        database
            .save_capture_evidence(
                CaptureSubmissionSource::LiveCapture(capture),
                CaptureAttachments {
                    note: "changed after review".to_owned(),
                    screenshots: Vec::new(),
                },
            )
            .unwrap();
        let transport = BatchTransport::default();
        let result = ready(database.send_capture_submission_batch(
            &plan,
            &[id],
            ACCOUNT,
            "secret",
            &transport,
            Arc::new(|_| {}),
        ))
        .unwrap();
        assert_eq!(result.failed, 1);
        assert_eq!(transport.uploads.load(Ordering::Acquire), 0);
        let status = database
            .capture_submission(CaptureSubmissionSource::LiveCapture(capture))
            .unwrap();
        assert!(status.is_none());
        database.shutdown().unwrap();
    }

    #[test]
    fn cancelling_batch_after_current_item_stops_before_the_next_source() {
        let directory = tempfile::tempdir().unwrap();
        let database = RideDatabase::open(&directory.path().join("ride.sqlite")).unwrap();
        finished_capture(&database, directory.path(), 0x51);
        finished_capture(&database, directory.path(), 0x52);
        let plan = database.review_capture_submission_batch(&[]).unwrap();
        let selected = eligible_ids(&plan);
        let cancel_plan = plan.clone();
        let result = ready(database.send_capture_submission_batch(
            &plan,
            &selected,
            ACCOUNT,
            "secret",
            &BatchTransport::default(),
            Arc::new(move |progress| {
                if progress.phase == CaptureSubmissionBatchItemPhase::Sent {
                    cancel_plan.request_cancel();
                }
            }),
        ))
        .unwrap();

        assert_eq!(result.sent, 1);
        assert_eq!(result.cancelled, 1);
        assert_eq!(result.failed, 0);
        database.shutdown().unwrap();
    }

    #[test]
    #[allow(
        clippy::too_many_lines,
        reason = "end-to-end persistence test verifies evidence counts across rides, BMS, and music"
    )]
    fn reviewed_send_discloses_evidence_counts_and_keeps_rides_bms_and_music() {
        use crate::BmsVoltageSampleRecord;
        use cutout_core::{CaptureAttachments, CaptureScreenshot, CaptureSubmissionIntegrity};
        use cutout_music::{
            MusicEventTiming, MusicHistoryPolicy, MusicProvider, MusicRideEvent,
            MusicRideEventKind, MusicTimelineOutcome,
        };

        let directory = tempfile::tempdir().unwrap();
        let database_path = directory.path().join("ride.sqlite");
        let database = RideDatabase::open(&database_path).unwrap();
        let ride = database
            .create_started_live_ride(1_700_000_000_000, 100, None)
            .unwrap();
        database
            .save_music_history_policy(ride, MusicHistoryPolicy::HumanReadable)
            .unwrap();
        let recorded = database
            .record_music_event(
                ride,
                MusicRideEvent::new(
                    MusicProvider::AppleMusic,
                    Some("kept-track".to_owned()),
                    Some("Kept title".to_owned()),
                    None,
                    MusicRideEventKind::ItemChanged,
                    MusicEventTiming {
                        observed_at: None,
                        monotonic_at: MonotonicTimestamp::new(110),
                        wall_clock_at: WallClockUnixTimestamp::new(1_700_000_000_110),
                        clock_uncertainty_milliseconds: 5,
                    },
                )
                .unwrap(),
            )
            .unwrap();
        assert_eq!(recorded, MusicTimelineOutcome::Recorded);
        let samples = [
            BmsVoltageSampleRecord::new("wheel-a", "session-a", 1, 1_000, 2_000, 45, 4_193)
                .unwrap(),
            BmsVoltageSampleRecord::new("wheel-a", "session-a", 2, 1_000, 2_000, 46, 4_192)
                .unwrap(),
        ];
        database.record_bms_voltage_samples(&samples).unwrap();

        let note = "private-note-body-not-for-review";
        let sent_id = finished_capture(&database, directory.path(), 0x21);
        let failed_id = finished_capture(&database, directory.path(), 0x22);
        database
            .save_capture_evidence(
                CaptureSubmissionSource::LiveCapture(sent_id),
                CaptureAttachments {
                    note: note.to_owned(),
                    screenshots: vec![CaptureScreenshot {
                        jpeg: vec![0xff, 0xd8, 0xff, 0xd9],
                    }],
                },
            )
            .unwrap();

        let plan = database.review_capture_submission_batch(&[]).unwrap();
        for id in [sent_id, failed_id] {
            assert!(
                database
                    .capture_submission(CaptureSubmissionSource::LiveCapture(id))
                    .unwrap()
                    .is_none()
            );
        }
        assert!(
            plan.candidates()
                .iter()
                .all(|candidate| candidate.status.is_none())
        );
        let sent_source = live_source_id(&plan, sent_id);
        let failed_source = live_source_id(&plan, failed_id);
        let disclosed = plan
            .candidates()
            .iter()
            .find(|candidate| candidate.source_artifact_id == sent_source)
            .expect("reviewed capture");
        assert_eq!(disclosed.origin, CaptureSubmissionOrigin::Manual);
        assert_eq!(disclosed.integrity, CaptureSubmissionIntegrity::Complete);
        assert!(disclosed.source_bytes > 0);
        assert_eq!(
            disclosed.eligibility,
            CaptureSubmissionBatchEligibility::Eligible
        );
        assert!(disclosed.skip_reason.is_none());
        let categories = disclosed.categories.expect("note category");
        assert!(categories.notes);
        assert!(!categories.location);
        let evidence = disclosed.evidence.as_ref().expect("evidence counts");
        assert_eq!(evidence.note_bytes, u32::try_from(note.len()).unwrap());
        assert_eq!(evidence.screenshots, 1);
        let rendered = format!("{disclosed:?}");
        assert!(!rendered.contains(note));
        let sent_bytes = exported_capture_bytes(&database, directory.path(), sent_id, "sent");
        let failed_bytes = exported_capture_bytes(&database, directory.path(), failed_id, "failed");
        assert_ne!(sent_bytes, failed_bytes);

        let failing = BatchTransport {
            fail_next: Mutex::new(true),
            ..BatchTransport::default()
        };
        let result = ready(database.send_capture_submission_batch(
            &plan,
            &[failed_source.clone(), sent_source.clone()],
            ACCOUNT,
            "secret",
            &failing,
            Arc::new(|_| {}),
        ))
        .unwrap();
        assert_eq!(result.failed, 1);
        assert_eq!(result.sent, 1);
        assert_eq!(result.failed_source_artifact_ids.len(), 1);
        assert_eq!(failing.uploads.load(Ordering::Acquire), 2);
        assert_eq!(failing.deletes.load(Ordering::Acquire), 0);
        let failed_artifact = &result.failed_source_artifact_ids[0];
        let (retired_id, retained_id, retained_source, retained_bytes) =
            if failed_artifact == &sent_source {
                (failed_id, sent_id, &sent_source, &sent_bytes)
            } else if failed_artifact == &failed_source {
                (sent_id, failed_id, &failed_source, &failed_bytes)
            } else {
                panic!("failed source {failed_artifact} was not selected");
            };
        assert_eq!(failed_artifact, retained_source);

        let retired = database
            .capture_submission(CaptureSubmissionSource::LiveCapture(retired_id))
            .unwrap()
            .expect("receipted capture keeps its submission");
        assert_eq!(retired.phase, CaptureSubmissionPhase::Sent);
        assert_eq!(
            retired.local_payload_state,
            CaptureSubmissionLocalPayloadState::Removed
        );
        let receipt = retired.receipt.expect("validated receipt");
        assert_eq!(receipt.operation_id, retired.operation_id);
        assert_eq!(receipt.sha256, retired.metadata.sha256);
        assert_eq!(receipt.bytes, retired.metadata.bytes);

        let retained = database
            .capture_submission(CaptureSubmissionSource::LiveCapture(retained_id))
            .unwrap()
            .expect("failed capture keeps its submission");
        assert_eq!(retained.phase, CaptureSubmissionPhase::Retryable);
        assert_eq!(
            retained.local_payload_state,
            CaptureSubmissionLocalPayloadState::Retained
        );
        assert!(retained.receipt.is_none());
        assert_eq!(
            retained.failure,
            Some(CaptureSubmissionTransferError::Network)
        );
        assert_ne!(receipt.sha256, retained.metadata.sha256);
        assert_eq!(
            exported_capture_bytes(&database, directory.path(), retained_id, "retained"),
            *retained_bytes
        );
        assert!(receipted_session_is_retired(&database, retired_id));
        let history = database
            .list_live_capture_history(None, QueryLimit::new(10).unwrap())
            .unwrap();
        assert!(
            history
                .captures
                .iter()
                .any(|capture| capture.id == retained_id)
        );
        assert!(
            history
                .captures
                .iter()
                .all(|capture| capture.id != retired_id)
        );
        assert!(
            history
                .unreadable
                .iter()
                .all(|capture| capture.id != retired_id)
        );
        let rides = database
            .list_rides(None, QueryLimit::new(10).unwrap())
            .unwrap();
        assert!(rides.rides().iter().any(|listed| listed.id() == ride));
        let music = database.music_history(ride).unwrap();
        assert_eq!(music.events.len(), 1);
        assert_eq!(
            music.events[0]
                .item_identifier()
                .map(cutout_music::MusicIdentifier::as_str),
            Some("kept-track")
        );
        assert_eq!(music.events[0].title(), Some("Kept title"));
        database.shutdown().unwrap();

        let connection = Connection::open(&database_path).unwrap();
        let bms_rows: i64 = connection
            .query_row("SELECT COUNT(*) FROM bms_voltage_samples", [], |row| {
                row.get(0)
            })
            .unwrap();
        let ride_rows: i64 = connection
            .query_row("SELECT COUNT(*) FROM rides", [], |row| row.get(0))
            .unwrap();
        let music_rows: i64 = connection
            .query_row("SELECT COUNT(*) FROM ride_music_event", [], |row| {
                row.get(0)
            })
            .unwrap();
        let retained_events: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM live_capture_events WHERE capture_id = ?1",
                [retained_id.to_string()],
                |row| row.get(0),
            )
            .unwrap();
        let retired_events: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM live_capture_events WHERE capture_id = ?1",
                [retired_id.to_string()],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!((bms_rows, ride_rows, music_rows), (2, 1, 1));
        assert!(retained_events > 0);
        assert_eq!(retired_events, 0);
    }
}
