//! Capture-history projection through the existing database handle.

use crate::{
    MobileCaptureArtifactIdDto, MobileCaptureOriginDto, MobileCaptureSubmissionSourceDto,
    MobileCaptureSubmissionStatusDto, MobilePevcapCaptureBuilder, MobilePevcapEncodingDto,
    MobilePevcapImportReceiptDto, MobileRideDatabaseError, MobileRideIdDto,
    MobileVerifiedStringDto, MobileWallClockUnixMillisDto, RideDatabaseHandle,
    map_ride_database_error, mobile_pevcap_receipt, mobile_query_limit, mobile_ride_id,
    persistence,
};
use std::{
    path::Path,
    sync::{Arc, Mutex},
};

/// Opaque identity for one native-scheduled history read.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileLiveCaptureHistoryRequestDto {
    pub generation: u64,
}

/// Rust decision for whether a bounded history query should be scheduled.
#[derive(Default, Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileLiveCaptureHistoryRequestDecisionDto {
    pub defer_saved_lifecycle: bool,
    pub request: Option<MobileLiveCaptureHistoryRequestDto>,
    pub cursor: Option<MobileLiveCaptureHistoryCursorDto>,
}

/// Owner decision to update the native rendered snapshot after a history event.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileLiveCaptureHistoryUpdateDto {
    pub captures: Vec<MobileLiveCaptureHistoryEntryDto>,
    pub next_cursor: Option<MobileLiveCaptureHistoryCursorDto>,
    pub publish_saved_lifecycle: bool,
    pub history_error: Option<String>,
}

#[derive(Default)]
struct LiveCaptureHistoryState {
    generation: u64,
    in_flight: Option<(u64, Option<MobileLiveCaptureHistoryCursorDto>)>,
    captures: Vec<MobileLiveCaptureHistoryEntryDto>,
    next_cursor: Option<MobileLiveCaptureHistoryCursorDto>,
    pending_saved_lifecycle_publish: bool,
    refresh_pending: bool,
}

impl LiveCaptureHistoryState {
    fn start(
        &mut self,
        cursor: Option<MobileLiveCaptureHistoryCursorDto>,
    ) -> MobileLiveCaptureHistoryRequestDecisionDto {
        if cursor.is_some() && (self.in_flight.is_some() || cursor != self.next_cursor) {
            return MobileLiveCaptureHistoryRequestDecisionDto::default();
        }
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        self.in_flight = Some((generation, cursor.clone()));
        MobileLiveCaptureHistoryRequestDecisionDto {
            defer_saved_lifecycle: self.pending_saved_lifecycle_publish,
            request: Some(MobileLiveCaptureHistoryRequestDto { generation }),
            cursor,
        }
    }
}

/// Rust owner for history pagination, stale completion rejection and save publication ordering.
#[derive(uniffi::Object)]
pub struct MobileLiveCaptureHistoryClient {
    state: Mutex<LiveCaptureHistoryState>,
}

impl std::fmt::Debug for MobileLiveCaptureHistoryClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MobileLiveCaptureHistoryClient")
            .finish_non_exhaustive()
    }
}

#[uniffi::export]
impl MobileLiveCaptureHistoryClient {
    #[uniffi::constructor]
    #[must_use]
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::default(),
        })
    }

    /// Starts or supersedes a history query. Duplicate continuation requests are suppressed.
    pub fn begin_request(
        &self,
        cursor: Option<MobileLiveCaptureHistoryCursorDto>,
    ) -> MobileLiveCaptureHistoryRequestDecisionDto {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        state.start(cursor)
    }

    /// A serial reader queues at most one refresh while a query is outstanding.
    /// The continuation always comes from the last accepted page.
    pub fn begin_page(&self, reset: bool) -> MobileLiveCaptureHistoryRequestDecisionDto {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if state.in_flight.is_some() {
            state.refresh_pending |= reset;
            return MobileLiveCaptureHistoryRequestDecisionDto::default();
        }
        if reset {
            return state.start(None);
        }
        let Some(cursor) = state.next_cursor.clone() else {
            return MobileLiveCaptureHistoryRequestDecisionDto::default();
        };
        state.start(Some(cursor))
    }

    /// Drains a coalesced refresh only after the previous query has finished.
    pub fn take_pending_refresh(&self) -> MobileLiveCaptureHistoryRequestDecisionDto {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if state.in_flight.is_none() && std::mem::take(&mut state.refresh_pending) {
            state.start(None)
        } else {
            MobileLiveCaptureHistoryRequestDecisionDto::default()
        }
    }

    pub fn is_loading(&self) -> bool {
        let state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        state.in_flight.is_some() || state.refresh_pending
    }

    /// Replace any pre-save read under the same lock that defers the saved banner.
    pub fn begin_after_capture(
        &self,
        stage: Option<crate::MobileCaptureStageDto>,
    ) -> MobileLiveCaptureHistoryRequestDecisionDto {
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.pending_saved_lifecycle_publish = stage == Some(crate::MobileCaptureStageDto::Saved);
        guard.start(None)
    }

    /// Accepts a successful page only when it still owns the current request.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI exports own option values"
    )]
    pub fn complete_success(
        &self,
        request: MobileLiveCaptureHistoryRequestDto,
        cursor: Option<MobileLiveCaptureHistoryCursorDto>,
        page: MobileLiveCaptureHistoryPageDto,
    ) -> Option<MobileLiveCaptureHistoryUpdateDto> {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if state.in_flight.as_ref() != Some(&(request.generation, cursor.clone())) {
            return None;
        }
        state.in_flight = None;
        if cursor.is_none() {
            state.captures.clear();
        }
        let mut seen: std::collections::HashSet<_> = state
            .captures
            .iter()
            .map(|capture| capture.live_capture_id.clone())
            .collect();
        state.captures.extend(
            page.captures
                .into_iter()
                .filter(|capture| seen.insert(capture.live_capture_id.clone())),
        );
        state.next_cursor = page.next_cursor;
        Some(MobileLiveCaptureHistoryUpdateDto {
            captures: state.captures.clone(),
            next_cursor: state.next_cursor.clone(),
            publish_saved_lifecycle: std::mem::take(&mut state.pending_saved_lifecycle_publish),
            history_error: None,
        })
    }

    /// Finishes the current request with a visible read or enqueue error.
    pub fn complete_failure(
        &self,
        request: MobileLiveCaptureHistoryRequestDto,
        cursor: Option<MobileLiveCaptureHistoryCursorDto>,
        message: String,
    ) -> Option<MobileLiveCaptureHistoryUpdateDto> {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if state.in_flight.as_ref() != Some(&(request.generation, cursor)) {
            return None;
        }
        state.in_flight = None;
        Some(MobileLiveCaptureHistoryUpdateDto {
            captures: state.captures.clone(),
            next_cursor: state.next_cursor.clone(),
            publish_saved_lifecycle: std::mem::take(&mut state.pending_saved_lifecycle_publish),
            history_error: Some(message),
        })
    }
}

#[cfg(test)]
mod live_history_owner_tests {
    use super::*;

    fn cursor(id: &str) -> MobileLiveCaptureHistoryCursorDto {
        MobileLiveCaptureHistoryCursorDto {
            started_at_milliseconds: 42,
            live_capture_id: id.to_owned(),
        }
    }

    fn capture(id: &str) -> MobileLiveCaptureHistoryEntryDto {
        MobileLiveCaptureHistoryEntryDto {
            live_capture_id: id.to_owned(),
            interrupted: false,
            integrity: crate::MobileCaptureIntegrityDto::Complete,
            recording: None,
            platform_identifier: "device".to_owned(),
            started_at_milliseconds: 42,
            finished_at_milliseconds: Some(43),
            event_count: 1,
            stored_bytes: 8,
            submission: MobileCaptureHistorySubmissionDto {
                source: MobileCaptureSubmissionSourceDto::LiveCapture { id: id.to_owned() },
                source_artifact_id: id.to_owned(),
                status: None,
            },
        }
    }

    fn page(
        ids: &[&str],
        next: Option<MobileLiveCaptureHistoryCursorDto>,
    ) -> MobileLiveCaptureHistoryPageDto {
        MobileLiveCaptureHistoryPageDto {
            captures: ids.iter().map(|id| capture(id)).collect(),
            next_cursor: next,
        }
    }

    #[test]
    fn serial_refresh_bursts_coalesce_across_read_failure_and_exhaustion() {
        let owner = MobileLiveCaptureHistoryClient::new();
        assert!(owner.begin_page(false).request.is_none());
        let first = owner.begin_page(true);
        for _ in 0..20 {
            assert!(owner.begin_page(true).request.is_none());
        }
        assert!(owner.take_pending_refresh().request.is_none());
        assert!(
            owner
                .complete_failure(first.request.unwrap(), None, "read error".into())
                .is_some()
        );
        assert!(owner.is_loading());
        let next = owner.take_pending_refresh();
        assert!(owner.take_pending_refresh().request.is_none());
        let update = owner
            .complete_success(next.request.unwrap(), None, page(&["x", "x"], None))
            .unwrap();
        assert_eq!(update.captures.len(), 1);
        assert!(!owner.is_loading());
        assert!(owner.begin_page(false).request.is_none());
    }

    #[test]
    fn duplicate_continuation_is_suppressed_but_first_page_supersedes() {
        let owner = MobileLiveCaptureHistoryClient::new();
        let initial = owner.begin_request(None);
        owner
            .complete_success(
                initial.request.unwrap(),
                None,
                page(&["new"], Some(cursor("older"))),
            )
            .unwrap();
        assert!(
            owner
                .begin_request(Some(cursor("obsolete")))
                .request
                .is_none()
        );
        let first = owner.begin_request(Some(cursor("older")));
        assert!(first.request.is_some());
        assert!(owner.begin_request(Some(cursor("older"))).request.is_none());

        let replacement = owner.begin_request(None);
        assert!(replacement.request.is_some());
        assert!(
            owner
                .complete_success(first.request.unwrap(), first.cursor, page(&["stale"], None))
                .is_none()
        );
        let update = owner
            .complete_success(
                replacement.request.unwrap(),
                replacement.cursor,
                page(&["current"], None),
            )
            .unwrap();
        assert_eq!(
            update
                .captures
                .iter()
                .map(|item| item.live_capture_id.as_str())
                .collect::<Vec<_>>(),
            ["current"]
        );
    }

    #[test]
    fn page_merge_deduplicates_and_saved_lifecycle_waits_for_matching_completion() {
        let owner = MobileLiveCaptureHistoryClient::new();
        let first = owner.begin_after_capture(Some(crate::MobileCaptureStageDto::Saved));
        assert!(first.defer_saved_lifecycle);
        let initial = owner
            .complete_success(
                first.request.unwrap(),
                first.cursor,
                page(&["new", "old"], Some(cursor("older"))),
            )
            .unwrap();
        assert!(initial.publish_saved_lifecycle);
        assert_eq!(initial.captures.len(), 2);

        let older = owner.begin_request(initial.next_cursor.clone());
        let stale = owner.begin_after_capture(Some(crate::MobileCaptureStageDto::Saved));
        assert!(
            owner
                .complete_success(
                    older.request.unwrap(),
                    older.cursor,
                    page(&["old", "older"], None)
                )
                .is_none()
        );
        let refreshed = owner
            .complete_success(
                stale.request.unwrap(),
                stale.cursor,
                page(&["new", "old"], None),
            )
            .unwrap();
        assert!(refreshed.publish_saved_lifecycle);
        assert_eq!(refreshed.captures.len(), 2);
    }

    #[test]
    fn failure_keeps_visible_error_and_releases_saved_lifecycle_once() {
        let owner = MobileLiveCaptureHistoryClient::new();
        let request = owner.begin_after_capture(Some(crate::MobileCaptureStageDto::Saved));
        let failed = owner
            .complete_failure(
                request.request.unwrap(),
                request.cursor,
                "queue full".to_owned(),
            )
            .unwrap();
        assert_eq!(failed.history_error.as_deref(), Some("queue full"));
        assert!(failed.publish_saved_lifecycle);

        let next = owner.begin_request(None);
        let failed_again = owner
            .complete_failure(
                next.request.unwrap(),
                next.cursor,
                "database unavailable".to_owned(),
            )
            .unwrap();
        assert_eq!(
            failed_again.history_error.as_deref(),
            Some("database unavailable")
        );
        assert!(!failed_again.publish_saved_lifecycle);
    }
}

/// Bounded count and byte summary from managed capture-file deduplication.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileCaptureFileDeduplicationDto {
    pub scanned_files: u64,
    pub removed_files: u64,
    pub removed_bytes: u64,
}

impl From<persistence::CaptureFileDeduplication> for MobileCaptureFileDeduplicationDto {
    fn from(result: persistence::CaptureFileDeduplication) -> Self {
        Self {
            scanned_files: result.scanned_files,
            removed_files: result.removed_files,
            removed_bytes: result.removed_bytes,
        }
    }
}

/// Rust-retained recording identity and device labels; not foreign completion authority.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileRecordedCaptureDto {
    pub artifact_id: MobileCaptureArtifactIdDto,
    pub origin: MobileCaptureOriginDto,
    pub advertised_name: Option<String>,
    pub platform_identifier: String,
    pub started_at: MobileWallClockUnixMillisDto,
    pub model: Option<MobileVerifiedStringDto>,
}

impl From<persistence::RecordedCapture> for MobileRecordedCaptureDto {
    fn from(recording: persistence::RecordedCapture) -> Self {
        Self {
            artifact_id: MobileCaptureArtifactIdDto {
                value: recording.artifact_id.to_string(),
            },
            origin: recording.origin.into(),
            advertised_name: recording.advertised_name,
            platform_identifier: recording.platform_identifier,
            started_at: MobileWallClockUnixMillisDto {
                milliseconds: recording.started_at.as_milliseconds(),
            },
            model: recording.model.map(|model| MobileVerifiedStringDto {
                value: model.value,
                verification: model.verification.into(),
            }),
        }
    }
}

/// Stable continuation for descending import-time/digest pagination.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobilePevcapCaptureCursorDto {
    pub imported_at_milliseconds: u64,
    pub artifact_digest: String,
}

/// A capture with complete original bytes retained in SQLite, independent of files or GPS.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileStoredPevcapCaptureDto {
    pub recording: Option<MobileRecordedCaptureDto>,
    pub artifact_digest: String,
    pub encoding: MobilePevcapEncodingDto,
    pub artifact_size: u64,
    /// Durable import time, not the recording's start time.
    pub imported_at_milliseconds: u64,
    pub record_count: u64,
    /// Locations admitted to the derived ride, not all raw observations.
    pub location_count: u64,
    pub ride_id: Option<MobileRideIdDto>,
    /// Canonical source alias and private Send state, distinct from the import receipt.
    pub submission: MobileCaptureHistorySubmissionDto,
}

/// Receipt-backed private Send projection for one capture-history row.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileCaptureHistorySubmissionDto {
    /// Typed Rust-supported locator for evidence, preparation and receipt lookup.
    pub source: MobileCaptureSubmissionSourceDto,
    /// Stable artifact identity to use for Rust-owned Send preparation and status lookup.
    pub source_artifact_id: String,
    /// Durable private Send operation, retained after local payload cleanup.
    pub status: Option<MobileCaptureSubmissionStatusDto>,
}

impl From<persistence::CaptureSubmissionSource> for MobileCaptureSubmissionSourceDto {
    fn from(source: persistence::CaptureSubmissionSource) -> Self {
        match source {
            persistence::CaptureSubmissionSource::LiveCapture(id) => {
                Self::LiveCapture { id: id.to_string() }
            }
            persistence::CaptureSubmissionSource::RecordedArtifact(id) => {
                Self::RecordedArtifact { id: id.to_string() }
            }
            persistence::CaptureSubmissionSource::PevcapDigest(digest) => Self::PevcapDigest {
                sha256: digest.to_string(),
            },
        }
    }
}

/// One Rust-bounded page of SQLite-backed captures.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobilePevcapCapturePageDto {
    pub captures: Vec<MobileStoredPevcapCaptureDto>,
    pub next_cursor: Option<MobilePevcapCaptureCursorDto>,
}

#[uniffi::export]
impl RideDatabaseHandle {
    /// Removes only Rust-proven duplicate managed capture files below the supplied app-owned directory.
    /// Call off UI and callback threads. Native code supplies only the directory root; Rust validates files.
    ///
    /// # Errors
    /// Returns an invalid-path or storage error without broadening the scan beyond managed files.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI exports require owned string arguments"
    )]
    pub fn deduplicate_managed_capture_files(
        &self,
        directory_path: String,
    ) -> Result<MobileCaptureFileDeduplicationDto, MobileRideDatabaseError> {
        self.inner
            .deduplicate_managed_capture_files(Path::new(&directory_path))
            .map(Into::into)
            .map_err(map_ride_database_error)
    }

    /// Retains the actual consumed-writer receipt, never a caller-supplied path or DTO.
    /// Call off native callback/UI threads; failures leave the saved file available.
    ///
    /// # Errors
    /// Returns `CaptureNotFinished` for ready, active, finalizing or failed writers,
    /// or the typed persistence error. Flushing is not sufficient admission.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI exports require owned object and optional string arguments"
    )]
    pub fn retain_finished_capture(
        &self,
        builder: Arc<MobilePevcapCaptureBuilder>,
        origin: MobileCaptureOriginDto,
        advertised_name: Option<String>,
        published_at: MobileWallClockUnixMillisDto,
    ) -> Result<MobilePevcapImportReceiptDto, MobileRideDatabaseError> {
        let artifact = builder
            .writer
            .completed_artifact()
            .ok_or(MobileRideDatabaseError::CaptureNotFinished)?;
        self.inner
            .retain_finished_capture(
                &artifact,
                origin.into(),
                advertised_name.as_deref(),
                published_at.into_core(),
            )
            .map(mobile_pevcap_receipt)
            .map_err(map_ride_database_error)
    }

    /// Reads published capture metadata without opening source or managed artifact files.
    ///
    /// Like other database queries, call off native callback/UI threads. This does not import
    /// live files or migrate file-only receipts. Refresh the first page to see newer imports.
    ///
    /// # Errors
    /// Returns typed cursor, limit or storage errors; no unbounded query is admitted.
    pub fn list_pevcap_captures(
        &self,
        cursor: Option<MobilePevcapCaptureCursorDto>,
        limit: u32,
    ) -> Result<MobilePevcapCapturePageDto, MobileRideDatabaseError> {
        let limit = mobile_query_limit(limit)?;
        let cursor = cursor
            .map(|cursor| {
                persistence::PevcapCaptureCursor::new(
                    cursor.imported_at_milliseconds,
                    &cursor.artifact_digest,
                )
            })
            .transpose()
            .map_err(map_ride_database_error)?;
        self.inner
            .list_pevcap_captures(cursor, limit)
            .map(|page| MobilePevcapCapturePageDto {
                captures: page
                    .captures
                    .into_iter()
                    .map(|capture| MobileStoredPevcapCaptureDto {
                        recording: capture.recording.map(Into::into),
                        artifact_digest: capture.artifact_digest,
                        encoding: capture.encoding.into(),
                        artifact_size: capture.artifact_size,
                        imported_at_milliseconds: capture.imported_at_milliseconds,
                        record_count: capture.record_count,
                        location_count: capture.location_count,
                        ride_id: capture.ride_id.map(mobile_ride_id),
                        submission: MobileCaptureHistorySubmissionDto {
                            source: capture.submission.source.into(),
                            source_artifact_id: capture.submission.source_artifact_id,
                            status: capture.submission.status.map(Into::into),
                        },
                    })
                    .collect(),
                next_cursor: page.next_cursor.map(|cursor| MobilePevcapCaptureCursorDto {
                    imported_at_milliseconds: cursor.imported_at_milliseconds(),
                    artifact_digest: cursor.artifact_digest(),
                }),
            })
            .map_err(map_ride_database_error)
    }
}

/// Session-row history continuation, independent of optional file exports.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileLiveCaptureHistoryCursorDto {
    /// Recording start wall clock.
    pub started_at_milliseconds: u64,
    /// Canonical database capture identity.
    pub live_capture_id: String,
}

/// Capture retained in the canonical database, including interrupted captures.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileLiveCaptureHistoryEntryDto {
    /// Canonical database capture identity.
    pub live_capture_id: String,
    /// Whether recovery found an unfinished session.
    pub interrupted: bool,
    /// Durable completeness evidence.
    pub integrity: crate::MobileCaptureIntegrityDto,
    /// Consumed-writer provenance, if publication succeeded.
    pub recording: Option<MobileRecordedCaptureDto>,
    /// Peripheral identity retained in the header.
    pub platform_identifier: String,
    /// Recording start wall clock.
    pub started_at_milliseconds: u64,
    /// Terminal wall clock; absent after interruption.
    pub finished_at_milliseconds: Option<u64>,
    /// Exact retained raw event count.
    pub event_count: u64,
    /// Uncompressed retained bytes excluding line delimiters.
    pub stored_bytes: u64,
    /// Canonical source alias and durable private Send state, distinct from import receipt.
    pub submission: MobileCaptureHistorySubmissionDto,
}

/// Shared history-row state so native clients do not reinterpret interruption and integrity.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileCaptureHistoryPresentationStateDto {
    Interrupted,
    Complete,
    Incomplete,
    IntegrityUnknown,
}

/// Chooses the history state from durable Rust evidence.
#[must_use]
#[uniffi::export]
pub fn capture_history_presentation_state(
    interrupted: bool,
    integrity: crate::MobileCaptureIntegrityDto,
) -> MobileCaptureHistoryPresentationStateDto {
    if interrupted {
        return MobileCaptureHistoryPresentationStateDto::Interrupted;
    }
    match integrity {
        crate::MobileCaptureIntegrityDto::Complete => {
            MobileCaptureHistoryPresentationStateDto::Complete
        }
        crate::MobileCaptureIntegrityDto::Incomplete { .. } => {
            MobileCaptureHistoryPresentationStateDto::Incomplete
        }
        crate::MobileCaptureIntegrityDto::Unknown => {
            MobileCaptureHistoryPresentationStateDto::IntegrityUnknown
        }
    }
}

#[cfg(test)]
mod presentation_tests {
    use super::{
        MobileCaptureHistoryPresentationStateDto as State, capture_history_presentation_state,
    };
    use crate::MobileCaptureIntegrityDto;

    #[test]
    fn history_presentation_prioritizes_interruption_then_integrity() {
        assert_eq!(
            capture_history_presentation_state(true, MobileCaptureIntegrityDto::Complete),
            State::Interrupted
        );
        assert_eq!(
            capture_history_presentation_state(false, MobileCaptureIntegrityDto::Complete),
            State::Complete
        );
        assert_eq!(
            capture_history_presentation_state(
                false,
                MobileCaptureIntegrityDto::Incomplete {
                    dropped_messages: 2
                }
            ),
            State::Incomplete
        );
        assert_eq!(
            capture_history_presentation_state(false, MobileCaptureIntegrityDto::Unknown),
            State::IntegrityUnknown
        );
    }
}

/// One bounded page of inactive database captures.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileLiveCaptureHistoryPageDto {
    /// Bounded inactive-capture rows.
    pub captures: Vec<MobileLiveCaptureHistoryEntryDto>,
    /// Continuation when more sessions exist.
    pub next_cursor: Option<MobileLiveCaptureHistoryCursorDto>,
}

/// Result of an explicit export; this is not capture-completion authority.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileLiveCaptureExportDto {
    /// Synced export file location.
    pub path: String,
    /// SHA-256 of exact exported bytes.
    pub content_digest: String,
}

#[uniffi::export]
impl RideDatabaseHandle {
    /// Read one screen of capture metadata for the mobile library.
    ///
    /// # Errors
    /// Returns cursor validation and storage errors from the same database read.
    pub fn capture_library_page(
        &self,
        cursor: Option<MobileLiveCaptureHistoryCursorDto>,
    ) -> Result<MobileLiveCaptureHistoryPageDto, MobileRideDatabaseError> {
        self.list_live_capture_history(cursor, 50)
    }

    /// Queries only bounded session metadata, without reading captured event payloads.
    ///
    /// # Errors
    /// Returns invalid cursor, limit or storage errors.
    pub fn list_live_capture_history(
        &self,
        cursor: Option<MobileLiveCaptureHistoryCursorDto>,
        limit: u32,
    ) -> Result<MobileLiveCaptureHistoryPageDto, MobileRideDatabaseError> {
        let cursor = cursor
            .map(|cursor| {
                Ok::<_, MobileRideDatabaseError>(persistence::LiveCaptureHistoryCursor {
                    started_at_ms: cursor.started_at_milliseconds,
                    id: persistence::LiveCaptureId::parse(&cursor.live_capture_id)
                        .map_err(map_ride_database_error)?,
                })
            })
            .transpose()?;
        let page = self
            .inner
            .list_live_capture_history(cursor, mobile_query_limit(limit)?)
            .map_err(map_ride_database_error)?;
        Ok(MobileLiveCaptureHistoryPageDto {
            captures: page
                .captures
                .into_iter()
                .map(|capture| MobileLiveCaptureHistoryEntryDto {
                    live_capture_id: capture.id.to_string(),
                    interrupted: capture.state == persistence::LiveCaptureState::Interrupted,
                    integrity: capture.integrity.into(),
                    recording: capture.recording.map(Into::into),
                    platform_identifier: capture.platform_identifier,
                    started_at_milliseconds: capture.started_at_ms,
                    finished_at_milliseconds: capture.finished_at_ms,
                    event_count: capture.event_count,
                    stored_bytes: capture.stored_bytes,
                    submission: MobileCaptureHistorySubmissionDto {
                        source: capture.submission.source.into(),
                        source_artifact_id: capture.submission.source_artifact_id,
                        status: capture.submission.status.map(Into::into),
                    },
                })
                .collect(),
            next_cursor: page
                .next_cursor
                .map(|cursor| MobileLiveCaptureHistoryCursorDto {
                    started_at_milliseconds: cursor.started_at_ms,
                    live_capture_id: cursor.id.to_string(),
                }),
        })
    }

    /// Exports exact retained JSONL on explicit user demand, off native callback/UI threads.
    /// An existing output is never overwritten; failed partial files are removed.
    ///
    /// # Errors
    /// Returns malformed identity, active-capture, output or storage failure.
    pub fn export_live_capture(
        &self,
        live_capture_id: &str,
        path: String,
    ) -> Result<MobileLiveCaptureExportDto, MobileRideDatabaseError> {
        let id =
            persistence::LiveCaptureId::parse(live_capture_id).map_err(map_ride_database_error)?;
        let content_digest = self
            .inner
            .export_live_capture(id, Path::new(&path))
            .map_err(map_ride_database_error)?;
        Ok(MobileLiveCaptureExportDto {
            path,
            content_digest,
        })
    }

    /// Exports a published writer artifact by its Rust-issued identity from canonical SQLite bytes.
    /// The persistence owner refuses payloads whose receipt-confirmed removal is pending or complete.
    ///
    /// # Errors
    /// Returns malformed artifact identity, unavailable or unpublished payload, or storage failure.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI exports require owned string arguments"
    )]
    pub fn export_recorded_capture(
        &self,
        artifact_id: String,
        path: String,
    ) -> Result<MobileLiveCaptureExportDto, MobileRideDatabaseError> {
        let artifact_id =
            persistence::CaptureArtifactId::parse(&artifact_id).map_err(map_ride_database_error)?;
        let content_digest = self
            .inner
            .export_recorded_capture(artifact_id, Path::new(&path))
            .map_err(map_ride_database_error)?;
        Ok(MobileLiveCaptureExportDto {
            path,
            content_digest,
        })
    }
}
