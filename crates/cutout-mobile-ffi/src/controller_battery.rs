//! Native adapters for the shared controller-only battery presentation.

use crate::{BatteryCurrent, BatteryLevel, Voltage, VoltageDelta};

/// Observed values from one live controller or retained battery snapshot.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, uniffi::Record)]
pub struct MobileControllerBatteryReadingsDto {
    /// Battery percentage reported by the device.
    pub reported_level: Option<BatteryLevel>,
    /// Battery percentage produced by an estimator.
    pub estimated_level: Option<BatteryLevel>,
    /// Pack voltage.
    pub voltage: Option<Voltage>,
    /// Battery current with normalized physical direction.
    pub current: Option<BatteryCurrent>,
    /// Produced voltage sag; a present zero remains a valid observation.
    pub voltage_sag: Option<VoltageDelta>,
}

impl From<MobileControllerBatteryReadingsDto> for cutout_core::ControllerBatteryReadings {
    fn from(value: MobileControllerBatteryReadingsDto) -> Self {
        Self {
            reported_level: value
                .reported_level
                .map(|level| cutout_core::BatteryLevel::from_percent(level.value)),
            estimated_level: value
                .estimated_level
                .map(|level| cutout_core::BatteryLevel::from_percent(level.value)),
            voltage: value
                .voltage
                .map(|voltage| cutout_core::Voltage::from_millivolts(voltage.value)),
            current: value.current.map(Into::into),
            voltage_sag: value
                .voltage_sag
                .map(|sag| cutout_core::VoltageDelta::from_millivolts(sag.value)),
        }
    }
}

/// A live context remains distinct from a snapshot even when live readings are absent.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileControllerBatteryInputDto {
    /// No live ride context is available.
    Snapshot {
        readings: MobileControllerBatteryReadingsDto,
    },
    /// Live evidence determines confidence; retained readings may fill displayed values.
    Live {
        /// Current telemetry, including explicit absence.
        telemetry: MobileControllerBatteryReadingsDto,
        /// Retained battery readings used only as the shared projection permits.
        snapshot: MobileControllerBatteryReadingsDto,
    },
}

/// Basis of the controller-only battery estimate.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileControllerBatteryEstimateDetailDto {
    /// Live voltage and sag, or snapshot voltage and current, are available.
    RecentSag,
    /// Voltage is available without sag evidence.
    VoltageCurve,
    /// No estimate basis is available.
    Unavailable,
}

/// Confidence in a controller-only estimate, never proof of individual cell health.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileControllerBatteryConfidenceDto {
    /// The controller evidence includes recent load/sag information.
    Medium,
    /// Only limited controller evidence is available.
    Low,
    /// No usable controller estimate evidence is available.
    Unknown,
}

/// Rust-selected readings and evidence classification for both native Pack screens.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileControllerBatteryProjectionDto {
    /// Selected controller percentage, falling back to retained battery energy.
    pub level: Option<BatteryLevel>,
    /// Selected pack voltage.
    pub voltage: Option<Voltage>,
    /// Selected current, preserving zero and unknown direction.
    pub current: Option<BatteryCurrent>,
    /// Live sag evidence only.
    pub voltage_sag: Option<VoltageDelta>,
    /// Evidence basis to localize.
    pub detail: MobileControllerBatteryEstimateDetailDto,
    /// Evidence confidence to localize.
    pub confidence: MobileControllerBatteryConfidenceDto,
}

/// Projects controller-only battery readings without native fallback/confidence policy.
#[uniffi::export]
#[must_use]
pub fn mobile_controller_battery_projection(
    input: MobileControllerBatteryInputDto,
) -> MobileControllerBatteryProjectionDto {
    let input = match input {
        MobileControllerBatteryInputDto::Snapshot { readings } => {
            cutout_core::ControllerBatteryInput::Snapshot(readings.into())
        }
        MobileControllerBatteryInputDto::Live {
            telemetry,
            snapshot,
        } => cutout_core::ControllerBatteryInput::Live {
            telemetry: telemetry.into(),
            snapshot: snapshot.into(),
        },
    };
    let projection = cutout_core::ControllerBatteryProjection::from_input(input);
    MobileControllerBatteryProjectionDto {
        level: projection.level.map(|value| BatteryLevel {
            value: value.as_percent(),
        }),
        voltage: projection.voltage.map(|value| Voltage {
            value: value.as_millivolts(),
        }),
        current: projection.current.map(Into::into),
        voltage_sag: projection.voltage_sag.map(|value| VoltageDelta {
            value: value.as_millivolts(),
        }),
        detail: match projection.detail {
            cutout_core::ControllerBatteryEstimateDetail::RecentSag => {
                MobileControllerBatteryEstimateDetailDto::RecentSag
            }
            cutout_core::ControllerBatteryEstimateDetail::VoltageCurve => {
                MobileControllerBatteryEstimateDetailDto::VoltageCurve
            }
            cutout_core::ControllerBatteryEstimateDetail::Unavailable => {
                MobileControllerBatteryEstimateDetailDto::Unavailable
            }
        },
        confidence: match projection.confidence {
            cutout_core::ControllerBatteryConfidence::Medium => {
                MobileControllerBatteryConfidenceDto::Medium
            }
            cutout_core::ControllerBatteryConfidence::Low => {
                MobileControllerBatteryConfidenceDto::Low
            }
            cutout_core::ControllerBatteryConfidence::Unknown => {
                MobileControllerBatteryConfidenceDto::Unknown
            }
        },
    }
}

/// Pack and Settings use the same reading and the next monotonic redraw time.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobilePackBatteryDisplayDto {
    /// Valid percentage, including an empty pack.
    pub percent: u8,
    /// Show the estimate indicator.
    pub is_estimated: bool,
    /// First instant the selected controller sample is no longer eligible.
    pub refresh_at_ms: Option<u64>,
}

/// BMS readings follow the pack snapshot lifetime. Otherwise use Ride's source clocks.
#[must_use]
#[uniffi::export]
pub fn mobile_resolve_pack_battery(
    bms_percent: Option<u8>,
    bms_estimated: bool,
    reported: Option<crate::MobileHorizonBatteryReadingDto>,
    estimated: Option<crate::MobileHorizonBatteryReadingDto>,
    now_ms: u64,
) -> Option<MobilePackBatteryDisplayDto> {
    if let Some(percent) = bms_percent.filter(|&percent| percent <= 100) {
        return Some(MobilePackBatteryDisplayDto {
            percent,
            is_estimated: bms_estimated,
            refresh_at_ms: None,
        });
    }
    let selected = crate::mobile_resolve_horizon_battery(reported, estimated, now_ms)?;
    // Ride accepts the inclusive boundary. Schedule the first millisecond beyond it.
    let refresh_at_ms = selected
        .observed_at_ms
        .checked_add(cutout_core::RIDE_SESSION_STALE_AFTER.as_milliseconds())
        .and_then(|end| end.checked_add(1));
    Some(MobilePackBatteryDisplayDto {
        percent: selected.percent,
        is_estimated: selected.is_estimated,
        refresh_at_ms,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_battery_prefers_bms_and_rechecks_each_controller_source_at_its_own_expiry() {
        let reading = |percent, observed_at_ms| {
            Some(crate::MobileHorizonBatteryReadingDto {
                percent,
                observed_at_ms: Some(observed_at_ms),
            })
        };
        let resolve = |bms, now| {
            mobile_resolve_pack_battery(bms, false, reading(0, 1_000), reading(54, 2_000), now)
        };
        let bms = resolve(Some(62), 3_000).unwrap();
        assert_eq!((bms.percent, bms.refresh_at_ms), (62, None));
        let reported = resolve(Some(101), 3_000).unwrap();
        assert_eq!(
            (
                reported.percent,
                reported.is_estimated,
                reported.refresh_at_ms
            ),
            (0, false, Some(3_001))
        );
        let estimated = resolve(None, 3_001).unwrap();
        assert_eq!(
            (
                estimated.percent,
                estimated.is_estimated,
                estimated.refresh_at_ms
            ),
            (54, true, Some(4_001))
        );
        assert_eq!(resolve(None, 4_001), None);
        assert_eq!(resolve(None, 999), None);
    }

    #[test]
    fn native_projection_preserves_zero_and_live_absence() {
        let snapshot = MobileControllerBatteryReadingsDto {
            reported_level: Some(BatteryLevel { value: 45 }),
            voltage: Some(Voltage { value: 96_000 }),
            current: Some(BatteryCurrent::Zero),
            ..Default::default()
        };
        let live = mobile_controller_battery_projection(MobileControllerBatteryInputDto::Live {
            telemetry: MobileControllerBatteryReadingsDto::default(),
            snapshot,
        });
        assert_eq!(live.level, snapshot.reported_level);
        assert_eq!(live.current, Some(BatteryCurrent::Zero));
        assert_eq!(
            live.detail,
            MobileControllerBatteryEstimateDetailDto::Unavailable
        );
        assert_eq!(
            live.confidence,
            MobileControllerBatteryConfidenceDto::Unknown
        );
        let fallback =
            mobile_controller_battery_projection(MobileControllerBatteryInputDto::Snapshot {
                readings: snapshot,
            });
        assert_eq!(
            fallback.confidence,
            MobileControllerBatteryConfidenceDto::Medium
        );
    }
}
