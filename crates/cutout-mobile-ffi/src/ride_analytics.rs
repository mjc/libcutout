//! `UniFFI` bindings for ride history period rollups and gap-preserving ride detail cursor
//! projections.

use cutout_core::{
    RideDetailCursorState, RideDetailListeningEventInput, RideDetailSampleInput,
    RideDetailTimelinePoint, RideDetailTimelineTrack, RideHistoryPeriod, RideHistoryPeriodRollup,
    RideHistoryRollupItem, build_ride_detail_timeline, compute_ride_history_rollup,
    project_ride_detail_cursor,
};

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

#[uniffi::export]
impl RideDatabaseHandle {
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

    /// Reads the ride header and stored route points for `ride_id` inside one atomic `SQLite`
    /// read transaction and builds a bounded, gap-preserving ride detail timeline with its
    /// canonical wall-clock origin.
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
    let mut core_timeline = RideDetailTimelineTrack::from(timeline);
    let core_events: Vec<RideDetailListeningEventInput> =
        listening_events.into_iter().map(Into::into).collect();
    let is_sorted = core_timeline
        .points
        .windows(2)
        .all(|pair| pair[1].elapsed_ms >= pair[0].elapsed_ms);
    if is_sorted {
        return project_ride_detail_cursor(&core_timeline, &core_events, cursor_elapsed_ms).into();
    }

    let gap_limit = if core_timeline.gap_threshold_ms > 0 {
        core_timeline.gap_threshold_ms
    } else {
        cutout_core::RIDE_DETAIL_GAP_THRESHOLD_MS
    };
    let mut indexed: Vec<(usize, RideDetailTimelinePoint)> =
        core_timeline.points.into_iter().enumerate().collect();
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
    let mut cursor = project_ride_detail_cursor(&core_timeline, &core_events, cursor_elapsed_ms);
    cursor.sample_index = cursor
        .sample_index
        .and_then(|sorted_idx| original_indices.get(sorted_idx as usize).copied())
        .and_then(|orig_idx| u32::try_from(orig_idx).ok());
    cursor.into()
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
    fn database_handle_rollup_and_timeline_projection_round_trip() {
        let _guard = crate::tests::RIDE_DATABASE_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let db_path = std::env::temp_dir().join(format!(
            "cutout-ffi-analytics-{}.sqlite",
            uuid::Uuid::new_v4()
        ));
        let handle = crate::open_ride_database(db_path.to_string_lossy().into_owned()).unwrap();

        let rollup = handle
            .ride_history_rollup(
                MobileRideHistoryPeriodDto::Last7Days,
                1_800_000_000_000,
                MobileRideHistoryFilterDto {
                    created_after_milliseconds: None,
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
                    bytes: uuid::Uuid::new_v4().as_bytes().to_vec(),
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
        let at_start = mobile_project_ride_detail_cursor(unsorted.clone(), Vec::new(), 0);
        assert!(!at_start.in_gap);
        assert_eq!(at_start.sample_index, Some(1));
        // Midpoint inside the 10s segment break must report in_gap even though input flags were true.
        let in_gap = mobile_project_ride_detail_cursor(unsorted, Vec::new(), 5_000);
        assert!(in_gap.in_gap);
        assert_eq!(in_gap.speed_mm_per_s, None);
    }
}
