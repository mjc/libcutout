use crate::{
    DistanceMillimetres, LocationAdmission, LocationSample, LocationSource, MonotonicMilliseconds,
    RideEvent, RideLifecycleState, RidePointCount, RideSummary, TransitionError,
    ValidatedRideTransition, distance_between, distance_between_millimetres,
    location::{AdmittedLocationBoundary, AdmittedLocationSample},
};
use std::{
    num::NonZeroU64,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

// Cloned admission/durable projections share one identity. Starting or restoring a
// different recording receives a process-unique identity, even with identical clocks.
static NEXT_RECORDING_GENERATION: AtomicU64 = AtomicU64::new(1);

fn next_recording_generation() -> Option<NonZeroU64> {
    NEXT_RECORDING_GENERATION
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |generation| {
            generation.checked_add(1)
        })
        .ok()
        .and_then(NonZeroU64::new)
}

const MAX_HORIZONTAL_ACCURACY_MILLIMETRES: u32 = 100_000;
/// Maximum timestamp gap before starting a new route segment.
pub const MAX_GAP_MILLISECONDS: u64 = 30_000;
const MAX_IMPLIED_SPEED_MILLIMETRES_PER_SECOND: u64 = 100_000;

/// Whether a valid location contributes a route point or only observation time.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LocationRecordingDecision {
    /// Native location values, route context, or a segment boundary need a retained point.
    Record(AdmittedLocationSample),
    /// The ordered live observation repeats the last retained values and context.
    ObserveClockOnly(ClockOnlyLocationObservation),
    /// The observation fails quality or monotonic ordering policy.
    Rejected(LocationAdmission),
}

/// A validated clock-only observation that cannot be appended as a route point.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ClockOnlyLocationObservation {
    sample: LocationSample,
    recording_generation: NonZeroU64,
    active_interval_generation: u64,
}

/// Validated wheel-parked GPS evidence retained without a route point.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StationaryLocationObservation {
    sample: LocationSample,
    recording_generation: NonZeroU64,
    active_interval_generation: u64,
}

/// Applies route admission policy to a candidate and its latest accepted predecessor.
#[must_use]
pub fn route_admission(
    recording_started_at: Option<MonotonicMilliseconds>,
    previous: Option<&LocationSample>,
    sample: &LocationSample,
) -> LocationAdmission {
    if recording_started_at.is_some_and(|started| sample.monotonic_milliseconds() < started) {
        return LocationAdmission::OutOfOrder;
    }
    if sample
        .horizontal_accuracy_millimetres()
        .is_some_and(|accuracy| accuracy > MAX_HORIZONTAL_ACCURACY_MILLIMETRES)
    {
        return LocationAdmission::AccuracyTooLow;
    }
    let admission = sample.admission(previous);
    if admission != LocationAdmission::Accepted {
        return admission;
    }
    let Some(previous) = previous else {
        return LocationAdmission::Accepted;
    };
    let elapsed = sample
        .monotonic_milliseconds()
        .saturating_sub(previous.monotonic_milliseconds());
    if elapsed <= MAX_GAP_MILLISECONDS {
        let distance = distance_between_millimetres(*previous, *sample);
        if u128::from(distance) * 1_000
            > u128::from(MAX_IMPLIED_SPEED_MILLIMETRES_PER_SECOND) * u128::from(elapsed)
        {
            return LocationAdmission::UnrealisticJump;
        }
    }
    LocationAdmission::Accepted
}

/// A non-empty platform identity for a connected vehicle.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct VehicleIdentity(String);

/// Error returned when a vehicle identity is empty after trimming.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct VehicleIdentityError;

impl std::fmt::Display for VehicleIdentityError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("vehicle identity must not be empty")
    }
}

impl std::error::Error for VehicleIdentityError {}

impl VehicleIdentity {
    /// Creates an identity after trimming surrounding whitespace.
    #[must_use]
    pub fn new(value: impl AsRef<str>) -> Option<Self> {
        let value = value.as_ref().trim();
        (!value.is_empty()).then(|| Self(value.to_owned()))
    }

    /// Returns the platform identity string.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl AsRef<str> for VehicleIdentity {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl From<VehicleIdentity> for String {
    fn from(identity: VehicleIdentity) -> Self {
        identity.0
    }
}

impl TryFrom<&str> for VehicleIdentity {
    type Error = VehicleIdentityError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        Self::new(value).ok_or(VehicleIdentityError)
    }
}

impl std::str::FromStr for VehicleIdentity {
    type Err = VehicleIdentityError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::try_from(value)
    }
}

/// Maximum age of telemetry that qualifies a route point as fresh.
pub const TELEMETRY_FRESHNESS_MILLISECONDS: u64 = 2_000;

/// Freshness of an observation relative to the Rust-owned monotonic clock.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TelemetryFreshness {
    /// No receipt time is available, or the receipt time is in the future.
    Unavailable,
    /// The observation is at most [`TELEMETRY_FRESHNESS_MILLISECONDS`] old.
    Fresh,
    /// The observation is older than [`TELEMETRY_FRESHNESS_MILLISECONDS`].
    Stale,
}

/// Classifies an observation using the shared telemetry freshness window.
#[must_use]
pub fn telemetry_freshness(
    received_at: Option<MonotonicMilliseconds>,
    now: MonotonicMilliseconds,
) -> TelemetryFreshness {
    let Some(received_at) = received_at else {
        return TelemetryFreshness::Unavailable;
    };
    if received_at > now {
        return TelemetryFreshness::Unavailable;
    }
    if now.saturating_sub(received_at) <= TELEMETRY_FRESHNESS_MILLISECONDS {
        TelemetryFreshness::Fresh
    } else {
        TelemetryFreshness::Stale
    }
}

/// Maximum number of live route points retained by the in-memory projection.
pub const MAX_LIVE_ROUTE_POINTS: usize = 4_096;

/// One accepted route sample with its Rust-owned segment identity.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RideMapPoint {
    sample: LocationSample,
    segment_id: RideMapSegmentId,
    telemetry_state: RouteTelemetryState,
    segment_start_reason: RideSegmentStartReason,
}

/// Stable segment identity within one ride recording.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct RideMapSegmentId(u64);

impl RideMapSegmentId {
    /// Creates a segment identity from its persisted representation.
    #[must_use]
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    /// Returns the persisted representation.
    #[must_use]
    pub const fn value(self) -> u64 {
        self.0
    }

    const fn next(self) -> Self {
        Self(self.0.saturating_add(1))
    }
}

/// Why a new ordered route segment began.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum RideSegmentStartReason {
    /// The first accepted point in a ride.
    Initial,
    /// A paused ride resumed and started a new route segment.
    Resume,
    /// A location gap exceeded the route continuity threshold.
    BackgroundGap,
    /// An imported artifact established the first canonical route segment.
    ImportBoundary,
    /// Wheel-owned recording resumed movement after a stationary interval.
    Stationary,
}

/// Number of route segments admitted to one ride recording.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct RideSegmentCount(u64);

impl RideSegmentCount {
    /// Creates a segment count from its persisted representation.
    #[must_use]
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    /// Returns the platform representation.
    #[must_use]
    pub const fn as_u64(self) -> u64 {
        self.0
    }
}

/// Sequence number of a point in the complete canonical route.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct RidePointSequence(u64);

impl RidePointSequence {
    /// Creates a sequence from its persisted representation.
    #[must_use]
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    /// Returns the platform representation.
    #[must_use]
    pub const fn as_u64(self) -> u64 {
        self.0
    }

    /// Adds a sequence offset without wrapping.
    #[must_use]
    pub const fn saturating_add(self, offset: u64) -> Self {
        Self(self.0.saturating_add(offset))
    }
}

/// Elapsed active recording time in milliseconds.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct RideDurationMilliseconds(u64);

impl RideDurationMilliseconds {
    /// Creates a duration from its platform representation.
    #[must_use]
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    /// Returns the platform representation.
    #[must_use]
    pub const fn as_u64(self) -> u64 {
        self.0
    }

    /// Adds durations without wrapping.
    #[must_use]
    pub const fn saturating_add(self, other: Self) -> Self {
        Self(self.0.saturating_add(other.0))
    }
}

/// Provenance of the vehicle telemetry associated with one route point.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum RouteTelemetryState {
    /// The point was recorded before a vehicle was associated.
    GpsOnly,
    /// A vehicle was associated but no telemetry sample was observed.
    AssociatedNoTelemetry,
    /// A fresh telemetry sample was observed for the point.
    AssociatedFresh,
    /// The latest telemetry sample was stale for the point.
    AssociatedStale,
}

impl RouteTelemetryState {
    /// Returns the stable `SQLite` representation.
    #[must_use]
    pub const fn storage_value(self) -> i64 {
        match self {
            Self::GpsOnly => 0,
            Self::AssociatedNoTelemetry => 1,
            Self::AssociatedFresh => 2,
            Self::AssociatedStale => 3,
        }
    }

    /// Decodes the stable `SQLite` representation.
    #[must_use]
    pub const fn from_storage(value: i64) -> Option<Self> {
        match value {
            0 => Some(Self::GpsOnly),
            1 => Some(Self::AssociatedNoTelemetry),
            2 => Some(Self::AssociatedFresh),
            3 => Some(Self::AssociatedStale),
            _ => None,
        }
    }
}

/// Result of observing one confirmed telemetry timestamp.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum TelemetryObservation {
    /// The timestamp became the newest telemetry evidence.
    Observed,
    /// The timestamp was already observed.
    AlreadyObserved,
    /// The ride has no confirmed vehicle association.
    NotAssociated,
    /// The timestamp moved backwards.
    TimestampOutOfOrder,
    /// The ride is not open for telemetry.
    RideNotOpen,
}

impl RideMapPoint {
    /// Creates a segmented route point.
    #[must_use]
    pub const fn new(
        sample: LocationSample,
        segment_id: RideMapSegmentId,
        telemetry_state: RouteTelemetryState,
    ) -> Self {
        Self::new_with_start_reason(
            sample,
            segment_id,
            telemetry_state,
            RideSegmentStartReason::Initial,
        )
    }

    /// Creates a segmented route point with its segment start reason.
    #[must_use]
    pub const fn new_with_start_reason(
        sample: LocationSample,
        segment_id: RideMapSegmentId,
        telemetry_state: RouteTelemetryState,
        segment_start_reason: RideSegmentStartReason,
    ) -> Self {
        Self {
            sample,
            segment_id,
            telemetry_state,
            segment_start_reason,
        }
    }

    /// Returns the canonical location sample.
    #[must_use]
    pub const fn sample(self) -> LocationSample {
        self.sample
    }

    /// Returns the segment identity within the ride.
    #[must_use]
    pub const fn segment_id(self) -> RideMapSegmentId {
        self.segment_id
    }

    /// Returns the Rust-owned telemetry provenance.
    #[must_use]
    pub const fn telemetry_state(self) -> RouteTelemetryState {
        self.telemetry_state
    }

    /// Returns why this point's segment began.
    #[must_use]
    pub const fn segment_start_reason(self) -> RideSegmentStartReason {
        self.segment_start_reason
    }
}

/// Vehicle association result for one connected platform identity.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum VehicleAssociation {
    /// The identity was associated with the recording.
    Associated,
    /// The same identity was already associated.
    AlreadyAssociated,
    /// No candidate identity was available.
    CandidateMissing,
    /// The identity conflicts with the candidate identity.
    IdentityMismatch,
    /// The callback timestamp moved backwards.
    TimestampOutOfOrder,
    /// No recording is open for association.
    RideNotOpen,
}

/// Persisted association and telemetry metadata for a live recording projection.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RideMapMetadata {
    /// Candidate vehicle identity retained for automatic association.
    pub candidate_vehicle: Option<VehicleIdentity>,
    /// Confirmed associated vehicle identity.
    pub associated_vehicle: Option<VehicleIdentity>,
    /// Monotonic timestamp of the confirmed association.
    pub associated_at_milliseconds: Option<MonotonicMilliseconds>,
    /// Newest observed vehicle telemetry timestamp.
    pub last_telemetry_at_milliseconds: Option<MonotonicMilliseconds>,
    /// Number of canonical segments started by a background location gap.
    pub background_gap_count: BackgroundGapCount,
}

/// Number of canonical route segments started by a background location gap.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct BackgroundGapCount(u64);

impl BackgroundGapCount {
    /// Creates a count from its persisted representation.
    #[must_use]
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    /// Returns the persisted representation.
    #[must_use]
    pub const fn as_u64(self) -> u64 {
        self.0
    }

    /// Adds one gap without overflowing.
    #[must_use]
    pub const fn saturating_add(self, other: Self) -> Self {
        Self(self.0.saturating_add(other.0))
    }
}

impl From<u64> for BackgroundGapCount {
    fn from(value: u64) -> Self {
        Self::new(value)
    }
}

/// Monotonic lifecycle timing required to restore a recording independently of its route tail.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RideRecordingTiming {
    last_event: MonotonicMilliseconds,
    paused_at: Option<MonotonicMilliseconds>,
    paused_duration: RideDurationMilliseconds,
    completed_duration: RideDurationMilliseconds,
}

impl RideRecordingTiming {
    /// Creates persisted lifecycle timing.
    #[must_use]
    pub const fn new(
        last_monotonic_milliseconds: MonotonicMilliseconds,
        paused_at_milliseconds: Option<MonotonicMilliseconds>,
        paused_duration_milliseconds: RideDurationMilliseconds,
        completed_duration_milliseconds: RideDurationMilliseconds,
    ) -> Self {
        Self {
            last_event: last_monotonic_milliseconds,
            paused_at: paused_at_milliseconds,
            paused_duration: paused_duration_milliseconds,
            completed_duration: completed_duration_milliseconds,
        }
    }

    /// Returns the lifecycle watermark.
    #[must_use]
    pub const fn last_monotonic_milliseconds(self) -> MonotonicMilliseconds {
        self.last_event
    }

    /// Returns the current pause start, if paused.
    #[must_use]
    pub const fn paused_at_milliseconds(self) -> Option<MonotonicMilliseconds> {
        self.paused_at
    }

    /// Returns accumulated completed pause duration.
    #[must_use]
    pub const fn paused_duration_milliseconds(self) -> RideDurationMilliseconds {
        self.paused_duration
    }

    /// Returns terminal active duration.
    #[must_use]
    pub const fn completed_duration_milliseconds(self) -> RideDurationMilliseconds {
        self.completed_duration
    }

    /// Returns active recording duration, excluding pauses and interruptions.
    #[must_use]
    pub const fn duration_at(
        self,
        state: RideLifecycleState,
        created_at: MonotonicMilliseconds,
        at: MonotonicMilliseconds,
    ) -> RideDurationMilliseconds {
        let at = match state {
            RideLifecycleState::Active => at,
            RideLifecycleState::Paused => match self.paused_at {
                Some(paused_at) => paused_at,
                None => at,
            },
            _ => return self.completed_duration,
        };
        RideDurationMilliseconds::new(
            at.saturating_sub(created_at)
                .saturating_sub(self.paused_duration.as_u64()),
        )
    }

    /// Calculates timing for a validated lifecycle transition.
    #[must_use]
    pub fn transitioned(
        mut self,
        transition: ValidatedRideTransition,
        created_at: MonotonicMilliseconds,
        at: MonotonicMilliseconds,
    ) -> Self {
        let previous = transition.previous();
        let next = transition.next();
        let at = clamped_transition_timestamp(created_at, Some(self.last_event), at);
        match (previous, next) {
            (RideLifecycleState::Active, RideLifecycleState::Paused) => self.paused_at = Some(at),
            (
                RideLifecycleState::Paused | RideLifecycleState::Interrupted,
                RideLifecycleState::Active,
            ) => {
                let recorded = self.duration_at(previous, created_at, at);
                self.paused_duration = RideDurationMilliseconds::new(
                    at.saturating_sub(created_at)
                        .saturating_sub(recorded.as_u64()),
                );
                self.paused_at = None;
            }
            (
                RideLifecycleState::Active | RideLifecycleState::Paused,
                RideLifecycleState::Stopped | RideLifecycleState::Interrupted,
            ) => {
                self.completed_duration = self.duration_at(previous, created_at, at);
                self.paused_at = None;
            }
            _ => {}
        }
        match (previous, next) {
            (
                RideLifecycleState::Stopped | RideLifecycleState::Interrupted,
                RideLifecycleState::Saved | RideLifecycleState::Discarded,
            ) => {}
            _ => self.last_event = at,
        }
        self
    }
}

/// Clamps a lifecycle timestamp to the monotonic watermark already observed by a ride.
#[must_use]
pub const fn clamped_transition_timestamp(
    created_at_milliseconds: MonotonicMilliseconds,
    latest_observed_milliseconds: Option<MonotonicMilliseconds>,
    requested_at_milliseconds: MonotonicMilliseconds,
) -> MonotonicMilliseconds {
    let latest_observed_milliseconds = match latest_observed_milliseconds {
        Some(value) => value,
        None => MonotonicMilliseconds::new(0),
    };
    requested_at_milliseconds
        .max(created_at_milliseconds)
        .max(latest_observed_milliseconds)
}

/// Rust-owned live recording projection independent of storage or FFI DTOs.
#[derive(Clone, Debug)]
pub struct RideMapRecorder {
    state: Option<RideLifecycleState>,
    recording_generation: Option<NonZeroU64>,
    active_interval_generation: u64,
    created_at_milliseconds: MonotonicMilliseconds,
    candidate_vehicle: Option<VehicleIdentity>,
    associated_vehicle: Option<VehicleIdentity>,
    associated_at_milliseconds: Option<MonotonicMilliseconds>,
    last_telemetry_at_milliseconds: Option<MonotonicMilliseconds>,
    latest_location_observation: Option<LocationSample>,
    stationary_boundary_at: Option<MonotonicMilliseconds>,
    /// Shared live tail. Cloning a recorder shares this buffer; the next
    /// mutation copies it only while another projection still holds it.
    points: Arc<Vec<RideMapPoint>>,
    first_point_sequence: RidePointSequence,
    prior_peak_mm_per_s: Option<i32>,
    summary: RideSummary,
    segment_id: RideMapSegmentId,
    segment_started: bool,
    background_gap_count: BackgroundGapCount,
    last_monotonic_milliseconds: MonotonicMilliseconds,
    active_started_at_milliseconds: Option<MonotonicMilliseconds>,
    paused_at_milliseconds: Option<MonotonicMilliseconds>,
    paused_duration_milliseconds: RideDurationMilliseconds,
    completed_duration_milliseconds: RideDurationMilliseconds,
}

impl Default for RideMapRecorder {
    fn default() -> Self {
        Self::new()
    }
}

impl RideMapRecorder {
    /// Creates an empty recording projection.
    #[must_use]
    pub fn new() -> Self {
        Self {
            state: None,
            recording_generation: None,
            active_interval_generation: 0,
            created_at_milliseconds: MonotonicMilliseconds::new(0),
            candidate_vehicle: None,
            associated_vehicle: None,
            associated_at_milliseconds: None,
            last_telemetry_at_milliseconds: None,
            latest_location_observation: None,
            stationary_boundary_at: None,
            points: Arc::new(Vec::new()),
            first_point_sequence: RidePointSequence::new(0),
            prior_peak_mm_per_s: None,
            summary: RideSummary::from_stored(RidePointCount::new(0), 0),
            segment_id: RideMapSegmentId::new(0),
            segment_started: false,
            background_gap_count: BackgroundGapCount::new(0),
            last_monotonic_milliseconds: MonotonicMilliseconds::new(0),
            active_started_at_milliseconds: None,
            paused_at_milliseconds: None,
            paused_duration_milliseconds: RideDurationMilliseconds::new(0),
            completed_duration_milliseconds: RideDurationMilliseconds::new(0),
        }
    }

    /// Rejects source callbacks from before the current active recording interval.
    #[must_use]
    pub fn accepts_recording_observation_at(&self, at: MonotonicMilliseconds) -> bool {
        self.state() == Some(RideLifecycleState::Active)
            && self
                .active_started_at_milliseconds
                .is_some_and(|start| at >= start)
    }

    /// Restores a bounded active projection from canonical route samples.
    #[must_use]
    pub fn restored(
        state: RideLifecycleState,
        created_at_milliseconds: MonotonicMilliseconds,
        points: Vec<RideMapPoint>,
    ) -> Self {
        Self::restored_with_metadata(
            state,
            created_at_milliseconds,
            None,
            None,
            None,
            None,
            points,
        )
    }

    /// Restores a projection with persisted association and telemetry metadata.
    #[must_use]
    pub fn restored_with_metadata(
        state: RideLifecycleState,
        created_at_milliseconds: MonotonicMilliseconds,
        candidate_vehicle: Option<VehicleIdentity>,
        associated_vehicle: Option<VehicleIdentity>,
        associated_at_milliseconds: Option<MonotonicMilliseconds>,
        last_telemetry_at_milliseconds: Option<MonotonicMilliseconds>,
        points: Vec<RideMapPoint>,
    ) -> Self {
        let point_count = RidePointCount::from_usize(points.len());
        let distance_millimetres = points
            .windows(2)
            .filter(|pair| pair[0].segment_id() == pair[1].segment_id())
            .map(|pair| distance_between(pair[0].sample(), pair[1].sample()))
            .fold(
                DistanceMillimetres::default(),
                DistanceMillimetres::saturating_add,
            );
        Self::restored_with_summary(
            state,
            created_at_milliseconds,
            RideMapMetadata {
                candidate_vehicle,
                associated_vehicle,
                associated_at_milliseconds,
                last_telemetry_at_milliseconds,
                background_gap_count: BackgroundGapCount::default(),
            },
            points,
            RideSummary::from_stored(point_count, distance_millimetres.as_u64()),
        )
    }

    /// Restores a bounded projection with a summary calculated from all persisted points.
    #[must_use]
    pub fn restored_with_metadata_and_summary(
        state: RideLifecycleState,
        created_at_milliseconds: MonotonicMilliseconds,
        metadata: RideMapMetadata,
        points: Vec<RideMapPoint>,
        summary: RideSummary,
    ) -> Self {
        Self::restored_with_summary(state, created_at_milliseconds, metadata, points, summary)
    }

    /// Restores a bounded projection with persisted lifecycle timing.
    #[must_use]
    pub fn restored_with_metadata_and_summary_and_timing(
        state: RideLifecycleState,
        created_at_milliseconds: MonotonicMilliseconds,
        metadata: RideMapMetadata,
        points: Vec<RideMapPoint>,
        summary: RideSummary,
        timing: RideRecordingTiming,
    ) -> Self {
        Self::restored_with_summary_and_timing(
            state,
            created_at_milliseconds,
            metadata,
            points,
            summary,
            timing,
        )
    }

    fn restored_with_summary(
        state: RideLifecycleState,
        created_at_milliseconds: MonotonicMilliseconds,
        metadata: RideMapMetadata,
        mut points: Vec<RideMapPoint>,
        summary: RideSummary,
    ) -> Self {
        if points.len() > MAX_LIVE_ROUTE_POINTS {
            let excess = points.len() - MAX_LIVE_ROUTE_POINTS;
            points.drain(..excess);
        }
        let first_point_sequence = RidePointSequence::new(
            summary
                .point_count()
                .saturating_sub(RidePointCount::from_usize(points.len()))
                .as_u64(),
        );
        let last_monotonic_milliseconds = points.last().map_or(created_at_milliseconds, |point| {
            point.sample().monotonic_milliseconds()
        });
        let completed_duration_milliseconds = if match state {
            RideLifecycleState::Active | RideLifecycleState::Paused => true,
            _ => false,
        } {
            RideDurationMilliseconds::new(0)
        } else {
            RideDurationMilliseconds::new(
                last_monotonic_milliseconds.saturating_sub(created_at_milliseconds),
            )
        };
        let observed_background_gap_count = points
            .iter()
            .filter(|point| point.segment_start_reason() == RideSegmentStartReason::BackgroundGap)
            .count();
        Self {
            state: Some(state),
            recording_generation: next_recording_generation(),
            active_interval_generation: 0,
            created_at_milliseconds,
            candidate_vehicle: metadata.candidate_vehicle,
            associated_vehicle: metadata.associated_vehicle,
            associated_at_milliseconds: metadata.associated_at_milliseconds,
            last_telemetry_at_milliseconds: metadata.last_telemetry_at_milliseconds,
            latest_location_observation: points.last().map(|point| point.sample()),
            stationary_boundary_at: None,
            last_monotonic_milliseconds,
            active_started_at_milliseconds: (state == RideLifecycleState::Active)
                .then_some(last_monotonic_milliseconds),
            paused_at_milliseconds: (state == RideLifecycleState::Paused)
                .then_some(last_monotonic_milliseconds),
            paused_duration_milliseconds: RideDurationMilliseconds::new(0),
            completed_duration_milliseconds,
            segment_id: points
                .last()
                .map_or(RideMapSegmentId::new(0), |point| point.segment_id()),
            segment_started: false,
            background_gap_count: metadata.background_gap_count.max(BackgroundGapCount::new(
                u64::try_from(observed_background_gap_count).unwrap_or(u64::MAX),
            )),
            first_point_sequence,
            prior_peak_mm_per_s: None,
            summary,
            points: Arc::new(points),
        }
    }

    fn restored_with_summary_and_timing(
        state: RideLifecycleState,
        created_at_milliseconds: MonotonicMilliseconds,
        metadata: RideMapMetadata,
        mut points: Vec<RideMapPoint>,
        summary: RideSummary,
        timing: RideRecordingTiming,
    ) -> Self {
        if points.len() > MAX_LIVE_ROUTE_POINTS {
            let excess = points.len() - MAX_LIVE_ROUTE_POINTS;
            points.drain(..excess);
        }
        let first_point_sequence = RidePointSequence::new(
            summary
                .point_count()
                .saturating_sub(RidePointCount::from_usize(points.len()))
                .as_u64(),
        );
        let route_last = points.last().map_or(created_at_milliseconds, |point| {
            point.sample().monotonic_milliseconds()
        });
        let last = timing
            .last_monotonic_milliseconds()
            .max(route_last)
            .max(created_at_milliseconds);
        let paused_at = timing
            .paused_at_milliseconds()
            .map(|at| at.max(created_at_milliseconds).min(last));
        let observed_background_gap_count = points
            .iter()
            .filter(|point| point.segment_start_reason() == RideSegmentStartReason::BackgroundGap)
            .count();
        Self {
            state: Some(state),
            recording_generation: next_recording_generation(),
            active_interval_generation: 0,
            created_at_milliseconds,
            candidate_vehicle: metadata.candidate_vehicle,
            associated_vehicle: metadata.associated_vehicle,
            associated_at_milliseconds: metadata.associated_at_milliseconds,
            last_telemetry_at_milliseconds: metadata.last_telemetry_at_milliseconds,
            latest_location_observation: points.last().map(|point| point.sample()),
            stationary_boundary_at: None,
            last_monotonic_milliseconds: last,
            active_started_at_milliseconds: (state == RideLifecycleState::Active).then_some(last),
            paused_at_milliseconds: (state == RideLifecycleState::Paused)
                .then_some(paused_at.unwrap_or(last)),
            paused_duration_milliseconds: timing.paused_duration_milliseconds(),
            completed_duration_milliseconds: timing.completed_duration_milliseconds(),
            segment_id: points
                .last()
                .map_or(RideMapSegmentId::new(0), |point| point.segment_id()),
            segment_started: false,
            background_gap_count: metadata.background_gap_count.max(BackgroundGapCount::new(
                u64::try_from(observed_background_gap_count).unwrap_or(u64::MAX),
            )),
            first_point_sequence,
            prior_peak_mm_per_s: None,
            summary,
            points: Arc::new(points),
        }
    }

    /// Returns the current lifecycle state.
    #[must_use]
    pub const fn state(&self) -> Option<RideLifecycleState> {
        self.state
    }

    /// Returns the associated vehicle identity, if one exists.
    #[must_use]
    pub fn associated_vehicle(&self) -> Option<&str> {
        self.associated_vehicle
            .as_ref()
            .map(VehicleIdentity::as_str)
    }

    /// Returns the candidate identity retained for automatic association.
    #[must_use]
    pub fn candidate_vehicle(&self) -> Option<&str> {
        self.candidate_vehicle.as_ref().map(VehicleIdentity::as_str)
    }

    /// Returns the monotonic association timestamp.
    #[must_use]
    pub const fn associated_at_milliseconds(&self) -> Option<MonotonicMilliseconds> {
        self.associated_at_milliseconds
    }

    /// Returns the newest observed telemetry timestamp.
    #[must_use]
    pub const fn last_telemetry_at_milliseconds(&self) -> Option<MonotonicMilliseconds> {
        self.last_telemetry_at_milliseconds
    }

    /// Returns the latest ordered valid location, including clock-only observations.
    #[must_use]
    pub const fn latest_location_observation(&self) -> Option<LocationSample> {
        self.latest_location_observation
    }

    /// Marks the next later material point as a new movement segment.
    ///
    /// The original source timestamp fences older admitted writes and delayed callbacks.
    /// A newer stationary interval must not be cleared by settlement of an older point.
    pub fn mark_stationary_boundary(&mut self, at: MonotonicMilliseconds) {
        if self
            .points
            .last()
            .is_some_and(|point| point.sample().monotonic_milliseconds() >= at)
        {
            return;
        }
        if self
            .stationary_boundary_at
            .is_none_or(|previous| at > previous)
        {
            self.stationary_boundary_at = Some(at);
        }
    }

    /// Validates parked GPS evidence against the same quality and ordering policy as a point.
    ///
    /// # Errors
    /// Returns the admission failure without advancing the observation baseline.
    pub fn admit_stationary_sample(
        &self,
        sample: LocationSample,
    ) -> Result<StationaryLocationObservation, LocationAdmission> {
        if self.state != Some(RideLifecycleState::Active) || sample.source() != LocationSource::Live
        {
            return Err(LocationAdmission::OutOfOrder);
        }
        let admitted = self.admit_sample(sample)?;
        Ok(StationaryLocationObservation {
            sample,
            recording_generation: admitted.recording_generation(),
            active_interval_generation: self.active_interval_generation,
        })
    }

    /// Advances parked observation clocks without changing route geometry or distance.
    pub fn observe_stationary(&mut self, observation: StationaryLocationObservation) -> bool {
        if self.recording_generation != Some(observation.recording_generation)
            || self.active_interval_generation != observation.active_interval_generation
            || self.admit_stationary_sample(observation.sample).is_err()
        {
            return false;
        }
        self.latest_location_observation = Some(observation.sample);
        self.last_monotonic_milliseconds = self
            .last_monotonic_milliseconds
            .max(observation.sample.monotonic_milliseconds());
        self.mark_stationary_boundary(observation.sample.monotonic_milliseconds());
        true
    }

    /// Restores dedicated stationary provider evidence, including recordings with no points.
    pub fn restore_stationary_observation(&mut self, sample: LocationSample) -> bool {
        if sample.source() != LocationSource::Live
            || sample.monotonic_milliseconds() < self.created_at_milliseconds
            || sample.monotonic_milliseconds() > self.last_monotonic_milliseconds
            || self.latest_location_observation.is_some_and(|previous| {
                sample.monotonic_milliseconds() < previous.monotonic_milliseconds()
            })
        {
            return false;
        }
        self.latest_location_observation = Some(sample);
        self.mark_stationary_boundary(sample.monotonic_milliseconds());
        true
    }

    /// Restores dedicated durable location evidence onto the last retained point.
    ///
    /// Callers supply the persisted observation clocks. A later pair replaces that point's
    /// clocks in the live tail, so the next admission uses the same baseline storage will
    /// load. Absent observation metadata leaves the retained point as the baseline.
    pub fn restore_location_observation(
        &mut self,
        at: MonotonicMilliseconds,
        wall_clock: crate::WallClockUnixMilliseconds,
    ) -> bool {
        let Some(point) = self.points.last().copied() else {
            return false;
        };
        let retained = point.sample();
        if at < retained.monotonic_milliseconds()
            || at > self.last_monotonic_milliseconds
            || self
                .latest_location_observation
                .is_some_and(|latest| at < latest.monotonic_milliseconds())
        {
            return false;
        }
        let sample = LocationSample::new(
            retained.coordinate(),
            at,
            wall_clock,
            retained.horizontal_accuracy_millimetres(),
            retained.source(),
        );
        self.latest_location_observation = Some(sample);
        if at > retained.monotonic_milliseconds()
            && let Some(last) = Arc::make_mut(&mut self.points).last_mut()
        {
            *last = RideMapPoint::new_with_start_reason(
                sample,
                point.segment_id(),
                point.telemetry_state(),
                point.segment_start_reason(),
            );
        }
        true
    }

    /// Returns the current segment identity for the next accepted point.
    #[must_use]
    pub const fn current_segment_id(&self) -> RideMapSegmentId {
        self.segment_id
    }

    /// Returns the segment that would contain a candidate sample.
    #[must_use]
    pub fn segment_id_for_sample(&self, sample: &LocationSample) -> RideMapSegmentId {
        if !self.points.is_empty()
            && self
                .stationary_boundary_at
                .is_some_and(|at| sample.monotonic_milliseconds() > at)
        {
            return if self.segment_started {
                self.segment_id
            } else {
                self.segment_id.next()
            };
        }
        let gap_started = !self.segment_started
            && self.latest_location_observation.is_some_and(|previous| {
                sample
                    .monotonic_milliseconds()
                    .saturating_sub(previous.monotonic_milliseconds())
                    > MAX_GAP_MILLISECONDS
            });
        if gap_started {
            self.segment_id.next()
        } else {
            self.segment_id
        }
    }

    /// Returns the segment metadata that recording `sample` would produce.
    #[must_use]
    pub fn next_sample_metadata(
        &self,
        sample: LocationSample,
    ) -> (RideMapSegmentId, bool, RideSegmentStartReason) {
        let next_segment_id = self.segment_id_for_sample(&sample);
        let gap_started = next_segment_id != self.segment_id;
        let segment_started = self.segment_started || gap_started;
        let start_reason = self.segment_start_reason_for_sample(sample, next_segment_id);
        (next_segment_id, segment_started, start_reason)
    }

    /// Returns the Rust-owned number of route segments admitted to the ride.
    #[must_use]
    pub const fn segment_count(&self) -> RideSegmentCount {
        if self.summary.point_count().is_zero() {
            RideSegmentCount::new(0)
        } else {
            RideSegmentCount::new(self.segment_id.value().saturating_add(1))
        }
    }

    /// Returns the total number of segments started by a background location gap.
    #[must_use]
    pub const fn background_gap_count(&self) -> BackgroundGapCount {
        self.background_gap_count
    }

    /// Returns the projected canonical points.
    #[must_use]
    pub fn points(&self) -> &[RideMapPoint] {
        self.points.as_slice()
    }

    /// Returns the sequence number of the first retained in-memory point.
    #[must_use]
    pub const fn first_point_sequence(&self) -> RidePointSequence {
        self.first_point_sequence
    }

    /// Peak GPS speed across edges already evicted from the bounded route tail.
    #[must_use]
    pub const fn prior_peak_mm_per_s(&self) -> Option<i32> {
        self.prior_peak_mm_per_s
    }

    /// Restores the peak of the persisted route prefix omitted from this tail.
    pub fn restore_prior_peak(&mut self, peak: Option<i32>) {
        self.prior_peak_mm_per_s = peak;
    }

    /// Returns the total number of accepted points, including points evicted from the live tail.
    #[must_use]
    pub const fn point_count(&self) -> u64 {
        self.summary.point_count().as_u64()
    }

    /// Returns the point count, distance, and duration projection.
    #[must_use]
    pub fn summary(&self) -> RideSummary {
        self.summary
    }

    /// Returns lifecycle timing required for durable restoration.
    #[must_use]
    pub const fn recording_timing(&self) -> RideRecordingTiming {
        RideRecordingTiming::new(
            self.last_monotonic_milliseconds,
            self.paused_at_milliseconds,
            self.paused_duration_milliseconds,
            self.completed_duration_milliseconds,
        )
    }

    /// Returns elapsed recording time using the latest accepted monotonic sample.
    #[must_use]
    pub const fn duration_milliseconds(&self) -> RideDurationMilliseconds {
        self.duration_milliseconds_at(self.last_monotonic_milliseconds)
    }

    /// Returns active elapsed recording time at the supplied monotonic timestamp.
    #[must_use]
    pub const fn duration_milliseconds_at(
        &self,
        at_milliseconds: MonotonicMilliseconds,
    ) -> RideDurationMilliseconds {
        let state = match self.state {
            Some(state) => state,
            None => RideLifecycleState::Draft,
        };
        self.recording_timing()
            .duration_at(state, self.created_at_milliseconds, at_milliseconds)
    }

    /// Starts a new recording projection.
    ///
    /// # Errors
    ///
    /// Returns [`TransitionError::Invalid`] when another recording is open.
    pub fn start(
        &mut self,
        at_milliseconds: MonotonicMilliseconds,
        candidate_vehicle: Option<VehicleIdentity>,
    ) -> Result<(), TransitionError> {
        if !(match self.state {
            None
            | Some(
                RideLifecycleState::Stopped
                | RideLifecycleState::Interrupted
                | RideLifecycleState::Saved
                | RideLifecycleState::Discarded,
            ) => true,
            _ => false,
        }) {
            return Err(TransitionError::Invalid);
        }
        let generation = next_recording_generation().ok_or(TransitionError::Invalid)?;
        self.state = Some(RideLifecycleState::Active);
        self.recording_generation = Some(generation);
        self.active_interval_generation = 0;
        self.created_at_milliseconds = at_milliseconds;
        self.last_monotonic_milliseconds = at_milliseconds;
        self.active_started_at_milliseconds = Some(at_milliseconds);
        self.candidate_vehicle = candidate_vehicle;
        self.associated_vehicle = None;
        self.associated_at_milliseconds = None;
        self.last_telemetry_at_milliseconds = None;
        self.latest_location_observation = None;
        self.stationary_boundary_at = None;
        self.points = Arc::new(Vec::new());
        self.first_point_sequence = RidePointSequence::new(0);
        self.prior_peak_mm_per_s = None;
        self.summary = RideSummary::from_stored(RidePointCount::new(0), 0);
        self.segment_id = RideMapSegmentId::new(0);
        self.segment_started = true;
        self.background_gap_count = BackgroundGapCount::default();
        self.paused_at_milliseconds = None;
        self.paused_duration_milliseconds = RideDurationMilliseconds::new(0);
        self.completed_duration_milliseconds = RideDurationMilliseconds::new(0);
        Ok(())
    }

    /// Validates a lifecycle event without mutating the projection.
    ///
    /// # Errors
    ///
    /// Returns [`TransitionError::Invalid`] when no recording is open or the event is invalid.
    pub fn validate_transition(
        &self,
        event: RideEvent,
    ) -> Result<ValidatedRideTransition, TransitionError> {
        self.state
            .ok_or(TransitionError::Invalid)?
            .transition(event)
    }

    /// Saves an expired interruption using the duration captured at its last durable point.
    ///
    /// The lifecycle watermark remains available for ordering; later observations and pauses
    /// must not be folded into this previously measured point-time duration.
    ///
    /// # Errors
    ///
    /// Returns [`TransitionError::Invalid`] unless the recorder is involuntarily interrupted
    /// and the recorded duration does not exceed its known completed recording duration.
    pub fn save_interrupted_at_recorded_duration(
        &mut self,
        recorded_duration: RideDurationMilliseconds,
    ) -> Result<(), TransitionError> {
        if self.state != Some(RideLifecycleState::Interrupted)
            || self.paused_at_milliseconds.is_some()
            || recorded_duration > self.completed_duration_milliseconds
        {
            return Err(TransitionError::Invalid);
        }
        let save = self.validate_transition(RideEvent::Save)?;
        self.apply_transition(save)?;
        self.completed_duration_milliseconds = recorded_duration;
        Ok(())
    }

    /// Applies a transition validated against this recorder's current state.
    ///
    /// # Errors
    ///
    /// Returns [`TransitionError::Invalid`] when the transition was validated against a
    /// different recorder state.
    pub fn apply_transition(
        &mut self,
        transition: ValidatedRideTransition,
    ) -> Result<(), TransitionError> {
        self.apply_transition_at(transition, self.last_monotonic_milliseconds)
    }

    /// Applies a transition at a monotonic timestamp.
    ///
    /// # Errors
    ///
    /// Returns [`TransitionError::Invalid`] when the transition was validated against a
    /// different recorder state.
    pub fn apply_transition_at(
        &mut self,
        transition: ValidatedRideTransition,
        at_milliseconds: MonotonicMilliseconds,
    ) -> Result<(), TransitionError> {
        if self.state != Some(transition.previous()) {
            return Err(TransitionError::Invalid);
        }
        let state = transition.next();
        let active_interval_generation = match (transition.previous(), state) {
            (
                RideLifecycleState::Paused | RideLifecycleState::Interrupted,
                RideLifecycleState::Active,
            ) => self
                .active_interval_generation
                .checked_add(1)
                .ok_or(TransitionError::Invalid)?,
            _ => self.active_interval_generation,
        };
        let at_milliseconds = clamped_transition_timestamp(
            self.created_at_milliseconds,
            Some(self.last_monotonic_milliseconds),
            at_milliseconds,
        );
        let timing = self.recording_timing().transitioned(
            transition,
            self.created_at_milliseconds,
            at_milliseconds,
        );
        self.paused_at_milliseconds = timing.paused_at_milliseconds();
        self.paused_duration_milliseconds = timing.paused_duration_milliseconds();
        self.completed_duration_milliseconds = timing.completed_duration_milliseconds();
        if (match self.state {
            Some(RideLifecycleState::Paused | RideLifecycleState::Interrupted) => true,
            _ => false,
        }) && state == RideLifecycleState::Active
            && !self.segment_started
            && !self.points.is_empty()
        {
            self.segment_id = self.segment_id.next();
            self.segment_started = true;
        }
        self.active_started_at_milliseconds = match (transition.previous(), state) {
            (
                RideLifecycleState::Active,
                RideLifecycleState::Paused
                | RideLifecycleState::Interrupted
                | RideLifecycleState::Stopped,
            )
            | (
                RideLifecycleState::Paused | RideLifecycleState::Interrupted,
                RideLifecycleState::Stopped,
            ) => None,
            (
                RideLifecycleState::Paused | RideLifecycleState::Interrupted,
                RideLifecycleState::Active,
            ) => Some(at_milliseconds),
            _ => self.active_started_at_milliseconds,
        };
        self.active_interval_generation = active_interval_generation;
        self.last_monotonic_milliseconds = timing.last_monotonic_milliseconds();
        self.state = Some(state);
        Ok(())
    }

    /// Reconciles one connected vehicle identity with the recording.
    #[must_use]
    pub fn observe_vehicle(
        &mut self,
        platform_identifier: &VehicleIdentity,
        at_milliseconds: MonotonicMilliseconds,
    ) -> VehicleAssociation {
        if !(match self.state {
            Some(RideLifecycleState::Active | RideLifecycleState::Paused) => true,
            _ => false,
        }) {
            return VehicleAssociation::RideNotOpen;
        }
        if at_milliseconds < self.last_monotonic_milliseconds {
            return VehicleAssociation::TimestampOutOfOrder;
        }
        if let Some(associated) = self.associated_vehicle.as_ref() {
            return if associated == platform_identifier {
                VehicleAssociation::AlreadyAssociated
            } else {
                VehicleAssociation::IdentityMismatch
            };
        }
        if let Some(candidate) = self.candidate_vehicle.as_ref()
            && candidate != platform_identifier
        {
            return VehicleAssociation::IdentityMismatch;
        }
        self.associated_vehicle = Some(platform_identifier.clone());
        self.candidate_vehicle = None;
        self.associated_at_milliseconds = Some(at_milliseconds);
        VehicleAssociation::Associated
    }

    /// Records confirmed vehicle telemetry without backfilling prior points.
    #[must_use]
    pub fn observe_telemetry(
        &mut self,
        at_milliseconds: MonotonicMilliseconds,
    ) -> TelemetryObservation {
        if !(match self.state {
            Some(RideLifecycleState::Active | RideLifecycleState::Paused) => true,
            _ => false,
        }) {
            return TelemetryObservation::RideNotOpen;
        }
        let Some(associated_at) = self.associated_at_milliseconds else {
            return TelemetryObservation::NotAssociated;
        };
        if at_milliseconds < associated_at || at_milliseconds < self.created_at_milliseconds {
            return TelemetryObservation::TimestampOutOfOrder;
        }
        if self.last_telemetry_at_milliseconds == Some(at_milliseconds) {
            return TelemetryObservation::AlreadyObserved;
        }
        if self
            .last_telemetry_at_milliseconds
            .is_some_and(|previous| at_milliseconds < previous)
        {
            return TelemetryObservation::TimestampOutOfOrder;
        }
        self.last_telemetry_at_milliseconds = Some(at_milliseconds);
        TelemetryObservation::Observed
    }

    /// Returns the telemetry provenance for a point at the supplied monotonic time.
    #[must_use]
    pub fn telemetry_state_at(
        &self,
        at_milliseconds: MonotonicMilliseconds,
    ) -> RouteTelemetryState {
        if self.associated_vehicle.is_none() {
            return RouteTelemetryState::GpsOnly;
        }
        if self
            .associated_at_milliseconds
            .is_some_and(|associated_at| at_milliseconds < associated_at)
        {
            return RouteTelemetryState::GpsOnly;
        }
        let Some(last) = self.last_telemetry_at_milliseconds else {
            return RouteTelemetryState::AssociatedNoTelemetry;
        };
        if at_milliseconds < last {
            return RouteTelemetryState::AssociatedNoTelemetry;
        }
        if at_milliseconds.saturating_sub(last) > TELEMETRY_FRESHNESS_MILLISECONDS {
            RouteTelemetryState::AssociatedStale
        } else {
            RouteTelemetryState::AssociatedFresh
        }
    }

    /// Checks quality and ordering against the latest valid observation.
    #[must_use]
    pub fn check_sample(&self, sample: &LocationSample) -> LocationAdmission {
        route_admission(
            self.active_started_at_milliseconds,
            self.latest_location_observation.as_ref(),
            sample,
        )
    }

    /// Admits a sample for recording after applying the complete route policy.
    ///
    /// # Errors
    ///
    /// Returns the route-admission reason when the sample is not accepted.
    pub fn admit_sample(
        &self,
        sample: LocationSample,
    ) -> Result<AdmittedLocationSample, LocationAdmission> {
        let Some(recording_generation) = self.recording_generation else {
            return Err(LocationAdmission::OutOfOrder);
        };
        match self.check_sample(&sample) {
            LocationAdmission::Accepted => {
                let (segment_id, segment_started, start_reason) = self.next_sample_metadata(sample);
                let boundary = if segment_started {
                    AdmittedLocationBoundary::Start
                } else {
                    AdmittedLocationBoundary::Continue
                };
                Ok(AdmittedLocationSample::new(
                    RideMapPoint::new_with_start_reason(
                        sample,
                        segment_id,
                        self.telemetry_state_at(sample.monotonic_milliseconds()),
                        start_reason,
                    ),
                    boundary,
                    recording_generation,
                    self.active_interval_generation,
                ))
            }
            admission => Err(admission),
        }
    }

    /// Classifies a sample without advancing either the retained or observed baseline.
    #[must_use]
    pub fn classify_sample(&self, sample: LocationSample) -> LocationRecordingDecision {
        let admitted = match self.admit_sample(sample) {
            Ok(admitted) => admitted,
            Err(reason) => return LocationRecordingDecision::Rejected(reason),
        };
        let segment_started = admitted.boundary() == AdmittedLocationBoundary::Start;
        let repeats_retained_values = self.points.last().is_some_and(|previous| {
            sample.same_values(previous.sample())
                && previous.telemetry_state()
                    == self.telemetry_state_at(sample.monotonic_milliseconds())
        });
        if sample.source() == LocationSource::Live && !segment_started && repeats_retained_values {
            LocationRecordingDecision::ObserveClockOnly(ClockOnlyLocationObservation {
                sample,
                recording_generation: admitted.recording_generation(),
                active_interval_generation: self.active_interval_generation,
            })
        } else {
            LocationRecordingDecision::Record(admitted)
        }
    }

    /// Advances validated observation time without changing route points or distance.
    ///
    /// Revalidation prevents stale capabilities from refreshing GPS after intervening
    /// observations, lifecycle changes, or telemetry context changes.
    pub fn observe_clock_only(&mut self, observation: ClockOnlyLocationObservation) -> bool {
        if self.state != Some(RideLifecycleState::Active)
            || self.recording_generation != Some(observation.recording_generation)
            || self.active_interval_generation != observation.active_interval_generation
        {
            return false;
        }
        match self.classify_sample(observation.sample) {
            LocationRecordingDecision::ObserveClockOnly(_) => {}
            LocationRecordingDecision::Record(_) | LocationRecordingDecision::Rejected(_) => {
                return false;
            }
        }
        self.latest_location_observation = Some(observation.sample);
        self.last_monotonic_milliseconds = self
            .last_monotonic_milliseconds
            .max(observation.sample.monotonic_milliseconds());
        true
    }

    /// Retains a material sample, returning whether a route point was added.
    ///
    /// An ordered clock-only observation advances timing and returns `false`.
    pub fn record_sample(&mut self, sample: LocationSample) -> bool {
        if self.state != Some(RideLifecycleState::Active) {
            return false;
        }
        match self.classify_sample(sample) {
            LocationRecordingDecision::Record(admitted) => self.record_admitted_sample(admitted),
            LocationRecordingDecision::ObserveClockOnly(observation) => {
                self.observe_clock_only(observation);
                false
            }
            LocationRecordingDecision::Rejected(_) => false,
        }
    }

    /// Returns whether [`Self::record_admitted_sample`] would retain this sample.
    ///
    /// A `false` result does not mutate. A `true` result stays true until this recorder changes,
    /// so a caller can refuse a full queue before appending to the live tail.
    #[must_use]
    pub fn can_record_admitted_sample(&self, admitted_sample: AdmittedLocationSample) -> bool {
        if !(match self.state {
            Some(
                RideLifecycleState::Active
                | RideLifecycleState::Paused
                | RideLifecycleState::Interrupted
                | RideLifecycleState::Stopped
                | RideLifecycleState::Saved,
            ) => true,
            _ => false,
        }) {
            return false;
        }
        let sample = admitted_sample.sample();
        Some(admitted_sample.recording_generation()) == self.recording_generation
            && !self.points.last().is_some_and(|point| {
                sample.monotonic_milliseconds() <= point.sample().monotonic_milliseconds()
            })
    }

    /// Settles a sample that was admitted while recording was active.
    ///
    /// Durable location writes may complete after a pause, interruption, stop, or save. The
    /// admission capability proves that the sample passed route policy before the write was
    /// queued; the lifecycle check here prevents a stale completion from mutating a discarded
    /// or otherwise closed projection.
    pub fn record_admitted_sample(&mut self, admitted_sample: AdmittedLocationSample) -> bool {
        if !self.can_record_admitted_sample(admitted_sample) {
            return false;
        }
        let sample = admitted_sample.sample();
        let point = admitted_sample.point();
        // A preceding queued boundary may have failed. Summary distance and gap count
        // follow the actual durable predecessor, while the captured point context stays exact.
        let boundary = match self.points.last() {
            Some(previous) if previous.segment_id() == point.segment_id() => {
                AdmittedLocationBoundary::Continue
            }
            Some(_) | None => AdmittedLocationBoundary::Start,
        };
        if boundary == AdmittedLocationBoundary::Start
            && point.segment_start_reason() == RideSegmentStartReason::BackgroundGap
        {
            self.background_gap_count = self
                .background_gap_count
                .saturating_add(BackgroundGapCount::new(1));
        }
        let preserve_resume_boundary = self.segment_started
            && admitted_sample.active_interval_generation() != self.active_interval_generation;
        self.segment_id = self.segment_id.max(if preserve_resume_boundary {
            point.segment_id().next()
        } else {
            point.segment_id()
        });
        let distance = match boundary {
            AdmittedLocationBoundary::Start => DistanceMillimetres::default(),
            AdmittedLocationBoundary::Continue => self
                .points
                .last()
                .map_or(DistanceMillimetres::default(), |previous| {
                    distance_between(previous.sample(), sample)
                }),
        };
        self.summary = RideSummary::from_stored(
            self.summary
                .point_count()
                .saturating_add(RidePointCount::new(1)),
            self.summary.distance().saturating_add(distance).as_u64(),
        );
        self.last_monotonic_milliseconds = self
            .last_monotonic_milliseconds
            .max(sample.monotonic_milliseconds());
        if self.latest_location_observation.is_none_or(|previous| {
            sample.monotonic_milliseconds() > previous.monotonic_milliseconds()
        }) {
            self.latest_location_observation = Some(sample);
        }
        {
            let points = Arc::make_mut(&mut self.points);
            points.push(point);
            if points.len() > MAX_LIVE_ROUTE_POINTS {
                let excess = points.len() - MAX_LIVE_ROUTE_POINTS;
                // Include the edge crossing into the first retained point.
                for edge in points[..=excess].windows(2) {
                    if edge[0].segment_id() == edge[1].segment_id() {
                        self.prior_peak_mm_per_s =
                            self.prior_peak_mm_per_s
                                .max(crate::route_edge_speed_mm_per_s(
                                    edge[0].sample(),
                                    edge[1].sample(),
                                ));
                    }
                }
                points.drain(..excess);
            }
        }
        self.first_point_sequence = RidePointSequence::new(
            self.summary
                .point_count()
                .saturating_sub(RidePointCount::from_usize(self.points.len()))
                .as_u64(),
        );
        self.segment_started = preserve_resume_boundary;
        if self
            .stationary_boundary_at
            .is_some_and(|at| sample.monotonic_milliseconds() > at)
        {
            self.stationary_boundary_at = None;
        }
        true
    }

    fn segment_start_reason_for_sample(
        &self,
        sample: LocationSample,
        next_segment_id: RideMapSegmentId,
    ) -> RideSegmentStartReason {
        if !self.segment_started
            && !self.points.is_empty()
            && self
                .stationary_boundary_at
                .is_some_and(|at| sample.monotonic_milliseconds() > at)
        {
            return RideSegmentStartReason::Stationary;
        }
        if next_segment_id != self.segment_id {
            return RideSegmentStartReason::BackgroundGap;
        }
        if !self.segment_started && self.points.last().is_some() {
            return self
                .points
                .last()
                .map_or(RideSegmentStartReason::Initial, |point| {
                    point.segment_start_reason()
                });
        }
        if self.points.is_empty() {
            return match sample.source() {
                LocationSource::Live => RideSegmentStartReason::Initial,
                LocationSource::PevcapImport => RideSegmentStartReason::ImportBoundary,
            };
        }
        RideSegmentStartReason::Resume
    }
}

#[cfg(test)]
mod tests {
    use super::{
        MonotonicMilliseconds, RideDurationMilliseconds, RideMapRecorder, RideMapSegmentId,
        RidePointSequence, RideRecordingTiming, RideSegmentCount, RideSegmentStartReason,
        TelemetryFreshness, VehicleAssociation, VehicleIdentityError, route_admission,
        telemetry_freshness,
    };
    use crate::{
        Coordinate, LocationAdmission, LocationSample, LocationSource, RideEvent,
        RideLifecycleState, ValidatedRideTransition, VehicleIdentity, WallClockUnixMilliseconds,
    };

    #[test]
    fn telemetry_freshness_uses_exact_shared_boundary_and_rejects_future_receipts() {
        let received = MonotonicMilliseconds::new(1_000);
        assert_eq!(
            telemetry_freshness(
                Some(received),
                MonotonicMilliseconds::new(1_000 + super::TELEMETRY_FRESHNESS_MILLISECONDS),
            ),
            TelemetryFreshness::Fresh,
        );
        assert_eq!(
            telemetry_freshness(
                Some(received),
                MonotonicMilliseconds::new(1_001 + super::TELEMETRY_FRESHNESS_MILLISECONDS),
            ),
            TelemetryFreshness::Stale,
        );
        assert_eq!(
            telemetry_freshness(Some(MonotonicMilliseconds::new(1_001)), received),
            TelemetryFreshness::Unavailable,
        );
        assert_eq!(
            telemetry_freshness(None, MonotonicMilliseconds::new(1_000)),
            TelemetryFreshness::Unavailable,
        );
    }

    #[test]
    fn vehicle_identity_string_parsing_preserves_validation_and_normalization() {
        let identity = "  pev-1  ".parse::<VehicleIdentity>().unwrap();
        assert_eq!(identity.as_str(), "pev-1");
        assert_eq!(VehicleIdentity::try_from("  pev-1  "), Ok(identity));
        for invalid in ["", " \t\n\u{2003}"] {
            assert_eq!(
                invalid.parse::<VehicleIdentity>(),
                Err(VehicleIdentityError)
            );
            assert_eq!(
                VehicleIdentity::try_from(invalid),
                Err(VehicleIdentityError)
            );
        }
    }

    #[test]
    fn imported_recording_does_not_offer_start_as_a_lifecycle_event() {
        assert_eq!(RideLifecycleState::Imported.recording_actions().len(), 0);
    }

    #[test]
    fn importing_a_draft_advances_its_lifecycle_watermark() {
        let timing = RideRecordingTiming::new(
            monotonic(1_000),
            None,
            RideDurationMilliseconds::new(0),
            RideDurationMilliseconds::new(0),
        );
        let transition = RideLifecycleState::Draft
            .transition(RideEvent::Import)
            .expect("draft can be imported");

        let timing = timing.transitioned(transition, monotonic(1_000), monotonic(5_000));

        assert_eq!(timing.last_monotonic_milliseconds(), monotonic(5_000));
    }

    #[test]
    fn stationary_observation_advances_time_without_points_and_resumes_without_bridge() {
        let mut recorder = RideMapRecorder::new();
        recorder.start(monotonic(1_000), None).unwrap();
        assert!(recorder.record_sample(sample(1_100, 40.0)));
        let parked = recorder
            .admit_stationary_sample(sample(1_200, 40.000_01))
            .unwrap();
        assert!(recorder.observe_stationary(parked));
        assert_eq!(recorder.point_count(), 1);
        assert_eq!(
            recorder.latest_location_observation(),
            Some(sample(1_200, 40.000_01))
        );
        let resumed = recorder.admit_sample(sample(1_300, 40.000_02)).unwrap();
        assert_eq!(
            resumed.point().segment_start_reason(),
            RideSegmentStartReason::Stationary
        );
        assert!(recorder.record_admitted_sample(resumed));
        assert_eq!(recorder.summary().distance().as_u64(), 0);
        assert!(recorder.record_sample(sample(1_400, 40.000_03)));
        assert!(recorder.summary().distance().as_u64() > 1_000);
        assert!(
            !recorder.observe_stationary(parked),
            "replayed capability cannot rewind provider evidence"
        );
    }

    #[test]
    fn settling_older_admitted_point_does_not_clear_newer_stationary_boundary() {
        let mut recorder = RideMapRecorder::new();
        recorder.start(monotonic(1_000), None).unwrap();
        assert!(recorder.record_sample(sample(1_100, 40.0)));
        let queued = recorder.admit_sample(sample(1_200, 40.000_01)).unwrap();
        let parked = recorder
            .admit_stationary_sample(sample(1_300, 40.000_02))
            .unwrap();
        assert!(recorder.observe_stationary(parked));
        assert!(recorder.record_admitted_sample(queued));
        let resumed = recorder.admit_sample(sample(1_400, 40.000_03)).unwrap();
        assert_eq!(
            resumed.point().segment_start_reason(),
            RideSegmentStartReason::Stationary
        );
        let distance = recorder.summary().distance();
        assert!(recorder.record_admitted_sample(resumed));
        assert_eq!(recorder.summary().distance(), distance);
    }

    #[test]
    fn explicit_pause_resume_keeps_resume_reason_after_stationary_observation() {
        let mut recorder = RideMapRecorder::new();
        recorder.start(monotonic(1_000), None).unwrap();
        assert!(recorder.record_sample(sample(1_100, 40.0)));
        let parked = recorder
            .admit_stationary_sample(sample(1_200, 40.000_01))
            .unwrap();
        assert!(recorder.observe_stationary(parked));
        let pause = recorder.validate_transition(RideEvent::Pause).unwrap();
        recorder
            .apply_transition_at(pause, monotonic(1_300))
            .unwrap();
        let resume = recorder.validate_transition(RideEvent::Resume).unwrap();
        recorder
            .apply_transition_at(resume, monotonic(1_400))
            .unwrap();
        let moving = recorder.admit_sample(sample(1_500, 40.000_02)).unwrap();
        assert_eq!(
            moving.point().segment_start_reason(),
            RideSegmentStartReason::Resume
        );
        assert!(recorder.record_admitted_sample(moving));
        assert_eq!(recorder.summary().distance().as_u64(), 0);
    }

    #[test]
    fn validated_transition_cannot_be_applied_to_a_different_state() {
        let mut active = RideMapRecorder::new();
        active.start(monotonic(1_000), None).expect("starts");
        let mut paused = RideMapRecorder::new();
        paused.start(monotonic(1_000), None).expect("starts");
        let pause = paused.validate_transition(RideEvent::Pause).unwrap();
        let _ = paused.apply_transition_at(pause, monotonic(2_000));
        let resume = paused.validate_transition(RideEvent::Resume).unwrap();

        assert_eq!(
            active.apply_transition_at(resume, monotonic(3_000)),
            Err(crate::TransitionError::Invalid)
        );
    }

    fn identity(value: &str) -> VehicleIdentity {
        VehicleIdentity::new(value).expect("valid vehicle identity")
    }

    fn monotonic(value: u64) -> MonotonicMilliseconds {
        MonotonicMilliseconds::new(value)
    }

    fn sample(monotonic_ms: u64, latitude: f64) -> LocationSample {
        LocationSample::new(
            Coordinate::from_degrees(latitude, -105.0).expect("valid coordinate"),
            monotonic(monotonic_ms),
            WallClockUnixMilliseconds::new(1_700_000_000_000 + monotonic_ms),
            None,
            LocationSource::Live,
        )
    }

    #[test]
    fn interrupted_point_duration_save_preserves_ordering_and_rejects_invalid_rewrites() {
        let mut recorder = RideMapRecorder::new();
        recorder.start(monotonic(1_000), None).unwrap();
        assert!(recorder.record_sample(sample(10_000, 40.0)));
        assert!(!recorder.record_sample(sample(20_000, 40.0)));
        let interrupt = recorder.validate_transition(RideEvent::Interrupt).unwrap();
        recorder.apply_transition(interrupt).unwrap();

        assert_eq!(
            recorder.save_interrupted_at_recorded_duration(RideDurationMilliseconds::new(20_000)),
            Err(crate::TransitionError::Invalid)
        );
        assert_eq!(recorder.state(), Some(RideLifecycleState::Interrupted));
        assert_eq!(recorder.duration_milliseconds().as_u64(), 19_000);
        recorder
            .save_interrupted_at_recorded_duration(RideDurationMilliseconds::new(9_000))
            .unwrap();
        assert_eq!(recorder.state(), Some(RideLifecycleState::Saved));
        assert_eq!(recorder.duration_milliseconds().as_u64(), 9_000);
        assert_eq!(
            recorder.recording_timing().last_monotonic_milliseconds(),
            monotonic(20_000)
        );
        assert_eq!(recorder.point_count(), 1);
        assert_eq!(
            recorder.save_interrupted_at_recorded_duration(RideDurationMilliseconds::new(0)),
            Err(crate::TransitionError::Invalid)
        );
        assert_eq!(recorder.duration_milliseconds().as_u64(), 9_000);
    }

    #[test]
    fn clock_only_route_observations_preserve_duration_and_continuity() {
        let mut recorder = RideMapRecorder::new();
        recorder.start(monotonic(0), None).unwrap();
        assert!(recorder.record_sample(sample(1_000, 40.0)));
        for second in 2..=71 {
            assert!(!recorder.record_sample(sample(second * 1_000, 40.0)));
        }
        assert_eq!(recorder.point_count(), 1);
        assert_eq!(
            recorder.recording_timing().last_monotonic_milliseconds(),
            monotonic(71_000)
        );
        assert!(recorder.record_sample(sample(72_000, 40.000_01)));
        assert_eq!(recorder.points().last().unwrap().segment_id().value(), 0);
        assert_eq!(recorder.background_gap_count().as_u64(), 0);
    }

    #[test]
    fn clock_only_route_observations_bound_implied_speed_from_latest_observation() {
        let mut recorder = RideMapRecorder::new();
        recorder.start(monotonic(0), None).unwrap();
        recorder.record_sample(sample(1_000, 40.0));
        for second in 2..=71 {
            recorder.record_sample(sample(second * 1_000, 40.0));
        }
        assert_eq!(recorder.point_count(), 1);
        assert_eq!(
            recorder.check_sample(&sample(72_000, 40.01)),
            LocationAdmission::UnrealisticJump
        );
        assert_eq!(
            recorder.check_sample(&sample(70_000, 40.0)),
            LocationAdmission::OutOfOrder
        );
        assert_eq!(
            recorder.check_sample(&sample(71_000, 40.0)),
            LocationAdmission::Duplicate
        );
    }

    #[test]
    fn clock_only_route_observation_after_real_gap_or_resume_retains_boundary() {
        let mut recorder = RideMapRecorder::new();
        recorder.start(monotonic(0), None).unwrap();
        recorder.record_sample(sample(1_000, 40.0));
        assert!(!recorder.record_sample(sample(2_000, 40.0)));
        assert!(recorder.record_sample(sample(32_001, 40.0)));
        assert_eq!(
            recorder.points()[1].segment_start_reason(),
            RideSegmentStartReason::BackgroundGap
        );
        let pause = recorder.validate_transition(RideEvent::Pause).unwrap();
        recorder
            .apply_transition_at(pause, monotonic(33_000))
            .unwrap();
        let resume = recorder.validate_transition(RideEvent::Resume).unwrap();
        recorder
            .apply_transition_at(resume, monotonic(34_000))
            .unwrap();
        assert!(recorder.record_sample(sample(34_000, 40.0)));
        assert_eq!(
            recorder.points()[2].segment_start_reason(),
            RideSegmentStartReason::Resume
        );
    }

    #[test]
    fn clock_only_route_observation_retains_telemetry_context_changes() {
        let mut recorder = RideMapRecorder::new();
        recorder.start(monotonic(0), None).unwrap();
        recorder.record_sample(sample(1_000, 40.0));
        assert!(!recorder.record_sample(sample(2_000, 40.0)));
        assert_eq!(
            recorder.observe_vehicle(&identity("wheel"), monotonic(2_000)),
            VehicleAssociation::Associated
        );
        assert!(recorder.record_sample(sample(3_000, 40.0)));
        assert_eq!(
            recorder.observe_telemetry(monotonic(3_000)),
            super::TelemetryObservation::Observed
        );
        assert!(recorder.record_sample(sample(4_000, 40.0)));
        assert!(!recorder.record_sample(sample(5_000, 40.0)));
        assert!(recorder.record_sample(sample(5_001, 40.0)));
        assert_eq!(recorder.point_count(), 4);
    }

    #[test]
    fn clock_only_route_observation_keeps_exact_accuracy_source_and_coordinate_changes() {
        let mut recorder = RideMapRecorder::new();
        recorder.start(monotonic(0), None).unwrap();
        let make_sample = |at, latitude, accuracy, source| {
            LocationSample::new(
                Coordinate::from_degrees(latitude, -105.0).unwrap(),
                monotonic(at),
                WallClockUnixMilliseconds::new(1_700_000_000_000 + at),
                Some(accuracy),
                source,
            )
        };
        assert!(recorder.record_sample(make_sample(1_000, 40.0, 3_000, LocationSource::Live)));
        assert!(!recorder.record_sample(make_sample(2_000, 40.0, 3_000, LocationSource::Live)));
        assert!(recorder.record_sample(make_sample(3_000, 40.0, 3_001, LocationSource::Live)));
        assert!(recorder.record_sample(make_sample(
            4_000,
            40.000_000_1,
            3_001,
            LocationSource::Live
        )));
        assert!(recorder.record_sample(make_sample(
            5_000,
            40.000_000_1,
            3_001,
            LocationSource::PevcapImport
        )));
        assert_eq!(recorder.point_count(), 4);
    }

    #[test]
    fn clock_only_route_capability_cannot_refresh_replayed_or_rejected_observations() {
        let mut recorder = RideMapRecorder::new();
        recorder.start(monotonic(0), None).unwrap();
        recorder.record_sample(sample(1_000, 40.0));
        let super::LocationRecordingDecision::ObserveClockOnly(observation) =
            recorder.classify_sample(sample(2_000, 40.0))
        else {
            panic!("same native values must classify as clock-only");
        };
        assert!(recorder.observe_clock_only(observation));
        assert!(!recorder.observe_clock_only(observation));
        assert!(!recorder.record_sample(sample(1_999, 40.0)));
        assert!(!recorder.record_sample(sample(2_001, 40.01)));
        assert_eq!(
            recorder.latest_location_observation(),
            Some(sample(2_000, 40.0))
        );
        assert_eq!(
            recorder.recording_timing().last_monotonic_milliseconds(),
            monotonic(2_000)
        );
    }

    #[test]
    fn clock_only_route_quality_uses_monotonic_order_even_when_wall_clock_moves_backwards() {
        let mut recorder = RideMapRecorder::new();
        recorder.start(monotonic(0), None).unwrap();
        recorder.record_sample(sample(1_000, 40.0));
        let wall_clock_reversed = LocationSample::new(
            sample(2_000, 40.0).coordinate(),
            monotonic(2_000),
            WallClockUnixMilliseconds::new(1_700_000_000_500),
            None,
            LocationSource::Live,
        );
        assert!(!recorder.record_sample(wall_clock_reversed));
        assert_eq!(
            recorder.latest_location_observation(),
            Some(wall_clock_reversed)
        );
        assert_eq!(
            recorder.check_sample(&wall_clock_reversed),
            LocationAdmission::Duplicate
        );
    }

    #[test]
    fn clock_only_route_capability_cannot_cross_resume_or_material_baseline_change() {
        for change_location in [false, true] {
            let mut recorder = RideMapRecorder::new();
            recorder.start(monotonic(0), None).unwrap();
            recorder.record_sample(sample(1_000, 40.0));
            let super::LocationRecordingDecision::ObserveClockOnly(observation) =
                recorder.classify_sample(sample(2_000, 40.0))
            else {
                panic!("same native values must classify as clock-only");
            };
            if change_location {
                assert!(recorder.record_sample(sample(1_500, 40.000_01)));
            } else {
                let pause = recorder.validate_transition(RideEvent::Pause).unwrap();
                recorder
                    .apply_transition_at(pause, monotonic(3_000))
                    .unwrap();
                let resume = recorder.validate_transition(RideEvent::Resume).unwrap();
                recorder
                    .apply_transition_at(resume, monotonic(4_000))
                    .unwrap();
            }
            assert!(!recorder.observe_clock_only(observation));
        }
    }

    #[test]
    fn clock_only_route_restoration_requires_dedicated_observation_evidence() {
        let mut recorder = RideMapRecorder::new();
        recorder.start(monotonic(0), None).unwrap();
        recorder.record_sample(sample(1_000, 40.0));
        for second in 2..=71 {
            recorder.record_sample(sample(second * 1_000, 40.0));
        }
        let restore = || {
            RideMapRecorder::restored_with_metadata_and_summary_and_timing(
                RideLifecycleState::Active,
                monotonic(0),
                super::RideMapMetadata::default(),
                recorder.points().to_vec(),
                recorder.summary(),
                recorder.recording_timing(),
            )
        };
        let legacy = restore();
        assert_eq!(
            legacy
                .segment_id_for_sample(&sample(72_000, 40.000_01))
                .value(),
            1
        );
        let mut observed = restore();
        assert!(!observed.restore_location_observation(
            monotonic(71_001),
            WallClockUnixMilliseconds::new(1_700_000_071_001)
        ));
        assert!(observed.restore_location_observation(
            monotonic(71_000),
            WallClockUnixMilliseconds::new(1_700_000_071_000)
        ));
        assert!(!observed.restore_location_observation(
            monotonic(70_000),
            WallClockUnixMilliseconds::new(1_700_000_070_000)
        ));
        assert_eq!(
            observed
                .segment_id_for_sample(&sample(72_000, 40.000_01))
                .value(),
            0
        );
        assert_eq!(
            observed.check_sample(&sample(72_000, 40.01)),
            LocationAdmission::UnrealisticJump
        );
        assert_eq!(observed.point_count(), 1);
    }

    #[test]
    fn clock_only_route_policy_preserves_every_admitted_import_point() {
        let mut recorder = RideMapRecorder::new();
        recorder.start(monotonic(0), None).unwrap();
        for second in 1..=3 {
            let live = sample(second * 1_000, 40.0);
            assert!(recorder.record_sample(LocationSample::new(
                live.coordinate(),
                live.monotonic_milliseconds(),
                live.wall_clock_unix_milliseconds(),
                live.horizontal_accuracy_millimetres(),
                LocationSource::PevcapImport,
            )));
        }
        assert_eq!(recorder.point_count(), 3);
    }

    #[test]
    fn admitted_location_settlement_preserves_the_queued_telemetry_context() {
        let mut recorder = RideMapRecorder::new();
        recorder.start(monotonic(0), None).unwrap();
        assert_eq!(
            recorder.observe_vehicle(&identity("wheel"), monotonic(0)),
            VehicleAssociation::Associated
        );
        assert_eq!(
            recorder.observe_telemetry(monotonic(500)),
            super::TelemetryObservation::Observed
        );
        let admitted = recorder.admit_sample(sample(1_000, 40.0)).unwrap();
        assert_eq!(
            recorder.observe_telemetry(monotonic(1_500)),
            super::TelemetryObservation::Observed
        );
        assert!(recorder.record_admitted_sample(admitted));
        assert_eq!(
            recorder.points()[0].telemetry_state(),
            super::RouteTelemetryState::AssociatedFresh
        );
    }

    #[test]
    fn admitted_location_settlement_preserves_queued_segment_and_future_resume() {
        let mut recorder = RideMapRecorder::new();
        recorder.start(monotonic(0), None).unwrap();
        recorder.record_sample(sample(1_000, 40.0));
        let admitted = recorder.admit_sample(sample(2_000, 40.000_01)).unwrap();
        let pause = recorder.validate_transition(RideEvent::Pause).unwrap();
        recorder
            .apply_transition_at(pause, monotonic(2_500))
            .unwrap();
        let resume = recorder.validate_transition(RideEvent::Resume).unwrap();
        recorder
            .apply_transition_at(resume, monotonic(3_000))
            .unwrap();
        assert!(recorder.record_admitted_sample(admitted));
        assert_eq!(recorder.points()[1].segment_id().value(), 0);
        assert!(recorder.record_sample(sample(4_000, 40.000_02)));
        assert_eq!(recorder.points()[2].segment_id().value(), 1);
        assert_eq!(
            recorder.points()[2].segment_start_reason(),
            RideSegmentStartReason::Resume
        );
    }

    #[test]
    fn admitted_location_capability_cannot_commit_twice() {
        let mut recorder = RideMapRecorder::new();
        recorder.start(monotonic(0), None).unwrap();
        let admitted = recorder.admit_sample(sample(1_000, 40.0)).unwrap();
        assert!(recorder.record_admitted_sample(admitted));
        assert!(!recorder.record_admitted_sample(admitted));
        assert_eq!(recorder.point_count(), 1);
    }

    #[test]
    fn admitted_location_gap_settlement_cannot_consume_a_later_resume_boundary() {
        let mut recorder = RideMapRecorder::new();
        recorder.start(monotonic(0), None).unwrap();
        recorder.record_sample(sample(1_000, 40.0));
        let admitted = recorder.admit_sample(sample(40_000, 40.001)).unwrap();
        let pause = recorder.validate_transition(RideEvent::Pause).unwrap();
        recorder
            .apply_transition_at(pause, monotonic(41_000))
            .unwrap();
        let resume = recorder.validate_transition(RideEvent::Resume).unwrap();
        recorder
            .apply_transition_at(resume, monotonic(42_000))
            .unwrap();
        assert!(recorder.record_admitted_sample(admitted));
        assert_eq!(
            recorder.points()[1].segment_start_reason(),
            RideSegmentStartReason::BackgroundGap
        );
        assert!(recorder.record_sample(sample(43_000, 40.002)));
        assert_eq!(recorder.points()[2].segment_id().value(), 2);
        assert_eq!(
            recorder.points()[2].segment_start_reason(),
            RideSegmentStartReason::Resume
        );
        assert_eq!(recorder.background_gap_count().as_u64(), 1);
    }

    #[test]
    fn admitted_location_capability_cannot_cross_rides_with_identical_clocks() {
        let mut previous = RideMapRecorder::new();
        previous.start(monotonic(0), None).unwrap();
        let admitted = previous.admit_sample(sample(1_000, 40.0)).unwrap();
        let mut replacement = RideMapRecorder::new();
        replacement.start(monotonic(0), None).unwrap();
        assert!(!replacement.record_admitted_sample(admitted));
        let stop = previous.validate_transition(RideEvent::Stop).unwrap();
        previous
            .apply_transition_at(stop, monotonic(2_000))
            .unwrap();
        let save = previous.validate_transition(RideEvent::Save).unwrap();
        previous
            .apply_transition_at(save, monotonic(2_000))
            .unwrap();
        previous.start(monotonic(0), None).unwrap();
        assert!(!previous.record_admitted_sample(admitted));
        assert!(previous.record_sample(sample(1_000, 40.0)));
    }

    #[test]
    fn clock_only_route_capability_cannot_cross_rides_with_identical_clocks() {
        let mut previous = RideMapRecorder::new();
        previous.start(monotonic(0), None).unwrap();
        previous.record_sample(sample(1_000, 40.0));
        let super::LocationRecordingDecision::ObserveClockOnly(observation) =
            previous.classify_sample(sample(2_000, 40.0))
        else {
            panic!("same values classify as a clock-only observation");
        };
        let mut replacement = RideMapRecorder::new();
        replacement.start(monotonic(0), None).unwrap();
        replacement.record_sample(sample(1_000, 40.0));
        assert!(!replacement.observe_clock_only(observation));
    }

    #[test]
    fn admitted_location_continuation_after_failed_boundary_does_not_bridge_segments() {
        for resume in [false, true] {
            let mut durable = RideMapRecorder::new();
            durable.start(monotonic(0), None).unwrap();
            durable.record_sample(sample(1_000, 40.0));
            if resume {
                let pause = durable.validate_transition(RideEvent::Pause).unwrap();
                durable
                    .apply_transition_at(pause, monotonic(2_000))
                    .unwrap();
                let resume = durable.validate_transition(RideEvent::Resume).unwrap();
                durable
                    .apply_transition_at(resume, monotonic(3_000))
                    .unwrap();
            }
            let mut admission = durable.clone();
            let (boundary, continuation) = if resume {
                (sample(3_000, 40.000_1), sample(4_000, 40.000_2))
            } else {
                (sample(40_000, 40.001), sample(41_000, 40.001_1))
            };
            assert!(admission.record_sample(boundary));
            let admitted = admission.admit_sample(continuation).unwrap();
            assert!(durable.record_admitted_sample(admitted));
            assert_eq!(durable.point_count(), 2);
            assert_eq!(durable.summary().distance_millimetres(), 0);
            assert_eq!(durable.background_gap_count().as_u64(), u64::from(!resume));
            assert_eq!(durable.points()[1].segment_id().value(), 1);
            assert_eq!(
                durable.points()[1].segment_start_reason(),
                if resume {
                    RideSegmentStartReason::Resume
                } else {
                    RideSegmentStartReason::BackgroundGap
                }
            );
        }
    }

    #[test]
    fn clamped_transition_timestamp_uses_the_latest_watermark() {
        assert_eq!(
            super::clamped_transition_timestamp(
                monotonic(1_000),
                Some(monotonic(5_000)),
                monotonic(3_000),
            ),
            monotonic(5_000)
        );
    }

    #[test]
    fn recorder_owns_transitions_association_and_sample_admission() {
        let mut recorder = RideMapRecorder::new();
        recorder
            .start(monotonic(1_000), Some(identity("pev-1")))
            .expect("starts");
        assert_eq!(
            recorder
                .validate_transition(RideEvent::Pause)
                .map(ValidatedRideTransition::next),
            Ok(RideLifecycleState::Paused)
        );
        assert_eq!(
            recorder.observe_vehicle(&identity("pev-1"), monotonic(1_001)),
            VehicleAssociation::Associated
        );

        let first = sample(1_001, 40.0);
        assert_eq!(recorder.check_sample(&first), LocationAdmission::Accepted);
        recorder.record_sample(first);
        assert_eq!(recorder.segment_count(), RideSegmentCount::new(1));
        assert_eq!(recorder.check_sample(&first), LocationAdmission::Duplicate);
        assert_eq!(
            recorder.observe_vehicle(&identity("pev-1"), monotonic(1_002)),
            VehicleAssociation::AlreadyAssociated
        );
        assert_eq!(recorder.current_segment_id().value(), 0);
        let _ = recorder.apply_transition_at(
            recorder.validate_transition(RideEvent::Pause).unwrap(),
            monotonic(1_003),
        );
        let _ = recorder.apply_transition_at(
            recorder.validate_transition(RideEvent::Resume).unwrap(),
            monotonic(1_004),
        );
        assert_eq!(recorder.current_segment_id().value(), 1);
        assert_eq!(
            recorder.check_sample(&sample(1_003, 40.000_001)),
            LocationAdmission::OutOfOrder
        );
        assert!(recorder.record_sample(sample(1_004, 40.000_001)));
        assert_eq!(recorder.segment_count(), RideSegmentCount::new(2));
        assert_eq!(
            recorder
                .points()
                .last()
                .map(|point| point.segment_id().value()),
            Some(1)
        );
        assert_eq!(
            recorder.points()[0].segment_start_reason(),
            RideSegmentStartReason::Initial
        );
        assert_eq!(
            recorder.points()[1].segment_start_reason(),
            RideSegmentStartReason::Resume
        );
    }

    #[test]
    fn record_sample_requires_an_active_lifecycle() {
        let first = sample(1_001, 40.0);
        let mut recorder = RideMapRecorder::new();
        assert!(!recorder.record_sample(first));
        assert_eq!(recorder.point_count(), 0);

        recorder.start(monotonic(1_000), None).expect("starts");
        recorder.record_sample(first);
        let pause = recorder
            .validate_transition(RideEvent::Pause)
            .expect("pause validates");
        recorder
            .apply_transition_at(pause, monotonic(1_002))
            .expect("pauses");
        assert!(!recorder.record_sample(sample(1_003, 40.000_001)));
        assert_eq!(recorder.point_count(), 1);
    }

    #[test]
    fn recording_an_ordinary_followup_sample_reports_success() {
        let mut recorder = RideMapRecorder::new();
        recorder.start(monotonic(1_000), None).expect("starts");
        assert!(recorder.record_sample(sample(1_001, 40.0)));
        assert!(recorder.record_sample(sample(2_000, 40.000_001)));
        assert_eq!(recorder.point_count(), 2);
    }

    #[test]
    fn admitted_sample_can_settle_after_stop() {
        let mut recorder = RideMapRecorder::new();
        recorder.start(monotonic(1_000), None).expect("starts");
        let admitted = recorder.admit_sample(sample(1_001, 40.0)).expect("admits");
        let stop = recorder
            .validate_transition(RideEvent::Stop)
            .expect("stop validates");
        recorder
            .apply_transition_at(stop, monotonic(1_002))
            .expect("stops");

        assert!(recorder.record_admitted_sample(admitted));
        assert_eq!(recorder.point_count(), 1);
    }

    #[test]
    fn resumed_segment_does_not_also_start_a_background_gap() {
        let mut recorder = RideMapRecorder::new();
        recorder.start(monotonic(1_000), None).expect("starts");
        assert!(recorder.record_sample(sample(1_001, 40.0)));

        let _ = recorder.apply_transition_at(
            recorder.validate_transition(RideEvent::Pause).unwrap(),
            monotonic(2_000),
        );
        let _ = recorder.apply_transition_at(
            recorder.validate_transition(RideEvent::Resume).unwrap(),
            monotonic(2_000 + super::MAX_GAP_MILLISECONDS + 1),
        );
        assert!(recorder.record_sample(sample(2_000 + super::MAX_GAP_MILLISECONDS + 2, 40.001,)));

        assert_eq!(recorder.current_segment_id().value(), 1);
        assert_eq!(recorder.segment_count(), RideSegmentCount::new(2));
        assert_eq!(recorder.background_gap_count().as_u64(), 0);
        assert_eq!(
            recorder.points()[1].segment_start_reason(),
            RideSegmentStartReason::Resume
        );
    }

    #[test]
    fn interrupted_resume_excludes_the_interruption_gap_and_starts_a_segment() {
        let mut recorder = RideMapRecorder::new();
        recorder.start(monotonic(1_000), None).expect("starts");
        assert!(recorder.record_sample(sample(2_000, 40.0)));
        let _ = recorder.apply_transition_at(
            recorder.validate_transition(RideEvent::Interrupt).unwrap(),
            monotonic(3_000),
        );
        let _ = recorder.apply_transition_at(
            recorder.validate_transition(RideEvent::Resume).unwrap(),
            monotonic(8_000),
        );

        assert_eq!(
            recorder.recording_timing().last_monotonic_milliseconds(),
            monotonic(8_000)
        );
        assert_eq!(
            recorder.duration_milliseconds_at(monotonic(9_000)).as_u64(),
            3_000
        );
        assert_eq!(recorder.current_segment_id().value(), 1);
        assert!(recorder.record_sample(sample(9_001, 40.000_001)));
        assert_eq!(
            recorder
                .points()
                .last()
                .map(|point| point.segment_start_reason()),
            Some(RideSegmentStartReason::Resume)
        );
    }

    #[test]
    fn resume_before_the_first_sample_keeps_the_initial_segment() {
        let mut recorder = RideMapRecorder::new();
        recorder.start(monotonic(1_000), None).expect("starts");
        let _ = recorder.apply_transition_at(
            recorder.validate_transition(RideEvent::Pause).unwrap(),
            monotonic(5_000),
        );
        let _ = recorder.apply_transition_at(
            recorder.validate_transition(RideEvent::Resume).unwrap(),
            monotonic(7_000),
        );

        assert_eq!(recorder.current_segment_id(), RideMapSegmentId::new(0));
        assert!(recorder.record_sample(sample(8_000, 40.0)));
        assert_eq!(recorder.segment_count(), RideSegmentCount::new(1));
        assert_eq!(
            recorder.points()[0].segment_start_reason(),
            RideSegmentStartReason::Initial
        );
    }

    #[test]
    fn duration_ticks_without_location_and_excludes_paused_time() {
        let mut recorder = RideMapRecorder::new();
        recorder.start(monotonic(1_000), None).expect("starts");
        assert_eq!(
            recorder.duration_milliseconds_at(monotonic(5_000)),
            RideDurationMilliseconds::new(4_000)
        );

        let _ = recorder.apply_transition_at(
            recorder.validate_transition(RideEvent::Pause).unwrap(),
            monotonic(5_000),
        );
        assert_eq!(
            recorder.duration_milliseconds_at(monotonic(10_000)),
            RideDurationMilliseconds::new(4_000)
        );

        let _ = recorder.apply_transition_at(
            recorder.validate_transition(RideEvent::Resume).unwrap(),
            monotonic(12_000),
        );
        assert_eq!(
            recorder.duration_milliseconds_at(monotonic(15_000)),
            RideDurationMilliseconds::new(7_000)
        );

        let _ = recorder.apply_transition_at(
            recorder.validate_transition(RideEvent::Stop).unwrap(),
            monotonic(17_000),
        );
        assert_eq!(
            recorder.duration_milliseconds_at(monotonic(20_000)),
            RideDurationMilliseconds::new(9_000)
        );
    }

    #[test]
    fn save_after_stop_preserves_the_terminal_recording_watermark() {
        let mut recorder = RideMapRecorder::new();
        recorder.start(monotonic(1_000), None).expect("starts");
        for (event, at) in [
            (RideEvent::Pause, 2_000),
            (RideEvent::Resume, 4_000),
            (RideEvent::Stop, 5_000),
        ] {
            recorder
                .apply_transition_at(
                    recorder
                        .validate_transition(event)
                        .expect("valid transition"),
                    monotonic(at),
                )
                .expect("transition applies");
        }

        assert_eq!(
            recorder.recording_timing().last_monotonic_milliseconds(),
            monotonic(5_000)
        );

        recorder
            .apply_transition_at(
                recorder
                    .validate_transition(RideEvent::Save)
                    .expect("save is valid"),
                monotonic(9_000),
            )
            .expect("save applies");

        assert_eq!(
            recorder.recording_timing().last_monotonic_milliseconds(),
            monotonic(5_000)
        );
    }

    #[test]
    fn save_after_interruption_preserves_the_interrupted_recording_watermark() {
        let mut recorder = RideMapRecorder::new();
        recorder.start(monotonic(1_000), None).expect("starts");
        recorder
            .apply_transition_at(
                recorder
                    .validate_transition(RideEvent::Interrupt)
                    .expect("interrupt is valid"),
                monotonic(3_000),
            )
            .expect("interrupt applies");

        recorder
            .apply_transition_at(
                recorder
                    .validate_transition(RideEvent::Save)
                    .expect("save is valid"),
                monotonic(8_000),
            )
            .expect("save applies");

        assert_eq!(
            recorder.recording_timing().last_monotonic_milliseconds(),
            monotonic(3_000)
        );
    }

    #[test]
    fn discard_after_stop_preserves_the_terminal_recording_watermark() {
        let mut recorder = RideMapRecorder::new();
        recorder.start(monotonic(1_000), None).expect("starts");
        recorder
            .apply_transition_at(
                recorder
                    .validate_transition(RideEvent::Stop)
                    .expect("stop is valid"),
                monotonic(5_000),
            )
            .expect("stop applies");

        recorder
            .apply_transition_at(
                recorder
                    .validate_transition(RideEvent::Discard)
                    .expect("discard is valid"),
                monotonic(9_000),
            )
            .expect("discard applies");

        assert_eq!(
            recorder.recording_timing().last_monotonic_milliseconds(),
            monotonic(5_000)
        );
    }

    #[test]
    fn association_accepts_a_vehicle_found_during_recording_and_stays_stable() {
        let mut no_candidate = RideMapRecorder::new();
        no_candidate.start(monotonic(1_000), None).expect("starts");
        assert_eq!(
            no_candidate.observe_vehicle(&identity("pev-1"), monotonic(1_001)),
            VehicleAssociation::Associated
        );
        assert_eq!(no_candidate.associated_vehicle(), Some("pev-1"));

        let mut associated = RideMapRecorder::new();
        associated
            .start(monotonic(1_000), Some(identity("pev-1")))
            .expect("starts");
        assert_eq!(
            associated.observe_vehicle(&identity("pev-1"), monotonic(1_001)),
            VehicleAssociation::Associated
        );
        assert_eq!(
            associated.observe_vehicle(&identity("pev-2"), monotonic(1_002)),
            VehicleAssociation::IdentityMismatch
        );
        assert_eq!(associated.associated_vehicle(), Some("pev-1"));
    }

    #[test]
    fn changed_coordinates_at_the_same_monotonic_time_are_out_of_order() {
        let mut recorder = RideMapRecorder::new();
        recorder.start(monotonic(1_000), None).expect("starts");
        let first = sample(1_001, 40.0);
        recorder.record_sample(first);
        let changed = sample(1_001, 40.001);
        assert_eq!(
            recorder.check_sample(&changed),
            LocationAdmission::OutOfOrder
        );
    }

    #[test]
    fn recording_rechecks_admission_before_mutating_the_route() {
        let mut recorder = RideMapRecorder::new();
        recorder.start(monotonic(1_000), None).expect("starts");
        assert!(recorder.record_sample(sample(1_001, 40.0)));

        let unrealistic_jump = sample(1_002, 40.001);
        assert_eq!(
            recorder.check_sample(&unrealistic_jump),
            LocationAdmission::UnrealisticJump
        );
        assert!(!recorder.record_sample(unrealistic_jump));
        assert_eq!(recorder.point_count(), 1);
    }

    #[test]
    fn cached_location_before_recording_start_is_rejected() {
        let mut recorder = RideMapRecorder::new();
        recorder.start(monotonic(10_000), None).expect("starts");
        assert_eq!(
            recorder.check_sample(&sample(9_999, 40.0)),
            LocationAdmission::OutOfOrder
        );
        assert_eq!(
            recorder.check_sample(&sample(10_000, 40.0)),
            LocationAdmission::Accepted
        );
    }

    #[test]
    fn cached_location_from_a_paused_interval_is_rejected_after_resume() {
        let mut recorder = RideMapRecorder::new();
        recorder.start(monotonic(1_000), None).expect("starts");
        let _ = recorder.apply_transition_at(
            recorder.validate_transition(RideEvent::Pause).unwrap(),
            monotonic(2_000),
        );
        let _ = recorder.apply_transition_at(
            recorder.validate_transition(RideEvent::Resume).unwrap(),
            monotonic(4_000),
        );

        assert_eq!(
            recorder.check_sample(&sample(3_000, 40.0)),
            LocationAdmission::OutOfOrder
        );
        assert_eq!(
            recorder.check_sample(&sample(4_000, 40.0)),
            LocationAdmission::Accepted
        );
    }

    #[test]
    fn route_admission_applies_accuracy_and_speed_policy_without_recorder_state() {
        let previous = sample(1_000, 40.0);
        let low_accuracy = LocationSample::new(
            previous.coordinate(),
            1_001,
            1_700_000_000_001,
            Some(100_001),
            LocationSource::Live,
        );
        assert_eq!(
            route_admission(None, Some(&previous), &low_accuracy),
            LocationAdmission::AccuracyTooLow
        );

        let unrealistic_jump = sample(1_001, 40.001);
        assert_eq!(
            route_admission(None, Some(&previous), &unrealistic_jump),
            LocationAdmission::UnrealisticJump
        );
    }

    #[test]
    fn long_location_gap_starts_a_new_segment_without_false_distance() {
        let mut recorder = RideMapRecorder::new();
        recorder.start(monotonic(1_000), None).expect("starts");
        recorder.record_sample(sample(1_001, 40.0));
        let second = sample(40_000, 40.001);
        assert_eq!(recorder.segment_id_for_sample(&second).value(), 1);
        assert_eq!(recorder.check_sample(&second), LocationAdmission::Accepted);
        assert!(recorder.record_sample(second));
        assert_eq!(recorder.current_segment_id().value(), 1);
        assert_eq!(recorder.segment_count(), RideSegmentCount::new(2));
        assert_eq!(recorder.summary().distance_millimetres(), 0);
        assert_eq!(
            recorder.points()[1].segment_start_reason(),
            RideSegmentStartReason::BackgroundGap
        );
    }

    #[test]
    fn candidate_segment_id_matches_the_recorded_segment_after_a_gap() {
        let mut recorder = RideMapRecorder::new();
        recorder.start(monotonic(1_000), None).expect("starts");
        recorder.record_sample(sample(1_001, 40.0));
        let candidate = sample(40_000, 40.001);

        assert_eq!(recorder.segment_id_for_sample(&candidate).value(), 1);
        recorder.record_sample(candidate);
        assert_eq!(recorder.points().last().unwrap().segment_id().value(), 1);
    }

    #[test]
    fn location_before_association_is_gps_only() {
        let mut recorder = RideMapRecorder::new();
        recorder.start(monotonic(1_000), None).expect("starts");
        assert_eq!(
            recorder.observe_vehicle(&identity("pev-1"), monotonic(5_000)),
            VehicleAssociation::Associated
        );

        assert_eq!(
            recorder.telemetry_state_at(monotonic(2_000)),
            super::RouteTelemetryState::GpsOnly
        );
        assert_eq!(
            recorder.telemetry_state_at(monotonic(5_000)),
            super::RouteTelemetryState::AssociatedNoTelemetry
        );
    }

    #[test]
    fn live_projection_retains_tail_without_losing_summary_or_sequence() {
        let mut recorder = RideMapRecorder::new();
        recorder.start(monotonic(1_000), None).expect("starts");
        for index in 0..(u32::try_from(super::MAX_LIVE_ROUTE_POINTS).expect("bounded") + 2) {
            let monotonic = 1_001 + u64::from(index);
            let latitude = 40.0 + (f64::from(index) * 0.000_000_1);
            let point = sample(monotonic, latitude);
            assert_eq!(recorder.check_sample(&point), LocationAdmission::Accepted);
            recorder.record_sample(point);
        }

        assert_eq!(recorder.points().len(), super::MAX_LIVE_ROUTE_POINTS);
        assert_eq!(
            recorder.point_count(),
            (super::MAX_LIVE_ROUTE_POINTS + 2) as u64
        );
        assert_eq!(recorder.first_point_sequence(), RidePointSequence::new(2));
        assert!(recorder.prior_peak_mm_per_s().is_some_and(|peak| peak > 0));
        assert_eq!(
            recorder
                .points()
                .first()
                .map(|point| point.sample().monotonic_milliseconds()),
            Some(monotonic(1_003))
        );
    }

    #[test]
    fn recording_a_late_sample_does_not_move_the_monotonic_watermark_backwards() {
        let mut recorder = RideMapRecorder::new();
        recorder.start(monotonic(1_000), None).expect("starts");
        let _ = recorder.apply_transition_at(
            recorder.validate_transition(RideEvent::Pause).unwrap(),
            monotonic(3_000),
        );
        let _ = recorder.apply_transition_at(
            recorder.validate_transition(RideEvent::Resume).unwrap(),
            monotonic(5_000),
        );

        recorder.record_sample(sample(4_000, 40.0));

        assert_eq!(
            recorder.duration_milliseconds(),
            RideDurationMilliseconds::new(2_000)
        );
    }
}
