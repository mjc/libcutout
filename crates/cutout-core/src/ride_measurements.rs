//! Unified ride energy and peak analysis across ordered vehicle and battery observations.

use crate::ride_energy::{PluggedState, RideEnergySample, RideEnergySummary, RideEnergyTracker};
use crate::ride_peaks::{RidePeakConfig, RidePeakSample, RidePeaks, compute_ride_peaks};
use crate::{
    BatteryCurrent, Measured, PhaseCurrent, RIDE_DETAIL_GAP_THRESHOLD_MS, RideOperatingState,
    Voltage,
};

/// Synchronized ride telemetry observation retaining original source provenance.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RideMeasurementSample {
    /// Elapsed ride timestamp in milliseconds.
    pub elapsed_ms: u64,
    /// Ride segment identity. A new segment isolates continuous peak windows.
    pub segment_id: u32,
    /// Ride-local pack identity key, bumped on vehicle switches or pack changes.
    pub pack_id: Option<u32>,
    /// Pack voltage at the observation timestamp.
    pub voltage: Option<Measured<Voltage>>,
    /// Directed battery current with explicit provenance.
    pub battery_current: Option<Measured<BatteryCurrent>>,
    /// Resolved vehicle operating context.
    pub operating_state: RideOperatingState,
    /// Explicit charger connection evidence when known.
    pub charger_connected: Option<bool>,
    /// Signed motor phase current in milliamps.
    pub phase_current_ma: Option<i32>,
    /// Instantaneous PWM duty in permille (`0..=1_000`).
    pub pwm_permille: Option<u16>,
    /// Wheel speed in millimetres per second.
    pub wheel_speed_mm_per_s: Option<i32>,
    /// GPS speed in millimetres per second when contemporaneously available.
    pub gps_speed_mm_per_s: Option<i32>,
}

/// Complete energy and peak report computed over original ordered ride measurements.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RideMeasurementsReport {
    /// Number of stored synchronized measurements inspected before timeline thinning.
    pub sample_count: u64,
    /// Peak phase current, instantaneous/sustained duty, raw speed, and GPS-corroborated speed.
    pub peaks: RidePeaks,
    /// Qualified propulsion, regen, and external recharge totals plus exclusion counts.
    pub energy: RideEnergySummary,
}

/// Computes pre-thinning peak and energy analytics across ordered observations.
#[must_use]
pub fn analyze_ride_measurements(samples: &[RideMeasurementSample]) -> RideMeasurementsReport {
    let mut tracker = RideEnergyTracker::new(RIDE_DETAIL_GAP_THRESHOLD_MS);
    let mut peak_samples = Vec::with_capacity(samples.len());
    for sample in samples {
        tracker.observe(RideEnergySample {
            elapsed_ms: sample.elapsed_ms,
            pack_id: sample.pack_id,
            voltage: sample.voltage,
            current: sample.battery_current,
            operating_state: sample.operating_state,
            plugged: match sample.charger_connected {
                Some(true) => PluggedState::Connected,
                Some(false) => PluggedState::Disconnected,
                None => PluggedState::Unknown,
            },
        });
        peak_samples.push(RidePeakSample {
            elapsed_ms: sample.elapsed_ms,
            segment_id: sample.segment_id,
            phase_current: sample.phase_current_ma.map(PhaseCurrent::from_milliamps),
            pwm_permille: sample.pwm_permille,
            wheel_speed_mm_per_s: sample.wheel_speed_mm_per_s,
            gps_speed_mm_per_s: sample.gps_speed_mm_per_s,
        });
    }
    RideMeasurementsReport {
        sample_count: u64::try_from(samples.len()).unwrap_or(u64::MAX),
        peaks: compute_ride_peaks(&peak_samples, RidePeakConfig::default()),
        energy: tracker.summary(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ride_energy::UnknownIntervalReason;
    use crate::ride_peaks::SpeedPeakEvidence;

    fn sample(elapsed_ms: u64) -> RideMeasurementSample {
        RideMeasurementSample {
            elapsed_ms,
            segment_id: 0,
            pack_id: Some(1),
            voltage: Some(Measured::reported(Voltage::from_millivolts(50_000))),
            battery_current: Some(Measured::reported(BatteryCurrent::current_out(2_000))),
            operating_state: RideOperatingState::Riding,
            charger_connected: Some(false),
            phase_current_ma: Some(-3_000),
            pwm_permille: Some(550),
            wheel_speed_mm_per_s: Some(4_000),
            gps_speed_mm_per_s: Some(4_100),
        }
    }

    #[test]
    fn analyzes_charge_stops_regen_missing_current_and_pack_changes() {
        let mut samples = Vec::new();
        // 1s draw at 100W (50V * 2A = 100W -> 27,777 uWh)
        for index in 0..=4_u64 {
            samples.push(sample(index * 250));
        }
        // Gap > 5s plus first charge stop (unqualified missing current at start of charge, then 1s charge)
        samples.push(RideMeasurementSample {
            elapsed_ms: 8_000,
            segment_id: 1,
            pack_id: Some(1),
            voltage: Some(Measured::reported(Voltage::from_millivolts(50_000))),
            battery_current: Some(Measured::reported(BatteryCurrent::current_in(4_000))),
            operating_state: RideOperatingState::Charging,
            charger_connected: Some(true),
            phase_current_ma: Some(0),
            pwm_permille: Some(0),
            wheel_speed_mm_per_s: Some(0),
            gps_speed_mm_per_s: Some(0),
        });
        samples.push(RideMeasurementSample {
            elapsed_ms: 9_000,
            segment_id: 1,
            pack_id: Some(1),
            voltage: Some(Measured::reported(Voltage::from_millivolts(50_000))),
            battery_current: Some(Measured::reported(BatteryCurrent::current_in(4_000))),
            operating_state: RideOperatingState::Charging,
            charger_connected: Some(true),
            phase_current_ma: Some(0),
            pwm_permille: Some(0),
            wheel_speed_mm_per_s: Some(0),
            gps_speed_mm_per_s: Some(0),
        });
        // Missing current sample leaves charge session or energy excluded cleanly without turning into zero
        samples.push(RideMeasurementSample {
            elapsed_ms: 9_500,
            segment_id: 1,
            pack_id: Some(1),
            voltage: Some(Measured::reported(Voltage::from_millivolts(50_000))),
            battery_current: None,
            operating_state: RideOperatingState::Riding,
            charger_connected: Some(false),
            phase_current_ma: Some(-8_000),
            pwm_permille: Some(720),
            wheel_speed_mm_per_s: Some(16_000),
            gps_speed_mm_per_s: Some(0),
        });
        // Pack swap resets continuity even at valid electrical readings
        samples.push(RideMeasurementSample {
            elapsed_ms: 10_000,
            segment_id: 1,
            pack_id: Some(2),
            voltage: Some(Measured::reported(Voltage::from_millivolts(50_000))),
            battery_current: Some(Measured::reported(BatteryCurrent::current_in(2_000))),
            operating_state: RideOperatingState::Riding,
            charger_connected: Some(false),
            phase_current_ma: Some(-2_000),
            pwm_permille: Some(400),
            wheel_speed_mm_per_s: Some(4_500),
            gps_speed_mm_per_s: None,
        });

        let report = analyze_ride_measurements(&samples);
        assert_eq!(report.sample_count, 9);
        assert_eq!(report.energy.used_uwh, 27_777);
        assert_eq!(report.energy.recharged_uwh, 55_555);
        assert_eq!(report.energy.charge_sessions.len(), 1);
        assert!(
            report
                .energy
                .unknown_interval_counts
                .contains(&(UnknownIntervalReason::GapTooLarge, 1))
        );
        assert!(
            report
                .energy
                .unknown_interval_counts
                .contains(&(UnknownIntervalReason::PackChangedOrUnknown, 1))
        );
        assert_eq!(report.peaks.phase_current_peak.unwrap().value, 8_000);
        assert_eq!(report.peaks.instantaneous_pwm_peak.unwrap().value, 720);
        assert_eq!(
            report.peaks.raw_speed_peak_evidence,
            SpeedPeakEvidence::WheelSpin
        );
        assert_eq!(report.peaks.corroborated_speed_peak.unwrap().value, 4_000);
    }
}
