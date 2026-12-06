//! Ride history period rollups and gap-preserving ride detail timeline projections.

/// Silent gap threshold in milliseconds that breaks continuity on the ride detail timeline.
pub const RIDE_DETAIL_GAP_THRESHOLD_MS: u64 = 5_000;

const SEVEN_DAYS_MS: u64 = 7 * 24 * 60 * 60 * 1_000;
const THIRTY_DAYS_MS: u64 = 30 * 24 * 60 * 60 * 1_000;

/// Time window used to aggregate ride history metrics.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum RideHistoryPeriod {
    /// Rides started within the trailing 7 days relative to `now_wall_clock_ms`.
    Last7Days,
    /// Rides started within the trailing 30 days relative to `now_wall_clock_ms`.
    Last30Days,
    /// Every ride regardless of start timestamp.
    #[default]
    AllTime,
}

/// Compact per-ride metrics supplied to [`compute_ride_history_rollup`].
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RideHistoryRollupItem {
    /// Ride start timestamp in Unix epoch milliseconds.
    pub started_at_ms: u64,
    /// Recorded ride distance in millimetres.
    pub distance_mm: u64,
    /// Recorded active ride duration in milliseconds.
    pub duration_ms: u64,
    /// Peak speed observed during the ride in millimetres per second, if known.
    pub max_speed_mm_per_s: Option<i32>,
}

/// Aggregated ride history metrics for one [`RideHistoryPeriod`].
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RideHistoryPeriodRollup {
    /// Number of rides included in the selected window.
    pub ride_count: u32,
    /// Total recorded distance across included rides in millimetres.
    pub total_distance_mm: u64,
    /// Total recorded duration across included rides in milliseconds.
    pub total_duration_ms: u64,
    /// Longest single-ride distance in millimetres, or `None` when no rides match.
    pub longest_ride_mm: Option<u64>,
    /// Highest peak speed magnitude across matching rides, or `None` when unavailable.
    pub peak_speed_mm_per_s: Option<i32>,
    /// Distance-weighted average speed in millimetres per second when `total_duration_ms > 0`.
    pub average_speed_mm_per_s: Option<i32>,
}

/// Computes aggregated ride metrics for `period` relative to `now_wall_clock_ms`.
#[must_use]
pub fn compute_ride_history_rollup(
    period: RideHistoryPeriod,
    now_wall_clock_ms: u64,
    items: &[RideHistoryRollupItem],
) -> RideHistoryPeriodRollup {
    let cutoff_ms = match period {
        RideHistoryPeriod::Last7Days => Some(now_wall_clock_ms.saturating_sub(SEVEN_DAYS_MS)),
        RideHistoryPeriod::Last30Days => Some(now_wall_clock_ms.saturating_sub(THIRTY_DAYS_MS)),
        RideHistoryPeriod::AllTime => None,
    };

    let mut ride_count: u32 = 0;
    let mut total_distance_mm: u64 = 0;
    let mut total_duration_ms: u64 = 0;
    let mut longest_ride_mm: Option<u64> = None;
    let mut peak_speed_mm_per_s: Option<i32> = None;

    for item in items {
        if let Some(cutoff) = cutoff_ms
            && item.started_at_ms < cutoff
        {
            continue;
        }
        ride_count = ride_count.saturating_add(1);
        total_distance_mm = total_distance_mm.saturating_add(item.distance_mm);
        total_duration_ms = total_duration_ms.saturating_add(item.duration_ms);
        longest_ride_mm =
            Some(longest_ride_mm.map_or(item.distance_mm, |current| current.max(item.distance_mm)));
        if let Some(speed) = item.max_speed_mm_per_s {
            let abs_speed = speed.saturating_abs();
            peak_speed_mm_per_s =
                Some(peak_speed_mm_per_s.map_or(abs_speed, |current| current.max(abs_speed)));
        }
    }

    let average_speed_mm_per_s = if total_duration_ms > 0 {
        let weighted =
            u128::from(total_distance_mm).saturating_mul(1_000) / u128::from(total_duration_ms);
        Some(i32::try_from(weighted).unwrap_or(i32::MAX))
    } else {
        None
    };

    RideHistoryPeriodRollup {
        ride_count,
        total_distance_mm,
        total_duration_ms,
        longest_ride_mm,
        peak_speed_mm_per_s,
        average_speed_mm_per_s,
    }
}

/// Ordered route/telemetry sample used to build a ride detail timeline.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RideDetailSampleInput {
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

/// Listening transition aligned to the ride timeline clock.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RideDetailListeningEventInput {
    /// Elapsed ride timestamp when the track became active, in milliseconds.
    pub elapsed_ms: u64,
    /// Track title.
    pub track_title: String,
    /// Track artist.
    pub artist: String,
}

/// One projected point in a gap-preserving ride detail timeline.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RideDetailTimelinePoint {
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
    /// `false` for the first point, after a segment change, or after a gap above
    /// [`RIDE_DETAIL_GAP_THRESHOLD_MS`].
    pub connected_to_previous: bool,
}

/// Ordered, gap-annotated ride detail timeline ready for synced chart and map scrubbing.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RideDetailTimelineTrack {
    /// Ordered timeline points with explicit gap breaks.
    pub points: Vec<RideDetailTimelinePoint>,
    /// Total elapsed span of the full ride, or `0` when empty. Bounded tracks keep this value.
    pub total_duration_ms: u64,
    /// Number of interior continuity breaks caused by pauses, segment changes, or dropouts.
    pub gap_count: u32,
    /// Gap threshold in milliseconds applied when computing continuity.
    pub gap_threshold_ms: u64,
}

/// Synced cursor state projected from one scrubbed timestamp on a [`RideDetailTimelineTrack`].
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RideDetailCursorState {
    /// Requested scrub timestamp in milliseconds.
    pub cursor_elapsed_ms: u64,
    /// `true` when the cursor lies inside a pause/dropout gap or outside gap tolerance.
    pub in_gap: bool,
    /// Index of the matched point in [`RideDetailTimelineTrack::points`] when `!in_gap`.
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
    /// Index into the caller's listening event slice for the track active at `cursor_elapsed_ms`.
    pub active_listening_event_index: Option<u32>,
}

/// Builds a gap-preserving [`RideDetailTimelineTrack`] from route and telemetry samples.
///
/// Samples are sorted stably by `elapsed_ms`. Continuity (`connected_to_previous`) is broken
/// whenever `segment_id` changes or the elapsed interval exceeds [`RIDE_DETAIL_GAP_THRESHOLD_MS`].
#[must_use]
pub fn build_ride_detail_timeline(samples: &[RideDetailSampleInput]) -> RideDetailTimelineTrack {
    let mut ordered = samples.to_vec();
    ordered.sort_by_key(|sample| sample.elapsed_ms);

    let mut points = Vec::with_capacity(ordered.len());
    let mut previous: Option<&RideDetailSampleInput> = None;
    let mut gap_count: u32 = 0;

    for sample in &ordered {
        let connected_to_previous = match previous {
            None => false,
            Some(prev) => {
                let connected = sample.segment_id == prev.segment_id
                    && sample.elapsed_ms.saturating_sub(prev.elapsed_ms)
                        <= RIDE_DETAIL_GAP_THRESHOLD_MS;
                if !connected {
                    gap_count = gap_count.saturating_add(1);
                }
                connected
            }
        };
        points.push(RideDetailTimelinePoint {
            elapsed_ms: sample.elapsed_ms,
            latitude_e7: sample.latitude_e7,
            longitude_e7: sample.longitude_e7,
            speed_mm_per_s: sample.speed_mm_per_s,
            headroom_permille: sample.headroom_permille.map(|value| value.min(1_000)),
            battery_percent: sample.battery_percent.map(|value| value.min(100)),
            segment_id: sample.segment_id,
            connected_to_previous,
        });
        previous = Some(sample);
    }

    let total_duration_ms = points.last().map_or(0, |point| point.elapsed_ms);

    RideDetailTimelineTrack {
        points,
        total_duration_ms,
        gap_count,
        gap_threshold_ms: RIDE_DETAIL_GAP_THRESHOLD_MS,
    }
}

/// Builds a gap-preserving [`RideDetailTimelineTrack`] bounded to at most `max_points` samples.
///
/// Always retains the first and last samples of the full ride plus both endpoints of every
/// segment or dropout break, preserving full `total_duration_ms` and exact `gap_count` while
/// stride-sampling dense interior runs so long rides never truncate mid-route.
#[must_use]
pub fn build_bounded_ride_detail_timeline(
    samples: &[RideDetailSampleInput],
    max_points: u32,
) -> RideDetailTimelineTrack {
    let full = build_ride_detail_timeline(samples);
    let budget = usize::try_from(max_points).unwrap_or(usize::MAX);
    if budget == 0 {
        return RideDetailTimelineTrack {
            total_duration_ms: full.total_duration_ms,
            gap_threshold_ms: full.gap_threshold_ms,
            gap_count: full.gap_count,
            points: Vec::new(),
        };
    }
    let total = full.points.len();
    if total <= budget {
        return full;
    }
    if budget == 1 {
        return RideDetailTimelineTrack {
            total_duration_ms: full.total_duration_ms,
            gap_threshold_ms: full.gap_threshold_ms,
            gap_count: full.gap_count,
            points: vec![full.points[0]],
        };
    }

    // Identify connected runs [start..=end] delimited by `!connected_to_previous`.
    let mut runs: Vec<(usize, usize)> = Vec::new();
    let mut run_start = 0_usize;
    for (idx, point) in full.points.iter().enumerate().skip(1) {
        if !point.connected_to_previous {
            runs.push((run_start, idx - 1));
            run_start = idx;
        }
    }
    runs.push((run_start, total - 1));

    // Mandatory indices: start and end of every connected run (covers first/last + all gap edges).
    let mut mandatory: Vec<usize> = Vec::with_capacity(runs.len().saturating_mul(2));
    for &(start, end) in &runs {
        if mandatory.last().copied() != Some(start) {
            mandatory.push(start);
        }
        if end != start {
            mandatory.push(end);
        }
    }

    let mut keep = vec![false; total];

    if mandatory.len() > budget {
        // Hard-cap output to `budget` even on heavily fragmented routes while always retaining
        // the ride's exact first and last points.
        let last_mandatory = mandatory.len() - 1;
        for slot in 0..budget {
            let pick_pos = if slot == 0 {
                0
            } else if slot + 1 == budget {
                last_mandatory
            } else {
                #[allow(
                    clippy::cast_possible_truncation,
                    reason = "result is bounded by last_mandatory < mandatory.len() <= usize::MAX"
                )]
                {
                    ((slot as u128 * last_mandatory as u128) / (budget - 1) as u128) as usize
                }
            };
            let idx = mandatory[pick_pos];
            keep[idx] = true;
        }
    } else {
        let mut kept_count = 0_usize;
        for idx in mandatory {
            if !keep[idx] {
                keep[idx] = true;
                kept_count += 1;
            }
        }

        // Distribute remaining interior budget proportionally across connected runs.
        let remaining_budget = budget.saturating_sub(kept_count);
        if remaining_budget > 0 {
            let total_interior: usize = runs
                .iter()
                .map(|&(start, end)| end.saturating_sub(start).saturating_sub(1))
                .sum();
            if total_interior > 0 {
                let mut allocated = 0_usize;
                for &(start, end) in &runs {
                    let interior = end.saturating_sub(start).saturating_sub(1);
                    if interior == 0 {
                        continue;
                    }
                    let share = ((interior as u128 * remaining_budget as u128)
                        / (total_interior as u128)) as usize;
                    let take = share
                        .min(interior)
                        .min(remaining_budget.saturating_sub(allocated));
                    if take == 0 {
                        continue;
                    }
                    for step in 1..=take {
                        #[allow(
                            clippy::cast_possible_truncation,
                            reason = "offset is bounded by interior < total <= usize::MAX"
                        )]
                        let offset =
                            ((step as u128 * (interior + 1) as u128) / (take + 1) as u128) as usize;
                        let idx = (start + offset).clamp(start + 1, end - 1);
                        if !keep[idx] {
                            keep[idx] = true;
                            allocated += 1;
                        }
                    }
                }
            }
        }
    }

    let mut points = Vec::with_capacity(budget);
    let mut saw_gap_since_last_kept = false;
    for (idx, mut point) in full.points.into_iter().enumerate() {
        if !point.connected_to_previous {
            saw_gap_since_last_kept = true;
        }
        if keep[idx] {
            point.connected_to_previous = !points.is_empty() && !saw_gap_since_last_kept;
            saw_gap_since_last_kept = false;
            points.push(point);
        }
    }

    RideDetailTimelineTrack {
        points,
        total_duration_ms: full.total_duration_ms,
        gap_count: full.gap_count,
        gap_threshold_ms: full.gap_threshold_ms,
    }
}

/// Projects one scrubbed `cursor_elapsed_ms` onto `timeline` and `listening_events`.
///
/// Never interpolates readings across pauses, segment breaks, or telemetry dropouts: when
/// `cursor_elapsed_ms` falls inside a gap or outside [`RIDE_DETAIL_GAP_THRESHOLD_MS`] of the
/// nearest sample, `in_gap` is `true` and live readings are `None`, while the map coordinate
/// still tracks the nearest recorded point when points exist.
#[must_use]
pub fn project_ride_detail_cursor(
    timeline: &RideDetailTimelineTrack,
    listening_events: &[RideDetailListeningEventInput],
    cursor_elapsed_ms: u64,
) -> RideDetailCursorState {
    let active_listening_event_index = listening_events
        .iter()
        .enumerate()
        .filter(|(_, event)| event.elapsed_ms <= cursor_elapsed_ms)
        .max_by_key(|(index, event)| (event.elapsed_ms, *index))
        .and_then(|(index, _)| u32::try_from(index).ok());

    if timeline.points.is_empty() {
        return RideDetailCursorState {
            cursor_elapsed_ms,
            in_gap: true,
            sample_index: None,
            matched_elapsed_ms: None,
            latitude_e7: None,
            longitude_e7: None,
            speed_mm_per_s: None,
            headroom_permille: None,
            battery_percent: None,
            segment_id: None,
            active_listening_event_index,
        };
    }

    let points = &timeline.points;
    let gap_limit = if timeline.gap_threshold_ms > 0 {
        timeline.gap_threshold_ms
    } else {
        RIDE_DETAIL_GAP_THRESHOLD_MS
    };

    // First index with `point.elapsed_ms >= cursor_elapsed_ms`.
    let right_idx = points.partition_point(|point| point.elapsed_ms < cursor_elapsed_ms);

    let (nearest_idx, in_gap) = if right_idx == 0 {
        let first = &points[0];
        let in_gap = first.elapsed_ms.saturating_sub(cursor_elapsed_ms) > gap_limit;
        (0_usize, in_gap)
    } else if right_idx >= points.len() {
        let last_idx = points.len() - 1;
        let last = &points[last_idx];
        let in_gap = cursor_elapsed_ms.saturating_sub(last.elapsed_ms) > gap_limit;
        (last_idx, in_gap)
    } else if points[right_idx].elapsed_ms == cursor_elapsed_ms {
        (right_idx, false)
    } else {
        let left_idx = right_idx - 1;
        let left = &points[left_idx];
        let right = &points[right_idx];
        let dist_left = cursor_elapsed_ms.saturating_sub(left.elapsed_ms);
        let dist_right = right.elapsed_ms.saturating_sub(cursor_elapsed_ms);
        let nearest_idx = if dist_left <= dist_right {
            left_idx
        } else {
            right_idx
        };
        let in_gap = !right.connected_to_previous;
        (nearest_idx, in_gap)
    };

    let nearest = &points[nearest_idx];
    if in_gap {
        RideDetailCursorState {
            cursor_elapsed_ms,
            in_gap: true,
            sample_index: None,
            matched_elapsed_ms: None,
            latitude_e7: Some(nearest.latitude_e7),
            longitude_e7: Some(nearest.longitude_e7),
            speed_mm_per_s: None,
            headroom_permille: None,
            battery_percent: None,
            segment_id: None,
            active_listening_event_index,
        }
    } else {
        RideDetailCursorState {
            cursor_elapsed_ms,
            in_gap: false,
            sample_index: u32::try_from(nearest_idx).ok(),
            matched_elapsed_ms: Some(nearest.elapsed_ms),
            latitude_e7: Some(nearest.latitude_e7),
            longitude_e7: Some(nearest.longitude_e7),
            speed_mm_per_s: nearest.speed_mm_per_s,
            headroom_permille: nearest.headroom_permille,
            battery_percent: nearest.battery_percent,
            segment_id: Some(nearest.segment_id),
            active_listening_event_index,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rollup_empty_returns_zero_counts_and_none_extremes() {
        let rollup = compute_ride_history_rollup(RideHistoryPeriod::AllTime, 10_000_000_000, &[]);
        assert_eq!(
            rollup,
            RideHistoryPeriodRollup {
                ride_count: 0,
                total_distance_mm: 0,
                total_duration_ms: 0,
                longest_ride_mm: None,
                peak_speed_mm_per_s: None,
                average_speed_mm_per_s: None,
            }
        );
    }

    #[test]
    fn rollup_filters_by_period_and_computes_weighted_average_speed() {
        let now = 1_800_000_000_000_u64;
        let day_ms = 24 * 60 * 60 * 1_000_u64;
        let items = [
            // 2 days ago: 10 km in 1000s (10 m/s = 10_000 mm/s)
            RideHistoryRollupItem {
                started_at_ms: now - 2 * day_ms,
                distance_mm: 10_000_000,
                duration_ms: 1_000_000,
                max_speed_mm_per_s: Some(14_000),
            },
            // Exactly 7 days ago (inclusive boundary): 2 km in 500s (4_000 mm/s)
            RideHistoryRollupItem {
                started_at_ms: now - 7 * day_ms,
                distance_mm: 2_000_000,
                duration_ms: 500_000,
                max_speed_mm_per_s: None,
            },
            // 15 days ago: 20 km in 1000s, peak 18_500 mm/s
            RideHistoryRollupItem {
                started_at_ms: now - 15 * day_ms,
                distance_mm: 20_000_000,
                duration_ms: 1_000_000,
                max_speed_mm_per_s: Some(18_500),
            },
            // 45 days ago: 50 km in 2000s, peak 22_000 mm/s
            RideHistoryRollupItem {
                started_at_ms: now - 45 * day_ms,
                distance_mm: 50_000_000,
                duration_ms: 2_000_000,
                max_speed_mm_per_s: Some(22_000),
            },
        ];

        let seven_days = compute_ride_history_rollup(RideHistoryPeriod::Last7Days, now, &items);
        assert_eq!(seven_days.ride_count, 2);
        assert_eq!(seven_days.total_distance_mm, 12_000_000);
        assert_eq!(seven_days.total_duration_ms, 1_500_000);
        assert_eq!(seven_days.longest_ride_mm, Some(10_000_000));
        assert_eq!(seven_days.peak_speed_mm_per_s, Some(14_000));
        assert_eq!(seven_days.average_speed_mm_per_s, Some(8_000));

        let thirty_days = compute_ride_history_rollup(RideHistoryPeriod::Last30Days, now, &items);
        assert_eq!(thirty_days.ride_count, 3);
        assert_eq!(thirty_days.total_distance_mm, 32_000_000);
        assert_eq!(thirty_days.total_duration_ms, 2_500_000);
        assert_eq!(thirty_days.longest_ride_mm, Some(20_000_000));
        assert_eq!(thirty_days.peak_speed_mm_per_s, Some(18_500));
        assert_eq!(thirty_days.average_speed_mm_per_s, Some(12_800));

        let all_time = compute_ride_history_rollup(RideHistoryPeriod::AllTime, now, &items);
        assert_eq!(all_time.ride_count, 4);
        assert_eq!(all_time.total_distance_mm, 82_000_000);
        assert_eq!(all_time.total_duration_ms, 4_500_000);
        assert_eq!(all_time.longest_ride_mm, Some(50_000_000));
        assert_eq!(all_time.peak_speed_mm_per_s, Some(22_000));
        assert_eq!(all_time.average_speed_mm_per_s, Some(18_222));
    }

    #[test]
    fn rollup_omits_average_speed_when_duration_is_zero() {
        let items = [RideHistoryRollupItem {
            started_at_ms: 1_000,
            distance_mm: 500,
            duration_ms: 0,
            max_speed_mm_per_s: None,
        }];
        let rollup = compute_ride_history_rollup(RideHistoryPeriod::AllTime, 5_000, &items);
        assert_eq!(rollup.ride_count, 1);
        assert_eq!(rollup.total_distance_mm, 500);
        assert_eq!(rollup.total_duration_ms, 0);
        assert_eq!(rollup.average_speed_mm_per_s, None);
    }

    #[test]
    fn timeline_breaks_continuity_on_time_gap_or_segment_change() {
        let samples = [
            RideDetailSampleInput {
                elapsed_ms: 0,
                latitude_e7: 400_000_000,
                longitude_e7: -105_000_000,
                speed_mm_per_s: Some(5_000),
                headroom_permille: Some(750),
                battery_percent: Some(90),
                segment_id: 0,
            },
            RideDetailSampleInput {
                elapsed_ms: 2_000,
                latitude_e7: 400_001_000,
                longitude_e7: -105_000_100,
                speed_mm_per_s: Some(8_000),
                headroom_permille: Some(600),
                battery_percent: Some(89),
                segment_id: 0,
            },
            // Telemetry dropout > 5_000 ms in same segment.
            RideDetailSampleInput {
                elapsed_ms: 10_000,
                latitude_e7: 400_005_000,
                longitude_e7: -105_000_500,
                speed_mm_per_s: Some(7_000),
                headroom_permille: Some(650),
                battery_percent: Some(88),
                segment_id: 0,
            },
            // Segment boundary after short pause (<= 5_000 ms, different segment_id).
            RideDetailSampleInput {
                elapsed_ms: 13_000,
                latitude_e7: 400_006_000,
                longitude_e7: -105_000_600,
                speed_mm_per_s: Some(3_000),
                headroom_permille: Some(850),
                battery_percent: Some(88),
                segment_id: 1,
            },
        ];

        let timeline = build_ride_detail_timeline(&samples);
        assert_eq!(timeline.total_duration_ms, 13_000);
        assert_eq!(timeline.gap_count, 2);
        assert_eq!(timeline.gap_threshold_ms, RIDE_DETAIL_GAP_THRESHOLD_MS);
        assert!(!timeline.points[0].connected_to_previous);
        assert!(timeline.points[1].connected_to_previous);
        assert!(!timeline.points[2].connected_to_previous);
        assert!(!timeline.points[3].connected_to_previous);
    }

    #[test]
    fn cursor_projection_snaps_within_connected_segments_and_blanks_readings_in_gaps() {
        let samples = [
            RideDetailSampleInput {
                elapsed_ms: 1_000,
                latitude_e7: 400_000_000,
                longitude_e7: -105_000_000,
                speed_mm_per_s: Some(5_000),
                headroom_permille: Some(750),
                battery_percent: Some(90),
                segment_id: 0,
            },
            RideDetailSampleInput {
                elapsed_ms: 3_000,
                latitude_e7: 400_002_000,
                longitude_e7: -105_000_200,
                speed_mm_per_s: Some(8_500),
                headroom_permille: Some(550),
                battery_percent: Some(89),
                segment_id: 0,
            },
            RideDetailSampleInput {
                elapsed_ms: 12_000,
                latitude_e7: 400_010_000,
                longitude_e7: -105_001_000,
                speed_mm_per_s: Some(6_000),
                headroom_permille: Some(700),
                battery_percent: Some(86),
                segment_id: 1,
            },
        ];
        let events = [
            RideDetailListeningEventInput {
                elapsed_ms: 500,
                track_title: "First Track".to_owned(),
                artist: "Artist A".to_owned(),
            },
            RideDetailListeningEventInput {
                elapsed_ms: 6_000,
                track_title: "Second Track".to_owned(),
                artist: "Artist B".to_owned(),
            },
        ];
        let timeline = build_ride_detail_timeline(&samples);

        // Connected segment between 1_000 and 3_000 -> nearest is 3_000.
        let connected = project_ride_detail_cursor(&timeline, &events, 2_200);
        assert!(!connected.in_gap);
        assert_eq!(connected.sample_index, Some(1));
        assert_eq!(connected.matched_elapsed_ms, Some(3_000));
        assert_eq!(connected.latitude_e7, Some(400_002_000));
        assert_eq!(connected.longitude_e7, Some(-105_000_200));
        assert_eq!(connected.speed_mm_per_s, Some(8_500));
        assert_eq!(connected.headroom_permille, Some(550));
        assert_eq!(connected.battery_percent, Some(89));
        assert_eq!(connected.segment_id, Some(0));
        assert_eq!(connected.active_listening_event_index, Some(0));

        // Inside the gap (3_000..12_000) -> in_gap is true, live readings are None, map
        // coordinate tracks nearest valid sample, and listening event updates at 6_000.
        let in_gap = project_ride_detail_cursor(&timeline, &events, 7_000);
        assert!(in_gap.in_gap);
        assert_eq!(in_gap.sample_index, None);
        assert_eq!(in_gap.matched_elapsed_ms, None);
        assert_eq!(in_gap.latitude_e7, Some(400_002_000));
        assert_eq!(in_gap.longitude_e7, Some(-105_000_200));
        assert_eq!(in_gap.speed_mm_per_s, None);
        assert_eq!(in_gap.headroom_permille, None);
        assert_eq!(in_gap.battery_percent, None);
        assert_eq!(in_gap.segment_id, None);
        assert_eq!(in_gap.active_listening_event_index, Some(1));

        // Exact match at end of gap -> valid sample with live readings.
        let exact = project_ride_detail_cursor(&timeline, &events, 12_000);
        assert!(!exact.in_gap);
        assert_eq!(exact.sample_index, Some(2));
        assert_eq!(exact.speed_mm_per_s, Some(6_000));
        assert_eq!(exact.segment_id, Some(1));
        assert_eq!(exact.active_listening_event_index, Some(1));

        // Before first sample within tolerance -> snaps to first sample; no listening event yet.
        let before_within = project_ride_detail_cursor(&timeline, &events, 200);
        assert!(!before_within.in_gap);
        assert_eq!(before_within.sample_index, Some(0));
        assert_eq!(before_within.active_listening_event_index, None);

        // Far after last sample -> in_gap = true.
        let after_far = project_ride_detail_cursor(&timeline, &events, 25_000);
        assert!(after_far.in_gap);
        assert_eq!(after_far.speed_mm_per_s, None);
        assert_eq!(after_far.latitude_e7, Some(400_010_000));
    }

    #[test]
    fn cursor_projection_handles_empty_timeline() {
        let timeline = build_ride_detail_timeline(&[]);
        let cursor = project_ride_detail_cursor(&timeline, &[], 500);
        assert!(cursor.in_gap);
        assert_eq!(cursor.sample_index, None);
        assert_eq!(cursor.latitude_e7, None);
        assert_eq!(cursor.longitude_e7, None);
        assert_eq!(cursor.active_listening_event_index, None);
    }

    #[test]
    fn bounded_timeline_preserves_full_span_and_gaps_for_long_rides() {
        let mut samples = Vec::with_capacity(5_000);
        for idx in 0_u64..2_500 {
            samples.push(RideDetailSampleInput {
                elapsed_ms: idx * 1_000,
                latitude_e7: 400_000_000 + i32::try_from(idx).unwrap_or(0),
                longitude_e7: -1_050_000_000,
                speed_mm_per_s: Some(6_000),
                headroom_permille: Some(700),
                battery_percent: Some(90),
                segment_id: 0,
            });
        }
        // 30-second pause gap, then another 2,500 samples on segment 1.
        for idx in 0_u64..2_500 {
            samples.push(RideDetailSampleInput {
                elapsed_ms: 2_530_000 + idx * 1_000,
                latitude_e7: 400_005_000 + i32::try_from(idx).unwrap_or(0),
                longitude_e7: -1_050_005_000,
                speed_mm_per_s: Some(8_500),
                headroom_permille: Some(580),
                battery_percent: Some(72),
                segment_id: 1,
            });
        }

        let bounded = build_bounded_ride_detail_timeline(&samples, 400);
        assert!(bounded.points.len() <= 400);
        assert_eq!(bounded.gap_count, 1);
        assert_eq!(bounded.total_duration_ms, 5_029_000);
        assert_eq!(bounded.points.first().map(|p| p.elapsed_ms), Some(0));
        assert_eq!(bounded.points.last().map(|p| p.elapsed_ms), Some(5_029_000));

        // Gap midpoint still projects as in_gap.
        let mid_gap = project_ride_detail_cursor(&bounded, &[], 2_515_000);
        assert!(mid_gap.in_gap);
        // Late timestamp near end of ride still projects validly without clamping at 2,000 samples.
        let late = project_ride_detail_cursor(&bounded, &[], 5_028_000);
        assert!(!late.in_gap);
        assert_eq!(late.segment_id, Some(1));
    }

    #[test]
    fn bounded_timeline_enforces_hard_cap_on_heavily_fragmented_rides() {
        let mut samples = Vec::with_capacity(800);
        for run in 0_u32..400 {
            let base_ms = u64::from(run) * 20_000;
            samples.push(RideDetailSampleInput {
                elapsed_ms: base_ms,
                latitude_e7: 400_000_000,
                longitude_e7: -1_050_000_000,
                speed_mm_per_s: Some(5_000),
                headroom_permille: Some(700),
                battery_percent: Some(90),
                segment_id: run,
            });
            samples.push(RideDetailSampleInput {
                elapsed_ms: base_ms + 1_000,
                latitude_e7: 400_000_100,
                longitude_e7: -1_050_000_100,
                speed_mm_per_s: Some(6_000),
                headroom_permille: Some(680),
                battery_percent: Some(90),
                segment_id: run,
            });
        }

        let bounded = build_bounded_ride_detail_timeline(&samples, 100);
        assert!(bounded.points.len() <= 100);
        assert_eq!(bounded.gap_count, 399);
        assert_eq!(bounded.total_duration_ms, 399 * 20_000 + 1_000);
        assert_eq!(bounded.points.first().map(|p| p.elapsed_ms), Some(0));
        assert_eq!(
            bounded.points.last().map(|p| p.elapsed_ms),
            Some(399 * 20_000 + 1_000)
        );

        // Adjacent retained points from different original runs must never appear connected,
        // and scrubbing between them must report `in_gap == true`.
        let gap_pair = bounded
            .points
            .windows(2)
            .find(|pair| pair[0].segment_id != pair[1].segment_id)
            .expect("expected cross-segment gap pair in retained points");
        assert!(
            !gap_pair[1].connected_to_previous,
            "retained point after skipped runs must break continuity"
        );
        let mid_gap = u64::midpoint(gap_pair[0].elapsed_ms, gap_pair[1].elapsed_ms);
        assert!(project_ride_detail_cursor(&bounded, &[], mid_gap).in_gap);
    }

    #[test]
    fn bounded_timeline_tiny_budget_preserves_gap_break_between_endpoints() {
        // Three 2-point runs with budget 2 retains only first and last points across skipped runs.
        let samples = [
            RideDetailSampleInput {
                elapsed_ms: 0,
                latitude_e7: 400_000_000,
                longitude_e7: -1_050_000_000,
                speed_mm_per_s: Some(5_000),
                headroom_permille: Some(700),
                battery_percent: Some(90),
                segment_id: 0,
            },
            RideDetailSampleInput {
                elapsed_ms: 1_000,
                latitude_e7: 400_000_100,
                longitude_e7: -1_050_000_100,
                speed_mm_per_s: Some(5_000),
                headroom_permille: Some(700),
                battery_percent: Some(90),
                segment_id: 0,
            },
            RideDetailSampleInput {
                elapsed_ms: 20_000,
                latitude_e7: 400_001_000,
                longitude_e7: -1_050_001_000,
                speed_mm_per_s: Some(5_000),
                headroom_permille: Some(700),
                battery_percent: Some(89),
                segment_id: 1,
            },
            RideDetailSampleInput {
                elapsed_ms: 21_000,
                latitude_e7: 400_001_100,
                longitude_e7: -1_050_001_100,
                speed_mm_per_s: Some(5_000),
                headroom_permille: Some(700),
                battery_percent: Some(89),
                segment_id: 1,
            },
            RideDetailSampleInput {
                elapsed_ms: 40_000,
                latitude_e7: 400_002_000,
                longitude_e7: -1_050_002_000,
                speed_mm_per_s: Some(5_000),
                headroom_permille: Some(700),
                battery_percent: Some(88),
                segment_id: 2,
            },
            RideDetailSampleInput {
                elapsed_ms: 41_000,
                latitude_e7: 400_002_100,
                longitude_e7: -1_050_002_100,
                speed_mm_per_s: Some(5_000),
                headroom_permille: Some(700),
                battery_percent: Some(88),
                segment_id: 2,
            },
        ];

        let bounded = build_bounded_ride_detail_timeline(&samples, 2);
        assert_eq!(bounded.points.len(), 2);
        assert_eq!(bounded.points[0].elapsed_ms, 0);
        assert_eq!(bounded.points[1].elapsed_ms, 41_000);
        assert!(!bounded.points[0].connected_to_previous);
        assert!(!bounded.points[1].connected_to_previous);
        assert!(project_ride_detail_cursor(&bounded, &[], 20_500).in_gap);
    }
}
