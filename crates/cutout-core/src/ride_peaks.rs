//! Timestamped ride peaks that preserve observation quality and telemetry gaps.

use crate::PhaseCurrent;

const DUTY_WINDOW_MS: u64 = 1_000;

/// One telemetry observation used for ride peak analysis.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RidePeakSample {
    /// Elapsed ride timestamp in milliseconds.
    pub elapsed_ms: u64,
    /// Ride segment identity. A new segment always breaks continuity.
    pub segment_id: u32,
    /// Signed motor phase current, when reported.
    pub phase_current: Option<PhaseCurrent>,
    /// Instantaneous PWM magnitude in permille (`0..=1_000`), when reported.
    pub pwm_permille: Option<u16>,
    /// Signed wheel speed in millimetres per second, when reported.
    pub wheel_speed_mm_per_s: Option<i32>,
    /// Signed GPS speed in millimetres per second, when reported.
    pub gps_speed_mm_per_s: Option<i32>,
}

/// A value observed at a precise ride timestamp.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RidePeakObservation<T> {
    /// Elapsed ride timestamp in milliseconds.
    pub at_ms: u64,
    /// Observed value.
    pub value: T,
}

/// Evidence classification for the highest raw wheel-speed observation.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SpeedPeakEvidence {
    /// There was no wheel-speed observation.
    #[default]
    NoSpeed,
    /// The raw wheel-speed observation had no contemporaneous GPS speed.
    GpsMissing,
    /// GPS indicated near-stationary motion while the wheel indicated motion.
    WheelSpin,
    /// Wheel and GPS speeds differed by more than the configured tolerance.
    GpsDisagreement,
    /// Wheel speed agreed with a contemporaneous GPS observation within tolerance.
    GpsCorroborated,
}

/// Tunable continuity and speed-evidence limits for [`compute_ride_peaks`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RidePeakConfig {
    /// Largest adjacent sample interval treated as continuously supported.
    pub max_sample_gap_ms: u64,
    /// GPS magnitudes at or below this are treated as near-stationary.
    pub stationary_gps_threshold_mm_per_s: u32,
    /// Wheel magnitude at or above this with near-stationary GPS is flagged as spin.
    pub wheel_spin_threshold_mm_per_s: u32,
    /// Maximum absolute wheel/GPS speed difference accepted as corroboration.
    pub gps_agreement_tolerance_mm_per_s: u32,
}

impl Default for RidePeakConfig {
    fn default() -> Self {
        Self {
            max_sample_gap_ms: 250,
            stationary_gps_threshold_mm_per_s: 1_000,
            wheel_spin_threshold_mm_per_s: 3_000,
            gps_agreement_tolerance_mm_per_s: 2_500,
        }
    }
}

/// Highest supported time-weighted PWM average over a continuous one-second interval.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SustainedDutyPeak {
    /// Inclusive interval start in elapsed ride milliseconds.
    pub start_ms: u64,
    /// Interval end in elapsed ride milliseconds (`start_ms + 1_000`).
    pub end_ms: u64,
    /// Time-weighted mean absolute PWM in permille, rounded down.
    pub average_pwm_permille: u16,
}

/// Raw telemetry peaks plus a separate GPS-corroborated speed peak.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RidePeaks {
    /// Maximum absolute phase current and its source timestamp.
    pub phase_current_peak: Option<RidePeakObservation<u32>>,
    /// Maximum instantaneous PWM and its source timestamp.
    pub instantaneous_pwm_peak: Option<RidePeakObservation<u16>>,
    /// Highest fully supported one-second time-weighted PWM interval.
    pub sustained_duty_peak: Option<SustainedDutyPeak>,
    /// Highest observed absolute wheel speed, retained even when suspect.
    pub raw_speed_peak: Option<RidePeakObservation<u32>>,
    /// Evidence classification for `raw_speed_peak`.
    pub raw_speed_peak_evidence: SpeedPeakEvidence,
    /// Highest wheel-speed observation corroborated by contemporaneous GPS.
    pub corroborated_speed_peak: Option<RidePeakObservation<u32>>,
}

/// Computes timestamped electrical and speed peaks from raw ride observations.
///
/// Samples are sorted by elapsed timestamp. For duty intervals, each sample's PWM is held until
/// the next sample, and an interval is supported only when every adjacent pair has a valid PWM,
/// belongs to the same segment, and is separated by at most `max_sample_gap_ms`. No value is
/// extrapolated before the first or after the last sample. Invalid PWM values above 1,000 are
/// ignored. Speed peaks use absolute magnitudes; a wheel-speed peak is corroborated only when
/// GPS is present, not classified as wheel spin, and within the configured speed tolerance.
/// Missing GPS never removes the raw observation and never creates a corroborated result.
#[must_use]
pub fn compute_ride_peaks(samples: &[RidePeakSample], config: RidePeakConfig) -> RidePeaks {
    let mut ordered = samples.to_vec();
    ordered.sort_by_key(|sample| sample.elapsed_ms);

    let mut peaks = RidePeaks::default();
    let mut peak_speed_evidence = SpeedPeakEvidence::NoSpeed;
    for sample in &ordered {
        if let Some(current) = sample.phase_current {
            let magnitude = current.as_milliamps().unsigned_abs();
            update_peak(&mut peaks.phase_current_peak, sample.elapsed_ms, magnitude);
        }
        if let Some(pwm) = sample.pwm_permille.filter(|pwm| *pwm <= 1_000) {
            update_peak(&mut peaks.instantaneous_pwm_peak, sample.elapsed_ms, pwm);
        }
        let Some(wheel_speed) = sample.wheel_speed_mm_per_s else {
            continue;
        };
        let magnitude = wheel_speed.unsigned_abs();
        let evidence = speed_evidence(sample, magnitude, config);
        let is_raw_peak = peaks
            .raw_speed_peak
            .is_none_or(|peak| magnitude > peak.value);
        if is_raw_peak {
            peaks.raw_speed_peak = Some(RidePeakObservation {
                at_ms: sample.elapsed_ms,
                value: magnitude,
            });
            peak_speed_evidence = evidence;
        }
        if evidence == SpeedPeakEvidence::GpsCorroborated {
            update_peak(
                &mut peaks.corroborated_speed_peak,
                sample.elapsed_ms,
                magnitude,
            );
        }
    }
    peaks.raw_speed_peak_evidence = peak_speed_evidence;
    peaks.sustained_duty_peak = highest_supported_duty_interval(&ordered, config.max_sample_gap_ms);
    peaks
}

fn speed_evidence(
    sample: &RidePeakSample,
    wheel_magnitude: u32,
    config: RidePeakConfig,
) -> SpeedPeakEvidence {
    let Some(gps_speed) = sample.gps_speed_mm_per_s else {
        return SpeedPeakEvidence::GpsMissing;
    };
    let gps_magnitude = gps_speed.unsigned_abs();
    if gps_magnitude <= config.stationary_gps_threshold_mm_per_s
        && wheel_magnitude >= config.wheel_spin_threshold_mm_per_s
    {
        return SpeedPeakEvidence::WheelSpin;
    }
    if wheel_magnitude.abs_diff(gps_magnitude) > config.gps_agreement_tolerance_mm_per_s {
        return SpeedPeakEvidence::GpsDisagreement;
    }
    SpeedPeakEvidence::GpsCorroborated
}

fn update_peak<T: Copy + Ord>(peak: &mut Option<RidePeakObservation<T>>, at_ms: u64, value: T) {
    if peak.is_none_or(|current| value > current.value) {
        *peak = Some(RidePeakObservation { at_ms, value });
    }
}

/// The integrated PWM between sample boundaries is linear. Its one-second
/// difference can only peak when either end of the window crosses a sample.
/// Use prefix areas so each candidate takes two binary searches, even on long rides.
fn highest_supported_duty_interval(
    samples: &[RidePeakSample],
    max_gap_ms: u64,
) -> Option<SustainedDutyPeak> {
    let mut best: Option<(u128, u64)> = None;
    let mut areas = Vec::new();
    let runs = samples.chunk_by(|left, right| {
        let step = right.elapsed_ms.saturating_sub(left.elapsed_ms);
        (1..=max_gap_ms).contains(&step)
            && left.segment_id == right.segment_id
            && left.pwm_permille.is_some_and(|pwm| pwm <= 1_000)
            && right.pwm_permille.is_some_and(|pwm| pwm <= 1_000)
    });
    for run in runs {
        let first = run[0].elapsed_ms;
        let last = run[run.len() - 1].elapsed_ms;
        if last - first < DUTY_WINDOW_MS {
            continue;
        }
        areas.clear();
        let mut area = 0_u128;
        areas.push(area);
        for pair in run.windows(2) {
            area += duty_area(pair[0], pair[1].elapsed_ms);
            areas.push(area);
        }
        let integral = |at_ms: u64| {
            let i = run.partition_point(|p| p.elapsed_ms <= at_ms) - 1;
            areas[i] + duty_area(run[i], at_ms)
        };
        for point in run {
            for start in [
                point.elapsed_ms,
                point.elapsed_ms.saturating_sub(DUTY_WINDOW_MS),
            ] {
                if start < first || start > last - DUTY_WINDOW_MS {
                    continue;
                }
                let weighted = integral(start + DUTY_WINDOW_MS) - integral(start);
                if best
                    .is_none_or(|(prior, at)| weighted > prior || (weighted == prior && start < at))
                {
                    best = Some((weighted, start));
                }
            }
        }
    }
    best.map(|(weighted, start_ms)| SustainedDutyPeak {
        start_ms,
        end_ms: start_ms + DUTY_WINDOW_MS,
        average_pwm_permille: u16::try_from(weighted / u128::from(DUTY_WINDOW_MS)).unwrap_or(1_000),
    })
}

fn duty_area(sample: RidePeakSample, until_ms: u64) -> u128 {
    // Only supported runs of valid samples reach this integration step.
    u128::from(sample.pwm_permille.expect("validated duty interval"))
        * u128::from(until_ms - sample.elapsed_ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(
        elapsed_ms: u64,
        pwm_permille: Option<u16>,
        wheel_speed_mm_per_s: Option<i32>,
        gps_speed_mm_per_s: Option<i32>,
    ) -> RidePeakSample {
        RidePeakSample {
            elapsed_ms,
            segment_id: 1,
            phase_current: None,
            pwm_permille,
            wheel_speed_mm_per_s,
            gps_speed_mm_per_s,
        }
    }

    #[test]
    fn long_ride_compares_exact_areas_before_rounding_and_keeps_the_earliest_tie() {
        let mut input: Vec<_> = (0..=36_000)
            .map(|i| sample(i * 100, Some(400), None, None))
            .collect();
        input[35_999].pwm_permille = Some(401);
        let peak = compute_ride_peaks(&input, RidePeakConfig::default())
            .sustained_duty_peak
            .unwrap();
        assert_eq!(peak.average_pwm_permille, 400);
        assert_eq!(peak.start_ms, 3_599_000);
    }

    #[test]
    fn simultaneous_pause_and_restart_do_not_join_adjacent_windows() {
        let mut input: Vec<_> = (0..=5)
            .map(|i| sample(i * 100, Some(900), None, None))
            .collect();
        input.extend((5..=10).map(|i| RidePeakSample {
            segment_id: 2,
            ..sample(i * 100, Some(800), None, None)
        }));
        assert!(
            compute_ride_peaks(&input, RidePeakConfig::default())
                .sustained_duty_peak
                .is_none()
        );
    }

    #[test]
    fn reports_timestamped_current_and_instantaneous_peaks_without_zero_defaults() {
        let mut first = sample(40, None, None, None);
        first.phase_current = Some(PhaseCurrent::from_milliamps(-18_250));
        let mut second = sample(75, Some(720), None, None);
        second.phase_current = Some(PhaseCurrent::from_milliamps(12_000));
        let peaks = compute_ride_peaks(&[second, first], RidePeakConfig::default());

        assert_eq!(
            peaks.phase_current_peak,
            Some(RidePeakObservation {
                at_ms: 40,
                value: 18_250
            })
        );
        assert_eq!(
            peaks.instantaneous_pwm_peak,
            Some(RidePeakObservation {
                at_ms: 75,
                value: 720
            })
        );
        assert_eq!(peaks.sustained_duty_peak, None);
        assert_eq!(peaks.raw_speed_peak, None);
        assert_eq!(peaks.corroborated_speed_peak, None);
    }

    #[test]
    fn highest_one_second_duty_is_time_weighted_over_irregular_supported_samples() {
        let mut samples = vec![
            sample(0, Some(200), None, None),
            sample(140, Some(200), None, None),
            sample(410, Some(900), None, None),
            sample(520, Some(200), None, None),
            sample(760, Some(200), None, None),
            sample(1_000, Some(200), None, None),
        ];
        // Reverse ordering demonstrates timestamp ordering is handled by the analytics.
        samples.reverse();
        let peaks = compute_ride_peaks(
            &samples,
            RidePeakConfig {
                max_sample_gap_ms: 300,
                ..RidePeakConfig::default()
            },
        );

        assert_eq!(
            peaks.sustained_duty_peak,
            Some(SustainedDutyPeak {
                start_ms: 0,
                end_ms: 1_000,
                average_pwm_permille: 277,
            })
        );
    }

    #[test]
    fn short_spike_does_not_appear_as_a_sustained_peak() {
        let samples = [
            sample(0, Some(100), None, None),
            sample(400, Some(100), None, None),
            sample(500, Some(1_000), None, None),
            sample(600, Some(100), None, None),
            sample(1_000, Some(100), None, None),
        ];
        let peaks = compute_ride_peaks(
            &samples,
            RidePeakConfig {
                max_sample_gap_ms: 500,
                ..RidePeakConfig::default()
            },
        );

        assert_eq!(peaks.instantaneous_pwm_peak.unwrap().value, 1_000);
        assert_eq!(peaks.sustained_duty_peak.unwrap().average_pwm_permille, 190);
    }

    #[test]
    fn sparse_gapped_missing_and_segment_changed_data_do_not_bridge_duty_windows() {
        let config = RidePeakConfig {
            max_sample_gap_ms: 300,
            ..RidePeakConfig::default()
        };
        for samples in [
            vec![
                sample(0, Some(900), None, None),
                sample(1_200, Some(900), None, None),
            ],
            vec![
                sample(0, Some(900), None, None),
                sample(500, Some(900), None, None),
                sample(501, None, None, None),
                sample(1_000, Some(900), None, None),
            ],
            vec![
                sample(0, Some(900), None, None),
                sample(500, Some(900), None, None),
                {
                    let mut resumed = sample(501, Some(900), None, None);
                    resumed.segment_id = 2;
                    resumed
                },
                {
                    let mut resumed = sample(1_000, Some(900), None, None);
                    resumed.segment_id = 2;
                    resumed
                },
            ],
        ] {
            assert_eq!(
                compute_ride_peaks(&samples, config).sustained_duty_peak,
                None
            );
        }
    }

    #[test]
    fn raw_speed_is_retained_but_stationary_wheel_spin_and_missing_gps_are_not_corroborated() {
        let spin = compute_ride_peaks(
            &[
                sample(10, Some(0), Some(12_000), Some(0)),
                sample(20, Some(0), Some(8_000), Some(100)),
            ],
            RidePeakConfig::default(),
        );
        assert_eq!(spin.raw_speed_peak.unwrap().value, 12_000);
        assert_eq!(spin.raw_speed_peak_evidence, SpeedPeakEvidence::WheelSpin);
        assert_eq!(spin.corroborated_speed_peak, None);

        let gps_missing = compute_ride_peaks(
            &[sample(30, Some(0), Some(-9_000), None)],
            RidePeakConfig::default(),
        );
        assert_eq!(gps_missing.raw_speed_peak.unwrap().value, 9_000);
        assert_eq!(
            gps_missing.raw_speed_peak_evidence,
            SpeedPeakEvidence::GpsMissing
        );
        assert_eq!(gps_missing.corroborated_speed_peak, None);
    }

    #[test]
    fn speed_peak_is_corroborated_only_with_matching_gps_and_keeps_raw_peak() {
        let peaks = compute_ride_peaks(
            &[
                sample(10, Some(0), Some(7_000), Some(6_500)),
                sample(20, Some(0), Some(12_000), Some(5_000)),
            ],
            RidePeakConfig::default(),
        );
        assert_eq!(peaks.raw_speed_peak.unwrap().value, 12_000);
        assert_eq!(
            peaks.raw_speed_peak_evidence,
            SpeedPeakEvidence::GpsDisagreement
        );
        assert_eq!(
            peaks.corroborated_speed_peak,
            Some(RidePeakObservation {
                at_ms: 10,
                value: 7_000
            })
        );
    }
}
