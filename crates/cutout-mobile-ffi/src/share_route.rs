//! Location-only projection for the share preview, outgoing route and video overlay.
//! A private ride export (including listening history) is never a share payload.

use cutout_ride_maps::{
    GeoJsonPoint, GeoJsonPointProperties, SHARE_ROUTE_RADII_M, ShareRoutePoint, ShareRouteZone,
    line_string_feature_collection, point_feature_collection, trimmed_shared_route,
};

use crate::{MobileRideDatabaseError, RideDatabaseHandle};

#[uniffi::export]
impl RideDatabaseHandle {
    /// Returns the durable route-sharing endpoint privacy radius.
    ///
    /// # Errors
    /// Returns a [`MobileRideDatabaseError`] if reading the preference fails.
    pub fn share_route_privacy_radius_m(&self) -> Result<u32, MobileRideDatabaseError> {
        self.inner
            .share_route_privacy_radius_m()
            .map_err(crate::map_ride_database_error)
    }

    /// Saves a supported route-sharing endpoint privacy radius.
    ///
    /// # Errors
    /// Returns a [`MobileRideDatabaseError`] if the radius is invalid or persisting fails.
    pub fn save_share_route_privacy_radius_m(
        &self,
        radius_m: u32,
    ) -> Result<u32, MobileRideDatabaseError> {
        self.inner
            .save_share_route_privacy_radius_m(radius_m)
            .map_err(crate::map_ride_database_error)
    }

    /// Imports an old platform preference only when SQLite has no saved choice.
    ///
    /// The returned value is authoritative and the legacy key can be cleared
    /// after this call succeeds, whether the legacy value was imported or an
    /// existing database value took precedence.
    ///
    /// # Errors
    /// Returns a [`MobileRideDatabaseError`] if the radius is invalid or persisting fails.
    pub fn import_legacy_share_route_privacy_radius_m(
        &self,
        radius_m: u32,
    ) -> Result<u32, MobileRideDatabaseError> {
        self.inner
            .import_legacy_share_route_privacy_radius_m(radius_m)
            .map_err(crate::map_ride_database_error)
    }
}

/// A WGS84 position. A false continuity flag always starts a new line.
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct MobileShareRoutePointDto {
    pub latitude_degrees: f64,
    pub longitude_degrees: f64,
    pub connected_to_previous: bool,
}

/// A rider-selected additional exclusion area, used only as input.
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct MobileShareRouteZoneDto {
    pub latitude_degrees: f64,
    pub longitude_degrees: f64,
    pub radius_m: u32,
}

/// Evidence that a route projection includes the complete canonical ride.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileShareRouteCoverageDto {
    pub source_point_count: u64,
    pub candidate_point_count: u64,
    pub canonical_start_visible: bool,
    pub canonical_end_visible: bool,
    pub first_sequence: Option<u64>,
    pub canonical_start_sequence: Option<u64>,
    pub last_sequence: Option<u64>,
    pub canonical_end_sequence: Option<u64>,
}

/// The preview and the outbound file are derived from exactly the same visible lines.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct MobileSharedRideRouteDto {
    pub points: Vec<MobileShareRoutePointDto>,
    /// No file when trimming leaves no connected pair. Never fall back to the source.
    pub geo_json: Option<String>,
}

/// Endpoint protection in metres. The first choice is the default on both phones.
#[uniffi::export]
#[must_use]
pub fn mobile_share_route_radii_m() -> Vec<u32> {
    SHARE_ROUTE_RADII_M.to_vec()
}

/// Whether a requested endpoint radius is an explicit supported privacy choice.
#[uniffi::export]
#[must_use]
pub fn mobile_share_route_radius_is_supported(radius_m: u32) -> bool {
    SHARE_ROUTE_RADII_M.contains(&radius_m)
}

/// Normalize a missing or invalid preference independently of export validation.
#[uniffi::export]
#[must_use]
pub fn mobile_share_route_preference(radius_m: Option<u32>) -> u32 {
    radius_m
        .filter(|&r| mobile_share_route_radius_is_supported(r))
        .unwrap_or(SHARE_ROUTE_RADII_M[0])
}

/// Return true only when metadata proves that the complete ride is shareable.
#[uniffi::export]
#[must_use]
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI passes records by value"
)]
pub fn mobile_share_route_covers_ride(coverage: MobileShareRouteCoverageDto) -> bool {
    coverage.source_point_count > 0
        && coverage.candidate_point_count == coverage.source_point_count
        && coverage.canonical_start_visible
        && coverage.canonical_end_visible
        && coverage.first_sequence.is_some()
        && coverage.first_sequence == coverage.canonical_start_sequence
        && coverage.last_sequence.is_some()
        && coverage.last_sequence == coverage.canonical_end_sequence
}

/// Project the entire ordered route before sharing. Never run on just a viewport.
#[uniffi::export]
#[must_use]
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI passes vectors by value"
)]
pub fn mobile_shared_ride_route(
    points: Vec<MobileShareRoutePointDto>,
    radius_m: u32,
    zones: Vec<MobileShareRouteZoneDto>,
) -> MobileSharedRideRouteDto {
    // An unknown radius must not silently produce a less-protected shared route.
    if !mobile_share_route_radius_is_supported(radius_m) {
        return MobileSharedRideRouteDto {
            points: Vec::new(),
            geo_json: None,
        };
    }
    let source: Vec<_> = points
        .iter()
        .map(|p| ShareRoutePoint {
            latitude_degrees: p.latitude_degrees,
            longitude_degrees: p.longitude_degrees,
            connected_to_previous: p.connected_to_previous,
        })
        .collect();
    let areas: Vec<_> = zones
        .into_iter()
        .map(|p| ShareRouteZone {
            latitude_degrees: p.latitude_degrees,
            longitude_degrees: p.longitude_degrees,
            radius_m: p.radius_m,
        })
        .collect();
    let route = trimmed_shared_route(&source, radius_m, &areas);
    MobileSharedRideRouteDto {
        points: route
            .points
            .into_iter()
            .map(|point| MobileShareRoutePointDto {
                latitude_degrees: point.latitude_degrees,
                longitude_degrees: point.longitude_degrees,
                connected_to_previous: point.connected_to_previous,
            })
            .collect(),
        geo_json: route.geo_json,
    }
}

/// Build one route line layer from a Rust-owned route projection.
#[uniffi::export]
#[must_use]
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI passes records by value"
)]
pub fn mobile_map_route_projection_geojson(
    projection: super::MobileRideMapRouteProjectionDto,
    background_gap: bool,
) -> String {
    let groups = route_style_groups(&projection.points, &projection.segments, background_gap);
    line_string_feature_collection(groups.into_iter().map(|group| {
        group
            .into_iter()
            .map(|point| (point.longitude_degrees, point.latitude_degrees))
            .collect()
    }))
}

/// Build singleton route markers for one route layer's gap classification.
#[uniffi::export]
#[must_use]
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI passes records by value"
)]
pub fn mobile_map_route_singletons_geojson(
    projection: super::MobileRideMapRouteProjectionDto,
    background_gap: bool,
) -> String {
    let reason_by_segment: Vec<_> = projection
        .segments
        .iter()
        .map(|segment| (segment.segment_id, segment.start_reason))
        .collect();
    let points = route_style_groups(&projection.points, &projection.segments, background_gap)
        .into_iter()
        .filter_map(|group| {
            if group.len() != 1 {
                return None;
            }
            let point = group[0];
            let reason = reason_by_segment
                .iter()
                .find(|(segment_id, _)| *segment_id == point.segment_id)
                .map_or("UNKNOWN", |(_, reason)| start_reason_name(*reason));
            Some(GeoJsonPoint {
                latitude_degrees: point.latitude_degrees,
                longitude_degrees: point.longitude_degrees,
                properties: GeoJsonPointProperties::Segment {
                    segment_id: point.segment_id.to_string(),
                    start_reason: reason.to_owned(),
                },
            })
        });
    point_feature_collection(points)
}

/// Build endpoint markers for the projected route's visible segments.
#[uniffi::export]
#[must_use]
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI passes vectors by value"
)]
pub fn mobile_map_route_endpoints_geojson(
    points: Vec<super::MobileRideMapRouteDisplayPointDto>,
) -> String {
    let mut segments: Vec<Vec<super::MobileRideMapRouteDisplayPointDto>> = Vec::new();
    for point in points {
        if let Some(segment) = segments.iter_mut().find(|segment| {
            segment
                .first()
                .is_some_and(|first| first.segment_id == point.segment_id)
        }) {
            segment.push(point);
        } else {
            segments.push(vec![point]);
        }
    }
    let endpoints = segments.into_iter().flat_map(|segment| {
        if segment.len() < 2 {
            return Vec::new();
        }
        let first = segment[0];
        let last = segment[segment.len() - 1];
        let distinct = first.latitude_degrees.to_bits() != last.latitude_degrees.to_bits()
            || first.longitude_degrees.to_bits() != last.longitude_degrees.to_bits();
        let mut endpoints = vec![first];
        if distinct {
            endpoints.push(last);
        }
        endpoints
    });
    point_feature_collection(endpoints.map(|point| GeoJsonPoint {
        latitude_degrees: point.latitude_degrees,
        longitude_degrees: point.longitude_degrees,
        properties: GeoJsonPointProperties::Empty,
    }))
}

/// Build speed-colored line features from Rust-grouped, privacy-projected slices.
#[uniffi::export]
#[must_use]
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI passes vectors by value"
)]
pub fn mobile_map_speed_segments_geojson(
    segments: Vec<super::MobileSpeedColoredRouteSegmentDto>,
) -> String {
    line_string_feature_collection(segments.into_iter().map(|segment| {
        segment
            .points
            .into_iter()
            .map(|point| (point.longitude_degrees, point.latitude_degrees))
            .collect()
    }))
}

/// Build charging spot point features and mark the selected spot.
#[uniffi::export]
#[must_use]
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI passes records by value"
)]
pub fn mobile_map_charging_spots_geojson(
    spots: Vec<super::MobileChargingSpotDto>,
    selected_id: Option<String>,
) -> String {
    let points = spots.into_iter().filter_map(|spot| {
        let coordinate = spot.input?.coordinate;
        Some(GeoJsonPoint {
            latitude_degrees: coordinate.latitude_degrees,
            longitude_degrees: coordinate.longitude_degrees,
            properties: GeoJsonPointProperties::ChargingSpot {
                selected: selected_id.as_deref() == Some(spot.id.as_str()),
                spot_id: spot.id,
            },
        })
    });
    point_feature_collection(points)
}

/// Build a user-location or detail-cursor point, returning an empty collection if invalid.
#[uniffi::export]
#[must_use]
pub fn mobile_map_point_geojson(latitude_degrees: f64, longitude_degrees: f64) -> String {
    point_feature_collection([GeoJsonPoint {
        latitude_degrees,
        longitude_degrees,
        properties: GeoJsonPointProperties::Empty,
    }])
}

fn route_style_groups<'a>(
    points: &'a [super::MobileRideMapRouteDisplayPointDto],
    segments: &[super::MobileRideMapSegmentDisplayMetadataDto],
    background_gap: bool,
) -> Vec<Vec<&'a super::MobileRideMapRouteDisplayPointDto>> {
    let mut groups: Vec<Vec<&super::MobileRideMapRouteDisplayPointDto>> = Vec::new();
    let mut previous_segment_id = None;
    for point in points {
        let is_gap = segments
            .iter()
            .find(|segment| segment.segment_id == point.segment_id)
            .is_some_and(|segment| {
                segment.start_reason == super::MobileRideSegmentStartReasonDto::BackgroundGap
            });
        if is_gap == background_gap {
            let starts_group =
                previous_segment_id != Some(point.segment_id) || !point.connected_to_previous;
            if starts_group {
                groups.push(Vec::new());
            }
            if let Some(group) = groups.last_mut() {
                group.push(point);
            }
        }
        previous_segment_id = Some(point.segment_id);
    }
    groups
}

fn start_reason_name(reason: super::MobileRideSegmentStartReasonDto) -> &'static str {
    match reason {
        super::MobileRideSegmentStartReasonDto::Initial => "INITIAL",
        super::MobileRideSegmentStartReasonDto::Resume => "RESUME",
        super::MobileRideSegmentStartReasonDto::BackgroundGap => "BACKGROUND_GAP",
        super::MobileRideSegmentStartReasonDto::ImportBoundary => "IMPORT_BOUNDARY",
        super::MobileRideSegmentStartReasonDto::Stationary => "STATIONARY",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::RIDE_DATABASE_TEST_LOCK;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn open_test_database() -> (std::sync::Arc<RideDatabaseHandle>, std::path::PathBuf) {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock")
            .as_nanos();
        let path = std::env::temp_dir().join(format!("cutout-share-route-{nonce}.sqlite"));
        let database = crate::open_ride_database(path.to_string_lossy().into_owned())
            .expect("open isolated test database");
        (database, path)
    }

    #[test]
    fn database_owns_route_privacy_radius_and_one_time_legacy_import() {
        let _guard = RIDE_DATABASE_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (database, path) = open_test_database();
        assert_eq!(database.share_route_privacy_radius_m().unwrap(), 200);

        for radius in [100, 200, 500, 1_000] {
            assert_eq!(
                database.save_share_route_privacy_radius_m(radius).unwrap(),
                radius
            );
            assert_eq!(database.share_route_privacy_radius_m().unwrap(), radius);
        }
        for radius in [0, 201, 999, 1_001, u32::MAX] {
            assert!(database.save_share_route_privacy_radius_m(radius).is_err());
        }
        assert_eq!(database.share_route_privacy_radius_m().unwrap(), 1_000);

        database.shutdown().unwrap();
        let reopened = crate::open_ride_database(path.to_string_lossy().into_owned())
            .expect("reopen isolated test database");
        assert_eq!(reopened.share_route_privacy_radius_m().unwrap(), 1_000);
        assert_eq!(
            reopened
                .import_legacy_share_route_privacy_radius_m(100)
                .unwrap(),
            1_000
        );
        assert_eq!(reopened.share_route_privacy_radius_m().unwrap(), 1_000);
        reopened.shutdown().unwrap();
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn legacy_route_privacy_radius_is_imported_and_normalized() {
        let _guard = RIDE_DATABASE_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (database, path) = open_test_database();
        assert_eq!(
            database
                .import_legacy_share_route_privacy_radius_m(500)
                .unwrap(),
            500
        );
        assert_eq!(database.share_route_privacy_radius_m().unwrap(), 500);
        assert_eq!(
            database
                .import_legacy_share_route_privacy_radius_m(201)
                .unwrap(),
            500
        );
        database.shutdown().unwrap();
        let _ = std::fs::remove_file(path);
    }

    fn point(lon: f64) -> MobileShareRoutePointDto {
        MobileShareRoutePointDto {
            latitude_degrees: 0.0,
            longitude_degrees: lon,
            connected_to_previous: true,
        }
    }

    #[test]
    fn file_contains_only_lines_in_the_preview_and_no_private_metadata() {
        let mut points = [0.0, 0.01, 0.02, 0.03, 0.04, 0.05, 0.06, 0.07].map(point);
        points[5].connected_to_previous = false;
        let zone = MobileShareRouteZoneDto {
            latitude_degrees: 0.0,
            longitude_degrees: 0.03,
            radius_m: 200,
        };
        let result =
            mobile_shared_ride_route(points.to_vec(), mobile_share_route_radii_m()[0], vec![zone]);
        let mut expected = [0.01, 0.02, 0.05, 0.06].map(point);
        expected[0].connected_to_previous = false;
        expected[2].connected_to_previous = false;
        assert_eq!(result.points, expected);
        let file: serde_json::Value = serde_json::from_str(&result.geo_json.unwrap()).unwrap();
        assert_eq!(
            file,
            serde_json::json!({
                "type":"MultiLineString",
                "coordinates":[[[0.01,0.0],[0.02,0.0]],[[0.05,0.0],[0.06,0.0]]]
            })
        );
    }

    #[test]
    fn no_export_for_invalid_or_entirely_trimmed_routes() {
        for (longitudes, radius) in [
            (vec![0.0, 0.01, 0.02, 0.03], 0),
            (vec![0.0, 0.01, 0.02, 0.03], 201),
            (vec![0.0, 0.0001, 0.0002, 0.0003], 200),
            (vec![0.0, 0.02, 0.04], 200),
            (vec![0.0, 0.01, 0.02, f64::NAN], 200),
        ] {
            let result = mobile_shared_ride_route(
                longitudes.into_iter().map(point).collect(),
                radius,
                vec![],
            );
            assert_eq!(result.points, []);
            assert!(result.geo_json.is_none());
        }
    }

    fn projected_point(
        segment_id: u64,
        longitude_degrees: f64,
        latitude_degrees: f64,
        connected_to_previous: bool,
    ) -> super::super::MobileRideMapRouteDisplayPointDto {
        super::super::MobileRideMapRouteDisplayPointDto {
            sequence: 0,
            segment_id,
            latitude_degrees,
            longitude_degrees,
            privacy_class: super::super::MobileRideMapRoutePrivacyClassDto::Precise,
            speed_intensity: super::super::MobileRideSpeedIntensityTierDto::Unknown,
            connected_to_previous,
        }
    }

    fn projection(
        points: Vec<super::super::MobileRideMapRouteDisplayPointDto>,
        reason: super::super::MobileRideSegmentStartReasonDto,
    ) -> super::super::MobileRideMapRouteProjectionDto {
        let count = points.len() as u64;
        super::super::MobileRideMapRouteProjectionDto {
            points,
            segments: vec![super::super::MobileRideMapSegmentDisplayMetadataDto {
                segment_id: 7,
                start_reason: reason,
                visible_point_count: count,
                canonical_point_count: Some(count),
                first_visible_sequence: Some(0),
                last_visible_sequence: count.checked_sub(1),
            }],
            source_revision: 1,
            source_point_count: count,
            source_segment_count: 1,
            candidate_point_count: count,
            candidate_segment_count: u64::from(count > 0),
            displayed_segment_count: u64::from(count > 0),
            background_gap_count: u64::from(
                reason == super::super::MobileRideSegmentStartReasonDto::BackgroundGap,
            ),
            canonical_start_sequence: Some(0),
            canonical_end_sequence: count.checked_sub(1),
            canonical_start_visible: count > 0,
            canonical_end_visible: count > 0,
            camera_region: None,
            canonical_camera_region: None,
            route_presence: if count > 0 {
                super::super::MobileRideMapRoutePresenceDto::Visible
            } else {
                super::super::MobileRideMapRoutePresenceDto::EmptyRide
            },
            speed_colored_segments: Vec::new(),
        }
    }

    #[test]
    fn map_route_lines_match_maplibre_schema_and_respect_continuity() {
        let route = projection(
            vec![
                projected_point(7, -105.0, 40.0, false),
                projected_point(7, -104.0, 41.0, true),
                projected_point(7, -103.0, 42.0, false),
            ],
            super::super::MobileRideSegmentStartReasonDto::Resume,
        );
        assert_eq!(
            mobile_map_route_projection_geojson(route, false),
            "{\"type\":\"FeatureCollection\",\"features\":[{\"type\":\"Feature\",\"properties\":{},\"geometry\":{\"type\":\"LineString\",\"coordinates\":[[-105,40],[-104,41]]}}]}"
        );
    }

    #[test]
    fn singleton_markers_escape_free_metadata_and_use_empty_output_for_no_matches() {
        let route = projection(
            vec![projected_point(7, -105.0, 40.0, false)],
            super::super::MobileRideSegmentStartReasonDto::BackgroundGap,
        );
        assert_eq!(
            mobile_map_route_singletons_geojson(route.clone(), true),
            "{\"type\":\"FeatureCollection\",\"features\":[{\"type\":\"Feature\",\"properties\":{\"segmentId\":\"7\",\"startReason\":\"BACKGROUND_GAP\"},\"geometry\":{\"type\":\"Point\",\"coordinates\":[-105,40]}}]}"
        );
        assert_eq!(
            mobile_map_route_projection_geojson(route, false),
            cutout_ride_maps::EMPTY_FEATURE_COLLECTION
        );
    }

    #[test]
    fn point_and_charging_helpers_filter_invalid_coordinates_and_escape_ids() {
        assert_eq!(
            mobile_map_point_geojson(91.0, 0.0),
            cutout_ride_maps::EMPTY_FEATURE_COLLECTION
        );
        assert_eq!(
            mobile_map_point_geojson(40.0, -105.0),
            "{\"type\":\"FeatureCollection\",\"features\":[{\"type\":\"Feature\",\"properties\":{},\"geometry\":{\"type\":\"Point\",\"coordinates\":[-105,40]}}]}"
        );

        let make_spot = |id: &str, latitude_degrees: f64| super::super::MobileChargingSpotDto {
            id: id.to_owned(),
            input: Some(super::super::MobileChargingInputDto {
                coordinate: super::super::MobileMapCoordinateDto {
                    latitude_degrees,
                    longitude_degrees: -105.0,
                },
                access_note: String::new(),
                cost: super::super::MobileChargingCostDto::Free,
                name: None,
                venue: None,
                hours: None,
                terms: None,
                price: None,
                supplies: Vec::new(),
            }),
            owned: false,
            status: super::super::MobileChargingStatusDto::Published,
            local_revision: 0,
            remote_id: None,
            remote_revision: 0,
            change_sequence: 0,
            verified_at_ms: None,
            vote: None,
            vote_revision: 0,
            votes_up: 0,
            votes_down: 0,
            pending_operations: 0,
            pending_vote: false,
        };
        assert_eq!(
            mobile_map_charging_spots_geojson(
                vec![make_spot("spot\"\\\n", 40.0), make_spot("invalid", 91.0)],
                Some("spot\"\\\n".to_owned()),
            ),
            "{\"type\":\"FeatureCollection\",\"features\":[{\"type\":\"Feature\",\"properties\":{\"spotId\":\"spot\\\"\\\\\\n\",\"selected\":true},\"geometry\":{\"type\":\"Point\",\"coordinates\":[-105,40]}}]}"
        );
        assert_eq!(
            mobile_map_charging_spots_geojson(vec![make_spot("invalid", 91.0)], None),
            cutout_ride_maps::EMPTY_FEATURE_COLLECTION
        );
    }

    fn complete_coverage() -> MobileShareRouteCoverageDto {
        MobileShareRouteCoverageDto {
            source_point_count: 4,
            candidate_point_count: 4,
            canonical_start_visible: true,
            canonical_end_visible: true,
            first_sequence: Some(10),
            canonical_start_sequence: Some(10),
            last_sequence: Some(13),
            canonical_end_sequence: Some(13),
        }
    }

    #[test]
    fn route_radius_requires_an_explicit_supported_choice() {
        assert!(mobile_share_route_radius_is_supported(200));
        assert!(mobile_share_route_radius_is_supported(1_000));
        assert!(!mobile_share_route_radius_is_supported(0));
        assert!(!mobile_share_route_radius_is_supported(201));
        assert_eq!(mobile_share_route_preference(None), 200);
        assert_eq!(mobile_share_route_preference(Some(201)), 200);
        assert_eq!(mobile_share_route_preference(Some(500)), 500);
    }

    #[test]
    fn route_coverage_requires_both_canonical_endpoints_and_all_candidates() {
        let coverage = complete_coverage();
        assert!(mobile_share_route_covers_ride(coverage));

        let mut incomplete = coverage;
        incomplete.candidate_point_count -= 1;
        assert!(!mobile_share_route_covers_ride(incomplete));

        let mut missing_start = coverage;
        missing_start.first_sequence = Some(11);
        assert!(!mobile_share_route_covers_ride(missing_start));

        let mut hidden_end = coverage;
        hidden_end.canonical_end_visible = false;
        assert!(!mobile_share_route_covers_ride(hidden_end));

        let mut empty = coverage;
        empty.source_point_count = 0;
        empty.candidate_point_count = 0;
        assert!(!mobile_share_route_covers_ride(empty));
    }
}
