#![cfg_attr(test, allow(clippy::disallowed_macros))]
#![forbid(unsafe_code)]
#![deny(rustdoc::broken_intra_doc_links)]
#![warn(missing_docs)]
#![cfg_attr(
    not(test),
    deny(clippy::expect_used, clippy::panic, clippy::unwrap_used)
)]

//! Rust-owned ride recording and geospatial domain primitives.

mod charging;
mod charging_stop;
pub use charging_stop::{
    CHARGING_STOP_PROMPT_RADIUS_MILLIMETRES, ChargingStopDecision, ChargingStopEvidence,
    ChargingStopObservation, ChargingStopPrompt, ChargingStopPrompts, ChargingStopSuppression,
};
mod charging_connector_catalogue;
pub use charging_connector_catalogue::charging_connector_choices;
mod charging_connector_prevalence;
pub use charging_connector_prevalence::ChargingConnectorPrevalence;
mod charging_location;
pub use charging_location::{
    CHARGING_LOCATION_FIX_MAXIMUM_AGE_SECONDS, ChargingLocationFix, select_charging_location_fix,
};
mod charging_identity;
pub use charging_identity::{ChargingProvenance, ChargingSpot, ChargingSpotId};
mod charging_power_draft;
pub use charging_power_draft::{
    CHARGING_OUTLET_CATALOGUE_VERSION, ChargingCountry, ChargingPowerDraft, ChargingSupplyKind,
    DraftChargingSupply, charging_outlet_choices,
};
mod charging_details;
pub use charging::{
    AccessNote, AccessNoteError, ChargingCost, ChargingSubmission, ChargingVote,
    MAX_ACCESS_NOTE_BYTES, NewChargingSpot,
};
pub use charging_details::{
    ChargingConnector, ChargingDetails, ChargingInputError, ChargingPaidTerms, ChargingPrice,
    ChargingPriceBasis, ChargingSupply, ChargingVenue, ConnectorLabel, OutletCount, SupplyVoltage,
};
mod coordinate;
pub use coordinate::{Coordinate, CoordinateError, LatitudeE7, LongitudeE7};
mod elapsed_time;
pub use elapsed_time::{
    ElapsedTimeContinuation, ElapsedTimeError, ElapsedTimeMilliseconds, ElapsedTimeStateParts,
    ElapsedTimeSummary,
};
mod lifecycle;
pub use lifecycle::{RideEvent, RideLifecycleState, TransitionError, ValidatedRideTransition};
mod map_geojson;
pub use map_geojson::{
    EMPTY_FEATURE_COLLECTION, GeoJsonPoint, GeoJsonPointProperties, line_string_feature_collection,
    point_feature_collection,
};
mod location;
pub use location::{
    AdmittedLocationSample, LocationAdmission, LocationSample, LocationSource,
    MonotonicMilliseconds, WallClockUnixMilliseconds,
};
mod moving_time;
pub use moving_time::{
    MovingTimeAvailability, MovingTimeContinuation, MovingTimeError, MovingTimeObservation,
    MovingTimeSource, MovingTimeSourceStateParts, MovingTimeStateParts, MovingTimeSummary,
};
mod summary;
pub use summary::{
    AverageSpeedMillimetresPerSecond, DistanceMillimetres, RidePointCount, RideSummary,
    distance_between, distance_between_millimetres,
};
mod share_privacy;
pub use share_privacy::{
    SHARE_ROUTE_RADII_M, ShareRouteIndex, ShareRoutePoint, ShareRouteZone, TrimmedSharedRoute,
    build_route_geojson, trim_shared_route, trimmed_shared_route,
};
mod recording;
pub use recording::{
    BackgroundGapCount, ClockOnlyLocationObservation, LocationRecordingDecision,
    MAX_GAP_MILLISECONDS, MAX_LIVE_ROUTE_POINTS, RideDurationMilliseconds, RideMapMetadata,
    RideMapPoint, RideMapRecorder, RideMapSegmentId, RidePointSequence, RideRecordingTiming,
    RideSegmentCount, RideSegmentStartReason, RouteTelemetryState, StationaryLocationObservation,
    TELEMETRY_FRESHNESS_MILLISECONDS, TelemetryFreshness, TelemetryObservation, VehicleAssociation,
    VehicleIdentity, VehicleIdentityError, clamped_transition_timestamp, route_admission,
    telemetry_freshness,
};
mod projection;
pub use projection::{
    MAX_ROUTE_DISPLAY_POINTS, RouteCameraBounds, RouteCameraRegion, RouteDisplayBudget,
    RouteDisplayPoint, RouteEndpointMetadata, RoutePrivacyClass, RoutePrivacyGridE7,
    RoutePrivacyPolicy, RouteProjectionAccumulator, RouteProjectionError,
    RouteSegmentDisplayMetadata, RouteSpeedColoredSegment, RouteViewport,
    build_speed_colored_route_segments, count_segment_runs, project_route_points,
    project_route_points_cancellable, project_route_points_from_iter,
    project_route_tail_cancellable, route_camera_region, route_camera_region_with_privacy,
    route_edge_speed_mm_per_s, route_endpoint_metadata, route_segment_display_metadata,
};
mod recovery;
pub use recovery::{
    EXPLICIT_PAUSE_PERSISTENCE_WINDOW, INTERRUPTED_RIDE_RESUME_WINDOW, RideAppPresence,
    RideAppPresenceOrder, RideInactivityEligibility, RideInactivityEvidence,
    RideInactivityEvidenceError, RideRecoveryDecision, RideRecoveryKind, ride_recovery_decision,
};

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::{
        AverageSpeedMillimetresPerSecond, BackgroundGapCount, Coordinate, DistanceMillimetres,
        LatitudeE7, LocationAdmission, LocationSample, LocationSource, LongitudeE7,
        MAX_ROUTE_DISPLAY_POINTS, MonotonicMilliseconds, RideEvent, RideLifecycleState,
        RideMapPoint, RideMapRecorder, RideMapSegmentId, RidePointCount, RidePointSequence,
        RideSummary, RouteCameraBounds, RouteDisplayBudget, RoutePrivacyClass, RoutePrivacyGridE7,
        RoutePrivacyPolicy, RouteProjectionError, RouteTelemetryState, RouteViewport,
        TransitionError, VehicleIdentity, WallClockUnixMilliseconds, project_route_points,
        project_route_points_cancellable, route_camera_region, route_camera_region_with_privacy,
        route_endpoint_metadata,
    };

    #[test]
    fn coordinate_rejects_non_finite_and_out_of_range_values() {
        assert!(Coordinate::from_degrees(40.0, -105.0).is_ok());
        assert!(Coordinate::from_degrees(f64::NAN, -105.0).is_err());
        assert!(Coordinate::from_degrees(91.0, -105.0).is_err());
        assert!(Coordinate::from_degrees(40.0, 181.0).is_err());
    }

    #[test]
    fn coordinate_uses_fixed_point_degree_values() {
        let coordinate = Coordinate::from_degrees(40.123_456_7, -105.765_432_1).unwrap();
        assert_eq!(coordinate.latitude(), LatitudeE7::new(401_234_567));
        assert_eq!(coordinate.longitude(), LongitudeE7::new(-1_057_654_321));
    }

    #[test]
    fn background_gap_count_is_typed_and_saturating() {
        let count = BackgroundGapCount::new(u64::MAX).saturating_add(BackgroundGapCount::new(1));
        assert_eq!(count.as_u64(), u64::MAX);
    }

    #[test]
    fn ride_lifecycle_accepts_only_valid_transitions() {
        let state = RideLifecycleState::Draft;
        let state = state.apply(RideEvent::Start).unwrap();
        let state = state.apply(RideEvent::Pause).unwrap();
        let state = state.apply(RideEvent::Resume).unwrap();
        let state = state.apply(RideEvent::Stop).unwrap();
        assert_eq!(state.apply(RideEvent::Save), Ok(RideLifecycleState::Saved));
        assert_eq!(state.apply(RideEvent::Pause), Err(TransitionError::Invalid));
    }

    #[test]
    fn interrupted_ride_can_be_resumed() {
        let state = RideLifecycleState::Draft
            .apply(RideEvent::Start)
            .and_then(|state| state.apply(RideEvent::Interrupt))
            .and_then(|state| state.apply(RideEvent::Resume));
        assert_eq!(state, Ok(RideLifecycleState::Active));
    }

    #[test]
    fn location_admission_deduplicates_repeated_samples() {
        let coordinate = Coordinate::from_degrees(40.0, -105.0).unwrap();
        let sample = LocationSample::new(
            coordinate,
            MonotonicMilliseconds::new(1_000),
            WallClockUnixMilliseconds::new(1_700_000_000_000),
            Some(3_000),
            LocationSource::PevcapImport,
        );
        assert_eq!(sample.admission(None), LocationAdmission::Accepted);
        assert_eq!(
            sample.admission(Some(&sample)),
            LocationAdmission::Duplicate
        );
    }

    #[test]
    fn ride_summary_counts_points_and_distance() {
        let first = LocationSample::new(
            Coordinate::from_degrees(40.0, -105.0).unwrap(),
            MonotonicMilliseconds::new(1_000),
            WallClockUnixMilliseconds::new(1_700_000_000_000),
            None,
            LocationSource::Live,
        );
        let second = LocationSample::new(
            Coordinate::from_degrees(40.0, -104.999).unwrap(),
            MonotonicMilliseconds::new(2_000),
            WallClockUnixMilliseconds::new(1_700_000_001_000),
            None,
            LocationSource::Live,
        );
        let summary = RideSummary::from_samples(&[first, second]);
        assert_eq!(summary.point_count().as_u64(), 2);
        assert!(summary.distance_millimetres() > 80_000);
        assert!(summary.distance_millimetres() < 100_000);
    }

    #[test]
    fn ride_point_count_keeps_count_arithmetic_typed_and_saturating() {
        let count = RidePointCount::from_usize(3);
        assert_eq!(count.saturating_add(RidePointCount::new(2)).as_u64(), 5);
        assert_eq!(count.saturating_sub(RidePointCount::new(4)).as_u64(), 0);
        assert!(RidePointCount::default().is_zero());
    }

    #[test]
    fn distance_keeps_arithmetic_typed_and_saturating() {
        let distance = DistanceMillimetres::new(u64::MAX - 1);
        assert_eq!(
            distance
                .saturating_add(DistanceMillimetres::new(2))
                .as_u64(),
            u64::MAX
        );
    }

    #[test]
    fn ride_summary_derives_average_speed_from_persisted_distance_and_duration() {
        let summary = RideSummary::from_stored(RidePointCount::new(2), 10_000);

        assert_eq!(
            summary
                .average_speed_millimetres_per_second(2_000)
                .map(AverageSpeedMillimetresPerSecond::as_u64),
            Some(5_000)
        );
        assert_eq!(summary.average_speed_millimetres_per_second(0), None);
        assert_eq!(
            RideSummary::from_stored(RidePointCount::new(2), 0)
                .average_speed_millimetres_per_second(2_000),
            None
        );
    }

    #[test]
    fn vehicle_identity_rejects_blank_values_and_trims_boundaries() {
        assert_eq!(
            VehicleIdentity::new("  NF2557 "),
            Some(VehicleIdentity::new("NF2557").expect("test identity is valid"))
        );
        assert_eq!(VehicleIdentity::new("   "), None);
    }

    #[test]
    fn route_projection_is_bounded_and_privacy_classified() {
        let mut recorder = RideMapRecorder::new();
        recorder
            .start(MonotonicMilliseconds::new(1_000), None)
            .unwrap();
        for (offset, latitude) in [(0, 40.0), (1_000, 40.0001), (2_000, 40.0002)] {
            let sample = LocationSample::new(
                Coordinate::from_degrees(latitude, -105.0).unwrap(),
                MonotonicMilliseconds::new(1_000 + offset),
                WallClockUnixMilliseconds::new(1_700_000_000_000 + offset),
                None,
                LocationSource::Live,
            );
            assert_eq!(recorder.check_sample(&sample), LocationAdmission::Accepted);
            recorder.record_sample(sample);
        }
        let viewport = RouteViewport::new(
            LatitudeE7::new(400_000_000),
            LatitudeE7::new(400_002_000),
            LongitudeE7::new(-1_050_000_000),
            LongitudeE7::new(-1_049_999_000),
        )
        .unwrap();
        let projection = project_route_points(
            recorder.points(),
            recorder.first_point_sequence(),
            Some(viewport),
            RouteDisplayBudget::new(2).unwrap(),
            RoutePrivacyPolicy::grid(RoutePrivacyGridE7::new(1_000).unwrap()),
        );
        assert_eq!(projection.len(), 2);
        assert!(
            projection
                .iter()
                .all(|point| point.privacy_class() == RoutePrivacyClass::GridRedacted)
        );
    }

    #[test]
    fn route_projection_rejects_unbounded_configuration() {
        assert!(RouteDisplayBudget::new(0).is_none());
        assert!(RouteDisplayBudget::new(MAX_ROUTE_DISPLAY_POINTS + 1).is_none());
        assert!(
            RouteViewport::new(
                LatitudeE7::new(400_001_000),
                LatitudeE7::new(400_000_000),
                LongitudeE7::new(-1_050_000_000),
                LongitudeE7::new(-1_049_999_000),
            )
            .is_none()
        );
        assert!(RoutePrivacyGridE7::new(7).is_none());
    }

    #[test]
    fn route_endpoint_metadata_does_not_promote_viewport_interior_points() {
        let mut recorder = RideMapRecorder::new();
        recorder
            .start(MonotonicMilliseconds::new(1_000), None)
            .unwrap();
        for (offset, latitude) in [(0, 40.0), (1_000, 40.0001), (2_000, 40.0002)] {
            let sample = LocationSample::new(
                Coordinate::from_degrees(latitude, -105.0).unwrap(),
                MonotonicMilliseconds::new(1_000 + offset),
                WallClockUnixMilliseconds::new(1_700_000_000_000 + offset),
                None,
                LocationSource::Live,
            );
            assert_eq!(recorder.check_sample(&sample), LocationAdmission::Accepted);
            recorder.record_sample(sample);
        }

        let viewport = RouteViewport::new(
            LatitudeE7::new(400_001_000),
            LatitudeE7::new(400_001_000),
            LongitudeE7::new(-1_050_000_000),
            LongitudeE7::new(-1_049_999_000),
        )
        .unwrap();
        let endpoints = route_endpoint_metadata(
            recorder
                .points()
                .iter()
                .copied()
                .enumerate()
                .map(|(offset, point)| (RidePointSequence::new(offset as u64), point)),
            recorder.point_count(),
            Some(viewport),
        );

        assert_eq!(
            endpoints.start_sequence().map(RidePointSequence::as_u64),
            Some(0)
        );
        assert_eq!(
            endpoints.end_sequence().map(RidePointSequence::as_u64),
            Some(2)
        );
        assert!(!endpoints.start_visible());
        assert!(!endpoints.end_visible());
    }

    #[test]
    fn route_endpoint_metadata_keeps_canonical_sequence_for_a_budgeted_route() {
        let mut recorder = RideMapRecorder::new();
        recorder
            .start(MonotonicMilliseconds::new(1_000), None)
            .unwrap();
        for (offset, latitude) in [(0, 40.0), (1_000, 40.0001), (2_000, 40.0002)] {
            let sample = LocationSample::new(
                Coordinate::from_degrees(latitude, -105.0).unwrap(),
                MonotonicMilliseconds::new(1_000 + offset),
                WallClockUnixMilliseconds::new(1_700_000_000_000 + offset),
                None,
                LocationSource::Live,
            );
            assert_eq!(recorder.check_sample(&sample), LocationAdmission::Accepted);
            recorder.record_sample(sample);
        }

        let endpoints = route_endpoint_metadata(
            recorder
                .points()
                .iter()
                .copied()
                .enumerate()
                .map(|(offset, point)| (RidePointSequence::new(offset as u64), point)),
            recorder.point_count(),
            None,
        );
        let projection = project_route_points(
            recorder.points(),
            recorder.first_point_sequence(),
            None,
            RouteDisplayBudget::new(1).unwrap(),
            RoutePrivacyPolicy::Precise,
        );

        assert_eq!(
            projection
                .iter()
                .map(|point| point.sequence().as_u64())
                .collect::<Vec<_>>(),
            [0]
        );
        assert_eq!(
            endpoints.start_sequence().map(RidePointSequence::as_u64),
            Some(0)
        );
        assert_eq!(
            endpoints.end_sequence().map(RidePointSequence::as_u64),
            Some(2)
        );
        assert!(endpoints.start_visible());
        assert!(endpoints.end_visible());
    }

    #[test]
    fn project_route_points_attaches_speed_intensity_tiers_and_hides_them_when_grid_redacted() {
        let make_point = |lat_e7: i32, mono_ms: u64, wall_ms: u64, segment_id: u64| {
            RideMapPoint::new(
                LocationSample::new(
                    Coordinate::from_fixed_parts(lat_e7, -1_050_000_000).unwrap(),
                    MonotonicMilliseconds::new(mono_ms),
                    WallClockUnixMilliseconds::new(wall_ms),
                    None,
                    LocationSource::Live,
                ),
                RideMapSegmentId::new(segment_id),
                RouteTelemetryState::GpsOnly,
            )
        };
        let wall0 = 1_700_000_000_000_u64;
        // 1e-4 deg lat ~= 11.12 m. Over 1 s:
        // - slow step: 300 e7 (~3.3 m/s -> Cruise)
        // - fast step: 1_400 e7 (~15.6 m/s -> Send, reference peak)
        // - gap > 5s: reset to Unknown
        // - segment boundary: reset to Unknown
        let points = [
            make_point(400_000_000, 1_000, wall0, 0),
            make_point(400_000_300, 2_000, wall0 + 1_000, 0),
            make_point(400_001_700, 3_000, wall0 + 2_000, 0),
            make_point(400_002_000, 10_000, wall0 + 9_000, 0),
            make_point(400_002_300, 11_000, wall0 + 10_000, 1),
            make_point(400_003_200, 12_000, wall0 + 11_000, 1),
        ];

        let precise = project_route_points(
            &points,
            RidePointSequence::new(0),
            None,
            RouteDisplayBudget::new(16).unwrap(),
            RoutePrivacyPolicy::Precise,
        );
        assert_eq!(precise.len(), 6);
        assert_eq!(
            precise[0].speed_intensity(),
            cutout_core::RideSpeedIntensityTier::Unknown
        );
        assert_eq!(
            precise[1].speed_intensity(),
            cutout_core::RideSpeedIntensityTier::Cruise
        );
        assert_eq!(
            precise[2].speed_intensity(),
            cutout_core::RideSpeedIntensityTier::Send
        );
        assert_eq!(
            precise[3].speed_intensity(),
            cutout_core::RideSpeedIntensityTier::Unknown
        );
        assert_eq!(
            precise[4].speed_intensity(),
            cutout_core::RideSpeedIntensityTier::Unknown
        );
        assert_eq!(
            precise[5].speed_intensity(),
            cutout_core::RideSpeedIntensityTier::Fast
        );

        let tail = super::project_route_tail_cancellable(
            &points[4..],
            RidePointSequence::new(4),
            None,
            RouteDisplayBudget::new(16).unwrap(),
            RoutePrivacyPolicy::Precise,
            super::route_edge_speed_mm_per_s(points[1].sample(), points[2].sample()),
            || false,
        )
        .unwrap();
        assert_eq!(tail[1].speed_intensity(), precise[5].speed_intensity());

        let redacted = project_route_points(
            &points,
            RidePointSequence::new(0),
            None,
            RouteDisplayBudget::new(16).unwrap(),
            RoutePrivacyPolicy::Grid(RoutePrivacyGridE7::new(10_000).unwrap()),
        );
        assert!(
            redacted.iter().all(
                |point| point.speed_intensity() == cutout_core::RideSpeedIntensityTier::Unknown
            )
        );
        assert_eq!(
            crate::build_speed_colored_route_segments(&redacted),
            Vec::new()
        );

        // Verify temporal gap (>5s inside segment 0) breaks continuity and splits colored slices.
        assert!(!precise[3].connected_to_previous());
        let colored = crate::build_speed_colored_route_segments(&precise);
        assert_eq!(colored.len(), 3);
        assert_eq!(colored[0].tier, cutout_core::RideSpeedIntensityTier::Cruise);
        assert_eq!(colored[1].tier, cutout_core::RideSpeedIntensityTier::Send);
        assert_eq!(colored[2].tier, cutout_core::RideSpeedIntensityTier::Fast);
    }

    #[test]
    fn project_route_points_preserves_speed_tiers_across_viewport_and_backward_ntp() {
        let make_point = |lat_e7: i32, mono_ms: u64, wall_ms: u64, segment_id: u64| {
            RideMapPoint::new(
                LocationSample::new(
                    Coordinate::from_fixed_parts(lat_e7, -1_050_000_000).unwrap(),
                    MonotonicMilliseconds::new(mono_ms),
                    WallClockUnixMilliseconds::new(wall_ms),
                    None,
                    LocationSource::Live,
                ),
                RideMapSegmentId::new(segment_id),
                RouteTelemetryState::GpsOnly,
            )
        };
        let wall0 = 1_700_000_000_000_u64;
        let points = [
            make_point(400_000_000, 1_000, wall0, 0),
            make_point(400_000_300, 2_000, wall0 + 1_000, 0),
            make_point(400_001_700, 3_000, wall0 + 2_000, 0),
        ];

        // Zooming into only the slow Cruise point (sequence 1) must preserve its canonical Cruise
        // tier rather than promoting it to Send or dropping to Unknown across viewport entry.
        let slow_viewport = RouteViewport::new(
            LatitudeE7::new(400_000_200),
            LatitudeE7::new(400_000_500),
            LongitudeE7::new(-1_050_100_000),
            LongitudeE7::new(-1_049_900_000),
        )
        .unwrap();
        let zoomed = project_route_points(
            &points,
            RidePointSequence::new(0),
            Some(slow_viewport),
            RouteDisplayBudget::new(16).unwrap(),
            RoutePrivacyPolicy::Precise,
        );
        assert_eq!(zoomed.len(), 1);
        assert_eq!(zoomed[0].sequence().as_u64(), 1);
        assert_eq!(
            zoomed[0].speed_intensity(),
            cutout_core::RideSpeedIntensityTier::Cruise
        );

        // Backward wall-clock NTP step with forward monotonic clock must not underflow/panic.
        let backward_ntp = [
            make_point(400_000_000, 1_000, 10_000, 0),
            make_point(400_001_400, 2_000, 9_000, 0),
        ];
        let ntp_projected = project_route_points(
            &backward_ntp,
            RidePointSequence::new(0),
            None,
            RouteDisplayBudget::new(8).unwrap(),
            RoutePrivacyPolicy::Precise,
        );
        assert_eq!(ntp_projected.len(), 2);
        assert_eq!(
            ntp_projected[1].speed_intensity(),
            cutout_core::RideSpeedIntensityTier::Send
        );
    }

    #[test]
    fn route_endpoint_metadata_uses_supplied_sequences_for_noncontiguous_points() {
        let sample = |latitude| {
            LocationSample::new(
                Coordinate::from_degrees(latitude, -105.0).unwrap(),
                MonotonicMilliseconds::new(1_000),
                WallClockUnixMilliseconds::new(1_700_000_000_000),
                None,
                LocationSource::Live,
            )
        };
        let points = [
            (
                RidePointSequence::new(4),
                RideMapPoint::new(
                    sample(40.0),
                    RideMapSegmentId::new(0),
                    RouteTelemetryState::GpsOnly,
                ),
            ),
            (
                RidePointSequence::new(9),
                RideMapPoint::new(
                    sample(40.0001),
                    RideMapSegmentId::new(0),
                    RouteTelemetryState::GpsOnly,
                ),
            ),
        ];
        let endpoints = route_endpoint_metadata(points, 10, None);

        assert!(!endpoints.start_visible());
        assert!(endpoints.end_visible());
        assert_eq!(endpoints.start_sequence(), Some(RidePointSequence::new(0)));
        assert_eq!(endpoints.end_sequence(), Some(RidePointSequence::new(9)));
    }

    #[test]
    fn route_camera_region_uses_short_antimeridian_interval() {
        let region = route_camera_region([
            Coordinate::from_degrees(10.0, 179.9).unwrap(),
            Coordinate::from_degrees(10.2, -179.9).unwrap(),
        ])
        .unwrap();

        assert!((region.center_latitude_degrees() - 10.1).abs() < f64::EPSILON);
        assert!(region.center_longitude_degrees().abs() > 179.9);
        assert!((region.longitude_span_degrees() - 0.27).abs() < 0.000_001);
        assert!((region.latitude_span_degrees() - 0.27).abs() < 0.000_001);
    }

    #[test]
    fn route_camera_region_is_absent_for_an_empty_projection() {
        assert!(route_camera_region(std::iter::empty()).is_none());
    }

    #[test]
    fn route_camera_region_keeps_a_single_point_visible() {
        let coordinate = Coordinate::from_degrees(40.0, -105.0).unwrap();
        let region = route_camera_region([coordinate]).unwrap();

        assert!((region.center_latitude_degrees() - 40.0).abs() < f64::EPSILON);
        assert!((region.center_longitude_degrees() + 105.0).abs() < f64::EPSILON);
        assert!((region.latitude_span_degrees() - 0.002).abs() < f64::EPSILON);
        assert!((region.longitude_span_degrees() - 0.002).abs() < f64::EPSILON);
        assert_eq!(region.centered_on(coordinate), region);
    }

    #[test]
    fn route_camera_bounds_keep_positive_longitude_routes_visible() {
        let mut bounds = RouteCameraBounds::new();
        bounds.include(Coordinate::from_degrees(10.0, 100.0).unwrap());
        bounds.include(Coordinate::from_degrees(20.0, 170.0).unwrap());

        let region = bounds.region().unwrap();
        assert!((region.center_latitude_degrees() - 15.0).abs() < f64::EPSILON);
        assert!((region.center_longitude_degrees() - 135.0).abs() < f64::EPSILON);
        assert!((region.latitude_span_degrees() - 13.5).abs() < f64::EPSILON);
        assert!((region.longitude_span_degrees() - 94.5).abs() < f64::EPSILON);
    }

    #[test]
    fn route_camera_bounds_keep_route_ordered_antimeridian_interval() {
        let mut bounds = RouteCameraBounds::new();
        bounds.include(Coordinate::from_degrees(10.0, 179.9).unwrap());
        bounds.include(Coordinate::from_degrees(10.2, -179.9).unwrap());

        let region = bounds.region().unwrap();
        assert!((region.center_latitude_degrees() - 10.1).abs() < f64::EPSILON);
        assert!(region.center_longitude_degrees().abs() > 179.9);
        assert!((region.longitude_span_degrees() - 0.27).abs() < 0.000_001);
        assert!((region.latitude_span_degrees() - 0.27).abs() < 0.000_001);
    }

    #[test]
    fn route_camera_bounds_do_not_accumulate_exact_antipodal_ties() {
        for longitudes in [
            [0.0, 180.0, 0.0].as_slice(),
            [0.0, -180.0, 0.0].as_slice(),
            [0.0, 180.0, 0.0, 180.0].as_slice(),
        ] {
            let coordinates = longitudes
                .iter()
                .map(|longitude| Coordinate::from_degrees(0.0, *longitude).unwrap())
                .collect::<Vec<_>>();
            let mut bounds = RouteCameraBounds::new();
            for coordinate in &coordinates {
                bounds.include(*coordinate);
            }

            let streamed = bounds.region().unwrap();
            let live = route_camera_region(coordinates).unwrap();
            assert!(
                (streamed.longitude_span_degrees() - live.longitude_span_degrees()).abs()
                    < f64::EPSILON
            );
            assert!((streamed.longitude_span_degrees() - 243.0).abs() < f64::EPSILON);
        }
    }

    #[test]
    fn route_camera_bounds_are_absent_when_empty_and_cover_one_point() {
        assert!(RouteCameraBounds::new().region().is_none());

        let coordinate = Coordinate::from_degrees(40.0, -105.0).unwrap();
        let mut bounds = RouteCameraBounds::new();
        bounds.include(coordinate);
        let region = bounds.region().unwrap();

        assert!((region.center_latitude_degrees() - 40.0).abs() < f64::EPSILON);
        assert!((region.center_longitude_degrees() + 105.0).abs() < f64::EPSILON);
        assert!((region.latitude_span_degrees() - 0.002).abs() < f64::EPSILON);
        assert!((region.longitude_span_degrees() - 0.002).abs() < f64::EPSILON);
    }

    #[test]
    fn route_camera_bounds_apply_privacy_to_each_coordinate() {
        let points = [
            Coordinate::from_degrees(10.02, 179.91).unwrap(),
            Coordinate::from_degrees(10.21, -179.91).unwrap(),
        ];
        let privacy = RoutePrivacyPolicy::grid(RoutePrivacyGridE7::new(1_000_000).unwrap());
        let mut bounds = RouteCameraBounds::new();
        for point in points {
            bounds.include_with_privacy(point, privacy);
        }

        assert_eq!(
            bounds.region(),
            route_camera_region_with_privacy(points, privacy)
        );
    }

    #[test]
    fn cancellable_route_projection_returns_typed_cancellation_without_sleeping() {
        let mut recorder = RideMapRecorder::new();
        recorder
            .start(MonotonicMilliseconds::new(1_000), None)
            .unwrap();
        for offset in 0..4_u32 {
            let sample = LocationSample::new(
                Coordinate::from_degrees(40.0 + f64::from(offset) / 10_000.0, -105.0).unwrap(),
                MonotonicMilliseconds::new(1_000 + u64::from(offset) * 1_000),
                WallClockUnixMilliseconds::new(1_700_000_000_000 + u64::from(offset) * 1_000),
                None,
                LocationSource::Live,
            );
            assert_eq!(recorder.check_sample(&sample), LocationAdmission::Accepted);
            recorder.record_sample(sample);
        }

        let checks = Cell::new(0);
        let error = project_route_points_cancellable(
            recorder.points(),
            recorder.first_point_sequence(),
            None,
            RouteDisplayBudget::new(2).unwrap(),
            RoutePrivacyPolicy::Precise,
            || {
                let check = checks.get();
                checks.set(check + 1);
                check >= 5
            },
        )
        .expect_err("the deterministic cancellation predicate must stop projection");

        assert_eq!(error, RouteProjectionError::Cancelled);
        assert!(checks.get() >= 5);
    }
}
