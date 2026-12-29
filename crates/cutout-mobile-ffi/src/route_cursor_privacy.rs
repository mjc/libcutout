//! Rust-owned membership checks for privacy-trimmed route video cursors.

use std::{collections::HashSet, sync::Arc};

use super::MobileShareRoutePointDto;

/// Reusable index of coordinates allowed to receive a marker in a shared video.
///
/// Native callers send the retained route once, then only the compact cursor coordinates for each
/// frame. Coordinate conversion is centralized here so Swift and Android make the same decision.
#[derive(Debug, uniffi::Object)]
pub struct MobileShareRouteCursorIndex {
    retained_e7: HashSet<(i32, i32)>,
}

#[uniffi::export]
impl MobileShareRouteCursorIndex {
    /// Index a completed privacy-filtered route once before rendering video frames.
    #[uniffi::constructor]
    #[must_use]
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI exports own vector values"
    )]
    pub fn new(points: Vec<MobileShareRoutePointDto>) -> Arc<Self> {
        let retained_e7 = points
            .iter()
            .filter_map(|point| {
                Some((
                    coordinate_e7(point.latitude_degrees)?,
                    coordinate_e7(point.longitude_degrees)?,
                ))
            })
            .collect();
        Arc::new(Self { retained_e7 })
    }

    /// Whether a non-gap cursor has an exactly matching retained route coordinate.
    #[must_use]
    pub fn contains_cursor(
        &self,
        latitude_e7: Option<i32>,
        longitude_e7: Option<i32>,
        in_gap: bool,
    ) -> bool {
        if in_gap {
            return false;
        }
        let (Some(latitude_e7), Some(longitude_e7)) = (latitude_e7, longitude_e7) else {
            return false;
        };
        self.retained_e7.contains(&(latitude_e7, longitude_e7))
    }
}

fn coordinate_e7(degrees: f64) -> Option<i32> {
    let scaled = degrees * 10_000_000.0;
    #[allow(
        clippy::cast_possible_truncation,
        reason = "scaled is finite and bounded to i32::MIN..=i32::MAX"
    )]
    (scaled.is_finite() && scaled >= f64::from(i32::MIN) && scaled <= f64::from(i32::MAX))
        .then(|| scaled.round() as i32)
}

#[cfg(test)]
mod tests {
    use super::MobileShareRouteCursorIndex;
    use crate::MobileShareRoutePointDto;

    #[test]
    fn retained_cursor_index_uses_shared_e7_rounding_and_rejects_gaps() {
        let index = MobileShareRouteCursorIndex::new(vec![MobileShareRoutePointDto {
            latitude_degrees: 40.000_000_04,
            longitude_degrees: -105.000_000_04,
            connected_to_previous: false,
        }]);

        assert!(index.contains_cursor(Some(400_000_000), Some(-1_050_000_000), false));
        assert!(!index.contains_cursor(Some(400_000_001), Some(-1_050_000_000), false));
        assert!(!index.contains_cursor(Some(400_000_000), Some(-1_050_000_000), true));
        assert!(!index.contains_cursor(None, Some(-1_050_000_000), false));
    }

    #[test]
    fn invalid_retained_coordinates_cannot_authorize_a_marker() {
        let index = MobileShareRouteCursorIndex::new(vec![MobileShareRoutePointDto {
            latitude_degrees: f64::NAN,
            longitude_degrees: -105.0,
            connected_to_previous: false,
        }]);
        assert!(!index.contains_cursor(Some(0), Some(-1_050_000_000), false));
    }
}
