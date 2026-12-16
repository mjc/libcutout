//! Ride history period rollups, weekly series, personal records, route thumbnails,
//! and gap-preserving ride detail timeline and aggregate projections.

use crate::VehicleKind;

/// Silent gap threshold in milliseconds that breaks continuity on the ride detail timeline.
pub const RIDE_DETAIL_GAP_THRESHOLD_MS: u64 = 5_000;

const SEVEN_DAYS_MS: u64 = 7 * 24 * 60 * 60 * 1_000;
const THIRTY_DAYS_MS: u64 = 30 * 24 * 60 * 60 * 1_000;
const FIFTY_SIX_DAYS_MS: u64 = 8 * SEVEN_DAYS_MS;
const WEEKLY_BUCKET_COUNT: usize = 8;
const ELEVATION_STEP_DEADBAND_MM: i128 = 1_500;
const PEAK_PWM_BAND_DELTA_PERMILLE: u16 = 50;
const THUMBNAIL_MIN_POINTS: u32 = 2;
const THUMBNAIL_MAX_POINTS: u32 = 64;
const THUMBNAIL_MIN_PERMILLE: f64 = 60.0;
const THUMBNAIL_MAX_PERMILLE: f64 = 940.0;
const THUMBNAIL_CENTER_PERMILLE: f64 = 500.0;
const THUMBNAIL_SPAN_PERMILLE: f64 = THUMBNAIL_MAX_PERMILLE - THUMBNAIL_MIN_PERMILLE;
const INTENSITY_RELATIVE_MIN_PEAK_MM_S: i32 = 9_000;
const INTENSITY_FALLBACK_CRUISE_MAX_MM_S: u64 = 5_500;
const INTENSITY_FALLBACK_FAST_MAX_MM_S: u64 = 10_000;

/// Playback speed for a saved ride timeline.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum RideReplayRate {
    /// Half speed.
    Half,
    /// Normal speed.
    #[default]
    Normal,
    /// Double speed.
    Double,
    /// Quadruple speed.
    Quadruple,
}

impl RideReplayRate {
    const fn numerator(self) -> u128 {
        match self {
            Self::Half | Self::Normal => 1,
            Self::Double => 2,
            Self::Quadruple => 4,
        }
    }

    const fn denominator(self) -> u128 {
        match self {
            Self::Half => 2,
            Self::Normal | Self::Double | Self::Quadruple => 1,
        }
    }
}

/// Current ride-data replay position and playback controls.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RideReplayState {
    /// Elapsed ride time in milliseconds.
    pub elapsed_ms: u64,
    /// Whether the replay clock is advancing.
    pub playing: bool,
    /// Selected playback speed.
    pub rate: RideReplayRate,
}

/// Monotonic playback clock for a saved ride timeline.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RideReplayClock {
    duration_ms: u64,
    elapsed_ms: u64,
    anchor_elapsed_ms: u64,
    anchor_now_ms: u64,
    latest_now_ms: u64,
    playing: bool,
    rate: RideReplayRate,
}

impl RideReplayClock {
    /// Creates a paused replay clock at the beginning of a ride.
    #[must_use]
    pub const fn new(duration_ms: u64) -> Self {
        Self {
            duration_ms,
            elapsed_ms: 0,
            anchor_elapsed_ms: 0,
            anchor_now_ms: 0,
            latest_now_ms: 0,
            playing: false,
            rate: RideReplayRate::Normal,
        }
    }

    /// Starts playback, restarting from zero when positioned at the end.
    pub fn play(&mut self, now_ms: u64) -> RideReplayState {
        self.synchronize(now_ms);
        if self.duration_ms > 0 {
            if self.elapsed_ms == self.duration_ms {
                self.elapsed_ms = 0;
            }
            self.playing = true;
        }
        self.reanchor(now_ms);
        self.state()
    }

    /// Pauses playback and returns the current position.
    pub fn pause(&mut self, now_ms: u64) -> RideReplayState {
        self.synchronize(now_ms);
        self.playing = false;
        self.reanchor(now_ms);
        self.state()
    }

    /// Moves to an elapsed ride timestamp and resumes the clock only if already playing.
    pub fn seek(&mut self, elapsed_ms: u64, now_ms: u64) -> RideReplayState {
        self.synchronize(now_ms);
        self.elapsed_ms = elapsed_ms.min(self.duration_ms);
        if self.elapsed_ms == self.duration_ms {
            self.playing = false;
        }
        self.reanchor(now_ms);
        self.state()
    }

    /// Changes playback speed without introducing fractional drift.
    pub fn set_rate(&mut self, rate: RideReplayRate, now_ms: u64) -> RideReplayState {
        self.synchronize(now_ms);
        self.rate = rate;
        self.reanchor(now_ms);
        self.state()
    }

    /// Advances playback to `now_ms`, treating timeline gaps as elapsed time.
    pub fn tick(&mut self, now_ms: u64) -> RideReplayState {
        self.synchronize(now_ms);
        self.state()
    }

    fn synchronize(&mut self, now_ms: u64) {
        if !self.playing || now_ms < self.latest_now_ms {
            return;
        }
        let wall_delta = u128::from(now_ms - self.anchor_now_ms);
        let scaled_delta = wall_delta * self.rate.numerator() / self.rate.denominator();
        let elapsed = u128::from(self.anchor_elapsed_ms).saturating_add(scaled_delta);
        self.elapsed_ms =
            u64::try_from(elapsed.min(u128::from(self.duration_ms))).unwrap_or(self.duration_ms);
        if self.elapsed_ms == self.duration_ms {
            self.playing = false;
        }
        self.latest_now_ms = now_ms;
    }

    fn reanchor(&mut self, now_ms: u64) {
        self.anchor_now_ms = self.anchor_now_ms.max(self.latest_now_ms).max(now_ms);
        self.anchor_elapsed_ms = self.elapsed_ms;
        self.latest_now_ms = self.latest_now_ms.max(now_ms);
    }

    const fn state(self) -> RideReplayState {
        RideReplayState {
            elapsed_ms: self.elapsed_ms,
            playing: self.playing,
            rate: self.rate,
        }
    }
}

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

impl RideHistoryPeriod {
    /// Returns the inclusive lower Unix epoch millisecond cutoff for this period relative to
    /// `now_wall_clock_ms`, or `None` for [`Self::AllTime`].
    #[must_use]
    pub const fn cutoff_ms(self, now_wall_clock_ms: u64) -> Option<u64> {
        match self {
            Self::Last7Days => Some(now_wall_clock_ms.saturating_sub(SEVEN_DAYS_MS)),
            Self::Last30Days => Some(now_wall_clock_ms.saturating_sub(THIRTY_DAYS_MS)),
            Self::AllTime => None,
        }
    }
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
    let cutoff_ms = period.cutoff_ms(now_wall_clock_ms);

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

    let runs = collect_connected_runs(&full.points);
    let keep = select_bounded_keep_mask(total, budget, &runs);
    let points = materialize_bounded_points(full.points, &keep, budget);

    RideDetailTimelineTrack {
        points,
        total_duration_ms: full.total_duration_ms,
        gap_count: full.gap_count,
        gap_threshold_ms: full.gap_threshold_ms,
    }
}

fn collect_connected_runs(points: &[RideDetailTimelinePoint]) -> Vec<(usize, usize)> {
    let Some((_, rest)) = points.split_first() else {
        return Vec::new();
    };
    let mut runs = Vec::new();
    let mut run_start = 0_usize;
    for (offset, point) in rest.iter().enumerate() {
        let idx = offset + 1;
        if !point.connected_to_previous {
            runs.push((run_start, idx - 1));
            run_start = idx;
        }
    }
    runs.push((run_start, rest.len()));
    runs
}

fn select_bounded_keep_mask(total: usize, budget: usize, runs: &[(usize, usize)]) -> Vec<bool> {
    let mut mandatory = Vec::with_capacity(runs.len().saturating_mul(2));
    for &(start, end) in runs {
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
                scaled_index(slot, last_mandatory, budget - 1)
            };
            keep[mandatory[pick_pos]] = true;
        }
        return keep;
    }

    let mut kept_count = 0_usize;
    for idx in mandatory {
        if !keep[idx] {
            keep[idx] = true;
            kept_count += 1;
        }
    }

    let remaining_budget = budget.saturating_sub(kept_count);
    let total_interior: usize = runs
        .iter()
        .map(|&(start, end)| end.saturating_sub(start).saturating_sub(1))
        .sum();
    if remaining_budget == 0 || total_interior == 0 {
        return keep;
    }

    let mut allocated = 0_usize;
    for &(start, end) in runs {
        let interior = end.saturating_sub(start).saturating_sub(1);
        if interior == 0 {
            continue;
        }
        let share = scaled_index(interior, remaining_budget, total_interior);
        let take = share
            .min(interior)
            .min(remaining_budget.saturating_sub(allocated));
        for step in 1..=take {
            let offset = scaled_index(step, interior + 1, take + 1);
            let idx = (start + offset).clamp(start + 1, end - 1);
            if !keep[idx] {
                keep[idx] = true;
                allocated += 1;
            }
        }
    }
    keep
}

fn scaled_index(numerator_a: usize, numerator_b: usize, denominator: usize) -> usize {
    let scaled = (numerator_a as u128 * numerator_b as u128) / (denominator as u128);
    usize::try_from(scaled).unwrap_or(usize::MAX)
}

fn materialize_bounded_points(
    points: Vec<RideDetailTimelinePoint>,
    keep: &[bool],
    budget: usize,
) -> Vec<RideDetailTimelinePoint> {
    let mut bounded = Vec::with_capacity(budget);
    let mut saw_gap_since_last_kept = false;
    for (idx, mut point) in points.into_iter().enumerate() {
        if !point.connected_to_previous {
            saw_gap_since_last_kept = true;
        }
        if keep[idx] {
            point.connected_to_previous = !bounded.is_empty() && !saw_gap_since_last_kept;
            saw_gap_since_last_kept = false;
            bounded.push(point);
        }
    }
    bounded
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

/// Projects a video presentation timestamp onto the ride timeline.
///
/// `presentation_us` is measured from the clip's first displayed frame. The ride offset
/// is added to that timestamp, so a positive offset places frame zero later in the ride.
/// The timestamp is floored to whole milliseconds, matching manual ride replay seeks.
/// Returns `None` for empty or malformed timelines and timestamps outside the ride span.
#[must_use]
pub fn project_ride_video_frame(
    timeline: &RideDetailTimelineTrack,
    presentation_us: u64,
    ride_offset_ms: i64,
) -> Option<RideDetailCursorState> {
    let first = timeline.points.first()?;
    let last = timeline.points.last()?;
    if first.elapsed_ms > last.elapsed_ms
        || last.elapsed_ms > timeline.total_duration_ms
        || timeline
            .points
            .windows(2)
            .any(|pair| pair[0].elapsed_ms > pair[1].elapsed_ms)
    {
        return None;
    }

    // Check bounds before rounding. A frame just beyond the ride must stay blank.
    let ride_us = i128::from(presentation_us) + i128::from(ride_offset_ms) * 1_000;
    if ride_us < 0 || ride_us > i128::from(timeline.total_duration_ms) * 1_000 {
        return None;
    }
    let cursor_elapsed_ms = u64::try_from(ride_us / 1_000).ok()?;
    Some(project_ride_detail_cursor(timeline, &[], cursor_elapsed_ms))
}

/// Aggregated ride metrics for one 7-day bucket in an 8-week series.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RideHistoryWeeklyBucket {
    /// Bucket index (`0` = oldest 7-day window, `7` = current trailing 7-day window).
    pub week_index: u8,
    /// Inclusive window start timestamp in Unix epoch milliseconds.
    pub week_start_ms: u64,
    /// Window end timestamp in Unix epoch milliseconds (inclusive on bucket `7`).
    pub week_end_ms: u64,
    /// Number of rides started inside this bucket.
    pub ride_count: u32,
    /// Total recorded distance across rides in this bucket in millimetres.
    pub total_distance_mm: u64,
    /// Total recorded active duration across rides in this bucket in milliseconds.
    pub total_duration_ms: u64,
}

/// Computes an 8-week trailing ride series spanning `[now - 56d, now]`.
///
/// Always returns 8 buckets ordered oldest (`0`) to current (`7`). Bucket `i` covers
/// `[window_start + i*7d, window_start + (i+1)*7d)` except bucket `7`, which includes
/// `now_wall_clock_ms`. Rides outside the 56-day window or after `now_wall_clock_ms` are excluded.
#[must_use]
pub fn compute_weekly_ride_series(
    now_wall_clock_ms: u64,
    items: &[RideHistoryRollupItem],
) -> Vec<RideHistoryWeeklyBucket> {
    let window_start = now_wall_clock_ms.saturating_sub(FIFTY_SIX_DAYS_MS);
    let mut buckets = Vec::with_capacity(WEEKLY_BUCKET_COUNT);
    for idx in 0..WEEKLY_BUCKET_COUNT {
        let week_index = u8::try_from(idx).unwrap_or(7);
        let offset_start = u64::from(week_index).saturating_mul(SEVEN_DAYS_MS);
        let offset_end = u64::from(week_index.saturating_add(1)).saturating_mul(SEVEN_DAYS_MS);
        let week_start_ms = window_start
            .saturating_add(offset_start)
            .min(now_wall_clock_ms);
        let week_end_ms = if week_index == 7 {
            now_wall_clock_ms
        } else {
            window_start
                .saturating_add(offset_end)
                .min(now_wall_clock_ms)
        };
        buckets.push(RideHistoryWeeklyBucket {
            week_index,
            week_start_ms,
            week_end_ms,
            ride_count: 0,
            total_distance_mm: 0,
            total_duration_ms: 0,
        });
    }

    for item in items {
        if item.started_at_ms < window_start || item.started_at_ms > now_wall_clock_ms {
            continue;
        }
        let elapsed_in_window = item.started_at_ms - window_start;
        let bucket_idx = usize::try_from((elapsed_in_window / SEVEN_DAYS_MS).min(7)).unwrap_or(7);
        if let Some(bucket) = buckets.get_mut(bucket_idx) {
            bucket.ride_count = bucket.ride_count.saturating_add(1);
            bucket.total_distance_mm = bucket.total_distance_mm.saturating_add(item.distance_mm);
            bucket.total_duration_ms = bucket.total_duration_ms.saturating_add(item.duration_ms);
        }
    }

    buckets
}

/// Candidate ride summary evaluated by [`compute_ride_personal_records`].
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RideHistoryRecordCandidate {
    /// Stable ride identifier.
    pub ride_id: String,
    /// Physical vehicle category for this ride, if known.
    pub vehicle_kind: Option<VehicleKind>,
    /// Recorded ride distance in millimetres.
    pub distance_mm: u64,
    /// Peak speed observed during the ride in millimetres per second, if known.
    pub max_speed_mm_per_s: Option<i32>,
    /// Total elevation gain observed during the ride in millimetres, if known.
    pub elevation_gain_mm: Option<u64>,
}

/// Truthful personal records across matching candidate rides.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RideHistoryPersonalRecords {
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

/// Computes personal records across `candidates`, optionally filtered by `vehicle_kind_filter`.
///
/// Omits records whose metric is missing or zero, and uses deterministic first-wins tie-breaking.
#[must_use]
pub fn compute_ride_personal_records(
    candidates: &[RideHistoryRecordCandidate],
    vehicle_kind_filter: Option<VehicleKind>,
) -> RideHistoryPersonalRecords {
    let mut records = RideHistoryPersonalRecords::default();

    for candidate in candidates {
        if let Some(filter) = vehicle_kind_filter
            && candidate.vehicle_kind != Some(filter)
        {
            continue;
        }

        if candidate.distance_mm > 0
            && records
                .longest_ride_mm
                .is_none_or(|best| candidate.distance_mm > best)
        {
            records.longest_ride_mm = Some(candidate.distance_mm);
            records.longest_ride_id = Some(candidate.ride_id.clone());
        }

        if let Some(speed) = candidate.max_speed_mm_per_s {
            let abs_speed = speed.saturating_abs();
            if abs_speed > 0
                && records
                    .fastest_speed_mm_per_s
                    .is_none_or(|best| abs_speed > best)
            {
                records.fastest_speed_mm_per_s = Some(abs_speed);
                records.fastest_ride_id = Some(candidate.ride_id.clone());
            }
        }

        if let Some(climb) = candidate.elevation_gain_mm
            && climb > 0
            && records.most_climb_mm.is_none_or(|best| climb > best)
        {
            records.most_climb_mm = Some(climb);
            records.most_climb_ride_id = Some(candidate.ride_id.clone());
        }
    }

    records
}

/// Relative or thresholded speed intensity band for route coloring and breakdown shares.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum RideSpeedIntensityTier {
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

/// Classifies one instantaneous speed against an optional ride peak speed.
///
/// Returns [`RideSpeedIntensityTier::Unknown`] when `speed_mm_per_s` is `None`. When
/// `reference_peak_mm_per_s` has magnitude at least `9_000` mm/s, classifies `< 45%` of peak as
/// `Cruise`, `< 78%` as `Fast`, and `>= 78%` as `Send`; otherwise uses fallback thresholds of
/// `5_500` mm/s and `10_000` mm/s.
#[must_use]
pub fn classify_speed_intensity_tier(
    speed_mm_per_s: Option<i32>,
    reference_peak_mm_per_s: Option<i32>,
) -> RideSpeedIntensityTier {
    let Some(speed) = speed_mm_per_s else {
        return RideSpeedIntensityTier::Unknown;
    };
    let speed_abs = u64::from(speed.unsigned_abs());

    if let Some(peak) = reference_peak_mm_per_s {
        let peak_abs_i32 = peak.saturating_abs();
        if peak_abs_i32 >= INTENSITY_RELATIVE_MIN_PEAK_MM_S {
            let peak_abs = u64::from(peak_abs_i32.unsigned_abs());
            let scaled_speed = speed_abs.saturating_mul(100);
            if scaled_speed < peak_abs.saturating_mul(45) {
                return RideSpeedIntensityTier::Cruise;
            }
            if scaled_speed < peak_abs.saturating_mul(78) {
                return RideSpeedIntensityTier::Fast;
            }
            return RideSpeedIntensityTier::Send;
        }
    }

    if speed_abs < INTENSITY_FALLBACK_CRUISE_MAX_MM_S {
        RideSpeedIntensityTier::Cruise
    } else if speed_abs < INTENSITY_FALLBACK_FAST_MAX_MM_S {
        RideSpeedIntensityTier::Fast
    } else {
        RideSpeedIntensityTier::Send
    }
}

/// Classifies each speed sample in a route relative to the route's peak speed magnitude.
#[must_use]
pub fn classify_route_intensity_tiers(
    speeds_mm_per_s: &[Option<i32>],
) -> Vec<RideSpeedIntensityTier> {
    let reference_peak = speeds_mm_per_s
        .iter()
        .flatten()
        .map(|speed| speed.saturating_abs())
        .max();
    speeds_mm_per_s
        .iter()
        .map(|speed| classify_speed_intensity_tier(*speed, reference_peak))
        .collect()
}

/// Input GPS and speed sample used to construct a compact route thumbnail polyline.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RouteThumbnailInputPoint {
    /// WGS84 latitude scaled by `1e7`.
    pub latitude_e7: i32,
    /// WGS84 longitude scaled by `1e7`.
    pub longitude_e7: i32,
    /// Instantaneous speed in millimetres per second, if known.
    pub speed_mm_per_s: Option<i32>,
    /// Canonical route segment identifier.
    pub segment_id: u32,
}

/// Normalized route thumbnail vertex in top-down `0..=1_000` permille screen coordinates.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RouteThumbnailPoint {
    /// Horizontal screen coordinate (`60..=940` when bounded, `500` when degenerate).
    pub x_permille: u16,
    /// Vertical top-down screen coordinate (`60..=940` when bounded; higher latitude = smaller `y`).
    pub y_permille: u16,
    /// Classified speed intensity tier at this point.
    pub intensity: RideSpeedIntensityTier,
    /// `false` for the first point or across a segment boundary.
    pub connected_to_previous: bool,
}

/// Builds a bounded, aspect-preserving route thumbnail polyline centered in `[60..=940]` permille.
///
/// Caps output length to `max_points.clamp(2, 64)` via deterministic downsampling that preserves
/// endpoints and segment boundaries when budget permits. Applies `cos(mid_lat)` longitude scaling
/// and handles empty, single-point, and identical-coordinate inputs safely.
#[must_use]
pub fn build_route_thumbnail_polyline(
    points: &[RouteThumbnailInputPoint],
    max_points: u32,
) -> Vec<RouteThumbnailPoint> {
    if points.is_empty() {
        return Vec::new();
    }

    let reference_peak = points
        .iter()
        .filter_map(|point| point.speed_mm_per_s)
        .map(i32::saturating_abs)
        .max();

    let budget = usize::try_from(max_points.clamp(THUMBNAIL_MIN_POINTS, THUMBNAIL_MAX_POINTS))
        .unwrap_or(THUMBNAIL_MAX_POINTS as usize);
    let selected_indices = select_thumbnail_indices(points, budget);

    let (min_lat, max_lat, min_lon, max_lon) = thumbnail_coordinate_bounds(points);
    let center_lat = f64::midpoint(f64::from(min_lat), f64::from(max_lat));
    let center_lon = f64::midpoint(f64::from(min_lon), f64::from(max_lon));
    let center_lat_rad = (center_lat / 10_000_000.0).to_radians();
    let cos_mid_lat = center_lat_rad.cos().abs().max(0.01);

    let lat_span = f64::from(max_lat) - f64::from(min_lat);
    let lon_span_scaled = (f64::from(max_lon) - f64::from(min_lon)) * cos_mid_lat;
    let max_span = lat_span.max(lon_span_scaled);

    let mut projected = Vec::with_capacity(selected_indices.len());
    let mut prev_selected_idx: Option<usize> = None;

    for idx in selected_indices {
        let point = points[idx];
        let (x_permille, y_permille) = if max_span <= 0.0 {
            (500, 500)
        } else {
            let scale = THUMBNAIL_SPAN_PERMILLE / max_span;
            let dx = (f64::from(point.longitude_e7) - center_lon) * cos_mid_lat * scale;
            let dy = (f64::from(point.latitude_e7) - center_lat) * scale;
            (
                clamp_thumbnail_permille(THUMBNAIL_CENTER_PERMILLE + dx),
                clamp_thumbnail_permille(THUMBNAIL_CENTER_PERMILLE - dy),
            )
        };

        let connected_to_previous = prev_selected_idx.is_some_and(|prev_idx| {
            points[prev_idx + 1..=idx]
                .iter()
                .all(|step| step.segment_id == points[prev_idx].segment_id)
        });

        projected.push(RouteThumbnailPoint {
            x_permille,
            y_permille,
            intensity: classify_speed_intensity_tier(point.speed_mm_per_s, reference_peak),
            connected_to_previous,
        });
        prev_selected_idx = Some(idx);
    }

    projected
}

fn select_thumbnail_indices(points: &[RouteThumbnailInputPoint], budget: usize) -> Vec<usize> {
    let n = points.len();
    if n <= budget {
        return (0..n).collect();
    }

    let mut selected = vec![false; n];
    selected[0] = true;
    selected[n - 1] = true;
    let mut selected_count: usize = 2;

    let mut boundaries = Vec::new();
    for idx in 1..n {
        if points[idx].segment_id != points[idx - 1].segment_id {
            if !selected[idx] {
                boundaries.push(idx);
            }
            if !selected[idx - 1] {
                boundaries.push(idx - 1);
            }
        }
    }
    boundaries.sort_unstable();
    boundaries.dedup();

    let remaining_after_endpoints = budget.saturating_sub(selected_count);
    if boundaries.len() <= remaining_after_endpoints {
        for idx in boundaries {
            if !selected[idx] {
                selected[idx] = true;
                selected_count += 1;
            }
        }
    } else if remaining_after_endpoints > 0 {
        for slot in 0..remaining_after_endpoints {
            let pick = slot * boundaries.len() / remaining_after_endpoints;
            let idx = boundaries[pick];
            if !selected[idx] {
                selected[idx] = true;
                selected_count += 1;
            }
        }
    }

    let mut chosen: Vec<usize> = selected
        .iter()
        .enumerate()
        .filter_map(|(idx, &is_set)| is_set.then_some(idx))
        .collect();

    while chosen.len() < budget {
        let mut best_pos = None;
        let mut best_gap = 1_usize;
        for window_idx in 0..chosen.len().saturating_sub(1) {
            let gap = chosen[window_idx + 1] - chosen[window_idx];
            if gap > best_gap {
                best_gap = gap;
                best_pos = Some(window_idx);
            }
        }
        let Some(pos) = best_pos else {
            break;
        };
        let midpoint = chosen[pos] + best_gap / 2;
        chosen.insert(pos + 1, midpoint);
    }

    let _ = selected_count;
    chosen
}

fn thumbnail_coordinate_bounds(points: &[RouteThumbnailInputPoint]) -> (i32, i32, i32, i32) {
    let first = points[0];
    let mut min_lat = first.latitude_e7;
    let mut max_lat = first.latitude_e7;
    let mut min_lon = first.longitude_e7;
    let mut max_lon = first.longitude_e7;

    for point in &points[1..] {
        min_lat = min_lat.min(point.latitude_e7);
        max_lat = max_lat.max(point.latitude_e7);
        min_lon = min_lon.min(point.longitude_e7);
        max_lon = max_lon.max(point.longitude_e7);
    }

    (min_lat, max_lat, min_lon, max_lon)
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "value is rounded and clamped to 60.0..=940.0 before conversion to u16"
)]
fn clamp_thumbnail_permille(value: f64) -> u16 {
    value
        .round()
        .clamp(THUMBNAIL_MIN_PERMILLE, THUMBNAIL_MAX_PERMILLE) as u16
}

/// One ordered or unordered telemetry sample supplied to [`compute_ride_detail_aggregates`].
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RideDetailAggregateSample {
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

/// Truthful peak telemetry aggregates and speed intensity shares for a completed ride.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RideDetailTelemetryAggregates {
    /// Highest observed speed magnitude in millimetres per second, if known.
    pub max_speed_mm_per_s: Option<i32>,
    /// Mean of known speed magnitudes in millimetres per second, if any speed samples exist.
    pub average_speed_mm_per_s: Option<i32>,
    /// Highest observed PWM / duty usage in permille (`0..=1_000`), if known.
    pub max_pwm_permille: Option<u16>,
    /// Longest contiguous duration within `50` permille of `max_pwm_permille` across connected
    /// samples (`segment_id` matches and delta <= [`RIDE_DETAIL_GAP_THRESHOLD_MS`]).
    pub peak_pwm_held_ms: Option<u64>,
    /// Sum of positive altitude steps `>= 1_500` mm within connected samples, or `None` if fewer
    /// than two altitude samples exist.
    pub elevation_gain_mm: Option<u64>,
    /// Sum of negative altitude steps `>= 1_500` mm within connected samples, or `None` if fewer
    /// than two altitude samples exist.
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

/// Computes truthful peak telemetry aggregates and intensity shares for one ride's samples.
#[must_use]
pub fn compute_ride_detail_aggregates(
    samples: &[RideDetailAggregateSample],
) -> RideDetailTelemetryAggregates {
    if samples.is_empty() {
        return RideDetailTelemetryAggregates::default();
    }

    let mut ordered = samples.to_vec();
    ordered.sort_by_key(|sample| sample.elapsed_ms);

    let mut max_speed_mm_per_s: Option<i32> = None;
    let mut speed_sum: u128 = 0;
    let mut speed_count: u128 = 0;
    let mut max_pwm_permille: Option<u16> = None;
    let mut max_temperature_mc: Option<i32> = None;
    let mut battery_start_percent: Option<u8> = None;
    let mut battery_end_percent: Option<u8> = None;
    let mut max_pitch_millidegrees: Option<i32> = None;
    let mut max_accel_milli_g: Option<u32> = None;

    for sample in &ordered {
        if let Some(speed) = sample.speed_mm_per_s {
            let abs_speed = speed.saturating_abs();
            max_speed_mm_per_s =
                Some(max_speed_mm_per_s.map_or(abs_speed, |best| best.max(abs_speed)));
            speed_sum = speed_sum.saturating_add(u128::from(speed.unsigned_abs()));
            speed_count += 1;
        }
        if let Some(pwm) = sample.pwm_permille {
            let clamped = pwm.min(1_000);
            max_pwm_permille = Some(max_pwm_permille.map_or(clamped, |best| best.max(clamped)));
        }
        if let Some(temp) = sample.temperature_mc {
            max_temperature_mc = Some(max_temperature_mc.map_or(temp, |best| best.max(temp)));
        }
        if let Some(percent) = sample.battery_percent {
            let clamped = percent.min(100);
            if battery_start_percent.is_none() {
                battery_start_percent = Some(clamped);
            }
            battery_end_percent = Some(clamped);
        }
        if let Some(pitch) = sample.pitch_millidegrees {
            let abs_pitch = pitch.saturating_abs();
            max_pitch_millidegrees =
                Some(max_pitch_millidegrees.map_or(abs_pitch, |best| best.max(abs_pitch)));
        }
        if let Some(accel) = sample.accel_milli_g {
            max_accel_milli_g = Some(max_accel_milli_g.map_or(accel, |best| best.max(accel)));
        }
    }

    let average_speed_mm_per_s = speed_sum
        .checked_div(speed_count)
        .map(|avg| i32::try_from(avg).unwrap_or(i32::MAX));

    let peak_pwm_held_ms =
        max_pwm_permille.map(|max_pwm| compute_peak_pwm_held_ms(&ordered, max_pwm));
    let (elevation_gain_mm, elevation_loss_mm) = compute_elevation_totals(&ordered);
    let battery_used_percent = battery_start_percent
        .zip(battery_end_percent)
        .map(|(start, end)| start.saturating_sub(end));
    let (cruise_share_permille, fast_share_permille, send_share_permille, unknown_share_permille) =
        compute_intensity_shares(&ordered, max_speed_mm_per_s);

    RideDetailTelemetryAggregates {
        max_speed_mm_per_s,
        average_speed_mm_per_s,
        max_pwm_permille,
        peak_pwm_held_ms,
        elevation_gain_mm,
        elevation_loss_mm,
        max_temperature_mc,
        battery_start_percent,
        battery_end_percent,
        battery_used_percent,
        max_pitch_millidegrees,
        max_accel_milli_g,
        cruise_share_permille,
        fast_share_permille,
        send_share_permille,
        unknown_share_permille,
    }
}

fn compute_peak_pwm_held_ms(ordered: &[RideDetailAggregateSample], max_pwm_permille: u16) -> u64 {
    let threshold = max_pwm_permille.saturating_sub(PEAK_PWM_BAND_DELTA_PERMILLE);
    let mut best_held_ms: u64 = 0;
    let mut run_start_ms: Option<u64> = None;
    let mut prev_in_run: Option<&RideDetailAggregateSample> = None;

    for sample in ordered {
        let in_peak_band = sample
            .pwm_permille
            .is_some_and(|pwm| pwm.min(1_000) >= threshold);
        if in_peak_band {
            let continues = prev_in_run.is_some_and(|prev| {
                sample.segment_id == prev.segment_id
                    && sample.elapsed_ms.saturating_sub(prev.elapsed_ms)
                        <= RIDE_DETAIL_GAP_THRESHOLD_MS
            });
            if continues {
                if let Some(start) = run_start_ms {
                    best_held_ms = best_held_ms.max(sample.elapsed_ms.saturating_sub(start));
                }
            } else {
                run_start_ms = Some(sample.elapsed_ms);
            }
            prev_in_run = Some(sample);
        } else {
            run_start_ms = None;
            prev_in_run = None;
        }
    }

    best_held_ms
}

fn compute_elevation_totals(ordered: &[RideDetailAggregateSample]) -> (Option<u64>, Option<u64>) {
    let mut altitude_count: usize = 0;
    let mut gain_mm: u64 = 0;
    let mut loss_mm: u64 = 0;
    let mut prev_sample: Option<&RideDetailAggregateSample> = None;
    let mut prev_altitude: Option<(u64, u32, i64)> = None;

    for sample in ordered {
        let contiguous = prev_sample.is_some_and(|prev| {
            sample.segment_id == prev.segment_id
                && sample.elapsed_ms.saturating_sub(prev.elapsed_ms) <= RIDE_DETAIL_GAP_THRESHOLD_MS
        });
        if !contiguous {
            prev_altitude = None;
        }

        if let Some(altitude_mm) = sample.altitude_mm {
            altitude_count += 1;
            let next_anchor = if let Some((last_alt_ms, prev_alt_seg, anchor_alt_mm)) =
                prev_altitude
                && sample.segment_id == prev_alt_seg
                && sample.elapsed_ms.saturating_sub(last_alt_ms) <= RIDE_DETAIL_GAP_THRESHOLD_MS
            {
                let delta = i128::from(altitude_mm) - i128::from(anchor_alt_mm);
                if delta >= ELEVATION_STEP_DEADBAND_MM {
                    gain_mm = gain_mm.saturating_add(u64::try_from(delta).unwrap_or(u64::MAX));
                    altitude_mm
                } else if delta <= -ELEVATION_STEP_DEADBAND_MM {
                    loss_mm = loss_mm.saturating_add(u64::try_from(-delta).unwrap_or(u64::MAX));
                    altitude_mm
                } else {
                    anchor_alt_mm
                }
            } else {
                altitude_mm
            };
            prev_altitude = Some((sample.elapsed_ms, sample.segment_id, next_anchor));
        }

        prev_sample = Some(sample);
    }

    if altitude_count < 2 {
        (None, None)
    } else {
        (Some(gain_mm), Some(loss_mm))
    }
}

fn compute_intensity_shares(
    ordered: &[RideDetailAggregateSample],
    max_speed_mm_per_s: Option<i32>,
) -> (u16, u16, u16, u16) {
    let total = ordered.len();
    if total == 0 {
        return (0, 0, 0, 0);
    }

    let mut counts = [0_usize; 4];
    for sample in ordered {
        match classify_speed_intensity_tier(sample.speed_mm_per_s, max_speed_mm_per_s) {
            RideSpeedIntensityTier::Cruise => counts[0] += 1,
            RideSpeedIntensityTier::Fast => counts[1] += 1,
            RideSpeedIntensityTier::Send => counts[2] += 1,
            RideSpeedIntensityTier::Unknown => counts[3] += 1,
        }
    }

    let mut shares = [0_u16; 4];
    let mut remainders = [0_usize; 4];
    let mut sum_shares: u16 = 0;

    for idx in 0..4 {
        let numerator = counts[idx].saturating_mul(1_000);
        let base = u16::try_from(numerator / total).unwrap_or(1_000);
        shares[idx] = base;
        remainders[idx] = numerator % total;
        sum_shares = sum_shares.saturating_add(base);
    }

    let mut leftover = 1_000_u16.saturating_sub(sum_shares);
    while leftover > 0 {
        let mut best_idx = 0_usize;
        for idx in 1..4 {
            if remainders[idx] > remainders[best_idx] {
                best_idx = idx;
            }
        }
        shares[best_idx] = shares[best_idx].saturating_add(1);
        remainders[best_idx] = 0;
        leftover -= 1;
    }

    (shares[0], shares[1], shares[2], shares[3])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ride_replay_clock_tracks_play_pause_seek_and_rate_changes() {
        let mut clock = RideReplayClock::new(10_000);
        assert_eq!(
            clock.tick(100),
            RideReplayState {
                elapsed_ms: 0,
                playing: false,
                rate: RideReplayRate::Normal
            }
        );
        assert!(clock.play(100).playing);
        assert_eq!(clock.set_rate(RideReplayRate::Double, 600).elapsed_ms, 500);
        assert_eq!(clock.tick(1_100).elapsed_ms, 1_500);
        assert_eq!(clock.pause(1_350).elapsed_ms, 2_000);
        assert_eq!(
            clock.seek(10_001, 1_400),
            RideReplayState {
                elapsed_ms: 10_000,
                playing: false,
                rate: RideReplayRate::Double
            }
        );
        let restarted = clock.play(1_500);
        assert_eq!(restarted.elapsed_ms, 0);
        assert!(restarted.playing);
    }

    #[test]
    fn ride_replay_clock_avoids_fractional_drift_and_ignores_regressed_time() {
        let mut clock = RideReplayClock::new(100);
        clock.set_rate(RideReplayRate::Half, 0);
        clock.play(10);
        clock.tick(11);
        assert_eq!(clock.tick(12).elapsed_ms, 1);
        assert_eq!(clock.tick(5).elapsed_ms, 1);
        assert_eq!(clock.tick(14).elapsed_ms, 2);
    }

    #[test]
    fn ride_replay_clock_ticks_from_one_anchor_and_reanchors_rate_changes() {
        let mut clock = RideReplayClock::new(1_000);
        clock.play(0);
        assert_eq!(clock.tick(100).elapsed_ms, 100);
        assert_eq!(clock.tick(200).elapsed_ms, 200);
        assert_eq!(clock.tick(200).elapsed_ms, 200);
        assert_eq!(clock.tick(150).elapsed_ms, 200);
        assert_eq!(clock.tick(300).elapsed_ms, 300);
        assert_eq!(clock.set_rate(RideReplayRate::Half, 300).elapsed_ms, 300);
        assert_eq!(clock.tick(301).elapsed_ms, 300);
        assert_eq!(clock.tick(302).elapsed_ms, 301);
        assert_eq!(clock.set_rate(RideReplayRate::Double, 302).elapsed_ms, 301);
        assert_eq!(clock.tick(303).elapsed_ms, 303);
        assert_eq!(clock.pause(250).elapsed_ms, 303);
        assert_eq!(clock.play(350).elapsed_ms, 303);
        assert_eq!(clock.tick(351).elapsed_ms, 305);
    }

    #[test]
    fn ride_replay_clock_clamps_at_end_and_zero_duration_stays_paused() {
        let mut clock = RideReplayClock::new(2);
        clock.play(u64::MAX - 2);
        assert_eq!(
            clock.tick(u64::MAX),
            RideReplayState {
                elapsed_ms: 2,
                playing: false,
                rate: RideReplayRate::Normal
            }
        );

        let mut empty = RideReplayClock::new(0);
        assert_eq!(
            empty.play(42),
            RideReplayState {
                elapsed_ms: 0,
                playing: false,
                rate: RideReplayRate::Normal
            }
        );
    }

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

    #[test]
    fn weekly_series_returns_8_buckets_and_enforces_window_boundaries() {
        let now = 1_800_000_000_000_u64;
        let items = [
            // Exactly at window start (56 days ago): included in bucket 0.
            RideHistoryRollupItem {
                started_at_ms: now - FIFTY_SIX_DAYS_MS,
                distance_mm: 1_000_000,
                duration_ms: 100_000,
                max_speed_mm_per_s: Some(8_000),
            },
            // Just before window start: excluded.
            RideHistoryRollupItem {
                started_at_ms: now - FIFTY_SIX_DAYS_MS - 1,
                distance_mm: 9_000_000,
                duration_ms: 900_000,
                max_speed_mm_per_s: None,
            },
            // Bucket 6 boundary (just before bucket 7 starts).
            RideHistoryRollupItem {
                started_at_ms: now - SEVEN_DAYS_MS - 1,
                distance_mm: 2_500_000,
                duration_ms: 250_000,
                max_speed_mm_per_s: None,
            },
            // Bucket 7 start (inclusive).
            RideHistoryRollupItem {
                started_at_ms: now - SEVEN_DAYS_MS,
                distance_mm: 3_000_000,
                duration_ms: 300_000,
                max_speed_mm_per_s: None,
            },
            // Exact now (inclusive in bucket 7).
            RideHistoryRollupItem {
                started_at_ms: now,
                distance_mm: 4_000_000,
                duration_ms: 400_000,
                max_speed_mm_per_s: None,
            },
            // Future ride after now: excluded.
            RideHistoryRollupItem {
                started_at_ms: now + 1,
                distance_mm: 8_000_000,
                duration_ms: 800_000,
                max_speed_mm_per_s: None,
            },
        ];

        let buckets = compute_weekly_ride_series(now, &items);
        assert_eq!(buckets.len(), 8);
        assert_eq!(buckets[0].week_index, 0);
        assert_eq!(buckets[0].week_start_ms, now - FIFTY_SIX_DAYS_MS);
        assert_eq!(buckets[0].ride_count, 1);
        assert_eq!(buckets[0].total_distance_mm, 1_000_000);

        assert_eq!(buckets[6].ride_count, 1);
        assert_eq!(buckets[6].total_distance_mm, 2_500_000);

        assert_eq!(buckets[7].week_index, 7);
        assert_eq!(buckets[7].week_start_ms, now - SEVEN_DAYS_MS);
        assert_eq!(buckets[7].week_end_ms, now);
        assert_eq!(buckets[7].ride_count, 2);
        assert_eq!(buckets[7].total_distance_mm, 7_000_000);
        assert_eq!(buckets[7].total_duration_ms, 700_000);

        // Saturating subtraction safety when now < 56d.
        let early = compute_weekly_ride_series(
            5_000,
            &[RideHistoryRollupItem {
                started_at_ms: 2_500,
                distance_mm: 1_500,
                duration_ms: 500,
                max_speed_mm_per_s: None,
            }],
        );
        assert_eq!(early.len(), 8);
        assert_eq!(early[0].ride_count, 1);
        assert_eq!(early[7].week_end_ms, 5_000);
    }

    #[test]
    fn personal_records_enforce_non_zero_truthfulness_filtering_and_first_wins_ties() {
        let candidates = [
            RideHistoryRecordCandidate {
                ride_id: "zero-ride".to_owned(),
                vehicle_kind: Some(VehicleKind::ElectricUnicycle),
                distance_mm: 0,
                max_speed_mm_per_s: Some(0),
                elevation_gain_mm: Some(0),
            },
            RideHistoryRecordCandidate {
                ride_id: "euc-a".to_owned(),
                vehicle_kind: Some(VehicleKind::ElectricUnicycle),
                distance_mm: 25_000_000,
                max_speed_mm_per_s: Some(-16_000),
                elevation_gain_mm: Some(320_000),
            },
            // Exact tie on all metrics -> first-wins keeps euc-a.
            RideHistoryRecordCandidate {
                ride_id: "euc-b-tie".to_owned(),
                vehicle_kind: Some(VehicleKind::ElectricUnicycle),
                distance_mm: 25_000_000,
                max_speed_mm_per_s: Some(16_000),
                elevation_gain_mm: Some(320_000),
            },
            RideHistoryRecordCandidate {
                ride_id: "onewheel-top".to_owned(),
                vehicle_kind: Some(VehicleKind::Onewheel),
                distance_mm: 40_000_000,
                max_speed_mm_per_s: Some(18_000),
                elevation_gain_mm: Some(500_000),
            },
        ];

        // Zero-only ride yields all None.
        let only_zero = compute_ride_personal_records(&candidates[..1], None);
        assert_eq!(only_zero, RideHistoryPersonalRecords::default());

        // Filtered to EUC: ignores onewheel-top and keeps euc-a on ties.
        let euc_records =
            compute_ride_personal_records(&candidates, Some(VehicleKind::ElectricUnicycle));
        assert_eq!(euc_records.longest_ride_id.as_deref(), Some("euc-a"));
        assert_eq!(euc_records.longest_ride_mm, Some(25_000_000));
        assert_eq!(euc_records.fastest_ride_id.as_deref(), Some("euc-a"));
        assert_eq!(euc_records.fastest_speed_mm_per_s, Some(16_000));
        assert_eq!(euc_records.most_climb_ride_id.as_deref(), Some("euc-a"));
        assert_eq!(euc_records.most_climb_mm, Some(320_000));

        // Unfiltered picks onewheel-top.
        let all_records = compute_ride_personal_records(&candidates, None);
        assert_eq!(all_records.longest_ride_id.as_deref(), Some("onewheel-top"));
        assert_eq!(all_records.fastest_ride_id.as_deref(), Some("onewheel-top"));
        assert_eq!(
            all_records.most_climb_ride_id.as_deref(),
            Some("onewheel-top")
        );
    }

    #[test]
    fn speed_intensity_tiers_handle_relative_peak_and_fallback_thresholds() {
        assert_eq!(
            classify_speed_intensity_tier(None, Some(20_000)),
            RideSpeedIntensityTier::Unknown
        );
        // Peak >= 9_000 uses 45% / 78% of peak.
        assert_eq!(
            classify_speed_intensity_tier(Some(8_999), Some(20_000)),
            RideSpeedIntensityTier::Cruise
        );
        assert_eq!(
            classify_speed_intensity_tier(Some(9_000), Some(20_000)),
            RideSpeedIntensityTier::Fast
        );
        assert_eq!(
            classify_speed_intensity_tier(Some(15_600), Some(20_000)),
            RideSpeedIntensityTier::Send
        );
        // Peak < 9_000 uses fallback 5_500 / 10_000.
        assert_eq!(
            classify_speed_intensity_tier(Some(5_499), Some(8_999)),
            RideSpeedIntensityTier::Cruise
        );
        assert_eq!(
            classify_speed_intensity_tier(Some(5_500), Some(8_999)),
            RideSpeedIntensityTier::Fast
        );
        assert_eq!(
            classify_speed_intensity_tier(Some(10_000), None),
            RideSpeedIntensityTier::Send
        );

        let tiers =
            classify_route_intensity_tiers(&[None, Some(4_000), Some(12_000), Some(20_000)]);
        assert_eq!(
            tiers,
            vec![
                RideSpeedIntensityTier::Unknown,
                RideSpeedIntensityTier::Cruise,
                RideSpeedIntensityTier::Fast,
                RideSpeedIntensityTier::Send,
            ]
        );
    }

    #[test]
    fn route_thumbnail_handles_empty_degenerate_aspect_ratio_and_downsampling() {
        assert_eq!(build_route_thumbnail_polyline(&[], 32), Vec::new());

        let single = build_route_thumbnail_polyline(
            &[RouteThumbnailInputPoint {
                latitude_e7: 400_000_000,
                longitude_e7: -1_050_000_000,
                speed_mm_per_s: Some(6_000),
                segment_id: 0,
            }],
            32,
        );
        assert_eq!(single.len(), 1);
        assert_eq!(single[0].x_permille, 500);
        assert_eq!(single[0].y_permille, 500);
        assert!(!single[0].connected_to_previous);

        // North-south span: higher latitude must produce smaller y_permille.
        let vertical = build_route_thumbnail_polyline(
            &[
                RouteThumbnailInputPoint {
                    latitude_e7: 400_000_000,
                    longitude_e7: -1_050_000_000,
                    speed_mm_per_s: Some(5_000),
                    segment_id: 0,
                },
                RouteThumbnailInputPoint {
                    latitude_e7: 400_100_000,
                    longitude_e7: -1_050_000_000,
                    speed_mm_per_s: Some(11_000),
                    segment_id: 0,
                },
            ],
            16,
        );
        assert_eq!(vertical[0].x_permille, 500);
        assert_eq!(vertical[0].y_permille, 940);
        assert_eq!(vertical[1].x_permille, 500);
        assert_eq!(vertical[1].y_permille, 60);
        assert!(vertical[1].connected_to_previous);

        // Downsampling caps at 10 while keeping segment discontinuity.
        let mut dense = Vec::new();
        for idx in 0..80_i32 {
            dense.push(RouteThumbnailInputPoint {
                latitude_e7: 400_000_000 + idx * 1_000,
                longitude_e7: -1_050_000_000 + idx * 500,
                speed_mm_per_s: Some(4_000 + idx * 150),
                segment_id: u32::from(idx >= 40),
            });
        }
        let thumb = build_route_thumbnail_polyline(&dense, 10);
        assert_eq!(thumb.len(), 10);
        assert!(!thumb[0].connected_to_previous);
        assert!(
            thumb
                .iter()
                .skip(1)
                .any(|point| !point.connected_to_previous)
        );
        for point in &thumb {
            assert!((60..=940).contains(&point.x_permille));
            assert!((60..=940).contains(&point.y_permille));
        }
    }

    #[test]
    fn detail_aggregates_compute_peaks_held_pwm_elevation_and_exact_shares() {
        assert_eq!(
            compute_ride_detail_aggregates(&[]),
            RideDetailTelemetryAggregates::default()
        );

        let samples = [
            RideDetailAggregateSample {
                elapsed_ms: 0,
                speed_mm_per_s: Some(4_000),
                pwm_permille: Some(790),
                altitude_mm: Some(1_600_000),
                temperature_mc: Some(32_000),
                battery_percent: Some(90),
                pitch_millidegrees: Some(-1_200),
                accel_milli_g: Some(180),
                segment_id: 0,
            },
            RideDetailAggregateSample {
                elapsed_ms: 2_000,
                speed_mm_per_s: Some(12_000),
                pwm_permille: Some(830),
                altitude_mm: Some(1_602_000), // +2_000 mm (>= 1_500)
                temperature_mc: Some(39_000),
                battery_percent: Some(88),
                pitch_millidegrees: Some(3_400),
                accel_milli_g: Some(410),
                segment_id: 0,
            },
            RideDetailAggregateSample {
                elapsed_ms: 4_500,
                speed_mm_per_s: Some(16_000),
                pwm_permille: Some(860),      // max PWM = 860, band >= 810
                altitude_mm: Some(1_603_000), // +1_000 mm (< 1_500, ignored)
                temperature_mc: Some(44_500),
                battery_percent: Some(87),
                pitch_millidegrees: Some(-4_100),
                accel_milli_g: Some(520),
                segment_id: 0,
            },
            // Gap > 5_000 ms + segment change: breaks PWM hold and elevation continuity.
            RideDetailAggregateSample {
                elapsed_ms: 12_000,
                speed_mm_per_s: Some(10_000),
                pwm_permille: Some(850),
                altitude_mm: Some(1_610_000), // across gap: ignored
                temperature_mc: Some(41_000),
                battery_percent: Some(85),
                pitch_millidegrees: Some(1_000),
                accel_milli_g: Some(250),
                segment_id: 1,
            },
            RideDetailAggregateSample {
                elapsed_ms: 14_000,
                speed_mm_per_s: None,
                pwm_permille: Some(400),
                altitude_mm: Some(1_608_200), // -1_800 mm (>= 1_500 loss)
                temperature_mc: Some(40_000),
                battery_percent: Some(84),
                pitch_millidegrees: Some(500),
                accel_milli_g: Some(150),
                segment_id: 1,
            },
        ];

        let agg = compute_ride_detail_aggregates(&samples);
        assert_eq!(agg.max_speed_mm_per_s, Some(16_000));
        assert_eq!(agg.average_speed_mm_per_s, Some(10_500));
        assert_eq!(agg.max_pwm_permille, Some(860));
        assert_eq!(agg.peak_pwm_held_ms, Some(2_500));
        assert_eq!(agg.elevation_gain_mm, Some(2_000));
        assert_eq!(agg.elevation_loss_mm, Some(1_800));
        assert_eq!(agg.max_temperature_mc, Some(44_500));
        assert_eq!(agg.battery_start_percent, Some(90));
        assert_eq!(agg.battery_end_percent, Some(84));
        assert_eq!(agg.battery_used_percent, Some(6));
        assert_eq!(agg.max_pitch_millidegrees, Some(4_100));
        assert_eq!(agg.max_accel_milli_g, Some(520));
        assert_eq!(
            agg.cruise_share_permille
                + agg.fast_share_permille
                + agg.send_share_permille
                + agg.unknown_share_permille,
            1_000
        );
        assert_eq!(agg.cruise_share_permille, 200);
        assert_eq!(agg.fast_share_permille, 400);
        assert_eq!(agg.send_share_permille, 200);
        assert_eq!(agg.unknown_share_permille, 200);

        // Single altitude sample -> None for gain/loss.
        let one_alt = compute_ride_detail_aggregates(&samples[..1]);
        assert_eq!(one_alt.elevation_gain_mm, None);
        assert_eq!(one_alt.elevation_loss_mm, None);
    }

    #[test]
    fn detail_aggregates_accumulate_gradual_sub_deadband_climbs_and_descents() {
        // Nine 1 Hz steps of +600 mm (< 1,500 mm deadband per step), followed by six steps of -600 mm.
        let mut samples = Vec::new();
        for idx in 0_u64..=9 {
            samples.push(RideDetailAggregateSample {
                elapsed_ms: idx * 1_000,
                speed_mm_per_s: Some(8_000),
                pwm_permille: None,
                altitude_mm: Some(i64::try_from(idx * 600).unwrap_or(0)),
                temperature_mc: None,
                battery_percent: None,
                pitch_millidegrees: None,
                accel_milli_g: None,
                segment_id: 0,
            });
        }
        for step in 1_u64..=6 {
            samples.push(RideDetailAggregateSample {
                elapsed_ms: (9 + step) * 1_000,
                speed_mm_per_s: Some(8_000),
                pwm_permille: None,
                altitude_mm: Some(5_400 - i64::try_from(step * 600).unwrap_or(0)),
                temperature_mc: None,
                battery_percent: None,
                pitch_millidegrees: None,
                accel_milli_g: None,
                segment_id: 0,
            });
        }
        let agg = compute_ride_detail_aggregates(&samples);
        assert_eq!(agg.elevation_gain_mm, Some(5_400));
        assert_eq!(agg.elevation_loss_mm, Some(3_600));
    }

    fn video_test_timeline() -> RideDetailTimelineTrack {
        build_ride_detail_timeline(&[
            RideDetailSampleInput {
                elapsed_ms: 0,
                latitude_e7: 10,
                longitude_e7: 20,
                speed_mm_per_s: Some(1_000),
                headroom_permille: Some(500),
                battery_percent: Some(80),
                segment_id: 1,
            },
            RideDetailSampleInput {
                elapsed_ms: 1_003,
                latitude_e7: 30,
                longitude_e7: 40,
                speed_mm_per_s: Some(2_000),
                headroom_permille: None,
                battery_percent: Some(79),
                segment_id: 1,
            },
            RideDetailSampleInput {
                elapsed_ms: 8_019,
                latitude_e7: 50,
                longitude_e7: 60,
                speed_mm_per_s: None,
                headroom_permille: Some(300),
                battery_percent: None,
                segment_id: 1,
            },
        ])
    }

    #[test]
    fn video_frame_projection_uses_timestamp_floor_and_matches_manual_replay() {
        let timeline = video_test_timeline();
        for presentation_us in [0, 1_002_999, 1_003_000, 4_511_999, 8_019_000] {
            let actual = project_ride_video_frame(&timeline, presentation_us, 0).unwrap();
            let manual = project_ride_detail_cursor(&timeline, &[], presentation_us / 1_000);
            assert_eq!(actual, manual);
            assert_eq!(actual.active_listening_event_index, None);
        }
        assert_eq!(timeline.total_duration_ms, 8_019);
    }

    #[test]
    fn video_frame_projection_applies_positive_and_negative_ride_offsets() {
        let timeline = video_test_timeline();
        assert_eq!(
            project_ride_video_frame(&timeline, 0, 1_003).unwrap(),
            project_ride_detail_cursor(&timeline, &[], 1_003)
        );
        assert_eq!(
            project_ride_video_frame(&timeline, 2_004_999, -1_001).unwrap(),
            project_ride_detail_cursor(&timeline, &[], 1_003)
        );
        assert!(project_ride_video_frame(&timeline, 0, -1).is_none());
    }

    #[test]
    fn video_frame_projection_preserves_gaps_and_missing_channels() {
        let timeline = video_test_timeline();
        let in_gap = project_ride_video_frame(&timeline, 4_511_000, 0).unwrap();
        assert!(in_gap.in_gap);
        assert_eq!(in_gap.speed_mm_per_s, None);
        assert_eq!(in_gap.latitude_e7, Some(30));
        assert_eq!(in_gap.active_listening_event_index, None);

        let at_missing_channels = project_ride_video_frame(&timeline, 8_019_000, 0).unwrap();
        assert!(!at_missing_channels.in_gap);
        assert_eq!(at_missing_channels.speed_mm_per_s, None);
        assert_eq!(at_missing_channels.headroom_permille, Some(300));
        assert_eq!(at_missing_channels.battery_percent, None);
        assert_eq!(at_missing_channels.active_listening_event_index, None);
    }

    #[test]
    fn video_frame_projection_enforces_exact_bounds_and_rejects_invalid_inputs() {
        let timeline = video_test_timeline();
        assert!(project_ride_video_frame(&timeline, 8_019_000, 0).is_some());
        assert!(project_ride_video_frame(&timeline, 8_019_001, 0).is_none());
        assert!(project_ride_video_frame(&timeline, 8_020_000, 0).is_none());
        assert!(project_ride_video_frame(&timeline, 0, i64::MAX).is_none());
        assert!(project_ride_video_frame(&timeline, u64::MAX, i64::MIN).is_none());
        assert!(project_ride_video_frame(&RideDetailTimelineTrack::default(), 0, 0).is_none());

        let mut invalid = timeline;
        invalid.total_duration_ms = 8_018;
        assert!(project_ride_video_frame(&invalid, 0, 0).is_none());
    }
}
