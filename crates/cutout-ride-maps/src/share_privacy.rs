//! Privacy trimming for routes prepared for sharing.

use crate::Coordinate;

const EARTH_RADIUS_METRES: f64 = 6_371_000.0;
const ARC_EPSILON_RADIANS: f64 = 1.0e-10;

/// A route point considered by the share privacy policy.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShareRoutePoint {
    /// WGS84 latitude in degrees.
    pub latitude_degrees: f64,
    /// WGS84 longitude in degrees.
    pub longitude_degrees: f64,
    /// Whether this point is connected to the preceding route point.
    pub connected_to_previous: bool,
}

/// A circular area that must not appear in a shared route.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShareRouteZone {
    /// WGS84 latitude in degrees.
    pub latitude_degrees: f64,
    /// WGS84 longitude in degrees.
    pub longitude_degrees: f64,
    /// Radius of the protected area in metres.
    pub radius_m: u32,
}

/// Original index and continuity metadata for a point retained for sharing.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ShareRouteIndex {
    /// Index of the point in the untrimmed route.
    pub index: usize,
    /// Whether the retained point remains connected to its original predecessor.
    pub connected_to_previous: bool,
}

/// Returns route points that can be shared without exposing protected locations.
///
/// The endpoint radius is applied around the first and last route points, including
/// later passes through those areas. Explicit zones are applied to every point and
/// to every connected segment, so sparse lines cannot pass through a protected
/// area. If the radius is zero or any coordinate is invalid, the result is empty.
#[must_use]
pub fn trim_shared_route(
    points: &[ShareRoutePoint],
    radius_m: u32,
    zones: &[ShareRouteZone],
) -> Vec<ShareRouteIndex> {
    if radius_m == 0 {
        return Vec::new();
    }

    let Some(coordinates) = points
        .iter()
        .map(|point| Coordinate::from_degrees(point.latitude_degrees, point.longitude_degrees).ok())
        .collect::<Option<Vec<_>>>()
    else {
        return Vec::new();
    };
    let Some(zone_centres) = zones
        .iter()
        .map(|zone| {
            (zone.radius_m > 0)
                .then(|| {
                    Coordinate::from_degrees(zone.latitude_degrees, zone.longitude_degrees).ok()
                })
                .flatten()
        })
        .collect::<Option<Vec<_>>>()
    else {
        return Vec::new();
    };

    if points.is_empty() {
        return Vec::new();
    }

    let mut protected = vec![false; points.len()];
    let mut blocked_from_previous = vec![false; points.len()];
    let endpoints = [coordinates[0], coordinates[coordinates.len() - 1]];
    for (index, coordinate) in coordinates.iter().enumerate() {
        protected[index] = endpoints
            .iter()
            .any(|endpoint| distance_metres(*coordinate, *endpoint) <= f64::from(radius_m));
        if !protected[index] {
            protected[index] = zones.iter().zip(&zone_centres).any(|(zone, center)| {
                distance_metres(*coordinate, *center) <= f64::from(zone.radius_m)
            });
        }
    }

    for index in 1..points.len() {
        if !points[index].connected_to_previous {
            continue;
        }
        let crosses_protection = endpoints.iter().any(|endpoint| {
            point_to_arc_distance_metres(*endpoint, coordinates[index - 1], coordinates[index])
                <= f64::from(radius_m)
        }) || zones.iter().zip(&zone_centres).any(|(zone, center)| {
            point_to_arc_distance_metres(*center, coordinates[index - 1], coordinates[index])
                <= f64::from(zone.radius_m)
        });
        blocked_from_previous[index] =
            crosses_protection || arc_is_ambiguous(coordinates[index - 1], coordinates[index]);
    }

    points
        .iter()
        .enumerate()
        .filter(|(index, _)| !protected[*index])
        .map(|(index, point)| ShareRouteIndex {
            index,
            connected_to_previous: index > 0
                && index.checked_sub(1).is_some_and(|previous| {
                    !protected[previous]
                        && point.connected_to_previous
                        && !blocked_from_previous[index]
                }),
        })
        .collect()
}

fn distance_metres(first: Coordinate, second: Coordinate) -> f64 {
    let first = vector(first);
    let second = vector(second);
    EARTH_RADIUS_METRES * angle(first, second)
}

fn point_to_arc_distance_metres(point: Coordinate, start: Coordinate, end: Coordinate) -> f64 {
    let point = vector(point);
    let start = vector(start);
    let end = vector(end);
    let arc_angle = angle(start, end);
    let normal = cross(start, end);
    let normal_length = magnitude(normal);
    if arc_angle <= ARC_EPSILON_RADIANS || normal_length <= ARC_EPSILON_RADIANS {
        return EARTH_RADIUS_METRES * angle(point, start).min(angle(point, end));
    }

    let normal = scale(normal, 1.0 / normal_length);
    let projected = subtract(point, scale(normal, dot(point, normal)));
    let projected_length = magnitude(projected);
    if projected_length <= ARC_EPSILON_RADIANS {
        return EARTH_RADIUS_METRES * angle(point, start).min(angle(point, end));
    }

    let nearest = scale(projected, 1.0 / projected_length);
    let nearest_opposite = scale(nearest, -1.0);
    let closest_arc_point = [nearest, nearest_opposite].into_iter().find(|candidate| {
        angle(start, *candidate) + angle(*candidate, end) <= arc_angle + ARC_EPSILON_RADIANS
    });
    let distance = closest_arc_point.map_or_else(
        || angle(point, start).min(angle(point, end)),
        |candidate| angle(point, candidate),
    );
    EARTH_RADIUS_METRES * distance
}

fn arc_is_ambiguous(start: Coordinate, end: Coordinate) -> bool {
    let angle = angle(vector(start), vector(end));
    angle >= std::f64::consts::PI - ARC_EPSILON_RADIANS
}

fn vector(coordinate: Coordinate) -> [f64; 3] {
    let latitude = coordinate.latitude_degrees().to_radians();
    let longitude = coordinate.longitude_degrees().to_radians();
    [
        latitude.cos() * longitude.cos(),
        latitude.cos() * longitude.sin(),
        latitude.sin(),
    ]
}

fn angle(first: [f64; 3], second: [f64; 3]) -> f64 {
    magnitude(cross(first, second)).atan2(dot(first, second))
}

fn dot(first: [f64; 3], second: [f64; 3]) -> f64 {
    first[0] * second[0] + first[1] * second[1] + first[2] * second[2]
}

fn cross(first: [f64; 3], second: [f64; 3]) -> [f64; 3] {
    [
        first[1] * second[2] - first[2] * second[1],
        first[2] * second[0] - first[0] * second[2],
        first[0] * second[1] - first[1] * second[0],
    ]
}

fn magnitude(vector: [f64; 3]) -> f64 {
    dot(vector, vector).sqrt()
}

fn scale(vector: [f64; 3], factor: f64) -> [f64; 3] {
    [vector[0] * factor, vector[1] * factor, vector[2] * factor]
}

fn subtract(first: [f64; 3], second: [f64; 3]) -> [f64; 3] {
    [
        first[0] - second[0],
        first[1] - second[1],
        first[2] - second[2],
    ]
}

#[cfg(test)]
mod tests {
    use super::{ShareRouteIndex, ShareRoutePoint, ShareRouteZone, trim_shared_route};

    fn point(latitude_degrees: f64, longitude_degrees: f64) -> ShareRoutePoint {
        ShareRoutePoint {
            latitude_degrees,
            longitude_degrees,
            connected_to_previous: true,
        }
    }

    fn indices(points: &[ShareRoutePoint], radius_m: u32, zones: &[ShareRouteZone]) -> Vec<usize> {
        trim_shared_route(points, radius_m, zones)
            .into_iter()
            .map(|point| point.index)
            .collect()
    }

    #[test]
    fn endpoint_radius_masks_reentry_and_can_mask_the_whole_route() {
        let route = [
            point(0.0, 0.0),
            point(0.0, 0.02),
            point(0.0, 0.04),
            point(0.0, 0.0),
        ];
        assert_eq!(indices(&route, 500, &[]), vec![1, 2]);
        assert_eq!(trim_shared_route(&route, 5_000, &[]), []);
    }

    #[test]
    fn endpoint_trim_handles_dateline_crossing() {
        let route = [
            point(0.0, 179.99),
            point(0.0, -179.98),
            point(0.0, -179.95),
            point(0.0, -179.90),
        ];
        assert_eq!(indices(&route, 500, &[]), vec![1, 2]);
    }

    #[test]
    fn zone_masks_points_and_sparse_segments_and_supports_reentry() {
        let mut route = [
            point(0.0, -0.04),
            point(0.0, -0.02),
            point(0.0, 0.02),
            point(0.0, 0.04),
        ];
        route[3].connected_to_previous = false;
        let zone = ShareRouteZone {
            latitude_degrees: 0.0,
            longitude_degrees: 0.0,
            radius_m: 1_000,
        };
        assert_eq!(
            trim_shared_route(&route, 1, &[zone]),
            vec![
                ShareRouteIndex {
                    index: 1,
                    connected_to_previous: false
                },
                ShareRouteIndex {
                    index: 2,
                    connected_to_previous: false
                },
            ]
        );
        route[2].connected_to_previous = true;
        assert_eq!(indices(&route, 1, &[zone]), vec![1, 2]);
    }

    #[test]
    fn discontinuities_are_not_bridged_and_retained_points_preserve_breaks() {
        let mut route = [
            point(0.0, 0.0),
            point(0.0, 0.02),
            point(0.0, 0.04),
            point(0.0, 0.06),
            point(0.0, 0.08),
        ];
        route[2].connected_to_previous = false;
        let zone = ShareRouteZone {
            latitude_degrees: 0.0,
            longitude_degrees: 0.04,
            radius_m: 100,
        };
        assert_eq!(
            trim_shared_route(&route, 1, &[zone]),
            vec![
                ShareRouteIndex {
                    index: 1,
                    connected_to_previous: false
                },
                ShareRouteIndex {
                    index: 3,
                    connected_to_previous: false
                },
            ]
        );
    }

    #[test]
    fn near_antipodal_segment_is_kept_disconnected() {
        let route = [
            point(0.0, -0.02),
            point(0.0, 0.01),
            point(0.0, 179.99),
            point(0.0, 179.96),
        ];
        assert_eq!(
            trim_shared_route(&route, 1, &[]),
            vec![
                ShareRouteIndex {
                    index: 1,
                    connected_to_previous: false
                },
                ShareRouteIndex {
                    index: 2,
                    connected_to_previous: false
                },
            ]
        );
    }

    #[test]
    fn invalid_coordinates_or_zero_radius_fail_closed() {
        let route = [point(0.0, 0.0), point(f64::NAN, 0.0)];
        assert_eq!(trim_shared_route(&route, 10, &[]), []);
        assert_eq!(trim_shared_route(&[point(0.0, 0.0)], 0, &[]), []);
        let valid = [point(0.0, 0.0), point(0.0, 0.01), point(0.0, 0.02)];
        assert_eq!(indices(&valid, 10, &[]), [1]);
        let invalid_zone = ShareRouteZone {
            latitude_degrees: 91.0,
            longitude_degrees: 0.0,
            radius_m: 100,
        };
        assert_eq!(trim_shared_route(&valid, 10, &[invalid_zone]), []);
        let zero_radius_zone = ShareRouteZone {
            latitude_degrees: 0.0,
            longitude_degrees: 0.0,
            radius_m: 0,
        };
        assert_eq!(trim_shared_route(&valid, 10, &[zero_radius_zone]), []);
    }
}
