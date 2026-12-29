//! One clock sample drives the live Ride readings and the next native timer.

use super::{
    MobileRideTemperatureInputDto, MobileRideTemperatureProjectionDto,
    mobile_project_ride_temperature, mobile_ride_shows_footpad_stop,
};
use crate::{
    MobileMonotonicMillisDto, MobileTelemetrySnapshotDto, MobileValueQualityDto,
    MobileValueSourceDto, MobileVehicleKindDto, MobileVescRideStopReasonDto,
    MobileVescRideWarningDto, RideOperatingState, ride_activity_work::telemetry_sample_is_fresh,
};
use cutout_core::CONNECTED_WHEEL_MOTION_FRESHNESS_MS;
use cutout_ride_maps::TELEMETRY_FRESHNESS_MILLISECONDS;

/// Localized warning selection shared by Ride and the VESC detail screen.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileRideWarningCardDto {
    /// Key for the native translation table.
    pub title_key: String,
    /// Default description if contact details aren't available.
    pub detail_key: String,
    /// Use current footpad details when present.
    pub shows_footpad: bool,
}

/// A warning takes precedence over a retained stop. A parked dismount is diagnostic only.
#[uniffi::export]
#[must_use]
pub fn mobile_ride_warning_card(
    vehicle_kind: MobileVehicleKindDto,
    warning: MobileVescRideWarningDto,
    stop: MobileVescRideStopReasonDto,
    operating_state: RideOperatingState,
    speed_mm_per_s: Option<i32>,
) -> Option<MobileRideWarningCardDto> {
    let card = diagnostic_card(vehicle_kind, warning, stop)?;
    show_warning(warning, stop, operating_state, speed_mm_per_s).then_some(card)
}

fn show_warning(
    warning: MobileVescRideWarningDto,
    stop: MobileVescRideStopReasonDto,
    operating_state: RideOperatingState,
    speed_mm_per_s: Option<i32>,
) -> bool {
    use MobileVescRideStopReasonDto as S;
    warning != MobileVescRideWarningDto::None
        || match stop {
            S::SwitchHalf | S::SwitchFull => false,
            _ => true,
        }
        || mobile_ride_shows_footpad_stop(operating_state, speed_mm_per_s)
}

/// The phone uses localization keys and the paired Watch receives compact titles.
fn warning_labels(
    vehicle_kind: MobileVehicleKindDto,
    warning: MobileVescRideWarningDto,
    stop: MobileVescRideStopReasonDto,
) -> Option<(&'static str, &'static str, bool)> {
    use MobileVescRideStopReasonDto as S;
    use MobileVescRideWarningDto as W;
    let supports_footpad = cutout_core::ride_supports_footpad(vehicle_kind.into());
    Some(match warning {
        W::Unknown => return None,
        W::LowVoltage => ("vesc.warning.low_voltage", "Low voltage", true),
        W::HighVoltage => ("vesc.warning.high_voltage", "High voltage", true),
        W::MosfetTemperature => ("vesc.warning.mosfet_temperature", "Controller hot", true),
        W::MotorTemperature => ("vesc.warning.motor_temperature", "Motor hot", true),
        W::Current => ("vesc.warning.current", "High current", false),
        W::SpeedPushback => ("vesc.warning.duty_pushback", "Speed pushback", false),
        W::DutyPushback => ("vesc.warning.duty_pushback", "Duty pushback", false),
        W::TemperaturePushback => (
            "vesc.warning.temperature_pushback",
            "Controller warm",
            false,
        ),
        W::Wheelslip => ("vesc.warning.wheelslip", "Wheelslip", true),
        W::Sensors => ("vesc.warning.sensors", "Sensor fault", true),
        W::LowBattery => ("vesc.warning.low_battery", "Low battery", false),
        W::Error => ("vesc.warning.error", "Board error", true),
        W::BmsConnection => ("vesc.warning.error", "BMS offline", true),
        W::None => match stop {
            S::None => return None,
            S::SwitchHalf | S::SwitchFull if !supports_footpad => return None,
            S::SwitchHalf => ("vesc.stop.switch_half", "Footpad off", false),
            S::SwitchFull => ("vesc.stop.switch_full", "Footpad off", false),
            S::Pitch => ("vesc.stop.pitch", "Pitch stop", true),
            S::Roll => ("vesc.stop.roll", "Roll stop", true),
            S::Reverse => ("vesc.stop.reverse", "Reverse stop", false),
            S::QuickStop => ("vesc.stop.quick_stop", "Quick stop", false),
        },
    })
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct MobileRideWristWarningDto {
    pub title: String,
    pub critical: bool,
}

/// Prefer controller faults to stops, then fall back to the evaluated wrist margin.
#[uniffi::export]
#[must_use]
pub fn mobile_ride_wrist_warning(
    vehicle_kind: MobileVehicleKindDto,
    warning: MobileVescRideWarningDto,
    stop: MobileVescRideStopReasonDto,
    operating_state: RideOperatingState,
    speed_mm_per_s: Option<i32>,
    margin: crate::MobileHorizonMarginSeverityDto,
    board: bool,
) -> Option<MobileRideWristWarningDto> {
    use crate::MobileHorizonMarginSeverityDto as Severity;
    use MobileVescRideStopReasonDto as S;
    use MobileVescRideWarningDto as W;
    let warning = if warning == W::Unknown {
        W::None
    } else {
        warning
    };
    let retained_stop = warning == W::None
        && operating_state == RideOperatingState::Parked
        && match stop {
            S::SwitchHalf | S::SwitchFull => false,
            _ => true,
        };
    if !retained_stop
        && show_warning(warning, stop, operating_state, speed_mm_per_s)
        && let Some((_, title, critical)) = warning_labels(vehicle_kind, warning, stop)
    {
        return Some(MobileRideWristWarningDto {
            title: title.into(),
            critical,
        });
    }
    let metric = if board { "Duty" } else { "PWM" };
    let (title, critical) = match margin {
        Severity::Alarm => (format!("{metric} low"), true),
        Severity::Caution => (format!("{metric} caution"), false),
        Severity::Healthy | Severity::Stale | Severity::Unavailable => return None,
    };
    Some(MobileRideWristWarningDto { title, critical })
}

fn diagnostic_card(
    vehicle_kind: MobileVehicleKindDto,
    warning: MobileVescRideWarningDto,
    stop: MobileVescRideStopReasonDto,
) -> Option<MobileRideWarningCardDto> {
    use MobileVescRideWarningDto as W;
    let (title, _, _) = warning_labels(vehicle_kind, warning, stop)?;
    let supports_footpad = cutout_core::ride_supports_footpad(vehicle_kind.into());
    Some(MobileRideWarningCardDto {
        title_key: title.to_owned(),
        detail_key: if warning == W::None {
            "vesc.stop.detail"
        } else {
            "vesc.warning.live_telemetry"
        }
        .to_owned(),
        shows_footpad: supports_footpad
            && match warning {
                W::DutyPushback | W::Sensors => true,
                _ => false,
            },
    })
}

/// Current readings and the first instant a displayed value must be recomputed.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "UniFFI record exposes independent frame display flags"
)]
pub struct MobileRideFrameDto {
    /// Render the metrics and compute power from the same dashboard selection.
    pub dashboard: Option<crate::MobileRiderDashboardProjectionDto>,
    pub power_input: crate::MobileHorizonPowerFlowInputDto,
    /// Aggregate telemetry admission, independent of individual channel clocks.
    pub live: bool,
    /// A previously present sample has expired, or a demo has dropped out.
    pub stale: bool,
    /// Monotonic deadline for a single native wakeup.
    pub refresh_at_ms: Option<u64>,
    /// Window for the session headroom tracker.
    pub stale_after_ms: u64,
    /// Signed measured speed. Zero is distinct from an absent measurement.
    pub speed_mm_per_s: Option<i32>,
    /// Qualified controller reading for the vehicle context line.
    pub controller_millicelsius: Option<i32>,
    /// Qualified motor reading for the vehicle context line.
    pub motor_millicelsius: Option<i32>,
    /// Vehicle-reported assist level.
    pub assist_level: Option<u8>,
    /// Reading promoted to the temperature summary.
    pub temperature: MobileRideTemperatureProjectionDto,
    /// Retain the diagnostic reason even when a parked switch stop is muted.
    pub diagnostic_title_key: Option<String>,
    /// Live VESC warning on the current protocol.
    pub warning: Option<MobileRideWarningCardDto>,
    /// The demo has a live alert of its own.
    pub demo_warning: bool,
    /// Combined warning indicator for the Ride status.
    pub warning_active: bool,
}

fn next_expiry(
    s: &MobileTelemetrySnapshotDto,
    now: u64,
    vehicle_kind: MobileVehicleKindDto,
) -> Option<u64> {
    // The sample is still fresh at exactly max_age. Neither an expired timestamp
    // nor an observation from the future should re-arm the callback.
    let deadline = |at: Option<MobileMonotonicMillisDto>, age| {
        let at = at?.milliseconds;
        let expires = at.checked_add(age)?.checked_add(1)?;
        (at <= now && now < expires).then_some(expires)
    };
    let normal = [
        s.at_ms,
        s.speed_observed_at_ms,
        s.controller_temperature_observed_at_ms,
        s.motor_temperature_observed_at_ms,
        s.battery_temperature_observed_at_ms,
        s.ebike_assist_level_observed_at_ms,
        s.battery_level_reported_observed_at_ms,
        s.battery_level_estimated_observed_at_ms,
        s.pwm_observed_at_ms,
    ];
    let footpad = [
        s.footpad_contact_observed_at_ms,
        s.footpad_adc1_observed_at_ms,
        s.footpad_adc2_observed_at_ms,
    ];
    let power = [
        s.power_observed_at_ms,
        s.battery_current_observed_at_ms,
        s.voltage_observed_at_ms,
    ];
    normal
        .into_iter()
        .chain(
            footpad
                .into_iter()
                .filter(|_| cutout_core::ride_supports_footpad(vehicle_kind.into())),
        )
        .filter_map(|at| deadline(at, TELEMETRY_FRESHNESS_MILLISECONDS))
        .chain(
            power
                .into_iter()
                .filter_map(|at| deadline(at, CONNECTED_WHEEL_MOTION_FRESHNESS_MS)),
        )
        .min()
}

fn power_input(
    snapshot: Option<&MobileTelemetrySnapshotDto>,
    dashboard: Option<&crate::MobileRiderDashboardProjectionDto>,
    now_ms: u64,
) -> crate::MobileHorizonPowerFlowInputDto {
    use crate::{
        MobilePowerMeasurementDomainDto as Domain,
        MobileRiderDashboardMetricDescriptorDto as Metric,
    };
    let (power, source) = dashboard
        .and_then(|d| {
            d.dashboard_metrics.iter().find_map(|metric| {
                if let Metric::Power { power, source } = metric {
                    Some((power.map(|v| v.value), *source))
                } else {
                    None
                }
            })
        })
        .unwrap_or_default();
    let domain = snapshot.map_or(Domain::Unknown, |s| s.power_domain);
    let reported = snapshot.and_then(|s| s.power);
    let fallback = reported
        .filter(|r| domain == Domain::BatteryPack && r.source == MobileValueSourceDto::Reported);
    let observed = snapshot
        .and_then(|s| s.power_observed_at_ms)
        .map(|t| t.milliseconds);
    crate::MobileHorizonPowerFlowInputDto {
        power_milliwatts: power.or_else(|| reported.map(|v| v.value.value)),
        power_source: source,
        power_domain: domain,
        power_observed_at_ms: observed,
        reported_power_fallback_milliwatts: fallback.map(|v| v.value.value),
        reported_power_fallback_observed_at_ms: fallback.and(observed),
        battery_current: snapshot.and_then(|s| s.battery_current).map(|v| v.value),
        battery_current_observed_at_ms: snapshot
            .and_then(|s| s.battery_current_observed_at_ms)
            .map(|t| t.milliseconds),
        voltage_observed_at_ms: snapshot
            .and_then(|s| s.voltage_observed_at_ms)
            .map(|t| t.milliseconds),
        operating_state: snapshot.map_or(RideOperatingState::Unknown, |s| s.operating_state),
        speed_mm_per_s: snapshot
            .and_then(|s| s.speed)
            .map(|v| v.value.value.unsigned_abs()),
        speed_observed_at_ms: snapshot
            .and_then(|s| s.speed_observed_at_ms)
            .map(|t| t.milliseconds),
        now_ms,
    }
}

/// Resolve once per frame. Demo time is supplied by the replay, never by a wall timer.
#[uniffi::export]
#[must_use]
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI owns optional snapshots"
)]
pub fn mobile_ride_frame(
    snapshot: Option<MobileTelemetrySnapshotDto>,
    now_ms: u64,
    is_vesc: bool,
    vehicle_kind: MobileVehicleKindDto,
    demo_dropout: Option<bool>,
    demo_warning_active: bool,
) -> MobileRideFrameDto {
    let s = snapshot.as_ref();
    let fresh = |at: Option<MobileMonotonicMillisDto>| {
        telemetry_sample_is_fresh(at.map(|v| v.milliseconds), now_ms)
    };
    let live = demo_dropout.map_or_else(|| fresh(s.and_then(|v| v.at_ms)), |dropout| !dropout);
    let stale = !live && (s.is_some() || demo_dropout == Some(true));
    let current = s.filter(|_| live);
    let speed_mm_per_s = current
        .filter(|v| fresh(v.speed_observed_at_ms))
        .and_then(|v| v.speed)
        .map(|v| v.value.value);
    let diagnostic = current.filter(|_| is_vesc).and_then(|v| {
        let warning = v.vesc_warning?;
        let stop = v
            .vesc_stop_reason
            .unwrap_or(MobileVescRideStopReasonDto::None);
        let card = diagnostic_card(vehicle_kind, warning, stop)?;
        let show = show_warning(warning, stop, v.operating_state, speed_mm_per_s);
        Some((card, show))
    });
    let diagnostic_title_key = diagnostic.as_ref().map(|(card, _)| card.title_key.clone());
    let warning = diagnostic.and_then(|(card, show)| show.then_some(card));
    let demo_warning = live && demo_dropout.is_some() && demo_warning_active;
    let temperature_input = MobileRideTemperatureInputDto {
        warning: current.and_then(|v| v.vesc_warning),
        has_typed_telemetry: s.is_some(),
        controller_temperature: current.and_then(|v| v.controller_temperature),
        controller_temperature_observed_at_ms: current
            .and_then(|v| v.controller_temperature_observed_at_ms),
        motor_temperature: current.and_then(|v| v.motor_temperature),
        motor_temperature_observed_at_ms: current.and_then(|v| v.motor_temperature_observed_at_ms),
        battery_temperature: current.and_then(|v| v.battery_temperature),
        battery_temperature_observed_at_ms: current
            .and_then(|v| v.battery_temperature_observed_at_ms),
        legacy_controller_temperature_millicelsius: None,
        legacy_motor_temperature_millicelsius: None,
        legacy_observed_at_ms: None,
    };
    let dashboard = s.map(|snapshot| {
        cutout_core::RiderDashboardProjection::from_input(crate::core_rider_dashboard_input(
            snapshot,
        ))
        .into()
    });
    MobileRideFrameDto {
        power_input: power_input(s, dashboard.as_ref(), now_ms),
        dashboard,
        live,
        stale,
        refresh_at_ms: s
            .filter(|_| demo_dropout.is_none())
            .and_then(|v| next_expiry(v, now_ms, vehicle_kind)),
        stale_after_ms: TELEMETRY_FRESHNESS_MILLISECONDS,
        speed_mm_per_s,
        controller_millicelsius: super::qualified_temperature(
            temperature_input.controller_temperature,
            temperature_input.controller_temperature_observed_at_ms,
            now_ms,
        ),
        motor_millicelsius: super::qualified_temperature(
            temperature_input.motor_temperature,
            temperature_input.motor_temperature_observed_at_ms,
            now_ms,
        ),
        assist_level: current
            .filter(|v| fresh(v.ebike_assist_level_observed_at_ms))
            .and_then(|v| v.ebike_assist_level)
            .filter(|v| {
                v.source == MobileValueSourceDto::Reported
                    && v.quality == MobileValueQualityDto::Known
            })
            .map(|v| v.value.value),
        temperature: mobile_project_ride_temperature(temperature_input, !live, now_ms),
        diagnostic_title_key,
        warning_active: warning.is_some() || stale || demo_warning,
        warning,
        demo_warning,
    }
}
