//! Shared analysis for ride samples that carry electrical evidence.
//! GPS-only points cannot establish wheel speed, PWM or pack energy.

use crate::{
    BatteryCurrentReading, RideOperatingState, VoltageReading, core_measured_battery_current,
    core_measured_voltage, core_ride_operating_state,
};
use cutout_core::ride_energy::UnknownIntervalReason;
use cutout_core::ride_peaks::{RidePeakObservation, SpeedPeakEvidence};
use cutout_core::{RideMeasurementSample, RideMeasurementsReport, analyze_ride_measurements};

/// Synchronized readings. Pack ID is a ride-local key, never a BLE address.
#[derive(Clone, Copy, Debug, uniffi::Record)]
pub struct MobileRideMeasurementDto {
    pub elapsed_ms: u64,
    pub segment_id: u32,
    pub pack_id: Option<u32>,
    pub voltage: Option<VoltageReading>,
    pub battery_current: Option<BatteryCurrentReading>,
    pub operating_state: RideOperatingState,
    /// Explicit connection evidence only. Unknown is distinct from unplugged.
    pub charger_connected: Option<bool>,
    pub phase_current_ma: Option<i32>,
    pub pwm_permille: Option<u16>,
    pub wheel_speed_mm_per_s: Option<i32>,
    pub gps_speed_mm_per_s: Option<i32>,
}

/// A nonnegative magnitude in the field's named unit and its time in the ride.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct MobileRidePeakDto {
    pub at_ms: u64,
    pub value: u32,
}

impl<T: Into<u32>> From<RidePeakObservation<T>> for MobileRidePeakDto {
    fn from(peak: RidePeakObservation<T>) -> Self {
        Self {
            at_ms: peak.at_ms,
            value: peak.value.into(),
        }
    }
}

/// A one-second average backed by uninterrupted duty observations.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct MobileRideDutyWindowDto {
    pub start_ms: u64,
    pub end_ms: u64,
    pub average_pwm_permille: u16,
}

/// GPS evidence for the peak wheel speed. This grants no leaderboard eligibility.
#[derive(Clone, Debug, Default, PartialEq, Eq, uniffi::Enum)]
pub enum MobileRideSpeedEvidenceDto {
    #[default]
    NoSpeed,
    GpsMissing,
    WheelSpin,
    GpsDisagreement,
    GpsCorroborated,
}

impl From<SpeedPeakEvidence> for MobileRideSpeedEvidenceDto {
    fn from(value: SpeedPeakEvidence) -> Self {
        match value {
            SpeedPeakEvidence::NoSpeed => Self::NoSpeed,
            SpeedPeakEvidence::GpsMissing => Self::GpsMissing,
            SpeedPeakEvidence::WheelSpin => Self::WheelSpin,
            SpeedPeakEvidence::GpsDisagreement => Self::GpsDisagreement,
            SpeedPeakEvidence::GpsCorroborated => Self::GpsCorroborated,
        }
    }
}

/// A plugged-in interval. One observation may establish a stop without establishing energy.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct MobileRideRechargeDto {
    pub start_ms: u64,
    pub end_ms: u64,
    pub recharged_uwh: Option<u64>,
}

/// Partial energy totals only cover the qualified intervals. Positive net means energy gained.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct MobileRideEnergyTotalsDto {
    pub used_uwh: u64,
    pub regenerated_uwh: u64,
    pub recharged_uwh: u64,
    pub net_change_uwh: i64,
}

/// Interval exclusions retained independently of the observed energy.
#[derive(Clone, Default, Debug, PartialEq, Eq, uniffi::Record)]
pub struct MobileRideEnergyGapsDto {
    pub invalid_time: u64,
    pub gap_too_large: u64,
    pub missing_or_untrusted: u64,
    pub ambiguous_flow: u64,
    pub pack_changed_or_unknown: u64,
    pub anomalous_value: u64,
}

/// Independent peaks and energy totals for the same input.
#[derive(Clone, Debug, Default, PartialEq, Eq, uniffi::Record)]
pub struct MobileRideMeasurementsDto {
    pub phase_current_peak_ma: Option<MobileRidePeakDto>,
    pub instantaneous_pwm_permille: Option<MobileRidePeakDto>,
    pub sustained_duty: Option<MobileRideDutyWindowDto>,
    pub raw_speed_mm_per_s: Option<MobileRidePeakDto>,
    pub raw_speed_evidence: MobileRideSpeedEvidenceDto,
    pub corroborated_speed_mm_per_s: Option<MobileRidePeakDto>,
    pub energy: Option<MobileRideEnergyTotalsDto>,
    pub qualified_intervals: u64,
    pub unknown_samples: u64,
    pub excluded_intervals: MobileRideEnergyGapsDto,
    pub recharge_stops: Vec<MobileRideRechargeDto>,
}

impl From<RideMeasurementsReport> for MobileRideMeasurementsDto {
    fn from(report: RideMeasurementsReport) -> Self {
        let mut gaps = MobileRideEnergyGapsDto::default();
        for (reason, count) in report.energy.unknown_interval_counts {
            match reason {
                UnknownIntervalReason::InvalidTime => gaps.invalid_time = count,
                UnknownIntervalReason::GapTooLarge => gaps.gap_too_large = count,
                UnknownIntervalReason::MissingOrUntrustedSample => {
                    gaps.missing_or_untrusted = count;
                }
                UnknownIntervalReason::AmbiguousFlow => gaps.ambiguous_flow = count,
                UnknownIntervalReason::PackChangedOrUnknown => {
                    gaps.pack_changed_or_unknown = count;
                }
                UnknownIntervalReason::AnomalousValue => gaps.anomalous_value = count,
            }
        }
        Self {
            phase_current_peak_ma: report.peaks.phase_current_peak.map(Into::into),
            instantaneous_pwm_permille: report.peaks.instantaneous_pwm_peak.map(Into::into),
            sustained_duty: report
                .peaks
                .sustained_duty_peak
                .map(|peak| MobileRideDutyWindowDto {
                    start_ms: peak.start_ms,
                    end_ms: peak.end_ms,
                    average_pwm_permille: peak.average_pwm_permille,
                }),
            raw_speed_mm_per_s: report.peaks.raw_speed_peak.map(Into::into),
            raw_speed_evidence: report.peaks.raw_speed_peak_evidence.into(),
            corroborated_speed_mm_per_s: report.peaks.corroborated_speed_peak.map(Into::into),
            energy: (report.energy.qualified_interval_count > 0).then_some(
                MobileRideEnergyTotalsDto {
                    used_uwh: report.energy.used_uwh,
                    regenerated_uwh: report.energy.regenerated_uwh,
                    recharged_uwh: report.energy.recharged_uwh,
                    net_change_uwh: report.energy.net_change_uwh,
                },
            ),
            qualified_intervals: report.energy.qualified_interval_count,
            unknown_samples: report.energy.unknown_sample_count,
            excluded_intervals: gaps,
            recharge_stops: report
                .energy
                .charge_sessions
                .into_iter()
                .map(|stop| MobileRideRechargeDto {
                    start_ms: stop.start_elapsed_ms,
                    end_ms: stop.end_elapsed_ms,
                    recharged_uwh: stop.recharged_uwh,
                })
                .collect(),
        }
    }
}

/// Quality classification for ride energy measurement coverage.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum MobileRideMeasurementQualityDto {
    /// All observed intervals qualified and energy totals are available.
    Clean { qualified_intervals: u64 },
    /// Energy totals are available from qualified intervals alongside excluded gaps.
    Mixed {
        qualified_intervals: u64,
        excluded_intervals: u64,
    },
    /// No qualified intervals produced energy totals, though excluded gaps or unknown samples exist.
    NoQualified { excluded_intervals: u64 },
    /// No energy measurements, excluded intervals, or unknown samples were observed.
    Unavailable,
}

/// Total number of energy intervals excluded across all gap reasons.
#[must_use]
#[uniffi::export]
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI exports owned boundary records"
)]
pub fn mobile_ride_measurements_excluded_count(gaps: MobileRideEnergyGapsDto) -> u64 {
    gaps.invalid_time
        .saturating_add(gaps.gap_too_large)
        .saturating_add(gaps.missing_or_untrusted)
        .saturating_add(gaps.ambiguous_flow)
        .saturating_add(gaps.pack_changed_or_unknown)
        .saturating_add(gaps.anomalous_value)
}

/// Classifies ride energy measurement coverage into clean, mixed, none-qualified, or unavailable.
#[must_use]
#[uniffi::export]
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI exports owned boundary records"
)]
pub fn mobile_classify_ride_measurement_quality(
    report: MobileRideMeasurementsDto,
) -> MobileRideMeasurementQualityDto {
    let excluded_intervals = mobile_ride_measurements_excluded_count(report.excluded_intervals);
    if report.energy.is_some() {
        if excluded_intervals > 0 {
            MobileRideMeasurementQualityDto::Mixed {
                qualified_intervals: report.qualified_intervals,
                excluded_intervals,
            }
        } else {
            MobileRideMeasurementQualityDto::Clean {
                qualified_intervals: report.qualified_intervals,
            }
        }
    } else if excluded_intervals > 0 || report.unknown_samples > 0 {
        MobileRideMeasurementQualityDto::NoQualified { excluded_intervals }
    } else {
        MobileRideMeasurementQualityDto::Unavailable
    }
}

/// Returns `true` when raw speed peak evidence indicates a potential wheel-speed spike or lacks GPS
/// corroboration.
#[must_use]
#[uniffi::export]
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI exports owned enum values"
)]
pub fn mobile_speed_evidence_is_spike_warning(evidence: MobileRideSpeedEvidenceDto) -> bool {
    match evidence {
        MobileRideSpeedEvidenceDto::WheelSpin
        | MobileRideSpeedEvidenceDto::GpsDisagreement
        | MobileRideSpeedEvidenceDto::GpsMissing => true,
        MobileRideSpeedEvidenceDto::NoSpeed | MobileRideSpeedEvidenceDto::GpsCorroborated => false,
    }
}

/// Analyze the original ordered observations, before route or display downsampling.
#[must_use]
#[uniffi::export]
pub fn mobile_analyze_ride_measurements(
    samples: Vec<MobileRideMeasurementDto>,
) -> MobileRideMeasurementsDto {
    let observations: Vec<RideMeasurementSample> = samples
        .into_iter()
        .map(|sample| RideMeasurementSample {
            elapsed_ms: sample.elapsed_ms,
            segment_id: sample.segment_id,
            pack_id: sample.pack_id,
            voltage: sample.voltage.map(core_measured_voltage),
            battery_current: sample.battery_current.map(core_measured_battery_current),
            operating_state: core_ride_operating_state(sample.operating_state),
            charger_connected: sample.charger_connected,
            phase_current_ma: sample.phase_current_ma,
            pwm_permille: sample.pwm_permille,
            wheel_speed_mm_per_s: sample.wheel_speed_mm_per_s,
            gps_speed_mm_per_s: sample.gps_speed_mm_per_s,
        })
        .collect();
    analyze_ride_measurements(&observations).into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        BatteryCurrent, MobileValueQualityDto, MobileValueSourceDto, MobileVerificationStatusDto,
        Voltage,
    };

    fn observation(elapsed_ms: u64) -> MobileRideMeasurementDto {
        let source = MobileValueSourceDto::Reported;
        let quality = MobileValueQualityDto::Known;
        let verification = MobileVerificationStatusDto::HardwareVerified;
        MobileRideMeasurementDto {
            elapsed_ms,
            segment_id: 1,
            pack_id: Some(1),
            voltage: Some(VoltageReading {
                value: Voltage { value: 50_000 },
                source,
                quality,
                verification,
            }),
            battery_current: Some(BatteryCurrentReading {
                value: BatteryCurrent::CurrentOut { milliamps: 2_000 },
                source,
                quality,
                verification,
            }),
            operating_state: RideOperatingState::Riding,
            charger_connected: Some(false),
            phase_current_ma: Some(-3_000),
            pwm_permille: Some(550),
            wheel_speed_mm_per_s: Some(4_000),
            gps_speed_mm_per_s: Some(4_100),
        }
    }

    #[test]
    fn one_second_at_one_hundred_watts_has_independent_speed_and_energy_evidence() {
        let mut samples: Vec<_> = (0..=4).map(|i| observation(i * 250)).collect();
        samples[3].wheel_speed_mm_per_s = Some(18_000);
        samples[3].gps_speed_mm_per_s = Some(0);
        let result = mobile_analyze_ride_measurements(samples);
        let totals = result.energy.unwrap();
        assert_eq!(totals.used_uwh, 27_777);
        assert_eq!(totals.net_change_uwh, -27_777);
        assert_eq!(result.qualified_intervals, 4);
        assert_eq!(
            result.raw_speed_evidence,
            MobileRideSpeedEvidenceDto::WheelSpin
        );
        assert_eq!(result.raw_speed_mm_per_s.unwrap().at_ms, 750);
        assert_eq!(result.corroborated_speed_mm_per_s.unwrap().value, 4_000);
        assert_eq!(result.phase_current_peak_ma.unwrap().value, 3_000);
        assert_eq!(result.sustained_duty.unwrap().average_pwm_permille, 550);
    }

    #[test]
    fn unknown_current_withholds_energy_without_losing_pwm_or_substituting_zero() {
        let mut unknown = observation(100);
        unknown.battery_current = None;
        let result = mobile_analyze_ride_measurements(vec![observation(0), unknown]);
        assert!(result.energy.is_none());
        assert_eq!(result.excluded_intervals.missing_or_untrusted, 1);
        assert_eq!(result.instantaneous_pwm_permille.unwrap().value, 550);
        assert!(result.sustained_duty.is_none());
    }

    #[test]
    fn excluded_count_quality_classification_and_spike_warning_cover_all_states() {
        let gaps = MobileRideEnergyGapsDto {
            invalid_time: 1,
            gap_too_large: 2,
            missing_or_untrusted: 3,
            ambiguous_flow: 4,
            pack_changed_or_unknown: 5,
            anomalous_value: 6,
        };
        assert_eq!(mobile_ride_measurements_excluded_count(gaps.clone()), 21);
        assert_eq!(
            mobile_ride_measurements_excluded_count(MobileRideEnergyGapsDto {
                invalid_time: u64::MAX,
                gap_too_large: 1,
                ..MobileRideEnergyGapsDto::default()
            }),
            u64::MAX
        );

        let unavailable = MobileRideMeasurementsDto::default();
        assert_eq!(
            mobile_classify_ride_measurement_quality(unavailable),
            MobileRideMeasurementQualityDto::Unavailable
        );

        let clean = MobileRideMeasurementsDto {
            energy: Some(MobileRideEnergyTotalsDto {
                used_uwh: 100,
                regenerated_uwh: 0,
                recharged_uwh: 0,
                net_change_uwh: -100,
            }),
            qualified_intervals: 8,
            ..MobileRideMeasurementsDto::default()
        };
        assert_eq!(
            mobile_classify_ride_measurement_quality(clean.clone()),
            MobileRideMeasurementQualityDto::Clean {
                qualified_intervals: 8
            }
        );

        let mixed = MobileRideMeasurementsDto {
            excluded_intervals: gaps.clone(),
            ..clean
        };
        assert_eq!(
            mobile_classify_ride_measurement_quality(mixed),
            MobileRideMeasurementQualityDto::Mixed {
                qualified_intervals: 8,
                excluded_intervals: 21
            }
        );

        let no_qualified_unknown = MobileRideMeasurementsDto {
            unknown_samples: 2,
            ..MobileRideMeasurementsDto::default()
        };
        assert_eq!(
            mobile_classify_ride_measurement_quality(no_qualified_unknown),
            MobileRideMeasurementQualityDto::NoQualified {
                excluded_intervals: 0
            }
        );

        let no_qualified_gaps = MobileRideMeasurementsDto {
            excluded_intervals: gaps,
            ..MobileRideMeasurementsDto::default()
        };
        assert_eq!(
            mobile_classify_ride_measurement_quality(no_qualified_gaps),
            MobileRideMeasurementQualityDto::NoQualified {
                excluded_intervals: 21
            }
        );

        assert!(mobile_speed_evidence_is_spike_warning(
            MobileRideSpeedEvidenceDto::WheelSpin
        ));
        assert!(mobile_speed_evidence_is_spike_warning(
            MobileRideSpeedEvidenceDto::GpsDisagreement
        ));
        assert!(mobile_speed_evidence_is_spike_warning(
            MobileRideSpeedEvidenceDto::GpsMissing
        ));
        assert!(!mobile_speed_evidence_is_spike_warning(
            MobileRideSpeedEvidenceDto::NoSpeed
        ));
        assert!(!mobile_speed_evidence_is_spike_warning(
            MobileRideSpeedEvidenceDto::GpsCorroborated
        ));
    }

    fn incoming_observation(
        elapsed_ms: u64,
        milliamps: u32,
        charging: bool,
    ) -> MobileRideMeasurementDto {
        let mut sample = observation(elapsed_ms);
        sample.battery_current = Some(BatteryCurrentReading {
            value: BatteryCurrent::CurrentIn { milliamps },
            source: MobileValueSourceDto::Reported,
            quality: MobileValueQualityDto::Known,
            verification: MobileVerificationStatusDto::HardwareVerified,
        });
        sample.operating_state = if charging {
            RideOperatingState::Charging
        } else {
            RideOperatingState::Riding
        };
        sample.charger_connected = Some(charging);
        sample
    }

    #[test]
    fn regen_and_plugged_recharge_keep_separate_energy_totals_and_charge_stops() {
        let result = mobile_analyze_ride_measurements(vec![
            incoming_observation(0, 2_000, false),
            incoming_observation(1_000, 2_000, false),
            incoming_observation(2_000, 2_000, false),
            incoming_observation(3_000, 4_000, true),
            incoming_observation(4_000, 4_000, true),
        ]);
        let totals = result.energy.clone().unwrap();
        // 50 V * 2 A for 2 s, then 50 V * 4 A for 1 s, in micro-watt-hours.
        assert_eq!(totals.used_uwh, 0);
        assert_eq!(totals.regenerated_uwh, 55_555);
        assert_eq!(totals.recharged_uwh, 55_555);
        assert_eq!(totals.net_change_uwh, 111_110);
        assert_eq!(result.qualified_intervals, 3);
        // The riding-to-charging interval changes flow direction and is withheld.
        assert_eq!(result.excluded_intervals.ambiguous_flow, 1);
        assert_eq!(result.recharge_stops.len(), 1);
        assert_eq!(result.recharge_stops[0].start_ms, 3_000);
        assert_eq!(result.recharge_stops[0].end_ms, 4_000);
        assert_eq!(result.recharge_stops[0].recharged_uwh, Some(55_555));
        assert_eq!(
            mobile_classify_ride_measurement_quality(result),
            MobileRideMeasurementQualityDto::Mixed {
                qualified_intervals: 3,
                excluded_intervals: 1,
            }
        );
    }

    #[test]
    fn invalid_time_pack_change_and_missing_current_land_in_distinct_gap_buckets() {
        let mut swapped = observation(2_000);
        swapped.pack_id = Some(2);
        let mut missing = observation(3_000);
        missing.pack_id = Some(2);
        missing.battery_current = None;
        let result = mobile_analyze_ride_measurements(vec![
            observation(0),
            observation(1_000),
            // Duplicate then reversed timestamps are both invalid intervals.
            observation(1_000),
            observation(500),
            swapped,
            missing,
        ]);
        let totals = result.energy.clone().unwrap();
        assert_eq!(totals.used_uwh, 27_777);
        assert_eq!(result.qualified_intervals, 1);
        assert_eq!(result.excluded_intervals.invalid_time, 2);
        assert_eq!(result.excluded_intervals.pack_changed_or_unknown, 1);
        assert_eq!(result.excluded_intervals.missing_or_untrusted, 1);
        assert_eq!(
            mobile_ride_measurements_excluded_count(result.excluded_intervals.clone()),
            4
        );
        assert_eq!(
            mobile_classify_ride_measurement_quality(result),
            MobileRideMeasurementQualityDto::Mixed {
                qualified_intervals: 1,
                excluded_intervals: 4,
            }
        );
    }
}
