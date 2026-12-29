use std::collections::HashSet;

use super::{
    QueryLimit, RIDE_DURATION_MS_SQL, Reply, RideCursor, RideDatabase, RideHistoryQuery,
    RideHistoryVehicleOption, RideId, RidePage, StorageError, history_filter_predicates,
    list_ride_history_vehicle_options, list_rides,
};
use cutout_core::{
    RIDE_DETAIL_GAP_THRESHOLD_MS, RideDetailAggregateSample, RideDetailSampleInput,
    RideDetailTelemetryAggregates, RideDetailTimelineTrack, RideHistoryPeriod,
    RideHistoryPeriodRollup, RideHistoryPersonalRecords, RideHistoryRecordCandidate,
    RideHistoryRollupItem, RideHistoryWeeklyBucket, RideMeasurementsReport,
    RouteThumbnailInputPoint, RouteThumbnailPoint, analyze_ride_measurements,
    build_bounded_ride_detail_timeline, build_route_thumbnail_polyline,
    compute_ride_detail_aggregates, compute_ride_history_rollup, compute_ride_personal_records,
    compute_weekly_ride_series,
};
use cutout_ride_maps::{
    Coordinate, LocationSample, LocationSource, WallClockUnixMilliseconds,
    distance_between_millimetres,
};
use rusqlite::{Connection, OptionalExtension, params_from_iter, types::Value};

const DEFAULT_TIMELINE_MAX_POINTS: u32 = 600;
const DEFAULT_THUMBNAIL_MAX_POINTS: u32 = 32;
const MAX_THUMBNAIL_BATCH_RIDES: usize = 64;
const FIFTY_SIX_DAYS_MS: u64 = 56 * 24 * 60 * 60 * 1_000;
/// Maximum allowed discrepancy between `(first_mono - created_mono)` and
/// `(first_wall - created_wall)` when anchoring monotonic route points to the ride's
/// wall-clock creation timestamp. Exceeding this indicates a reboot or clock jump between
/// ride creation and the first recorded fix.
const MAX_CLOCK_ORIGIN_DRIFT_MS: u64 = 60_000;

/// Bounded ride detail timeline paired with its canonical Unix epoch wall-clock origin,
/// pre-thinning telemetry aggregates, and full-stream energy/peak measurement analytics.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectedRideDetailTimeline {
    /// Ordered, gap-preserving ride detail timeline track.
    pub timeline: RideDetailTimelineTrack,
    /// Canonical Unix epoch millisecond origin aligned with `elapsed_ms == 0`.
    pub origin_wall_clock_ms: u64,
    /// Exact telemetry aggregates computed on all stored points before timeline thinning.
    pub aggregates: RideDetailTelemetryAggregates,
    /// Full-stream energy accounting and timestamped peaks reconstructed before thinning.
    pub measurements: RideMeasurementsReport,
}

/// Exact `SQLite`-computed 8-week series and full-scope personal records for a history query.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RideHistoryAnalyticsSnapshot {
    /// Trailing 8-week buckets spanning `[now - 56d, now]` across all matching rides.
    pub weekly_buckets: Vec<RideHistoryWeeklyBucket>,
    /// Full-scope personal records across all rides matching the active filter.
    pub personal_records: RideHistoryPersonalRecords,
}

/// Bounded, speed-colored route thumbnail projected for one stored ride.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RideRouteThumbnail {
    /// Identifier of the projected ride.
    pub ride_id: RideId,
    /// Normalized `0..=1_000` permille vertices with speed intensity tiers.
    pub points: Vec<RouteThumbnailPoint>,
}

/// Consistent list, filters and analysis for one refresh.
#[derive(Debug)]
pub struct RideHistorySnapshot {
    /// Bounded page honoring the active filters.
    pub page: RidePage,
    /// All available history filters, including vehicles outside the page.
    pub vehicles: Vec<RideHistoryVehicleOption>,
    /// Trailing seven days, independent of the selected week.
    pub last_7_days: RideHistoryPeriodRollup,
    /// Trailing thirty days, independent of the selected week.
    pub last_30_days: RideHistoryPeriodRollup,
    /// Full history for the selected vehicle and search.
    pub all_time: RideHistoryPeriodRollup,
    /// Chart and personal records.
    pub analytics: RideHistoryAnalyticsSnapshot,
}

pub(super) enum Command {
    Snapshot {
        cursor: Option<RideCursor>,
        limit: QueryLimit,
        now: u64,
        query: RideHistoryQuery,
        reply: Reply<RideHistorySnapshot>,
    },
    HistoryRollup {
        period: RideHistoryPeriod,
        now_wall_clock_ms: u64,
        query: RideHistoryQuery,
        reply: Reply<RideHistoryPeriodRollup>,
    },
    HistoryAnalytics {
        now_wall_clock_ms: u64,
        query: RideHistoryQuery,
        reply: Reply<RideHistoryAnalyticsSnapshot>,
    },
    ProjectDetailTimeline {
        ride_id: RideId,
        max_points: u32,
        reply: Reply<ProjectedRideDetailTimeline>,
    },
    ProjectRideMeasurements {
        ride_id: RideId,
        reply: Reply<RideMeasurementsReport>,
    },
    ProjectRouteThumbnails {
        ride_ids: Vec<RideId>,
        max_points_per_ride: u32,
        reply: Reply<Vec<RideRouteThumbnail>>,
    },
}

impl RideDatabase {
    /// Read the list and its analysis in one database transaction.
    ///
    /// # Errors
    /// Returns a storage error if any part of the snapshot cannot be read.
    pub fn ride_history_snapshot(
        &self,
        cursor: Option<RideCursor>,
        limit: QueryLimit,
        now: u64,
        query: RideHistoryQuery,
    ) -> Result<RideHistorySnapshot, StorageError> {
        self.request(|reply| {
            super::Command::RideAnalytics(Command::Snapshot {
                cursor,
                limit,
                now,
                query,
                reply,
            })
        })
    }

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

    /// Computes exact 8-week ride buckets (ignoring `query.created_after_ms`) and full-scope
    /// personal records (honoring `query`) across all matching stored rides in one atomic
    /// `SQLite` read transaction, without client pagination caps.
    ///
    /// # Errors
    /// Returns [`StorageError`] when the `SQLite` read transaction fails.
    pub fn ride_history_analytics(
        &self,
        now_wall_clock_ms: u64,
        query: RideHistoryQuery,
    ) -> Result<RideHistoryAnalyticsSnapshot, StorageError> {
        self.request(|reply| {
            super::Command::RideAnalytics(Command::HistoryAnalytics {
                now_wall_clock_ms,
                query,
                reply,
            })
        })
    }

    /// Reads the ride header and all stored route points for `ride_id` inside one atomic
    /// `SQLite` read transaction, computes exact pre-thinning telemetry aggregates, and builds
    /// a bounded, gap-preserving ride detail timeline.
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

    /// Reconstructs measured energy and timestamped peaks across all stored vehicle/battery
    /// observations for `ride_id` inside one atomic `SQLite` read transaction.
    ///
    /// Returns default empty measurements for older GPS-only rides or discarded rides.
    ///
    /// # Errors
    /// Returns [`StorageError`] when the `SQLite` read transaction or row decoding fails.
    pub fn project_ride_measurements(
        &self,
        ride_id: RideId,
    ) -> Result<RideMeasurementsReport, StorageError> {
        self.request(|reply| {
            super::Command::RideAnalytics(Command::ProjectRideMeasurements { ride_id, reply })
        })
    }

    /// Projects speed-colored, bounded route thumbnails for up to 64 stored rides in one atomic
    /// `SQLite` read transaction.
    ///
    /// # Errors
    /// Returns [`StorageError`] when the `SQLite` read transaction fails or stored data is corrupt.
    pub fn project_route_thumbnails(
        &self,
        ride_ids: Vec<RideId>,
        max_points_per_ride: u32,
    ) -> Result<Vec<RideRouteThumbnail>, StorageError> {
        self.request(|reply| {
            super::Command::RideAnalytics(Command::ProjectRouteThumbnails {
                ride_ids,
                max_points_per_ride,
                reply,
            })
        })
    }
}

pub(super) fn dispatch(connection: &mut Connection, command: Command) {
    match command {
        Command::Snapshot {
            cursor,
            limit,
            now,
            query,
            reply,
        } => {
            let _ = reply.send(history_snapshot(connection, cursor, limit, now, &query));
        }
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
        Command::HistoryAnalytics {
            now_wall_clock_ms,
            query,
            reply,
        } => {
            let _ = reply.send(ride_history_analytics(
                connection,
                now_wall_clock_ms,
                &query,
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
        Command::ProjectRideMeasurements { ride_id, reply } => {
            let _ = reply.send(project_ride_measurements(connection, ride_id));
        }
        Command::ProjectRouteThumbnails {
            ride_ids,
            max_points_per_ride,
            reply,
        } => {
            let _ = reply.send(project_route_thumbnails(
                connection,
                &ride_ids,
                max_points_per_ride,
            ));
        }
    }
}

fn history_snapshot(
    connection: &mut Connection,
    cursor: Option<RideCursor>,
    limit: QueryLimit,
    now: u64,
    query: &RideHistoryQuery,
) -> Result<RideHistorySnapshot, StorageError> {
    let tx = connection.transaction()?;
    let page = list_rides(&tx, cursor, limit, query)?;
    let vehicles = list_ride_history_vehicle_options(&tx)?;
    let items = rollup_items(&tx, RideHistoryPeriod::AllTime, now, query.clone())?;
    let analytics = read_analytics(&tx, now, query)?;
    tx.commit()?;
    let rollup = |period| compute_ride_history_rollup(period, now, &items);
    Ok(RideHistorySnapshot {
        page,
        vehicles,
        analytics,
        last_7_days: rollup(RideHistoryPeriod::Last7Days),
        last_30_days: rollup(RideHistoryPeriod::Last30Days),
        all_time: rollup(RideHistoryPeriod::AllTime),
    })
}

fn ride_history_rollup(
    connection: &mut Connection,
    period: RideHistoryPeriod,
    now_wall_clock_ms: u64,
    query: RideHistoryQuery,
) -> Result<RideHistoryPeriodRollup, StorageError> {
    let tx = connection.transaction()?;
    let items = rollup_items(&tx, period, now_wall_clock_ms, query)?;
    tx.commit()?;
    Ok(compute_ride_history_rollup(
        period,
        now_wall_clock_ms,
        &items,
    ))
}

fn rollup_items(
    tx: &Connection,
    period: RideHistoryPeriod,
    now_wall_clock_ms: u64,
    mut query: RideHistoryQuery,
) -> Result<Vec<RideHistoryRollupItem>, StorageError> {
    query.created_after_ms = period
        .cutoff_ms(now_wall_clock_ms)
        .map(WallClockUnixMilliseconds::new);
    query.created_before_exclusive_ms = None;

    let (filters_sql, parameters) = history_filter_predicates(&query, 1);
    let sql = format!(
        "SELECT rides.created_at_ms,
                rides.distance_mm,
                {RIDE_DURATION_MS_SQL}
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
    Ok(items)
}

fn ride_history_analytics(
    connection: &mut Connection,
    now_wall_clock_ms: u64,
    query: &RideHistoryQuery,
) -> Result<RideHistoryAnalyticsSnapshot, StorageError> {
    let tx = connection.transaction()?;
    let result = read_analytics(&tx, now_wall_clock_ms, query)?;
    tx.commit()?;
    Ok(result)
}

fn read_analytics(
    tx: &Connection,
    now_wall_clock_ms: u64,
    query: &RideHistoryQuery,
) -> Result<RideHistoryAnalyticsSnapshot, StorageError> {
    // 1. Exact 8-week series spanning [now - 56d, now] (ignoring `query.created_after_ms` and
    // `query.created_before_exclusive_ms` so the 8-week chart stays intact while filtering by
    // 30D or a selected week bucket).
    let mut weekly_query = query.clone();
    weekly_query.created_after_ms = Some(WallClockUnixMilliseconds::new(
        now_wall_clock_ms.saturating_sub(FIFTY_SIX_DAYS_MS),
    ));
    weekly_query.created_before_exclusive_ms = None;
    let (weekly_filters_sql, mut weekly_parameters) = history_filter_predicates(&weekly_query, 1);
    let now_param_idx = 1 + weekly_parameters.len();
    weekly_parameters.push(Value::Integer(
        i64::try_from(now_wall_clock_ms).unwrap_or(i64::MAX),
    ));
    let weekly_sql = format!(
        "SELECT rides.created_at_ms,
                rides.distance_mm,
                {RIDE_DURATION_MS_SQL}
           FROM rides
      LEFT JOIN devices AS associated_device
             ON associated_device.platform_identifier = rides.associated_vehicle
      LEFT JOIN devices AS candidate_device
             ON candidate_device.platform_identifier = rides.candidate_vehicle
          WHERE rides.state NOT IN ('draft', 'discarded'){weekly_filters_sql}
            AND rides.created_at_ms <= ?{now_param_idx}"
    );
    let mut weekly_items = Vec::new();
    {
        let mut statement = tx.prepare(&weekly_sql)?;
        let mut rows = statement.query(params_from_iter(weekly_parameters.iter()))?;
        while let Some(row) = rows.next()? {
            let started_at_ms = non_negative_u64(row.get::<_, i64>(0)?, "ride created_at_ms")?;
            let distance_mm = non_negative_u64(row.get::<_, i64>(1)?, "ride distance_mm")?;
            let duration_ms = non_negative_u64(row.get::<_, i64>(2)?, "ride duration_ms")?;
            weekly_items.push(RideHistoryRollupItem {
                started_at_ms,
                distance_mm,
                duration_ms,
                max_speed_mm_per_s: None,
            });
        }
    }

    // 2. Full-scope personal records honoring the active filter across all matching rides.
    let (pr_filters_sql, pr_parameters) = history_filter_predicates(query, 1);
    let records_sql = format!(
        "SELECT rides.id, rides.distance_mm, rides.created_at_ms, rides.monotonic_created_at_ms,
                rides.point_count
           FROM rides
      LEFT JOIN devices AS associated_device
             ON associated_device.platform_identifier = rides.associated_vehicle
      LEFT JOIN devices AS candidate_device
             ON candidate_device.platform_identifier = rides.candidate_vehicle
          WHERE rides.state NOT IN ('draft', 'discarded'){pr_filters_sql}
       ORDER BY rides.created_at_ms DESC, rides.id ASC"
    );
    let mut candidates = Vec::new();
    {
        let mut records = tx.prepare(&records_sql)?;
        let mut points = tx.prepare(
            "SELECT segment_id, monotonic_ms, wall_clock_ms, latitude_e7, longitude_e7
               FROM ride_points WHERE ride_id = ?1 ORDER BY sequence ASC",
        )?;
        let mut rows = records.query(params_from_iter(pr_parameters.iter()))?;
        while let Some(row) = rows.next()? {
            let ride_id = row.get::<_, String>(0)?;
            let distance_mm = non_negative_u64(row.get(1)?, "ride distance_mm")?;
            // Speed is derived from GPS, not a stored ride column. Keep at most one
            // route in memory and use the same clock and dropout rules as Ride Detail.
            let max_speed_mm_per_s = if row.get::<_, i64>(4)? >= 2 {
                let header = RideClockHeader {
                    created_at_ms: non_negative_u64(row.get(2)?, "ride created_at_ms")?,
                    monotonic_created_at_ms: optional_non_negative_u64(
                        row.get(3)?,
                        "ride monotonic_created_at_ms",
                    )?,
                };
                let raw = load_raw_timeline_points(&mut points, &ride_id)?;
                raw.split_first().and_then(|(&first, rest)| {
                    let clock = select_timeline_clock(header, first, rest);
                    timeline_samples(clock, &raw)
                        .filter_map(|sample| sample.speed_mm_per_s)
                        .max()
                })
            } else {
                None
            };
            candidates.push(RideHistoryRecordCandidate {
                ride_id,
                vehicle_kind: None,
                distance_mm,
                max_speed_mm_per_s,
                elevation_gain_mm: None,
            });
        }
    }

    let weekly_buckets = compute_weekly_ride_series(now_wall_clock_ms, &weekly_items);
    let personal_records = compute_ride_personal_records(&candidates, None);

    Ok(RideHistoryAnalyticsSnapshot {
        weekly_buckets,
        personal_records,
    })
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

    const fn raw_elapsed_ms_pair(self, monotonic_ms: u64, wall_clock_ms: u64) -> u64 {
        match self {
            Self::Monotonic { mono_origin, .. } => monotonic_ms.saturating_sub(mono_origin),
            Self::WallClock { wall_origin } => wall_clock_ms.saturating_sub(wall_origin),
        }
    }

    const fn raw_elapsed_ms(self, point: RawTimelinePoint) -> u64 {
        self.raw_elapsed_ms_pair(point.monotonic_ms, point.wall_clock_ms)
    }
}

fn project_ride_measurements(
    connection: &mut Connection,
    ride_id: RideId,
) -> Result<RideMeasurementsReport, StorageError> {
    let tx = connection.transaction()?;
    let ride_key = ride_id.uuid().to_string();
    let header = tx
        .query_row(
            "SELECT created_at_ms, monotonic_created_at_ms
               FROM rides
              WHERE id = ?1
                AND state NOT IN ('draft', 'discarded')",
            [&ride_key],
            |row| Ok((row.get::<_, i64>(0)?, row.get::<_, Option<i64>>(1)?)),
        )
        .optional()?;
    let Some((created_at_raw, monotonic_created_raw)) = header else {
        tx.commit()?;
        return Ok(RideMeasurementsReport::default());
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
    let raw_points = load_raw_timeline_points(&mut statement, &ride_key)?;
    drop(statement);
    let raw_measurements = super::ride_measurements::load_samples(&tx, &ride_key)?;
    tx.commit()?;

    let clock = select_combined_clock(ride, &raw_points, &raw_measurements);
    Ok(reconstruct_measurements_report(clock, &raw_measurements))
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
            "SELECT created_at_ms, monotonic_created_at_ms
               FROM rides
              WHERE id = ?1
                AND state NOT IN ('draft', 'discarded')",
            [&ride_key],
            |row| Ok((row.get::<_, i64>(0)?, row.get::<_, Option<i64>>(1)?)),
        )
        .optional()?;

    let Some((created_at_raw, monotonic_created_raw)) = header else {
        tx.commit()?;
        return Ok(ProjectedRideDetailTimeline {
            timeline: build_bounded_ride_detail_timeline(&[], max_points),
            origin_wall_clock_ms: 0,
            aggregates: RideDetailTelemetryAggregates::default(),
            measurements: RideMeasurementsReport::default(),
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
    let raw_points = load_raw_timeline_points(&mut statement, &ride_key)?;
    drop(statement);
    let raw_measurements = super::ride_measurements::load_samples(&tx, &ride_key)?;
    tx.commit()?;

    let Some(clock) = select_combined_clock(ride, &raw_points, &raw_measurements) else {
        return Ok(ProjectedRideDetailTimeline {
            timeline: build_bounded_ride_detail_timeline(&[], max_points),
            origin_wall_clock_ms: ride.created_at_ms,
            aggregates: RideDetailTelemetryAggregates::default(),
            measurements: RideMeasurementsReport::default(),
        });
    };

    let measurements = reconstruct_measurements_report(Some(clock), &raw_measurements);
    let samples: Vec<_> = timeline_samples(clock, &raw_points).collect();
    let aggregate_samples: Vec<RideDetailAggregateSample> = samples
        .iter()
        .map(|sample| RideDetailAggregateSample {
            elapsed_ms: sample.elapsed_ms,
            speed_mm_per_s: sample.speed_mm_per_s,
            pwm_permille: sample
                .headroom_permille
                .map(|headroom| 1_000_u16.saturating_sub(headroom)),
            altitude_mm: None,
            temperature_mc: None,
            battery_percent: sample.battery_percent,
            pitch_millidegrees: None,
            accel_milli_g: None,
            segment_id: sample.segment_id,
        })
        .collect();
    let mut aggregates = compute_ride_detail_aggregates(&aggregate_samples);
    enrich_aggregates_from_measurements(&mut aggregates, &raw_measurements, &measurements);
    let budget = if max_points == 0 {
        DEFAULT_TIMELINE_MAX_POINTS
    } else {
        max_points
    };

    Ok(ProjectedRideDetailTimeline {
        timeline: build_bounded_ride_detail_timeline(&samples, budget),
        origin_wall_clock_ms: clock.wall_origin(),
        aggregates,
        measurements,
    })
}

fn select_combined_clock(
    ride: RideClockHeader,
    raw_points: &[RawTimelinePoint],
    raw_measurements: &[super::ride_measurements::StoredRideTelemetrySample],
) -> Option<TimelineClockOrigin> {
    if let Some((&first, rest)) = raw_points.split_first() {
        return Some(select_timeline_clock(ride, first, rest));
    }
    let fallback: Vec<RawTimelinePoint> = raw_measurements
        .iter()
        .map(|sample| RawTimelinePoint {
            segment_id: sample.segment_id,
            monotonic_ms: sample.monotonic_ms,
            wall_clock_ms: sample.wall_clock_ms,
            latitude_e7: 0,
            longitude_e7: 0,
        })
        .collect();
    fallback
        .split_first()
        .map(|(&first, rest)| select_timeline_clock(ride, first, rest))
}

fn reconstruct_measurements_report(
    clock: Option<TimelineClockOrigin>,
    raw_measurements: &[super::ride_measurements::StoredRideTelemetrySample],
) -> RideMeasurementsReport {
    let Some(clock) = clock else {
        return RideMeasurementsReport::default();
    };
    if raw_measurements.is_empty() {
        return RideMeasurementsReport::default();
    }
    let mut core_samples = Vec::with_capacity(raw_measurements.len());
    let mut last_elapsed_ms: Option<u64> = None;
    for sample in raw_measurements {
        let raw_elapsed_ms = clock.raw_elapsed_ms_pair(sample.monotonic_ms, sample.wall_clock_ms);
        let elapsed_ms = last_elapsed_ms.map_or(raw_elapsed_ms, |prev| raw_elapsed_ms.max(prev));
        last_elapsed_ms = Some(elapsed_ms);
        core_samples.push(sample.to_core_sample(elapsed_ms));
    }
    analyze_ride_measurements(&core_samples)
}

fn enrich_aggregates_from_measurements(
    aggregates: &mut RideDetailTelemetryAggregates,
    raw_measurements: &[super::ride_measurements::StoredRideTelemetrySample],
    measurements: &RideMeasurementsReport,
) {
    if raw_measurements.is_empty() {
        return;
    }
    if aggregates.max_pwm_permille.is_none()
        && let Some(peak) = measurements.peaks.instantaneous_pwm_peak
    {
        aggregates.max_pwm_permille = Some(peak.value);
    }
    if aggregates.max_speed_mm_per_s.is_none()
        && let Some(peak) = measurements
            .peaks
            .corroborated_speed_peak
            .or(measurements.peaks.raw_speed_peak)
        && let Ok(speed) = i32::try_from(peak.value)
    {
        aggregates.max_speed_mm_per_s = Some(speed);
    }
    if aggregates.battery_start_percent.is_none() {
        let first_battery = raw_measurements
            .iter()
            .find_map(|sample| sample.battery_percent);
        let last_battery = raw_measurements
            .iter()
            .rev()
            .find_map(|sample| sample.battery_percent);
        aggregates.battery_start_percent = first_battery;
        aggregates.battery_end_percent = last_battery;
        if let (Some(start), Some(end)) = (first_battery, last_battery) {
            aggregates.battery_used_percent = Some(start.saturating_sub(end));
        }
    }
}

fn project_route_thumbnails(
    connection: &mut Connection,
    ride_ids: &[RideId],
    max_points_per_ride: u32,
) -> Result<Vec<RideRouteThumbnail>, StorageError> {
    if ride_ids.is_empty() {
        return Ok(Vec::new());
    }
    let max_points = if max_points_per_ride == 0 {
        DEFAULT_THUMBNAIL_MAX_POINTS
    } else {
        max_points_per_ride
    };
    let tx = connection.transaction()?;
    let mut header_stmt = tx.prepare(
        "SELECT created_at_ms, monotonic_created_at_ms
           FROM rides
          WHERE id = ?1
            AND state NOT IN ('draft', 'discarded')",
    )?;
    let mut points_stmt = tx.prepare(
        "SELECT segment_id, monotonic_ms, wall_clock_ms, latitude_e7, longitude_e7
           FROM ride_points
          WHERE ride_id = ?1
       ORDER BY sequence ASC",
    )?;

    let mut seen = HashSet::new();
    let mut thumbnails = Vec::with_capacity(ride_ids.len().min(MAX_THUMBNAIL_BATCH_RIDES));
    for &ride_id in ride_ids {
        if thumbnails.len() >= MAX_THUMBNAIL_BATCH_RIDES {
            break;
        }
        if !seen.insert(ride_id) {
            continue;
        }
        let ride_key = ride_id.uuid().to_string();
        let header = header_stmt
            .query_row([&ride_key], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, Option<i64>>(1)?))
            })
            .optional()?;
        let Some((created_at_raw, monotonic_created_raw)) = header else {
            continue;
        };
        let ride = RideClockHeader {
            created_at_ms: non_negative_u64(created_at_raw, "ride created_at_ms")?,
            monotonic_created_at_ms: optional_non_negative_u64(
                monotonic_created_raw,
                "ride monotonic_created_at_ms",
            )?,
        };
        let raw_points = load_raw_timeline_points(&mut points_stmt, &ride_key)?;
        let Some((&first, rest)) = raw_points.split_first() else {
            continue;
        };
        let clock = select_timeline_clock(ride, first, rest);
        let samples: Vec<_> = timeline_samples(clock, &raw_points).collect();
        let mut synthetic_segment_id = 0_u32;
        let mut prev_elapsed_ms: Option<u64> = None;
        let mut prev_stored_segment_id: Option<u32> = None;
        let input_points: Vec<RouteThumbnailInputPoint> = samples
            .iter()
            .map(|sample| {
                if let (Some(prev_elapsed), Some(prev_seg)) =
                    (prev_elapsed_ms, prev_stored_segment_id)
                    && (sample.segment_id != prev_seg
                        || sample.elapsed_ms.saturating_sub(prev_elapsed)
                            > RIDE_DETAIL_GAP_THRESHOLD_MS)
                {
                    synthetic_segment_id = synthetic_segment_id.saturating_add(1);
                }
                prev_elapsed_ms = Some(sample.elapsed_ms);
                prev_stored_segment_id = Some(sample.segment_id);
                RouteThumbnailInputPoint {
                    latitude_e7: sample.latitude_e7,
                    longitude_e7: sample.longitude_e7,
                    speed_mm_per_s: sample.speed_mm_per_s,
                    segment_id: synthetic_segment_id,
                }
            })
            .collect();
        let points = build_route_thumbnail_polyline(&input_points, max_points);
        if !points.is_empty() {
            thumbnails.push(RideRouteThumbnail { ride_id, points });
        }
    }
    drop(points_stmt);
    drop(header_stmt);
    tx.commit()?;
    Ok(thumbnails)
}

fn load_raw_timeline_points(
    statement: &mut rusqlite::Statement<'_>,
    ride_key: &str,
) -> Result<Vec<RawTimelinePoint>, StorageError> {
    let mut rows = statement.query([ride_key])?;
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
        let segment_id =
            u32::try_from(segment_raw).map_err(|_| StorageError::InvalidStoredValue {
                field: "route point segment_id",
                value: segment_raw.to_string(),
            })?;
        raw_points.push(RawTimelinePoint {
            segment_id,
            monotonic_ms,
            wall_clock_ms,
            latitude_e7,
            longitude_e7,
        });
    }
    Ok(raw_points)
}

fn select_timeline_clock(
    ride: RideClockHeader,
    first: RawTimelinePoint,
    rest: &[RawTimelinePoint],
) -> TimelineClockOrigin {
    let mut prev = first;
    let mut use_monotonic = first.monotonic_ms > 0;
    if use_monotonic {
        for &curr in rest {
            if curr.monotonic_ms == 0 || curr.monotonic_ms < prev.monotonic_ms {
                use_monotonic = false;
                break;
            }
            if prev.wall_clock_ms > 0 && curr.wall_clock_ms >= prev.wall_clock_ms {
                let delta_mono = curr.monotonic_ms - prev.monotonic_ms;
                let delta_wall = curr.wall_clock_ms - prev.wall_clock_ms;
                if delta_mono.abs_diff(delta_wall) > MAX_CLOCK_ORIGIN_DRIFT_MS {
                    use_monotonic = false;
                    break;
                }
            }
            prev = curr;
        }
    }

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

fn timeline_samples(
    clock: TimelineClockOrigin,
    raw_points: &[RawTimelinePoint],
) -> impl Iterator<Item = RideDetailSampleInput> + '_ {
    let mut previous: Option<(RawTimelinePoint, u64, u64)> = None;
    let mut last_elapsed_ms: Option<u64> = None;

    raw_points.iter().map(move |&point| {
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

        previous = Some((point, raw_clock_ms, elapsed_ms));
        RideDetailSampleInput {
            elapsed_ms,
            latitude_e7: point.latitude_e7,
            longitude_e7: point.longitude_e7,
            speed_mm_per_s,
            headroom_permille: None,
            battery_percent: None,
            segment_id: point.segment_id,
        }
    })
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
