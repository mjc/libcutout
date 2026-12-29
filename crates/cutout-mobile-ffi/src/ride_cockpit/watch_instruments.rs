//! Project Watch instruments before crossing the paired link.
use crate::{
    MobileChargeModeDto, MobileHorizonConnectionConditionDto, MobileHorizonFootpadRidgeDto,
    MobileHorizonOperatingLabelDto as Label, MobileHorizonOperatingProjectionDto,
    MobileHorizonPowerFlowInputDto, MobileHorizonRideModeDto, MobileHorizonWristFrameDto,
    MobileHorizonWristInputDto, MobileHorizonWristMarginPolicyDto,
    MobileHorizonWristMarginProjectionDto, MobileRideDisplayKindDto, MobileRideQuantityDisplayDto,
    MobileRideWristWarningDto, MobileRiderPowerSourceDto as Source, MobileVehicleKindDto,
    MobileVescRideStopReasonDto, MobileVescRideWarningDto, RideOperatingState,
    mobile_horizon_ride_mode, mobile_project_horizon_operating_state,
    mobile_resolve_horizon_wrist_frame, mobile_resolve_horizon_wrist_margin,
    mobile_ride_display_speed, mobile_ride_operating_input, mobile_ride_wrist_warning,
    ride_horizon_power_flow_display, ride_permille_percent_label, ride_speed_display_for_units,
};

#[derive(Debug, Clone, uniffi::Record)]
pub struct MobileWatchRideDto {
    pub recording: bool,
    pub duration: String,
    pub distance: MobileRideQuantityDisplayDto,
    pub average: Option<MobileRideQuantityDisplayDto>,
}

/// Only live recording statistics are authoritative. A route summary may be
/// from an earlier projection and cannot be used to reconstruct a live ride.
#[uniffi::export]
#[must_use]
pub fn mobile_watch_ride(
    state: crate::MobileRideLifecycleStateDto,
    statistics: Option<crate::MobileRideMapLiveActivityStatisticsDto>,
    average_mm_per_s: Option<u64>,
    use_metric_units: bool,
) -> Option<MobileWatchRideDto> {
    let statistics = statistics.filter(|_| super::mobile_ride_is_open(state))?;
    let display_value = |value: u64| i64::try_from(value).unwrap_or(i64::MAX);
    Some(MobileWatchRideDto {
        recording: state == crate::MobileRideLifecycleStateDto::Active,
        duration: crate::ride_duration_text(statistics.duration_milliseconds),
        distance: crate::ride_distance_display_for_units(
            display_value(statistics.distance_millimetres),
            use_metric_units,
        ),
        average: average_mm_per_s
            .map(|speed| ride_speed_display_for_units(display_value(speed), use_metric_units)),
    })
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct MobileWatchInstrumentInputDto {
    pub timing: MobileHorizonWristInputDto,
    pub flow: MobileHorizonPowerFlowInputDto,
    pub vehicle_kind: MobileVehicleKindDto,
    pub display_kind: MobileRideDisplayKindDto,
    pub operating: Option<MobileHorizonOperatingProjectionDto>,
    pub charge_mode: Option<MobileChargeModeDto>,
    pub ridge: MobileHorizonFootpadRidgeDto,
    pub warning: MobileVescRideWarningDto,
    pub stop: MobileVescRideStopReasonDto,
    pub board: bool,
    pub use_metric_units: bool,
    pub headroom_permille: Option<u16>,
    pub alarm_threshold_permille: Option<u16>,
    pub alarm_limit_percent: Option<u8>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct MobileWatchReadingDto {
    pub value: f64,
    pub text: String,
}

impl From<MobileRideQuantityDisplayDto> for MobileWatchReadingDto {
    #[allow(
        clippy::cast_precision_loss,
        reason = "Speed and percentage readings fit exactly in f64"
    )]
    fn from(display: MobileRideQuantityDisplayDto) -> Self {
        Self {
            value: display.scaled as f64 / 10_f64.powi(i32::from(display.fraction_digits)),
            text: display.text,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct MobileWatchInstrumentsDto {
    pub frame: MobileHorizonWristFrameDto,
    pub operating_state: RideOperatingState,
    pub charging: bool,
    pub balancing: bool,
    pub trail_flowing: bool,
    pub speed: Option<MobileWatchReadingDto>,
    pub power: Option<MobileWatchReadingDto>,
    pub headroom: Option<MobileWatchReadingDto>,
    pub margin: MobileHorizonWristMarginProjectionDto,
    pub warning: Option<MobileRideWristWarningDto>,
    pub footpad: Option<MobileHorizonFootpadRidgeDto>,
}

fn watch_state(label: Label) -> RideOperatingState {
    match label {
        Label::Parked => RideOperatingState::Parked,
        Label::Charging | Label::BatteryFull | Label::ChargingStopped => {
            RideOperatingState::Charging
        }
        Label::Balancing | Label::Riding | Label::Coasting | Label::Regen => {
            RideOperatingState::Riding
        }
        Label::Ready
        | Label::Stopped
        | Label::IdleDraw
        | Label::Reconnecting
        | Label::SignalRestored => RideOperatingState::Standing,
        Label::Connecting | Label::WaitingForData | Label::DataStale | Label::SignalLost => {
            RideOperatingState::Unknown
        }
    }
}

fn watch_power(
    source: Option<Source>,
    mw: Option<i64>,
    frame: &MobileHorizonWristFrameDto,
) -> Option<MobileWatchReadingDto> {
    let fresh = match source? {
        Source::CalculatedPackCurrent => frame.voltage_fresh && frame.current_fresh,
        Source::Reported | Source::Calculated | Source::Estimated => frame.power_fresh,
    };
    let mw = mw.filter(|_| fresh)?;
    let display = ride_horizon_power_flow_display(mw);
    #[allow(clippy::cast_precision_loss, reason = "Watch watts are display-only")]
    let value = mw as f64 / 1000.0;
    Some(MobileWatchReadingDto {
        value,
        text: format!("{} {}", display.text, display.unit_symbol),
    })
}

/// The phone sends one set of readings with one expiry, including the dependencies
/// of calculated pack power. Unrelated reported power cannot shorten that deadline.
#[uniffi::export]
#[must_use]
pub fn mobile_watch_instruments(
    mut input: MobileWatchInstrumentInputDto,
) -> Option<MobileWatchInstrumentsDto> {
    let flow = input.flow;
    input.timing.power_at_ms = match flow.power_source {
        None | Some(Source::CalculatedPackCurrent) => None,
        Some(Source::Calculated | Source::Reported | Source::Estimated) => {
            flow.power_observed_at_ms
        }
    };
    let frame = mobile_resolve_horizon_wrist_frame(input.timing);
    if !frame.sample_fresh || !frame.connected {
        return None;
    }
    let operating = input.operating.unwrap_or_else(|| {
        mobile_project_horizon_operating_state(mobile_ride_operating_input(
            MobileHorizonConnectionConditionDto::Live,
            input.vehicle_kind,
            input.display_kind,
            Some(flow),
            input.charge_mode,
            frame.battery.map(|sample| sample.percent),
            input.ridge,
        ))
    });
    let headroom = input.headroom_permille.filter(|_| {
        frame.pwm_permille.is_some()
            && mobile_horizon_ride_mode(input.vehicle_kind) == MobileHorizonRideModeDto::Balance
    });
    let policy = input.alarm_threshold_permille.map_or(
        MobileHorizonWristMarginPolicyDto::LegacyDutyLimit {
            alarm_limit_percent: input.alarm_limit_percent,
        },
        |alarm_threshold_permille| MobileHorizonWristMarginPolicyDto::EvaluatedAlarm {
            alarm_threshold_permille,
        },
    );
    let margin = mobile_resolve_horizon_wrist_margin(headroom, false, policy);
    let charging = operating.uses_charge_hero;
    let warning = if charging {
        None
    } else {
        mobile_ride_wrist_warning(
            input.vehicle_kind,
            input.warning,
            input.stop,
            flow.operating_state,
            frame.speed_mm_per_s,
            margin.severity,
            input.board,
        )
    };
    let speed = frame.speed_mm_per_s.map(|raw| {
        ride_speed_display_for_units(
            i64::from(mobile_ride_display_speed(raw, input.display_kind)),
            input.use_metric_units,
        )
        .into()
    });
    Some(MobileWatchInstrumentsDto {
        frame,
        charging,
        speed,
        warning,
        margin,
        power: watch_power(flow.power_source, flow.power_milliwatts, &frame),
        headroom: headroom.map(|value| ride_permille_percent_label(i64::from(value)).into()),
        operating_state: watch_state(operating.label),
        balancing: !charging && operating.label == Label::Balancing,
        trail_flowing: if charging {
            operating.charge_spark_active
        } else {
            operating.is_moving && operating.label != Label::Parked
        },
        footpad: (!charging && cutout_core::ride_supports_footpad(input.vehicle_kind.into()))
            .then_some(input.ridge),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calculated_pack_power_expires_with_either_dependency_and_preserves_zero() {
        let mut frame = mobile_resolve_horizon_wrist_frame(MobileHorizonWristInputDto {
            connection: None,
            display_is_live: true,
            sample_at_ms: Some(5000),
            speed_at_ms: Some(5000),
            speed_mm_per_s: Some(0),
            pwm_permille: None,
            pwm_at_ms: None,
            trip_distance_mm: None,
            reported: None,
            estimated: None,
            voltage_at_ms: Some(4800),
            current_at_ms: Some(4900),
            power_at_ms: Some(100),
            motor_temperature_at_ms: None,
            controller_temperature_at_ms: None,
            footpad_contact_at_ms: None,
            footpad_adc1_at_ms: None,
            footpad_adc2_at_ms: None,
            now_ms: 5000,
            now_epoch_ms: 80_000,
        });
        let pack = Some(Source::CalculatedPackCurrent);
        assert_eq!(watch_power(pack, Some(0), &frame).unwrap().text, "0 W");
        assert_eq!(
            watch_power(pack, Some(600_000), &frame).unwrap().text,
            "600 W"
        );
        assert!(watch_power(Some(Source::Reported), Some(600_000), &frame).is_none());
        frame.voltage_fresh = false;
        assert!(watch_power(pack, Some(0), &frame).is_none());
        frame.voltage_fresh = true;
        frame.current_fresh = false;
        assert!(watch_power(pack, Some(0), &frame).is_none());
    }

    #[test]
    fn wrist_ride_uses_only_open_recording_statistics() {
        use crate::MobileRideLifecycleStateDto::{Active, Paused, Stopped};
        let stats = Some(crate::MobileRideMapLiveActivityStatisticsDto {
            duration_milliseconds: 60_000,
            distance_millimetres: 1_000_000,
        });
        assert!(super::mobile_watch_ride(Active, None, None, true).is_none());
        assert!(super::mobile_watch_ride(Stopped, stats, None, true).is_none());
        let paused = super::mobile_watch_ride(Paused, stats, Some(10_000), true).unwrap();
        assert!(!paused.recording);
        assert_eq!(paused.duration, crate::ride_duration_text(60_000));
        assert_eq!(paused.distance.text, "1.0");
        assert_eq!(paused.average.unwrap().text, "36.0");
        let active = super::mobile_watch_ride(Active, stats, None, false).unwrap();
        assert!(active.recording);
        assert_eq!(active.distance.text, "0.6");
        assert!(active.average.is_none());
    }
}
