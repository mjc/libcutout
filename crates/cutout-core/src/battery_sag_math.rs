//! Conservative monotonic battery curve interpolation and resistance-backed pack sag math.
//!
//! Lookup and pack-sag evaluation paths operate over validated borrowed slices
//! without heap allocation and never extrapolate beyond measured curve or
//! temperature bounds.

use crate::{BatteryCurrent, SeriesCount, Temperature, Voltage, VoltageDelta};
use thiserror::Error;

/// Monotonicity requirement or verified classification for a curve's `y` values.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CurveMonotonicity {
    /// No `y` monotonicity constraint; only strictly increasing finite `x` is required.
    Any,
    /// Each `y` value is greater than or equal to the preceding `y` value.
    NonDecreasing,
    /// Each `y` value is strictly greater than the preceding `y` value.
    Increasing,
    /// Each `y` value is less than or equal to the preceding `y` value.
    NonIncreasing,
    /// Each `y` value is strictly less than the preceding `y` value.
    Decreasing,
}

impl CurveMonotonicity {
    /// Returns `true` when `y` is strictly increasing or strictly decreasing and
    /// therefore supports unambiguous inverse lookups.
    #[must_use]
    pub const fn is_strictly_monotonic(self) -> bool {
        match self {
            Self::Increasing | Self::Decreasing => true,
            Self::Any | Self::NonDecreasing | Self::NonIncreasing => false,
        }
    }
}

/// One measured `(x, y)` knot in a piecewise-linear battery curve.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CurvePoint {
    /// Independent axis value (for example state-of-charge percent).
    pub x: f64,
    /// Dependent axis value (for example cell open-circuit voltage in millivolts
    /// or internal resistance in milliohms).
    pub y: f64,
}

impl CurvePoint {
    /// Creates a curve point.
    #[must_use]
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
}

/// Errors returned when constructing a validated monotonic curve.
#[derive(Clone, Copy, Debug, Error, PartialEq)]
pub enum CurveValidationError {
    /// Fewer than two points were supplied.
    #[error("curve requires at least 2 points, got {count}")]
    InsufficientPoints {
        /// Number of supplied points.
        count: usize,
    },
    /// A point contained `NaN` or infinity on either axis.
    #[error("curve point at index {index} contains a non-finite coordinate")]
    NonFinitePoint {
        /// Zero-based index of the invalid point.
        index: usize,
    },
    /// The `x` coordinates were not strictly increasing.
    #[error("curve x values must be strictly increasing at index {index}: {x} <= {previous_x}")]
    NonIncreasingX {
        /// Zero-based index of the offending point.
        index: usize,
        /// Preceding `x` value.
        previous_x: f64,
        /// Offending `x` value.
        x: f64,
    },
    /// The `y` coordinates violated the required monotonicity constraint.
    #[error(
        "curve y values violated {expected:?} monotonicity at index {index}: {previous_y} -> {y}"
    )]
    NonMonotonicY {
        /// Zero-based index of the offending point.
        index: usize,
        /// Preceding `y` value.
        previous_y: f64,
        /// Offending `y` value.
        y: f64,
        /// Required monotonicity direction that failed.
        expected: CurveMonotonicity,
    },
}

/// Errors returned during forward or inverse curve lookup.
#[derive(Clone, Copy, Debug, Error, PartialEq)]
pub enum CurveLookupError {
    /// The query value was `NaN` or infinite.
    #[error("curve lookup input must be finite")]
    NonFiniteInput,
    /// Forward lookup input was below the curve's minimum `x` bound.
    #[error("curve lookup input is below minimum x ({min_x})")]
    BelowRange {
        /// Smallest measured `x` coordinate.
        min_x: f64,
    },
    /// Forward lookup input was above the curve's maximum `x` bound.
    #[error("curve lookup input is above maximum x ({max_x})")]
    AboveRange {
        /// Largest measured `x` coordinate.
        max_x: f64,
    },
    /// Inverse lookup input was below the curve's minimum `y` bound.
    #[error("inverse curve lookup input is below minimum y ({min_y})")]
    InverseBelowRange {
        /// Smallest measured `y` coordinate.
        min_y: f64,
    },
    /// Inverse lookup input was above the curve's maximum `y` bound.
    #[error("inverse curve lookup input is above maximum y ({max_y})")]
    InverseAboveRange {
        /// Largest measured `y` coordinate.
        max_y: f64,
    },
    /// Inverse lookup was requested on a curve that is not strictly monotonic.
    #[error("curve with {monotonicity:?} monotonicity is not invertible")]
    NotInvertible {
        /// Verified monotonicity classification of the curve.
        monotonicity: CurveMonotonicity,
    },
    /// Interpolation arithmetic overflowed or produced a non-finite result.
    #[error("curve interpolation produced a non-finite result")]
    NonFiniteResult,
}

fn validate_points(
    points: &[CurvePoint],
    required: CurveMonotonicity,
) -> Result<CurveMonotonicity, CurveValidationError> {
    if points.len() < 2 {
        return Err(CurveValidationError::InsufficientPoints {
            count: points.len(),
        });
    }

    let mut all_increasing = true;
    let mut all_non_decreasing = true;
    let mut all_decreasing = true;
    let mut all_non_increasing = true;

    let mut previous: Option<CurvePoint> = None;
    for (index, point) in points.iter().copied().enumerate() {
        if !point.x.is_finite() || !point.y.is_finite() {
            return Err(CurveValidationError::NonFinitePoint { index });
        }

        if let Some(prev) = previous {
            if point.x <= prev.x {
                return Err(CurveValidationError::NonIncreasingX {
                    index,
                    previous_x: prev.x,
                    x: point.x,
                });
            }

            let satisfies_required = match required {
                CurveMonotonicity::Any => true,
                CurveMonotonicity::NonDecreasing => point.y >= prev.y,
                CurveMonotonicity::Increasing => point.y > prev.y,
                CurveMonotonicity::NonIncreasing => point.y <= prev.y,
                CurveMonotonicity::Decreasing => point.y < prev.y,
            };
            if !satisfies_required {
                return Err(CurveValidationError::NonMonotonicY {
                    index,
                    previous_y: prev.y,
                    y: point.y,
                    expected: required,
                });
            }

            all_increasing &= point.y > prev.y;
            all_non_decreasing &= point.y >= prev.y;
            all_decreasing &= point.y < prev.y;
            all_non_increasing &= point.y <= prev.y;
        }

        previous = Some(point);
    }

    let classified = if all_increasing {
        CurveMonotonicity::Increasing
    } else if all_decreasing {
        CurveMonotonicity::Decreasing
    } else if all_non_decreasing {
        CurveMonotonicity::NonDecreasing
    } else if all_non_increasing {
        CurveMonotonicity::NonIncreasing
    } else {
        CurveMonotonicity::Any
    };

    Ok(classified)
}

fn lerp_bounded(
    coord: f64,
    low_coord: f64,
    low_value: f64,
    high_coord: f64,
    high_value: f64,
) -> Result<f64, CurveLookupError> {
    let span = high_coord - low_coord;
    if !span.is_finite() || span <= 0.0 {
        return Err(CurveLookupError::NonFiniteResult);
    }

    let ratio = ((coord - low_coord) / span).clamp(0.0, 1.0);
    let delta = high_value - low_value;
    let raw = if delta.is_finite() {
        delta.mul_add(ratio, low_value)
    } else {
        low_value.mul_add(1.0 - ratio, high_value * ratio)
    };
    if !raw.is_finite() {
        return Err(CurveLookupError::NonFiniteResult);
    }

    let value_min = low_value.min(high_value);
    let value_max = low_value.max(high_value);
    Ok(raw.clamp(value_min, value_max))
}

/// Zero-allocation borrowed view of a validated piecewise-linear battery curve.
///
/// Supports monotonic open-circuit voltage vs state of charge, discharge
/// voltage vs state of charge or capacity, and internal resistance vs state of
/// charge curves. Never extrapolates beyond the measured domain.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MonotonicCurveRef<'a> {
    points: &'a [CurvePoint],
    monotonicity: CurveMonotonicity,
}

impl<'a> MonotonicCurveRef<'a> {
    /// Validates a borrowed slice of curve points with strictly increasing
    /// finite `x` values and classifies the strictest `y` monotonicity held
    /// across all segments.
    ///
    /// # Errors
    ///
    /// Returns [`CurveValidationError`] when fewer than two points are supplied,
    /// any coordinate is non-finite, or `x` is not strictly increasing.
    pub fn new(points: &'a [CurvePoint]) -> Result<Self, CurveValidationError> {
        let monotonicity = validate_points(points, CurveMonotonicity::Any)?;
        Ok(Self {
            points,
            monotonicity,
        })
    }

    /// Validates a borrowed slice of curve points and enforces `required`
    /// monotonicity across all `y` values.
    ///
    /// # Errors
    ///
    /// Returns [`CurveValidationError`] when fewer than two points are supplied,
    /// any coordinate is non-finite, `x` is not strictly increasing, or `y`
    /// violates `required`.
    pub fn new_with_monotonicity(
        points: &'a [CurvePoint],
        required: CurveMonotonicity,
    ) -> Result<Self, CurveValidationError> {
        let monotonicity = validate_points(points, required)?;
        Ok(Self {
            points,
            monotonicity,
        })
    }

    /// Returns the validated backing points slice.
    #[must_use]
    pub const fn points(&self) -> &'a [CurvePoint] {
        self.points
    }

    /// Returns the number of points in the curve.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.points.len()
    }

    /// Returns `true` when the curve has no points (always `false` for validated curves).
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.points.is_empty()
    }

    /// Returns the strictest `y` monotonicity classification verified across all points.
    #[must_use]
    pub const fn monotonicity(&self) -> CurveMonotonicity {
        self.monotonicity
    }

    /// Returns the measured `(min_x, max_x)` domain bounds.
    #[must_use]
    pub fn x_bounds(&self) -> Option<(f64, f64)> {
        match self.points {
            [first, .., last] => Some((first.x, last.x)),
            _ => None,
        }
    }

    /// Returns the measured `(min_y, max_y)` range bounds.
    #[must_use]
    pub fn y_bounds(&self) -> Option<(f64, f64)> {
        let [first, .., last] = self.points else {
            return None;
        };
        match self.monotonicity {
            CurveMonotonicity::Increasing | CurveMonotonicity::NonDecreasing => {
                Some((first.y, last.y))
            }
            CurveMonotonicity::Decreasing | CurveMonotonicity::NonIncreasing => {
                Some((last.y, first.y))
            }
            CurveMonotonicity::Any => {
                let mut min_y = first.y;
                let mut max_y = first.y;
                for point in self.points {
                    min_y = min_y.min(point.y);
                    max_y = max_y.max(point.y);
                }
                Some((min_y, max_y))
            }
        }
    }

    /// Evaluates `y(x)` using binary search and bounded linear interpolation.
    ///
    /// # Errors
    ///
    /// Returns [`CurveLookupError`] when `x` is non-finite, outside the measured
    /// `[min_x, max_x]` domain, or when interpolation cannot produce a finite value.
    pub fn lookup(&self, x: f64) -> Result<f64, CurveLookupError> {
        if !x.is_finite() {
            return Err(CurveLookupError::NonFiniteInput);
        }

        let [first, .., last] = self.points else {
            return Err(CurveLookupError::NonFiniteResult);
        };
        if x < first.x {
            return Err(CurveLookupError::BelowRange { min_x: first.x });
        }
        if x > last.x {
            return Err(CurveLookupError::AboveRange { max_x: last.x });
        }
        if x <= first.x {
            return Ok(first.y);
        }
        if x >= last.x {
            return Ok(last.y);
        }

        let upper_idx = self.points.partition_point(|point| point.x < x);
        let (Some(low), Some(high)) = (
            self.points.get(upper_idx.saturating_sub(1)),
            self.points.get(upper_idx),
        ) else {
            return Err(CurveLookupError::NonFiniteResult);
        };
        if x >= high.x {
            return Ok(high.y);
        }

        lerp_bounded(x, low.x, low.y, high.x, high.y)
    }

    /// Evaluates the inverse `x(y)` on strictly monotonic curves (for example
    /// converting open-circuit voltage back to state of charge).
    ///
    /// # Errors
    ///
    /// Returns [`CurveLookupError`] when `y` is non-finite, the curve is not
    /// strictly monotonic, `y` lies outside the measured `[min_y, max_y]` range,
    /// or interpolation cannot produce a finite value.
    pub fn lookup_inverse(&self, y: f64) -> Result<f64, CurveLookupError> {
        if !y.is_finite() {
            return Err(CurveLookupError::NonFiniteInput);
        }

        let [first, .., last] = self.points else {
            return Err(CurveLookupError::NonFiniteResult);
        };

        match self.monotonicity {
            CurveMonotonicity::Increasing => {
                if y < first.y {
                    return Err(CurveLookupError::InverseBelowRange { min_y: first.y });
                }
                if y > last.y {
                    return Err(CurveLookupError::InverseAboveRange { max_y: last.y });
                }
                if y <= first.y {
                    return Ok(first.x);
                }
                if y >= last.y {
                    return Ok(last.x);
                }

                let upper_idx = self.points.partition_point(|point| point.y < y);
                let (Some(low), Some(high)) = (
                    self.points.get(upper_idx.saturating_sub(1)),
                    self.points.get(upper_idx),
                ) else {
                    return Err(CurveLookupError::NonFiniteResult);
                };
                if y >= high.y {
                    return Ok(high.x);
                }

                lerp_bounded(y, low.y, low.x, high.y, high.x)
            }
            CurveMonotonicity::Decreasing => {
                if y < last.y {
                    return Err(CurveLookupError::InverseBelowRange { min_y: last.y });
                }
                if y > first.y {
                    return Err(CurveLookupError::InverseAboveRange { max_y: first.y });
                }
                if y >= first.y {
                    return Ok(first.x);
                }
                if y <= last.y {
                    return Ok(last.x);
                }

                let upper_idx = self.points.partition_point(|point| point.y > y);
                let (Some(low), Some(high)) = (
                    self.points.get(upper_idx.saturating_sub(1)),
                    self.points.get(upper_idx),
                ) else {
                    return Err(CurveLookupError::NonFiniteResult);
                };
                if y <= high.y {
                    return Ok(high.x);
                }

                // For decreasing curves, `high.y < y < low.y`, so pass `high` as the low bound.
                lerp_bounded(y, high.y, high.x, low.y, low.x)
            }
            CurveMonotonicity::Any
            | CurveMonotonicity::NonDecreasing
            | CurveMonotonicity::NonIncreasing => Err(CurveLookupError::NotInvertible {
                monotonicity: self.monotonicity,
            }),
        }
    }
}

/// Owned validated monotonic curve constructed once at profile setup.
///
/// Use [`Self::as_ref`] for allocation-free lookups on hot telemetry paths.
#[derive(Clone, Debug, PartialEq)]
pub struct MonotonicCurve {
    points: Vec<CurvePoint>,
    monotonicity: CurveMonotonicity,
}

impl MonotonicCurve {
    /// Validates and stores `points` with strictly increasing finite `x` values.
    ///
    /// # Errors
    ///
    /// Returns [`CurveValidationError`] when fewer than two points are supplied,
    /// any coordinate is non-finite, or `x` is not strictly increasing.
    pub fn new(points: Vec<CurvePoint>) -> Result<Self, CurveValidationError> {
        let monotonicity = validate_points(&points, CurveMonotonicity::Any)?;
        Ok(Self {
            points,
            monotonicity,
        })
    }

    /// Validates and stores `points` while enforcing `required` monotonicity on `y`.
    ///
    /// # Errors
    ///
    /// Returns [`CurveValidationError`] when fewer than two points are supplied,
    /// any coordinate is non-finite, `x` is not strictly increasing, or `y`
    /// violates `required`.
    pub fn new_with_monotonicity(
        points: Vec<CurvePoint>,
        required: CurveMonotonicity,
    ) -> Result<Self, CurveValidationError> {
        let monotonicity = validate_points(&points, required)?;
        Ok(Self {
            points,
            monotonicity,
        })
    }

    /// Returns a zero-allocation borrowed view for hot lookup paths.
    #[must_use]
    pub fn as_ref(&self) -> MonotonicCurveRef<'_> {
        MonotonicCurveRef {
            points: &self.points,
            monotonicity: self.monotonicity,
        }
    }

    /// Returns the validated backing points slice.
    #[must_use]
    pub fn points(&self) -> &[CurvePoint] {
        &self.points
    }

    /// Returns the number of points in the curve.
    #[must_use]
    pub fn len(&self) -> usize {
        self.points.len()
    }

    /// Returns `true` when the curve has no points (always `false` for validated curves).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }

    /// Returns the strictest `y` monotonicity classification verified across all points.
    #[must_use]
    pub const fn monotonicity(&self) -> CurveMonotonicity {
        self.monotonicity
    }

    /// Returns the measured `(min_x, max_x)` domain bounds.
    #[must_use]
    pub fn x_bounds(&self) -> Option<(f64, f64)> {
        self.as_ref().x_bounds()
    }

    /// Returns the measured `(min_y, max_y)` range bounds.
    #[must_use]
    pub fn y_bounds(&self) -> Option<(f64, f64)> {
        self.as_ref().y_bounds()
    }

    /// Evaluates `y(x)` without allocating.
    ///
    /// # Errors
    ///
    /// Returns [`CurveLookupError`] when `x` is non-finite, out of bounds, or
    /// interpolation fails to produce a finite result.
    pub fn lookup(&self, x: f64) -> Result<f64, CurveLookupError> {
        self.as_ref().lookup(x)
    }

    /// Evaluates the inverse `x(y)` without allocating.
    ///
    /// # Errors
    ///
    /// Returns [`CurveLookupError`] when `y` is non-finite, the curve is not
    /// strictly monotonic, `y` is out of bounds, or interpolation fails.
    pub fn lookup_inverse(&self, y: f64) -> Result<f64, CurveLookupError> {
        self.as_ref().lookup_inverse(y)
    }
}

/// One temperature-indexed internal-resistance curve slice (state-of-charge
/// percent on `x`, single-cell internal resistance in milliohms on `y`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResistanceSlice<'a> {
    /// Temperature at which `resistance_curve` was characterized.
    pub temperature: Temperature,
    /// Validated resistance-versus-state-of-charge curve in milliohms.
    pub resistance_curve: MonotonicCurveRef<'a>,
}

impl<'a> ResistanceSlice<'a> {
    /// Creates a temperature-indexed resistance slice.
    #[must_use]
    pub const fn new(temperature: Temperature, resistance_curve: MonotonicCurveRef<'a>) -> Self {
        Self {
            temperature,
            resistance_curve,
        }
    }
}

/// Errors returned when constructing or querying a [`ResistanceSurfaceRef`].
#[derive(Clone, Copy, Debug, Error, PartialEq)]
pub enum ResistanceSurfaceError {
    /// Fewer than two temperature slices were provided.
    #[error("resistance surface requires at least 2 temperature slices, got {count}")]
    InsufficientData {
        /// Number of supplied slices.
        count: usize,
    },
    /// Slice temperatures were not strictly increasing.
    #[error(
        "resistance surface temperatures must be strictly increasing at index {index}: {temperature_millicelsius} <= {previous_millicelsius}"
    )]
    NonIncreasingTemperature {
        /// Zero-based index of the offending slice.
        index: usize,
        /// Preceding slice temperature in millicelsius.
        previous_millicelsius: i32,
        /// Offending slice temperature in millicelsius.
        temperature_millicelsius: i32,
    },
    /// A resistance knot was negative or non-finite.
    #[error(
        "resistance slice {slice_index} point {point_index} has invalid resistance {resistance_milliohms} milliohms"
    )]
    NegativeResistance {
        /// Zero-based slice index.
        slice_index: usize,
        /// Zero-based point index within the slice curve.
        point_index: usize,
        /// Offending resistance value in milliohms.
        resistance_milliohms: f64,
    },
    /// Query temperature fell outside the surface's measured temperature bounds.
    #[error(
        "temperature {temperature_millicelsius} millicelsius is outside [{min_millicelsius}, {max_millicelsius}]"
    )]
    OutOfTemperatureRange {
        /// Queried temperature in millicelsius.
        temperature_millicelsius: i32,
        /// Minimum characterized temperature in millicelsius.
        min_millicelsius: i32,
        /// Maximum characterized temperature in millicelsius.
        max_millicelsius: i32,
    },
    /// Query state of charge fell outside an active slice's measured domain.
    #[error(
        "state of charge lookup failed on {temperature_millicelsius} millicelsius slice: {source}"
    )]
    OutOfSocRange {
        /// Temperature of the slice whose lookup failed, in millicelsius.
        temperature_millicelsius: i32,
        /// Underlying curve lookup error.
        #[source]
        source: CurveLookupError,
    },
    /// Bilinear interpolation produced a non-finite result.
    #[error("resistance surface interpolation produced a non-finite result")]
    NonFiniteResult,
}

/// Zero-allocation 2D bilinear temperature-and-state-of-charge resistance surface.
///
/// Slices must be ordered by strictly increasing temperature and contain finite,
/// non-negative cell internal resistance in milliohms.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResistanceSurfaceRef<'a> {
    slices: &'a [ResistanceSlice<'a>],
}

impl<'a> ResistanceSurfaceRef<'a> {
    /// Validates a slice of temperature-indexed resistance curves.
    ///
    /// # Errors
    ///
    /// Returns [`ResistanceSurfaceError`] when fewer than two slices are given,
    /// temperatures are not strictly increasing, or any knot resistance is
    /// negative or non-finite.
    pub fn new(slices: &'a [ResistanceSlice<'a>]) -> Result<Self, ResistanceSurfaceError> {
        if slices.len() < 2 {
            return Err(ResistanceSurfaceError::InsufficientData {
                count: slices.len(),
            });
        }

        let mut previous_temp: Option<i32> = None;
        for (slice_index, slice) in slices.iter().enumerate() {
            let temp_mc = slice.temperature.as_millicelsius();
            if let Some(prev_mc) = previous_temp
                && temp_mc <= prev_mc
            {
                return Err(ResistanceSurfaceError::NonIncreasingTemperature {
                    index: slice_index,
                    previous_millicelsius: prev_mc,
                    temperature_millicelsius: temp_mc,
                });
            }

            for (point_index, point) in slice.resistance_curve.points().iter().enumerate() {
                if !point.y.is_finite() || point.y < 0.0 {
                    return Err(ResistanceSurfaceError::NegativeResistance {
                        slice_index,
                        point_index,
                        resistance_milliohms: point.y,
                    });
                }
            }

            previous_temp = Some(temp_mc);
        }

        Ok(Self { slices })
    }

    /// Returns the validated temperature-indexed slices.
    #[must_use]
    pub const fn slices(&self) -> &'a [ResistanceSlice<'a>] {
        self.slices
    }

    /// Returns the measured `(min_temperature, max_temperature)` bounds.
    #[must_use]
    pub fn temperature_bounds(&self) -> Option<(Temperature, Temperature)> {
        match self.slices {
            [first, .., last] => Some((first.temperature, last.temperature)),
            _ => None,
        }
    }

    /// Bilinearly interpolates single-cell internal resistance in milliohms at
    /// `temperature` and `soc_percent` without extrapolating in either axis.
    ///
    /// # Errors
    ///
    /// Returns [`ResistanceSurfaceError`] when `temperature` is outside the
    /// characterized range, `soc_percent` is non-finite or outside an adjacent
    /// slice's domain, or interpolation fails to produce a finite value.
    pub fn lookup_milliohms(
        &self,
        temperature: Temperature,
        soc_percent: f64,
    ) -> Result<f64, ResistanceSurfaceError> {
        let temp_mc = temperature.as_millicelsius();
        if !soc_percent.is_finite() {
            return Err(ResistanceSurfaceError::OutOfSocRange {
                temperature_millicelsius: temp_mc,
                source: CurveLookupError::NonFiniteInput,
            });
        }

        let [first, .., last] = self.slices else {
            return Err(ResistanceSurfaceError::InsufficientData {
                count: self.slices.len(),
            });
        };
        let min_mc = first.temperature.as_millicelsius();
        let max_mc = last.temperature.as_millicelsius();
        if temp_mc < min_mc || temp_mc > max_mc {
            return Err(ResistanceSurfaceError::OutOfTemperatureRange {
                temperature_millicelsius: temp_mc,
                min_millicelsius: min_mc,
                max_millicelsius: max_mc,
            });
        }

        let upper_idx = self
            .slices
            .partition_point(|slice| slice.temperature.as_millicelsius() < temp_mc);
        let Some(upper) = self.slices.get(upper_idx) else {
            return Err(ResistanceSurfaceError::NonFiniteResult);
        };
        let upper_mc = upper.temperature.as_millicelsius();
        if upper_mc == temp_mc {
            return upper
                .resistance_curve
                .lookup(soc_percent)
                .map_err(|source| ResistanceSurfaceError::OutOfSocRange {
                    temperature_millicelsius: temp_mc,
                    source,
                });
        }

        let Some(lower) = self.slices.get(upper_idx.saturating_sub(1)) else {
            return Err(ResistanceSurfaceError::NonFiniteResult);
        };
        let lower_mc = lower.temperature.as_millicelsius();
        let low_resistance = lower
            .resistance_curve
            .lookup(soc_percent)
            .map_err(|source| ResistanceSurfaceError::OutOfSocRange {
                temperature_millicelsius: lower_mc,
                source,
            })?;
        let high_resistance = upper
            .resistance_curve
            .lookup(soc_percent)
            .map_err(|source| ResistanceSurfaceError::OutOfSocRange {
                temperature_millicelsius: upper_mc,
                source,
            })?;

        lerp_bounded(
            f64::from(temp_mc),
            f64::from(lower_mc),
            low_resistance,
            f64::from(upper_mc),
            high_resistance,
        )
        .map_err(|_| ResistanceSurfaceError::NonFiniteResult)
    }
}

/// Reason a [`PackTopology`] or parallel current split was rejected.
#[derive(Clone, Copy, Debug, Error, Eq, PartialEq)]
pub enum TopologyError {
    /// Series cell count was zero.
    #[error("series cell count must be greater than zero")]
    ZeroSeriesCells,
    /// Parallel cell count was zero.
    #[error("parallel cell count must be greater than zero")]
    ZeroParallelCells,
    /// Both series and parallel cell counts were zero.
    #[error("series and parallel cell counts must be greater than zero")]
    ZeroSeriesAndParallelCells,
}

/// Errors returned by pack-sag calculations and current-per-cell conversions.
#[derive(Clone, Copy, Debug, Error, PartialEq)]
pub enum PackSagError {
    /// No resistance curve, surface, or explicit resistance value was provided.
    #[error("missing resistance evidence for pack sag estimate")]
    MissingResistance,
    /// Temperature was omitted when evaluating a temperature-dependent surface.
    #[error("missing temperature for temperature-dependent resistance lookup")]
    MissingTemperature,
    /// State of charge was omitted.
    #[error("missing state of charge for pack sag estimate")]
    MissingSoc,
    /// Pack current was omitted.
    #[error("missing pack current for pack sag estimate")]
    MissingCurrent,
    /// Measured current magnitude lacked an established physical direction.
    #[error("cannot compute voltage sag with ambiguous current direction")]
    AmbiguousCurrentDirection,
    /// Series or parallel cell count was zero.
    #[error("invalid pack topology: {0}")]
    InvalidTopology(#[source] TopologyError),
    /// Curve lookup input or value was non-finite or outside measured bounds.
    #[error("curve lookup out of range: {0}")]
    OutOfRange(#[source] CurveLookupError),
    /// 2D resistance surface lookup failed on temperature bounds or data validity.
    #[error("resistance surface lookup failed: {0}")]
    ResistanceSurface(#[source] ResistanceSurfaceError),
    /// Explicit or interpolated internal resistance was negative or non-finite.
    #[error("invalid resistance value: {milliohms} milliohms")]
    InvalidResistance {
        /// Offending resistance value in milliohms.
        milliohms: f64,
    },
    /// Interpolated cell open-circuit voltage was negative or non-finite.
    #[error("invalid cell open-circuit voltage: {millivolts} millivolts")]
    InvalidVoltage {
        /// Offending voltage value in millivolts.
        millivolts: f64,
    },
    /// Calculated loaded pack or cell voltage dropped below zero millivolts.
    #[error("estimated loaded voltage is negative: {estimated_millivolts} millivolts")]
    NegativeEstimatedVoltage {
        /// Negative estimated voltage in millivolts.
        estimated_millivolts: f64,
    },
    /// Calculated value exceeded the fixed-point output range or became non-finite.
    #[error("numeric overflow during pack sag calculation")]
    NumericOverflow,
}

/// Validated non-zero series and parallel cell counts for a battery pack.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PackTopology {
    series_cells: SeriesCount,
    parallel_cells: u8,
}

impl PackTopology {
    /// Creates a validated pack topology, rejecting zero series or zero parallel counts.
    ///
    /// # Errors
    ///
    /// Returns [`PackSagError::InvalidTopology`] when either count is zero.
    pub fn new(series_cells: SeriesCount, parallel_cells: u8) -> Result<Self, PackSagError> {
        match (series_cells.get(), parallel_cells) {
            (0, 0) => Err(PackSagError::InvalidTopology(
                TopologyError::ZeroSeriesAndParallelCells,
            )),
            (0, _) => Err(PackSagError::InvalidTopology(
                TopologyError::ZeroSeriesCells,
            )),
            (_, 0) => Err(PackSagError::InvalidTopology(
                TopologyError::ZeroParallelCells,
            )),
            _ => Ok(Self {
                series_cells,
                parallel_cells,
            }),
        }
    }

    /// Returns the number of series-connected cell groups.
    #[must_use]
    pub const fn series_cells(self) -> SeriesCount {
        self.series_cells
    }

    /// Returns the number of parallel cells per series group.
    #[must_use]
    pub const fn parallel_cells(self) -> u8 {
        self.parallel_cells
    }

    /// Scales single-cell internal resistance to pack resistance (`R_cell * S / P`).
    ///
    /// # Errors
    ///
    /// Returns [`PackSagError::InvalidResistance`] when `cell_resistance_milliohms`
    /// is negative or non-finite, or [`PackSagError::NumericOverflow`] if scaling
    /// overflows `f64`.
    pub fn pack_resistance_milliohms(
        self,
        cell_resistance_milliohms: f64,
    ) -> Result<f64, PackSagError> {
        if !cell_resistance_milliohms.is_finite() || cell_resistance_milliohms < 0.0 {
            return Err(PackSagError::InvalidResistance {
                milliohms: cell_resistance_milliohms,
            });
        }

        let pack_resistance = cell_resistance_milliohms * f64::from(self.series_cells.get())
            / f64::from(self.parallel_cells);
        if !pack_resistance.is_finite() {
            return Err(PackSagError::NumericOverflow);
        }
        Ok(pack_resistance)
    }

    /// Converts pack internal resistance to single-cell resistance (`R_pack * P / S`).
    ///
    /// # Errors
    ///
    /// Returns [`PackSagError::InvalidResistance`] when `pack_resistance_milliohms`
    /// is negative or non-finite, or [`PackSagError::NumericOverflow`] if scaling
    /// overflows `f64`.
    pub fn cell_resistance_from_pack_milliohms(
        self,
        pack_resistance_milliohms: f64,
    ) -> Result<f64, PackSagError> {
        if !pack_resistance_milliohms.is_finite() || pack_resistance_milliohms < 0.0 {
            return Err(PackSagError::InvalidResistance {
                milliohms: pack_resistance_milliohms,
            });
        }

        let cell_resistance = pack_resistance_milliohms * f64::from(self.parallel_cells)
            / f64::from(self.series_cells.get());
        if !cell_resistance.is_finite() {
            return Err(PackSagError::NumericOverflow);
        }
        Ok(cell_resistance)
    }
}

/// Source of internal resistance evidence for pack sag estimation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ResistanceEvidence<'a> {
    /// Temperature-and-state-of-charge resistance surface yielding single-cell milliohms.
    Surface(ResistanceSurfaceRef<'a>),
    /// State-of-charge-to-cell-resistance curve yielding single-cell milliohms.
    SocCurve(MonotonicCurveRef<'a>),
    /// Explicit single-cell internal resistance in milliohms.
    CellMilliohms(f64),
    /// Explicit pack-level internal resistance in milliohms.
    PackMilliohms(f64),
}

/// Borrowed inputs required to evaluate a resistance-backed pack sag estimate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PackSagInput<'a> {
    /// Validated series and parallel pack topology.
    pub topology: PackTopology,
    /// State of charge in percent.
    pub soc_percent: Option<f64>,
    /// Cell or pack temperature; required when `resistance` is a [`ResistanceEvidence::Surface`].
    pub temperature: Option<Temperature>,
    /// Physical pack current with established direction.
    pub pack_current: Option<BatteryCurrent>,
    /// Validated single-cell open-circuit voltage curve (state-of-charge percent -> millivolts).
    pub ocv_curve: MonotonicCurveRef<'a>,
    /// Internal resistance evidence; missing resistance yields [`PackSagError::MissingResistance`].
    pub resistance: Option<ResistanceEvidence<'a>>,
}

/// Resistance-backed cell and pack voltage sag estimate.
///
/// Uses the discharge-positive sign convention: positive `cell_current_ma`,
/// `cell_sag_mv`, and `pack_sag` represent discharge (loaded voltage drops below
/// open-circuit voltage); negative values represent charge or regeneration
/// (loaded voltage rises above open-circuit voltage).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PackSagEstimate {
    /// Signed per-cell current in milliamps (discharge positive, charge/regen negative).
    pub cell_current_ma: i32,
    /// Single-cell open-circuit voltage in millivolts.
    pub cell_ocv_mv: i32,
    /// Single-cell internal resistance in milliohms, rounded to the nearest integer.
    pub cell_resistance_milliohms: u32,
    /// Signed per-cell voltage sag (`I_cell * R_cell`) in millivolts.
    ///
    /// Positive on discharge (`OCV - sag < OCV`), negative on charge/regen
    /// (`OCV - sag > OCV`).
    pub cell_sag_mv: VoltageDelta,
    /// Estimated loaded single-cell voltage (`cell_ocv_mv - cell_sag_mv`) in millivolts.
    pub estimated_cell_voltage_mv: i32,
    /// Pack open-circuit voltage (`series * cell_ocv`) in millivolts.
    pub pack_ocv_mv: i32,
    /// Signed pack voltage sag (`I_pack * R_pack = series * cell_sag`) in millivolts.
    ///
    /// Positive on discharge, negative on charge/regen.
    pub pack_sag: VoltageDelta,
    /// Estimated loaded pack voltage (`pack_ocv - pack_sag`), verified non-negative.
    pub estimated_pack_voltage: Voltage,
}

/// Derives signed per-cell current in milliamps using a discharge-positive convention.
///
/// - [`BatteryCurrent::Out`] produces a positive current (voltage drop under load).
/// - [`BatteryCurrent::In`] produces a negative current (voltage rise under charge/regen).
/// - [`BatteryCurrent::Zero`] produces `0`.
/// - [`BatteryCurrent::Unknown`] returns [`PackSagError::AmbiguousCurrentDirection`].
///
/// # Errors
///
/// Returns [`PackSagError::InvalidTopology`] when `parallel_cells` is zero,
/// [`PackSagError::AmbiguousCurrentDirection`] when direction is unknown, or
/// [`PackSagError::NumericOverflow`] when the result does not fit in `i32`.
pub fn cell_current_milliamps(
    pack_current: BatteryCurrent,
    parallel_cells: u8,
) -> Result<i32, PackSagError> {
    if parallel_cells == 0 {
        return Err(PackSagError::InvalidTopology(
            TopologyError::ZeroParallelCells,
        ));
    }

    let (magnitude, negative) = match pack_current {
        BatteryCurrent::Zero => return Ok(0),
        BatteryCurrent::Out(value) => (u64::from(value.as_milliamps()), false),
        BatteryCurrent::In(value) => (u64::from(value.as_milliamps()), true),
        BatteryCurrent::Unknown(_) => return Err(PackSagError::AmbiguousCurrentDirection),
    };

    let divisor = u64::from(parallel_cells);
    let rounded = (magnitude + divisor / 2) / divisor;
    let signed = if negative {
        -i128::from(rounded)
    } else {
        i128::from(rounded)
    };
    i32::try_from(signed).map_err(|_| PackSagError::NumericOverflow)
}

fn signed_pack_current_milliamps_f64(pack_current: BatteryCurrent) -> Result<f64, PackSagError> {
    match pack_current {
        BatteryCurrent::Zero => Ok(0.0),
        BatteryCurrent::Out(value) => Ok(f64::from(value.as_milliamps())),
        BatteryCurrent::In(value) => Ok(-f64::from(value.as_milliamps())),
        BatteryCurrent::Unknown(_) => Err(PackSagError::AmbiguousCurrentDirection),
    }
}

#[allow(clippy::cast_possible_truncation)]
fn checked_round_f64_to_i32(value: f64) -> Result<i32, PackSagError> {
    if !value.is_finite() {
        return Err(PackSagError::NumericOverflow);
    }
    let rounded = value.round();
    if rounded < f64::from(i32::MIN) || rounded > f64::from(i32::MAX) {
        return Err(PackSagError::NumericOverflow);
    }
    // Safe: `rounded` is a finite integer verified within `[i32::MIN, i32::MAX]`.
    Ok(rounded as i32)
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn checked_round_f64_to_u32(value: f64) -> Result<u32, PackSagError> {
    if !value.is_finite() {
        return Err(PackSagError::NumericOverflow);
    }
    let rounded = value.round();
    if rounded < 0.0 || rounded > f64::from(u32::MAX) {
        return Err(PackSagError::NumericOverflow);
    }
    // Safe: `rounded` is a finite integer verified within `[0, u32::MAX]`.
    Ok(rounded as u32)
}

/// Computes a conservative, allocation-free resistance-backed pack sag estimate.
///
/// Missing required evidence always returns a typed [`PackSagError`] rather
/// than substituting default resistance, temperature, state-of-charge, or
/// current values. State-of-charge lookup failures on both 1D curves and 2D
/// resistance surfaces are returned as [`PackSagError::OutOfRange`].
///
/// # Errors
///
/// Returns [`PackSagError`] when any required input is missing, current
/// direction is ambiguous, topology is invalid, a lookup falls outside measured
/// bounds, resistance or open-circuit voltage is negative/non-finite, the
/// estimated loaded voltage is negative, or a fixed-point conversion overflows.
pub fn estimate_pack_sag(input: &PackSagInput<'_>) -> Result<PackSagEstimate, PackSagError> {
    let soc_percent = input.soc_percent.ok_or(PackSagError::MissingSoc)?;
    let pack_current = input.pack_current.ok_or(PackSagError::MissingCurrent)?;
    let resistance_evidence = input.resistance.ok_or(PackSagError::MissingResistance)?;

    let parallel_cells = input.topology.parallel_cells();
    let series_cells = input.topology.series_cells().get();
    if series_cells == 0 && parallel_cells == 0 {
        return Err(PackSagError::InvalidTopology(
            TopologyError::ZeroSeriesAndParallelCells,
        ));
    }
    if series_cells == 0 {
        return Err(PackSagError::InvalidTopology(
            TopologyError::ZeroSeriesCells,
        ));
    }

    let cell_current_ma = cell_current_milliamps(pack_current, parallel_cells)?;
    let pack_current_ma_f64 = signed_pack_current_milliamps_f64(pack_current)?;
    let cell_current_ma_f64 = pack_current_ma_f64 / f64::from(parallel_cells);

    let cell_ocv_mv_f64 = input
        .ocv_curve
        .lookup(soc_percent)
        .map_err(PackSagError::OutOfRange)?;
    if !cell_ocv_mv_f64.is_finite() || cell_ocv_mv_f64 < 0.0 {
        return Err(PackSagError::InvalidVoltage {
            millivolts: cell_ocv_mv_f64,
        });
    }

    let cell_resistance_f64 = match resistance_evidence {
        ResistanceEvidence::Surface(surface) => {
            let temperature = input.temperature.ok_or(PackSagError::MissingTemperature)?;
            surface
                .lookup_milliohms(temperature, soc_percent)
                .map_err(|err| match err {
                    ResistanceSurfaceError::OutOfSocRange { source, .. } => {
                        PackSagError::OutOfRange(source)
                    }
                    other => PackSagError::ResistanceSurface(other),
                })?
        }
        ResistanceEvidence::SocCurve(curve) => curve
            .lookup(soc_percent)
            .map_err(PackSagError::OutOfRange)?,
        ResistanceEvidence::CellMilliohms(milliohms) => milliohms,
        ResistanceEvidence::PackMilliohms(pack_milliohms) => input
            .topology
            .cell_resistance_from_pack_milliohms(pack_milliohms)?,
    };
    if !cell_resistance_f64.is_finite() || cell_resistance_f64 < 0.0 {
        return Err(PackSagError::InvalidResistance {
            milliohms: cell_resistance_f64,
        });
    }

    // Current in mA times resistance in mOhm equals microvolts; divide by 1_000 for millivolts.
    let cell_sag_mv_f64 = (cell_current_ma_f64 * cell_resistance_f64) / 1_000.0;
    let estimated_cell_mv_f64 = cell_ocv_mv_f64 - cell_sag_mv_f64;
    let series_f64 = f64::from(series_cells);
    let pack_ocv_mv_f64 = cell_ocv_mv_f64 * series_f64;
    let pack_sag_mv_f64 = cell_sag_mv_f64 * series_f64;
    let estimated_pack_mv_f64 = pack_ocv_mv_f64 - pack_sag_mv_f64;

    if !estimated_cell_mv_f64.is_finite() || !estimated_pack_mv_f64.is_finite() {
        return Err(PackSagError::NumericOverflow);
    }
    if estimated_cell_mv_f64 < 0.0 {
        return Err(PackSagError::NegativeEstimatedVoltage {
            estimated_millivolts: estimated_cell_mv_f64,
        });
    }
    if estimated_pack_mv_f64 < 0.0 {
        return Err(PackSagError::NegativeEstimatedVoltage {
            estimated_millivolts: estimated_pack_mv_f64,
        });
    }

    let cell_ocv_mv = checked_round_f64_to_i32(cell_ocv_mv_f64)?;
    let cell_resistance_milliohms = checked_round_f64_to_u32(cell_resistance_f64)?;
    let cell_sag_mv = checked_round_f64_to_i32(cell_sag_mv_f64)?;
    let estimated_cell_voltage_mv = checked_round_f64_to_i32(estimated_cell_mv_f64)?;
    let pack_ocv_mv = checked_round_f64_to_i32(pack_ocv_mv_f64)?;
    let pack_sag = checked_round_f64_to_i32(pack_sag_mv_f64)?;
    let estimated_pack_mv = checked_round_f64_to_i32(estimated_pack_mv_f64)?;
    if estimated_cell_voltage_mv < 0 || estimated_pack_mv < 0 {
        return Err(PackSagError::NegativeEstimatedVoltage {
            estimated_millivolts: estimated_pack_mv_f64,
        });
    }

    Ok(PackSagEstimate {
        cell_current_ma,
        cell_ocv_mv,
        cell_resistance_milliohms,
        cell_sag_mv: VoltageDelta::from_millivolts(cell_sag_mv),
        estimated_cell_voltage_mv,
        pack_ocv_mv,
        pack_sag: VoltageDelta::from_millivolts(pack_sag),
        estimated_pack_voltage: Voltage::from_millivolts(estimated_pack_mv),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const EPS: f64 = 1e-9;

    const OCV_POINTS: [CurvePoint; 5] = [
        CurvePoint::new(0.0, 3_000.0),
        CurvePoint::new(25.0, 3_400.0),
        CurvePoint::new(50.0, 3_700.0),
        CurvePoint::new(75.0, 3_950.0),
        CurvePoint::new(100.0, 4_200.0),
    ];

    const DISCHARGE_POINTS: [CurvePoint; 4] = [
        CurvePoint::new(0.0, 4_200.0),
        CurvePoint::new(30.0, 3_800.0),
        CurvePoint::new(70.0, 3_500.0),
        CurvePoint::new(100.0, 3_000.0),
    ];

    const R_COLD_POINTS: [CurvePoint; 3] = [
        CurvePoint::new(0.0, 80.0),
        CurvePoint::new(50.0, 60.0),
        CurvePoint::new(100.0, 50.0),
    ];

    const R_WARM_POINTS: [CurvePoint; 3] = [
        CurvePoint::new(0.0, 40.0),
        CurvePoint::new(50.0, 20.0),
        CurvePoint::new(100.0, 15.0),
    ];

    fn assert_approx_eq(actual: f64, expected: f64, tol: f64) {
        assert!(
            (actual - expected).abs() <= tol,
            "expected {expected}, got {actual} (diff {})",
            (actual - expected).abs()
        );
    }

    #[test]
    fn curve_validation_rejects_invalid_inputs() {
        assert_eq!(
            MonotonicCurveRef::new(&[]),
            Err(CurveValidationError::InsufficientPoints { count: 0 })
        );
        assert_eq!(
            MonotonicCurveRef::new(&[CurvePoint::new(0.0, 3_000.0)]),
            Err(CurveValidationError::InsufficientPoints { count: 1 })
        );
        assert_eq!(
            MonotonicCurveRef::new(&[
                CurvePoint::new(0.0, 3_000.0),
                CurvePoint::new(f64::NAN, 4_000.0),
            ]),
            Err(CurveValidationError::NonFinitePoint { index: 1 })
        );
        assert_eq!(
            MonotonicCurveRef::new(&[
                CurvePoint::new(0.0, f64::INFINITY),
                CurvePoint::new(100.0, 4_000.0),
            ]),
            Err(CurveValidationError::NonFinitePoint { index: 0 })
        );
        assert_eq!(
            MonotonicCurveRef::new(&[
                CurvePoint::new(50.0, 3_500.0),
                CurvePoint::new(50.0, 3_600.0),
            ]),
            Err(CurveValidationError::NonIncreasingX {
                index: 1,
                previous_x: 50.0,
                x: 50.0,
            })
        );
        assert_eq!(
            MonotonicCurveRef::new(&[
                CurvePoint::new(60.0, 3_500.0),
                CurvePoint::new(50.0, 3_600.0),
            ]),
            Err(CurveValidationError::NonIncreasingX {
                index: 1,
                previous_x: 60.0,
                x: 50.0,
            })
        );
        assert_eq!(
            MonotonicCurveRef::new_with_monotonicity(
                &[
                    CurvePoint::new(0.0, 3_000.0),
                    CurvePoint::new(50.0, 3_500.0),
                    CurvePoint::new(100.0, 3_500.0),
                ],
                CurveMonotonicity::Increasing,
            ),
            Err(CurveValidationError::NonMonotonicY {
                index: 2,
                previous_y: 3_500.0,
                y: 3_500.0,
                expected: CurveMonotonicity::Increasing,
            })
        );
        assert_eq!(
            MonotonicCurveRef::new_with_monotonicity(
                &[
                    CurvePoint::new(0.0, 4_200.0),
                    CurvePoint::new(50.0, 3_700.0),
                    CurvePoint::new(100.0, 3_800.0),
                ],
                CurveMonotonicity::Decreasing,
            ),
            Err(CurveValidationError::NonMonotonicY {
                index: 2,
                previous_y: 3_700.0,
                y: 3_800.0,
                expected: CurveMonotonicity::Decreasing,
            })
        );
    }

    #[test]
    fn curve_forward_and_inverse_lookup_endpoints_midpoints_and_bounds() {
        let curve =
            MonotonicCurveRef::new_with_monotonicity(&OCV_POINTS, CurveMonotonicity::Increasing)
                .expect("valid increasing OCV curve");
        assert_eq!(curve.monotonicity(), CurveMonotonicity::Increasing);
        assert_eq!(curve.len(), 5);
        assert!(!curve.is_empty());
        assert_eq!(curve.x_bounds(), Some((0.0, 100.0)));
        assert_eq!(curve.y_bounds(), Some((3_000.0, 4_200.0)));

        // Exact endpoints and interior knots
        for point in OCV_POINTS {
            assert_approx_eq(curve.lookup(point.x).expect("in range"), point.y, EPS);
            assert_approx_eq(
                curve.lookup_inverse(point.y).expect("in range"),
                point.x,
                EPS,
            );
        }

        // Midpoint interpolation
        assert_approx_eq(curve.lookup(12.5).expect("midpoint"), 3_200.0, EPS);
        assert_approx_eq(curve.lookup(37.5).expect("midpoint"), 3_550.0, EPS);
        assert_approx_eq(curve.lookup_inverse(3_200.0).expect("inverse"), 12.5, EPS);
        assert_approx_eq(curve.lookup_inverse(3_550.0).expect("inverse"), 37.5, EPS);

        // Out-of-range and non-finite rejection
        assert_eq!(
            curve.lookup(-0.001),
            Err(CurveLookupError::BelowRange { min_x: 0.0 })
        );
        assert_eq!(
            curve.lookup(100.001),
            Err(CurveLookupError::AboveRange { max_x: 100.0 })
        );
        assert_eq!(
            curve.lookup(f64::NAN),
            Err(CurveLookupError::NonFiniteInput)
        );
        assert_eq!(
            curve.lookup(f64::INFINITY),
            Err(CurveLookupError::NonFiniteInput)
        );
        assert_eq!(
            curve.lookup_inverse(2_999.9),
            Err(CurveLookupError::InverseBelowRange { min_y: 3_000.0 })
        );
        assert_eq!(
            curve.lookup_inverse(4_200.1),
            Err(CurveLookupError::InverseAboveRange { max_y: 4_200.0 })
        );
        assert_eq!(
            curve.lookup_inverse(f64::NEG_INFINITY),
            Err(CurveLookupError::NonFiniteInput)
        );
    }

    #[test]
    fn decreasing_curve_and_owned_wrapper_inverse_round_trip() {
        let owned = MonotonicCurve::new_with_monotonicity(
            DISCHARGE_POINTS.to_vec(),
            CurveMonotonicity::Decreasing,
        )
        .expect("valid decreasing curve");
        assert_eq!(owned.monotonicity(), CurveMonotonicity::Decreasing);
        assert_eq!(owned.x_bounds(), Some((0.0, 100.0)));
        assert_eq!(owned.y_bounds(), Some((3_000.0, 4_200.0)));
        let borrowed = owned.as_ref();

        for step in 0..=100 {
            let x = f64::from(step);
            let y = borrowed.lookup(x).expect("in range");
            let x_back = borrowed.lookup_inverse(y).expect("round-trip");
            assert_approx_eq(x_back, x, 1e-6);
        }

        assert_eq!(
            borrowed.lookup_inverse(2_999.0),
            Err(CurveLookupError::InverseBelowRange { min_y: 3_000.0 })
        );
        assert_eq!(
            borrowed.lookup_inverse(4_201.0),
            Err(CurveLookupError::InverseAboveRange { max_y: 4_200.0 })
        );

        let plateau_points = [
            CurvePoint::new(0.0, 3_000.0),
            CurvePoint::new(50.0, 3_500.0),
            CurvePoint::new(100.0, 3_500.0),
        ];
        let plateau =
            MonotonicCurveRef::new(&plateau_points).expect("plateau curve valid under Any");
        assert_eq!(plateau.monotonicity(), CurveMonotonicity::NonDecreasing);
        assert_eq!(
            plateau.lookup_inverse(3_250.0),
            Err(CurveLookupError::NotInvertible {
                monotonicity: CurveMonotonicity::NonDecreasing,
            })
        );
    }

    #[test]
    fn resistance_surface_bilinear_interpolation_and_errors() {
        let cold = MonotonicCurveRef::new(&R_COLD_POINTS).expect("cold slice");
        let warm = MonotonicCurveRef::new(&R_WARM_POINTS).expect("warm slice");
        let slices = [
            ResistanceSlice::new(Temperature::from_celsius(0), cold),
            ResistanceSlice::new(Temperature::from_celsius(20), warm),
        ];

        assert_eq!(
            ResistanceSurfaceRef::new(&slices[..1]),
            Err(ResistanceSurfaceError::InsufficientData { count: 1 })
        );
        assert_eq!(
            ResistanceSurfaceRef::new(&[
                ResistanceSlice::new(Temperature::from_celsius(20), warm),
                ResistanceSlice::new(Temperature::from_celsius(20), cold),
            ]),
            Err(ResistanceSurfaceError::NonIncreasingTemperature {
                index: 1,
                previous_millicelsius: 20_000,
                temperature_millicelsius: 20_000,
            })
        );

        let neg_points = [CurvePoint::new(0.0, 10.0), CurvePoint::new(100.0, -5.0)];
        let neg_curve =
            MonotonicCurveRef::new(&neg_points).expect("curve itself allows negative y");
        assert_eq!(
            ResistanceSurfaceRef::new(&[
                ResistanceSlice::new(Temperature::from_celsius(0), cold),
                ResistanceSlice::new(Temperature::from_celsius(20), neg_curve),
            ]),
            Err(ResistanceSurfaceError::NegativeResistance {
                slice_index: 1,
                point_index: 1,
                resistance_milliohms: -5.0,
            })
        );

        let surface = ResistanceSurfaceRef::new(&slices).expect("valid resistance surface");
        assert_eq!(
            surface.temperature_bounds(),
            Some((Temperature::from_celsius(0), Temperature::from_celsius(20)))
        );

        // Exact slice lookups
        assert_approx_eq(
            surface
                .lookup_milliohms(Temperature::from_celsius(0), 50.0)
                .expect("cold 50%"),
            60.0,
            EPS,
        );
        assert_approx_eq(
            surface
                .lookup_milliohms(Temperature::from_celsius(20), 50.0)
                .expect("warm 50%"),
            20.0,
            EPS,
        );
        // Bilinear midpoint: T = 10 C (halfway between 0 and 20), SoC = 25% (cold 70, warm 30) -> 50
        assert_approx_eq(
            surface
                .lookup_milliohms(Temperature::from_celsius(10), 25.0)
                .expect("midpoint"),
            50.0,
            EPS,
        );

        // Out-of-range temperature and SoC
        assert_eq!(
            surface.lookup_milliohms(Temperature::from_celsius(-5), 50.0),
            Err(ResistanceSurfaceError::OutOfTemperatureRange {
                temperature_millicelsius: -5_000,
                min_millicelsius: 0,
                max_millicelsius: 20_000,
            })
        );
        assert_eq!(
            surface.lookup_milliohms(Temperature::from_celsius(10), 105.0),
            Err(ResistanceSurfaceError::OutOfSocRange {
                temperature_millicelsius: 0,
                source: CurveLookupError::AboveRange { max_x: 100.0 },
            })
        );
    }

    #[test]
    fn topology_validation_and_current_sign_conventions() {
        assert_eq!(
            PackTopology::new(SeriesCount::new(0), 0),
            Err(PackSagError::InvalidTopology(
                TopologyError::ZeroSeriesAndParallelCells
            ))
        );
        assert_eq!(
            PackTopology::new(SeriesCount::new(0), 4),
            Err(PackSagError::InvalidTopology(
                TopologyError::ZeroSeriesCells
            ))
        );
        assert_eq!(
            PackTopology::new(SeriesCount::new(20), 0),
            Err(PackSagError::InvalidTopology(
                TopologyError::ZeroParallelCells
            ))
        );

        let topology = PackTopology::new(SeriesCount::new(20), 4).expect("20S4P");
        // R_pack = R_cell * S / P = 25 * 20 / 4 = 125 mOhm
        assert_approx_eq(
            topology
                .pack_resistance_milliohms(25.0)
                .expect("pack resistance"),
            125.0,
            EPS,
        );
        assert_approx_eq(
            topology
                .cell_resistance_from_pack_milliohms(125.0)
                .expect("cell resistance"),
            25.0,
            EPS,
        );

        // Discharge is positive, charge/regen is negative, zero is zero, unknown is rejected
        assert_eq!(
            cell_current_milliamps(BatteryCurrent::current_out(40_000), 4),
            Ok(10_000)
        );
        assert_eq!(
            cell_current_milliamps(BatteryCurrent::current_in(40_000), 4),
            Ok(-10_000)
        );
        assert_eq!(cell_current_milliamps(BatteryCurrent::Zero, 4), Ok(0));
        assert_eq!(
            cell_current_milliamps(BatteryCurrent::unknown(5_000), 4),
            Err(PackSagError::AmbiguousCurrentDirection)
        );
        assert_eq!(
            cell_current_milliamps(BatteryCurrent::current_out(1_000), 0),
            Err(PackSagError::InvalidTopology(
                TopologyError::ZeroParallelCells
            ))
        );
        assert_eq!(
            cell_current_milliamps(BatteryCurrent::current_out(u32::MAX), 1),
            Err(PackSagError::NumericOverflow)
        );
    }

    #[test]
    fn estimate_pack_sag_discharge_regen_and_scaling_match_physics() {
        let ocv =
            MonotonicCurveRef::new_with_monotonicity(&OCV_POINTS, CurveMonotonicity::Increasing)
                .expect("OCV curve");
        let topology = PackTopology::new(SeriesCount::new(20), 4).expect("20S4P");

        // 20S4P at 50% SoC -> cell OCV = 3_700 mV, pack OCV = 74_000 mV
        // 40 A discharge -> I_cell = 10 A, R_cell = 25 mOhm -> cell sag = 250 mV, pack sag = 5_000 mV
        let discharge = estimate_pack_sag(&PackSagInput {
            topology,
            soc_percent: Some(50.0),
            temperature: None,
            pack_current: Some(BatteryCurrent::current_out(40_000)),
            ocv_curve: ocv,
            resistance: Some(ResistanceEvidence::CellMilliohms(25.0)),
        })
        .expect("discharge sag");
        assert_eq!(discharge.cell_current_ma, 10_000);
        assert_eq!(discharge.cell_ocv_mv, 3_700);
        assert_eq!(discharge.cell_resistance_milliohms, 25);
        assert_eq!(discharge.cell_sag_mv, VoltageDelta::from_millivolts(250));
        assert_eq!(discharge.estimated_cell_voltage_mv, 3_450);
        assert_eq!(discharge.pack_ocv_mv, 74_000);
        assert_eq!(discharge.pack_sag, VoltageDelta::from_millivolts(5_000));
        assert_eq!(
            discharge.estimated_pack_voltage,
            Voltage::from_millivolts(69_000)
        );

        // Equivalent explicit pack resistance (125 mOhm) produces identical result
        let from_pack_r = estimate_pack_sag(&PackSagInput {
            topology,
            soc_percent: Some(50.0),
            temperature: None,
            pack_current: Some(BatteryCurrent::current_out(40_000)),
            ocv_curve: ocv,
            resistance: Some(ResistanceEvidence::PackMilliohms(125.0)),
        })
        .expect("pack resistance sag");
        assert_eq!(from_pack_r, discharge);

        // Regen / charge raises voltage above OCV
        let regen = estimate_pack_sag(&PackSagInput {
            topology,
            soc_percent: Some(50.0),
            temperature: None,
            pack_current: Some(BatteryCurrent::current_in(20_000)),
            ocv_curve: ocv,
            resistance: Some(ResistanceEvidence::CellMilliohms(25.0)),
        })
        .expect("regen sag");
        assert_eq!(regen.cell_current_ma, -5_000);
        assert_eq!(regen.cell_sag_mv, VoltageDelta::from_millivolts(-125));
        assert_eq!(regen.estimated_cell_voltage_mv, 3_825);
        assert_eq!(regen.pack_sag, VoltageDelta::from_millivolts(-2_500));
        assert_eq!(
            regen.estimated_pack_voltage,
            Voltage::from_millivolts(76_500)
        );

        // Zero current gives zero sag
        let rest = estimate_pack_sag(&PackSagInput {
            topology,
            soc_percent: Some(50.0),
            temperature: None,
            pack_current: Some(BatteryCurrent::Zero),
            ocv_curve: ocv,
            resistance: Some(ResistanceEvidence::CellMilliohms(25.0)),
        })
        .expect("zero current");
        assert_eq!(rest.cell_sag_mv, VoltageDelta::from_millivolts(0));
        assert_eq!(rest.pack_sag, VoltageDelta::from_millivolts(0));
        assert_eq!(
            rest.estimated_pack_voltage,
            Voltage::from_millivolts(74_000)
        );
    }

    #[test]
    fn estimate_pack_sag_reports_exact_missing_and_invalid_errors() {
        let ocv =
            MonotonicCurveRef::new_with_monotonicity(&OCV_POINTS, CurveMonotonicity::Increasing)
                .expect("OCV curve");
        let cold = MonotonicCurveRef::new(&R_COLD_POINTS).expect("cold slice");
        let warm = MonotonicCurveRef::new(&R_WARM_POINTS).expect("warm slice");
        let slices = [
            ResistanceSlice::new(Temperature::from_celsius(0), cold),
            ResistanceSlice::new(Temperature::from_celsius(20), warm),
        ];
        let surface = ResistanceSurfaceRef::new(&slices).expect("surface");
        let topology = PackTopology::new(SeriesCount::new(16), 2).expect("16S2P");

        assert_eq!(
            estimate_pack_sag(&PackSagInput {
                topology,
                soc_percent: None,
                temperature: Some(Temperature::from_celsius(10)),
                pack_current: Some(BatteryCurrent::current_out(10_000)),
                ocv_curve: ocv,
                resistance: Some(ResistanceEvidence::Surface(surface)),
            }),
            Err(PackSagError::MissingSoc)
        );
        assert_eq!(
            estimate_pack_sag(&PackSagInput {
                topology,
                soc_percent: Some(50.0),
                temperature: Some(Temperature::from_celsius(10)),
                pack_current: None,
                ocv_curve: ocv,
                resistance: Some(ResistanceEvidence::Surface(surface)),
            }),
            Err(PackSagError::MissingCurrent)
        );
        assert_eq!(
            estimate_pack_sag(&PackSagInput {
                topology,
                soc_percent: Some(50.0),
                temperature: Some(Temperature::from_celsius(10)),
                pack_current: Some(BatteryCurrent::current_out(10_000)),
                ocv_curve: ocv,
                resistance: None,
            }),
            Err(PackSagError::MissingResistance)
        );
        assert_eq!(
            estimate_pack_sag(&PackSagInput {
                topology,
                soc_percent: Some(50.0),
                temperature: None,
                pack_current: Some(BatteryCurrent::current_out(10_000)),
                ocv_curve: ocv,
                resistance: Some(ResistanceEvidence::Surface(surface)),
            }),
            Err(PackSagError::MissingTemperature)
        );
        assert_eq!(
            estimate_pack_sag(&PackSagInput {
                topology,
                soc_percent: Some(50.0),
                temperature: Some(Temperature::from_celsius(10)),
                pack_current: Some(BatteryCurrent::unknown(10_000)),
                ocv_curve: ocv,
                resistance: Some(ResistanceEvidence::Surface(surface)),
            }),
            Err(PackSagError::AmbiguousCurrentDirection)
        );
        assert_eq!(
            estimate_pack_sag(&PackSagInput {
                topology,
                soc_percent: Some(120.0),
                temperature: Some(Temperature::from_celsius(10)),
                pack_current: Some(BatteryCurrent::current_out(10_000)),
                ocv_curve: ocv,
                resistance: Some(ResistanceEvidence::Surface(surface)),
            }),
            Err(PackSagError::OutOfRange(CurveLookupError::AboveRange {
                max_x: 100.0,
            }))
        );
    }

    #[test]
    fn estimate_pack_sag_surface_lookup_and_negative_voltage_error() {
        let ocv =
            MonotonicCurveRef::new_with_monotonicity(&OCV_POINTS, CurveMonotonicity::Increasing)
                .expect("OCV curve");
        let cold = MonotonicCurveRef::new(&R_COLD_POINTS).expect("cold slice");
        let warm = MonotonicCurveRef::new(&R_WARM_POINTS).expect("warm slice");
        let slices = [
            ResistanceSlice::new(Temperature::from_celsius(0), cold),
            ResistanceSlice::new(Temperature::from_celsius(20), warm),
        ];
        let surface = ResistanceSurfaceRef::new(&slices).expect("surface");
        let topology = PackTopology::new(SeriesCount::new(16), 2).expect("16S2P");

        // Surface valid lookup at T = 10 C, SoC = 50% -> R_cell = 40 mOhm
        let surface_est = estimate_pack_sag(&PackSagInput {
            topology,
            soc_percent: Some(50.0),
            temperature: Some(Temperature::from_celsius(10)),
            pack_current: Some(BatteryCurrent::current_out(10_000)),
            ocv_curve: ocv,
            resistance: Some(ResistanceEvidence::Surface(surface)),
        })
        .expect("surface estimate");
        assert_eq!(surface_est.cell_resistance_milliohms, 40);
        assert_eq!(surface_est.cell_current_ma, 5_000);
        assert_eq!(surface_est.cell_sag_mv, VoltageDelta::from_millivolts(200));
        assert_eq!(surface_est.pack_sag, VoltageDelta::from_millivolts(3_200));

        // Excessive discharge pushing estimated voltage below 0 V is rejected
        let negative_err = estimate_pack_sag(&PackSagInput {
            topology,
            soc_percent: Some(0.0),
            temperature: None,
            pack_current: Some(BatteryCurrent::current_out(200_000)),
            ocv_curve: ocv,
            resistance: Some(ResistanceEvidence::CellMilliohms(100.0)),
        });
        assert!(matches!(
            negative_err,
            Err(PackSagError::NegativeEstimatedVoltage { .. })
        ));
    }

    proptest! {
        #[test]
        fn increasing_curve_preserves_monotonicity_and_inverse_accuracy(
            x1 in 0.0_f64..=100.0,
            x2 in 0.0_f64..=100.0,
        ) {
            let curve = MonotonicCurveRef::new_with_monotonicity(
                &OCV_POINTS,
                CurveMonotonicity::Increasing,
            )
            .expect("valid OCV curve");
            let y1 = curve.lookup(x1).expect("x1 in bounds");
            let y2 = curve.lookup(x2).expect("x2 in bounds");
            if x1 <= x2 {
                prop_assert!(y1 <= y2);
            } else {
                prop_assert!(y1 >= y2);
            }
            let x1_back = curve.lookup_inverse(y1).expect("inverse in bounds");
            prop_assert!((x1_back - x1).abs() <= 1e-6);
        }

        #[test]
        fn series_and_parallel_scaling_are_consistent(
            series in 1_u8..=32,
            parallel in 1_u8..=16,
            current_ma in 1_u32..=100_000,
            cell_r_mohm in 0.0_f64..=50.0,
        ) {
            let ocv = MonotonicCurveRef::new_with_monotonicity(
                &OCV_POINTS,
                CurveMonotonicity::Increasing,
            )
            .expect("valid OCV curve");
            let topology = PackTopology::new(SeriesCount::new(series), parallel)
                .expect("non-zero topology");
            let pack_r_mohm = topology
                .pack_resistance_milliohms(cell_r_mohm)
                .expect("pack resistance");

            let from_cell = estimate_pack_sag(&PackSagInput {
                topology,
                soc_percent: Some(50.0),
                temperature: None,
                pack_current: Some(BatteryCurrent::current_out(current_ma)),
                ocv_curve: ocv,
                resistance: Some(ResistanceEvidence::CellMilliohms(cell_r_mohm)),
            });
            let from_pack = estimate_pack_sag(&PackSagInput {
                topology,
                soc_percent: Some(50.0),
                temperature: None,
                pack_current: Some(BatteryCurrent::current_out(current_ma)),
                ocv_curve: ocv,
                resistance: Some(ResistanceEvidence::PackMilliohms(pack_r_mohm)),
            });
            if let (Ok(cell_est), Ok(pack_est)) = (from_cell, from_pack) {
                prop_assert_eq!(cell_est.cell_current_ma, pack_est.cell_current_ma);
                prop_assert!((cell_est.pack_sag.as_millivolts() - pack_est.pack_sag.as_millivolts()).abs() <= 1);
                prop_assert!(cell_est.estimated_pack_voltage.as_millivolts() <= cell_est.pack_ocv_mv);
            }
        }
    }
}
