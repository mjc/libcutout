//! Compact `GeoJSON` feature collections for native ride maps.

use std::fmt::Write as _;

/// Empty `GeoJSON` `FeatureCollection` used when a map layer has no valid features.
pub const EMPTY_FEATURE_COLLECTION: &str = "{\"type\":\"FeatureCollection\",\"features\":[]}";

/// Typed properties for point features used by ride map layers.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum GeoJsonPointProperties {
    /// Empty properties, used for route endpoints, user location, and detail cursors.
    Empty,
    /// Singleton route point metadata.
    Segment {
        /// Stable segment identifier represented as a string in `GeoJSON`.
        segment_id: String,
        /// Rust-owned reason that the segment began.
        start_reason: String,
    },
    /// Charging spot marker metadata.
    ChargingSpot {
        /// Stable charging spot identifier.
        spot_id: String,
        /// Whether this spot is currently selected.
        selected: bool,
    },
}

/// A WGS84 point and the typed properties for its `GeoJSON` feature.
#[derive(Clone, Debug, PartialEq)]
pub struct GeoJsonPoint {
    /// Latitude in decimal degrees.
    pub latitude_degrees: f64,
    /// Longitude in decimal degrees.
    pub longitude_degrees: f64,
    /// Properties serialized on the point feature.
    pub properties: GeoJsonPointProperties,
}

/// Build a feature collection from connected line groups.
///
/// Invalid coordinates split a group into separate valid runs. Runs shorter than
/// two coordinates are omitted so invalid input cannot create a `LineString`.
#[must_use]
pub fn line_string_feature_collection(groups: impl IntoIterator<Item = Vec<(f64, f64)>>) -> String {
    let mut output = String::from("{\"type\":\"FeatureCollection\",\"features\":[");
    let mut first_feature = true;

    for group in groups {
        let mut run = Vec::new();
        for coordinate in group {
            if valid_coordinate(coordinate.0, coordinate.1) {
                run.push(coordinate);
            } else {
                append_line_feature(&mut output, &mut first_feature, &run);
                run.clear();
            }
        }
        append_line_feature(&mut output, &mut first_feature, &run);
    }

    if first_feature {
        EMPTY_FEATURE_COLLECTION.to_owned()
    } else {
        output.push_str("]}");
        output
    }
}

/// Build a feature collection from valid WGS84 point features.
#[must_use]
pub fn point_feature_collection(points: impl IntoIterator<Item = GeoJsonPoint>) -> String {
    let mut output = String::from("{\"type\":\"FeatureCollection\",\"features\":[");
    let mut first_feature = true;

    for point in points {
        if !valid_coordinate(point.longitude_degrees, point.latitude_degrees) {
            continue;
        }
        if !first_feature {
            output.push(',');
        }
        first_feature = false;
        output.push_str("{\"type\":\"Feature\",\"properties\":");
        append_point_properties(&mut output, &point.properties);
        output.push_str(",\"geometry\":{\"type\":\"Point\",\"coordinates\":[");
        append_coordinate(&mut output, point.longitude_degrees, point.latitude_degrees);
        output.push_str("]}}");
    }

    if first_feature {
        EMPTY_FEATURE_COLLECTION.to_owned()
    } else {
        output.push_str("]}");
        output
    }
}

fn valid_coordinate(longitude_degrees: f64, latitude_degrees: f64) -> bool {
    longitude_degrees.is_finite()
        && latitude_degrees.is_finite()
        && (-180.0..=180.0).contains(&longitude_degrees)
        && (-90.0..=90.0).contains(&latitude_degrees)
}

fn append_line_feature(output: &mut String, first_feature: &mut bool, points: &[(f64, f64)]) {
    if points.len() < 2 {
        return;
    }
    if !*first_feature {
        output.push(',');
    }
    *first_feature = false;
    output.push_str(
        "{\"type\":\"Feature\",\"properties\":{},\"geometry\":{\"type\":\"LineString\",\"coordinates\":[",
    );
    for (index, (longitude_degrees, latitude_degrees)) in points.iter().enumerate() {
        if index > 0 {
            output.push(',');
        }
        output.push('[');
        append_coordinate(output, *longitude_degrees, *latitude_degrees);
        output.push(']');
    }
    output.push_str("]}}");
}

fn append_coordinate(output: &mut String, longitude_degrees: f64, latitude_degrees: f64) {
    let _ = write!(output, "{longitude_degrees},{latitude_degrees}");
}

fn append_point_properties(output: &mut String, properties: &GeoJsonPointProperties) {
    match properties {
        GeoJsonPointProperties::Empty => output.push_str("{}"),
        GeoJsonPointProperties::Segment {
            segment_id,
            start_reason,
        } => {
            output.push_str("{\"segmentId\":");
            append_json_string(output, segment_id);
            output.push_str(",\"startReason\":");
            append_json_string(output, start_reason);
            output.push('}');
        }
        GeoJsonPointProperties::ChargingSpot { spot_id, selected } => {
            output.push_str("{\"spotId\":");
            append_json_string(output, spot_id);
            let _ = write!(output, ",\"selected\":{selected}}}");
        }
    }
}

fn append_json_string(output: &mut String, value: &str) {
    output.push('"');
    for character in value.chars() {
        match character {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\u{0008}' => output.push_str("\\b"),
            '\u{000C}' => output.push_str("\\f"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            character if character <= '\u{001F}' => {
                let _ = write!(output, "\\u{:04x}", character as u32);
            }
            character => output.push(character),
        }
    }
    output.push('"');
}

#[cfg(test)]
mod tests {
    use super::{
        EMPTY_FEATURE_COLLECTION, GeoJsonPoint, GeoJsonPointProperties,
        line_string_feature_collection, point_feature_collection,
    };

    #[test]
    fn line_collection_uses_compact_geojson_and_lon_lat_order() {
        assert_eq!(
            line_string_feature_collection(vec![vec![(-105.0, 40.0), (-104.0, 41.0)]]),
            "{\"type\":\"FeatureCollection\",\"features\":[{\"type\":\"Feature\",\"properties\":{},\"geometry\":{\"type\":\"LineString\",\"coordinates\":[[-105,40],[-104,41]]}}]}"
        );
    }

    #[test]
    fn invalid_line_coordinates_split_runs_and_short_runs_are_omitted() {
        assert_eq!(
            line_string_feature_collection(vec![vec![
                (0.0, 0.0),
                (1.0, 1.0),
                (f64::NAN, 2.0),
                (3.0, 3.0),
                (4.0, 4.0),
                (181.0, 5.0),
                (6.0, 6.0),
            ]]),
            "{\"type\":\"FeatureCollection\",\"features\":[{\"type\":\"Feature\",\"properties\":{},\"geometry\":{\"type\":\"LineString\",\"coordinates\":[[0,0],[1,1]]}},{\"type\":\"Feature\",\"properties\":{},\"geometry\":{\"type\":\"LineString\",\"coordinates\":[[3,3],[4,4]]}}]}"
        );
    }

    #[test]
    fn point_properties_escape_json_strings_and_invalid_points_are_filtered() {
        assert_eq!(
            point_feature_collection(vec![
                GeoJsonPoint {
                    latitude_degrees: 40.0,
                    longitude_degrees: -105.0,
                    properties: GeoJsonPointProperties::Segment {
                        segment_id: "a\"\\\n\u{0001}".to_owned(),
                        start_reason: "Resume".to_owned(),
                    },
                },
                GeoJsonPoint {
                    latitude_degrees: 91.0,
                    longitude_degrees: 0.0,
                    properties: GeoJsonPointProperties::Empty,
                },
            ]),
            "{\"type\":\"FeatureCollection\",\"features\":[{\"type\":\"Feature\",\"properties\":{\"segmentId\":\"a\\\"\\\\\\n\\u0001\",\"startReason\":\"Resume\"},\"geometry\":{\"type\":\"Point\",\"coordinates\":[-105,40]}}]}"
        );
    }

    #[test]
    fn empty_and_out_of_range_inputs_return_the_empty_collection_constant() {
        assert_eq!(
            line_string_feature_collection(vec![vec![(0.0, 0.0)]]),
            EMPTY_FEATURE_COLLECTION
        );
        assert_eq!(
            point_feature_collection(vec![GeoJsonPoint {
                latitude_degrees: 0.0,
                longitude_degrees: f64::INFINITY,
                properties: GeoJsonPointProperties::Empty,
            }]),
            EMPTY_FEATURE_COLLECTION
        );
    }
}
