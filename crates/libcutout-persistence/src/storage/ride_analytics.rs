use super::{
    Reply, RideDatabase, RideHistoryQuery, RideId, StorageError, history_filter_predicates,
};
use cutout_core::{
    RIDE_DETAIL_GAP_THRESHOLD_MS, RideDetailSampleInput, RideDetailTimelineTrack,
    RideHistoryPeriod, RideHistoryPeriodRollup, RideHistoryRollupItem,
    build_bounded_ride_detail_timeline, compute_ride_history_rollup,
};
use cutout_ride_maps::{
    Coordinate, LocationSample, LocationSource, WallClockUnixMilliseconds,
    distance_between_millimetres,
};
use rusqlite::{Connection, OptionalExtension, params_from_iter};

const DEFAULT_TIMELINE_MAX_POINTS: u32 = 600;
/// Maximum allowed discrepancy between `(first_mono - created_mono)` and
/// `(first_wall - created_wall)` when anchoring monotonic route points to the ride's
/// wall-clock creation timestamp. Exceeding this indicates a reboot or clock jump between
/// ride creation and the first recorded fix.
const MAX_CLOCK_ORIGIN_DRIFT_MS: u64 = 60_000;

/// Bounded ride detail timeline paired with its canonical Unix epoch wall-clock origin.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectedRideDetailTimeline {
    /// Ordered, gap-preserving ride detail timeline track.
    pub timeline: RideDetailTimelineTrack,
    /// Canonical Unix epoch millisecond origin aligned with `elapsed_ms == 0`.
    pub origin_wall_clock_ms: u64,
}

pub(super) enum Command {
    HistoryRollup {
        period: RideHistoryPeriod,
        now_wall_clock_ms: u64,
        query: RideHistoryQuery,
        reply: Reply<RideHistoryPeriodRollup>,
    },
    ProjectDetailTimeline {
        ride_id: RideId,
        max_points: u32,
        reply: Reply<ProjectedRideDetailTimeline>,
    },
}

impl RideDatabase {
    /// Computes an exact ride history rollup across all matching stored rides in a single
    /// atomic `SQLite` read transaction, independent of UI list pagination.
    ///
    /// `period` overrides `query.created_after_ms` (setting a 7-day or 30-day cutoff relative
    /// to `now_wall_clock_ms`, or clearing it for [`RideHistoryPeriod::AllTime`]).
    ///
    /// # Errors
    /// Returns [`StorageError`] when the `SQLite` read transaction fails.
    pub fn ride_history_rollup(
        &self,
        period: RideHistoryPeriod,
        now_wall_clock_ms: u64,
        query: RideHistoryQuery,
    ) -> Result<RideHistoryPeriodRollup, StorageError> {
        self.request(|reply| {
            super::Command::RideAnalytics(Command::HistoryRollup {
                period,
                now_wall_clock_ms,
                query,
                reply,
            })
        })
    }

    /// Reads the ride header and all stored route points for `ride_id` inside one atomic
    /// `SQLite` read transaction and builds a bounded, gap-preserving ride detail timeline.
    ///
    /// Returns an empty timeline with `origin_wall_clock_ms == 0` when the ride does not exist.
    ///
    /// # Errors
    /// Returns [`StorageError`] when the `SQLite` read transaction fails or stored data is corrupt.
    pub fn project_ride_detail_timeline(
        &self,
        ride_id: RideId,
        max_points: u32,
    ) -> Result<ProjectedRideDetailTimeline, StorageError> {
        self.request(|reply| {
            super::Command::RideAnalytics(Command::ProjectDetailTimeline {
                ride_id,
                max_points,
                reply,
            })
        })
    }
}

pub(super) fn dispatch(connection: &mut Connection, command: Command) {
    match command {
        Command::HistoryRollup {
            period,
            now_wall_clock_ms,
            query,
            reply,
        } => {
            let _ = reply.send(ride_history_rollup(
                connection,
                period,
                now_wall_clock_ms,
                query,
            ));
        }
        Command::ProjectDetailTimeline {
            ride_id,
            max_points,
            reply,
        } => {
            let _ = reply.send(project_ride_detail_timeline(
                connection, ride_id, max_points,
            ));
        }
    }
}

fn ride_history_rollup(
    connection: &mut Connection,
    period: RideHistoryPeriod,
    now_wall_clock_ms: u64,
    mut query: RideHistoryQuery,
) -> Result<RideHistoryPeriodRollup, StorageError> {
    query.created_after_ms = period
        .cutoff_ms(now_wall_clock_ms)
        .map(WallClockUnixMilliseconds::new);

    let tx = connection.transaction()?;
    let (filters_sql, parameters) = history_filter_predicates(&query, 1);
    let sql = format!(
        "SELECT rides.created_at_ms,
                rides.distance_mm,
                CASE
                    WHEN rides.state IN ('stopped', 'interrupted', 'saved', 'discarded')
                        THEN rides.completed_duration_ms
                    WHEN rides.monotonic_created_at_ms IS NOT NULL
                        AND rides.monotonic_last_event_ms IS NOT NULL
                        THEN MAX(0, rides.monotonic_last_event_ms - rides.monotonic_created_at_ms
                            - rides.paused_duration_ms
                            - CASE WHEN rides.state = 'paused' AND rides.paused_at_ms IS NOT NULL
                                THEN rides.monotonic_last_event_ms - rides.paused_at_ms ELSE 0 END)
                    WHEN (SELECT MAX(monotonic_ms) FROM ride_points WHERE ride_id = rides.id) IS NULL
                        OR (rides.monotonic_created_at_ms IS NOT NULL
                            AND (SELECT MAX(monotonic_ms) FROM ride_points WHERE ride_id = rides.id)
                                < rides.monotonic_created_at_ms)
                        THEN 0
                    WHEN rides.monotonic_created_at_ms IS NOT NULL
                        THEN (SELECT MAX(monotonic_ms) FROM ride_points WHERE ride_id = rides.id)
                             - rides.monotonic_created_at_ms
                    ELSE (SELECT MAX(monotonic_ms) - MIN(monotonic_ms)
                          FROM ride_points WHERE ride_id = rides.id)
                END
           FROM rides
      LEFT JOIN devices AS associated_device
             ON associated_device.platform_identifier = rides.associated_vehicle
      LEFT JOIN devices AS candidate_device
             ON candidate_device.platform_identifier = rides.candidate_vehicle
          WHERE rides.state NOT IN ('draft', 'discarded'){filters_sql}"
    );

    let mut statement = tx.prepare(&sql)?;
    let mut rows = statement.query(params_from_iter(parameters.iter()))?;
    let mut items = Vec::new();
    while let Some(row) = rows.next()? {
        let started_at_ms = non_negative_u64(row.get::<_, i64>(0)?, "ride created_at_ms")?;
        let distance_mm = non_negative_u64(row.get::<_, i64>(1)?, "ride distance_mm")?;
        let duration_ms = non_negative_u64(row.get::<_, i64>(2)?, "ride duration_ms")?;
        items.push(RideHistoryRollupItem {
            started_at_ms,
            distance_mm,
            duration_ms,
            max_speed_mm_per_s: None,
        });
    }
    drop(rows);
    drop(statement);
    tx.commit()?;

    Ok(compute_ride_history_rollup(
        period,
        now_wall_clock_ms,
        &items,
    ))
}

#[derive(Clone, Copy)]
struct RideClockHeader {
    created_at_ms: u64,
    monotonic_created_at_ms: Option<u64>,
}

#[derive(Clone, Copy)]
struct RawTimelinePoint {
    segment_id: u32,
    monotonic_ms: u64,
    wall_clock_ms: u64,
    latitude_e7: i32,
    longitude_e7: i32,
}

#[derive(Clone, Copy)]
enum TimelineClockOrigin {
    Monotonic { mono_origin: u64, wall_origin: u64 },
    WallClock { wall_origin: u64 },
}

impl TimelineClockOrigin {
    const fn wall_origin(self) -> u64 {
        match self {
            Self::Monotonic { wall_origin, .. } | Self::WallClock { wall_origin } => wall_origin,
        }
    }

    const fn raw_clock_ms(self, point: RawTimelinePoint) -> u64 {
        match self {
            Self::Monotonic { .. } => point.monotonic_ms,
            Self::WallClock { .. } => point.wall_clock_ms,
        }
    }

    const fn raw_elapsed_ms(self, point: RawTimelinePoint) -> u64 {
        match self {
            Self::Monotonic { mono_origin, .. } => point.monotonic_ms.saturating_sub(mono_origin),
            Self::WallClock { wall_origin } => point.wall_clock_ms.saturating_sub(wall_origin),
        }
    }
}

fn project_ride_detail_timeline(
    connection: &mut Connection,
    ride_id: RideId,
    max_points: u32,
) -> Result<ProjectedRideDetailTimeline, StorageError> {
    let tx = connection.transaction()?;
    let ride_key = ride_id.uuid().to_string();
    let header = tx
        .query_row(
            "SELECT created_at_ms, monotonic_created_at_ms FROM rides WHERE id = ?1",
            [&ride_key],
            |row| Ok((row.get::<_, i64>(0)?, row.get::<_, Option<i64>>(1)?)),
        )
        .optional()?;

    let Some((created_at_raw, monotonic_created_raw)) = header else {
        tx.commit()?;
        return Ok(ProjectedRideDetailTimeline {
            timeline: build_bounded_ride_detail_timeline(&[], max_points),
            origin_wall_clock_ms: 0,
        });
    };

    let ride = RideClockHeader {
        created_at_ms: non_negative_u64(created_at_raw, "ride created_at_ms")?,
        monotonic_created_at_ms: optional_non_negative_u64(
            monotonic_created_raw,
            "ride monotonic_created_at_ms",
        )?,
    };

    let mut statement = tx.prepare(
        "SELECT segment_id, monotonic_ms, wall_clock_ms, latitude_e7, longitude_e7
           FROM ride_points
          WHERE ride_id = ?1
       ORDER BY sequence ASC",
    )?;
    let mut rows = statement.query([&ride_key])?;
    let mut raw_points = Vec::new();
    while let Some(row) = rows.next()? {
        let segment_raw = non_negative_u64(row.get::<_, i64>(0)?, "route point segment_id")?;
        let monotonic_ms = non_negative_u64(row.get::<_, i64>(1)?, "route point monotonic_ms")?;
        let wall_clock_ms = non_negative_u64(row.get::<_, i64>(2)?, "route point wall_clock_ms")?;
        let latitude_e7 =
            i32::try_from(row.get::<_, i64>(3)?).map_err(|_| StorageError::InvalidStoredValue {
                field: "route point latitude_e7",
                value: "out of range".to_owned(),
            })?;
        let longitude_e7 =
            i32::try_from(row.get::<_, i64>(4)?).map_err(|_| StorageError::InvalidStoredValue {
                field: "route point longitude_e7",
                value: "out of range".to_owned(),
            })?;
        raw_points.push(RawTimelinePoint {
            segment_id: u32::try_from(segment_raw).unwrap_or(u32::MAX),
            monotonic_ms,
            wall_clock_ms,
            latitude_e7,
            longitude_e7,
        });
    }
    drop(rows);
    drop(statement);
    tx.commit()?;

    if raw_points.is_empty() {
        return Ok(ProjectedRideDetailTimeline {
            timeline: build_bounded_ride_detail_timeline(&[], max_points),
            origin_wall_clock_ms: ride.created_at_ms,
        });
    }

    let clock = select_timeline_clock(ride, &raw_points);
    let samples = build_timeline_samples(clock, &raw_points);
    let budget = if max_points == 0 {
        DEFAULT_TIMELINE_MAX_POINTS
    } else {
        max_points
    };

    Ok(ProjectedRideDetailTimeline {
        timeline: build_bounded_ride_detail_timeline(&samples, budget),
        origin_wall_clock_ms: clock.wall_origin(),
    })
}

fn select_timeline_clock(
    ride: RideClockHeader,
    raw_points: &[RawTimelinePoint],
) -> TimelineClockOrigin {
    let first = raw_points[0];
    let use_monotonic = raw_points.iter().all(|point| point.monotonic_ms > 0)
        && raw_points
            .windows(2)
            .all(|pair| pair[1].monotonic_ms >= pair[0].monotonic_ms);

    if use_monotonic {
        if let Some(created_mono) = ride.monotonic_created_at_ms
            && created_mono <= first.monotonic_ms
        {
            let delta_mono = first.monotonic_ms.saturating_sub(created_mono);
            let wall_agrees = ride.created_at_ms > 0
                && first.wall_clock_ms >= ride.created_at_ms
                && first
                    .wall_clock_ms
                    .saturating_sub(ride.created_at_ms)
                    .abs_diff(delta_mono)
                    <= MAX_CLOCK_ORIGIN_DRIFT_MS;
            if wall_agrees {
                return TimelineClockOrigin::Monotonic {
                    mono_origin: created_mono,
                    wall_origin: ride.created_at_ms,
                };
            }
            if ride.created_at_ms == 0 && first.wall_clock_ms > 0 {
                return TimelineClockOrigin::Monotonic {
                    mono_origin: created_mono,
                    wall_origin: first.wall_clock_ms.saturating_sub(delta_mono),
                };
            }
        }
        let wall_origin = if first.wall_clock_ms > 0 {
            first.wall_clock_ms
        } else {
            ride.created_at_ms
        };
        return TimelineClockOrigin::Monotonic {
            mono_origin: first.monotonic_ms,
            wall_origin,
        };
    }

    let wall_origin = if ride.created_at_ms > 0 && ride.created_at_ms <= first.wall_clock_ms {
        ride.created_at_ms
    } else if first.wall_clock_ms > 0 {
        first.wall_clock_ms
    } else {
        ride.created_at_ms
    };
    TimelineClockOrigin::WallClock { wall_origin }
}

fn build_timeline_samples(
    clock: TimelineClockOrigin,
    raw_points: &[RawTimelinePoint],
) -> Vec<RideDetailSampleInput> {
    let mut samples = Vec::with_capacity(raw_points.len());
    let mut previous: Option<(RawTimelinePoint, u64, u64)> = None;
    let mut last_elapsed_ms: Option<u64> = None;

    for &point in raw_points {
        let raw_clock_ms = clock.raw_clock_ms(point);
        let raw_elapsed_ms = clock.raw_elapsed_ms(point);
        let was_clamped = last_elapsed_ms.is_some_and(|prev| raw_elapsed_ms < prev);
        let elapsed_ms = last_elapsed_ms.map_or(raw_elapsed_ms, |prev| raw_elapsed_ms.max(prev));
        last_elapsed_ms = Some(elapsed_ms);

        // Keep speed timing separate from the clamped timeline clock: only compute segment
        // speed when both the raw clock and timeline elapsed position advance strictly forward.
        let speed_mm_per_s = if was_clamped {
            None
        } else {
            previous.and_then(|(prev_point, prev_raw_clock, prev_elapsed)| {
                if elapsed_ms <= prev_elapsed || raw_clock_ms <= prev_raw_clock {
                    return None;
                }
                segment_speed_mm_per_s(prev_point, point, raw_clock_ms - prev_raw_clock)
            })
        };

        samples.push(RideDetailSampleInput {
            elapsed_ms,
            latitude_e7: point.latitude_e7,
            longitude_e7: point.longitude_e7,
            speed_mm_per_s,
            headroom_permille: None,
            battery_percent: None,
            segment_id: point.segment_id,
        });
        previous = Some((point, raw_clock_ms, elapsed_ms));
    }

    samples
}

fn segment_speed_mm_per_s(
    prev: RawTimelinePoint,
    curr: RawTimelinePoint,
    dt_ms: u64,
) -> Option<i32> {
    if prev.segment_id != curr.segment_id || dt_ms == 0 || dt_ms > RIDE_DETAIL_GAP_THRESHOLD_MS {
        return None;
    }
    let first = location_sample_for_distance(prev)?;
    let second = location_sample_for_distance(curr)?;
    let dist_mm = distance_between_millimetres(first, second);
    let rounded_mm_per_s = (u128::from(dist_mm)
        .saturating_mul(1_000)
        .saturating_add(u128::from(dt_ms) / 2))
        / u128::from(dt_ms);
    i32::try_from(rounded_mm_per_s).ok()
}

fn location_sample_for_distance(point: RawTimelinePoint) -> Option<LocationSample> {
    let coordinate = Coordinate::from_fixed_parts(point.latitude_e7, point.longitude_e7).ok()?;
    Some(LocationSample::new(
        coordinate,
        point.monotonic_ms,
        point.wall_clock_ms,
        None,
        LocationSource::Live,
    ))
}

fn non_negative_u64(value: i64, field: &'static str) -> Result<u64, StorageError> {
    u64::try_from(value).map_err(|_| StorageError::InvalidStoredValue {
        field,
        value: value.to_string(),
    })
}

fn optional_non_negative_u64(
    value: Option<i64>,
    field: &'static str,
) -> Result<Option<u64>, StorageError> {
    value.map(|raw| non_negative_u64(raw, field)).transpose()
}
