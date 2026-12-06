//! UniFFI bindings for ride history period rollups and gap-preserving ride detail cursor
//! projections.

use cutout_core::{
    RideDetailCursorState, RideDetailListeningEventInput, RideDetailSampleInput,
    RideDetailTimelinePoint, RideDetailTimelineTrack, RideHistoryPeriod, RideHistoryPeriodRollup,
    RideHistoryRollupItem, build_bounded_ride_detail_timeline, build_ride_detail_timeline,
    compute_ride_history_rollup, project_ride_detail_cursor,
};
use libcutout_persistence as persistence;

use crate::{
    MobileRideDatabaseError, MobileRideHistoryFilterDto, MobileRideIdDto, RideDatabaseHandle,
    map_ride_database_error, mobile_history_query, parse_mobile_ride_id,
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
    /// `period` overrides `filter.created_after_milliseconds` (setting a 7-day or 30-day cutoff
    /// relative to `now_wall_clock_ms`, or clearing it for `AllTime`).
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
            let page = match self.inner.route_points(parsed_id, cursor, limit) {
                Ok(page) => page,
                Err(persistence::StorageError::NotFound) => {
                    return Ok(MobileProjectedRideDetailTimelineDto {
                        timeline: build_bounded_ride_detail_timeline(&[], max_points).into(),
                        origin_wall_clock_ms: 0,
                    });
                }
                Err(error) => return Err(map_ride_database_error(error)),
            };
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
        let mut last_elapsed_ms: Option<u64> = None;

        for point in &raw_points {
            let loc = point.sample();
            let lat = loc.coordinate().latitude_degrees();
            let lon = loc.coordinate().longitude_degrees();
            let segment_id = u32::try_from(point.segment_id()).unwrap_or(u32::MAX);
            let raw_elapsed_ms = if let Some(origin_mono) = mono_origin {
                loc.monotonic_milliseconds()
                    .as_u64()
                    .saturating_sub(origin_mono)
            } else {
                loc.wall_clock_unix_milliseconds()
                    .as_u64()
                    .saturating_sub(wall_origin)
            };
            // Keep elapsed timestamps monotonic when wall-clock fallback experiences a backward
            // NTP step so route ordering is preserved and non-advancing steps emit no speed.
            let elapsed_ms =
                last_elapsed_ms.map_or(raw_elapsed_ms, |prev| raw_elapsed_ms.max(prev));
            last_elapsed_ms = Some(elapsed_ms);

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
}
