//! Location-only projection for the share preview, outgoing route and video overlay.
//! A private ride export (including listening history) is never a share payload.

use cutout_ride_maps::{ShareRoutePoint, ShareRouteZone, trim_shared_route};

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
    vec![200, 100, 500, 1_000]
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
    let visible = trim_shared_route(&source, radius_m, &areas);
    let mut lines = Vec::<Vec<[f64; 2]>>::new();
    let mut preview = Vec::new();
    for (index, kept) in visible.iter().enumerate() {
        if !kept.connected_to_previous {
            // Suppress isolated dots. They cannot form a shareable route.
            if !visible
                .get(index + 1)
                .is_some_and(|next| next.connected_to_previous)
            {
                continue;
            }
            lines.push(Vec::new());
        }
        if let Some(line) = lines.last_mut() {
            let mut point = points[kept.index];
            point.connected_to_previous = kept.connected_to_previous;
            line.push([point.longitude_degrees, point.latitude_degrees]);
            preview.push(point);
        }
    }
    let geo_json = (!lines.is_empty()).then(|| {
        serde_json::json!({
            "type": "MultiLineString", "coordinates": lines
        })
        .to_string()
    });
    MobileSharedRideRouteDto {
        points: preview,
        geo_json,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
