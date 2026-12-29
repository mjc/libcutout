//! Shared Rust owner for ride-history query generations, paging/cursor state,
//! stale callback rejection, selected detail/viewport admission, and route
//! thumbnail admission across iOS and Android.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

use cutout_ride_maps::MAX_ROUTE_DISPLAY_POINTS;
use libcutout_persistence::{
    DEFAULT_HISTORY_PAGE_LIMIT, DEFAULT_HISTORY_RECENT_WINDOW_MILLISECONDS,
};

use crate::{MobileRideCursorDto, MobileRideHistoryFilterDto};

const MAX_THUMBNAIL_BATCH: usize = 64;
const SEARCH_DEBOUNCE_MS: u32 = 250;

/// Distinguish display budget omissions from points outside the chosen viewport.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileHistoryRouteOmissions {
    pub points: bool,
    pub segments: bool,
}

#[uniffi::export]
#[must_use]
pub fn mobile_history_route_omissions(
    displayed_points: u64,
    candidate_points: u64,
    displayed_segments: u64,
    candidate_segments: u64,
) -> MobileHistoryRouteOmissions {
    MobileHistoryRouteOmissions {
        points: displayed_points < candidate_points,
        segments: displayed_segments < candidate_segments,
    }
}

/// Coarse date-window filter for the ride-history list.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, uniffi::Enum)]
pub enum MobileHistoryDateRangeDto {
    /// Rides started within the trailing 30-day window.
    #[default]
    Last30Days,
    /// Rides from all time.
    AllTime,
}

/// Minimal ride identity and metadata tracked by the history owner.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileHistoryListItemDto {
    /// Stable client-canonical ride key (UUID string on iOS, lowercase hex on Android).
    pub ride_id: String,
    /// Ride creation timestamp in Unix epoch milliseconds.
    pub created_at_ms: u64,
    /// Stored route point count used for thumbnail freshness checks.
    pub point_count: u64,
}

/// Selected 7-day weekly bucket bounds used to scope the history query.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileHistoryWeekWindowDto {
    /// Bucket index (`0` = oldest week, `7` = current trailing week).
    pub week_index: u8,
    /// Inclusive window start timestamp in Unix epoch milliseconds.
    pub week_start_ms: u64,
    /// Window end timestamp in Unix epoch milliseconds.
    pub week_end_ms: u64,
}

/// Opaque Rust-issued ticket for one reload or cursor page query.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileHistoryQueryTicketDto {
    /// Rust-owned monotonic query generation. Native code must only pass it back.
    pub generation: u64,
    /// Rust-owned selection epoch captured when the reload began.
    pub selection_epoch: u64,
    /// `true` for a cursor append page, `false` for a first-page reload.
    pub is_page: bool,
    /// Cursor to supply to the database query (`None` for reload).
    pub cursor: Option<MobileRideCursorDto>,
    /// Rust-assembled history filter for this query.
    pub filter: MobileRideHistoryFilterDto,
    /// Wall-clock snapshot timestamp to pair with snapshot analytics.
    pub now_wall_clock_ms: u64,
    /// Bounded page limit from Rust.
    pub limit: u32,
    /// Explicitly requested ride ID to retain/select across reload, if any.
    pub requested_ride_id: Option<String>,
    /// Previously selected ride ID to preserve if still matching the filter.
    pub selection_to_preserve: Option<String>,
    /// A list preview is retained without opening a detail screen.
    pub preview_to_preserve: Option<String>,
    /// Row count to reload when preserving paginated list depth.
    pub retain_count: u32,
}

/// Opaque Rust-issued ticket for one ride detail load.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileHistoryDetailTicketDto {
    /// Rust-owned monotonic detail generation. Native code must only pass it back.
    pub generation: u64,
    /// Requested ride identifier.
    pub ride_id: String,
    /// Clamped route display budget from Rust.
    pub route_budget: u32,
    /// Requested detail timeline point limit.
    pub timeline_max_points: u32,
}

/// Opaque Rust-issued ticket for one detail viewport reprojection.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileHistoryViewportTicketDto {
    /// Rust-owned detail generation that owned the base projection.
    pub detail_generation: u64,
    /// Rust-owned monotonic viewport generation.
    pub viewport_generation: u64,
    /// Selected ride identifier.
    pub ride_id: String,
    /// Base projection ride identifier validated at admission time.
    pub projection_ride_id: String,
    /// Clamped route display budget from Rust.
    pub budget: u32,
}

/// Opaque Rust-issued ticket for one bounded thumbnail projection batch.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileHistoryThumbnailTicketDto {
    /// Rust-owned monotonic thumbnail generation.
    pub generation: u64,
    /// Ride identifiers admitted for thumbnail projection (at most 64).
    pub ride_ids: Vec<String>,
    /// Point counts corresponding 1:1 with `ride_ids`.
    pub point_counts: Vec<u64>,
    /// Maximum vertices per projected thumbnail.
    pub max_points_per_ride: u32,
}

/// Rust-owned next action for selecting or reloading a ride.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileHistorySelectionActionDto {
    /// No action needed.
    None,
    /// Trigger a history reload (optionally requesting `ride_id`).
    Load { ride_id: Option<String> },
    /// Select `ride_id` from the known history list.
    Select { ride_id: String },
}

/// Outcome returned when a reload or page query completes or fails.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "UniFFI record exposes independent history query outcome flags"
)]
pub struct MobileHistoryQueryOutcomeDto {
    /// `true` when the callback belongs to the current Rust generation.
    pub admitted: bool,
    /// `true` when a newer selection or close occurred while this reload was in flight.
    pub selection_changed: bool,
    /// Canonical deduplicated ride IDs in display order.
    pub unique_ride_ids: Vec<String>,
    /// Whether another page cursor is available.
    pub can_load_more: bool,
    /// Updated paging cursor owned by Rust.
    pub next_cursor: Option<MobileRideCursorDto>,
    /// Follow-up selection action decided by Rust.
    pub selection_action: MobileHistorySelectionActionDto,
    /// `true` when an explicit `requested_ride_id` was absent from the reload result.
    pub selected_ride_missing: bool,
    /// `true` when native should clear any rendered selection projection.
    pub clear_selected: bool,
    /// `true` when native should clear overview analytics after an empty failure.
    pub clear_analytics: bool,
    /// `true` when native should clear any list preview ride that disappeared.
    pub clear_preview: bool,
}

/// Result of attempting to begin a ride detail selection.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileHistoryBeginSelectionDto {
    /// Ticket to execute and commit, or `None` if rejected (e.g., unknown required ride).
    pub ticket: Option<MobileHistoryDetailTicketDto>,
    /// `true` when switching from a different ride (or no ride).
    pub selecting_different_ride: bool,
    /// `true` when the existing route projection already belongs to this ride.
    pub retain_matching_route: bool,
}

/// Outcome returned when a detail load or viewport reprojection commits.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "UniFFI record exposes independent history detail outcome flags"
)]
pub struct MobileHistoryDetailOutcomeDto {
    /// `true` when the callback belongs to the current Rust generation and selection.
    pub admitted: bool,
    /// Ride identifier associated with the committed projection.
    pub ride_id: String,
    /// `true` when the map camera should fit this route.
    pub fit_camera: bool,
    /// Combined truncation flag across source and viewport projections.
    pub points_truncated: bool,
    /// Combined segment omission flag across source and viewport projections.
    pub segments_omitted_by_budget: bool,
}

/// Result of resetting all active history filters.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileHistoryClearFiltersOutcomeDto {
    /// `true` when any filter or search value changed.
    pub changed: bool,
    /// `true` when the search text was non-empty before clearing.
    pub search_changed: bool,
    /// `true` when only the weekly bucket filter had been active.
    pub only_week_filter: bool,
}

/// Read-only view projection owned by [`MobileRideHistoryOwner`].
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "UniFFI record exposes independent history UI state flags"
)]
pub struct MobileHistoryStateSnapshotDto {
    pub selected_ride_id: Option<String>,
    pub preview_ride_id: Option<String>,
    pub projection_ride_id: Option<String>,
    pub listed_ride_ids: Vec<String>,
    pub can_load_more: bool,
    pub next_cursor: Option<MobileRideCursorDto>,
    pub loading: bool,
    pub loading_more: bool,
    pub route_loading: bool,
    pub detail_route_loading: bool,
    pub date_range: MobileHistoryDateRangeDto,
    pub vehicle_filter: Option<String>,
    pub search_text: String,
    pub include_short_rides: bool,
    pub selected_week: Option<MobileHistoryWeekWindowDto>,
    pub has_active_filters: bool,
    pub search_debounce_ms: u32,
    pub error: Option<String>,
    pub route_error: Option<String>,
    pub detail_route_error: Option<String>,
    pub points_truncated: bool,
    pub segments_omitted_by_budget: bool,
    pub camera_fit_version: u64,
    pub detail_camera_fit_version: u64,
    pub projection_version: u64,
    pub detail_projection_version: u64,
    /// Debug/UI-test summary formatted inside Rust so native clients never read generation counters.
    pub ui_test_readback: String,
}

#[derive(Debug, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "Tracks independent loading, filter, and truncation flags"
)]
struct HistoryOwnerState {
    query_generation: u64,
    selection_epoch: u64,
    detail_generation: u64,
    viewport_generation: u64,
    thumbnail_generation: u64,

    chart_clock_ms: u64,
    query_date_after_ms: Option<u64>,
    next_cursor: Option<MobileRideCursorDto>,

    date_range: MobileHistoryDateRangeDto,
    vehicle_filter: Option<String>,
    search_text: String,
    include_short_rides: bool,
    selected_week: Option<MobileHistoryWeekWindowDto>,

    listed_items: Vec<MobileHistoryListItemDto>,
    thumbnail_point_counts: HashMap<String, u64>,

    selected_ride_id: Option<String>,
    preview_ride_id: Option<String>,
    projection_ride_id: Option<String>,

    source_points_omitted_by_budget: bool,
    source_segments_omitted_by_budget: bool,
    points_truncated: bool,
    segments_omitted_by_budget: bool,

    loading: bool,
    loading_more: bool,
    route_loading: bool,
    detail_route_loading: bool,

    error: Option<String>,
    route_error: Option<String>,
    detail_route_error: Option<String>,

    camera_fit_version: u64,
    detail_camera_fit_version: u64,
    projection_version: u64,
    detail_projection_version: u64,
}

impl HistoryOwnerState {
    fn contains_ride(&self, ride_id: &str) -> bool {
        self.listed_items.iter().any(|item| item.ride_id == ride_id)
    }

    fn has_active_filters(&self) -> bool {
        mobile_normalize_history_search_text(self.search_text.clone()).is_some()
            || self.date_range != MobileHistoryDateRangeDto::Last30Days
            || self.vehicle_filter.is_some()
            || self.include_short_rides
            || self.selected_week.is_some()
    }

    fn build_filter(&self, now_wall_clock_ms: u64) -> MobileRideHistoryFilterDto {
        let (created_after_milliseconds, created_before_exclusive_milliseconds) =
            if let Some(week) = self.selected_week {
                let before = if week.week_index == 7 {
                    week.week_end_ms.checked_add(1)
                } else {
                    Some(week.week_end_ms)
                };
                (Some(week.week_start_ms), before)
            } else {
                let after = self.query_date_after_ms.or_else(|| {
                    (self.date_range == MobileHistoryDateRangeDto::Last30Days).then(|| {
                        now_wall_clock_ms.saturating_sub(DEFAULT_HISTORY_RECENT_WINDOW_MILLISECONDS)
                    })
                });
                (after, None)
            };

        MobileRideHistoryFilterDto {
            created_after_milliseconds,
            vehicle_identity: self.vehicle_filter.clone(),
            search_text: mobile_normalize_history_search_text(self.search_text.clone()),
            include_short_rides: self.include_short_rides,
            created_before_exclusive_milliseconds,
        }
    }

    fn invalidate_projection_work(&mut self) {
        self.detail_generation = self.detail_generation.wrapping_add(1);
        self.viewport_generation = self.viewport_generation.wrapping_add(1);
    }

    fn clear_projection_state(&mut self) {
        self.projection_ride_id = None;
        self.source_points_omitted_by_budget = false;
        self.source_segments_omitted_by_budget = false;
        self.points_truncated = false;
        self.segments_omitted_by_budget = false;
        self.projection_version = self.projection_version.wrapping_add(1);
        self.detail_projection_version = self.detail_projection_version.wrapping_add(1);
    }

    fn stale_thumbnail_items(
        &self,
        items: &[MobileHistoryListItemDto],
    ) -> Vec<MobileHistoryListItemDto> {
        items
            .iter()
            .filter(|item| {
                item.point_count > 0
                    && self.thumbnail_point_counts.get(&item.ride_id).copied()
                        != Some(item.point_count)
            })
            .take(MAX_THUMBNAIL_BATCH)
            .cloned()
            .collect()
    }

    fn record_thumbnail_ids(&mut self, updated_ride_ids: &[String]) {
        for ride_id in updated_ride_ids {
            if let Some(item) = self.listed_items.iter().find(|r| &r.ride_id == ride_id)
                && item.point_count > 0
            {
                self.thumbnail_point_counts
                    .insert(ride_id.clone(), item.point_count);
            }
        }
    }

    fn snapshot(&self) -> MobileHistoryStateSnapshotDto {
        let listed_ride_ids: Vec<String> = self
            .listed_items
            .iter()
            .map(|item| item.ride_id.clone())
            .collect();
        let any_loading = self.loading || self.route_loading || self.detail_route_loading;
        let ui_test_readback = format!(
            "query={};selected={};loading={};projection={};listed={}",
            self.query_generation,
            self.selected_ride_id.as_deref().unwrap_or("none"),
            any_loading,
            self.projection_ride_id.as_deref().unwrap_or("none"),
            listed_ride_ids.join(","),
        );
        MobileHistoryStateSnapshotDto {
            selected_ride_id: self.selected_ride_id.clone(),
            preview_ride_id: self.preview_ride_id.clone(),
            projection_ride_id: self.projection_ride_id.clone(),
            listed_ride_ids,
            can_load_more: self.next_cursor.is_some(),
            next_cursor: self.next_cursor.clone(),
            loading: self.loading,
            loading_more: self.loading_more,
            route_loading: self.route_loading,
            detail_route_loading: self.detail_route_loading,
            date_range: self.date_range,
            vehicle_filter: self.vehicle_filter.clone(),
            search_text: self.search_text.clone(),
            include_short_rides: self.include_short_rides,
            selected_week: self.selected_week,
            has_active_filters: self.has_active_filters(),
            search_debounce_ms: mobile_history_search_debounce_ms(self.search_text.clone()),
            error: self.error.clone(),
            route_error: self.route_error.clone(),
            detail_route_error: self.detail_route_error.clone(),
            points_truncated: self.points_truncated,
            segments_omitted_by_budget: self.segments_omitted_by_budget,
            camera_fit_version: self.camera_fit_version,
            detail_camera_fit_version: self.detail_camera_fit_version,
            projection_version: self.projection_version,
            detail_projection_version: self.detail_projection_version,
            ui_test_readback,
        }
    }
}

fn preferred_reload_ride_id(
    state: &HistoryOwnerState,
    ticket: &MobileHistoryQueryTicketDto,
    auto_select_first: bool,
) -> Option<String> {
    if let Some(requested) = ticket.requested_ride_id.as_deref() {
        state
            .listed_items
            .iter()
            .find(|item| item.ride_id == requested)
            .map(|item| item.ride_id.clone())
    } else {
        let current = ticket
            .selection_to_preserve
            .as_deref()
            .or(state.selected_ride_id.as_deref());
        current
            .and_then(|id| {
                state
                    .listed_items
                    .iter()
                    .find(|item| item.ride_id == id)
                    .map(|item| item.ride_id.clone())
            })
            .or_else(|| {
                auto_select_first
                    .then(|| state.listed_items.first().map(|item| item.ride_id.clone()))
                    .flatten()
            })
    }
}

fn rejected_query_outcome() -> MobileHistoryQueryOutcomeDto {
    MobileHistoryQueryOutcomeDto {
        admitted: false,
        selection_changed: false,
        unique_ride_ids: Vec::new(),
        can_load_more: false,
        next_cursor: None,
        selection_action: MobileHistorySelectionActionDto::None,
        selected_ride_missing: false,
        clear_selected: false,
        clear_analytics: false,
        clear_preview: false,
    }
}

fn deduplicate_items(items: Vec<MobileHistoryListItemDto>) -> Vec<MobileHistoryListItemDto> {
    let mut seen = HashSet::with_capacity(items.len());
    items
        .into_iter()
        .filter(|item| seen.insert(item.ride_id.clone()))
        .collect()
}

fn max_display_points() -> u32 {
    u32::try_from(MAX_ROUTE_DISPLAY_POINTS).unwrap_or(u32::MAX)
}

fn clamp_route_budget(requested: u32) -> u32 {
    let max = max_display_points();
    if requested == 0 {
        max
    } else {
        requested.min(max)
    }
}

/// Normalizes a ride-history search string (trims whitespace; empty becomes `None`).
#[uniffi::export]
#[must_use]
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI passes String arguments by value"
)]
pub fn mobile_normalize_history_search_text(text: String) -> Option<String> {
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

/// Returns the Rust-owned debounce delay in milliseconds for `search_text`.
#[uniffi::export]
#[must_use]
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI passes String arguments by value"
)]
pub fn mobile_history_search_debounce_ms(search_text: String) -> u32 {
    if mobile_normalize_history_search_text(search_text).is_some() {
        SEARCH_DEBOUNCE_MS
    } else {
        0
    }
}

/// Returns `true` when `projected_identity` matches `selected_identity`.
#[uniffi::export]
#[must_use]
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI passes Vec<u8> arguments by value"
)]
pub fn mobile_history_route_matches_ride(
    projected_identity: Option<Vec<u8>>,
    selected_identity: Vec<u8>,
) -> bool {
    projected_identity
        .as_deref()
        .is_some_and(|projected| projected == selected_identity.as_slice())
}

/// Returns `true` when the history map camera should fit the incoming ride route.
#[uniffi::export]
#[must_use]
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI passes Vec<u8> arguments by value"
)]
pub fn mobile_should_fit_history_route(
    previous_identity: Option<Vec<u8>>,
    current_identity: Vec<u8>,
    explicit_fit: bool,
) -> bool {
    explicit_fit || previous_identity.as_deref() != Some(current_identity.as_slice())
}

/// Resolves the index of `previous_identity` inside `row_identities`, if still present.
#[uniffi::export]
#[must_use]
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI passes Vec arguments by value"
)]
pub fn mobile_restore_ride_selection_index(
    previous_identity: Option<Vec<u8>>,
    row_identities: Vec<Vec<u8>>,
) -> Option<u32> {
    let previous = previous_identity?;
    row_identities
        .iter()
        .position(|candidate| candidate.as_slice() == previous.as_slice())
        .and_then(|idx| u32::try_from(idx).ok())
}

/// Single shared Rust owner for ride-history query, paging, selection, viewport,
/// and thumbnail admission state across iOS and Android.
#[derive(Debug, Default, uniffi::Object)]
pub struct MobileRideHistoryOwner {
    state: Mutex<HistoryOwnerState>,
}

impl MobileRideHistoryOwner {
    fn lock_state(&self) -> std::sync::MutexGuard<'_, HistoryOwnerState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[uniffi::export]
impl MobileRideHistoryOwner {
    /// Creates a fresh ride-history state owner with default Last-30-Days filters.
    #[uniffi::constructor]
    #[must_use]
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Reads the current projection without exposing mutable generation state.
    #[must_use]
    pub fn snapshot(&self) -> MobileHistoryStateSnapshotDto {
        self.lock_state().snapshot()
    }

    /// Reads the current Rust-owned paging cursor, if another page exists.
    #[must_use]
    pub fn next_cursor(&self) -> Option<MobileRideCursorDto> {
        self.lock_state().next_cursor.clone()
    }

    /// Builds the active Rust filter snapshot for `now_wall_clock_ms`.
    #[must_use]
    pub fn build_filter(&self, now_wall_clock_ms: u64) -> MobileRideHistoryFilterDto {
        self.lock_state().build_filter(now_wall_clock_ms)
    }

    /// Updates search text and clears any selected week window when changed.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI passes String arguments by value"
    )]
    pub fn set_search_text(&self, value: String) -> bool {
        let mut state = self.lock_state();
        if state.search_text == value {
            return false;
        }
        state.search_text = value;
        state.selected_week = None;
        true
    }

    /// Updates the coarse date range and clears any selected week window when changed.
    pub fn set_date_range(&self, range: MobileHistoryDateRangeDto) -> bool {
        let mut state = self.lock_state();
        if state.date_range == range && state.selected_week.is_none() {
            return false;
        }
        state.date_range = range;
        state.selected_week = None;
        true
    }

    /// Updates the vehicle filter and clears any selected week window when changed.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI passes Option<String> arguments by value"
    )]
    pub fn set_vehicle_filter(&self, identity: Option<String>) -> bool {
        let mut state = self.lock_state();
        if state.vehicle_filter == identity {
            return false;
        }
        state.vehicle_filter = identity;
        state.selected_week = None;
        true
    }

    /// Updates the short-ride filter and clears any selected week window when changed.
    pub fn set_include_short_rides(&self, include: bool) -> bool {
        let mut state = self.lock_state();
        if state.include_short_rides == include {
            return false;
        }
        state.include_short_rides = include;
        state.selected_week = None;
        true
    }

    /// Explicitly sets or clears the active 7-day weekly bucket filter.
    pub fn set_selected_week(&self, week: Option<MobileHistoryWeekWindowDto>) -> bool {
        let mut state = self.lock_state();
        if state.selected_week == week {
            return false;
        }
        state.selected_week = week;
        true
    }

    /// Toggles a weekly bucket filter off if `week` is `None` or matches the active bucket index.
    pub fn toggle_week_filter(&self, week: Option<MobileHistoryWeekWindowDto>) -> bool {
        let mut state = self.lock_state();
        let next = match week {
            Some(bucket)
                if state
                    .selected_week
                    .is_some_and(|current| current.week_index == bucket.week_index) =>
            {
                None
            }
            other => other,
        };
        if state.selected_week.map(|w| w.week_index) == next.map(|w| w.week_index)
            && state.selected_week.is_some() == next.is_some()
        {
            return false;
        }
        state.selected_week = next;
        true
    }

    /// Resets all active search, date, vehicle, short-ride, and week filters.
    pub fn clear_filters(&self) -> MobileHistoryClearFiltersOutcomeDto {
        let mut state = self.lock_state();
        let search_changed = !state.search_text.is_empty();
        let other_filters_changed = state.date_range != MobileHistoryDateRangeDto::Last30Days
            || state.vehicle_filter.is_some()
            || state.include_short_rides;
        let week_changed = state.selected_week.is_some();
        let only_week_filter = !search_changed && !other_filters_changed && week_changed;
        let changed = search_changed || other_filters_changed || week_changed;
        if changed {
            state.search_text.clear();
            state.date_range = MobileHistoryDateRangeDto::Last30Days;
            state.vehicle_filter = None;
            state.include_short_rides = false;
            state.selected_week = None;
        }
        MobileHistoryClearFiltersOutcomeDto {
            changed,
            search_changed,
            only_week_filter,
        }
    }

    /// Begins a fresh first-page history reload, invalidating all superseded query,
    /// page, detail, viewport, and thumbnail callbacks.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI passes Option<String> arguments by value"
    )]
    pub fn begin_reload(
        &self,
        now_wall_clock_ms: u64,
        requested_ride_id: Option<String>,
        clear_selection: bool,
        retain_count: u32,
    ) -> MobileHistoryQueryTicketDto {
        let mut state = self.lock_state();
        state.query_generation = state.query_generation.wrapping_add(1);
        state.thumbnail_generation = state.thumbnail_generation.wrapping_add(1);
        state.invalidate_projection_work();

        if clear_selection {
            state.selection_epoch = state.selection_epoch.wrapping_add(1);
            state.selected_ride_id = None;
            state.preview_ride_id = None;
            state.clear_projection_state();
        }

        let effective_now_ms = if state.selected_week.is_some() && state.chart_clock_ms > 0 {
            state.chart_clock_ms
        } else {
            now_wall_clock_ms
        };
        state.query_date_after_ms = (state.date_range == MobileHistoryDateRangeDto::Last30Days)
            .then(|| effective_now_ms.saturating_sub(DEFAULT_HISTORY_RECENT_WINDOW_MILLISECONDS));

        let filter = state.build_filter(effective_now_ms);
        let selection_to_preserve = if requested_ride_id.is_none() && !clear_selection {
            state.selected_ride_id.clone()
        } else {
            None
        };

        state.loading = true;
        state.loading_more = false;
        state.route_loading = false;
        state.detail_route_loading = false;
        state.error = None;
        state.route_error = None;
        state.detail_route_error = None;

        MobileHistoryQueryTicketDto {
            generation: state.query_generation,
            selection_epoch: state.selection_epoch,
            is_page: false,
            cursor: None,
            filter,
            now_wall_clock_ms: effective_now_ms,
            limit: DEFAULT_HISTORY_PAGE_LIMIT,
            requested_ride_id,
            selection_to_preserve,
            preview_to_preserve: state.preview_ride_id.clone(),
            retain_count,
        }
    }

    /// Commits a reload result if its Rust generation is still current.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI passes DTO and Vec arguments by value"
    )]
    pub fn commit_reload(
        &self,
        ticket: MobileHistoryQueryTicketDto,
        items: Vec<MobileHistoryListItemDto>,
        next_cursor: Option<MobileRideCursorDto>,
        thumbnail_ride_ids: Vec<String>,
        auto_select_first: bool,
        is_cancelled: bool,
    ) -> MobileHistoryQueryOutcomeDto {
        let mut state = self.lock_state();
        if is_cancelled || ticket.is_page || ticket.generation != state.query_generation {
            return rejected_query_outcome();
        }

        let selection_changed = ticket.selection_epoch != state.selection_epoch;
        state.chart_clock_ms = ticket.now_wall_clock_ms;
        let deduped = deduplicate_items(items);
        let unique_ride_ids: Vec<String> =
            deduped.iter().map(|item| item.ride_id.clone()).collect();
        state.listed_items = deduped;
        state.next_cursor.clone_from(&next_cursor);
        state.record_thumbnail_ids(&thumbnail_ride_ids);

        if selection_changed {
            // Keep loading true only while a newer detail selection is still running.
            state.loading = state.detail_route_loading;
            return MobileHistoryQueryOutcomeDto {
                admitted: true,
                selection_changed: true,
                unique_ride_ids,
                can_load_more: state.next_cursor.is_some(),
                next_cursor,
                selection_action: MobileHistorySelectionActionDto::None,
                selected_ride_missing: false,
                clear_selected: false,
                clear_analytics: false,
                clear_preview: false,
            };
        }

        state.loading = false;
        state.error = None;

        let mut clear_preview = false;
        if let Some(preview_id) = state.preview_ride_id.clone()
            && !state.contains_ride(&preview_id)
        {
            state.preview_ride_id = None;
            clear_preview = true;
        }

        if ticket
            .requested_ride_id
            .as_deref()
            .is_some_and(|requested| !state.contains_ride(requested))
        {
            state.selection_epoch = state.selection_epoch.wrapping_add(1);
            state.selected_ride_id = None;
            state.clear_projection_state();
            state.route_loading = false;
            state.detail_route_loading = false;
            state.route_error = Some("rideNotFound".to_owned());
            state.detail_route_error = Some("rideNotFound".to_owned());
            return MobileHistoryQueryOutcomeDto {
                admitted: true,
                selection_changed: false,
                unique_ride_ids,
                can_load_more: state.next_cursor.is_some(),
                next_cursor,
                selection_action: MobileHistorySelectionActionDto::None,
                selected_ride_missing: true,
                clear_selected: true,
                clear_analytics: false,
                clear_preview,
            };
        }

        let preferred = preferred_reload_ride_id(&state, &ticket, auto_select_first);

        let (selection_action, clear_selected) = if let Some(ride_id) = preferred {
            (MobileHistorySelectionActionDto::Select { ride_id }, false)
        } else {
            let had_selection = state.selected_ride_id.is_some();
            if had_selection {
                state.selection_epoch = state.selection_epoch.wrapping_add(1);
            }
            state.selected_ride_id = None;
            state.clear_projection_state();
            state.route_loading = false;
            state.detail_route_loading = false;
            state.route_error = None;
            state.detail_route_error = None;
            (MobileHistorySelectionActionDto::None, had_selection)
        };

        MobileHistoryQueryOutcomeDto {
            admitted: true,
            selection_changed: false,
            unique_ride_ids,
            can_load_more: state.next_cursor.is_some(),
            next_cursor,
            selection_action,
            selected_ride_missing: false,
            clear_selected,
            clear_analytics: false,
            clear_preview,
        }
    }

    /// Fails a reload if its Rust generation is still current.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI passes DTO and String arguments by value"
    )]
    pub fn fail_reload(
        &self,
        ticket: MobileHistoryQueryTicketDto,
        error: String,
        is_cancelled: bool,
    ) -> MobileHistoryQueryOutcomeDto {
        let mut state = self.lock_state();
        if is_cancelled || ticket.is_page || ticket.generation != state.query_generation {
            return rejected_query_outcome();
        }
        state.invalidate_projection_work();
        state.route_loading = false;
        state.detail_route_loading = false;
        let selection_changed = ticket.selection_epoch != state.selection_epoch;
        if selection_changed {
            return MobileHistoryQueryOutcomeDto {
                admitted: true,
                selection_changed: true,
                unique_ride_ids: state
                    .listed_items
                    .iter()
                    .map(|i| i.ride_id.clone())
                    .collect(),
                can_load_more: state.next_cursor.is_some(),
                next_cursor: state.next_cursor.clone(),
                selection_action: MobileHistorySelectionActionDto::None,
                selected_ride_missing: false,
                clear_selected: false,
                clear_analytics: false,
                clear_preview: false,
            };
        }
        state.loading = false;
        state.loading_more = false;
        state.error = Some(error.clone());
        state.route_error = Some(error.clone());
        state.detail_route_error = Some(error);
        let clear_analytics = state.listed_items.is_empty();
        MobileHistoryQueryOutcomeDto {
            admitted: true,
            selection_changed: false,
            unique_ride_ids: state
                .listed_items
                .iter()
                .map(|i| i.ride_id.clone())
                .collect(),
            can_load_more: state.next_cursor.is_some(),
            next_cursor: state.next_cursor.clone(),
            selection_action: MobileHistorySelectionActionDto::None,
            selected_ride_missing: false,
            clear_selected: false,
            clear_analytics,
            clear_preview: false,
        }
    }

    /// Begins loading the next cursor page if eligible.
    #[must_use]
    pub fn begin_load_more(&self) -> Option<MobileHistoryQueryTicketDto> {
        let mut state = self.lock_state();
        let cursor = state.next_cursor.clone()?;
        if state.loading || state.loading_more {
            return None;
        }
        state.query_generation = state.query_generation.wrapping_add(1);
        let now_ms = state.chart_clock_ms;
        let filter = state.build_filter(now_ms);
        state.loading_more = true;
        state.error = None;
        Some(MobileHistoryQueryTicketDto {
            generation: state.query_generation,
            selection_epoch: state.selection_epoch,
            is_page: true,
            cursor: Some(cursor),
            filter,
            now_wall_clock_ms: now_ms,
            limit: DEFAULT_HISTORY_PAGE_LIMIT,
            requested_ride_id: None,
            selection_to_preserve: None,
            preview_to_preserve: None,
            retain_count: 0,
        })
    }

    /// Appends unique items from a cursor page if its Rust generation is still current.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI passes DTO and Vec arguments by value"
    )]
    pub fn commit_load_more(
        &self,
        ticket: MobileHistoryQueryTicketDto,
        items: Vec<MobileHistoryListItemDto>,
        next_cursor: Option<MobileRideCursorDto>,
        thumbnail_ride_ids: Vec<String>,
        is_cancelled: bool,
    ) -> MobileHistoryQueryOutcomeDto {
        let mut state = self.lock_state();
        if is_cancelled || !ticket.is_page || ticket.generation != state.query_generation {
            return rejected_query_outcome();
        }
        let mut seen: HashSet<String> = state
            .listed_items
            .iter()
            .map(|item| item.ride_id.clone())
            .collect();
        for item in items {
            if seen.insert(item.ride_id.clone()) {
                state.listed_items.push(item);
            }
        }
        state.next_cursor.clone_from(&next_cursor);
        state.loading_more = false;
        state.error = None;
        state.record_thumbnail_ids(&thumbnail_ride_ids);
        let unique_ride_ids = state
            .listed_items
            .iter()
            .map(|item| item.ride_id.clone())
            .collect();
        MobileHistoryQueryOutcomeDto {
            admitted: true,
            selection_changed: false,
            unique_ride_ids,
            can_load_more: state.next_cursor.is_some(),
            next_cursor,
            selection_action: MobileHistorySelectionActionDto::None,
            selected_ride_missing: false,
            clear_selected: false,
            clear_analytics: false,
            clear_preview: false,
        }
    }

    /// Fails a cursor page load if its Rust generation is still current.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI passes DTO and String arguments by value"
    )]
    pub fn fail_load_more(
        &self,
        ticket: MobileHistoryQueryTicketDto,
        error: String,
        is_cancelled: bool,
    ) -> bool {
        let mut state = self.lock_state();
        if is_cancelled || !ticket.is_page || ticket.generation != state.query_generation {
            return false;
        }
        state.loading_more = false;
        state.error = Some(error);
        true
    }

    /// Decides whether ensuring `requested_ride_id` requires loading, selecting, or nothing.
    #[must_use]
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI passes Option<String> arguments by value"
    )]
    pub fn ensure_selection_action(
        &self,
        requested_ride_id: Option<String>,
    ) -> MobileHistorySelectionActionDto {
        let state = self.lock_state();
        let Some(requested) = requested_ride_id else {
            return if state.listed_items.is_empty() {
                MobileHistorySelectionActionDto::Load { ride_id: None }
            } else {
                MobileHistorySelectionActionDto::None
            };
        };
        if !state.contains_ride(&requested) {
            return MobileHistorySelectionActionDto::Load {
                ride_id: Some(requested),
            };
        }
        if state.selected_ride_id.as_deref() == Some(requested.as_str()) {
            MobileHistorySelectionActionDto::None
        } else {
            MobileHistorySelectionActionDto::Select { ride_id: requested }
        }
    }

    /// Decides whether selecting `ride_id` from the list can select directly or must reload.
    #[must_use]
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI passes String arguments by value"
    )]
    pub fn select_from_list_action(&self, ride_id: String) -> MobileHistorySelectionActionDto {
        let state = self.lock_state();
        if state.contains_ride(&ride_id) {
            MobileHistorySelectionActionDto::Select { ride_id }
        } else {
            MobileHistorySelectionActionDto::Load {
                ride_id: Some(ride_id),
            }
        }
    }

    /// Begins selecting `ride_id`, invalidating prior detail and viewport tickets.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI passes String arguments by value"
    )]
    pub fn begin_selection(
        &self,
        ride_id: String,
        route_budget: u32,
        timeline_max_points: u32,
        require_known: bool,
    ) -> MobileHistoryBeginSelectionDto {
        let mut state = self.lock_state();
        if require_known && !state.contains_ride(&ride_id) {
            state.route_loading = false;
            state.detail_route_loading = false;
            state.route_error = None;
            state.detail_route_error = None;
            return MobileHistoryBeginSelectionDto {
                ticket: None,
                selecting_different_ride: false,
                retain_matching_route: false,
            };
        }
        state.selection_epoch = state.selection_epoch.wrapping_add(1);
        state.invalidate_projection_work();
        let selecting_different_ride = state.selected_ride_id.as_deref() != Some(ride_id.as_str());
        let retain_matching_route = state.projection_ride_id.as_deref() == Some(ride_id.as_str());
        if selecting_different_ride {
            state.clear_projection_state();
        }
        state.selected_ride_id = Some(ride_id.clone());
        state.preview_ride_id = None;
        state.error = None;
        state.route_error = None;
        state.detail_route_error = None;
        state.route_loading = true;
        state.detail_route_loading = true;
        MobileHistoryBeginSelectionDto {
            ticket: Some(MobileHistoryDetailTicketDto {
                generation: state.detail_generation,
                ride_id,
                route_budget: clamp_route_budget(route_budget),
                timeline_max_points,
            }),
            selecting_different_ride,
            retain_matching_route,
        }
    }

    /// Returns `true` if `ticket` is still the active detail load ticket.
    #[must_use]
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI passes DTO arguments by value"
    )]
    pub fn is_detail_ticket_current(&self, ticket: MobileHistoryDetailTicketDto) -> bool {
        let state = self.lock_state();
        ticket.generation == state.detail_generation
            && state.selected_ride_id.as_deref() == Some(ticket.ride_id.as_str())
    }

    /// Commits a detail load if its Rust generation and selected ride still match.
    #[allow(
        clippy::fn_params_excessive_bools,
        clippy::needless_pass_by_value,
        reason = "UniFFI passes DTO, String, and independent outcome flags by value"
    )]
    pub fn commit_selection(
        &self,
        ticket: MobileHistoryDetailTicketDto,
        resolved_ride_id: String,
        points_omitted_by_budget: bool,
        segments_omitted_by_budget: bool,
        explicit_fit: bool,
        is_cancelled: bool,
    ) -> MobileHistoryDetailOutcomeDto {
        let mut state = self.lock_state();
        if is_cancelled
            || ticket.generation != state.detail_generation
            || state.selected_ride_id.as_deref() != Some(ticket.ride_id.as_str())
        {
            return MobileHistoryDetailOutcomeDto {
                admitted: false,
                ride_id: resolved_ride_id,
                fit_camera: false,
                points_truncated: false,
                segments_omitted_by_budget: false,
            };
        }
        let fit_camera =
            explicit_fit || state.projection_ride_id.as_deref() != Some(resolved_ride_id.as_str());
        state.selected_ride_id = Some(resolved_ride_id.clone());
        state.preview_ride_id = None;
        state.projection_ride_id = Some(resolved_ride_id.clone());
        state.source_points_omitted_by_budget = points_omitted_by_budget;
        state.source_segments_omitted_by_budget = segments_omitted_by_budget;
        state.points_truncated = points_omitted_by_budget;
        state.segments_omitted_by_budget = segments_omitted_by_budget;
        state.camera_fit_version = state.camera_fit_version.wrapping_add(1);
        state.detail_camera_fit_version = state.detail_camera_fit_version.wrapping_add(1);
        state.projection_version = state.projection_version.wrapping_add(1);
        state.detail_projection_version = state.detail_projection_version.wrapping_add(1);
        state.route_loading = false;
        state.detail_route_loading = false;
        state.route_error = None;
        state.detail_route_error = None;
        MobileHistoryDetailOutcomeDto {
            admitted: true,
            ride_id: resolved_ride_id,
            fit_camera,
            points_truncated: points_omitted_by_budget,
            segments_omitted_by_budget,
        }
    }

    /// Completes a detail load whose database query returned no ride bundle.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI passes DTO arguments by value"
    )]
    pub fn finish_selection_empty(
        &self,
        ticket: MobileHistoryDetailTicketDto,
        is_cancelled: bool,
    ) -> bool {
        let mut state = self.lock_state();
        if is_cancelled
            || ticket.generation != state.detail_generation
            || state.selected_ride_id.as_deref() != Some(ticket.ride_id.as_str())
        {
            return false;
        }
        state.route_loading = false;
        state.detail_route_loading = false;
        true
    }

    /// Fails a detail load if its Rust generation and selected ride still match.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI passes DTO and String arguments by value"
    )]
    pub fn fail_selection(
        &self,
        ticket: MobileHistoryDetailTicketDto,
        error: String,
        clear_projection: bool,
        is_cancelled: bool,
    ) -> bool {
        let mut state = self.lock_state();
        if is_cancelled
            || ticket.generation != state.detail_generation
            || state.selected_ride_id.as_deref() != Some(ticket.ride_id.as_str())
        {
            return false;
        }
        state.route_loading = false;
        state.detail_route_loading = false;
        state.route_error = Some(error.clone());
        state.detail_route_error = Some(error.clone());
        if clear_projection {
            state.clear_projection_state();
        } else {
            state.error = Some(error);
        }
        true
    }

    /// Records a synchronous selection-start error (for example, invalid ID string).
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI passes String arguments by value"
    )]
    pub fn record_selection_start_error(&self, error: String) {
        let mut state = self.lock_state();
        state.selection_epoch = state.selection_epoch.wrapping_add(1);
        state.invalidate_projection_work();
        state.route_loading = false;
        state.detail_route_loading = false;
        state.error = Some(error);
    }

    /// Closes the active detail screen while retaining the closed ride as the list preview.
    pub fn close_detail(&self) {
        let mut state = self.lock_state();
        state.selection_epoch = state.selection_epoch.wrapping_add(1);
        state.invalidate_projection_work();
        state.preview_ride_id = state.selected_ride_id.take();
        state.projection_ride_id = None;
        state.source_points_omitted_by_budget = false;
        state.source_segments_omitted_by_budget = false;
        state.points_truncated = false;
        state.segments_omitted_by_budget = false;
        state.route_loading = false;
        state.detail_route_loading = false;
        state.error = None;
        state.route_error = None;
        state.detail_route_error = None;
    }

    /// Clears the active selection and preview without preserving a list preview ride.
    pub fn clear_selection(&self) {
        let mut state = self.lock_state();
        state.selection_epoch = state.selection_epoch.wrapping_add(1);
        state.invalidate_projection_work();
        state.selected_ride_id = None;
        state.preview_ride_id = None;
        state.clear_projection_state();
        state.route_loading = false;
        state.detail_route_loading = false;
        state.route_error = None;
        state.detail_route_error = None;
    }

    /// Clears route projection metadata without discarding the listed rides.
    pub fn clear_route_projection(&self) {
        let mut state = self.lock_state();
        state.clear_projection_state();
        state.route_loading = false;
        state.detail_route_loading = false;
        state.route_error = None;
        state.detail_route_error = None;
    }

    /// Invalidates all in-flight detail and viewport projections.
    pub fn invalidate_projection_work(&self) {
        self.lock_state().invalidate_projection_work();
    }

    /// Invalidates in-flight detail and viewport projections for music history deletion.
    pub fn invalidate_for_music_deletion(&self) {
        let mut state = self.lock_state();
        state.invalidate_projection_work();
        state.route_loading = false;
        state.detail_route_loading = false;
    }

    /// Sets or clears the top-level history error message.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI passes Option<String> arguments by value"
    )]
    pub fn set_error(&self, error: Option<String>) {
        self.lock_state().error = error;
    }

    /// Begins a detail viewport reprojection when the selected ride matches the base projection.
    #[must_use]
    pub fn begin_viewport(&self) -> Option<MobileHistoryViewportTicketDto> {
        let mut state = self.lock_state();
        let selected_id = state.selected_ride_id.clone()?;
        if !state.contains_ride(&selected_id) {
            return None;
        }
        let projection_id = state.projection_ride_id.clone()?;
        if projection_id != selected_id {
            return None;
        }
        state.viewport_generation = state.viewport_generation.wrapping_add(1);
        state.detail_route_error = None;
        Some(MobileHistoryViewportTicketDto {
            detail_generation: state.detail_generation,
            viewport_generation: state.viewport_generation,
            ride_id: selected_id,
            projection_ride_id: projection_id,
            budget: max_display_points(),
        })
    }

    /// Commits a detail viewport reprojection when all generations and identities still match.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI passes DTO arguments by value"
    )]
    pub fn commit_viewport(
        &self,
        ticket: MobileHistoryViewportTicketDto,
        points_omitted_by_budget: bool,
        segments_omitted_by_budget: bool,
        is_cancelled: bool,
    ) -> MobileHistoryDetailOutcomeDto {
        let mut state = self.lock_state();
        let valid = !is_cancelled
            && ticket.detail_generation == state.detail_generation
            && ticket.viewport_generation == state.viewport_generation
            && state.selected_ride_id.as_deref() == Some(ticket.ride_id.as_str())
            && ticket.projection_ride_id == ticket.ride_id
            && state.projection_ride_id.as_deref() == Some(ticket.projection_ride_id.as_str());
        if !valid {
            return MobileHistoryDetailOutcomeDto {
                admitted: false,
                ride_id: ticket.ride_id,
                fit_camera: false,
                points_truncated: false,
                segments_omitted_by_budget: false,
            };
        }
        let points_truncated = state.source_points_omitted_by_budget || points_omitted_by_budget;
        let segments_omitted =
            state.source_segments_omitted_by_budget || segments_omitted_by_budget;
        state.points_truncated = points_truncated;
        state.segments_omitted_by_budget = segments_omitted;
        state.detail_projection_version = state.detail_projection_version.wrapping_add(1);
        state.detail_route_loading = false;
        state.detail_route_error = None;
        MobileHistoryDetailOutcomeDto {
            admitted: true,
            ride_id: ticket.ride_id,
            fit_camera: false,
            points_truncated,
            segments_omitted_by_budget: segments_omitted,
        }
    }

    /// Fails a detail viewport reprojection if still current.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI passes DTO and String arguments by value"
    )]
    pub fn fail_viewport(
        &self,
        ticket: MobileHistoryViewportTicketDto,
        error: String,
        is_cancelled: bool,
    ) -> bool {
        let mut state = self.lock_state();
        let valid = !is_cancelled
            && ticket.detail_generation == state.detail_generation
            && ticket.viewport_generation == state.viewport_generation
            && state.selected_ride_id.as_deref() == Some(ticket.ride_id.as_str())
            && ticket.projection_ride_id == ticket.ride_id
            && state.projection_ride_id.as_deref() == Some(ticket.projection_ride_id.as_str());
        if !valid {
            return false;
        }
        state.detail_route_loading = false;
        state.detail_route_error = Some(error);
        state.detail_projection_version = state.detail_projection_version.wrapping_add(1);
        true
    }

    /// Begins a bounded thumbnail projection batch for listed rides with missing or stale thumbnails.
    #[must_use]
    pub fn begin_thumbnails(
        &self,
        max_points_per_ride: u32,
    ) -> Option<MobileHistoryThumbnailTicketDto> {
        let mut state = self.lock_state();
        let outdated = state.stale_thumbnail_items(&state.listed_items);
        if outdated.is_empty() {
            return None;
        }
        state.thumbnail_generation = state.thumbnail_generation.wrapping_add(1);
        let ride_ids = outdated.iter().map(|item| item.ride_id.clone()).collect();
        let point_counts = outdated.iter().map(|item| item.point_count).collect();
        Some(MobileHistoryThumbnailTicketDto {
            generation: state.thumbnail_generation,
            ride_ids,
            point_counts,
            max_points_per_ride,
        })
    }

    /// Commits projected thumbnail ride IDs if the thumbnail generation is still current.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI passes DTO and Vec arguments by value"
    )]
    pub fn commit_thumbnails(
        &self,
        ticket: MobileHistoryThumbnailTicketDto,
        updated_ride_ids: Vec<String>,
        is_cancelled: bool,
    ) -> bool {
        let mut state = self.lock_state();
        if is_cancelled || ticket.generation != state.thumbnail_generation {
            return false;
        }
        for ride_id in updated_ride_ids {
            if let Some(index) = ticket.ride_ids.iter().position(|id| id == &ride_id)
                && let Some(&point_count) = ticket.point_counts.get(index)
            {
                state.thumbnail_point_counts.insert(ride_id, point_count);
            }
        }
        true
    }

    /// Checks whether a failed thumbnail batch is still the current generation.
    #[must_use]
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI passes DTO arguments by value"
    )]
    pub fn is_thumbnail_ticket_current(&self, ticket: MobileHistoryThumbnailTicketDto) -> bool {
        ticket.generation == self.lock_state().thumbnail_generation
    }

    /// Returns up to 64 ride IDs from `items` whose thumbnails are missing or out of date.
    #[must_use]
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI passes Vec arguments by value"
    )]
    pub fn stale_thumbnail_candidates(&self, items: Vec<MobileHistoryListItemDto>) -> Vec<String> {
        self.lock_state()
            .stale_thumbnail_items(&items)
            .into_iter()
            .map(|item| item.ride_id)
            .collect()
    }

    /// Returns `true` when `ride_id` needs a thumbnail for `point_count`.
    #[must_use]
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI passes String arguments by value"
    )]
    pub fn needs_thumbnail(&self, ride_id: String, point_count: u64) -> bool {
        let state = self.lock_state();
        point_count > 0 && state.thumbnail_point_counts.get(&ride_id).copied() != Some(point_count)
    }

    /// Records the point count for a thumbnail synthesized outside a batch (e.g., from detail load).
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI passes String arguments by value"
    )]
    pub fn record_thumbnail(&self, ride_id: String, point_count: u64) {
        self.lock_state()
            .thumbnail_point_counts
            .insert(ride_id, point_count);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MobileRideIdDto;

    fn item(id: &str, created_at_ms: u64, point_count: u64) -> MobileHistoryListItemDto {
        MobileHistoryListItemDto {
            ride_id: id.to_owned(),
            created_at_ms,
            point_count,
        }
    }

    fn cursor(at_ms: u64, byte: u8) -> MobileRideCursorDto {
        MobileRideCursorDto {
            created_at_milliseconds: at_ms,
            ride_id: MobileRideIdDto {
                bytes: vec![byte; 16],
            },
        }
    }

    #[test]
    fn query_and_page_generations_reject_stale_and_cancelled_callbacks() {
        let owner = MobileRideHistoryOwner::new();
        let first = owner.begin_reload(10_000, None, false, 0);
        let second = owner.begin_reload(20_000, None, false, 0);

        let stale = owner.commit_reload(
            first.clone(),
            vec![item("old", 1, 5)],
            Some(cursor(1, 1)),
            Vec::new(),
            true,
            false,
        );
        assert!(!stale.admitted);

        let failed_stale = owner.fail_reload(first, "late failure".to_owned(), false);
        assert!(!failed_stale.admitted);

        let cancelled = owner.commit_reload(
            second.clone(),
            vec![item("new", 2, 5)],
            Some(cursor(2, 2)),
            Vec::new(),
            true,
            true,
        );
        assert!(!cancelled.admitted);

        let fresh = owner.commit_reload(
            second,
            vec![item("r1", 30, 10), item("r1", 30, 10), item("r2", 20, 0)],
            Some(cursor(20, 2)),
            vec!["r1".to_owned()],
            true,
            false,
        );
        assert!(fresh.admitted);
        assert_eq!(fresh.unique_ride_ids, vec!["r1", "r2"]);
        assert!(fresh.can_load_more);
        assert_eq!(
            fresh.selection_action,
            MobileHistorySelectionActionDto::Select {
                ride_id: "r1".to_owned()
            }
        );

        let page1 = owner.begin_load_more().expect("cursor exists");
        assert!(
            owner.begin_load_more().is_none(),
            "in-flight page blocks duplicates"
        );
        let reload = owner.begin_reload(30_000, None, false, 0);
        let late_page = owner.commit_load_more(
            page1.clone(),
            vec![item("r3", 10, 4)],
            None,
            Vec::new(),
            false,
        );
        assert!(!late_page.admitted);
        assert!(!owner.fail_load_more(page1, "boom".to_owned(), false));

        let reloaded = owner.commit_reload(
            reload,
            vec![item("r1", 30, 10)],
            Some(cursor(30, 1)),
            Vec::new(),
            true,
            false,
        );
        assert!(reloaded.admitted);
        let page2 = owner.begin_load_more().expect("next cursor after reload");
        let appended = owner.commit_load_more(
            page2,
            vec![item("r1", 30, 10), item("r2", 20, 5), item("r3", 10, 0)],
            None,
            vec!["r2".to_owned()],
            false,
        );
        assert!(appended.admitted);
        assert_eq!(appended.unique_ride_ids, vec!["r1", "r2", "r3"]);
        assert!(!appended.can_load_more);
        assert!(owner.begin_load_more().is_none());
    }

    #[test]
    fn detail_and_viewport_admission_rejects_superseded_and_mismatched_results() {
        let owner = MobileRideHistoryOwner::new();
        let reload = owner.begin_reload(10_000, None, false, 0);
        let _ = owner.commit_reload(
            reload,
            vec![item("a", 10, 5), item("b", 20, 5)],
            None,
            Vec::new(),
            false,
            false,
        );

        let unknown = owner.begin_selection("missing".to_owned(), 512, 600, true);
        assert!(unknown.ticket.is_none());

        let first = owner.begin_selection("a".to_owned(), 512, 600, true);
        let first_ticket = first.ticket.expect("known ride");
        assert!(first.selecting_different_ride);
        assert!(!first.retain_matching_route);

        let second = owner.begin_selection("b".to_owned(), 512, 600, true);
        let second_ticket = second.ticket.expect("replacement ride");
        assert!(!owner.is_detail_ticket_current(first_ticket.clone()));
        assert!(owner.is_detail_ticket_current(second_ticket.clone()));

        assert!(
            !owner
                .commit_selection(
                    first_ticket.clone(),
                    "a".to_owned(),
                    false,
                    false,
                    false,
                    false
                )
                .admitted
        );
        assert!(!owner.fail_selection(first_ticket, "late".to_owned(), true, false));

        let committed =
            owner.commit_selection(second_ticket, "b".to_owned(), true, false, false, false);
        assert!(committed.admitted);
        assert!(committed.fit_camera);
        assert!(committed.points_truncated);
        assert!(!committed.segments_omitted_by_budget);

        let vp1 = owner
            .begin_viewport()
            .expect("projection matches selection");
        let vp2 = owner.begin_viewport().expect("replacement viewport");
        assert!(
            !owner
                .commit_viewport(vp1.clone(), false, false, false)
                .admitted
        );
        assert!(!owner.fail_viewport(vp1, "late vp".to_owned(), false));

        let vp_committed = owner.commit_viewport(vp2, false, true, false);
        assert!(vp_committed.admitted);
        assert!(
            vp_committed.points_truncated,
            "source omission must survive viewport reprojection"
        );
        assert!(vp_committed.segments_omitted_by_budget);

        let vp3 = owner
            .begin_viewport()
            .expect("active viewport before invalidation");
        owner.invalidate_for_music_deletion();
        assert!(!owner.commit_viewport(vp3, false, false, false).admitted);
        let snap = owner.snapshot();
        assert!(!snap.route_loading);
        assert!(!snap.detail_route_loading);
        assert_eq!(snap.projection_ride_id.as_deref(), Some("b"));

        owner.close_detail();
        let closed = owner.snapshot();
        assert_eq!(closed.selected_ride_id, None);
        assert_eq!(closed.preview_ride_id.as_deref(), Some("b"));
        assert_eq!(closed.projection_ride_id, None);
    }

    #[test]
    fn selection_epoch_prevents_in_flight_refresh_from_clobbering_new_selection() {
        let owner = MobileRideHistoryOwner::new();
        let initial = owner.begin_reload(1_000, None, false, 0);
        let _ = owner.commit_reload(
            initial,
            vec![item("a", 10, 5), item("b", 20, 5)],
            None,
            Vec::new(),
            false,
            false,
        );

        let refresh = owner.begin_reload(2_000, None, false, 0);
        let select_b = owner.begin_selection("b".to_owned(), 512, 600, false);
        let ticket_b = select_b.ticket.unwrap();

        let refresh_done = owner.commit_reload(
            refresh,
            vec![item("a", 10, 5)],
            None,
            Vec::new(),
            true,
            false,
        );
        assert!(refresh_done.admitted);
        assert!(refresh_done.selection_changed);
        assert_eq!(
            refresh_done.selection_action,
            MobileHistorySelectionActionDto::None
        );
        assert_eq!(owner.snapshot().selected_ride_id.as_deref(), Some("b"));
        assert!(owner.snapshot().loading);

        assert!(
            owner
                .commit_selection(ticket_b, "b".to_owned(), false, false, false, false)
                .admitted
        );
    }

    #[test]
    fn thumbnail_admission_caps_batches_tracks_point_counts_and_rejects_stale() {
        let owner = MobileRideHistoryOwner::new();
        let items: Vec<MobileHistoryListItemDto> = (0..70)
            .map(|i| item(&format!("r{i}"), i, if i == 0 { 0 } else { 10 }))
            .collect();
        let reload = owner.begin_reload(5_000, None, false, 0);
        let _ = owner.commit_reload(reload, items, None, Vec::new(), false, false);

        let batch1 = owner.begin_thumbnails(32).expect("stale candidates exist");
        assert_eq!(batch1.ride_ids.len(), 64);
        assert!(!batch1.ride_ids.contains(&"r0".to_owned()));

        let batch2 = owner.begin_thumbnails(32).expect("replacement batch");
        assert!(!owner.is_thumbnail_ticket_current(batch1.clone()));
        assert!(!owner.commit_thumbnails(batch1, vec!["r1".to_owned()], false));
        assert!(owner.needs_thumbnail("r1".to_owned(), 10));

        assert!(owner.commit_thumbnails(batch2, vec!["r1".to_owned()], false));
        assert!(!owner.needs_thumbnail("r1".to_owned(), 10));
        assert!(owner.needs_thumbnail("r1".to_owned(), 12));
    }

    #[test]
    fn filters_week_windows_and_clear_semantics_live_in_rust() {
        let owner = MobileRideHistoryOwner::new();
        assert!(!owner.snapshot().has_active_filters);

        assert!(owner.set_search_text("  creek  ".to_owned()));
        assert_eq!(owner.snapshot().search_debounce_ms, 250);
        assert_eq!(
            owner.build_filter(100_000).search_text.as_deref(),
            Some("creek")
        );

        let week = MobileHistoryWeekWindowDto {
            week_index: 7,
            week_start_ms: 1_000,
            week_end_ms: 2_000,
        };
        assert!(owner.toggle_week_filter(Some(week)));
        let week_filter = owner.build_filter(999_999);
        assert_eq!(week_filter.created_after_milliseconds, Some(1_000));
        assert_eq!(
            week_filter.created_before_exclusive_milliseconds,
            Some(2_001)
        );
        assert!(owner.toggle_week_filter(Some(week)));
        assert!(owner.snapshot().selected_week.is_none());
        assert!(!owner.toggle_week_filter(None));

        assert!(owner.set_date_range(MobileHistoryDateRangeDto::AllTime));
        assert!(owner.set_vehicle_filter(Some("v1".to_owned())));
        assert!(owner.set_include_short_rides(true));
        let cleared = owner.clear_filters();
        assert!(cleared.changed);
        assert!(cleared.search_changed);
        assert!(!cleared.only_week_filter);
        let snap = owner.snapshot();
        assert!(!snap.has_active_filters);
        assert_eq!(snap.date_range, MobileHistoryDateRangeDto::Last30Days);
        assert_eq!(snap.search_debounce_ms, 0);
    }

    #[test]
    fn identity_and_camera_fit_helpers_match_contract() {
        assert!(mobile_history_route_matches_ride(
            Some(vec![1, 2]),
            vec![1, 2]
        ));
        assert!(!mobile_history_route_matches_ride(
            Some(vec![1, 2]),
            vec![3, 4]
        ));
        assert!(!mobile_history_route_matches_ride(None, vec![3, 4]));

        assert!(mobile_should_fit_history_route(None, vec![1], false));
        assert!(!mobile_should_fit_history_route(
            Some(vec![1]),
            vec![1],
            false
        ));
        assert!(mobile_should_fit_history_route(
            Some(vec![1]),
            vec![1],
            true
        ));
        assert!(mobile_should_fit_history_route(
            Some(vec![1]),
            vec![2],
            false
        ));

        assert_eq!(
            mobile_restore_ride_selection_index(Some(vec![2]), vec![vec![1], vec![2]]),
            Some(1)
        );
        assert_eq!(
            mobile_restore_ride_selection_index(Some(vec![9]), vec![vec![1], vec![2]]),
            None
        );
    }

    #[test]
    fn reload_failure_preserves_route_and_reports_missing_requested_ride() {
        let owner = MobileRideHistoryOwner::new();
        let initial = owner.begin_reload(10_000, Some("r1".to_owned()), false, 0);
        let committed = owner.commit_reload(
            initial,
            vec![item("r1", 10, 5)],
            None,
            Vec::new(),
            true,
            false,
        );
        assert_eq!(
            committed.selection_action,
            MobileHistorySelectionActionDto::Select {
                ride_id: "r1".to_owned()
            }
        );
        let detail_ticket = owner
            .begin_selection("r1".to_owned(), 512, 600, true)
            .ticket
            .unwrap();
        let _ = owner.commit_selection(detail_ticket, "r1".to_owned(), false, false, false, false);

        let failing = owner.begin_reload(20_000, Some("r1".to_owned()), false, 0);
        let failed = owner.fail_reload(failing, "storage unavailable".to_owned(), false);
        assert!(failed.admitted);
        assert!(!failed.clear_analytics);
        assert_eq!(owner.snapshot().selected_ride_id.as_deref(), Some("r1"));
        assert_eq!(owner.snapshot().projection_ride_id.as_deref(), Some("r1"));

        let missing_reload = owner.begin_reload(30_000, Some("gone".to_owned()), false, 0);
        let missing = owner.commit_reload(
            missing_reload,
            vec![item("r1", 10, 5)],
            None,
            Vec::new(),
            true,
            false,
        );
        assert!(missing.selected_ride_missing);
        assert!(missing.clear_selected);
        assert_eq!(owner.snapshot().selected_ride_id, None);
        assert_eq!(
            owner.snapshot().route_error.as_deref(),
            Some("rideNotFound")
        );
    }
}
