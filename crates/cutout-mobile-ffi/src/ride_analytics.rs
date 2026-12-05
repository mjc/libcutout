//! `UniFFI` bindings for ride history period rollups, weekly series, personal records,
//! route thumbnails, and gap-preserving ride detail timeline and aggregate projections.

use cutout_core::{
    RideDetailAggregateSample, RideDetailCursorState, RideDetailListeningEventInput,
    RideDetailSampleInput, RideDetailTelemetryAggregates, RideDetailTimelinePoint,
    RideDetailTimelineTrack, RideHistoryPeriod, RideHistoryPeriodRollup,
    RideHistoryPersonalRecords, RideHistoryRecordCandidate, RideHistoryRollupItem,
    RideHistoryWeeklyBucket, RideSpeedIntensityTier, RouteThumbnailInputPoint, RouteThumbnailPoint,
    VehicleKind, build_bounded_ride_detail_timeline, build_ride_detail_timeline,
    build_route_thumbnail_polyline, classify_route_intensity_tiers, compute_ride_detail_aggregates,
    compute_ride_history_rollup, compute_ride_personal_records, compute_weekly_ride_series,
    project_ride_detail_cursor,
};
use libcutout_persistence as persistence;

use crate::{
    MobileRideDatabaseError, MobileRideHistoryFilterDto, MobileRideIdDto, MobileVehicleKindDto,
    RideDatabaseHandle, map_ride_database_error, mobile_history_query, parse_mobile_ride_id,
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
    /// Total elapsed span covered by the last point, or `0` when empty.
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

/// Projected gap-preserving ride detail timeline paired with its canonical wall-clock origin.
#[derive(Clone, Debug, Default, Eq, PartialEq, uniffi::Record)]
pub struct MobileProjectedRideDetailTimelineDto {
    /// Bounded, gap-preserving timeline spanning the full stored ride.
    pub timeline: MobileRideDetailTimelineDto,
    /// Canonical Unix epoch millisecond origin matching `elapsed_ms == 0` on `timeline`.
    pub origin_wall_clock_ms: u64,
}

const HISTORY_ROLLUP_PAGE_SIZE: u32 = 500;
const ROUTE_TIMELINE_PAGE_SIZE: u32 = 500;
const DEFAULT_TIMELINE_MAX_POINTS: u32 = 600;
const EARTH_RADIUS_METRES: f64 = 6_371_000.0;
const SEVEN_DAYS_MS: u64 = 7 * 24 * 60 * 60 * 1_000;
const THIRTY_DAYS_MS: u64 = 30 * 24 * 60 * 60 * 1_000;

fn haversine_millimetres(lat1_deg: f64, lon1_deg: f64, lat2_deg: f64, lon2_deg: f64) -> f64 {
    let d_lat = (lat2_deg - lat1_deg).to_radians();
    let d_lon = (lon2_deg - lon1_deg).to_radians();
    let lat1 = lat1_deg.to_radians();
    let lat2 = lat2_deg.to_radians();
    let a = (d_lat * 0.5).sin().powi(2) + lat1.cos() * lat2.cos() * (d_lon * 0.5).sin().powi(2);
    let c = 2.0 * a.sqrt().clamp(0.0, 1.0).asin();
    EARTH_RADIUS_METRES * c * 1_000.0
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "WGS84 degrees scaled by 1e7 always fit in i32"
)]
fn degrees_to_e7(degrees: f64) -> i32 {
    (degrees * 10_000_000.0).round() as i32
}

#[uniffi::export]
impl RideDatabaseHandle {
    /// Computes an exact ride history rollup across all matching stored rides in SQLite,
    /// independent of UI list pagination or page caps.
    ///
    /// # Errors
    ///
    /// Returns a typed database error when the query or SQLite read fails.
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
        let mut scoped_filter = filter;
        scoped_filter.created_after_milliseconds = match period {
            MobileRideHistoryPeriodDto::Last7Days => {
                Some(now_wall_clock_ms.saturating_sub(SEVEN_DAYS_MS))
            }
            MobileRideHistoryPeriodDto::Last30Days => {
                Some(now_wall_clock_ms.saturating_sub(THIRTY_DAYS_MS))
            }
            MobileRideHistoryPeriodDto::AllTime => None,
        };

        let query = mobile_history_query(&scoped_filter);
        let limit = persistence::QueryLimit::new(HISTORY_ROLLUP_PAGE_SIZE)
            .map_err(map_ride_database_error)?;
        let mut cursor: Option<persistence::RideCursor> = None;
        let mut items = Vec::new();

        loop {
            let page = self
                .inner
                .list_rides_filtered(cursor, limit, query.clone())
                .map_err(map_ride_database_error)?;
            for ride in page.rides() {
                let summary = ride.summary();
                items.push(RideHistoryRollupItem {
                    started_at_ms: ride.created_at_milliseconds(),
                    distance_mm: summary.distance_millimetres(),
                    duration_ms: ride.duration_milliseconds(),
                    // RideRecord stores average speed, not peak speed; leave peak unavailable
                    // rather than mislabeling per-ride averages as Peak speed.
                    max_speed_mm_per_s: None,
                });
            }
            cursor = page.next_cursor();
            if cursor.is_none() {
                break;
            }
        }

        Ok(compute_ride_history_rollup(period.into(), now_wall_clock_ms, &items).into())
    }

    /// Streams all stored route points for `ride_id` and builds a bounded, gap-preserving
    /// ride detail timeline spanning the entire ride with its canonical wall-clock origin.
    ///
    /// # Errors
    ///
    /// Returns a typed database error when the ride identifier or SQLite read fails.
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
        let ride = self
            .inner
            .find_ride(parsed_id)
            .map_err(map_ride_database_error)?;
        let Some(ride) = ride else {
            return Ok(MobileProjectedRideDetailTimelineDto {
                timeline: build_bounded_ride_detail_timeline(&[], max_points).into(),
                origin_wall_clock_ms: 0,
            });
        };

        let limit = persistence::QueryLimit::new(ROUTE_TIMELINE_PAGE_SIZE)
            .map_err(map_ride_database_error)?;
        let mut cursor: Option<persistence::RoutePointCursor> = None;
        let mut raw_points = Vec::new();

        loop {
            let page = self
                .inner
                .route_points(parsed_id, cursor, limit)
                .map_err(map_ride_database_error)?;
            raw_points.extend_from_slice(page.points());
            cursor = page.next_cursor();
            if cursor.is_none() {
                break;
            }
        }

        if raw_points.is_empty() {
            return Ok(MobileProjectedRideDetailTimelineDto {
                timeline: build_bounded_ride_detail_timeline(&[], max_points).into(),
                origin_wall_clock_ms: ride.created_at_milliseconds(),
            });
        }

        let first = raw_points[0].sample();
        let first_mono = first.monotonic_milliseconds().as_u64();
        let first_wall = first.wall_clock_unix_milliseconds().as_u64();

        // Pick one canonical clock and origin shared by both route points and listening events.
        // Require every point to carry a positive, non-decreasing monotonic timestamp before
        // using the monotonic clock; otherwise fall back to wall-clock so post-reboot segments
        // never collapse to elapsed_ms == 0.
        let use_monotonic = raw_points
            .iter()
            .all(|point| point.sample().monotonic_milliseconds().as_u64() > 0)
            && raw_points.windows(2).all(|pair| {
                pair[1].sample().monotonic_milliseconds().as_u64()
                    >= pair[0].sample().monotonic_milliseconds().as_u64()
            });

        let (mono_origin, wall_origin) = if use_monotonic {
            if let Some(created_mono) = ride.monotonic_created_at_milliseconds()
                && created_mono <= first_mono
            {
                let origin_wall = if ride.created_at_milliseconds() > 0 {
                    ride.created_at_milliseconds()
                } else {
                    first_wall.saturating_sub(first_mono.saturating_sub(created_mono))
                };
                (Some(created_mono), origin_wall)
            } else {
                let origin_wall = if first_wall > 0 {
                    first_wall
                } else {
                    ride.created_at_milliseconds()
                };
                (Some(first_mono), origin_wall)
            }
        } else {
            let created_wall = ride.created_at_milliseconds();
            let origin_wall = if created_wall > 0 && created_wall <= first_wall {
                created_wall
            } else if first_wall > 0 {
                first_wall
            } else {
                created_wall
            };
            (None, origin_wall)
        };

        let mut samples = Vec::with_capacity(raw_points.len());
        let mut previous: Option<(u64, f64, f64, u32)> = None;

        for point in &raw_points {
            let loc = point.sample();
            let lat = loc.coordinate().latitude_degrees();
            let lon = loc.coordinate().longitude_degrees();
            let segment_id = u32::try_from(point.segment_id()).unwrap_or(u32::MAX);
            let elapsed_ms = if let Some(origin_mono) = mono_origin {
                loc.monotonic_milliseconds()
                    .as_u64()
                    .saturating_sub(origin_mono)
            } else {
                loc.wall_clock_unix_milliseconds()
                    .as_u64()
                    .saturating_sub(wall_origin)
            };

            let speed_mm_per_s =
                previous.and_then(|(prev_elapsed, prev_lat, prev_lon, prev_seg)| {
                    let dt_ms = elapsed_ms.saturating_sub(prev_elapsed);
                    if prev_seg != segment_id
                        || dt_ms == 0
                        || dt_ms > cutout_core::RIDE_DETAIL_GAP_THRESHOLD_MS
                    {
                        return None;
                    }
                    let dist_mm = haversine_millimetres(prev_lat, prev_lon, lat, lon);
                    #[allow(
                        clippy::cast_precision_loss,
                        clippy::cast_possible_truncation,
                        reason = "Segment speed in mm/s over <=5s intervals fits comfortably in i32"
                    )]
                    let mm_per_s = ((dist_mm * 1_000.0) / (dt_ms as f64)).round();
                    if mm_per_s.is_finite() && mm_per_s >= 0.0 && mm_per_s <= f64::from(i32::MAX) {
                        #[allow(clippy::cast_possible_truncation)]
                        Some(mm_per_s as i32)
                    } else {
                        None
                    }
                });

            samples.push(RideDetailSampleInput {
                elapsed_ms,
                latitude_e7: degrees_to_e7(lat),
                longitude_e7: degrees_to_e7(lon),
                speed_mm_per_s,
                headroom_permille: None,
                battery_percent: None,
                segment_id,
            });
            previous = Some((elapsed_ms, lat, lon, segment_id));
        }

        let budget = if max_points == 0 {
            DEFAULT_TIMELINE_MAX_POINTS
        } else {
            max_points
        };
        let timeline = build_bounded_ride_detail_timeline(&samples, budget);
        Ok(MobileProjectedRideDetailTimelineDto {
            timeline: timeline.into(),
            origin_wall_clock_ms: wall_origin,
        })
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
    let core_timeline = RideDetailTimelineTrack::from(timeline);
    let core_events: Vec<RideDetailListeningEventInput> =
        listening_events.into_iter().map(Into::into).collect();
    project_ride_detail_cursor(&core_timeline, &core_events, cursor_elapsed_ms).into()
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

        let in_gap = mobile_project_ride_detail_cursor(timeline.clone(), events.clone(), 9_000);
        assert!(in_gap.in_gap);
        assert_eq!(in_gap.speed_mm_per_s, None);
        assert_eq!(in_gap.latitude_e7, Some(400_009_000));
        assert_eq!(in_gap.active_listening_event_index, Some(1));

        let on_sample = mobile_project_ride_detail_cursor(timeline, events, 1_500);
        assert!(!on_sample.in_gap);
        assert_eq!(on_sample.sample_index, Some(1));
        assert_eq!(on_sample.speed_mm_per_s, Some(7_000));
        assert_eq!(on_sample.active_listening_event_index, Some(0));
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
}
