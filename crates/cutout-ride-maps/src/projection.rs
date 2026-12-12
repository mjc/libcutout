use crate::{
    Coordinate, LatitudeE7, LocationSample, LongitudeE7, RideMapPoint, RideMapSegmentId,
    RidePointCount, RidePointSequence, RideSegmentStartReason, distance_between_millimetres,
};
use cutout_core::{
    RIDE_DETAIL_GAP_THRESHOLD_MS, RideSpeedIntensityTier, classify_speed_intensity_tier,
};

const MAX_SPEED_CLOCK_DRIFT_MS: u64 = 60_000;

/// Failure returned when a route projection is cancelled before completion.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum RouteProjectionError {
    /// The caller requested that the projection stop.
    #[error("route projection cancelled")]
    Cancelled,
}

/// Hard upper bound for a route projection returned to a presentation client.
pub const MAX_ROUTE_DISPLAY_POINTS: usize = 16_384;

/// A bounded camera region derived from projected WGS84 coordinates.
///
/// The region uses degrees only at the presentation boundary. Route coordinates remain fixed
/// point inside the domain, and the longitude span is the shortest interval across the
/// antimeridian when that is the smaller view.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RouteCameraRegion {
    center_latitude: LatitudeE7,
    center_longitude: LongitudeE7,
    latitude_span_e7: u64,
    longitude_span_e7: u64,
}

impl RouteCameraRegion {
    /// Returns the camera center latitude in WGS84 degrees.
    #[must_use]
    pub fn center_latitude_degrees(self) -> f64 {
        f64::from(self.center_latitude.as_i32()) / 10_000_000.0
    }

    /// Returns the camera center longitude in WGS84 degrees.
    #[must_use]
    pub fn center_longitude_degrees(self) -> f64 {
        f64::from(self.center_longitude.as_i32()) / 10_000_000.0
    }

    /// Returns the padded camera latitude span in degrees.
    #[must_use]
    pub fn latitude_span_degrees(self) -> f64 {
        span_degrees(self.latitude_span_e7)
    }

    /// Returns the padded camera longitude span in degrees.
    #[must_use]
    pub fn longitude_span_degrees(self) -> f64 {
        span_degrees(self.longitude_span_e7)
    }

    /// Returns this span centered on a different projected coordinate.
    #[must_use]
    pub fn centered_on(self, coordinate: Coordinate) -> Self {
        Self {
            center_latitude: coordinate.latitude(),
            center_longitude: coordinate.longitude(),
            ..self
        }
    }
}

/// Computes a padded camera region for a bounded set of projected coordinates.
#[must_use]
pub fn route_camera_region(
    points: impl IntoIterator<Item = Coordinate>,
) -> Option<RouteCameraRegion> {
    let mut points = points.into_iter();
    let first = points.next()?;
    let mut minimum_latitude = first.latitude_degrees();
    let mut maximum_latitude = minimum_latitude;
    let mut longitudes = vec![first.longitude_degrees()];
    for point in points {
        minimum_latitude = minimum_latitude.min(point.latitude_degrees());
        maximum_latitude = maximum_latitude.max(point.latitude_degrees());
        longitudes.push(point.longitude_degrees());
    }

    let (center_longitude, longitude_span) = shortest_longitude_interval(&longitudes);
    let center = Coordinate::from_degrees(
        f64::midpoint(minimum_latitude, maximum_latitude),
        center_longitude,
    )
    .ok()?;
    Some(RouteCameraRegion {
        center_latitude: center.latitude(),
        center_longitude: center.longitude(),
        latitude_span_e7: camera_span_e7((maximum_latitude - minimum_latitude) * 1.35),
        longitude_span_e7: camera_span_e7(longitude_span * 1.35),
    })
}

/// O(1)-memory bounds for a whole ride, accumulated in route order.
///
/// Longitude is unwrapped as each coordinate arrives so routes crossing the antimeridian keep
/// their short continuous interval without retaining every longitude.
#[derive(Clone, Copy, Debug, Default)]
pub struct RouteCameraBounds {
    minimum_latitude: Option<LatitudeE7>,
    maximum_latitude: Option<LatitudeE7>,
    minimum_longitude: Option<i64>,
    maximum_longitude: Option<i64>,
    last_longitude: Option<i64>,
}

impl RouteCameraBounds {
    /// Creates empty route bounds.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            minimum_latitude: None,
            maximum_latitude: None,
            minimum_longitude: None,
            maximum_longitude: None,
            last_longitude: None,
        }
    }

    /// Includes one coordinate after the caller applies the route's privacy policy.
    pub fn include(&mut self, coordinate: Coordinate) {
        self.minimum_latitude = Some(
            self.minimum_latitude
                .map_or(coordinate.latitude(), |value| {
                    value.min(coordinate.latitude())
                }),
        );
        self.maximum_latitude = Some(
            self.maximum_latitude
                .map_or(coordinate.latitude(), |value| {
                    value.max(coordinate.latitude())
                }),
        );

        let longitude = i64::from(coordinate.longitude().as_i32());
        let longitude = self.last_longitude.map_or(longitude, |last| {
            let delta = longitude - last;
            if delta > 1_800_000_000 {
                longitude - 3_600_000_000
            } else if delta < -1_800_000_000 {
                longitude + 3_600_000_000
            } else {
                longitude
            }
        });
        self.minimum_longitude = Some(
            self.minimum_longitude
                .map_or(longitude, |value| value.min(longitude)),
        );
        self.maximum_longitude = Some(
            self.maximum_longitude
                .map_or(longitude, |value| value.max(longitude)),
        );
        self.last_longitude = Some(longitude);
    }

    /// Applies route privacy to one coordinate before adding it to the camera bounds.
    pub fn include_with_privacy(&mut self, coordinate: Coordinate, privacy: RoutePrivacyPolicy) {
        self.include(privacy.project(coordinate).0);
    }

    /// Returns the padded whole-route camera region, or `None` when no coordinates were added.
    #[must_use]
    pub fn region(self) -> Option<RouteCameraRegion> {
        let minimum_latitude = self.minimum_latitude?.as_i32();
        let maximum_latitude = self.maximum_latitude?.as_i32();
        let minimum_longitude = self.minimum_longitude?;
        let maximum_longitude = self.maximum_longitude?;
        let center_longitude =
            normalize_longitude_e7(i64::midpoint(minimum_longitude, maximum_longitude));
        let center = Coordinate::from_fixed_parts(
            i32::try_from(i64::midpoint(
                i64::from(minimum_latitude),
                i64::from(maximum_latitude),
            ))
            .ok()?,
            center_longitude,
        )
        .ok()?;

        #[allow(clippy::cast_precision_loss)]
        Some(RouteCameraRegion {
            center_latitude: center.latitude(),
            center_longitude: center.longitude(),
            latitude_span_e7: camera_span_e7(
                f64::from(maximum_latitude - minimum_latitude) / 10_000_000.0 * 1.35,
            ),
            longitude_span_e7: camera_span_e7(
                (maximum_longitude - minimum_longitude) as f64 / 10_000_000.0 * 1.35,
            ),
        })
    }
}

#[allow(clippy::cast_possible_truncation)]
fn normalize_longitude_e7(value: i64) -> i32 {
    ((value + 1_800_000_000).rem_euclid(3_600_000_000) - 1_800_000_000) as i32
}

/// Computes a camera region from the complete canonical coordinate set after applying privacy.
///
/// This is intentionally separate from bounded display projection: a display budget may omit
/// the coordinate that establishes one of the route extrema.
#[must_use]
pub fn route_camera_region_with_privacy(
    points: impl IntoIterator<Item = Coordinate>,
    privacy: RoutePrivacyPolicy,
) -> Option<RouteCameraRegion> {
    route_camera_region(points.into_iter().map(|point| privacy.project(point).0))
}

// Camera spans are bounded by the valid WGS84 domain and a small display pad, so every value is
// below 2^53 and this conversion is exact despite the integer type being wider than f64's mantissa.
#[allow(clippy::cast_precision_loss)]
fn span_degrees(span_e7: u64) -> f64 {
    span_e7 as f64 / 10_000_000.0
}

fn camera_span_e7(span_degrees: f64) -> u64 {
    let span = span_degrees.max(0.002) * 10_000_000.0;
    debug_assert!(span.is_finite());
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    {
        span.round() as u64
    }
}

/// A non-zero bound on the number of route points returned by a projection.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct RouteDisplayBudget(usize);

impl RouteDisplayBudget {
    /// Creates a display budget within the Rust-owned projection bound.
    #[must_use]
    pub const fn new(value: usize) -> Option<Self> {
        if value == 0 || value > MAX_ROUTE_DISPLAY_POINTS {
            None
        } else {
            Some(Self(value))
        }
    }

    /// Returns the maximum number of projected points.
    #[must_use]
    pub const fn as_usize(self) -> usize {
        self.0
    }
}

/// A fixed-point grid size used to redact a route coordinate.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct RoutePrivacyGridE7(u32);

impl RoutePrivacyGridE7 {
    /// Creates a grid size that preserves valid WGS84 bounds after snapping.
    #[must_use]
    pub const fn new(value: u32) -> Option<Self> {
        if value == 0 || 900_000_000 % value != 0 {
            None
        } else {
            Some(Self(value))
        }
    }

    /// Returns the grid size in fixed-point degrees.
    #[must_use]
    pub const fn as_u32(self) -> u32 {
        self.0
    }
}

/// Privacy classification attached to an outbound route coordinate.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RoutePrivacyClass {
    /// The caller explicitly requested the exact canonical coordinate.
    Precise,
    /// The coordinate was snapped to a privacy grid before projection.
    GridRedacted,
}

/// Explicit policy for projecting canonical coordinates beyond the domain boundary.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RoutePrivacyPolicy {
    /// Preserve exact coordinates for an authorized route-detail surface.
    Precise,
    /// Snap both coordinate components down to the supplied fixed-point grid.
    Grid(RoutePrivacyGridE7),
}

impl RoutePrivacyPolicy {
    /// Creates a grid-redaction policy.
    #[must_use]
    pub const fn grid(size: RoutePrivacyGridE7) -> Self {
        Self::Grid(size)
    }

    fn project(self, coordinate: Coordinate) -> (Coordinate, RoutePrivacyClass) {
        match self {
            Self::Precise => (coordinate, RoutePrivacyClass::Precise),
            Self::Grid(grid) => {
                let latitude = snap_to_grid(
                    coordinate.latitude().as_i32(),
                    grid,
                    -900_000_000,
                    900_000_000,
                );
                let longitude = snap_to_grid(
                    coordinate.longitude().as_i32(),
                    grid,
                    -1_800_000_000,
                    1_800_000_000,
                );
                let coordinate = Coordinate::from_bounded_fixed_parts(latitude, longitude);
                (coordinate, RoutePrivacyClass::GridRedacted)
            }
        }
    }
}

/// An inclusive geographic viewport in fixed-point WGS84 degrees.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RouteViewport {
    minimum_latitude: LatitudeE7,
    maximum_latitude: LatitudeE7,
    minimum_longitude: LongitudeE7,
    maximum_longitude: LongitudeE7,
}

impl RouteViewport {
    /// Creates a viewport, rejecting inverted latitude bounds.
    ///
    /// A minimum longitude greater than the maximum denotes an antimeridian-crossing viewport.
    #[must_use]
    pub const fn new(
        minimum_latitude: LatitudeE7,
        maximum_latitude: LatitudeE7,
        minimum_longitude: LongitudeE7,
        maximum_longitude: LongitudeE7,
    ) -> Option<Self> {
        if minimum_latitude.as_i32() > maximum_latitude.as_i32() {
            None
        } else {
            Some(Self {
                minimum_latitude,
                maximum_latitude,
                minimum_longitude,
                maximum_longitude,
            })
        }
    }

    /// Returns the inclusive minimum latitude.
    #[must_use]
    pub const fn minimum_latitude(self) -> LatitudeE7 {
        self.minimum_latitude
    }

    /// Returns the inclusive maximum latitude.
    #[must_use]
    pub const fn maximum_latitude(self) -> LatitudeE7 {
        self.maximum_latitude
    }

    /// Returns the inclusive minimum longitude.
    #[must_use]
    pub const fn minimum_longitude(self) -> LongitudeE7 {
        self.minimum_longitude
    }

    /// Returns the inclusive maximum longitude.
    #[must_use]
    pub const fn maximum_longitude(self) -> LongitudeE7 {
        self.maximum_longitude
    }

    /// Returns whether the viewport crosses the antimeridian.
    #[must_use]
    pub const fn crosses_antimeridian(self) -> bool {
        self.minimum_longitude.as_i32() > self.maximum_longitude.as_i32()
    }

    /// Returns whether a coordinate lies inside this viewport.
    #[must_use]
    pub fn contains(self, coordinate: Coordinate) -> bool {
        let latitude = coordinate.latitude().as_i32();
        let longitude = coordinate.longitude().as_i32();
        let latitude_visible =
            (self.minimum_latitude.as_i32()..=self.maximum_latitude.as_i32()).contains(&latitude);
        let longitude_visible = if self.crosses_antimeridian() {
            longitude >= self.minimum_longitude.as_i32()
                || longitude <= self.maximum_longitude.as_i32()
        } else {
            (self.minimum_longitude.as_i32()..=self.maximum_longitude.as_i32()).contains(&longitude)
        };
        latitude_visible && longitude_visible
    }
}

/// One bounded, privacy-classified route point for a presentation client.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RouteDisplayPoint {
    sequence: RidePointSequence,
    segment_id: RideMapSegmentId,
    segment_start_reason: RideSegmentStartReason,
    canonical_point_count: Option<RidePointCount>,
    coordinate: Coordinate,
    privacy_class: RoutePrivacyClass,
    speed_intensity: RideSpeedIntensityTier,
    connected_to_previous: bool,
}

/// Contiguous, gap-preserving speed-colored polyline slice projected in Rust for map renderers.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RouteSpeedColoredSegment {
    /// Speed intensity tier shared across all edges in this slice.
    pub tier: RideSpeedIntensityTier,
    /// `true` when this slice belongs to a `BackgroundGap` segment (drawn dashed).
    pub is_background_gap: bool,
    /// Ordered privacy-projected coordinates forming this contiguous polyline slice (`len >= 2`).
    pub points: Vec<Coordinate>,
}

/// Bounded metadata needed to render one visible route segment.
///
/// The visible count and sequence range describe points retained in the bounded display
/// projection, not the complete canonical segment. The optional canonical count is populated
/// when the source projection has complete segment cardinality. A segment with one retained point
/// can be represented by an annotation or accessibility item even though a line renderer cannot
/// draw it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RouteSegmentDisplayMetadata {
    segment_id: RideMapSegmentId,
    start_reason: RideSegmentStartReason,
    visible_point_count: u64,
    canonical_point_count: Option<RidePointCount>,
    first_visible_sequence: Option<RidePointSequence>,
    last_visible_sequence: Option<RidePointSequence>,
}

impl RouteSegmentDisplayMetadata {
    /// Returns the canonical segment identity.
    #[must_use]
    pub const fn segment_id(self) -> RideMapSegmentId {
        self.segment_id
    }

    /// Returns why this segment began.
    #[must_use]
    pub const fn start_reason(self) -> RideSegmentStartReason {
        self.start_reason
    }

    /// Returns the number of points retained for this segment in this display projection.
    ///
    /// This is not the cardinality of the canonical source segment.
    #[must_use]
    pub const fn visible_point_count(self) -> u64 {
        self.visible_point_count
    }

    /// Returns the number of points in the canonical source segment, when known.
    #[must_use]
    pub const fn canonical_point_count(self) -> Option<RidePointCount> {
        self.canonical_point_count
    }

    /// Returns the first retained projected point sequence.
    #[must_use]
    pub const fn first_visible_sequence(self) -> Option<RidePointSequence> {
        self.first_visible_sequence
    }

    /// Returns the last retained projected point sequence.
    #[must_use]
    pub const fn last_visible_sequence(self) -> Option<RidePointSequence> {
        self.last_visible_sequence
    }

    /// Returns whether this segment has exactly one retained display point.
    ///
    /// A retained singleton does not imply that the canonical source segment contains one point;
    /// display-budget sampling may retain only one point from a larger source segment.
    #[must_use]
    pub const fn is_retained_singleton(self) -> bool {
        self.visible_point_count == 1
    }
}

/// Groups bounded projected points into ordered segment render metadata.
///
/// The input is expected in canonical sequence order, as returned by the projection APIs. The
/// result is bounded by the number of projected points and therefore cannot grow with an
/// unprojected route.
#[must_use]
pub fn route_segment_display_metadata(
    points: impl IntoIterator<Item = RouteDisplayPoint>,
) -> Vec<RouteSegmentDisplayMetadata> {
    let mut segments: Vec<RouteSegmentDisplayMetadata> = Vec::new();
    for point in points {
        if let Some(segment) = segments.last_mut()
            && segment.segment_id == point.segment_id
        {
            segment.visible_point_count = segment.visible_point_count.saturating_add(1);
            if segment.canonical_point_count.is_none() {
                segment.canonical_point_count = point.canonical_point_count;
            }
            segment.last_visible_sequence = Some(point.sequence);
            continue;
        }
        segments.push(RouteSegmentDisplayMetadata {
            segment_id: point.segment_id,
            start_reason: point.segment_start_reason,
            visible_point_count: 1,
            canonical_point_count: point.canonical_point_count,
            first_visible_sequence: Some(point.sequence),
            last_visible_sequence: Some(point.sequence),
        });
    }
    segments
}

/// Canonical route endpoints and whether each endpoint is inside the requested viewport.
///
/// Endpoint visibility is intentionally separate from the bounded display points. A display
/// budget may omit an endpoint even when it is in the viewport, and a viewport may omit an
/// endpoint while still returning interior route points. Presentation code must use the sequence
/// values to annotate only an actually displayed canonical endpoint.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RouteEndpointMetadata {
    start_sequence: Option<RidePointSequence>,
    end_sequence: Option<RidePointSequence>,
    start_visible: bool,
    end_visible: bool,
}

impl RouteEndpointMetadata {
    /// Creates endpoint metadata for a canonical route.
    #[must_use]
    pub const fn new(
        start_sequence: Option<RidePointSequence>,
        end_sequence: Option<RidePointSequence>,
        start_visible: bool,
        end_visible: bool,
    ) -> Self {
        Self {
            start_sequence,
            end_sequence,
            start_visible,
            end_visible,
        }
    }

    /// Returns the canonical first-point sequence, when the route has points.
    #[must_use]
    pub const fn start_sequence(self) -> Option<RidePointSequence> {
        self.start_sequence
    }

    /// Returns the canonical last-point sequence, when the route has points.
    #[must_use]
    pub const fn end_sequence(self) -> Option<RidePointSequence> {
        self.end_sequence
    }

    /// Returns whether the canonical first point lies in the requested viewport.
    #[must_use]
    pub const fn start_visible(self) -> bool {
        self.start_visible
    }

    /// Returns whether the canonical last point lies in the requested viewport.
    #[must_use]
    pub const fn end_visible(self) -> bool {
        self.end_visible
    }
}

/// Computes endpoint metadata from explicitly sequenced canonical points.
///
/// `points` may be a bounded tail or another non-contiguous canonical subset. The explicit
/// `source_point_count` determines canonical endpoint sequences. A retained point with one of
/// those sequences is visible only when it falls inside `viewport` (or no viewport is supplied).
#[must_use]
pub fn route_endpoint_metadata(
    points: impl IntoIterator<Item = (RidePointSequence, RideMapPoint)>,
    source_point_count: u64,
    viewport: Option<RouteViewport>,
) -> RouteEndpointMetadata {
    let Some(end_offset) = source_point_count.checked_sub(1) else {
        return RouteEndpointMetadata::default();
    };
    let start_sequence = RidePointSequence::new(0);
    let end_sequence = RidePointSequence::new(end_offset);
    let mut start_visible = false;
    let mut end_visible = false;
    for (sequence, point) in points {
        let visible =
            viewport.is_none_or(|viewport| viewport.contains(point.sample().coordinate()));
        if sequence == start_sequence {
            start_visible = visible;
        }
        if sequence == end_sequence {
            end_visible = visible;
        }
    }
    RouteEndpointMetadata::new(
        Some(start_sequence),
        Some(end_sequence),
        start_visible,
        end_visible,
    )
}

/// Counts segment runs in canonical route order.
///
/// Route points are ordered by their stable sequence before they reach the projection layer, so
/// each segment is represented by one contiguous run. Keeping this operation run-based avoids
/// allocating a set while callers stream a durable route.
#[must_use]
pub fn count_segment_runs(segment_ids: impl IntoIterator<Item = RideMapSegmentId>) -> usize {
    let mut previous = None;
    let mut count = 0;
    for segment_id in segment_ids {
        if previous != Some(segment_id) {
            count += 1;
            previous = Some(segment_id);
        }
    }
    count
}

/// Incremental bounded route projection state.
///
/// Durable stores use this accumulator while they stream `SQLite` rows, so projecting a long route
/// never requires retaining all canonical points in memory.
#[derive(Debug)]
pub struct RouteProjectionAccumulator {
    output_count: usize,
    candidate_count: usize,
    privacy: RoutePrivacyPolicy,
    projected: Vec<RouteDisplayPoint>,
    projected_speeds: Vec<Option<i32>>,
    previous_sample: Option<(u64, RideMapSegmentId, LocationSample)>,
    reference_peak_speed_mm_per_s: Option<i32>,
    saw_discontinuity_since_last_kept: bool,
    output_ordinal: usize,
    next_target: usize,
}

impl RouteProjectionAccumulator {
    /// Creates an accumulator for a known candidate count.
    #[must_use]
    pub fn new(
        candidate_count: usize,
        budget: RouteDisplayBudget,
        privacy: RoutePrivacyPolicy,
    ) -> Self {
        let output_count = candidate_count.min(budget.as_usize());
        Self {
            output_count,
            candidate_count,
            privacy,
            projected: Vec::with_capacity(output_count),
            projected_speeds: Vec::with_capacity(output_count),
            previous_sample: None,
            reference_peak_speed_mm_per_s: None,
            saw_discontinuity_since_last_kept: false,
            output_ordinal: 0,
            next_target: 0,
        }
    }

    /// Adds one candidate in ascending route order.
    pub fn push(&mut self, candidate_ordinal: usize, sequence: u64, point: RideMapPoint) {
        self.push_with_canonical_point_count(candidate_ordinal, sequence, point, None);
    }

    /// Updates canonical speed-tracking state for a point outside the active viewport without
    /// consuming a display candidate ordinal or retaining the point.
    pub fn observe_non_visible(&mut self, sequence: u64, point: RideMapPoint) {
        let _ = self.observe_speed(sequence, point);
        self.saw_discontinuity_since_last_kept = true;
    }

    fn observe_speed(&mut self, sequence: u64, point: RideMapPoint) -> Option<i32> {
        let is_precise = match self.privacy {
            RoutePrivacyPolicy::Precise => true,
            RoutePrivacyPolicy::Grid(_) => false,
        };
        let (connected, speed_mm_per_s) = match self.previous_sample {
            None => (false, None),
            Some((prev_seq, prev_segment, prev_sample)) => {
                if prev_segment != point.segment_id() || sequence != prev_seq.saturating_add(1) {
                    (false, None)
                } else {
                    let dt = sample_delta_ms(prev_sample, point.sample());
                    let connected = dt.is_some_and(|delta| delta <= RIDE_DETAIL_GAP_THRESHOLD_MS);
                    let speed = if is_precise {
                        dt.and_then(|delta| {
                            speed_mm_per_s_for_delta(prev_sample, point.sample(), delta)
                        })
                    } else {
                        None
                    };
                    (connected, speed)
                }
            }
        };
        if !connected {
            self.saw_discontinuity_since_last_kept = true;
        }
        if let Some(speed) = speed_mm_per_s {
            let abs_speed = speed.saturating_abs();
            self.reference_peak_speed_mm_per_s = Some(
                self.reference_peak_speed_mm_per_s
                    .map_or(abs_speed, |best| best.max(abs_speed)),
            );
        }
        self.previous_sample = Some((sequence, point.segment_id(), point.sample()));
        speed_mm_per_s
    }

    /// Adds one candidate with an optional complete source-segment cardinality.
    pub fn push_with_canonical_point_count(
        &mut self,
        candidate_ordinal: usize,
        sequence: u64,
        point: RideMapPoint,
        canonical_point_count: Option<RidePointCount>,
    ) {
        let speed_mm_per_s = self.observe_speed(sequence, point);

        if self.output_ordinal == self.output_count || candidate_ordinal != self.next_target {
            return;
        }
        let connected_to_previous =
            !self.projected.is_empty() && !self.saw_discontinuity_since_last_kept;
        self.saw_discontinuity_since_last_kept = false;
        let (coordinate, privacy_class) = self.privacy.project(point.sample().coordinate());
        self.projected.push(RouteDisplayPoint {
            sequence: RidePointSequence::new(sequence),
            segment_id: point.segment_id(),
            segment_start_reason: point.segment_start_reason(),
            canonical_point_count,
            coordinate,
            privacy_class,
            speed_intensity: RideSpeedIntensityTier::Unknown,
            connected_to_previous,
        });
        self.projected_speeds.push(speed_mm_per_s);
        self.output_ordinal += 1;
        if self.output_ordinal < self.output_count {
            self.next_target =
                evenly_spaced_ordinal(self.output_ordinal, self.output_count, self.candidate_count);
        }
    }

    /// Returns whether the bounded output is complete.
    #[must_use]
    pub const fn is_complete(&self) -> bool {
        self.output_ordinal == self.output_count
    }

    /// Finishes the projection and returns only the bounded display points.
    #[must_use]
    pub fn finish(mut self) -> Vec<RouteDisplayPoint> {
        if let RoutePrivacyPolicy::Precise = self.privacy {
            let peak = self.reference_peak_speed_mm_per_s;
            for (point, speed) in self
                .projected
                .iter_mut()
                .zip(self.projected_speeds.iter().copied())
            {
                point.speed_intensity = classify_speed_intensity_tier(speed, peak);
            }
        }
        self.projected
    }
}

/// GPS speed of a consecutive pair in one route segment, under the projection clock rules.
#[must_use]
pub fn route_edge_speed_mm_per_s(prev: LocationSample, curr: LocationSample) -> Option<i32> {
    speed_mm_per_s_for_delta(prev, curr, sample_delta_ms(prev, curr)?)
}

fn sample_delta_ms(prev: LocationSample, curr: LocationSample) -> Option<u64> {
    let prev_mono = prev.monotonic_milliseconds().as_u64();
    let curr_mono = curr.monotonic_milliseconds().as_u64();
    let prev_wall = prev.wall_clock_unix_milliseconds().as_u64();
    let curr_wall = curr.wall_clock_unix_milliseconds().as_u64();
    let mono_dt = (prev_mono > 0)
        .then(|| curr_mono.checked_sub(prev_mono))
        .flatten();
    let wall_dt = (prev_wall > 0)
        .then(|| curr_wall.checked_sub(prev_wall))
        .flatten();
    match (mono_dt, wall_dt) {
        (Some(m), Some(w)) if m.abs_diff(w) <= MAX_SPEED_CLOCK_DRIFT_MS => Some(m),
        (_, Some(w)) => Some(w),
        (Some(m), None) => Some(m),
        (None, None) => None,
    }
}

fn speed_mm_per_s_for_delta(prev: LocationSample, curr: LocationSample, dt_ms: u64) -> Option<i32> {
    if dt_ms == 0 || dt_ms > RIDE_DETAIL_GAP_THRESHOLD_MS {
        return None;
    }
    let dist_mm = distance_between_millimetres(prev, curr);
    let rounded_mm_per_s = (u128::from(dist_mm)
        .saturating_mul(1_000)
        .saturating_add(u128::from(dt_ms) / 2))
        / u128::from(dt_ms);
    i32::try_from(rounded_mm_per_s).ok()
}

/// Groups projected [`RouteDisplayPoint`]s into contiguous, gap-preserving speed-colored polyline
/// slices. Returns an empty `Vec` when fewer than two points exist or no point carries a known
/// speed intensity tier (for example on grid-redacted or clock-less projections).
#[must_use]
pub fn build_speed_colored_route_segments(
    points: &[RouteDisplayPoint],
) -> Vec<RouteSpeedColoredSegment> {
    if points.len() < 2
        || points
            .iter()
            .all(|point| point.speed_intensity() == RideSpeedIntensityTier::Unknown)
    {
        return Vec::new();
    }

    let mut segments = Vec::new();
    let mut active_points: Option<Vec<Coordinate>> = None;
    let mut active_tier: Option<RideSpeedIntensityTier> = None;
    let mut active_gap = false;

    let flush = |segments: &mut Vec<RouteSpeedColoredSegment>,
                 active_points: &mut Option<Vec<Coordinate>>,
                 active_tier: &mut Option<RideSpeedIntensityTier>,
                 active_gap: bool| {
        if let (Some(pts), Some(tier)) = (active_points.take(), active_tier.take())
            && pts.len() >= 2
        {
            segments.push(RouteSpeedColoredSegment {
                tier,
                is_background_gap: active_gap,
                points: pts,
            });
        }
    };

    for pair in points.windows(2) {
        let prev = pair[0];
        let curr = pair[1];
        if !curr.connected_to_previous() || curr.segment_id() != prev.segment_id() {
            flush(
                &mut segments,
                &mut active_points,
                &mut active_tier,
                active_gap,
            );
            continue;
        }
        let tier = curr.speed_intensity();
        let is_gap = curr.segment_start_reason() == RideSegmentStartReason::BackgroundGap;
        if active_points.is_none() || active_tier != Some(tier) || active_gap != is_gap {
            flush(
                &mut segments,
                &mut active_points,
                &mut active_tier,
                active_gap,
            );
            active_points = Some(vec![prev.coordinate(), curr.coordinate()]);
            active_tier = Some(tier);
            active_gap = is_gap;
        } else if let Some(pts) = active_points.as_mut() {
            pts.push(curr.coordinate());
        }
    }
    flush(
        &mut segments,
        &mut active_points,
        &mut active_tier,
        active_gap,
    );
    segments
}

impl RouteDisplayPoint {
    /// Returns the canonical route sequence.
    #[must_use]
    pub const fn sequence(self) -> RidePointSequence {
        self.sequence
    }

    /// Returns the canonical route segment.
    #[must_use]
    pub const fn segment_id(self) -> RideMapSegmentId {
        self.segment_id
    }

    /// Returns why the canonical segment began.
    #[must_use]
    pub const fn segment_start_reason(self) -> RideSegmentStartReason {
        self.segment_start_reason
    }

    /// Returns the canonical source-segment cardinality, when known.
    #[must_use]
    pub const fn canonical_point_count(self) -> Option<RidePointCount> {
        self.canonical_point_count
    }

    /// Returns the privacy-projected coordinate.
    #[must_use]
    pub const fn coordinate(self) -> Coordinate {
        self.coordinate
    }

    /// Returns the classification applied before projection.
    #[must_use]
    pub const fn privacy_class(self) -> RoutePrivacyClass {
        self.privacy_class
    }

    /// Returns the classified speed intensity tier for this route point.
    #[must_use]
    pub const fn speed_intensity(self) -> RideSpeedIntensityTier {
        self.speed_intensity
    }

    /// Returns `true` when this point connects continuously to the previous projected point
    /// without crossing a segment boundary, >5s temporal gap, or out-of-viewport break.
    #[must_use]
    pub const fn connected_to_previous(self) -> bool {
        self.connected_to_previous
    }
}

/// Projects canonical route points into a bounded, viewport-aware representation.
///
/// Selection preserves the first and last point visible in the viewport and samples
/// the remaining points at deterministic evenly spaced ordinals. The input slice is
/// never copied in full, and every returned coordinate has the requested privacy
/// policy applied before it leaves this domain API.
#[must_use]
pub fn project_route_points(
    points: &[RideMapPoint],
    first_sequence: RidePointSequence,
    viewport: Option<RouteViewport>,
    budget: RouteDisplayBudget,
    privacy: RoutePrivacyPolicy,
) -> Vec<RouteDisplayPoint> {
    project_route_points_cancellable(points, first_sequence, viewport, budget, privacy, || false)
        .unwrap_or_default()
}

/// Projects canonical route points while checking a caller-owned cancellation predicate.
///
/// The predicate is checked before scanning candidates and between every candidate. Callers that
/// need a typed cancellation result should use this function; [`project_route_points`] remains a
/// compatibility wrapper for projections that cannot be cancelled.
///
/// # Errors
///
/// Returns [`RouteProjectionError::Cancelled`] when the predicate requests cancellation.
pub fn project_route_points_cancellable(
    points: &[RideMapPoint],
    first_sequence: RidePointSequence,
    viewport: Option<RouteViewport>,
    budget: RouteDisplayBudget,
    privacy: RoutePrivacyPolicy,
    is_cancelled: impl FnMut() -> bool,
) -> Result<Vec<RouteDisplayPoint>, RouteProjectionError> {
    project_route_tail_cancellable(
        points,
        first_sequence,
        viewport,
        budget,
        privacy,
        None,
        is_cancelled,
    )
}

/// Projects the retained live tail relative to the peak of edges preceding that tail.
///
/// # Errors
/// Returns [`RouteProjectionError::Cancelled`] when the predicate requests cancellation.
pub fn project_route_tail_cancellable(
    points: &[RideMapPoint],
    first_sequence: RidePointSequence,
    viewport: Option<RouteViewport>,
    budget: RouteDisplayBudget,
    privacy: RoutePrivacyPolicy,
    prior_peak_mm_per_s: Option<i32>,
    mut is_cancelled: impl FnMut() -> bool,
) -> Result<Vec<RouteDisplayPoint>, RouteProjectionError> {
    if is_cancelled() {
        return Err(RouteProjectionError::Cancelled);
    }
    let is_visible = |point: RideMapPoint| {
        viewport.is_none_or(|viewport| viewport.contains(point.sample().coordinate()))
    };
    let candidate_count = points.iter().copied().try_fold(0usize, |count, point| {
        if is_cancelled() {
            return Err(RouteProjectionError::Cancelled);
        }
        Ok(count + usize::from(is_visible(point)))
    })?;
    let observe_all_for_speed = match privacy {
        RoutePrivacyPolicy::Precise => viewport.is_some(),
        RoutePrivacyPolicy::Grid(_) => false,
    };
    let mut accumulator = RouteProjectionAccumulator::new(candidate_count, budget, privacy);
    accumulator.reference_peak_speed_mm_per_s = prior_peak_mm_per_s;
    let mut candidate_ordinal = 0;
    for (offset, point) in points.iter().copied().enumerate() {
        if is_cancelled() {
            return Err(RouteProjectionError::Cancelled);
        }
        let sequence = first_sequence.saturating_add(as_u64(offset)).as_u64();
        if !is_visible(point) {
            if observe_all_for_speed {
                accumulator.observe_non_visible(sequence, point);
            }
            continue;
        }
        accumulator.push(candidate_ordinal, sequence, point);
        candidate_ordinal += 1;
        if accumulator.is_complete() && !observe_all_for_speed {
            break;
        }
    }
    if is_cancelled() {
        return Err(RouteProjectionError::Cancelled);
    }
    Ok(accumulator.finish())
}

/// Projects a stream of already viewport-filtered canonical points without retaining the route.
///
/// The caller supplies the number of candidates because durable stores can count and stream
/// visible points separately. This keeps the output bounded while reusing the same deterministic
/// LOD and privacy policy as the in-memory route projection.
#[must_use]
pub fn project_route_points_from_iter(
    points: impl IntoIterator<Item = (u64, RideMapPoint)>,
    candidate_count: usize,
    budget: RouteDisplayBudget,
    privacy: RoutePrivacyPolicy,
) -> Vec<RouteDisplayPoint> {
    let mut accumulator = RouteProjectionAccumulator::new(candidate_count, budget, privacy);
    for (candidate_ordinal, (sequence, point)) in points.into_iter().enumerate() {
        accumulator.push(candidate_ordinal, sequence, point);
        if accumulator.is_complete() {
            break;
        }
    }
    accumulator.finish()
}

fn as_u64(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

fn shortest_longitude_interval(longitudes: &[f64]) -> (f64, f64) {
    if longitudes.len() <= 1 {
        return (longitudes.first().copied().unwrap_or_default(), 0.0);
    }

    let mut normalized = longitudes
        .iter()
        .map(|longitude| (longitude + 180.0).rem_euclid(360.0))
        .collect::<Vec<_>>();
    normalized.sort_by(f64::total_cmp);

    let mut largest_gap = -1.0;
    let mut largest_gap_index = 0;
    for (index, longitude) in normalized.iter().enumerate() {
        let next = normalized
            .get(index + 1)
            .copied()
            .unwrap_or(normalized[0] + 360.0);
        let gap = next - longitude;
        if gap > largest_gap {
            largest_gap = gap;
            largest_gap_index = index;
        }
    }

    let start = normalized[(largest_gap_index + 1) % normalized.len()];
    let span = 360.0 - largest_gap;
    (((start + span / 2.0).rem_euclid(360.0)) - 180.0, span)
}

fn evenly_spaced_ordinal(
    output_ordinal: usize,
    output_count: usize,
    candidate_count: usize,
) -> usize {
    if output_count <= 1 {
        return 0;
    }
    #[allow(clippy::cast_possible_truncation)]
    let numerator = (output_ordinal as u128) * (candidate_count.saturating_sub(1) as u128);
    #[allow(clippy::cast_possible_truncation)]
    {
        (numerator / (output_count - 1) as u128) as usize
    }
}

fn snap_to_grid(value: i32, grid: RoutePrivacyGridE7, minimum: i32, maximum: i32) -> i32 {
    let grid = i64::from(grid.as_u32());
    let snapped = i64::from(value).div_euclid(grid) * grid;
    // Euclidean flooring can cross the negative world boundary when the boundary is not
    // divisible by the grid. Move that bucket inward before clamping the representable domain.
    let snapped = if snapped < i64::from(minimum) {
        snapped + grid
    } else {
        snapped
    };
    let snapped = snapped.clamp(i64::from(minimum), i64::from(maximum));
    #[allow(clippy::cast_possible_truncation)]
    {
        snapped as i32
    }
}
