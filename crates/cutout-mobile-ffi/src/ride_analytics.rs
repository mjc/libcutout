//! `UniFFI` bindings for ride history period rollups, weekly series, personal records,
//! route thumbnails, and gap-preserving ride detail timeline and aggregate projections.

mod history_owner;
pub use history_owner::*;

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use cutout_core::{
    RideDetailAggregateSample, RideDetailCursorState, RideDetailListeningEventInput,
    RideDetailSampleInput, RideDetailTelemetryAggregates, RideDetailTimelinePoint,
    RideDetailTimelineTrack, RideHistoryPeriod, RideHistoryPeriodRollup,
    RideHistoryPersonalRecords, RideHistoryRecordCandidate, RideHistoryRollupItem,
    RideHistoryWeeklyBucket, RideSpeedIntensityTier, RouteThumbnailInputPoint, RouteThumbnailPoint,
    VehicleKind, build_ride_detail_timeline, build_route_thumbnail_polyline,
    classify_route_intensity_tiers, compute_ride_detail_aggregates, compute_ride_history_rollup,
    compute_ride_personal_records, compute_weekly_ride_series, project_ride_detail_cursor,
};
use cutout_core::{
    RideReplayClock, RideReplayRate, RideReplayState, RideVideoRecap, project_ride_video_frame,
};
use cutout_ride_maps::{RouteDisplayBudget, RoutePrivacyPolicy};
use libcutout_persistence::{RideId, RouteProjectionCancellation, StorageError};
use uuid::Uuid;

use crate::ride_measurements::MobileRideMeasurementsDto;
use crate::{
    MobileMusicHistoryDto, MobileMusicHistoryStateDto, MobileRideDatabaseError,
    MobileRideHistoryFilterDto, MobileRideIdDto, MobileRideMapRouteProjectionDto,
    MobileRideRecordDto, MobileVehicleKindDto, RideDatabaseHandle, map_ride_database_error,
    mobile_history_query, mobile_ride_record_dto, mobile_route_projection_dto,
    parse_mobile_ride_id,
};

/// Time window used to aggregate ride history metrics.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, uniffi::Enum)]
pub enum MobileRideHistoryPeriodDto {
    /// Rides started within the trailing 7 days.
    Last7Days,
    /// Rides started within the trailing 30 days.
    Last30Days,
    /// Every ride regardless of start timestamp.
    AllTime,
}

impl From<MobileRideHistoryPeriodDto> for RideHistoryPeriod {
    fn from(value: MobileRideHistoryPeriodDto) -> Self {
        match value {
            MobileRideHistoryPeriodDto::Last7Days => Self::Last7Days,
            MobileRideHistoryPeriodDto::Last30Days => Self::Last30Days,
            MobileRideHistoryPeriodDto::AllTime => Self::AllTime,
        }
    }
}

/// Compact per-ride metrics supplied to [`mobile_compute_ride_history_rollup`].
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileRideHistoryRollupInputDto {
    /// Ride start timestamp in Unix epoch milliseconds.
    pub started_at_ms: u64,
    /// Recorded ride distance in millimetres.
    pub distance_mm: u64,
    /// Recorded active ride duration in milliseconds.
    pub duration_ms: u64,
    /// Peak speed observed during the ride in millimetres per second, if known.
    pub max_speed_mm_per_s: Option<i32>,
}

impl From<MobileRideHistoryRollupInputDto> for RideHistoryRollupItem {
    fn from(value: MobileRideHistoryRollupInputDto) -> Self {
        Self {
            started_at_ms: value.started_at_ms,
            distance_mm: value.distance_mm,
            duration_ms: value.duration_ms,
            max_speed_mm_per_s: value.max_speed_mm_per_s,
        }
    }
}

/// Aggregated ride history metrics for one [`MobileRideHistoryPeriodDto`].
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileRideHistoryRollupDto {
    /// Number of matching rides in the selected period.
    pub ride_count: u32,
    /// Total recorded distance across matching rides in millimetres.
    pub total_distance_mm: u64,
    /// Total recorded duration across matching rides in milliseconds.
    pub total_duration_ms: u64,
    /// Longest single-ride distance in millimetres, or `None` when no rides match.
    pub longest_ride_mm: Option<u64>,
    /// Highest peak speed magnitude across matching rides, or `None` when unavailable.
    pub peak_speed_mm_per_s: Option<i32>,
    /// Distance-weighted average speed in millimetres per second when `total_duration_ms > 0`.
    pub average_speed_mm_per_s: Option<i32>,
}

impl From<RideHistoryPeriodRollup> for MobileRideHistoryRollupDto {
    fn from(value: RideHistoryPeriodRollup) -> Self {
        Self {
            ride_count: value.ride_count,
            total_distance_mm: value.total_distance_mm,
            total_duration_ms: value.total_duration_ms,
            longest_ride_mm: value.longest_ride_mm,
            peak_speed_mm_per_s: value.peak_speed_mm_per_s,
            average_speed_mm_per_s: value.average_speed_mm_per_s,
        }
    }
}

/// Computes aggregated ride history metrics for `period` relative to `now_wall_clock_ms`.
#[uniffi::export]
#[must_use]
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI passes Vec arguments by value"
)]
pub fn mobile_compute_ride_history_rollup(
    period: MobileRideHistoryPeriodDto,
    now_wall_clock_ms: u64,
    items: Vec<MobileRideHistoryRollupInputDto>,
) -> MobileRideHistoryRollupDto {
    let core_items: Vec<RideHistoryRollupItem> = items.into_iter().map(Into::into).collect();
    compute_ride_history_rollup(period.into(), now_wall_clock_ms, &core_items).into()
}

/// Ordered route/telemetry sample used to build a ride detail timeline.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileRideDetailSampleInputDto {
    /// Elapsed time since the start of the ride in milliseconds.
    pub elapsed_ms: u64,
    /// WGS84 latitude scaled by `1e7`.
    pub latitude_e7: i32,
    /// WGS84 longitude scaled by `1e7`.
    pub longitude_e7: i32,
    /// Instantaneous speed in millimetres per second, if available.
    pub speed_mm_per_s: Option<i32>,
    /// Remaining headroom in permille (`0..=1_000`), if available.
    pub headroom_permille: Option<u16>,
    /// Battery percentage (`0..=100`), if available.
    pub battery_percent: Option<u8>,
    /// Canonical route segment identifier.
    pub segment_id: u32,
}

impl From<MobileRideDetailSampleInputDto> for RideDetailSampleInput {
    fn from(value: MobileRideDetailSampleInputDto) -> Self {
        Self {
            elapsed_ms: value.elapsed_ms,
            latitude_e7: value.latitude_e7,
            longitude_e7: value.longitude_e7,
            speed_mm_per_s: value.speed_mm_per_s,
            headroom_permille: value.headroom_permille,
            battery_percent: value.battery_percent,
            segment_id: value.segment_id,
        }
    }
}

/// Listening transition aligned to the ride timeline clock.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileRideDetailListeningEventInputDto {
    /// Elapsed ride timestamp when the track became active, in milliseconds.
    pub elapsed_ms: u64,
    /// Track title.
    pub track_title: String,
    /// Track artist.
    pub artist: String,
}

impl From<MobileRideDetailListeningEventInputDto> for RideDetailListeningEventInput {
    fn from(value: MobileRideDetailListeningEventInputDto) -> Self {
        Self {
            elapsed_ms: value.elapsed_ms,
            track_title: value.track_title,
            artist: value.artist,
        }
    }
}

/// One projected point in a gap-preserving ride detail timeline.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileRideDetailPointDto {
    /// Elapsed time since the start of the ride in milliseconds.
    pub elapsed_ms: u64,
    /// WGS84 latitude scaled by `1e7`.
    pub latitude_e7: i32,
    /// WGS84 longitude scaled by `1e7`.
    pub longitude_e7: i32,
    /// Instantaneous speed in millimetres per second, if available.
    pub speed_mm_per_s: Option<i32>,
    /// Remaining headroom in permille (`0..=1_000`), if available.
    pub headroom_permille: Option<u16>,
    /// Battery percentage (`0..=100`), if available.
    pub battery_percent: Option<u8>,
    /// Canonical route segment identifier.
    pub segment_id: u32,
    /// `false` for the first point, after a segment change, or after a telemetry gap.
    pub connected_to_previous: bool,
}

impl From<RideDetailTimelinePoint> for MobileRideDetailPointDto {
    fn from(value: RideDetailTimelinePoint) -> Self {
        Self {
            elapsed_ms: value.elapsed_ms,
            latitude_e7: value.latitude_e7,
            longitude_e7: value.longitude_e7,
            speed_mm_per_s: value.speed_mm_per_s,
            headroom_permille: value.headroom_permille,
            battery_percent: value.battery_percent,
            segment_id: value.segment_id,
            connected_to_previous: value.connected_to_previous,
        }
    }
}

impl From<MobileRideDetailPointDto> for RideDetailTimelinePoint {
    fn from(value: MobileRideDetailPointDto) -> Self {
        Self {
            elapsed_ms: value.elapsed_ms,
            latitude_e7: value.latitude_e7,
            longitude_e7: value.longitude_e7,
            speed_mm_per_s: value.speed_mm_per_s,
            headroom_permille: value.headroom_permille,
            battery_percent: value.battery_percent,
            segment_id: value.segment_id,
            connected_to_previous: value.connected_to_previous,
        }
    }
}

/// Ordered, gap-annotated ride detail timeline ready for synced chart and map scrubbing.
#[derive(Clone, Debug, Default, Eq, PartialEq, uniffi::Record)]
pub struct MobileRideDetailTimelineDto {
    /// Ordered timeline points with explicit gap breaks.
    pub points: Vec<MobileRideDetailPointDto>,
    /// Total elapsed span from ride origin to the final sample, or `0` when empty.
    /// Bounded timelines preserve the full ride span even when interior points are thinned.
    pub total_duration_ms: u64,
    /// Number of interior continuity breaks caused by pauses, segment changes, or dropouts.
    pub gap_count: u32,
    /// Gap threshold in milliseconds applied when computing continuity.
    pub gap_threshold_ms: u64,
}

impl From<RideDetailTimelineTrack> for MobileRideDetailTimelineDto {
    fn from(value: RideDetailTimelineTrack) -> Self {
        Self {
            points: value.points.into_iter().map(Into::into).collect(),
            total_duration_ms: value.total_duration_ms,
            gap_count: value.gap_count,
            gap_threshold_ms: value.gap_threshold_ms,
        }
    }
}

impl From<MobileRideDetailTimelineDto> for RideDetailTimelineTrack {
    fn from(value: MobileRideDetailTimelineDto) -> Self {
        Self {
            points: value.points.into_iter().map(Into::into).collect(),
            total_duration_ms: value.total_duration_ms,
            gap_count: value.gap_count,
            gap_threshold_ms: value.gap_threshold_ms,
        }
    }
}

/// Speed of a saved ride's timeline, independent of any media player.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileRideReplayRateDto {
    /// Half speed.
    Half,
    /// Recorded speed.
    Normal,
    /// Double speed.
    Double,
    /// Quadruple speed.
    Quadruple,
}

/// Saved ride replay bounds shared by native timelines and map scrubbing.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, uniffi::Record)]
pub struct MobileRideReplayBoundsDto {
    /// Ride span extended through the latest saved listening-history event.
    pub effective_duration_ms: u64,
    /// Requested cursor constrained to the effective duration.
    pub cursor_elapsed_ms: u64,
}

/// Computes a saved ride's effective replay duration and clamps its cursor.
///
/// Listening history can extend beyond the final route or telemetry point. A ride
/// with neither points nor events has a zero duration and a zero cursor.
#[uniffi::export]
#[must_use]
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI owns boundary records and vectors"
)]
pub fn mobile_ride_replay_bounds(
    timeline: Option<MobileRideDetailTimelineDto>,
    listening_events: Vec<MobileRideDetailListeningEventInputDto>,
    requested_cursor_elapsed_ms: u64,
) -> MobileRideReplayBoundsDto {
    let timeline_duration_ms = timeline.map_or(0, |timeline| timeline.total_duration_ms);
    let listening_duration_ms = listening_events
        .iter()
        .map(|event| event.elapsed_ms)
        .max()
        .unwrap_or(0);
    let effective_duration_ms = timeline_duration_ms.max(listening_duration_ms);
    MobileRideReplayBoundsDto {
        effective_duration_ms,
        cursor_elapsed_ms: requested_cursor_elapsed_ms.min(effective_duration_ms),
    }
}

impl From<MobileRideReplayRateDto> for RideReplayRate {
    fn from(rate: MobileRideReplayRateDto) -> Self {
        match rate {
            MobileRideReplayRateDto::Half => Self::Half,
            MobileRideReplayRateDto::Normal => Self::Normal,
            MobileRideReplayRateDto::Double => Self::Double,
            MobileRideReplayRateDto::Quadruple => Self::Quadruple,
        }
    }
}

/// Position to project through the same cursor used for manual scrubbing.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileRideReplayStateDto {
    /// Elapsed ride time in milliseconds, including gaps.
    pub elapsed_ms: u64,
    /// Whether the caller should schedule another display update.
    pub playing: bool,
    /// Selected timeline speed.
    pub rate: MobileRideReplayRateDto,
}

impl From<RideReplayState> for MobileRideReplayStateDto {
    fn from(state: RideReplayState) -> Self {
        Self {
            elapsed_ms: state.elapsed_ms,
            playing: state.playing,
            rate: match state.rate {
                RideReplayRate::Half => MobileRideReplayRateDto::Half,
                RideReplayRate::Normal => MobileRideReplayRateDto::Normal,
                RideReplayRate::Double => MobileRideReplayRateDto::Double,
                RideReplayRate::Quadruple => MobileRideReplayRateDto::Quadruple,
            },
        }
    }
}

/// Clock scoped to one open saved ride. Supply monotonic milliseconds for all actions.
#[derive(Debug, uniffi::Object)]
pub struct MobileRideReplayClockHandle {
    inner: Mutex<RideReplayClock>,
}

impl MobileRideReplayClockHandle {
    fn clock(&self) -> std::sync::MutexGuard<'_, RideReplayClock> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

#[uniffi::export]
impl MobileRideReplayClockHandle {
    /// Create a paused clock for the saved timeline's full duration.
    #[uniffi::constructor]
    #[must_use]
    pub fn new(duration_ms: u64) -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::new(RideReplayClock::new(duration_ms)),
        })
    }

    /// Start or resume the ride, restarting at zero after completion.
    pub fn play(&self, now_ms: u64) -> MobileRideReplayStateDto {
        self.clock().play(now_ms).into()
    }

    /// Freeze position, including when leaving the detail screen.
    pub fn pause(&self, now_ms: u64) -> MobileRideReplayStateDto {
        self.clock().pause(now_ms).into()
    }

    /// Move the timeline to the requested ride timestamp.
    pub fn seek(&self, elapsed_ms: u64, now_ms: u64) -> MobileRideReplayStateDto {
        self.clock().seek(elapsed_ms, now_ms).into()
    }

    /// Change the playback rate at the current position.
    pub fn set_rate(&self, rate: MobileRideReplayRateDto, now_ms: u64) -> MobileRideReplayStateDto {
        self.clock().set_rate(rate.into(), now_ms).into()
    }

    /// Read the position at a monotonic display update.
    pub fn tick(&self, now_ms: u64) -> MobileRideReplayStateDto {
        self.clock().tick(now_ms).into()
    }
}

/// Synced cursor state projected from one scrubbed timestamp on a ride detail timeline.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, uniffi::Record)]
pub struct MobileRideDetailCursorDto {
    /// Requested scrub timestamp in milliseconds.
    pub cursor_elapsed_ms: u64,
    /// `true` when the cursor lies inside a pause/dropout gap or outside gap tolerance.
    pub in_gap: bool,
    /// Index of the matched point in `timeline.points` when `!in_gap`.
    pub sample_index: Option<u32>,
    /// Elapsed timestamp of the matched point when `!in_gap`.
    pub matched_elapsed_ms: Option<u64>,
    /// Matching map latitude (`1e7` degrees) from the nearest valid point, if any points exist.
    pub latitude_e7: Option<i32>,
    /// Matching map longitude (`1e7` degrees) from the nearest valid point, if any points exist.
    pub longitude_e7: Option<i32>,
    /// Live speed at the matched sample, or `None` when `in_gap`.
    pub speed_mm_per_s: Option<i32>,
    /// Live remaining headroom at the matched sample, or `None` when `in_gap`.
    pub headroom_permille: Option<u16>,
    /// Live battery percentage at the matched sample, or `None` when `in_gap`.
    pub battery_percent: Option<u8>,
    /// Segment identifier of the matched sample when `!in_gap`.
    pub segment_id: Option<u32>,
    /// Index into `listening_events` for the track active at `cursor_elapsed_ms`.
    pub active_listening_event_index: Option<u32>,
}

impl From<RideDetailCursorState> for MobileRideDetailCursorDto {
    fn from(value: RideDetailCursorState) -> Self {
        Self {
            cursor_elapsed_ms: value.cursor_elapsed_ms,
            in_gap: value.in_gap,
            sample_index: value.sample_index,
            matched_elapsed_ms: value.matched_elapsed_ms,
            latitude_e7: value.latitude_e7,
            longitude_e7: value.longitude_e7,
            speed_mm_per_s: value.speed_mm_per_s,
            headroom_permille: value.headroom_permille,
            battery_percent: value.battery_percent,
            segment_id: value.segment_id,
            active_listening_event_index: value.active_listening_event_index,
        }
    }
}

/// Builds a gap-preserving ride detail timeline from route and telemetry samples.
#[uniffi::export]
#[must_use]
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI passes Vec arguments by value"
)]
pub fn mobile_build_ride_detail_timeline(
    samples: Vec<MobileRideDetailSampleInputDto>,
) -> MobileRideDetailTimelineDto {
    let core_samples: Vec<RideDetailSampleInput> = samples.into_iter().map(Into::into).collect();
    build_ride_detail_timeline(&core_samples).into()
}

/// Projected gap-preserving ride detail timeline paired with its canonical wall-clock origin
/// and pre-thinning telemetry aggregates computed across all stored points.
#[derive(Clone, Debug, Default, Eq, PartialEq, uniffi::Record)]
pub struct MobileProjectedRideDetailTimelineDto {
    /// Bounded, gap-preserving timeline spanning the full stored ride.
    pub timeline: MobileRideDetailTimelineDto,
    /// Canonical Unix epoch millisecond origin matching `elapsed_ms == 0` on `timeline`.
    pub origin_wall_clock_ms: u64,
    /// Exact telemetry aggregates computed on all stored points before timeline thinning.
    pub aggregates: MobileRideDetailTelemetryAggregatesDto,
}

/// Exact `SQLite`-computed 8-week ride buckets and full-scope personal records.
#[derive(Clone, Debug, Default, Eq, PartialEq, uniffi::Record)]
pub struct MobileRideHistoryAnalyticsDto {
    /// Trailing 8-week buckets spanning `[now - 56d, now]` across all matching rides.
    pub weekly_buckets: Vec<MobileRideHistoryWeeklyBucketDto>,
    /// Full-scope personal records across all rides matching the active filter.
    pub personal_records: MobileRideHistoryPersonalRecordsDto,
}

/// One Rust-assembled first-page history refresh, including all overview analytics.
/// Keeping this in one FFI call gives both native clients the same filter and clock snapshot.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileRideHistorySnapshotDto {
    pub page: crate::MobileRidePageDto,
    pub vehicles: Vec<crate::MobileRideHistoryVehicleOptionDto>,
    pub last_7_days: MobileRideHistoryRollupDto,
    pub last_30_days: MobileRideHistoryRollupDto,
    pub all_time: MobileRideHistoryRollupDto,
    pub analytics: MobileRideHistoryAnalyticsDto,
}

/// Bounded, speed-colored route thumbnail projected for one stored ride.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileRideRouteThumbnailDto {
    /// Identifier of the projected ride.
    pub ride_id: MobileRideIdDto,
    /// Normalized `0..=1_000` permille vertices with speed intensity tiers.
    pub points: Vec<MobileRouteThumbnailPointDto>,
}

/// Complete Rust-assembled Ride Detail bundle loaded for one active selection token.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct MobileRideDetailBundleDto {
    /// Canonical stored ride record.
    pub ride: MobileRideRecordDto,
    /// Full-resolution projected route including Rust-grouped speed-colored segments.
    pub route: MobileRideMapRouteProjectionDto,
    /// Bounded timeline, canonical wall-clock origin, and pre-thinning telemetry aggregates.
    pub projected_timeline: MobileProjectedRideDetailTimelineDto,
    /// Pre-thinning energy accounting and timestamped peak report across stored measurements.
    pub measurements: MobileRideMeasurementsDto,
    /// Ride music listening history when available.
    pub music_history: Option<MobileMusicHistoryDto>,
    /// Retained music history policy/redaction state when available.
    pub music_history_state: Option<MobileMusicHistoryStateDto>,
    /// Non-fatal music history load error message, if either music query failed.
    pub music_error: Option<String>,
}

#[derive(Debug)]
struct ActiveDetailSelection {
    token: u64,
    ride_id: RideId,
    cancellation: RouteProjectionCancellation,
}

/// Rust-owned ride-history detail selection coordinator.
///
/// Owns monotonic selection tokens, cooperative route-projection cancellation, canonical UUID/hex
/// ride-ID parsing, and stale-result rejection across asynchronous UI loads.
#[derive(uniffi::Object)]
pub struct MobileRideHistorySelection {
    database: Arc<RideDatabaseHandle>,
    generation: AtomicU64,
    active: Mutex<Option<ActiveDetailSelection>>,
}

impl std::fmt::Debug for MobileRideHistorySelection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MobileRideHistorySelection")
            .field("generation", &self.generation.load(Ordering::SeqCst))
            .finish_non_exhaustive()
    }
}

impl MobileRideHistorySelection {
    fn begin_for_parsed_id(&self, ride_id: RideId) -> u64 {
        let mut active = self
            .active
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let token = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        if let Some(previous) = active.take() {
            previous.cancellation.cancel();
        }
        *active = Some(ActiveDetailSelection {
            token,
            ride_id,
            cancellation: RouteProjectionCancellation::new(),
        });
        token
    }
}

#[uniffi::export]
impl MobileRideHistorySelection {
    /// Begins selecting `ride_id`, cancelling any superseded detail projection and returning the
    /// Rust-owned monotonic selection token.
    ///
    /// # Errors
    /// Returns [`MobileRideDatabaseError::InvalidRideId`] when `ride_id` is malformed.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI owns boundary identifiers"
    )]
    pub fn begin_selection(
        &self,
        ride_id: MobileRideIdDto,
    ) -> Result<u64, MobileRideDatabaseError> {
        let parsed = parse_mobile_ride_id(&ride_id)?;
        Ok(self.begin_for_parsed_id(parsed))
    }

    /// Begins selecting a ride from a canonical hyphenated UUID or 32-char hex identifier string,
    /// cancelling any superseded detail projection and returning the monotonic selection token.
    ///
    /// # Errors
    /// Returns [`MobileRideDatabaseError::InvalidIdentifier`] when `ride_id` is not a valid UUID.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI owns boundary String arguments"
    )]
    pub fn begin_selection_by_id_string(
        &self,
        ride_id: String,
    ) -> Result<u64, MobileRideDatabaseError> {
        let parsed = Uuid::parse_str(ride_id.trim())
            .map(RideId::from_uuid)
            .map_err(|_| MobileRideDatabaseError::InvalidIdentifier)?;
        Ok(self.begin_for_parsed_id(parsed))
    }

    /// Clears the active detail selection, cancelling any in-flight projection and invalidating
    /// earlier tokens.
    #[must_use]
    pub fn clear_selection(&self) -> u64 {
        let mut active = self
            .active
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let token = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        if let Some(previous) = active.take() {
            previous.cancellation.cancel();
        }
        token
    }

    /// Returns `true` when `token` is still the active selection generation.
    #[must_use]
    pub fn is_token_current(&self, token: u64) -> bool {
        token > 0 && self.generation.load(Ordering::SeqCst) == token
    }

    /// Loads the ride record, full-resolution speed-colored route, pre-thinning detail timeline,
    /// and music history for `token`. Returns `Ok(None)` when `token` was superseded, cleared,
    /// cancelled, or the ride does not exist.
    ///
    /// # Errors
    /// Returns a typed database error when a non-cancelled `SQLite` or projection failure occurs.
    pub fn load_selected_detail(
        &self,
        token: u64,
        route_budget: u32,
        timeline_max_points: u32,
    ) -> Result<Option<MobileRideDetailBundleDto>, MobileRideDatabaseError> {
        let (ride_id, cancellation) = {
            let active = self
                .active
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let Some(current) = active.as_ref() else {
                return Ok(None);
            };
            if current.token != token || !self.is_token_current(token) {
                return Ok(None);
            }
            (current.ride_id, current.cancellation.clone())
        };

        let ride_result = self.database.inner.find_ride(ride_id);
        if !self.is_token_current(token) {
            return Ok(None);
        }
        let Some(ride_record) = ride_result.map_err(map_ride_database_error)? else {
            return Ok(None);
        };

        let budget = usize::try_from(route_budget)
            .ok()
            .and_then(RouteDisplayBudget::new)
            .ok_or(MobileRideDatabaseError::InvalidRouteProjection)?;
        let route_result = self.database.inner.project_route_points_cancellable(
            ride_id,
            None,
            budget,
            RoutePrivacyPolicy::Precise,
            &cancellation,
        );
        if !self.is_token_current(token) {
            return Ok(None);
        }
        let route_projection = match route_result {
            Ok(projection) => projection,
            Err(StorageError::Cancelled) => return Ok(None),
            Err(error) => return Err(map_ride_database_error(error)),
        };

        let timeline_result = self
            .database
            .inner
            .project_ride_detail_timeline(ride_id, timeline_max_points);
        if !self.is_token_current(token) {
            return Ok(None);
        }
        let projected = timeline_result.map_err(map_ride_database_error)?;

        let music_result = self.database.inner.music_history_with_state(ride_id);
        if !self.is_token_current(token) {
            return Ok(None);
        }

        let (music_history, music_history_state, music_error) = match music_result {
            Ok((history, state)) => (Some(history.into()), Some(state.into()), None),
            Err(error) => (None, None, Some(map_ride_database_error(error).to_string())),
        };

        Ok(Some(MobileRideDetailBundleDto {
            ride: mobile_ride_record_dto(&ride_record),
            route: mobile_route_projection_dto(&route_projection),
            projected_timeline: MobileProjectedRideDetailTimelineDto {
                timeline: projected.timeline.into(),
                origin_wall_clock_ms: projected.origin_wall_clock_ms,
                aggregates: projected.aggregates.into(),
            },
            measurements: projected.measurements.into(),
            music_history,
            music_history_state,
            music_error,
        }))
    }
}

impl From<libcutout_persistence::RideHistoryAnalyticsSnapshot> for MobileRideHistoryAnalyticsDto {
    fn from(snapshot: libcutout_persistence::RideHistoryAnalyticsSnapshot) -> Self {
        Self {
            weekly_buckets: snapshot
                .weekly_buckets
                .into_iter()
                .map(Into::into)
                .collect(),
            personal_records: snapshot.personal_records.into(),
        }
    }
}

#[uniffi::export]
impl RideDatabaseHandle {
    /// Creates a Rust-owned ride-history detail selection coordinator bound to this database.
    #[must_use]
    pub fn create_history_selection(self: Arc<Self>) -> Arc<MobileRideHistorySelection> {
        Arc::new(MobileRideHistorySelection {
            database: self,
            generation: AtomicU64::new(0),
            active: Mutex::new(None),
        })
    }

    /// Restores the loaded page depth and any off-page detail or preview. An explicit
    /// deep link may bypass the current filter. A refresh must respect it.
    ///
    /// # Errors
    /// Returns a [`MobileRideDatabaseError`] if reading rides or parsing an identifier fails.
    pub fn reload_ride_history(
        &self,
        ticket: MobileHistoryQueryTicketDto,
    ) -> Result<MobileRideHistorySnapshotDto, MobileRideDatabaseError> {
        let mut snapshot = self.ride_history_snapshot(
            None,
            ticket.limit,
            ticket.now_wall_clock_ms,
            ticket.filter.clone(),
        )?;
        let page = &mut snapshot.page;
        while page.rides.len() < ticket.retain_count as usize {
            let Some(cursor) = page.next_cursor.take() else {
                break;
            };
            let more =
                self.list_rides_filtered(Some(cursor), ticket.filter.clone(), ticket.limit)?;
            page.rides.extend(more.rides);
            page.next_cursor = more.next_cursor;
        }

        let Some(key) = ticket
            .requested_ride_id
            .as_ref()
            .or(ticket.selection_to_preserve.as_ref())
            .or(ticket.preview_to_preserve.as_ref())
        else {
            return Ok(snapshot);
        };
        let id = Uuid::parse_str(key).map_err(|_| MobileRideDatabaseError::InvalidIdentifier)?;
        let ride_id = MobileRideIdDto {
            bytes: id.into_bytes().to_vec(),
        };
        if !page.rides.iter().any(|ride| ride.id == ride_id) {
            let retained = if ticket.requested_ride_id.is_some() {
                self.find_ride(ride_id)?
            } else {
                self.find_ride_filtered(ride_id, ticket.filter)?
            };
            if let Some(ride) = retained {
                let index = page.rides.partition_point(|row| {
                    row.created_at_milliseconds >= ride.created_at_milliseconds
                });
                page.rides.insert(index, ride);
            }
        }
        Ok(snapshot)
    }

    /// Loads the first history page, filter vehicles, period totals, weekly buckets, and personal
    /// records through one native boundary using the same filter and wall-clock snapshot.
    ///
    /// # Errors
    /// Returns a [`MobileRideDatabaseError`] if the cursor, limit, or database query fails.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI owns boundary filter DTOs"
    )]
    pub fn ride_history_snapshot(
        &self,
        cursor: Option<crate::MobileRideCursorDto>,
        limit: u32,
        now_wall_clock_ms: u64,
        filter: MobileRideHistoryFilterDto,
    ) -> Result<MobileRideHistorySnapshotDto, MobileRideDatabaseError> {
        let snapshot = self
            .inner
            .ride_history_snapshot(
                crate::history_cursor(cursor)?,
                crate::mobile_query_limit(limit)?,
                now_wall_clock_ms,
                mobile_history_query(&filter),
            )
            .map_err(map_ride_database_error)?;
        Ok(MobileRideHistorySnapshotDto {
            page: crate::history_page_dto(&snapshot.page),
            vehicles: snapshot
                .vehicles
                .iter()
                .map(crate::history_vehicle_dto)
                .collect(),
            last_7_days: snapshot.last_7_days.into(),
            last_30_days: snapshot.last_30_days.into(),
            all_time: snapshot.all_time.into(),
            analytics: snapshot.analytics.into(),
        })
    }

    /// Computes an exact ride history rollup across all matching stored rides in a single
    /// atomic `SQLite` read transaction, independent of UI list pagination or page caps.
    ///
    /// `period` overrides `filter.created_after_milliseconds` (setting a 7-day or 30-day cutoff
    /// relative to `now_wall_clock_ms`, or clearing it for `AllTime`).
    ///
    /// # Errors
    ///
    /// Returns a typed database error when the query or `SQLite` read fails.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI owns boundary filter DTOs"
    )]
    pub fn ride_history_rollup(
        &self,
        period: MobileRideHistoryPeriodDto,
        now_wall_clock_ms: u64,
        filter: MobileRideHistoryFilterDto,
    ) -> Result<MobileRideHistoryRollupDto, MobileRideDatabaseError> {
        let query = mobile_history_query(&filter);
        self.inner
            .ride_history_rollup(period.into(), now_wall_clock_ms, query)
            .map(Into::into)
            .map_err(map_ride_database_error)
    }

    /// Computes exact 8-week ride buckets (ignoring `filter.created_after_milliseconds`) and
    /// full-scope personal records (honoring `filter`) across all matching stored rides in one
    /// atomic `SQLite` read transaction, independent of UI list pagination caps.
    ///
    /// # Errors
    ///
    /// Returns a typed database error when the query or `SQLite` read fails.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI owns boundary filter DTOs"
    )]
    pub fn ride_history_analytics(
        &self,
        now_wall_clock_ms: u64,
        filter: MobileRideHistoryFilterDto,
    ) -> Result<MobileRideHistoryAnalyticsDto, MobileRideDatabaseError> {
        let query = mobile_history_query(&filter);
        let snapshot = self
            .inner
            .ride_history_analytics(now_wall_clock_ms, query)
            .map_err(map_ride_database_error)?;
        Ok(snapshot.into())
    }

    /// Reads the ride header and stored route points for `ride_id` inside one atomic `SQLite`
    /// read transaction, computes pre-thinning telemetry aggregates, and builds a bounded,
    /// gap-preserving ride detail timeline with its canonical wall-clock origin.
    ///
    /// # Errors
    ///
    /// Returns a typed database error when the ride identifier or `SQLite` read fails.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI owns boundary identifiers"
    )]
    pub fn project_ride_detail_timeline(
        &self,
        ride_id: MobileRideIdDto,
        max_points: u32,
    ) -> Result<MobileProjectedRideDetailTimelineDto, MobileRideDatabaseError> {
        let parsed_id = parse_mobile_ride_id(&ride_id)?;
        let projected = self
            .inner
            .project_ride_detail_timeline(parsed_id, max_points)
            .map_err(map_ride_database_error)?;
        Ok(MobileProjectedRideDetailTimelineDto {
            timeline: projected.timeline.into(),
            origin_wall_clock_ms: projected.origin_wall_clock_ms,
            aggregates: projected.aggregates.into(),
        })
    }

    /// Reconstructs energy totals, charge stops, and timestamped peaks for `ride_id` across all
    /// persisted synchronized electrical/speed observations before timeline thinning.
    ///
    /// # Errors
    ///
    /// Returns a typed database error when the ride identifier or `SQLite` read fails.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI owns boundary identifiers"
    )]
    pub fn project_ride_measurements(
        &self,
        ride_id: MobileRideIdDto,
    ) -> Result<MobileRideMeasurementsDto, MobileRideDatabaseError> {
        let parsed_id = parse_mobile_ride_id(&ride_id)?;
        self.inner
            .project_ride_measurements(parsed_id)
            .map(Into::into)
            .map_err(map_ride_database_error)
    }

    /// Projects speed-colored, bounded route thumbnails for up to 64 stored rides in one atomic
    /// `SQLite` read transaction.
    ///
    /// # Errors
    ///
    /// Returns a typed database error when any ride identifier or the `SQLite` read fails.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI owns boundary identifier lists"
    )]
    pub fn project_route_thumbnails(
        &self,
        ride_ids: Vec<MobileRideIdDto>,
        max_points_per_ride: u32,
    ) -> Result<Vec<MobileRideRouteThumbnailDto>, MobileRideDatabaseError> {
        let mut parsed_ids = Vec::with_capacity(ride_ids.len());
        for ride_id in &ride_ids {
            parsed_ids.push(parse_mobile_ride_id(ride_id)?);
        }
        let projected = self
            .inner
            .project_route_thumbnails(parsed_ids, max_points_per_ride)
            .map_err(map_ride_database_error)?;
        Ok(projected
            .into_iter()
            .map(|item| MobileRideRouteThumbnailDto {
                ride_id: MobileRideIdDto {
                    bytes: item.ride_id.uuid().as_bytes().to_vec(),
                },
                points: item.points.into_iter().map(Into::into).collect(),
            })
            .collect())
    }
}

/// Projects one scrubbed `cursor_elapsed_ms` onto `timeline` and `listening_events`.
#[uniffi::export]
#[must_use]
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI passes record and Vec arguments by value"
)]
pub fn mobile_project_ride_detail_cursor(
    timeline: MobileRideDetailTimelineDto,
    listening_events: Vec<MobileRideDetailListeningEventInputDto>,
    cursor_elapsed_ms: u64,
) -> MobileRideDetailCursorDto {
    MobileRideDetailTimelineHandle::new(timeline, listening_events).cursor_at(cursor_elapsed_ms)
}

/// A saved ride's cursor inputs, prepared once per timeline and listening history revision.
#[derive(uniffi::Object)]
pub struct MobileRideDetailTimelineHandle {
    timeline: RideDetailTimelineTrack,
    events: Vec<RideDetailListeningEventInput>,
    original_indices: Option<Vec<usize>>,
}

impl std::fmt::Debug for MobileRideDetailTimelineHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MobileRideDetailTimelineHandle")
            .field("points", &self.timeline.points.len())
            .field("events", &self.events.len())
            .finish_non_exhaustive()
    }
}

#[uniffi::export]
impl MobileRideDetailTimelineHandle {
    /// Prepare the timeline once. Only event times are needed to select a local song row.
    #[uniffi::constructor]
    #[must_use]
    pub fn new(
        timeline: MobileRideDetailTimelineDto,
        listening_events: Vec<MobileRideDetailListeningEventInputDto>,
    ) -> Arc<Self> {
        let mut timeline = RideDetailTimelineTrack::from(timeline);
        let original_indices = normalize_cursor_order(&mut timeline);
        // Do not retain a second copy of titles or artists in the replay handle.
        let events = listening_events
            .into_iter()
            .map(|event| RideDetailListeningEventInput {
                elapsed_ms: event.elapsed_ms,
                track_title: String::new(),
                artist: String::new(),
            })
            .collect();
        Arc::new(Self {
            timeline,
            events,
            original_indices,
        })
    }

    /// Project one timestamp without transferring route and song lists again.
    #[must_use]
    pub fn cursor_at(&self, elapsed_ms: u64) -> MobileRideDetailCursorDto {
        self.map_cursor(project_ride_detail_cursor(
            &self.timeline,
            &self.events,
            elapsed_ms,
        ))
    }

    /// Number of 15 fps frames for a recap of this ride, or zero if unavailable.
    #[must_use]
    pub fn video_frame_count(&self) -> u32 {
        self.recap().map_or(0, RideVideoRecap::frame_count)
    }

    /// Ride-relative sampling timestamp for a frame in the generated recap.
    #[must_use]
    pub fn video_frame_time_us(&self, frame_index: u32) -> Option<u64> {
        self.recap()?.frame_time_us(frame_index)
    }

    /// Project a frame without listening history. Positive offsets move the
    /// start of a clip later in the ride. Times outside the ride return no data.
    #[must_use]
    pub fn video_frame(
        &self,
        presentation_us: u64,
        ride_offset_ms: i64,
    ) -> Option<MobileRideDetailCursorDto> {
        let cursor = project_ride_video_frame(&self.timeline, presentation_us, ride_offset_ms)?;
        Some(self.map_cursor(cursor))
    }
}

impl MobileRideDetailTimelineHandle {
    fn recap(&self) -> Option<RideVideoRecap> {
        let duration = self.timeline.total_duration_ms;
        if self.timeline.points.last()?.elapsed_ms > duration {
            return None;
        }
        RideVideoRecap::new(duration)
    }

    fn map_cursor(&self, mut cursor: RideDetailCursorState) -> MobileRideDetailCursorDto {
        if let Some(indices) = &self.original_indices {
            cursor.sample_index = cursor
                .sample_index
                .and_then(|index| indices.get(index as usize))
                .and_then(|&index| u32::try_from(index).ok());
        }
        cursor.into()
    }
}

// Production timelines are ordered and already carry gap boundaries from before thinning.
// Preserve them. Only repair ordering and rebuild adjacency for unsorted caller input.
fn normalize_cursor_order(core_timeline: &mut RideDetailTimelineTrack) -> Option<Vec<usize>> {
    let is_sorted = core_timeline
        .points
        .windows(2)
        .all(|pair| pair[1].elapsed_ms >= pair[0].elapsed_ms);
    if is_sorted {
        return None;
    }

    let gap_limit = if core_timeline.gap_threshold_ms > 0 {
        core_timeline.gap_threshold_ms
    } else {
        cutout_core::RIDE_DETAIL_GAP_THRESHOLD_MS
    };
    let mut indexed: Vec<(usize, RideDetailTimelinePoint)> =
        std::mem::take(&mut core_timeline.points)
            .into_iter()
            .enumerate()
            .collect();
    indexed.sort_by_key(|(_, point)| point.elapsed_ms);
    let mut prev: Option<(u64, u32)> = None;
    let mut sorted_points = Vec::with_capacity(indexed.len());
    let mut original_indices = Vec::with_capacity(indexed.len());
    for (orig_idx, mut point) in indexed {
        point.connected_to_previous = prev.is_some_and(|(prev_elapsed, prev_seg)| {
            prev_seg == point.segment_id
                && point.elapsed_ms.saturating_sub(prev_elapsed) <= gap_limit
        });
        prev = Some((point.elapsed_ms, point.segment_id));
        original_indices.push(orig_idx);
        sorted_points.push(point);
    }
    core_timeline.points = sorted_points;
    Some(original_indices)
}

/// Aggregated ride metrics for one 7-day bucket in an 8-week series.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, uniffi::Record)]
pub struct MobileRideHistoryWeeklyBucketDto {
    /// Bucket index (`0` = oldest 7-day window, `7` = current trailing 7-day window).
    pub week_index: u8,
    /// Inclusive window start timestamp in Unix epoch milliseconds.
    pub week_start_ms: u64,
    /// Window end timestamp in Unix epoch milliseconds.
    pub week_end_ms: u64,
    /// Number of rides started inside this bucket.
    pub ride_count: u32,
    /// Total recorded distance across rides in this bucket in millimetres.
    pub total_distance_mm: u64,
    /// Total recorded active duration across rides in this bucket in milliseconds.
    pub total_duration_ms: u64,
}

impl From<RideHistoryWeeklyBucket> for MobileRideHistoryWeeklyBucketDto {
    fn from(value: RideHistoryWeeklyBucket) -> Self {
        Self {
            week_index: value.week_index,
            week_start_ms: value.week_start_ms,
            week_end_ms: value.week_end_ms,
            ride_count: value.ride_count,
            total_distance_mm: value.total_distance_mm,
            total_duration_ms: value.total_duration_ms,
        }
    }
}

/// Computes an 8-week trailing ride series spanning `[now - 56d, now]`.
#[uniffi::export]
#[must_use]
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI passes Vec arguments by value"
)]
pub fn mobile_compute_weekly_ride_series(
    now_wall_clock_ms: u64,
    items: Vec<MobileRideHistoryRollupInputDto>,
) -> Vec<MobileRideHistoryWeeklyBucketDto> {
    let core_items: Vec<RideHistoryRollupItem> = items.into_iter().map(Into::into).collect();
    compute_weekly_ride_series(now_wall_clock_ms, &core_items)
        .into_iter()
        .map(Into::into)
        .collect()
}

/// Candidate ride summary evaluated by [`mobile_compute_ride_personal_records`].
#[derive(Clone, Debug, Default, Eq, PartialEq, uniffi::Record)]
pub struct MobileRideHistoryRecordCandidateDto {
    /// Stable ride identifier.
    pub ride_id: String,
    /// Physical vehicle category for this ride, if known.
    pub vehicle_kind: Option<MobileVehicleKindDto>,
    /// Recorded ride distance in millimetres.
    pub distance_mm: u64,
    /// Peak speed observed during the ride in millimetres per second, if known.
    pub max_speed_mm_per_s: Option<i32>,
    /// Total elevation gain observed during the ride in millimetres, if known.
    pub elevation_gain_mm: Option<u64>,
}

impl From<MobileRideHistoryRecordCandidateDto> for RideHistoryRecordCandidate {
    fn from(value: MobileRideHistoryRecordCandidateDto) -> Self {
        Self {
            ride_id: value.ride_id,
            vehicle_kind: value.vehicle_kind.map(VehicleKind::from),
            distance_mm: value.distance_mm,
            max_speed_mm_per_s: value.max_speed_mm_per_s,
            elevation_gain_mm: value.elevation_gain_mm,
        }
    }
}

/// Truthful personal records across matching candidate rides.
#[derive(Clone, Debug, Default, Eq, PartialEq, uniffi::Record)]
pub struct MobileRideHistoryPersonalRecordsDto {
    /// Identifier of the longest ride (`distance_mm > 0`), if any.
    pub longest_ride_id: Option<String>,
    /// Distance of the longest ride in millimetres, if any.
    pub longest_ride_mm: Option<u64>,
    /// Identifier of the fastest ride (`abs(max_speed) > 0`), if any.
    pub fastest_ride_id: Option<String>,
    /// Peak speed magnitude of the fastest ride in millimetres per second, if any.
    pub fastest_speed_mm_per_s: Option<i32>,
    /// Identifier of the ride with the most elevation gain (`elevation_gain_mm > 0`), if any.
    pub most_climb_ride_id: Option<String>,
    /// Elevation gain of the top climbing ride in millimetres, if any.
    pub most_climb_mm: Option<u64>,
}

impl From<RideHistoryPersonalRecords> for MobileRideHistoryPersonalRecordsDto {
    fn from(value: RideHistoryPersonalRecords) -> Self {
        Self {
            longest_ride_id: value.longest_ride_id,
            longest_ride_mm: value.longest_ride_mm,
            fastest_ride_id: value.fastest_ride_id,
            fastest_speed_mm_per_s: value.fastest_speed_mm_per_s,
            most_climb_ride_id: value.most_climb_ride_id,
            most_climb_mm: value.most_climb_mm,
        }
    }
}

/// Computes personal records across `candidates`, optionally filtered by `vehicle_kind_filter`.
#[uniffi::export]
#[must_use]
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI passes Vec arguments by value"
)]
pub fn mobile_compute_ride_personal_records(
    candidates: Vec<MobileRideHistoryRecordCandidateDto>,
    vehicle_kind_filter: Option<MobileVehicleKindDto>,
) -> MobileRideHistoryPersonalRecordsDto {
    let core_candidates: Vec<RideHistoryRecordCandidate> =
        candidates.into_iter().map(Into::into).collect();
    compute_ride_personal_records(&core_candidates, vehicle_kind_filter.map(VehicleKind::from))
        .into()
}

/// Relative or thresholded speed intensity band for route coloring and breakdown shares.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, uniffi::Enum)]
pub enum MobileRideSpeedIntensityTierDto {
    /// Speed reading is absent.
    #[default]
    Unknown,
    /// Low-intensity cruising speed.
    Cruise,
    /// Moderate-to-brisk riding speed.
    Fast,
    /// High-intensity push near the ride peak or high absolute speed.
    Send,
}

impl From<RideSpeedIntensityTier> for MobileRideSpeedIntensityTierDto {
    fn from(value: RideSpeedIntensityTier) -> Self {
        match value {
            RideSpeedIntensityTier::Unknown => Self::Unknown,
            RideSpeedIntensityTier::Cruise => Self::Cruise,
            RideSpeedIntensityTier::Fast => Self::Fast,
            RideSpeedIntensityTier::Send => Self::Send,
        }
    }
}

/// Classifies each speed sample in a route relative to the route's peak speed magnitude.
#[uniffi::export]
#[must_use]
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI passes Vec arguments by value"
)]
pub fn mobile_classify_route_intensity_tiers(
    speeds_mm_per_s: Vec<Option<i32>>,
) -> Vec<MobileRideSpeedIntensityTierDto> {
    classify_route_intensity_tiers(&speeds_mm_per_s)
        .into_iter()
        .map(Into::into)
        .collect()
}

/// Input GPS and speed sample used to construct a compact route thumbnail polyline.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileRouteThumbnailInputPointDto {
    /// WGS84 latitude scaled by `1e7`.
    pub latitude_e7: i32,
    /// WGS84 longitude scaled by `1e7`.
    pub longitude_e7: i32,
    /// Instantaneous speed in millimetres per second, if known.
    pub speed_mm_per_s: Option<i32>,
    /// Canonical route segment identifier.
    pub segment_id: u32,
}

/// Keep route breaks even when a device reuses a segment ID after a gap.
#[uniffi::export]
#[must_use]
pub fn mobile_history_thumbnail_points(
    points: Vec<MobileRideDetailPointDto>,
) -> Vec<MobileRouteThumbnailInputPointDto> {
    let mut segment_id = 0u32;
    let mut previous = None;
    points
        .into_iter()
        .map(|point| {
            if previous.is_some_and(|id| id != point.segment_id || !point.connected_to_previous) {
                segment_id = segment_id.saturating_add(1);
            }
            previous = Some(point.segment_id);
            MobileRouteThumbnailInputPointDto {
                latitude_e7: point.latitude_e7,
                longitude_e7: point.longitude_e7,
                speed_mm_per_s: point.speed_mm_per_s,
                segment_id,
            }
        })
        .collect()
}

impl From<MobileRouteThumbnailInputPointDto> for RouteThumbnailInputPoint {
    fn from(value: MobileRouteThumbnailInputPointDto) -> Self {
        Self {
            latitude_e7: value.latitude_e7,
            longitude_e7: value.longitude_e7,
            speed_mm_per_s: value.speed_mm_per_s,
            segment_id: value.segment_id,
        }
    }
}

/// Normalized route thumbnail vertex in top-down `0..=1_000` permille screen coordinates.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileRouteThumbnailPointDto {
    /// Horizontal screen coordinate (`60..=940` when bounded, `500` when degenerate).
    pub x_permille: u16,
    /// Vertical top-down screen coordinate (`60..=940` when bounded; higher latitude = smaller `y`).
    pub y_permille: u16,
    /// Classified speed intensity tier at this point.
    pub intensity: MobileRideSpeedIntensityTierDto,
    /// `false` for the first point or across a segment boundary.
    pub connected_to_previous: bool,
}

impl From<RouteThumbnailPoint> for MobileRouteThumbnailPointDto {
    fn from(value: RouteThumbnailPoint) -> Self {
        Self {
            x_permille: value.x_permille,
            y_permille: value.y_permille,
            intensity: value.intensity.into(),
            connected_to_previous: value.connected_to_previous,
        }
    }
}

/// Builds a bounded, aspect-preserving route thumbnail polyline centered in `[60..=940]` permille.
#[uniffi::export]
#[must_use]
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI passes Vec arguments by value"
)]
pub fn mobile_build_route_thumbnail_polyline(
    points: Vec<MobileRouteThumbnailInputPointDto>,
    max_points: u32,
) -> Vec<MobileRouteThumbnailPointDto> {
    let core_points: Vec<RouteThumbnailInputPoint> = points.into_iter().map(Into::into).collect();
    build_route_thumbnail_polyline(&core_points, max_points)
        .into_iter()
        .map(Into::into)
        .collect()
}

/// One ordered or unordered telemetry sample supplied to [`mobile_compute_ride_detail_aggregates`].
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, uniffi::Record)]
pub struct MobileRideDetailAggregateSampleDto {
    /// Elapsed time since the start of the ride in milliseconds.
    pub elapsed_ms: u64,
    /// Instantaneous speed in millimetres per second, if known.
    pub speed_mm_per_s: Option<i32>,
    /// PWM / duty usage in permille (`0..=1_000`), if known.
    pub pwm_permille: Option<u16>,
    /// Altitude in millimetres, if known.
    pub altitude_mm: Option<i64>,
    /// Hottest vehicle temperature in millicelsius, if known.
    pub temperature_mc: Option<i32>,
    /// Battery percentage (`0..=100`), if known.
    pub battery_percent: Option<u8>,
    /// Vehicle pitch angle in millidegrees, if known.
    pub pitch_millidegrees: Option<i32>,
    /// Acceleration magnitude in milli-g, if known.
    pub accel_milli_g: Option<u32>,
    /// Canonical route segment identifier.
    pub segment_id: u32,
}

impl From<MobileRideDetailAggregateSampleDto> for RideDetailAggregateSample {
    fn from(value: MobileRideDetailAggregateSampleDto) -> Self {
        Self {
            elapsed_ms: value.elapsed_ms,
            speed_mm_per_s: value.speed_mm_per_s,
            pwm_permille: value.pwm_permille,
            altitude_mm: value.altitude_mm,
            temperature_mc: value.temperature_mc,
            battery_percent: value.battery_percent,
            pitch_millidegrees: value.pitch_millidegrees,
            accel_milli_g: value.accel_milli_g,
            segment_id: value.segment_id,
        }
    }
}

/// Truthful peak telemetry aggregates and speed intensity shares for a completed ride.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, uniffi::Record)]
pub struct MobileRideDetailTelemetryAggregatesDto {
    /// Highest observed speed magnitude in millimetres per second, if known.
    pub max_speed_mm_per_s: Option<i32>,
    /// Mean of known speed magnitudes in millimetres per second, if any speed samples exist.
    pub average_speed_mm_per_s: Option<i32>,
    /// Highest observed PWM / duty usage in permille (`0..=1_000`), if known.
    pub max_pwm_permille: Option<u16>,
    /// Longest contiguous duration within `50` permille of `max_pwm_permille` across connected samples.
    pub peak_pwm_held_ms: Option<u64>,
    /// Sum of positive altitude steps `>= 1_500` mm within connected samples, if at least two altitude samples exist.
    pub elevation_gain_mm: Option<u64>,
    /// Sum of negative altitude steps `>= 1_500` mm within connected samples, if at least two altitude samples exist.
    pub elevation_loss_mm: Option<u64>,
    /// Highest observed temperature in millicelsius, if known.
    pub max_temperature_mc: Option<i32>,
    /// First observed battery percentage (`0..=100`), if known.
    pub battery_start_percent: Option<u8>,
    /// Last observed battery percentage (`0..=100`), if known.
    pub battery_end_percent: Option<u8>,
    /// Saturated battery percentage depleted from start to end, if both are known.
    pub battery_used_percent: Option<u8>,
    /// Highest observed pitch angle magnitude in millidegrees, if known.
    pub max_pitch_millidegrees: Option<i32>,
    /// Highest observed acceleration in milli-g, if known.
    pub max_accel_milli_g: Option<u32>,
    /// Share of samples classified as `Cruise` in permille (`0..=1_000`).
    pub cruise_share_permille: u16,
    /// Share of samples classified as `Fast` in permille (`0..=1_000`).
    pub fast_share_permille: u16,
    /// Share of samples classified as `Send` in permille (`0..=1_000`).
    pub send_share_permille: u16,
    /// Share of samples classified as `Unknown` in permille (`0..=1_000`).
    pub unknown_share_permille: u16,
}

impl From<RideDetailTelemetryAggregates> for MobileRideDetailTelemetryAggregatesDto {
    fn from(value: RideDetailTelemetryAggregates) -> Self {
        Self {
            max_speed_mm_per_s: value.max_speed_mm_per_s,
            average_speed_mm_per_s: value.average_speed_mm_per_s,
            max_pwm_permille: value.max_pwm_permille,
            peak_pwm_held_ms: value.peak_pwm_held_ms,
            elevation_gain_mm: value.elevation_gain_mm,
            elevation_loss_mm: value.elevation_loss_mm,
            max_temperature_mc: value.max_temperature_mc,
            battery_start_percent: value.battery_start_percent,
            battery_end_percent: value.battery_end_percent,
            battery_used_percent: value.battery_used_percent,
            max_pitch_millidegrees: value.max_pitch_millidegrees,
            max_accel_milli_g: value.max_accel_milli_g,
            cruise_share_permille: value.cruise_share_permille,
            fast_share_permille: value.fast_share_permille,
            send_share_permille: value.send_share_permille,
            unknown_share_permille: value.unknown_share_permille,
        }
    }
}

/// Computes truthful peak telemetry aggregates and intensity shares for one ride's samples.
#[uniffi::export]
#[must_use]
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI passes Vec arguments by value"
)]
pub fn mobile_compute_ride_detail_aggregates(
    samples: Vec<MobileRideDetailAggregateSampleDto>,
) -> MobileRideDetailTelemetryAggregatesDto {
    let core_samples: Vec<RideDetailAggregateSample> =
        samples.into_iter().map(Into::into).collect();
    compute_ride_detail_aggregates(&core_samples).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thumbnail_segments_break_on_gaps_and_source_changes_once() {
        let point = |segment_id, connected_to_previous| MobileRideDetailPointDto {
            elapsed_ms: 10,
            latitude_e7: 1,
            longitude_e7: 2,
            speed_mm_per_s: Some(0),
            headroom_permille: None,
            battery_percent: None,
            segment_id,
            connected_to_previous,
        };
        let result = mobile_history_thumbnail_points(vec![
            point(7, false),
            point(7, true),
            point(7, false),
            point(8, true),
            point(9, false),
        ]);
        assert_eq!(
            result.iter().map(|p| p.segment_id).collect::<Vec<_>>(),
            [0, 0, 1, 2, 3]
        );
        assert_eq!(result[0].speed_mm_per_s, Some(0));
    }

    #[test]
    fn rollup_ffi_computes_windowed_totals_and_speeds() {
        let now = 1_800_000_000_000_u64;
        let day_ms = 24 * 60 * 60 * 1_000_u64;
        let items = vec![
            MobileRideHistoryRollupInputDto {
                started_at_ms: now - day_ms,
                distance_mm: 6_000_000,
                duration_ms: 500_000,
                max_speed_mm_per_s: Some(15_000),
            },
            MobileRideHistoryRollupInputDto {
                started_at_ms: now - 20 * day_ms,
                distance_mm: 12_000_000,
                duration_ms: 1_000_000,
                max_speed_mm_per_s: Some(19_000),
            },
        ];

        let seven_days = mobile_compute_ride_history_rollup(
            MobileRideHistoryPeriodDto::Last7Days,
            now,
            items.clone(),
        );
        assert_eq!(seven_days.ride_count, 1);
        assert_eq!(seven_days.total_distance_mm, 6_000_000);
        assert_eq!(seven_days.peak_speed_mm_per_s, Some(15_000));
        assert_eq!(seven_days.average_speed_mm_per_s, Some(12_000));

        let all_time =
            mobile_compute_ride_history_rollup(MobileRideHistoryPeriodDto::AllTime, now, items);
        assert_eq!(all_time.ride_count, 2);
        assert_eq!(all_time.longest_ride_mm, Some(12_000_000));
        assert_eq!(all_time.peak_speed_mm_per_s, Some(19_000));
        assert_eq!(all_time.average_speed_mm_per_s, Some(12_000));
    }

    #[test]
    fn saved_ride_replay_bounds_include_history_and_clamp_cursor() {
        let event = |elapsed_ms| MobileRideDetailListeningEventInputDto {
            elapsed_ms,
            track_title: "Track".to_owned(),
            artist: "Artist".to_owned(),
        };
        let timeline = mobile_build_ride_detail_timeline(vec![
            MobileRideDetailSampleInputDto {
                elapsed_ms: 0,
                latitude_e7: 400_000_000,
                longitude_e7: -105_000_000,
                speed_mm_per_s: Some(4_000),
                headroom_permille: None,
                battery_percent: None,
                segment_id: 0,
            },
            MobileRideDetailSampleInputDto {
                elapsed_ms: 10_000,
                latitude_e7: 400_001_000,
                longitude_e7: -105_000_100,
                speed_mm_per_s: Some(5_000),
                headroom_permille: None,
                battery_percent: None,
                segment_id: 0,
            },
        ]);

        let event_after_last_point =
            mobile_ride_replay_bounds(Some(timeline.clone()), vec![event(14_000)], 20_000);
        assert_eq!(event_after_last_point.effective_duration_ms, 14_000);
        assert_eq!(event_after_last_point.cursor_elapsed_ms, 14_000);

        let normal_ride =
            mobile_ride_replay_bounds(Some(timeline.clone()), vec![event(8_000)], 7_000);
        assert_eq!(normal_ride.effective_duration_ms, 10_000);
        assert_eq!(normal_ride.cursor_elapsed_ms, 7_000);

        let no_points_with_history = mobile_ride_replay_bounds(None, vec![event(6_000)], 9_000);
        assert_eq!(no_points_with_history.effective_duration_ms, 6_000);
        assert_eq!(no_points_with_history.cursor_elapsed_ms, 6_000);

        let no_points_or_history = mobile_ride_replay_bounds(None, Vec::new(), 9_000);
        assert_eq!(no_points_or_history.effective_duration_ms, 0);
        assert_eq!(no_points_or_history.cursor_elapsed_ms, 0);
    }

    #[test]
    fn detail_timeline_and_cursor_round_trip_through_ffi_dtos() {
        let timeline = mobile_build_ride_detail_timeline(vec![
            MobileRideDetailSampleInputDto {
                elapsed_ms: 0,
                latitude_e7: 400_000_000,
                longitude_e7: -105_000_000,
                speed_mm_per_s: Some(4_000),
                headroom_permille: Some(800),
                battery_percent: Some(95),
                segment_id: 0,
            },
            MobileRideDetailSampleInputDto {
                elapsed_ms: 2_000,
                latitude_e7: 400_001_000,
                longitude_e7: -105_000_100,
                speed_mm_per_s: Some(7_000),
                headroom_permille: Some(620),
                battery_percent: Some(94),
                segment_id: 0,
            },
            MobileRideDetailSampleInputDto {
                elapsed_ms: 12_000,
                latitude_e7: 400_009_000,
                longitude_e7: -105_000_900,
                speed_mm_per_s: Some(5_000),
                headroom_permille: Some(710),
                battery_percent: Some(91),
                segment_id: 1,
            },
        ]);

        assert_eq!(timeline.points.len(), 3);
        assert_eq!(timeline.gap_count, 1);
        assert!(!timeline.points[0].connected_to_previous);
        assert!(timeline.points[1].connected_to_previous);
        assert!(!timeline.points[2].connected_to_previous);

        let events = vec![
            MobileRideDetailListeningEventInputDto {
                elapsed_ms: 0,
                track_title: "Intro".to_owned(),
                artist: "Artist".to_owned(),
            },
            MobileRideDetailListeningEventInputDto {
                elapsed_ms: 8_000,
                track_title: "Drop".to_owned(),
                artist: "Artist".to_owned(),
            },
        ];

        let retained = MobileRideDetailTimelineHandle::new(timeline.clone(), events.clone());
        let in_gap = mobile_project_ride_detail_cursor(timeline.clone(), events.clone(), 9_000);
        assert_eq!(retained.cursor_at(9_000), in_gap);
        assert!(in_gap.in_gap);
        assert_eq!(in_gap.speed_mm_per_s, None);
        assert_eq!(in_gap.latitude_e7, Some(400_009_000));
        assert_eq!(in_gap.active_listening_event_index, Some(1));

        assert_eq!(retained.video_frame_count(), 180);
        assert_eq!(retained.video_frame_time_us(135), Some(9_000_000));
        assert_eq!(retained.video_frame_time_us(180), None);
        let silent_gap = retained.video_frame(10_000_000, -1_000).unwrap();
        assert!(silent_gap.in_gap);
        assert_eq!(silent_gap.speed_mm_per_s, None);
        assert_eq!(silent_gap.active_listening_event_index, None);
        assert!(retained.video_frame(12_000_001, 0).is_none());

        // A timed cursor and a manual seek must resolve the same gap and song.
        let replay = MobileRideReplayClockHandle::new(timeline.total_duration_ms);
        assert!(!replay.tick(0).playing);
        assert!(replay.play(100).playing);
        assert_eq!(replay.tick(1_100).elapsed_ms, 1_000);
        let rate = replay.set_rate(MobileRideReplayRateDto::Double, 1_100);
        assert_eq!(rate.rate, MobileRideReplayRateDto::Double);
        let timed = replay.tick(5_100);
        assert_eq!(timed.elapsed_ms, 9_000);
        assert_eq!(
            mobile_project_ride_detail_cursor(timeline.clone(), events.clone(), timed.elapsed_ms),
            in_gap
        );
        let paused = replay.pause(5_100);
        assert_eq!(paused, replay.tick(60_000));
        let scrubbed = replay.seek(1_500, 60_000);
        assert!(!scrubbed.playing);
        let from_replay = mobile_project_ride_detail_cursor(
            timeline.clone(),
            events.clone(),
            scrubbed.elapsed_ms,
        );
        let on_sample = mobile_project_ride_detail_cursor(timeline, events, 1_500);
        assert_eq!(retained.cursor_at(1_500), on_sample);
        assert_eq!(retained.cursor_at(9_000), in_gap);
        assert_eq!(from_replay, on_sample);
        assert!(!on_sample.in_gap);
        assert_eq!(on_sample.sample_index, Some(1));
        assert_eq!(on_sample.speed_mm_per_s, Some(7_000));
        assert_eq!(on_sample.active_listening_event_index, Some(0));
    }
    #[test]
    fn database_handle_rollup_and_timeline_projection_round_trip() {
        let _guard = crate::tests::RIDE_DATABASE_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let db_path =
            std::env::temp_dir().join(format!("cutout-ffi-analytics-{}.sqlite", Uuid::new_v4()));
        let handle = crate::open_ride_database(db_path.to_string_lossy().into_owned()).unwrap();

        let rollup = handle
            .ride_history_rollup(
                MobileRideHistoryPeriodDto::Last7Days,
                1_800_000_000_000,
                MobileRideHistoryFilterDto {
                    created_after_milliseconds: None,
                    created_before_exclusive_milliseconds: None,
                    vehicle_identity: None,
                    search_text: None,
                    include_short_rides: true,
                },
            )
            .unwrap();
        assert_eq!(rollup.ride_count, 0);

        let missing = handle
            .project_ride_detail_timeline(
                MobileRideIdDto {
                    bytes: Uuid::new_v4().as_bytes().to_vec(),
                },
                100,
            )
            .unwrap();
        assert_eq!(missing.timeline.points, Vec::new());
        assert_eq!(missing.origin_wall_clock_ms, 0);

        handle.shutdown().unwrap();
        let _ = std::fs::remove_file(db_path);
    }

    #[test]
    fn cursor_projection_remaps_indices_and_recomputes_gaps_for_unsorted_ffi_input() {
        let unsorted = MobileRideDetailTimelineDto {
            points: vec![
                MobileRideDetailPointDto {
                    elapsed_ms: 10_000,
                    latitude_e7: 400_002_000,
                    longitude_e7: -105_000_000,
                    speed_mm_per_s: Some(6_000),
                    headroom_permille: None,
                    battery_percent: None,
                    segment_id: 1,
                    connected_to_previous: true,
                },
                MobileRideDetailPointDto {
                    elapsed_ms: 0,
                    latitude_e7: 400_000_000,
                    longitude_e7: -105_000_000,
                    speed_mm_per_s: Some(4_000),
                    headroom_permille: None,
                    battery_percent: None,
                    segment_id: 0,
                    connected_to_previous: true,
                },
            ],
            total_duration_ms: 10_000,
            gap_count: 1,
            gap_threshold_ms: 5_000,
        };
        // Exact match at elapsed_ms == 0 must point back to original index 1.
        let retained = MobileRideDetailTimelineHandle::new(unsorted.clone(), Vec::new());
        let at_start = mobile_project_ride_detail_cursor(unsorted.clone(), Vec::new(), 0);
        assert_eq!(retained.cursor_at(0), at_start);
        assert_eq!(retained.cursor_at(10_000).sample_index, Some(0));
        assert_eq!(retained.video_frame(0, 0), Some(at_start));
        assert!(retained.cursor_at(5_000).in_gap);
        assert!(!at_start.in_gap);
        assert_eq!(at_start.sample_index, Some(1));
        // Midpoint inside the 10s segment break must report in_gap even though input flags were true.
        let in_gap = mobile_project_ride_detail_cursor(unsorted, Vec::new(), 5_000);
        assert!(in_gap.in_gap);
        assert_eq!(in_gap.speed_mm_per_s, None);
    }

    #[test]
    fn weekly_series_personal_records_and_thumbnail_round_trip_through_ffi() {
        let now = 1_800_000_000_000_u64;
        let day_ms = 24 * 60 * 60 * 1_000_u64;
        let series = mobile_compute_weekly_ride_series(
            now,
            vec![MobileRideHistoryRollupInputDto {
                started_at_ms: now - 2 * day_ms,
                distance_mm: 7_500_000,
                duration_ms: 600_000,
                max_speed_mm_per_s: Some(13_500),
            }],
        );
        assert_eq!(series.len(), 8);
        assert_eq!(series[7].ride_count, 1);
        assert_eq!(series[7].total_distance_mm, 7_500_000);

        let records = mobile_compute_ride_personal_records(
            vec![
                MobileRideHistoryRecordCandidateDto {
                    ride_id: "r1".to_owned(),
                    vehicle_kind: Some(MobileVehicleKindDto::ElectricUnicycle),
                    distance_mm: 10_000_000,
                    max_speed_mm_per_s: Some(14_000),
                    elevation_gain_mm: Some(250_000),
                },
                MobileRideHistoryRecordCandidateDto {
                    ride_id: "r2".to_owned(),
                    vehicle_kind: Some(MobileVehicleKindDto::Eskate),
                    distance_mm: 20_000_000,
                    max_speed_mm_per_s: Some(19_000),
                    elevation_gain_mm: Some(400_000),
                },
            ],
            Some(MobileVehicleKindDto::ElectricUnicycle),
        );
        assert_eq!(records.longest_ride_id.as_deref(), Some("r1"));
        assert_eq!(records.fastest_speed_mm_per_s, Some(14_000));
        assert_eq!(records.most_climb_mm, Some(250_000));

        let tiers = mobile_classify_route_intensity_tiers(vec![None, Some(4_000), Some(18_000)]);
        assert_eq!(
            tiers,
            vec![
                MobileRideSpeedIntensityTierDto::Unknown,
                MobileRideSpeedIntensityTierDto::Cruise,
                MobileRideSpeedIntensityTierDto::Send,
            ]
        );

        let thumb = mobile_build_route_thumbnail_polyline(
            vec![
                MobileRouteThumbnailInputPointDto {
                    latitude_e7: 400_000_000,
                    longitude_e7: -1_050_000_000,
                    speed_mm_per_s: Some(5_000),
                    segment_id: 0,
                },
                MobileRouteThumbnailInputPointDto {
                    latitude_e7: 400_050_000,
                    longitude_e7: -1_049_950_000,
                    speed_mm_per_s: Some(15_000),
                    segment_id: 0,
                },
            ],
            16,
        );
        assert_eq!(thumb.len(), 2);
        assert!(!thumb[0].connected_to_previous);
        assert!(thumb[1].connected_to_previous);
    }

    #[test]
    fn detail_aggregates_round_trip_through_ffi() {
        let agg = mobile_compute_ride_detail_aggregates(vec![
            MobileRideDetailAggregateSampleDto {
                elapsed_ms: 0,
                speed_mm_per_s: Some(6_000),
                pwm_permille: Some(820),
                altitude_mm: Some(100_000),
                temperature_mc: Some(36_000),
                battery_percent: Some(92),
                pitch_millidegrees: Some(-2_100),
                accel_milli_g: Some(300),
                segment_id: 0,
            },
            MobileRideDetailAggregateSampleDto {
                elapsed_ms: 3_000,
                speed_mm_per_s: Some(14_000),
                pwm_permille: Some(850),
                altitude_mm: Some(102_500),
                temperature_mc: Some(41_000),
                battery_percent: Some(89),
                pitch_millidegrees: Some(1_500),
                accel_milli_g: Some(420),
                segment_id: 0,
            },
        ]);
        assert_eq!(agg.max_speed_mm_per_s, Some(14_000));
        assert_eq!(agg.average_speed_mm_per_s, Some(10_000));
        assert_eq!(agg.max_pwm_permille, Some(850));
        assert_eq!(agg.peak_pwm_held_ms, Some(3_000));
        assert_eq!(agg.elevation_gain_mm, Some(2_500));
        assert_eq!(agg.elevation_loss_mm, Some(0));
        assert_eq!(agg.battery_used_percent, Some(3));
        assert_eq!(agg.max_pitch_millidegrees, Some(2_100));
        assert_eq!(agg.max_accel_milli_g, Some(420));
        assert_eq!(
            agg.cruise_share_permille
                + agg.fast_share_permille
                + agg.send_share_permille
                + agg.unknown_share_permille,
            1_000
        );
    }

    fn history_filter_before(
        created_before_exclusive_milliseconds: Option<u64>,
    ) -> MobileRideHistoryFilterDto {
        MobileRideHistoryFilterDto {
            created_after_milliseconds: None,
            created_before_exclusive_milliseconds,
            vehicle_identity: None,
            search_text: None,
            include_short_rides: true,
        }
    }

    #[test]
    fn history_selection_owns_stale_rejection_hex_parsing_and_week_window_filtering() {
        let _guard = crate::tests::RIDE_DATABASE_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let db_path = std::env::temp_dir().join(format!(
            "cutout-ffi-selection-coordinator-{}.sqlite",
            Uuid::new_v4()
        ));
        let db = crate::open_ride_database(db_path.to_string_lossy().into_owned()).unwrap();

        let core = crate::MobileRideMapCore::with_database(Arc::clone(&db));
        let _ = core.restore(0).unwrap();
        let first_ride_uuid = core.start_gps_only(1_000).unwrap().ride_id;
        let base_wall = 1_750_000_000_000_u64;
        for step in 0_u32..4 {
            let offset_ms = u64::from(step) * 1_000;
            let _ = core
                .ingest_location(
                    1_000 + offset_ms,
                    base_wall + offset_ms,
                    40.0 + f64::from(step) * 0.00014,
                    -105.0,
                    5.0,
                )
                .unwrap();
        }
        for _ in 0..20 {
            if core.poll_location_writes().is_empty() {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }
        let _ = core.stop(10_000).unwrap();
        let _ = core.save().unwrap();

        let second_ride_uuid = core.start_gps_only(20_000).unwrap().ride_id;
        let _ = core.stop(25_000).unwrap();
        let _ = core.save().unwrap();

        let snapshot = db
            .ride_history_snapshot(None, 1, 1_750_000_030_000, history_filter_before(None))
            .unwrap();
        assert_eq!(snapshot.page.rides.len(), 1);
        assert!(snapshot.page.next_cursor.is_some());
        assert_eq!(snapshot.vehicles.len(), 0);
        assert_eq!(snapshot.all_time.ride_count, 2);
        assert_eq!(snapshot.analytics.weekly_buckets.len(), 8);

        let mut ticket =
            MobileRideHistoryOwner::new().begin_reload(1_750_000_030_000, None, false, 0);
        ticket.filter = history_filter_before(None);
        ticket.limit = 1;
        let first_page_id = &snapshot.page.rides[0].id;
        let other_id = if first_page_id == &parse_mobile_ride_id_to_dto(&first_ride_uuid) {
            second_ride_uuid.clone()
        } else {
            first_ride_uuid.clone()
        };
        ticket.selection_to_preserve = Some(other_id.replace('-', ""));
        let retained = db.reload_ride_history(ticket.clone()).unwrap();
        assert_eq!(retained.page.rides.len(), 2);
        assert_eq!(retained.page.next_cursor, snapshot.page.next_cursor);
        ticket.preview_to_preserve = ticket.selection_to_preserve.take();
        assert_eq!(
            db.reload_ride_history(ticket.clone())
                .unwrap()
                .page
                .rides
                .len(),
            2
        );
        ticket.preview_to_preserve = None;
        ticket.retain_count = 2;
        let restored = db.reload_ride_history(ticket.clone()).unwrap();
        assert_eq!(restored.page.rides.len(), 2);
        assert!(restored.page.next_cursor.is_none());
        ticket.filter = history_filter_before(Some(0));
        ticket.selection_to_preserve = Some(other_id.clone());
        assert_eq!(
            db.reload_ride_history(ticket.clone()).unwrap().page.rides,
            [] as [MobileRideRecordDto; 0]
        );
        ticket.requested_ride_id = Some(other_id);
        assert_eq!(db.reload_ride_history(ticket).unwrap().page.rides.len(), 1);
        assert_history_selection_owner(&db, snapshot, first_ride_uuid, second_ride_uuid);
        db.shutdown().unwrap();
        let _ = std::fs::remove_file(db_path);
    }

    fn assert_history_selection_owner(
        db: &Arc<RideDatabaseHandle>,
        snapshot: MobileRideHistorySnapshotDto,
        first_ride_uuid: String,
        second_ride_uuid: String,
    ) {
        let selection = Arc::clone(db).create_history_selection();
        let compact_hex = first_ride_uuid.replace('-', "");
        let first_token = selection.begin_selection_by_id_string(compact_hex).unwrap();
        assert!(selection.is_token_current(first_token));

        // Superseding with second ride invalidates first token in Rust before load returns.
        let second_token = selection
            .begin_selection_by_id_string(second_ride_uuid)
            .unwrap();
        assert!(!selection.is_token_current(first_token));
        assert!(selection.is_token_current(second_token));
        assert!(
            selection
                .load_selected_detail(first_token, 512, 100)
                .unwrap()
                .is_none()
        );

        let reselected_token = selection
            .begin_selection_by_id_string(first_ride_uuid)
            .unwrap();
        let bundle = selection
            .load_selected_detail(reselected_token, 512, 100)
            .unwrap()
            .expect("active token must return assembled ride detail bundle");
        assert_ne!(bundle.route.speed_colored_segments, Vec::new());
        assert!(
            bundle
                .projected_timeline
                .aggregates
                .max_speed_mm_per_s
                .is_some()
        );

        let _ = selection.clear_selection();
        assert!(!selection.is_token_current(reselected_token));
        assert!(
            selection
                .load_selected_detail(reselected_token, 512, 100)
                .unwrap()
                .is_none()
        );

        let all_rides = db
            .list_rides_filtered(None, history_filter_before(None), 10)
            .unwrap();
        assert_eq!(all_rides.rides.len(), 2);
        let earliest_ms = all_rides
            .rides
            .iter()
            .map(|r| r.created_at_milliseconds)
            .min()
            .unwrap();
        let before_earliest = db
            .list_rides_filtered(None, history_filter_before(Some(earliest_ms)), 10)
            .unwrap();
        assert_eq!(before_earliest.rides, Vec::new());

        let next_page = db
            .ride_history_snapshot(
                snapshot.page.next_cursor,
                10,
                1_750_000_030_000,
                history_filter_before(None),
            )
            .unwrap();
        assert_eq!(next_page.page.rides.len(), 1);
        assert!(next_page.page.next_cursor.is_none());
    }

    #[test]
    fn detail_bundle_and_project_ride_measurements_reopen_safely_with_gps_only_fallback() {
        use cutout_application::ride_recording::{
            RideVerifiedMeasurementInput, VerifiedRideVehicle,
        };
        use cutout_core::{BatteryCurrent, Measured, RideOperatingState, Voltage};

        let _guard = crate::tests::RIDE_DATABASE_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let db_path = std::env::temp_dir().join(format!(
            "cutout-ffi-measurements-{}-{}.sqlite3",
            std::process::id(),
            Uuid::new_v4()
        ));
        let _ = std::fs::remove_file(&db_path);
        let db = crate::open_ride_database(db_path.to_string_lossy().into_owned()).unwrap();
        let core = crate::MobileRideMapCore::with_database(Arc::clone(&db));
        let _ = core.restore(0).unwrap();
        let base_wall = 1_800_000_000_000_u64;

        // 1. Old/GPS-only ride has zero electrical measurements.
        let gps_only_ride = core.start_gps_only(1_000).unwrap().ride_id;
        core.stop(2_000).unwrap();
        core.save().unwrap();

        // 2. Verified connected ride records electrical + speed measurements alongside GPS gaps.
        let session = crate::CutoutSessionStateHandle::new();
        let initial = session.begin_connection_attempt("wheel-measured".into(), 10_000);
        let token = initial.token.unwrap();
        session.connection_link_established(token.clone());
        {
            let mut inner = session.lock_inner();
            assert!(inner.finish_detection(&token.clone().into(), true));
        }
        core.ensure_recording_for_vehicle_with_connection_generation(
            "wheel-measured",
            10_000,
            Some(token.generation),
            Some(crate::MobileRideMapAutomaticRecordingPolicyDto::StartAndResume),
        )
        .unwrap();

        // 50V * 2A = 100W over 1s (5 steps @ 250ms) => 27,777 uWh used, 550 permille duty, wheel-spin outlier.
        let state = core.inner.lock().unwrap();
        for step in 0..=4_u64 {
            let at_ms = 10_000 + step * 250;
            let recorded = state
                .recording
                .record_verified_measurement(RideVerifiedMeasurementInput {
                    verified_vehicle: VerifiedRideVehicle {
                        platform_identifier: "wheel-measured".into(),
                        connection_generation: token.generation,
                    },
                    pack_identity: Some("pack-a".into()),
                    monotonic_ms: at_ms,
                    wall_clock_ms: base_wall + at_ms,
                    voltage: Some(Measured::reported(Voltage::from_millivolts(50_000))),
                    battery_current: Some(Measured::reported(BatteryCurrent::current_out(2_000))),
                    operating_state: RideOperatingState::Riding,
                    charger_connected: Some(false),
                    phase_current_ma: Some(-3_000),
                    pwm_permille: Some(550),
                    wheel_speed_mm_per_s: Some(if step == 3 { 18_000 } else { 4_000 }),
                    battery_percent: Some(82),
                })
                .unwrap();
            assert!(recorded);
        }
        drop(state);

        // Stopping goes through the same persistence FIFO after the queued measurements.
        let stopped = core.stop(12_000).unwrap();
        let ride_uuid = stopped.ride_id;
        core.save().unwrap();
        drop(core);
        db.shutdown().unwrap();

        let reopened = crate::open_ride_database(db_path.to_string_lossy().into_owned()).unwrap();
        let gps_only_dto = parse_mobile_ride_id_to_dto(&gps_only_ride);
        let gps_only_measurements = reopened
            .project_ride_measurements(gps_only_dto.clone())
            .unwrap();
        assert_eq!(gps_only_measurements, MobileRideMeasurementsDto::default());

        let measured_dto = parse_mobile_ride_id_to_dto(&ride_uuid);
        let direct = reopened.project_ride_measurements(measured_dto).unwrap();
        assert_eq!(direct.energy.as_ref().unwrap().used_uwh, 27_777);
        assert_eq!(
            direct.instantaneous_pwm_permille.as_ref().unwrap().value,
            550
        );
        assert_eq!(
            direct.sustained_duty.as_ref().unwrap().average_pwm_permille,
            550
        );
        assert_eq!(direct.raw_speed_mm_per_s.as_ref().unwrap().value, 18_000);

        let selection = Arc::clone(&reopened).create_history_selection();
        let token = selection.begin_selection_by_id_string(ride_uuid).unwrap();
        let bundle = selection
            .load_selected_detail(token, 512, 2)
            .unwrap()
            .expect("detail bundle loads");
        assert_eq!(bundle.measurements, direct);

        reopened.shutdown().unwrap();
        let _ = std::fs::remove_file(db_path);
    }

    fn parse_mobile_ride_id_to_dto(value: &str) -> MobileRideIdDto {
        let parsed = Uuid::parse_str(value).unwrap();
        MobileRideIdDto {
            bytes: parsed.as_bytes().to_vec(),
        }
    }
}
