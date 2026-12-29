//! Shared charging-map query, selection, stale-callback, invalidation, and database policy.

use std::collections::BTreeSet;
use std::sync::{Mutex, PoisonError};

use cutout_application::charging::discovery::{
    ChargingDiscovery as ApplicationChargingDiscovery, ChargingDiscoveryRequest,
    ChargingDiscoverySearchResult,
};
use cutout_application::charging::reconciliation::ChargingReconciliation;

use crate::{
    MobileGeoBoundsDto, MobileMapCoordinateDto, MobileMapPointCursorDto, persistence, ride_maps,
};

use super::discovery::MobileChargingDiscoveryRequestDto;
use super::{
    MobileChargingBlockReasonDto, MobileChargingError, MobileChargingFilterDto,
    MobileChargingPageDto, MobileChargingSpotDto, MobileChargingStatusDto,
    MobileChargingSyncConflictDto, MobileChargingVoteDto,
};

/// Shared page size for bounded charging-directory viewport queries.
pub const CHARGING_MAP_PAGE_SIZE: u32 = 100;

/// Shared maximum retained charging-directory rows in memory.
pub const CHARGING_MAP_RESULT_LIMIT: u32 = 500;

/// Sentinel busy identifier used while creating a new charging spot.
pub const CHARGING_MAP_NEW_SPOT_ID: &str = "__new_charging_spot__";

/// Value-safe error kind corresponding to [`MobileChargingError`].
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileChargingErrorKindDto {
    InvalidPin,
    AccessNoteBlank,
    AccessNoteTooLong,
    AccessNoteControlCharacter,
    InvalidMetadata,
    InvalidIdentifier,
    InvalidLimit,
    Conflict,
    NotOwned,
    NotFound,
    OutboxFull,
    Unavailable,
    StorageFailure,
    Unauthorized,
    Rejected,
    Throttled,
    Network,
}

impl From<MobileChargingError> for MobileChargingErrorKindDto {
    fn from(error: MobileChargingError) -> Self {
        match error {
            MobileChargingError::InvalidPin => Self::InvalidPin,
            MobileChargingError::AccessNoteBlank => Self::AccessNoteBlank,
            MobileChargingError::AccessNoteTooLong => Self::AccessNoteTooLong,
            MobileChargingError::AccessNoteControlCharacter => Self::AccessNoteControlCharacter,
            MobileChargingError::InvalidMetadata => Self::InvalidMetadata,
            MobileChargingError::InvalidIdentifier => Self::InvalidIdentifier,
            MobileChargingError::InvalidLimit => Self::InvalidLimit,
            MobileChargingError::Conflict => Self::Conflict,
            MobileChargingError::NotOwned => Self::NotOwned,
            MobileChargingError::NotFound => Self::NotFound,
            MobileChargingError::OutboxFull => Self::OutboxFull,
            MobileChargingError::Unavailable => Self::Unavailable,
            MobileChargingError::StorageFailure => Self::StorageFailure,
            MobileChargingError::Unauthorized => Self::Unauthorized,
            MobileChargingError::Rejected => Self::Rejected,
            MobileChargingError::Throttled => Self::Throttled,
            MobileChargingError::Network => Self::Network,
        }
    }
}

impl From<MobileChargingErrorKindDto> for MobileChargingError {
    fn from(kind: MobileChargingErrorKindDto) -> Self {
        match kind {
            MobileChargingErrorKindDto::InvalidPin => Self::InvalidPin,
            MobileChargingErrorKindDto::AccessNoteBlank => Self::AccessNoteBlank,
            MobileChargingErrorKindDto::AccessNoteTooLong => Self::AccessNoteTooLong,
            MobileChargingErrorKindDto::AccessNoteControlCharacter => {
                Self::AccessNoteControlCharacter
            }
            MobileChargingErrorKindDto::InvalidMetadata => Self::InvalidMetadata,
            MobileChargingErrorKindDto::InvalidIdentifier => Self::InvalidIdentifier,
            MobileChargingErrorKindDto::InvalidLimit => Self::InvalidLimit,
            MobileChargingErrorKindDto::Conflict => Self::Conflict,
            MobileChargingErrorKindDto::NotOwned => Self::NotOwned,
            MobileChargingErrorKindDto::NotFound => Self::NotFound,
            MobileChargingErrorKindDto::OutboxFull => Self::OutboxFull,
            MobileChargingErrorKindDto::Unavailable => Self::Unavailable,
            MobileChargingErrorKindDto::StorageFailure => Self::StorageFailure,
            MobileChargingErrorKindDto::Unauthorized => Self::Unauthorized,
            MobileChargingErrorKindDto::Rejected => Self::Rejected,
            MobileChargingErrorKindDto::Throttled => Self::Throttled,
            MobileChargingErrorKindDto::Network => Self::Network,
        }
    }
}

/// Which stage of shared database execution produced an unexpected non-cancellation error.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileChargingDatabaseFailureStage {
    /// Opening the shared database handle or invoking it through the shared wrapper.
    Open,
    /// Running a charging-map read or write operation after the handle opened.
    Operation,
}

/// Community-sync status used to derive the effective map status banner.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileChargingCommunitySyncStatusDto {
    NotStarted,
    Syncing,
    Synced,
    Pending,
    Conflict,
    Rejected,
    Offline,
    AuthenticationRequired,
    Throttled,
    StorageUnavailable,
    RegistrationUncertain,
    DeletionPending,
    Deleted,
}

/// Authorized bounded viewport query issued by [`MobileChargingMapOwner`].
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct MobileChargingPageRequestDto {
    pub bounds: MobileGeoBoundsDto,
    pub filter: MobileChargingFilterDto,
    pub cursor: Option<MobileMapPointCursorDto>,
    pub limit: u32,
    pub generation: u64,
    pub request_ticket: u64,
    pub append: bool,
}

/// Authorized automatic nearby discovery request paired with its ordering generation.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct MobileChargingDiscoveryTicketDto {
    pub generation: u64,
    pub request: MobileChargingDiscoveryRequestDto,
}

/// Outcome of applying a completed viewport page load.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct MobileChargingPageApplyResultDto {
    pub applied: bool,
    pub discovery: Option<MobileChargingDiscoveryTicketDto>,
}

/// Authorized single-spot readback paired with its query/selection generations and ticket.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileChargingSpotReadRequestDto {
    pub id: String,
    pub query_generation: u64,
    pub selection_generation: u64,
    pub request_ticket: u64,
}

/// Authorized charging-spot mutation issued by [`MobileChargingMapOwner`].
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileChargingMutationRequestDto {
    pub id: String,
    pub expected_revision: u64,
    pub vote: Option<MobileChargingVoteDto>,
    pub request_ticket: u64,
}

/// Admission outcome for starting a vote mutation.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileChargingVoteStart {
    Start {
        request: MobileChargingMutationRequestDto,
    },
    Disposed,
    NotSelected,
    Withdrawn,
    Busy,
}

/// Admission outcome for starting a withdrawal mutation.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileChargingWithdrawalStart {
    Start {
        request: MobileChargingMutationRequestDto,
    },
    Disposed,
    NotOwned,
    AlreadyWithdrawn,
    Busy,
}

/// Authorized blocked-operation resolution or replacement request.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileChargingBlockedOperationRequestDto {
    pub operation_id: String,
    pub spot_id: String,
    pub expected_local_revision: u64,
    pub request_ticket: u64,
}

/// Decision returned when a native caller requests a community sync pass.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileChargingSyncPlanDto {
    pub run_now: bool,
    pub generation: u64,
    pub explicit_retry: bool,
}

/// Follow-up work required after one community sync round returns.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileChargingSyncStepPlanDto {
    pub should_refresh_cache: bool,
    pub should_load_blocked: bool,
}

/// Complete charging-map projection owned by Rust.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "Snapshot mirrors independent charging map projection flags"
)]
pub struct MobileChargingMapSnapshotDto {
    pub spots: Vec<MobileChargingSpotDto>,
    pub selected: Option<MobileChargingSpotDto>,
    pub loading_selection_id: Option<String>,
    pub filter: MobileChargingFilterDto,
    pub bounds: Option<MobileGeoBoundsDto>,
    pub cursor: Option<MobileMapPointCursorDto>,
    pub query_id: u64,
    pub is_loading: bool,
    pub is_loading_more: bool,
    pub has_more: bool,
    pub limit_reached: bool,
    pub error: Option<MobileChargingErrorKindDto>,
    pub error_message: Option<String>,
    pub vote_error: Option<MobileChargingErrorKindDto>,
    pub vote_error_message: Option<String>,
    pub busy_spot_id: Option<String>,
    pub pending_vote_ids: Vec<String>,
    pub pending_withdrawal_ids: Vec<String>,
    pub blocked_operations: Vec<MobileChargingSyncConflictDto>,
    pub loading_blocked_operations: bool,
    pub blocked_operations_error: Option<MobileChargingErrorKindDto>,
    pub blocked_operations_error_message: Option<String>,
    pub user_location: Option<MobileMapCoordinateDto>,
    pub discovery_target: Option<MobileMapCoordinateDto>,
    pub disposed: bool,
}

/// Returns the shared viewport page size for charging-directory queries.
#[uniffi::export]
#[must_use]
pub fn mobile_charging_map_page_size() -> u32 {
    CHARGING_MAP_PAGE_SIZE
}

/// Returns the shared maximum retained charging-directory rows.
#[uniffi::export]
#[must_use]
pub fn mobile_charging_map_result_limit() -> u32 {
    CHARGING_MAP_RESULT_LIMIT
}

/// Returns the sentinel busy identifier used while creating a new spot.
#[uniffi::export]
#[must_use]
pub fn mobile_charging_map_new_spot_id() -> String {
    CHARGING_MAP_NEW_SPOT_ID.to_owned()
}

/// Maps an unexpected non-cancellation database failure to the shared fallback error.
#[uniffi::export]
#[must_use]
pub fn mobile_charging_fallback_error(
    stage: MobileChargingDatabaseFailureStage,
) -> MobileChargingError {
    match stage {
        MobileChargingDatabaseFailureStage::Open => MobileChargingError::Unavailable,
        MobileChargingDatabaseFailureStage::Operation => MobileChargingError::StorageFailure,
    }
}

/// Converts a thrown [`MobileChargingError`] into its value-safe enum kind.
#[uniffi::export]
#[must_use]
pub fn mobile_charging_error_kind(error: MobileChargingError) -> MobileChargingErrorKindDto {
    error.into()
}

/// Reports whether a charging spot status belongs in map/list page membership.
#[uniffi::export]
#[must_use]
pub fn mobile_charging_is_visible_status(status: MobileChargingStatusDto) -> bool {
    persistence::ChargingStatus::from(status).visible()
}

/// Resolves the effective community sync status including durable blocked operations.
#[uniffi::export]
#[must_use]
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI exports own vector arguments"
)]
pub fn mobile_charging_effective_sync_status(
    reported: MobileChargingCommunitySyncStatusDto,
    blocked_operations_error: Option<MobileChargingErrorKindDto>,
    blocked_reasons: Vec<MobileChargingBlockReasonDto>,
) -> MobileChargingCommunitySyncStatusDto {
    match reported {
        MobileChargingCommunitySyncStatusDto::Syncing
        | MobileChargingCommunitySyncStatusDto::Offline
        | MobileChargingCommunitySyncStatusDto::AuthenticationRequired
        | MobileChargingCommunitySyncStatusDto::Throttled
        | MobileChargingCommunitySyncStatusDto::StorageUnavailable
        | MobileChargingCommunitySyncStatusDto::RegistrationUncertain
        | MobileChargingCommunitySyncStatusDto::DeletionPending
        | MobileChargingCommunitySyncStatusDto::Deleted => reported,
        MobileChargingCommunitySyncStatusDto::NotStarted
        | MobileChargingCommunitySyncStatusDto::Synced
        | MobileChargingCommunitySyncStatusDto::Pending
        | MobileChargingCommunitySyncStatusDto::Conflict
        | MobileChargingCommunitySyncStatusDto::Rejected => {
            if blocked_operations_error.is_some() || blocked_reasons.is_empty() {
                return reported;
            }
            if blocked_reasons.contains(&MobileChargingBlockReasonDto::Conflict) {
                MobileChargingCommunitySyncStatusDto::Conflict
            } else {
                MobileChargingCommunitySyncStatusDto::Rejected
            }
        }
    }
}

/// Reports whether a completed community sync round should refresh the local map cache.
#[uniffi::export]
#[must_use]
pub fn mobile_charging_sync_should_refresh_cache(
    reported: MobileChargingCommunitySyncStatusDto,
    downloaded_count: u32,
) -> bool {
    if downloaded_count > 0 {
        return true;
    }
    match reported {
        MobileChargingCommunitySyncStatusDto::Synced
        | MobileChargingCommunitySyncStatusDto::Pending
        | MobileChargingCommunitySyncStatusDto::Conflict
        | MobileChargingCommunitySyncStatusDto::Rejected
        | MobileChargingCommunitySyncStatusDto::DeletionPending
        | MobileChargingCommunitySyncStatusDto::Deleted => true,
        MobileChargingCommunitySyncStatusDto::NotStarted
        | MobileChargingCommunitySyncStatusDto::Syncing
        | MobileChargingCommunitySyncStatusDto::Offline
        | MobileChargingCommunitySyncStatusDto::AuthenticationRequired
        | MobileChargingCommunitySyncStatusDto::Throttled
        | MobileChargingCommunitySyncStatusDto::StorageUnavailable
        | MobileChargingCommunitySyncStatusDto::RegistrationUncertain => false,
    }
}

#[derive(Debug)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "Tracks independent charging map runtime flags under one lock"
)]
struct MapOwnerState {
    spots: Vec<MobileChargingSpotDto>,
    selected: Option<MobileChargingSpotDto>,
    loading_selection_id: Option<String>,
    filter: MobileChargingFilterDto,
    bounds: Option<MobileGeoBoundsDto>,
    cursor: Option<MobileMapPointCursorDto>,
    query_id: u64,
    query_generation: u64,
    selection_generation: u64,
    discovery_generation: u64,
    blocked_generation: u64,
    sync_generation: u64,
    sync_in_flight: bool,
    sync_needs_another_run: bool,
    sync_retry_requested: bool,
    is_loading: bool,
    is_loading_more: bool,
    has_more: bool,
    limit_reached: bool,
    error: Option<MobileChargingErrorKindDto>,
    vote_error: Option<MobileChargingErrorKindDto>,
    busy_spot_id: Option<String>,
    pending_vote_ids: BTreeSet<String>,
    pending_withdrawal_ids: BTreeSet<String>,
    blocked_operations: Vec<MobileChargingSyncConflictDto>,
    loading_blocked_operations: bool,
    blocked_operations_error: Option<MobileChargingErrorKindDto>,
    user_location: Option<MobileMapCoordinateDto>,
    discovery_target: Option<MobileMapCoordinateDto>,
    disposed: bool,
}

impl MapOwnerState {
    fn new(filter: MobileChargingFilterDto) -> Self {
        Self {
            spots: Vec::new(),
            selected: None,
            loading_selection_id: None,
            filter,
            bounds: None,
            cursor: None,
            query_id: 0,
            query_generation: 0,
            selection_generation: 0,
            discovery_generation: 0,
            blocked_generation: 0,
            sync_generation: 0,
            sync_in_flight: false,
            sync_needs_another_run: false,
            sync_retry_requested: false,
            is_loading: false,
            is_loading_more: false,
            has_more: false,
            limit_reached: false,
            error: None,
            vote_error: None,
            busy_spot_id: None,
            pending_vote_ids: BTreeSet::new(),
            pending_withdrawal_ids: BTreeSet::new(),
            blocked_operations: Vec::new(),
            loading_blocked_operations: false,
            blocked_operations_error: None,
            user_location: None,
            discovery_target: None,
            disposed: false,
        }
    }

    fn advance_query(&mut self) {
        self.query_id = self.query_id.wrapping_add(1);
        self.query_generation = self.query_generation.wrapping_add(1);
        self.cursor = None;
        self.has_more = false;
        self.limit_reached = false;
        self.error = None;
        self.is_loading = false;
        self.is_loading_more = false;
    }

    fn deselect(&mut self) {
        self.selection_generation = self.selection_generation.wrapping_add(1);
        self.selected = None;
        self.loading_selection_id = None;
        self.vote_error = None;
    }

    fn clear_busy_if_matching(&mut self, id: &str) {
        if self.busy_spot_id.as_deref() == Some(id) {
            self.busy_spot_id = None;
        }
    }

    fn remove_spot_and_clear_selection(&mut self, id: &str) {
        self.spots.retain(|spot| spot.id != id);
        let affects_selection = self.selected.as_ref().is_some_and(|spot| spot.id == id)
            || self.loading_selection_id.as_deref() == Some(id);
        if affects_selection {
            self.deselect();
        }
    }

    fn snapshot(&self) -> MobileChargingMapSnapshotDto {
        MobileChargingMapSnapshotDto {
            spots: self.spots.clone(),
            selected: self.selected.clone(),
            loading_selection_id: self.loading_selection_id.clone(),
            filter: self.filter.clone(),
            bounds: self.bounds,
            cursor: self.cursor.clone(),
            query_id: self.query_id,
            is_loading: self.is_loading,
            is_loading_more: self.is_loading_more,
            has_more: self.has_more,
            limit_reached: self.limit_reached,
            error: self.error,
            error_message: self
                .error
                .map(|kind| MobileChargingError::from(kind).to_string()),
            vote_error: self.vote_error,
            vote_error_message: self
                .vote_error
                .map(|kind| MobileChargingError::from(kind).to_string()),
            busy_spot_id: self.busy_spot_id.clone(),
            pending_vote_ids: self.pending_vote_ids.iter().cloned().collect(),
            pending_withdrawal_ids: self.pending_withdrawal_ids.iter().cloned().collect(),
            blocked_operations: self.blocked_operations.clone(),
            loading_blocked_operations: self.loading_blocked_operations,
            blocked_operations_error: self.blocked_operations_error,
            blocked_operations_error_message: self
                .blocked_operations_error
                .map(|kind| MobileChargingError::from(kind).to_string()),
            user_location: self.user_location,
            discovery_target: self.discovery_target,
            disposed: self.disposed,
        }
    }
}

/// Single Rust owner for charging-map ordering, stale callback rejection, invalidation,
/// discovery gating, and sync scheduling on iOS and Android.
///
/// Lock order is strictly `state` -> `reconciliation` / `discovery`. Neither inner service
/// calls back into `state`.
#[derive(Debug, uniffi::Object)]
pub struct MobileChargingMapOwner {
    state: Mutex<MapOwnerState>,
    reconciliation: ChargingReconciliation<MobileChargingSpotDto>,
    discovery: ApplicationChargingDiscovery<MobileChargingFilterDto>,
}

#[uniffi::export]
impl MobileChargingMapOwner {
    /// Creates an owner initialized with the caller's starting charging filter.
    #[uniffi::constructor]
    #[must_use]
    pub fn new(filter: MobileChargingFilterDto) -> Self {
        Self {
            state: Mutex::new(MapOwnerState::new(filter.clone())),
            reconciliation: ChargingReconciliation::new(),
            discovery: ApplicationChargingDiscovery::new(filter),
        }
    }

    /// Marks the map closed and invalidates every pending query, selection, discovery,
    /// blocked-operation, and community-sync callback.
    pub fn dispose(&self) {
        let mut state = self.lock_state();
        if state.disposed {
            return;
        }
        state.disposed = true;
        state.query_generation = state.query_generation.wrapping_add(1);
        state.selection_generation = state.selection_generation.wrapping_add(1);
        state.discovery_generation = state.discovery_generation.wrapping_add(1);
        state.blocked_generation = state.blocked_generation.wrapping_add(1);
        state.sync_generation = state.sync_generation.wrapping_add(1);
        state.sync_in_flight = false;
        state.sync_needs_another_run = false;
        state.sync_retry_requested = false;
        state.is_loading = false;
        state.is_loading_more = false;
        state.loading_selection_id = None;
        state.loading_blocked_operations = false;
        state.busy_spot_id = None;
    }

    /// Returns a complete value snapshot for native rendering.
    #[must_use]
    pub fn snapshot(&self) -> MobileChargingMapSnapshotDto {
        self.lock_state().snapshot()
    }

    /// Returns the last accepted viewport bounds, if any.
    #[must_use]
    pub fn current_bounds(&self) -> Option<MobileGeoBoundsDto> {
        self.lock_state().bounds
    }

    /// Reports whether a successful withdrawal still fences actions on this spot.
    #[must_use]
    #[allow(clippy::needless_pass_by_value, reason = "UniFFI exports own strings")]
    pub fn is_withdrawn(&self, id: String) -> bool {
        self.reconciliation.is_withdrawn(&id)
    }

    /// Allocates a reconciliation observation ticket for a follow-up readback.
    #[must_use]
    pub fn begin_observation(&self) -> u64 {
        self.reconciliation.begin_observation()
    }

    /// Updates viewport bounds and advances the active query when bounds change.
    pub fn set_viewport(&self, bounds: MobileGeoBoundsDto) -> bool {
        let mut state = self.lock_state();
        if state.disposed || state.bounds == Some(bounds) {
            return false;
        }
        state.bounds = Some(bounds);
        state.advance_query();
        true
    }

    /// Advances the active query generation and clears pagination/error state without changing bounds.
    pub fn advance_query(&self) {
        let mut state = self.lock_state();
        if state.disposed {
            return;
        }
        state.advance_query();
    }

    /// Updates filters, clears previous results and selection, cancels in-flight discovery,
    /// and advances the active query when filters change.
    pub fn set_filter(&self, filter: MobileChargingFilterDto) -> bool {
        let mut state = self.lock_state();
        if state.disposed || state.filter == filter {
            return false;
        }
        state.filter = filter.clone();
        self.discovery.set_filter(filter);
        state.discovery_target = None;
        state.discovery_generation = state.discovery_generation.wrapping_add(1);
        state.spots.clear();
        state.selected = None;
        state.loading_selection_id = None;
        state.vote_error = None;
        state.advance_query();
        true
    }

    /// Admits a bounded viewport page query. Rejects append queries when no cursor exists,
    /// a load is already in flight, or the result limit has been reached.
    #[must_use]
    pub fn begin_page_load(&self, append: bool) -> Option<MobileChargingPageRequestDto> {
        let mut state = self.lock_state();
        if state.disposed {
            return None;
        }
        let bounds = state.bounds?;
        if append
            && (state.cursor.is_none()
                || state.is_loading
                || state.is_loading_more
                || state.limit_reached)
        {
            return None;
        }
        if !append {
            state.query_generation = state.query_generation.wrapping_add(1);
            state.cursor = None;
        }
        let generation = state.query_generation;
        let cursor = if append { state.cursor.clone() } else { None };
        let filter = state.filter.clone();
        let request_ticket = self.reconciliation.begin_observation();
        state.is_loading = !append;
        state.is_loading_more = append;
        state.error = None;
        Some(MobileChargingPageRequestDto {
            bounds,
            filter,
            cursor,
            limit: CHARGING_MAP_PAGE_SIZE,
            generation,
            request_ticket,
            append,
        })
    }

    /// Reconciles and commits a completed page query if its generation is still current.
    #[must_use]
    pub fn complete_page_load(
        &self,
        generation: u64,
        request_ticket: u64,
        append: bool,
        page: MobileChargingPageDto,
    ) -> MobileChargingPageApplyResultDto {
        let mut state = self.lock_state();
        if state.disposed || state.query_generation != generation {
            return MobileChargingPageApplyResultDto {
                applied: false,
                discovery: None,
            };
        }
        let selected_id = state.selected.as_ref().map(|spot| spot.id.as_str());
        let mut merged = self.reconciliation.reconcile_page(
            request_ticket,
            append,
            state.spots.clone(),
            selected_id,
            page.spots,
        );
        merged.truncate(CHARGING_MAP_RESULT_LIMIT as usize);
        let has_next = page.next_cursor.is_some();
        let limit_reached = has_next && merged.len() >= CHARGING_MAP_RESULT_LIMIT as usize;
        let has_more = has_next && merged.len() < CHARGING_MAP_RESULT_LIMIT as usize;
        state.spots = merged;
        state.cursor = page.next_cursor;
        state.has_more = has_more;
        state.limit_reached = limit_reached;
        if let Some(id) = state.selected.as_ref().map(|spot| spot.id.clone()) {
            if self.reconciliation.is_withdrawn(&id) {
                state.deselect();
            } else if let Some(updated) = state.spots.iter().find(|spot| spot.id == id).cloned() {
                state.selected = Some(updated);
            }
        }
        state.error = None;
        state.is_loading = false;
        state.is_loading_more = false;
        let discovery = if append {
            None
        } else {
            self.discovery
                .viewport_loaded(!state.spots.is_empty())
                .map(|request| Self::issue_discovery_ticket(&mut state, request))
        };
        MobileChargingPageApplyResultDto {
            applied: true,
            discovery,
        }
    }

    /// Records a viewport query failure if its generation is still current.
    pub fn fail_page_load(
        &self,
        generation: u64,
        append: bool,
        error: MobileChargingErrorKindDto,
    ) -> bool {
        let mut state = self.lock_state();
        if state.disposed || state.query_generation != generation {
            return false;
        }
        state.error = Some(error);
        state.is_loading = false;
        state.is_loading_more = false;
        if !append {
            state.has_more = false;
        }
        true
    }

    /// Clears loading flags for a cancelled viewport query if its generation is still current.
    pub fn cancel_page_load(&self, generation: u64) -> bool {
        let mut state = self.lock_state();
        if state.disposed || state.query_generation != generation {
            return false;
        }
        state.is_loading = false;
        state.is_loading_more = false;
        true
    }

    /// Stores the latest user location and returns an initial discovery ticket when eligible.
    #[must_use]
    pub fn set_user_location(
        &self,
        location: MobileMapCoordinateDto,
    ) -> Option<MobileChargingDiscoveryTicketDto> {
        let mut state = self.lock_state();
        state.user_location = Some(location);
        if state.disposed {
            return None;
        }
        let coordinate = ride_maps::Coordinate::from_degrees(
            location.latitude_degrees,
            location.longitude_degrees,
        )
        .ok()?;
        self.discovery
            .location_available(coordinate)
            .map(|request| Self::issue_discovery_ticket(&mut state, request))
    }

    /// Permanently suppresses automatic discovery and rejects any in-flight discovery result.
    pub fn cancel_automatic_discovery(&self) {
        let mut state = self.lock_state();
        self.discovery.user_override();
        state.discovery_target = None;
        state.discovery_generation = state.discovery_generation.wrapping_add(1);
    }

    /// Rearms empty initial discovery after community downloads finish.
    #[must_use]
    pub fn rearm_empty_initial_discovery(
        &self,
        downloaded_count: u32,
    ) -> Option<MobileChargingDiscoveryTicketDto> {
        let mut state = self.lock_state();
        if state.disposed {
            return None;
        }
        self.discovery
            .community_cache_updated(downloaded_count, !state.spots.is_empty())
            .map(|request| Self::issue_discovery_ticket(&mut state, request))
    }

    /// Completes an automatic nearby search if its discovery generation is still current.
    pub fn complete_discovery(
        &self,
        generation: u64,
        nearest: Option<MobileMapCoordinateDto>,
    ) -> bool {
        let mut state = self.lock_state();
        if state.disposed || state.discovery_generation != generation {
            return false;
        }
        let result = match nearest {
            None => ChargingDiscoverySearchResult::Empty,
            Some(coordinate) => match ride_maps::Coordinate::from_degrees(
                coordinate.latitude_degrees,
                coordinate.longitude_degrees,
            ) {
                Ok(validated) => ChargingDiscoverySearchResult::Nearest(validated),
                Err(_) => ChargingDiscoverySearchResult::InvalidNearest,
            },
        };
        state.discovery_target = self.discovery.search_completed(result).map(coordinate_dto);
        true
    }

    /// Records an automatic nearby search failure if its discovery generation is still current.
    pub fn fail_discovery(&self, generation: u64, error: MobileChargingErrorKindDto) -> bool {
        let mut state = self.lock_state();
        if state.disposed || state.discovery_generation != generation {
            return false;
        }
        self.discovery.search_failed();
        state.error = Some(error);
        true
    }

    /// Clears a cancelled automatic nearby search if its discovery generation is still current.
    pub fn cancel_discovery(&self, generation: u64) -> bool {
        let mut state = self.lock_state();
        if state.disposed || state.discovery_generation != generation {
            return false;
        }
        self.discovery.search_cancelled();
        state.discovery_target = None;
        true
    }

    /// Takes and clears the pending one-time camera discovery target.
    #[must_use]
    pub fn consume_discovery_target(&self) -> Option<MobileMapCoordinateDto> {
        self.lock_state().discovery_target.take()
    }

    /// Synchronously selects a provided spot and advances the selection generation.
    pub fn select_spot(&self, spot: MobileChargingSpotDto) -> bool {
        let mut state = self.lock_state();
        if state.disposed {
            return false;
        }
        state.selection_generation = state.selection_generation.wrapping_add(1);
        state.selected = Some(spot);
        state.loading_selection_id = None;
        state.vote_error = None;
        true
    }

    /// Selects a cached row by identifier or clears selection when `id` is `None`.
    /// Leaves the current selection intact when a non-withdrawn identifier is absent from `spots`.
    pub fn select_cached_id(&self, id: Option<String>) -> bool {
        let mut state = self.lock_state();
        if state.disposed {
            return false;
        }
        let Some(id) = id else {
            state.deselect();
            return true;
        };
        if self.reconciliation.is_withdrawn(&id) {
            state.remove_spot_and_clear_selection(&id);
            return false;
        }
        if let Some(spot) = state.spots.iter().find(|spot| spot.id == id).cloned() {
            state.selection_generation = state.selection_generation.wrapping_add(1);
            state.selected = Some(spot);
            state.loading_selection_id = None;
            state.vote_error = None;
            return true;
        }
        false
    }

    /// Clears the current selection and advances the selection generation.
    pub fn deselect(&self) {
        self.lock_state().deselect();
    }

    /// Begins an asynchronous selection readback, advancing the selection generation.
    #[must_use]
    pub fn begin_selection_read(
        &self,
        id: Option<String>,
    ) -> Option<MobileChargingSpotReadRequestDto> {
        let mut state = self.lock_state();
        if state.disposed {
            return None;
        }
        state.selection_generation = state.selection_generation.wrapping_add(1);
        let Some(id) = id else {
            state.selected = None;
            state.loading_selection_id = None;
            state.vote_error = None;
            state.error = None;
            return None;
        };
        if self.reconciliation.is_withdrawn(&id) {
            state.spots.retain(|spot| spot.id != id);
            state.selected = None;
            state.loading_selection_id = None;
            state.vote_error = None;
            state.error = None;
            return None;
        }
        let existing = state.spots.iter().find(|spot| spot.id == id).cloned();
        state.selected = existing;
        state.loading_selection_id = Some(id.clone());
        state.error = None;
        state.vote_error = None;
        let request_ticket = self.reconciliation.begin_observation();
        Some(MobileChargingSpotReadRequestDto {
            id,
            query_generation: state.query_generation,
            selection_generation: state.selection_generation,
            request_ticket,
        })
    }

    /// Commits a selection readback only when its selection generation is still current.
    #[allow(clippy::needless_pass_by_value, reason = "UniFFI exports own strings")]
    pub fn complete_selection_read(
        &self,
        selection_generation: u64,
        request_ticket: u64,
        id: String,
        spot: Option<MobileChargingSpotDto>,
    ) -> bool {
        let mut state = self.lock_state();
        if state.disposed || state.selection_generation != selection_generation {
            return false;
        }
        state.loading_selection_id = None;
        let Some(spot) = spot else {
            state.selected = None;
            state.error = Some(MobileChargingErrorKindDto::NotFound);
            return true;
        };
        if spot.id != id {
            return false;
        }
        self.apply_readback_locked(&mut state, request_ticket, spot, true);
        true
    }

    /// Records a selection read failure only when its selection generation is still current.
    pub fn fail_selection_read(
        &self,
        selection_generation: u64,
        error: MobileChargingErrorKindDto,
    ) -> bool {
        let mut state = self.lock_state();
        if state.disposed || state.selection_generation != selection_generation {
            return false;
        }
        state.loading_selection_id = None;
        state.error = Some(error);
        true
    }

    /// Captures query/selection generations and an observation ticket for a direct spot read.
    #[must_use]
    pub fn begin_spot_read(&self, id: String) -> Option<MobileChargingSpotReadRequestDto> {
        let state = self.lock_state();
        if state.disposed {
            return None;
        }
        Some(MobileChargingSpotReadRequestDto {
            id,
            query_generation: state.query_generation,
            selection_generation: state.selection_generation,
            request_ticket: self.reconciliation.begin_observation(),
        })
    }

    /// Applies a readback taken after a durable save receipt if the query generation matches.
    #[allow(clippy::needless_pass_by_value, reason = "UniFFI exports own strings")]
    pub fn complete_saved_spot_read(
        &self,
        query_generation: u64,
        request_ticket: u64,
        id: String,
        spot: Option<MobileChargingSpotDto>,
    ) -> bool {
        let mut state = self.lock_state();
        if state.disposed || state.query_generation != query_generation {
            return false;
        }
        let Some(spot) = spot else {
            state.error = Some(MobileChargingErrorKindDto::NotFound);
            return true;
        };
        if spot.id != id {
            return false;
        }
        let Some(accepted) = self.reconciliation.reconcile_readback(request_ticket, spot) else {
            return false;
        };
        update_page_membership(&mut state.spots, &accepted);
        state.selected = Some(accepted);
        state.loading_selection_id = None;
        state.vote_error = None;
        state.error = None;
        true
    }

    /// Records a saved-spot readback failure if the query generation is still current.
    pub fn fail_saved_spot_read(
        &self,
        query_generation: u64,
        error: MobileChargingErrorKindDto,
    ) -> bool {
        let mut state = self.lock_state();
        if state.disposed || state.query_generation != query_generation {
            return false;
        }
        state.error = Some(error);
        true
    }

    /// Captures generations and a ticket to refresh the currently selected spot after sync.
    #[must_use]
    pub fn begin_sync_selected_read(&self) -> Option<MobileChargingSpotReadRequestDto> {
        let state = self.lock_state();
        if state.disposed {
            return None;
        }
        let selected = state.selected.as_ref()?;
        Some(MobileChargingSpotReadRequestDto {
            id: selected.id.clone(),
            query_generation: state.query_generation,
            selection_generation: state.selection_generation,
            request_ticket: self.reconciliation.begin_observation(),
        })
    }

    /// Applies a sync-triggered readback of the selected spot if query, selection, and identity match.
    #[allow(clippy::needless_pass_by_value, reason = "UniFFI exports own strings")]
    pub fn complete_sync_selected_read(
        &self,
        query_generation: u64,
        selection_generation: u64,
        request_ticket: u64,
        id: String,
        spot: Option<MobileChargingSpotDto>,
    ) -> bool {
        let mut state = self.lock_state();
        if state.disposed
            || state.query_generation != query_generation
            || state.selection_generation != selection_generation
            || state.selected.as_ref().map(|selected| selected.id.as_str()) != Some(id.as_str())
        {
            return false;
        }
        let Some(spot) = spot else {
            state.deselect();
            return true;
        };
        if spot.id != id {
            return false;
        }
        let Some(accepted) = self.reconciliation.reconcile_readback(request_ticket, spot) else {
            state.deselect();
            return true;
        };
        update_page_membership(&mut state.spots, &accepted);
        state.selected = Some(accepted);
        true
    }

    /// Applies a post-resolution readback when the query generation still matches.
    /// Updates `selected` only when the selection generation and identity also match.
    #[allow(clippy::needless_pass_by_value, reason = "UniFFI exports own strings")]
    pub fn complete_resolution_read(
        &self,
        query_generation: u64,
        selection_generation: u64,
        request_ticket: u64,
        id: String,
        spot: Option<MobileChargingSpotDto>,
    ) -> bool {
        let mut state = self.lock_state();
        if state.disposed || state.query_generation != query_generation {
            return false;
        }
        let Some(spot) = spot else {
            state.remove_spot_and_clear_selection(&id);
            return true;
        };
        if spot.id != id {
            return false;
        }
        let Some(accepted) = self
            .reconciliation
            .reconcile_resolution(request_ticket, spot)
        else {
            return false;
        };
        update_page_membership(&mut state.spots, &accepted);
        if self.reconciliation.is_withdrawn(&accepted.id) {
            if state.selected.as_ref().map(|selected| selected.id.as_str())
                == Some(accepted.id.as_str())
            {
                state.deselect();
            }
        } else if state.selection_generation == selection_generation
            && state.selected.as_ref().map(|selected| selected.id.as_str())
                == Some(accepted.id.as_str())
        {
            state.selected = Some(accepted);
        }
        true
    }

    /// Admits a vote mutation on the currently selected spot, guarding against stale pin controls.
    #[must_use]
    #[allow(clippy::needless_pass_by_value, reason = "UniFFI exports own strings")]
    pub fn begin_selected_vote(
        &self,
        selection: MobileChargingVoteDto,
        for_spot_id: Option<String>,
    ) -> MobileChargingVoteStart {
        let mut state = self.lock_state();
        if state.disposed {
            return MobileChargingVoteStart::Disposed;
        }
        let Some(selected) = state.selected.clone() else {
            return MobileChargingVoteStart::NotSelected;
        };
        if for_spot_id
            .as_deref()
            .is_some_and(|spot_id| spot_id != selected.id)
        {
            return MobileChargingVoteStart::NotSelected;
        }
        self.begin_vote_locked(&mut state, selected, selection)
    }

    /// Admits a vote mutation on an explicit spot snapshot.
    #[must_use]
    pub fn begin_vote(
        &self,
        spot: MobileChargingSpotDto,
        selection: MobileChargingVoteDto,
    ) -> MobileChargingVoteStart {
        let mut state = self.lock_state();
        if state.disposed {
            return MobileChargingVoteStart::Disposed;
        }
        self.begin_vote_locked(&mut state, spot, selection)
    }

    /// Finishes an in-flight vote mutation and reconciles its optional readback.
    #[allow(clippy::needless_pass_by_value, reason = "UniFFI exports own strings")]
    pub fn complete_vote(
        &self,
        id: String,
        request_ticket: Option<u64>,
        updated: Option<MobileChargingSpotDto>,
        error: Option<MobileChargingErrorKindDto>,
    ) -> bool {
        let mut state = self.lock_state();
        state.pending_vote_ids.remove(&id);
        state.clear_busy_if_matching(&id);
        if state.disposed {
            return false;
        }
        if let Some(error) = error {
            if state.selected.as_ref().map(|selected| selected.id.as_str()) == Some(id.as_str()) {
                state.vote_error = Some(error);
            }
            return false;
        }
        let (Some(ticket), Some(spot)) = (request_ticket, updated) else {
            return false;
        };
        if spot.id != id {
            return false;
        }
        let Some(accepted) = self.reconciliation.reconcile_readback(ticket, spot) else {
            if self.reconciliation.is_withdrawn(&id) {
                state.remove_spot_and_clear_selection(&id);
            }
            return false;
        };
        update_page_membership(&mut state.spots, &accepted);
        if state.selected.as_ref().map(|selected| selected.id.as_str()) == Some(id.as_str()) {
            state.selected = Some(accepted);
        }
        true
    }

    /// Admits withdrawal of an owned spot and fences duplicate or concurrent vote actions.
    #[must_use]
    pub fn begin_withdrawal(&self, spot: MobileChargingSpotDto) -> MobileChargingWithdrawalStart {
        let mut state = self.lock_state();
        if state.disposed {
            return MobileChargingWithdrawalStart::Disposed;
        }
        if self.reconciliation.is_withdrawn(&spot.id) {
            state.remove_spot_and_clear_selection(&spot.id);
            return MobileChargingWithdrawalStart::AlreadyWithdrawn;
        }
        if !spot.owned {
            return MobileChargingWithdrawalStart::NotOwned;
        }
        if state.pending_withdrawal_ids.contains(&spot.id)
            || state.pending_vote_ids.contains(&spot.id)
        {
            return MobileChargingWithdrawalStart::Busy;
        }
        state.pending_withdrawal_ids.insert(spot.id.clone());
        state.busy_spot_id = Some(spot.id.clone());
        state.error = None;
        MobileChargingWithdrawalStart::Start {
            request: MobileChargingMutationRequestDto {
                id: spot.id,
                expected_revision: spot.local_revision,
                vote: None,
                request_ticket: 0,
            },
        }
    }

    /// Finishes an in-flight withdrawal, recording the withdrawal fence on success.
    #[allow(clippy::needless_pass_by_value, reason = "UniFFI exports own strings")]
    pub fn complete_withdrawal(
        &self,
        id: String,
        revision: u64,
        error: Option<MobileChargingErrorKindDto>,
    ) -> bool {
        let mut state = self.lock_state();
        state.pending_withdrawal_ids.remove(&id);
        state.clear_busy_if_matching(&id);
        if state.disposed {
            return false;
        }
        if let Some(error) = error {
            state.error = Some(error);
            return false;
        }
        self.reconciliation.record_withdrawal(id.clone(), revision);
        state.remove_spot_and_clear_selection(&id);
        true
    }

    /// Begins a create or edit mutation and allocates an observation ticket for its readback.
    #[must_use]
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI exports own option values"
    )]
    pub fn begin_save(
        &self,
        spot: Option<MobileChargingSpotDto>,
    ) -> Option<MobileChargingMutationRequestDto> {
        let mut state = self.lock_state();
        if state.disposed {
            return None;
        }
        let id = spot
            .as_ref()
            .map_or_else(|| CHARGING_MAP_NEW_SPOT_ID.to_owned(), |s| s.id.clone());
        let expected_revision = spot.as_ref().map_or(0, |s| s.local_revision);
        state.busy_spot_id = Some(id.clone());
        state.error = None;
        let request_ticket = self.reconciliation.begin_observation();
        Some(MobileChargingMutationRequestDto {
            id,
            expected_revision,
            vote: None,
            request_ticket,
        })
    }

    /// Finishes a create or edit mutation and reconciles its readback on success.
    #[allow(clippy::needless_pass_by_value, reason = "UniFFI exports own strings")]
    pub fn complete_save(
        &self,
        busy_id: String,
        request_ticket: u64,
        updated: Option<MobileChargingSpotDto>,
        error: Option<MobileChargingErrorKindDto>,
    ) -> bool {
        let mut state = self.lock_state();
        state.clear_busy_if_matching(&busy_id);
        if state.disposed {
            return false;
        }
        if let Some(error) = error {
            state.error = Some(error);
            return false;
        }
        state.error = None;
        if let Some(spot) = updated {
            self.apply_readback_locked(&mut state, request_ticket, spot, false);
        }
        true
    }

    /// Begins an access-verification mutation on a non-withdrawn spot.
    #[must_use]
    pub fn begin_verify(
        &self,
        spot: MobileChargingSpotDto,
    ) -> Option<MobileChargingMutationRequestDto> {
        let mut state = self.lock_state();
        if state.disposed || self.reconciliation.is_withdrawn(&spot.id) {
            return None;
        }
        state.busy_spot_id = Some(spot.id.clone());
        state.error = None;
        let request_ticket = self.reconciliation.begin_observation();
        Some(MobileChargingMutationRequestDto {
            id: spot.id,
            expected_revision: spot.local_revision,
            vote: None,
            request_ticket,
        })
    }

    /// Finishes an access-verification mutation and reconciles its readback on success.
    #[allow(clippy::needless_pass_by_value, reason = "UniFFI exports own strings")]
    pub fn complete_verify(
        &self,
        id: String,
        request_ticket: u64,
        updated: Option<MobileChargingSpotDto>,
        error: Option<MobileChargingErrorKindDto>,
    ) -> bool {
        self.complete_save(id, request_ticket, updated, error)
    }

    /// Begins resolving or replacing a blocked community operation.
    #[must_use]
    pub fn begin_blocked_mutation(
        &self,
        conflict: MobileChargingSyncConflictDto,
    ) -> Option<MobileChargingBlockedOperationRequestDto> {
        let mut state = self.lock_state();
        if state.disposed {
            return None;
        }
        state.busy_spot_id = Some(conflict.operation_id.clone());
        state.error = None;
        let request_ticket = self.reconciliation.begin_observation();
        Some(MobileChargingBlockedOperationRequestDto {
            operation_id: conflict.operation_id,
            spot_id: conflict.id,
            expected_local_revision: conflict.local_revision,
            request_ticket,
        })
    }

    /// Finishes resolving or replacing a blocked community operation and reconciles its readback.
    #[allow(clippy::needless_pass_by_value, reason = "UniFFI exports own strings")]
    pub fn complete_blocked_mutation(
        &self,
        operation_id: String,
        spot_id: String,
        request_ticket: u64,
        readback: Option<MobileChargingSpotDto>,
        mutation_error: Option<MobileChargingErrorKindDto>,
        readback_failed: bool,
    ) -> bool {
        let mut state = self.lock_state();
        state.clear_busy_if_matching(&operation_id);
        if state.disposed {
            return false;
        }
        if let Some(error) = mutation_error {
            state.error = Some(error);
            return false;
        }
        state.error = None;
        if readback_failed {
            return true;
        }
        let Some(spot) = readback else {
            state.remove_spot_and_clear_selection(&spot_id);
            return true;
        };
        if spot.id != spot_id {
            return false;
        }
        let Some(accepted) = self
            .reconciliation
            .reconcile_resolution(request_ticket, spot)
        else {
            return true;
        };
        update_page_membership(&mut state.spots, &accepted);
        if self.reconciliation.is_withdrawn(&accepted.id) {
            if state.selected.as_ref().map(|selected| selected.id.as_str())
                == Some(accepted.id.as_str())
            {
                state.deselect();
            }
        } else if state.selected.as_ref().map(|selected| selected.id.as_str())
            == Some(accepted.id.as_str())
        {
            state.selected = Some(accepted);
        }
        true
    }

    /// Starts loading durable blocked operations with a monotonic stale-callback generation.
    #[must_use]
    pub fn begin_blocked_operations_load(&self) -> Option<u64> {
        let mut state = self.lock_state();
        if state.disposed {
            return None;
        }
        state.blocked_generation = state.blocked_generation.wrapping_add(1);
        state.loading_blocked_operations = true;
        Some(state.blocked_generation)
    }

    /// Commits a blocked-operations list only when its generation is still current.
    pub fn complete_blocked_operations_load(
        &self,
        generation: u64,
        operations: Vec<MobileChargingSyncConflictDto>,
    ) -> bool {
        let mut state = self.lock_state();
        if state.disposed || state.blocked_generation != generation {
            return false;
        }
        state.blocked_operations = operations;
        state.loading_blocked_operations = false;
        state.blocked_operations_error = None;
        true
    }

    /// Records a blocked-operations load error only when its generation is still current.
    pub fn fail_blocked_operations_load(
        &self,
        generation: u64,
        error: MobileChargingErrorKindDto,
    ) -> bool {
        let mut state = self.lock_state();
        if state.disposed || state.blocked_generation != generation {
            return false;
        }
        state.loading_blocked_operations = false;
        state.blocked_operations_error = Some(error);
        true
    }

    /// Coordinates coalescing and generation tracking for community sync requests.
    #[must_use]
    pub fn request_community_sync(&self, explicit_retry: bool) -> MobileChargingSyncPlanDto {
        let mut state = self.lock_state();
        if state.disposed {
            return MobileChargingSyncPlanDto {
                run_now: false,
                generation: state.sync_generation,
                explicit_retry: false,
            };
        }
        if state.sync_in_flight {
            state.sync_needs_another_run = true;
            state.sync_retry_requested = state.sync_retry_requested || explicit_retry;
            return MobileChargingSyncPlanDto {
                run_now: false,
                generation: state.sync_generation,
                explicit_retry: state.sync_retry_requested,
            };
        }
        state.sync_generation = state.sync_generation.wrapping_add(1);
        state.sync_in_flight = true;
        let retry = explicit_retry || state.sync_retry_requested;
        state.sync_retry_requested = false;
        MobileChargingSyncPlanDto {
            run_now: true,
            generation: state.sync_generation,
            explicit_retry: retry,
        }
    }

    /// Cancels the active community sync generation, optionally clearing queued reruns.
    pub fn cancel_community_sync(&self, clear_queued: bool) {
        let mut state = self.lock_state();
        state.sync_generation = state.sync_generation.wrapping_add(1);
        state.sync_in_flight = false;
        if clear_queued {
            state.sync_needs_another_run = false;
            state.sync_retry_requested = false;
        }
    }

    /// Returns follow-up local refresh work for a completed sync round unless the map is disposed.
    #[must_use]
    pub fn community_sync_round_plan(
        &self,
        result: MobileChargingCommunitySyncStatusDto,
        downloaded_count: u32,
    ) -> MobileChargingSyncStepPlanDto {
        if self.lock_state().disposed {
            return MobileChargingSyncStepPlanDto {
                should_refresh_cache: false,
                should_load_blocked: false,
            };
        }
        MobileChargingSyncStepPlanDto {
            should_refresh_cache: mobile_charging_sync_should_refresh_cache(
                result,
                downloaded_count,
            ),
            should_load_blocked: true,
        }
    }

    /// Returns follow-up local refresh work for a completed sync round if its generation matches.
    #[must_use]
    pub fn finish_community_sync_round(
        &self,
        generation: u64,
        result: MobileChargingCommunitySyncStatusDto,
        downloaded_count: u32,
    ) -> MobileChargingSyncStepPlanDto {
        let state = self.lock_state();
        if state.disposed || state.sync_generation != generation {
            return MobileChargingSyncStepPlanDto {
                should_refresh_cache: false,
                should_load_blocked: false,
            };
        }
        MobileChargingSyncStepPlanDto {
            should_refresh_cache: mobile_charging_sync_should_refresh_cache(
                result,
                downloaded_count,
            ),
            should_load_blocked: true,
        }
    }

    /// Advances to the next queued sync round or releases the in-flight slot.
    #[must_use]
    pub fn next_community_sync_round(&self, generation: u64) -> Option<bool> {
        let mut state = self.lock_state();
        if state.disposed || state.sync_generation != generation {
            return None;
        }
        if state.sync_needs_another_run {
            state.sync_needs_another_run = false;
            let retry = state.sync_retry_requested;
            state.sync_retry_requested = false;
            return Some(retry);
        }
        state.sync_in_flight = false;
        None
    }
}

impl MobileChargingMapOwner {
    fn lock_state(&self) -> std::sync::MutexGuard<'_, MapOwnerState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn issue_discovery_ticket(
        state: &mut MapOwnerState,
        request: ChargingDiscoveryRequest<MobileChargingFilterDto>,
    ) -> MobileChargingDiscoveryTicketDto {
        state.discovery_generation = state.discovery_generation.wrapping_add(1);
        MobileChargingDiscoveryTicketDto {
            generation: state.discovery_generation,
            request: MobileChargingDiscoveryRequestDto {
                bounds: MobileGeoBoundsDto {
                    minimum_latitude_degrees: request.bounds.minimum_latitude_degrees(),
                    maximum_latitude_degrees: request.bounds.maximum_latitude_degrees(),
                    minimum_longitude_degrees: request.bounds.minimum_longitude_degrees(),
                    maximum_longitude_degrees: request.bounds.maximum_longitude_degrees(),
                },
                origin: coordinate_dto(request.origin),
                filter: request.filter,
                limit: request.limit,
            },
        }
    }

    fn begin_vote_locked(
        &self,
        state: &mut MapOwnerState,
        spot: MobileChargingSpotDto,
        selection: MobileChargingVoteDto,
    ) -> MobileChargingVoteStart {
        if self.reconciliation.is_withdrawn(&spot.id) {
            return MobileChargingVoteStart::Withdrawn;
        }
        if state.pending_vote_ids.contains(&spot.id)
            || state.pending_withdrawal_ids.contains(&spot.id)
        {
            return MobileChargingVoteStart::Busy;
        }
        let vote = ride_maps::ChargingVote::from(selection)
            .select(spot.vote.map(Into::into))
            .map(Into::into);
        state.pending_vote_ids.insert(spot.id.clone());
        state.busy_spot_id = Some(spot.id.clone());
        state.vote_error = None;
        let request_ticket = self.reconciliation.begin_observation();
        MobileChargingVoteStart::Start {
            request: MobileChargingMutationRequestDto {
                id: spot.id,
                expected_revision: spot.local_revision,
                vote,
                request_ticket,
            },
        }
    }

    fn apply_readback_locked(
        &self,
        state: &mut MapOwnerState,
        request_ticket: u64,
        spot: MobileChargingSpotDto,
        establish_selection: bool,
    ) {
        let spot_id = spot.id.clone();
        let Some(accepted) = self.reconciliation.reconcile_readback(request_ticket, spot) else {
            if self.reconciliation.is_withdrawn(&spot_id) {
                state.remove_spot_and_clear_selection(&spot_id);
            }
            return;
        };
        let visible = mobile_charging_is_visible_status(accepted.status);
        update_page_membership(&mut state.spots, &accepted);
        let matches_selected = state
            .selected
            .as_ref()
            .is_some_and(|selected| selected.id == accepted.id);
        if self.reconciliation.is_withdrawn(&accepted.id) {
            if matches_selected {
                state.deselect();
            }
        } else if matches_selected {
            state.selected = Some(accepted);
        } else if establish_selection && visible {
            state.selected = Some(accepted);
            state.vote_error = None;
        }
    }
}

fn update_page_membership(spots: &mut Vec<MobileChargingSpotDto>, spot: &MobileChargingSpotDto) {
    if mobile_charging_is_visible_status(spot.status) {
        if let Some(existing) = spots.iter_mut().find(|existing| existing.id == spot.id) {
            *existing = spot.clone();
        }
    } else {
        spots.retain(|existing| existing.id != spot.id);
    }
}

fn coordinate_dto(value: ride_maps::Coordinate) -> MobileMapCoordinateDto {
    MobileMapCoordinateDto {
        latitude_degrees: value.latitude_degrees(),
        longitude_degrees: value.longitude_degrees(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MobileChargingCostDto;

    fn bounds(lat: f64) -> MobileGeoBoundsDto {
        MobileGeoBoundsDto {
            minimum_latitude_degrees: lat,
            maximum_latitude_degrees: lat + 1.0,
            minimum_longitude_degrees: 0.0,
            maximum_longitude_degrees: 1.0,
        }
    }

    fn spot(id: &str, revision: u64, status: MobileChargingStatusDto) -> MobileChargingSpotDto {
        MobileChargingSpotDto {
            id: id.into(),
            input: None,
            owned: true,
            status,
            local_revision: revision,
            remote_id: None,
            remote_revision: revision,
            change_sequence: revision,
            verified_at_ms: None,
            vote: None,
            vote_revision: 0,
            votes_up: 4,
            votes_down: 1,
            pending_operations: 0,
            pending_vote: false,
        }
    }

    fn page(spots: Vec<MobileChargingSpotDto>, cursor: Option<&str>) -> MobileChargingPageDto {
        MobileChargingPageDto {
            spots,
            next_cursor: cursor.map(|id| MobileMapPointCursorDto { id: id.into() }),
        }
    }

    fn conflict(operation_id: &str, spot_id: &str, revision: u64) -> MobileChargingSyncConflictDto {
        MobileChargingSyncConflictDto {
            operation_id: operation_id.into(),
            action: super::super::MobileChargingPendingActionDto::Edit,
            id: spot_id.into(),
            local_revision: revision,
            input: None,
            remote_input: None,
            remote_status: None,
            reason: MobileChargingBlockReasonDto::Conflict,
            can_rebase: false,
        }
    }

    #[test]
    fn database_policy_constants_and_error_fallbacks_are_shared() {
        assert_eq!(mobile_charging_map_page_size(), 100);
        assert_eq!(mobile_charging_map_result_limit(), 500);
        assert_eq!(mobile_charging_map_new_spot_id(), "__new_charging_spot__");
        assert_eq!(
            mobile_charging_fallback_error(MobileChargingDatabaseFailureStage::Open),
            MobileChargingError::Unavailable
        );
        assert_eq!(
            mobile_charging_fallback_error(MobileChargingDatabaseFailureStage::Operation),
            MobileChargingError::StorageFailure
        );
        assert_eq!(
            mobile_charging_error_kind(MobileChargingError::Conflict),
            MobileChargingErrorKindDto::Conflict
        );
        assert!(mobile_charging_is_visible_status(
            MobileChargingStatusDto::Queued
        ));
        assert!(mobile_charging_is_visible_status(
            MobileChargingStatusDto::Published
        ));
        assert!(!mobile_charging_is_visible_status(
            MobileChargingStatusDto::Hidden
        ));
        assert!(!mobile_charging_is_visible_status(
            MobileChargingStatusDto::Withdrawn
        ));
        assert!(!mobile_charging_is_visible_status(
            MobileChargingStatusDto::Removed
        ));
    }

    #[test]
    fn effective_sync_status_and_refresh_policy_follow_precedence_rules() {
        assert_eq!(
            mobile_charging_effective_sync_status(
                MobileChargingCommunitySyncStatusDto::Pending,
                None,
                vec![
                    MobileChargingBlockReasonDto::Invalid,
                    MobileChargingBlockReasonDto::Conflict,
                ],
            ),
            MobileChargingCommunitySyncStatusDto::Conflict
        );
        assert_eq!(
            mobile_charging_effective_sync_status(
                MobileChargingCommunitySyncStatusDto::Synced,
                None,
                vec![MobileChargingBlockReasonDto::Invalid],
            ),
            MobileChargingCommunitySyncStatusDto::Rejected
        );
        assert_eq!(
            mobile_charging_effective_sync_status(
                MobileChargingCommunitySyncStatusDto::Offline,
                None,
                vec![MobileChargingBlockReasonDto::Conflict],
            ),
            MobileChargingCommunitySyncStatusDto::Offline
        );
        assert_eq!(
            mobile_charging_effective_sync_status(
                MobileChargingCommunitySyncStatusDto::Pending,
                Some(MobileChargingErrorKindDto::StorageFailure),
                vec![MobileChargingBlockReasonDto::Conflict],
            ),
            MobileChargingCommunitySyncStatusDto::Pending
        );
        assert!(mobile_charging_sync_should_refresh_cache(
            MobileChargingCommunitySyncStatusDto::Offline,
            1
        ));
        assert!(!mobile_charging_sync_should_refresh_cache(
            MobileChargingCommunitySyncStatusDto::Offline,
            0
        ));
        assert!(mobile_charging_sync_should_refresh_cache(
            MobileChargingCommunitySyncStatusDto::Synced,
            0
        ));
    }

    #[test]
    fn superseded_page_and_append_pagination_follow_owner_ordering() {
        let owner = MobileChargingMapOwner::new(MobileChargingFilterDto::default());
        assert!(owner.begin_page_load(false).is_none());

        assert!(owner.set_viewport(bounds(1.0)));
        let old_req = owner.begin_page_load(false).expect("first load admitted");
        assert!(owner.begin_page_load(true).is_none());

        assert!(owner.set_viewport(bounds(2.0)));
        let new_req = owner.begin_page_load(false).expect("new load admitted");
        let applied_new = owner.complete_page_load(
            new_req.generation,
            new_req.request_ticket,
            false,
            page(
                vec![spot("new", 1, MobileChargingStatusDto::Published)],
                Some("c1"),
            ),
        );
        assert!(applied_new.applied);
        let applied_old = owner.complete_page_load(
            old_req.generation,
            old_req.request_ticket,
            false,
            page(
                vec![spot("old", 1, MobileChargingStatusDto::Published)],
                None,
            ),
        );
        assert!(!applied_old.applied);
        assert_eq!(
            owner
                .snapshot()
                .spots
                .iter()
                .map(|s| s.id.as_str())
                .collect::<Vec<_>>(),
            vec!["new"]
        );
        assert!(owner.snapshot().has_more);

        let append_req = owner.begin_page_load(true).expect("append admitted");
        assert_eq!(
            append_req.cursor.as_ref().map(|c| c.id.as_str()),
            Some("c1")
        );
        assert!(owner.begin_page_load(true).is_none());
        let applied_append = owner.complete_page_load(
            append_req.generation,
            append_req.request_ticket,
            true,
            page(
                vec![spot("second", 1, MobileChargingStatusDto::Published)],
                None,
            ),
        );
        assert!(applied_append.applied);
        let snap = owner.snapshot();
        assert_eq!(
            snap.spots.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(),
            vec!["new", "second"]
        );
        assert!(!snap.has_more);
        assert!(!snap.limit_reached);
    }

    #[test]
    fn result_limit_caps_page_at_five_hundred_and_blocks_further_appends() {
        let owner = MobileChargingMapOwner::new(MobileChargingFilterDto::default());
        owner.set_viewport(bounds(0.0));
        let req = owner.begin_page_load(false).expect("load admitted");
        let rows: Vec<_> = (0..501)
            .map(|i| spot(&format!("spot-{i}"), 1, MobileChargingStatusDto::Published))
            .collect();
        assert!(
            owner
                .complete_page_load(
                    req.generation,
                    req.request_ticket,
                    false,
                    page(rows, Some("more"))
                )
                .applied
        );
        let snap = owner.snapshot();
        assert_eq!(snap.spots.len(), 500);
        assert!(snap.limit_reached);
        assert!(!snap.has_more);
        assert!(owner.begin_page_load(true).is_none());
    }

    #[test]
    fn filter_change_clears_results_selection_and_invalidates_inflight_query() {
        let owner = MobileChargingMapOwner::new(MobileChargingFilterDto::default());
        owner.set_viewport(bounds(0.0));
        let req = owner.begin_page_load(false).expect("load admitted");
        assert!(
            owner
                .complete_page_load(
                    req.generation,
                    req.request_ticket,
                    false,
                    page(
                        vec![spot("a", 1, MobileChargingStatusDto::Published)],
                        Some("c1")
                    ),
                )
                .applied
        );
        assert!(owner.select_cached_id(Some("a".into())));
        let stale_req = owner.begin_page_load(false).expect("reload admitted");

        let paid_filter = MobileChargingFilterDto {
            cost: Some(MobileChargingCostDto::Paid),
            ..MobileChargingFilterDto::default()
        };
        assert!(owner.set_filter(paid_filter));
        assert!(
            !owner
                .complete_page_load(
                    stale_req.generation,
                    stale_req.request_ticket,
                    false,
                    page(vec![spot("a", 2, MobileChargingStatusDto::Published)], None),
                )
                .applied
        );

        let snap = owner.snapshot();
        assert_eq!(snap.spots, [] as [MobileChargingSpotDto; 0]);
        assert!(snap.selected.is_none());
        assert!(snap.cursor.is_none());
        assert!(!snap.has_more);
        assert_eq!(snap.query_id, 2);
    }

    #[test]
    fn stale_selection_and_blocked_operations_callbacks_are_rejected() {
        let owner = MobileChargingMapOwner::new(MobileChargingFilterDto::default());
        let first_sel = owner
            .begin_selection_read(Some("a".into()))
            .expect("first selection");
        let second_sel = owner
            .begin_selection_read(Some("b".into()))
            .expect("second selection");

        assert!(!owner.complete_selection_read(
            first_sel.selection_generation,
            first_sel.request_ticket,
            "a".into(),
            Some(spot("a", 1, MobileChargingStatusDto::Published)),
        ));
        assert!(!owner.fail_selection_read(
            first_sel.selection_generation,
            MobileChargingErrorKindDto::StorageFailure,
        ));
        assert!(owner.complete_selection_read(
            second_sel.selection_generation,
            second_sel.request_ticket,
            "b".into(),
            Some(spot("b", 1, MobileChargingStatusDto::Published)),
        ));
        assert_eq!(
            owner.snapshot().selected.as_ref().map(|s| s.id.as_str()),
            Some("b")
        );

        let first_blocked = owner
            .begin_blocked_operations_load()
            .expect("first blocked");
        let second_blocked = owner
            .begin_blocked_operations_load()
            .expect("second blocked");
        assert!(owner.complete_blocked_operations_load(
            second_blocked,
            vec![conflict("op-new", "b", 2)],
        ));
        assert!(
            !owner
                .complete_blocked_operations_load(first_blocked, vec![conflict("op-old", "a", 1)],)
        );
        assert_eq!(owner.snapshot().blocked_operations.len(), 1);
        assert_eq!(
            owner.snapshot().blocked_operations[0].operation_id,
            "op-new"
        );
    }

    #[test]
    fn vote_withdrawal_and_resolution_enforce_ownership_and_fences() {
        let owner = MobileChargingMapOwner::new(MobileChargingFilterDto::default());
        let saved = spot("owned", 7, MobileChargingStatusDto::Published);
        let mut unowned = saved.clone();
        unowned.id = "other".into();
        unowned.owned = false;

        owner.set_viewport(bounds(0.0));
        let req = owner.begin_page_load(false).expect("load admitted");
        assert!(
            owner
                .complete_page_load(
                    req.generation,
                    req.request_ticket,
                    false,
                    page(vec![saved.clone()], None),
                )
                .applied
        );
        assert!(owner.select_spot(saved.clone()));

        assert_eq!(
            owner.begin_withdrawal(unowned),
            MobileChargingWithdrawalStart::NotOwned
        );

        let MobileChargingVoteStart::Start { request: vote_req } =
            owner.begin_selected_vote(MobileChargingVoteDto::Up, Some("owned".into()))
        else {
            panic!("expected vote start");
        };
        assert_eq!(vote_req.vote, Some(MobileChargingVoteDto::Up));
        assert_eq!(
            owner.begin_selected_vote(MobileChargingVoteDto::Down, None),
            MobileChargingVoteStart::Busy
        );
        assert_eq!(
            owner.begin_withdrawal(saved.clone()),
            MobileChargingWithdrawalStart::Busy
        );
        let vote_ticket = owner.begin_observation();
        let tombstone = spot("owned", 8, MobileChargingStatusDto::Removed);
        assert!(owner.complete_vote(
            "owned".into(),
            Some(vote_ticket),
            Some(tombstone.clone()),
            None
        ));
        assert_eq!(owner.snapshot().spots, [] as [MobileChargingSpotDto; 0]);
        assert_eq!(owner.snapshot().selected, Some(tombstone));

        let MobileChargingWithdrawalStart::Start {
            request: withdraw_req,
        } = owner.begin_withdrawal(saved.clone())
        else {
            panic!("expected withdrawal start");
        };
        assert!(owner.complete_withdrawal(withdraw_req.id, withdraw_req.expected_revision, None));
        assert!(owner.is_withdrawn("owned".into()));
        assert!(owner.snapshot().selected.is_none());
        assert_eq!(
            owner.begin_withdrawal(saved),
            MobileChargingWithdrawalStart::AlreadyWithdrawn
        );
        assert_eq!(
            owner.begin_vote(
                spot("owned", 8, MobileChargingStatusDto::Published),
                MobileChargingVoteDto::Up
            ),
            MobileChargingVoteStart::Withdrawn
        );

        let read_req = owner
            .begin_spot_read("owned".into())
            .expect("read admitted");
        let restored = spot("owned", 9, MobileChargingStatusDto::Published);
        assert!(owner.complete_resolution_read(
            read_req.query_generation,
            read_req.selection_generation,
            read_req.request_ticket,
            "owned".into(),
            Some(restored),
        ));
        assert!(!owner.is_withdrawn("owned".into()));
    }

    #[test]
    fn dispose_invalidates_inflight_operations_and_blocks_new_work() {
        let owner = MobileChargingMapOwner::new(MobileChargingFilterDto::default());
        owner.set_viewport(bounds(0.0));
        let page_req = owner.begin_page_load(false).expect("page admitted");
        let sel_req = owner
            .begin_selection_read(Some("a".into()))
            .expect("sel admitted");
        let blocked_gen = owner
            .begin_blocked_operations_load()
            .expect("blocked admitted");
        let sync_plan = owner.request_community_sync(false);
        assert!(sync_plan.run_now);

        owner.dispose();
        assert!(owner.snapshot().disposed);
        assert!(owner.begin_page_load(false).is_none());
        assert!(owner.begin_selection_read(Some("b".into())).is_none());
        assert!(owner.begin_blocked_operations_load().is_none());
        assert!(!owner.request_community_sync(true).run_now);

        assert!(
            !owner
                .complete_page_load(
                    page_req.generation,
                    page_req.request_ticket,
                    false,
                    page(vec![spot("a", 1, MobileChargingStatusDto::Published)], None),
                )
                .applied
        );
        assert!(!owner.complete_selection_read(
            sel_req.selection_generation,
            sel_req.request_ticket,
            "a".into(),
            Some(spot("a", 1, MobileChargingStatusDto::Published)),
        ));
        assert!(
            !owner.complete_blocked_operations_load(blocked_gen, vec![conflict("op", "a", 1)],)
        );
        let step = owner.finish_community_sync_round(
            sync_plan.generation,
            MobileChargingCommunitySyncStatusDto::Synced,
            2,
        );
        assert!(!step.should_refresh_cache);
        assert!(!step.should_load_blocked);
        assert!(
            owner
                .next_community_sync_round(sync_plan.generation)
                .is_none()
        );
    }

    #[test]
    fn community_sync_round_plan_respects_dispose_and_refresh_policy() {
        let owner = MobileChargingMapOwner::new(MobileChargingFilterDto::default());
        assert_eq!(
            owner.community_sync_round_plan(MobileChargingCommunitySyncStatusDto::Offline, 0),
            MobileChargingSyncStepPlanDto {
                should_refresh_cache: false,
                should_load_blocked: true,
            }
        );
        assert_eq!(
            owner.community_sync_round_plan(MobileChargingCommunitySyncStatusDto::Offline, 2),
            MobileChargingSyncStepPlanDto {
                should_refresh_cache: true,
                should_load_blocked: true,
            }
        );
        assert_eq!(
            owner.community_sync_round_plan(
                MobileChargingCommunitySyncStatusDto::RegistrationUncertain,
                0
            ),
            MobileChargingSyncStepPlanDto {
                should_refresh_cache: false,
                should_load_blocked: true,
            }
        );
        owner.dispose();
        assert_eq!(
            owner.community_sync_round_plan(MobileChargingCommunitySyncStatusDto::Synced, 5),
            MobileChargingSyncStepPlanDto {
                should_refresh_cache: false,
                should_load_blocked: false,
            }
        );
    }

    #[test]
    fn community_sync_coalesces_requests_and_drops_cancelled_background_run() {
        let owner = MobileChargingMapOwner::new(MobileChargingFilterDto::default());
        let first = owner.request_community_sync(false);
        assert!(first.run_now);
        assert!(!first.explicit_retry);

        owner.cancel_community_sync(false);
        let second = owner.request_community_sync(false);
        assert!(second.run_now);
        assert_ne!(second.generation, first.generation);

        let stale_step = owner.finish_community_sync_round(
            first.generation,
            MobileChargingCommunitySyncStatusDto::Synced,
            1,
        );
        assert!(!stale_step.should_refresh_cache);
        assert!(!stale_step.should_load_blocked);

        let queued = owner.request_community_sync(true);
        assert!(!queued.run_now);
        let step = owner.finish_community_sync_round(
            second.generation,
            MobileChargingCommunitySyncStatusDto::Synced,
            2,
        );
        assert!(step.should_refresh_cache);
        assert!(step.should_load_blocked);
        assert_eq!(
            owner.next_community_sync_round(second.generation),
            Some(true)
        );
        assert_eq!(owner.next_community_sync_round(second.generation), None);
    }

    #[test]
    fn community_sync_queued_map_rounds_preserve_retry_across_background_cancel() {
        let owner = MobileChargingMapOwner::new(MobileChargingFilterDto::default());
        let first = owner.request_community_sync(false);
        assert!(first.run_now);
        assert!(!first.explicit_retry);

        let overlap_plain = owner.request_community_sync(false);
        assert!(!overlap_plain.run_now);
        assert!(!overlap_plain.explicit_retry);

        let overlap_retry = owner.request_community_sync(true);
        assert!(!overlap_retry.run_now);
        assert!(overlap_retry.explicit_retry);

        let overlap_after_retry = owner.request_community_sync(false);
        assert!(!overlap_after_retry.run_now);
        assert!(overlap_after_retry.explicit_retry);

        owner.cancel_community_sync(false);
        let resumed = owner.request_community_sync(false);
        assert!(resumed.run_now);
        assert!(resumed.explicit_retry);
        assert_ne!(resumed.generation, first.generation);

        assert!(!owner.request_community_sync(false).run_now);
        owner.cancel_community_sync(true);
        let fresh = owner.request_community_sync(false);
        assert!(fresh.run_now);
        assert!(!fresh.explicit_retry);
    }

    #[test]
    fn discovery_generation_drops_cancelled_search_and_rearms_after_download() {
        let owner = MobileChargingMapOwner::new(MobileChargingFilterDto::default());
        let origin = MobileMapCoordinateDto {
            latitude_degrees: 39.74,
            longitude_degrees: -104.99,
        };
        assert!(owner.set_user_location(origin).is_none());
        owner.set_viewport(bounds(0.0));
        let req = owner.begin_page_load(false).expect("page admitted");
        let applied = owner.complete_page_load(
            req.generation,
            req.request_ticket,
            false,
            page(vec![], None),
        );
        let first_ticket = applied.discovery.expect("empty viewport starts discovery");
        assert!(owner.complete_discovery(first_ticket.generation, None));

        let rearmed = owner
            .rearm_empty_initial_discovery(1)
            .expect("download rearms empty discovery");
        assert_ne!(rearmed.generation, first_ticket.generation);
        let target = MobileMapCoordinateDto {
            latitude_degrees: 39.80,
            longitude_degrees: -105.04,
        };
        owner.cancel_automatic_discovery();
        assert!(!owner.complete_discovery(rearmed.generation, Some(target)));
        assert_eq!(owner.consume_discovery_target(), None);
    }

    #[test]
    fn advance_query_and_blocked_mutation_preserve_durable_resolution_semantics() {
        let owner = MobileChargingMapOwner::new(MobileChargingFilterDto::default());
        owner.advance_query();
        assert_eq!(owner.snapshot().query_id, 1);

        owner.set_viewport(bounds(0.0));
        let page_req = owner.begin_page_load(false).expect("page admitted");
        let existing = spot("a", 2, MobileChargingStatusDto::Published);
        assert!(
            owner
                .complete_page_load(
                    page_req.generation,
                    page_req.request_ticket,
                    false,
                    page(vec![existing.clone()], None),
                )
                .applied
        );
        assert!(owner.select_spot(existing.clone()));

        let read_failed_req = owner
            .begin_blocked_mutation(conflict("op-1", "a", 2))
            .expect("blocked mutation admitted");
        assert!(owner.complete_blocked_mutation(
            read_failed_req.operation_id,
            read_failed_req.spot_id,
            read_failed_req.request_ticket,
            None,
            None,
            true,
        ));
        assert_eq!(owner.snapshot().spots, vec![existing.clone()]);
        assert_eq!(owner.snapshot().selected, Some(existing));

        let deleted_req = owner
            .begin_blocked_mutation(conflict("op-2", "a", 2))
            .expect("second blocked mutation admitted");
        assert!(owner.complete_blocked_mutation(
            deleted_req.operation_id,
            deleted_req.spot_id,
            deleted_req.request_ticket,
            None,
            None,
            false,
        ));
        assert_eq!(owner.snapshot().spots, [] as [MobileChargingSpotDto; 0]);
        assert!(owner.snapshot().selected.is_none());
    }

    #[test]
    fn sync_selected_read_rejects_stale_selection_and_keeps_remote_tombstone() {
        let owner = MobileChargingMapOwner::new(MobileChargingFilterDto::default());
        owner.set_viewport(bounds(0.0));
        let page_req = owner.begin_page_load(false).expect("page admitted");
        let first = spot("a", 1, MobileChargingStatusDto::Published);
        let second = spot("b", 1, MobileChargingStatusDto::Published);
        assert!(
            owner
                .complete_page_load(
                    page_req.generation,
                    page_req.request_ticket,
                    false,
                    page(vec![first.clone(), second.clone()], None),
                )
                .applied
        );
        assert!(owner.select_spot(first));
        let stale_sync = owner
            .begin_sync_selected_read()
            .expect("sync read admitted");
        assert!(owner.select_spot(second));
        assert!(!owner.complete_sync_selected_read(
            stale_sync.query_generation,
            stale_sync.selection_generation,
            stale_sync.request_ticket,
            stale_sync.id,
            Some(spot("a", 2, MobileChargingStatusDto::Removed)),
        ));
        assert_eq!(
            owner.snapshot().selected.as_ref().map(|s| s.id.as_str()),
            Some("b")
        );

        let current_sync = owner
            .begin_sync_selected_read()
            .expect("current sync read admitted");
        let tombstone = spot("b", 2, MobileChargingStatusDto::Removed);
        assert!(owner.complete_sync_selected_read(
            current_sync.query_generation,
            current_sync.selection_generation,
            current_sync.request_ticket,
            current_sync.id,
            Some(tombstone.clone()),
        ));
        assert_eq!(owner.snapshot().selected, Some(tombstone));
        assert_eq!(
            owner
                .snapshot()
                .spots
                .iter()
                .map(|s| s.id.as_str())
                .collect::<Vec<_>>(),
            vec!["a"]
        );
    }
}
