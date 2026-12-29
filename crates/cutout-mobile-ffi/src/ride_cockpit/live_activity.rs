//! Rust-owned connection, availability, and instrument selection for iOS Live Activities.

use crate::{
    MobileHorizonConnectionConditionDto, MobileLinkStageDto, MobileRideDisplayKindDto,
    live_activity_pwm_is_critical, mobile_ride_display_speed, mobile_ride_link_projection,
};

/// Source that established the Live Activity device identity.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, uniffi::Enum)]
pub enum MobileLiveActivityIdentitySourceDto {
    ProductionModel,
    ProductionDevice,
    Unavailable,
}

/// Connection state projected for a Live Activity snapshot.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, uniffi::Enum)]
pub enum MobileLiveActivityConnectionStateDto {
    Connected,
    Disconnected,
    Stale,
    WaitingForFirstTelemetry,
    Unavailable,
}

/// Availability state of a single Live Activity reading.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, uniffi::Enum)]
pub enum MobileLiveActivityValueStateDto {
    Available,
    Unavailable,
    Stale,
    NotApplicable,
    Deferred,
}

/// Provenance of a single Live Activity reading.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, uniffi::Enum)]
pub enum MobileLiveActivityValueSourceDto {
    SessionState,
    LiveTelemetry,
    DerivedTelemetry,
    AppLifecycle,
    ExplicitlyUnavailable,
    NotApplicable,
    Deferred,
}

/// Applicability reported for PWM and headroom telemetry.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, uniffi::Enum)]
pub enum MobileLiveActivityMetricApplicabilityDto {
    Available,
    Unavailable,
    NotApplicable,
}

/// Charge-estimate phase supplied by the native snapshot model.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, uniffi::Enum)]
pub enum MobileLiveActivityChargePhaseDto {
    Full,
    Balancing,
    CollectingSamples,
    Available,
    Unavailable,
    Stale,
    Failed,
}

/// Rendering instrument set selected for a Live Activity snapshot.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, uniffi::Enum)]
pub enum MobileLiveActivityInstrumentDto {
    ElectricUnicycle,
    Refloat,
    Unavailable,
}

/// Projected headroom severity for a Live Activity snapshot.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, uniffi::Enum)]
pub enum MobileLiveActivityHeadroomSeverityDto {
    Nominal,
    ReduceAcceleration,
    Unavailable,
    NotApplicable,
}

/// Projected PWM severity for the compact Dynamic Island bar.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, uniffi::Enum)]
pub enum MobileLiveActivityPwmSeverityDto {
    Nominal,
    Critical,
    Unavailable,
}

/// Selected battery source for a Live Activity reading.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, uniffi::Enum)]
pub enum MobileLiveActivityBatterySourceDto {
    Reported,
    Estimated,
    None,
}

/// Semantic metric slot in the expanded Live Activity metric grid.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, uniffi::Enum)]
pub enum MobileLiveActivityMetricRoleDto {
    Battery,
    PackVoltage,
    Pwm,
    Mode,
    Duration,
    Distance,
    ChargeEstimate,
    Headroom,
    Temperature,
}

/// Progress domain for normalized bar and gauge values.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, uniffi::Enum)]
pub enum MobileLiveActivityProgressKindDto {
    Percent,
    Speed,
}

/// Availability and provenance decision for one Live Activity reading.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileLiveActivityValueSlotDto {
    pub state: MobileLiveActivityValueStateDto,
    pub source: MobileLiveActivityValueSourceDto,
}

/// Resolved headroom slot and severity.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileLiveActivityHeadroomProjectionDto {
    pub slot: MobileLiveActivityValueSlotDto,
    pub severity: MobileLiveActivityHeadroomSeverityDto,
    pub reduce_acceleration: bool,
}

/// Resolved speed slot and direction-normalized display speed.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileLiveActivitySpeedProjectionDto {
    pub slot: MobileLiveActivityValueSlotDto,
    pub display_mm_per_s: Option<i32>,
}

/// Resolved battery slot and selected channel.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileLiveActivityBatteryProjectionDto {
    pub slot: MobileLiveActivityValueSlotDto,
    pub selected_source: MobileLiveActivityBatterySourceDto,
    pub percent: Option<u8>,
}

/// Resolved pack voltage slot.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileLiveActivityVoltageProjectionDto {
    pub slot: MobileLiveActivityValueSlotDto,
    pub millivolts: Option<i32>,
}

/// Resolved PWM slot and unsigned duty magnitude in permille.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileLiveActivityPwmProjectionDto {
    pub slot: MobileLiveActivityValueSlotDto,
    pub magnitude_permille: Option<u16>,
}

/// Resolved hottest temperature slot in millicelsius.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileLiveActivityTemperatureProjectionDto {
    pub slot: MobileLiveActivityValueSlotDto,
    pub millicelsius: Option<i32>,
}

/// Resolved recording duration slot in milliseconds.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileLiveActivityDurationProjectionDto {
    pub slot: MobileLiveActivityValueSlotDto,
    pub milliseconds: Option<u64>,
}

/// Resolved recording distance slot in millimeters.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileLiveActivityDistanceProjectionDto {
    pub slot: MobileLiveActivityValueSlotDto,
    pub millimeters: Option<u64>,
}

/// Inputs for projecting a Live Activity snapshot.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileLiveActivityInputDto {
    pub identity_source: MobileLiveActivityIdentitySourceDto,
    pub display_kind: Option<MobileRideDisplayKindDto>,
    pub link_stage: MobileLinkStageDto,
    pub has_visible_telemetry: bool,
    pub updated_at_ms: Option<u64>,
    pub now_ms: Option<u64>,
    pub stale_after_ms: u64,
    pub raw_speed_mm_per_s: Option<i32>,
    pub battery_reported_percent: Option<u8>,
    pub battery_estimated_percent: Option<u8>,
    pub voltage_millivolts: Option<i32>,
    pub pwm_headroom_applicability: MobileLiveActivityMetricApplicabilityDto,
    pub pwm_permille: Option<i16>,
    pub has_pwm_headroom: bool,
    pub reduce_acceleration: bool,
    pub controller_temperature_millicelsius: Option<i32>,
    pub motor_temperature_millicelsius: Option<i32>,
    pub battery_temperature_millicelsius: Option<i32>,
    pub ride_duration_ms: Option<u64>,
    pub ride_distance_mm: Option<u64>,
    pub charge_phase: MobileLiveActivityChargePhaseDto,
}

/// Complete connection, availability, and instrument selection projection.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileLiveActivityProjectionDto {
    pub connection_state: MobileLiveActivityConnectionStateDto,
    pub instrument: MobileLiveActivityInstrumentDto,
    pub session_status: MobileLiveActivityValueSlotDto,
    pub speed: MobileLiveActivitySpeedProjectionDto,
    pub battery: MobileLiveActivityBatteryProjectionDto,
    pub pack_voltage: MobileLiveActivityVoltageProjectionDto,
    pub pwm: MobileLiveActivityPwmProjectionDto,
    pub mode: MobileLiveActivityValueSlotDto,
    pub duration: MobileLiveActivityDurationProjectionDto,
    pub distance: MobileLiveActivityDistanceProjectionDto,
    pub headroom: MobileLiveActivityHeadroomProjectionDto,
    pub beeps: MobileLiveActivityValueSlotDto,
    pub temperature: MobileLiveActivityTemperatureProjectionDto,
    pub charge_estimate: MobileLiveActivityValueSlotDto,
}

/// Inputs for resolving presentation choices from a persisted or freshly built snapshot.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileLiveActivityPresentationInputDto {
    pub identity_source: MobileLiveActivityIdentitySourceDto,
    pub instrument: Option<MobileLiveActivityInstrumentDto>,
    pub stored_headroom_severity: Option<MobileLiveActivityHeadroomSeverityDto>,
    pub has_pwm_progress: bool,
    pub mode_state: MobileLiveActivityValueStateDto,
    pub duration_state: MobileLiveActivityValueStateDto,
    pub distance_state: MobileLiveActivityValueStateDto,
    pub charge_estimate_state: MobileLiveActivityValueStateDto,
}

/// Presentation selections shared across compact, minimal, and expanded Live Activity surfaces.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "UniFFI record exposes independent Live Activity presentation flags"
)]
pub struct MobileLiveActivityPresentationDto {
    pub uses_balance_instruments: bool,
    pub effective_headroom_severity: Option<MobileLiveActivityHeadroomSeverityDto>,
    pub shows_compact_pwm_bar: bool,
    pub shows_secondary_safety_metrics: bool,
    pub compact_trailing_role: MobileLiveActivityMetricRoleDto,
    pub includes_headroom_in_minimal_summary: bool,
    pub metric_grid_roles: Vec<MobileLiveActivityMetricRoleDto>,
}

const UNAVAILABLE_SLOT: MobileLiveActivityValueSlotDto = MobileLiveActivityValueSlotDto {
    state: MobileLiveActivityValueStateDto::Unavailable,
    source: MobileLiveActivityValueSourceDto::ExplicitlyUnavailable,
};

const NOT_APPLICABLE_SLOT: MobileLiveActivityValueSlotDto = MobileLiveActivityValueSlotDto {
    state: MobileLiveActivityValueStateDto::NotApplicable,
    source: MobileLiveActivityValueSourceDto::NotApplicable,
};

const DEFERRED_SLOT: MobileLiveActivityValueSlotDto = MobileLiveActivityValueSlotDto {
    state: MobileLiveActivityValueStateDto::Deferred,
    source: MobileLiveActivityValueSourceDto::Deferred,
};

fn telemetry_link_allows_values(connection_state: MobileLiveActivityConnectionStateDto) -> bool {
    match connection_state {
        MobileLiveActivityConnectionStateDto::Connected
        | MobileLiveActivityConnectionStateDto::Stale => true,
        _ => false,
    }
}

fn slot_exposes_value(slot: MobileLiveActivityValueSlotDto) -> bool {
    match slot.state {
        MobileLiveActivityValueStateDto::Available | MobileLiveActivityValueStateDto::Stale => true,
        _ => false,
    }
}

fn value_state_is_visible(state: MobileLiveActivityValueStateDto) -> bool {
    match state {
        MobileLiveActivityValueStateDto::Available | MobileLiveActivityValueStateDto::Stale => true,
        _ => false,
    }
}

fn clamp_progress(value: f64) -> f64 {
    if value.is_nan() {
        0.0
    } else {
        value.clamp(0.0, 1.0)
    }
}

/// Resolve the Live Activity connection state from the shared link projection and freshness clock.
#[uniffi::export]
#[must_use]
pub fn mobile_live_activity_connection_state(
    stage: MobileLinkStageDto,
    has_visible_telemetry: bool,
    updated_at_ms: Option<u64>,
    now_ms: Option<u64>,
    stale_after_ms: u64,
) -> MobileLiveActivityConnectionStateDto {
    use MobileHorizonConnectionConditionDto as Condition;
    use MobileLiveActivityConnectionStateDto as Connection;

    match stage {
        MobileLinkStageDto::Unavailable | MobileLinkStageDto::Failed => {
            return Connection::Unavailable;
        }
        MobileLinkStageDto::Starting
        | MobileLinkStageDto::Scanning
        | MobileLinkStageDto::PermissionDenied
        | MobileLinkStageDto::Identified
        | MobileLinkStageDto::Retrying
        | MobileLinkStageDto::Capturing => {
            return Connection::Disconnected;
        }
        MobileLinkStageDto::Discovering
        | MobileLinkStageDto::Connecting
        | MobileLinkStageDto::Subscribing
        | MobileLinkStageDto::Live => {}
    }

    let is_stale = match (updated_at_ms, now_ms) {
        (Some(updated_at), Some(now)) => now.saturating_sub(updated_at) > stale_after_ms,
        _ => false,
    };
    let link =
        mobile_ride_link_projection(Some(stage), None, None, has_visible_telemetry, is_stale);
    match link.condition {
        Condition::Live => Connection::Connected,
        Condition::DataStale => Connection::Stale,
        Condition::WaitingForData | Condition::Connecting => Connection::WaitingForFirstTelemetry,
        Condition::Reconnecting | Condition::SignalLost => Connection::Disconnected,
    }
}

/// Resolve instrument selection from Rust vehicle display identity or typed model evidence.
///
/// An arbitrary device label or physical glyph does not establish a balance application.
#[uniffi::export]
#[must_use]
pub fn mobile_live_activity_instrument(
    display_kind: Option<MobileRideDisplayKindDto>,
    identity_source: MobileLiveActivityIdentitySourceDto,
) -> MobileLiveActivityInstrumentDto {
    match display_kind {
        Some(MobileRideDisplayKindDto::BalanceVesc) => MobileLiveActivityInstrumentDto::Refloat,
        Some(MobileRideDisplayKindDto::Euc) => MobileLiveActivityInstrumentDto::ElectricUnicycle,
        Some(MobileRideDisplayKindDto::StandardVesc | MobileRideDisplayKindDto::Unknown) => {
            MobileLiveActivityInstrumentDto::Unavailable
        }
        None if identity_source == MobileLiveActivityIdentitySourceDto::ProductionModel => {
            MobileLiveActivityInstrumentDto::ElectricUnicycle
        }
        None => MobileLiveActivityInstrumentDto::Unavailable,
    }
}

/// Whether the persisted (or legacy absent) instrument supports balance headroom presentation.
#[uniffi::export]
#[must_use]
pub fn mobile_live_activity_uses_balance_instruments(
    instrument: Option<MobileLiveActivityInstrumentDto>,
    identity_source: MobileLiveActivityIdentitySourceDto,
) -> bool {
    let resolved =
        instrument.unwrap_or_else(|| mobile_live_activity_instrument(None, identity_source));
    match resolved {
        MobileLiveActivityInstrumentDto::ElectricUnicycle
        | MobileLiveActivityInstrumentDto::Refloat => true,
        MobileLiveActivityInstrumentDto::Unavailable => false,
    }
}

/// Resolve value availability and provenance for a given connection state.
#[uniffi::export]
#[must_use]
pub fn mobile_live_activity_value_slot(
    source: MobileLiveActivityValueSourceDto,
    connection_state: MobileLiveActivityConnectionStateDto,
    explicit_state: Option<MobileLiveActivityValueStateDto>,
) -> MobileLiveActivityValueSlotDto {
    let is_telemetry = match source {
        MobileLiveActivityValueSourceDto::LiveTelemetry
        | MobileLiveActivityValueSourceDto::DerivedTelemetry => true,
        _ => false,
    };
    if is_telemetry && !telemetry_link_allows_values(connection_state) {
        return UNAVAILABLE_SLOT;
    }

    let state = explicit_state.unwrap_or(match connection_state {
        MobileLiveActivityConnectionStateDto::Stale => MobileLiveActivityValueStateDto::Stale,
        _ => MobileLiveActivityValueStateDto::Available,
    });
    MobileLiveActivityValueSlotDto { state, source }
}

/// Resolve availability for a charge estimate reading in the current connection state.
#[uniffi::export]
#[must_use]
pub fn mobile_live_activity_charge_estimate_slot(
    phase: MobileLiveActivityChargePhaseDto,
    connection_state: MobileLiveActivityConnectionStateDto,
) -> MobileLiveActivityValueSlotDto {
    use MobileLiveActivityChargePhaseDto as Phase;
    use MobileLiveActivityValueSourceDto as Source;
    use MobileLiveActivityValueStateDto as State;

    match phase {
        Phase::Full | Phase::Balancing | Phase::CollectingSamples | Phase::Available => {
            mobile_live_activity_value_slot(Source::DerivedTelemetry, connection_state, None)
        }
        Phase::Stale => mobile_live_activity_value_slot(
            Source::DerivedTelemetry,
            connection_state,
            Some(State::Stale),
        ),
        Phase::Unavailable | Phase::Failed => UNAVAILABLE_SLOT,
    }
}

fn project_live_activity_speed(
    raw_speed_mm_per_s: Option<i32>,
    display_kind: MobileRideDisplayKindDto,
    connection_state: MobileLiveActivityConnectionStateDto,
) -> MobileLiveActivitySpeedProjectionDto {
    use MobileLiveActivityValueSourceDto as Source;
    match raw_speed_mm_per_s {
        Some(raw) => {
            let slot =
                mobile_live_activity_value_slot(Source::LiveTelemetry, connection_state, None);
            MobileLiveActivitySpeedProjectionDto {
                slot,
                display_mm_per_s: slot_exposes_value(slot)
                    .then(|| mobile_ride_display_speed(raw, display_kind)),
            }
        }
        None => MobileLiveActivitySpeedProjectionDto {
            slot: UNAVAILABLE_SLOT,
            display_mm_per_s: None,
        },
    }
}

fn project_live_activity_battery(
    reported: Option<u8>,
    estimated: Option<u8>,
    connection_state: MobileLiveActivityConnectionStateDto,
) -> MobileLiveActivityBatteryProjectionDto {
    use MobileLiveActivityBatterySourceDto as BatterySource;
    use MobileLiveActivityValueSourceDto as Source;
    match (reported, estimated) {
        (Some(percent), _) => {
            let slot =
                mobile_live_activity_value_slot(Source::LiveTelemetry, connection_state, None);
            let visible = slot_exposes_value(slot);
            MobileLiveActivityBatteryProjectionDto {
                slot,
                selected_source: if visible {
                    BatterySource::Reported
                } else {
                    BatterySource::None
                },
                percent: visible.then_some(percent),
            }
        }
        (None, Some(percent)) => {
            let slot =
                mobile_live_activity_value_slot(Source::DerivedTelemetry, connection_state, None);
            let visible = slot_exposes_value(slot);
            MobileLiveActivityBatteryProjectionDto {
                slot,
                selected_source: if visible {
                    BatterySource::Estimated
                } else {
                    BatterySource::None
                },
                percent: visible.then_some(percent),
            }
        }
        (None, None) => MobileLiveActivityBatteryProjectionDto {
            slot: UNAVAILABLE_SLOT,
            selected_source: BatterySource::None,
            percent: None,
        },
    }
}

fn project_live_activity_pwm(
    applicability: MobileLiveActivityMetricApplicabilityDto,
    pwm_permille: Option<i16>,
    connection_state: MobileLiveActivityConnectionStateDto,
) -> MobileLiveActivityPwmProjectionDto {
    use MobileLiveActivityMetricApplicabilityDto as Applicability;
    use MobileLiveActivityValueSourceDto as Source;
    match applicability {
        Applicability::Available => match pwm_permille {
            Some(permille) => {
                let slot =
                    mobile_live_activity_value_slot(Source::LiveTelemetry, connection_state, None);
                MobileLiveActivityPwmProjectionDto {
                    slot,
                    magnitude_permille: slot_exposes_value(slot).then(|| permille.unsigned_abs()),
                }
            }
            None => MobileLiveActivityPwmProjectionDto {
                slot: UNAVAILABLE_SLOT,
                magnitude_permille: None,
            },
        },
        Applicability::Unavailable => MobileLiveActivityPwmProjectionDto {
            slot: UNAVAILABLE_SLOT,
            magnitude_permille: None,
        },
        Applicability::NotApplicable => MobileLiveActivityPwmProjectionDto {
            slot: NOT_APPLICABLE_SLOT,
            magnitude_permille: None,
        },
    }
}

fn project_live_activity_headroom(
    input: &MobileLiveActivityInputDto,
    instrument: MobileLiveActivityInstrumentDto,
    connection_state: MobileLiveActivityConnectionStateDto,
) -> MobileLiveActivityHeadroomProjectionDto {
    use MobileLiveActivityHeadroomSeverityDto as HeadroomSeverity;
    use MobileLiveActivityInstrumentDto as Instrument;
    use MobileLiveActivityMetricApplicabilityDto as Applicability;
    use MobileLiveActivityValueSourceDto as Source;
    if instrument == Instrument::Unavailable {
        return MobileLiveActivityHeadroomProjectionDto {
            slot: NOT_APPLICABLE_SLOT,
            severity: HeadroomSeverity::NotApplicable,
            reduce_acceleration: false,
        };
    }
    let slot = match input.pwm_headroom_applicability {
        Applicability::Available if input.has_pwm_headroom => {
            mobile_live_activity_value_slot(Source::DerivedTelemetry, connection_state, None)
        }
        Applicability::Available | Applicability::Unavailable => UNAVAILABLE_SLOT,
        Applicability::NotApplicable => NOT_APPLICABLE_SLOT,
    };
    let severity = if telemetry_link_allows_values(connection_state) {
        match input.pwm_headroom_applicability {
            Applicability::Available if input.has_pwm_headroom => {
                if input.reduce_acceleration {
                    HeadroomSeverity::ReduceAcceleration
                } else {
                    HeadroomSeverity::Nominal
                }
            }
            Applicability::Available | Applicability::Unavailable => HeadroomSeverity::Unavailable,
            Applicability::NotApplicable => HeadroomSeverity::NotApplicable,
        }
    } else {
        HeadroomSeverity::Unavailable
    };
    MobileLiveActivityHeadroomProjectionDto {
        slot,
        severity,
        reduce_acceleration: slot_exposes_value(slot) && input.reduce_acceleration,
    }
}

fn project_live_activity_temperature(
    input: &MobileLiveActivityInputDto,
    connection_state: MobileLiveActivityConnectionStateDto,
) -> MobileLiveActivityTemperatureProjectionDto {
    use MobileLiveActivityValueSourceDto as Source;
    let max_temperature = [
        input.controller_temperature_millicelsius,
        input.motor_temperature_millicelsius,
        input.battery_temperature_millicelsius,
    ]
    .into_iter()
    .flatten()
    .max();
    match max_temperature {
        Some(millicelsius) => {
            let slot =
                mobile_live_activity_value_slot(Source::LiveTelemetry, connection_state, None);
            MobileLiveActivityTemperatureProjectionDto {
                slot,
                millicelsius: slot_exposes_value(slot).then_some(millicelsius),
            }
        }
        None => MobileLiveActivityTemperatureProjectionDto {
            slot: UNAVAILABLE_SLOT,
            millicelsius: None,
        },
    }
}

/// Compute the complete Live Activity connection, availability, and instrument projection.
#[uniffi::export]
#[must_use]
pub fn mobile_project_live_activity_snapshot(
    input: MobileLiveActivityInputDto,
) -> MobileLiveActivityProjectionDto {
    use MobileLiveActivityValueSourceDto as Source;

    let connection_state = mobile_live_activity_connection_state(
        input.link_stage,
        input.has_visible_telemetry,
        input.updated_at_ms,
        input.now_ms,
        input.stale_after_ms,
    );
    let instrument = mobile_live_activity_instrument(input.display_kind, input.identity_source);
    let display_kind = input
        .display_kind
        .unwrap_or(MobileRideDisplayKindDto::Unknown);

    let session_status =
        mobile_live_activity_value_slot(Source::SessionState, connection_state, None);
    let speed =
        project_live_activity_speed(input.raw_speed_mm_per_s, display_kind, connection_state);
    let battery = project_live_activity_battery(
        input.battery_reported_percent,
        input.battery_estimated_percent,
        connection_state,
    );
    let pack_voltage = match input.voltage_millivolts {
        Some(millivolts) => {
            let slot =
                mobile_live_activity_value_slot(Source::LiveTelemetry, connection_state, None);
            MobileLiveActivityVoltageProjectionDto {
                slot,
                millivolts: slot_exposes_value(slot).then_some(millivolts),
            }
        }
        None => MobileLiveActivityVoltageProjectionDto {
            slot: UNAVAILABLE_SLOT,
            millivolts: None,
        },
    };
    let pwm = project_live_activity_pwm(
        input.pwm_headroom_applicability,
        input.pwm_permille,
        connection_state,
    );
    let duration = match input.ride_duration_ms {
        Some(ms) => MobileLiveActivityDurationProjectionDto {
            slot: MobileLiveActivityValueSlotDto {
                state: MobileLiveActivityValueStateDto::Available,
                source: Source::AppLifecycle,
            },
            milliseconds: Some(ms),
        },
        None => MobileLiveActivityDurationProjectionDto {
            slot: DEFERRED_SLOT,
            milliseconds: None,
        },
    };
    let distance = match input.ride_distance_mm {
        Some(mm) => MobileLiveActivityDistanceProjectionDto {
            slot: MobileLiveActivityValueSlotDto {
                state: MobileLiveActivityValueStateDto::Available,
                source: Source::AppLifecycle,
            },
            millimeters: Some(mm),
        },
        None => MobileLiveActivityDistanceProjectionDto {
            slot: UNAVAILABLE_SLOT,
            millimeters: None,
        },
    };
    let headroom = project_live_activity_headroom(&input, instrument, connection_state);
    let temperature = project_live_activity_temperature(&input, connection_state);
    let charge_estimate =
        mobile_live_activity_charge_estimate_slot(input.charge_phase, connection_state);

    MobileLiveActivityProjectionDto {
        connection_state,
        instrument,
        session_status,
        speed,
        battery,
        pack_voltage,
        pwm,
        mode: DEFERRED_SLOT,
        duration,
        distance,
        headroom,
        beeps: DEFERRED_SLOT,
        temperature,
        charge_estimate,
    }
}

/// Resolve presentation decisions shared across compact, minimal, and expanded surfaces.
#[uniffi::export]
#[must_use]
pub fn mobile_live_activity_presentation(
    input: MobileLiveActivityPresentationInputDto,
) -> MobileLiveActivityPresentationDto {
    use MobileLiveActivityHeadroomSeverityDto as Severity;
    use MobileLiveActivityInstrumentDto as Instrument;
    use MobileLiveActivityMetricRoleDto as Role;

    let uses_balance_instruments =
        mobile_live_activity_uses_balance_instruments(input.instrument, input.identity_source);
    let effective_headroom_severity = if uses_balance_instruments {
        input.stored_headroom_severity
    } else {
        Some(Severity::NotApplicable)
    };
    let is_reduce_acceleration = effective_headroom_severity == Some(Severity::ReduceAcceleration);

    let mut metric_grid_roles = vec![Role::Battery, Role::PackVoltage, Role::Pwm];
    for (role, state) in [
        (Role::Mode, input.mode_state),
        (Role::Duration, input.duration_state),
        (Role::Distance, input.distance_state),
        (Role::ChargeEstimate, input.charge_estimate_state),
    ] {
        if value_state_is_visible(state) {
            metric_grid_roles.push(role);
        }
    }

    MobileLiveActivityPresentationDto {
        uses_balance_instruments,
        effective_headroom_severity,
        shows_compact_pwm_bar: input.instrument == Some(Instrument::Refloat)
            && input.has_pwm_progress,
        shows_secondary_safety_metrics: effective_headroom_severity == Some(Severity::Nominal),
        compact_trailing_role: if is_reduce_acceleration {
            Role::Headroom
        } else {
            Role::Battery
        },
        includes_headroom_in_minimal_summary: is_reduce_acceleration,
        metric_grid_roles,
    }
}

/// Normalized bar or gauge progress for a Live Activity value, clamped to `0.0..=1.0`.
#[uniffi::export]
#[must_use]
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI owns optional string inputs"
)]
pub fn mobile_live_activity_progress(
    kind: MobileLiveActivityProgressKindDto,
    unit: Option<String>,
    state: MobileLiveActivityValueStateDto,
    normalized_progress: Option<f64>,
) -> Option<f64> {
    let unit = unit?;
    let unit_matches = match kind {
        MobileLiveActivityProgressKindDto::Percent => unit == "%",
        MobileLiveActivityProgressKindDto::Speed => match unit.as_str() {
            "mph" | "km/h" | "kmh" => true,
            _ => false,
        },
    };
    if !unit_matches || !value_state_is_visible(state) {
        return None;
    }
    normalized_progress.map(clamp_progress)
}

/// PWM severity derived from normalized duty progress using the shared critical boundary.
#[uniffi::export]
#[must_use]
pub fn mobile_live_activity_pwm_severity(
    progress: Option<f64>,
) -> MobileLiveActivityPwmSeverityDto {
    let Some(usage) = progress.filter(|value| value.is_finite()) else {
        return MobileLiveActivityPwmSeverityDto::Unavailable;
    };
    let permille = (usage * 1_000.0).round().clamp(0.0, f64::from(u16::MAX));
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let permille = permille as u16;
    if live_activity_pwm_is_critical(permille) {
        MobileLiveActivityPwmSeverityDto::Critical
    } else {
        MobileLiveActivityPwmSeverityDto::Nominal
    }
}

/// Connection state returned when `ActivityKit` marks a connected snapshot stale.
#[uniffi::export]
#[must_use]
pub fn mobile_live_activity_stale_override_state(
    connection_state: MobileLiveActivityConnectionStateDto,
    is_stale: bool,
) -> Option<MobileLiveActivityConnectionStateDto> {
    (is_stale && connection_state == MobileLiveActivityConnectionStateDto::Connected)
        .then_some(MobileLiveActivityConnectionStateDto::Stale)
}

/// Value state transition when a snapshot enters system stale presentation.
#[uniffi::export]
#[must_use]
pub fn mobile_live_activity_stale_value_state(
    state: MobileLiveActivityValueStateDto,
) -> MobileLiveActivityValueStateDto {
    if state == MobileLiveActivityValueStateDto::Available {
        MobileLiveActivityValueStateDto::Stale
    } else {
        state
    }
}

/// Whether a metric grid role is already repeated in the safety footer.
#[uniffi::export]
#[must_use]
pub fn mobile_live_activity_metric_is_repeated_in_safety_footer(
    role: MobileLiveActivityMetricRoleDto,
) -> bool {
    match role {
        MobileLiveActivityMetricRoleDto::Headroom
        | MobileLiveActivityMetricRoleDto::Temperature => true,
        _ => false,
    }
}

/// `VoiceOver` sort priority for a metric grid role under the active headroom severity.
#[uniffi::export]
#[must_use]
pub fn mobile_live_activity_metric_accessibility_priority(
    role: MobileLiveActivityMetricRoleDto,
    headroom_severity: Option<MobileLiveActivityHeadroomSeverityDto>,
) -> f64 {
    if role == MobileLiveActivityMetricRoleDto::Headroom
        && headroom_severity == Some(MobileLiveActivityHeadroomSeverityDto::ReduceAcceleration)
    {
        2.0
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_input() -> MobileLiveActivityInputDto {
        MobileLiveActivityInputDto {
            identity_source: MobileLiveActivityIdentitySourceDto::ProductionModel,
            display_kind: None,
            link_stage: MobileLinkStageDto::Live,
            has_visible_telemetry: true,
            updated_at_ms: Some(1_000),
            now_ms: Some(1_500),
            stale_after_ms: 2_000,
            raw_speed_mm_per_s: Some(-12_070),
            battery_reported_percent: Some(68),
            battery_estimated_percent: Some(42),
            voltage_millivolts: Some(118_400),
            pwm_headroom_applicability: MobileLiveActivityMetricApplicabilityDto::Available,
            pwm_permille: Some(540),
            has_pwm_headroom: true,
            reduce_acceleration: false,
            controller_temperature_millicelsius: Some(34_000),
            motor_temperature_millicelsius: Some(41_000),
            battery_temperature_millicelsius: Some(25_000),
            ride_duration_ms: Some(65_000),
            ride_distance_mm: Some(0),
            charge_phase: MobileLiveActivityChargePhaseDto::Unavailable,
        }
    }

    #[test]
    fn connection_state_maps_link_stages_and_freshness_boundaries() {
        use MobileLinkStageDto as Stage;
        use MobileLiveActivityConnectionStateDto as Connection;

        for stage in [Stage::Unavailable, Stage::Failed] {
            assert_eq!(
                mobile_live_activity_connection_state(stage, true, Some(1_000), Some(1_000), 2_000),
                Connection::Unavailable
            );
        }
        for stage in [
            Stage::Starting,
            Stage::Scanning,
            Stage::PermissionDenied,
            Stage::Identified,
            Stage::Retrying,
            Stage::Capturing,
        ] {
            assert_eq!(
                mobile_live_activity_connection_state(stage, true, Some(1_000), Some(1_000), 2_000),
                Connection::Disconnected
            );
        }
        for stage in [Stage::Connecting, Stage::Discovering, Stage::Subscribing] {
            assert_eq!(
                mobile_live_activity_connection_state(stage, true, Some(1_000), Some(1_000), 2_000),
                Connection::WaitingForFirstTelemetry
            );
        }

        assert_eq!(
            mobile_live_activity_connection_state(
                Stage::Live,
                false,
                Some(1_000),
                Some(1_000),
                2_000
            ),
            Connection::WaitingForFirstTelemetry
        );
        // Exact boundary stays connected; 1ms beyond flips to stale.
        assert_eq!(
            mobile_live_activity_connection_state(
                Stage::Live,
                true,
                Some(1_000),
                Some(3_000),
                2_000
            ),
            Connection::Connected
        );
        assert_eq!(
            mobile_live_activity_connection_state(
                Stage::Live,
                true,
                Some(1_000),
                Some(3_001),
                2_000
            ),
            Connection::Stale
        );
        // Future timestamps and missing clocks do not mark live telemetry stale.
        assert_eq!(
            mobile_live_activity_connection_state(Stage::Live, true, Some(5_000), Some(1_000), 100),
            Connection::Connected
        );
        assert_eq!(
            mobile_live_activity_connection_state(Stage::Live, true, Some(1_000), None, 100),
            Connection::Connected
        );
        assert_eq!(
            mobile_live_activity_connection_state(Stage::Live, true, None, Some(5_000), 100),
            Connection::Connected
        );
    }

    #[test]
    fn instrument_selection_requires_display_kind_or_typed_model() {
        use MobileLiveActivityIdentitySourceDto as Identity;
        use MobileLiveActivityInstrumentDto as Instrument;
        use MobileRideDisplayKindDto as Display;

        assert_eq!(
            mobile_live_activity_instrument(Some(Display::BalanceVesc), Identity::ProductionDevice),
            Instrument::Refloat
        );
        assert_eq!(
            mobile_live_activity_instrument(Some(Display::Euc), Identity::ProductionDevice),
            Instrument::ElectricUnicycle
        );
        assert_eq!(
            mobile_live_activity_instrument(Some(Display::StandardVesc), Identity::ProductionModel),
            Instrument::Unavailable
        );
        assert_eq!(
            mobile_live_activity_instrument(Some(Display::Unknown), Identity::ProductionModel),
            Instrument::Unavailable
        );
        assert_eq!(
            mobile_live_activity_instrument(None, Identity::ProductionModel),
            Instrument::ElectricUnicycle
        );
        assert_eq!(
            mobile_live_activity_instrument(None, Identity::ProductionDevice),
            Instrument::Unavailable
        );
        assert_eq!(
            mobile_live_activity_instrument(None, Identity::Unavailable),
            Instrument::Unavailable
        );

        assert!(mobile_live_activity_uses_balance_instruments(
            None,
            Identity::ProductionModel
        ));
        assert!(!mobile_live_activity_uses_balance_instruments(
            None,
            Identity::ProductionDevice
        ));
        assert!(!mobile_live_activity_uses_balance_instruments(
            Some(Instrument::Unavailable),
            Identity::ProductionModel
        ));
        assert!(mobile_live_activity_uses_balance_instruments(
            Some(Instrument::Refloat),
            Identity::ProductionDevice
        ));
    }

    #[test]
    fn populated_projection_preserves_signed_euc_speed_and_prefers_reported_battery() {
        let projection = mobile_project_live_activity_snapshot(base_input());
        assert_eq!(
            projection.connection_state,
            MobileLiveActivityConnectionStateDto::Connected
        );
        assert_eq!(
            projection.instrument,
            MobileLiveActivityInstrumentDto::ElectricUnicycle
        );
        assert_eq!(projection.speed.display_mm_per_s, Some(-12_070));
        assert_eq!(
            projection.battery.selected_source,
            MobileLiveActivityBatterySourceDto::Reported
        );
        assert_eq!(projection.battery.percent, Some(68));
        assert_eq!(projection.pack_voltage.millivolts, Some(118_400));
        assert_eq!(projection.pwm.magnitude_permille, Some(540));
        assert_eq!(projection.temperature.millicelsius, Some(41_000));
        assert_eq!(projection.duration.milliseconds, Some(65_000));
        assert_eq!(projection.distance.millimeters, Some(0));
        assert_eq!(
            projection.headroom.severity,
            MobileLiveActivityHeadroomSeverityDto::Nominal
        );
        assert!(!projection.headroom.reduce_acceleration);
        assert_eq!(
            projection.mode.state,
            MobileLiveActivityValueStateDto::Deferred
        );
        assert_eq!(
            projection.beeps.state,
            MobileLiveActivityValueStateDto::Deferred
        );
        assert_eq!(
            projection.charge_estimate.state,
            MobileLiveActivityValueStateDto::Unavailable
        );
    }

    #[test]
    fn balance_vesc_normalizes_speed_and_pwm_magnitude_without_overflow() {
        let mut input = base_input();
        input.identity_source = MobileLiveActivityIdentitySourceDto::ProductionDevice;
        input.display_kind = Some(MobileRideDisplayKindDto::BalanceVesc);
        input.raw_speed_mm_per_s = Some(-12_070);
        input.pwm_permille = Some(i16::MIN);
        input.battery_reported_percent = Some(0);
        input.reduce_acceleration = true;

        let projection = mobile_project_live_activity_snapshot(input);
        assert_eq!(
            projection.instrument,
            MobileLiveActivityInstrumentDto::Refloat
        );
        assert_eq!(projection.speed.display_mm_per_s, Some(12_070));
        assert_eq!(
            projection.pwm.magnitude_permille,
            Some(i16::MIN.unsigned_abs())
        );
        assert_eq!(
            projection.battery.selected_source,
            MobileLiveActivityBatterySourceDto::Reported
        );
        assert_eq!(projection.battery.percent, Some(0));
        assert_eq!(
            projection.headroom.severity,
            MobileLiveActivityHeadroomSeverityDto::ReduceAcceleration
        );
        assert!(projection.headroom.reduce_acceleration);
    }

    #[test]
    fn non_balance_vesc_keeps_pwm_and_marks_headroom_not_applicable() {
        let mut input = base_input();
        input.identity_source = MobileLiveActivityIdentitySourceDto::ProductionDevice;
        input.display_kind = Some(MobileRideDisplayKindDto::StandardVesc);
        input.reduce_acceleration = true;

        let projection = mobile_project_live_activity_snapshot(input);
        assert_eq!(
            projection.instrument,
            MobileLiveActivityInstrumentDto::Unavailable
        );
        assert_eq!(
            projection.pwm.slot.state,
            MobileLiveActivityValueStateDto::Available
        );
        assert_eq!(projection.pwm.magnitude_permille, Some(540));
        assert_eq!(
            projection.headroom.slot.state,
            MobileLiveActivityValueStateDto::NotApplicable
        );
        assert_eq!(
            projection.headroom.severity,
            MobileLiveActivityHeadroomSeverityDto::NotApplicable
        );
        assert!(!projection.headroom.reduce_acceleration);
    }

    #[test]
    fn waiting_and_disconnected_snapshots_withhold_retained_telemetry() {
        let mut input = base_input();
        input.link_stage = MobileLinkStageDto::Connecting;
        input.battery_reported_percent = None;
        input.charge_phase = MobileLiveActivityChargePhaseDto::Stale;

        let projection = mobile_project_live_activity_snapshot(input);
        assert_eq!(
            projection.connection_state,
            MobileLiveActivityConnectionStateDto::WaitingForFirstTelemetry
        );
        assert_eq!(projection.speed.display_mm_per_s, None);
        assert_eq!(
            projection.battery.selected_source,
            MobileLiveActivityBatterySourceDto::None
        );
        assert_eq!(projection.battery.percent, None);
        assert_eq!(projection.pack_voltage.millivolts, None);
        assert_eq!(projection.pwm.magnitude_permille, None);
        assert_eq!(projection.temperature.millicelsius, None);
        assert_eq!(
            projection.headroom.severity,
            MobileLiveActivityHeadroomSeverityDto::Unavailable
        );
        assert_eq!(
            projection.charge_estimate.state,
            MobileLiveActivityValueStateDto::Unavailable
        );
        // App lifecycle fields stay available independently of link telemetry.
        assert_eq!(projection.duration.milliseconds, Some(65_000));
        assert_eq!(projection.distance.millimeters, Some(0));
    }

    #[test]
    fn stale_snapshot_preserves_values_as_stale_and_supports_estimated_battery() {
        let mut input = base_input();
        input.now_ms = Some(4_000);
        input.battery_reported_percent = None;
        input.charge_phase = MobileLiveActivityChargePhaseDto::Available;
        input.controller_temperature_millicelsius = Some(-5_000);
        input.motor_temperature_millicelsius = Some(0);
        input.battery_temperature_millicelsius = None;

        let projection = mobile_project_live_activity_snapshot(input);
        assert_eq!(
            projection.connection_state,
            MobileLiveActivityConnectionStateDto::Stale
        );
        assert_eq!(
            projection.session_status.state,
            MobileLiveActivityValueStateDto::Stale
        );
        assert_eq!(
            projection.speed.slot.state,
            MobileLiveActivityValueStateDto::Stale
        );
        assert_eq!(projection.speed.display_mm_per_s, Some(-12_070));
        assert_eq!(
            projection.battery.selected_source,
            MobileLiveActivityBatterySourceDto::Estimated
        );
        assert_eq!(
            projection.battery.slot.source,
            MobileLiveActivityValueSourceDto::DerivedTelemetry
        );
        assert_eq!(projection.battery.percent, Some(42));
        assert_eq!(projection.temperature.millicelsius, Some(0));
        assert_eq!(
            projection.charge_estimate.state,
            MobileLiveActivityValueStateDto::Stale
        );
    }

    #[test]
    fn charge_estimate_slot_hides_stale_estimate_when_disconnected() {
        use MobileLiveActivityChargePhaseDto as Phase;
        use MobileLiveActivityConnectionStateDto as Connection;
        use MobileLiveActivityValueStateDto as State;

        assert_eq!(
            mobile_live_activity_charge_estimate_slot(Phase::Stale, Connection::Disconnected).state,
            State::Unavailable
        );
        assert_eq!(
            mobile_live_activity_charge_estimate_slot(Phase::Stale, Connection::Connected).state,
            State::Stale
        );
        assert_eq!(
            mobile_live_activity_charge_estimate_slot(
                Phase::CollectingSamples,
                Connection::Connected
            )
            .state,
            State::Available
        );
        assert_eq!(
            mobile_live_activity_charge_estimate_slot(Phase::Failed, Connection::Connected).state,
            State::Unavailable
        );
    }

    #[test]
    fn presentation_controls_compact_bar_safety_footer_and_grid_roles() {
        use MobileLiveActivityHeadroomSeverityDto as Severity;
        use MobileLiveActivityIdentitySourceDto as Identity;
        use MobileLiveActivityInstrumentDto as Instrument;
        use MobileLiveActivityMetricRoleDto as Role;
        use MobileLiveActivityValueStateDto as State;

        let alert = mobile_live_activity_presentation(MobileLiveActivityPresentationInputDto {
            identity_source: Identity::ProductionDevice,
            instrument: Some(Instrument::Refloat),
            stored_headroom_severity: Some(Severity::ReduceAcceleration),
            has_pwm_progress: true,
            mode_state: State::Available,
            duration_state: State::Deferred,
            distance_state: State::Unavailable,
            charge_estimate_state: State::Stale,
        });
        assert!(alert.uses_balance_instruments);
        assert!(alert.shows_compact_pwm_bar);
        assert!(!alert.shows_secondary_safety_metrics);
        assert_eq!(alert.compact_trailing_role, Role::Headroom);
        assert!(alert.includes_headroom_in_minimal_summary);
        assert_eq!(
            alert.metric_grid_roles,
            vec![
                Role::Battery,
                Role::PackVoltage,
                Role::Pwm,
                Role::Mode,
                Role::ChargeEstimate,
            ]
        );

        let legacy_device =
            mobile_live_activity_presentation(MobileLiveActivityPresentationInputDto {
                identity_source: Identity::ProductionDevice,
                instrument: None,
                stored_headroom_severity: Some(Severity::ReduceAcceleration),
                has_pwm_progress: true,
                mode_state: State::Deferred,
                duration_state: State::Deferred,
                distance_state: State::Unavailable,
                charge_estimate_state: State::Unavailable,
            });
        assert!(!legacy_device.uses_balance_instruments);
        assert_eq!(
            legacy_device.effective_headroom_severity,
            Some(Severity::NotApplicable)
        );
        assert!(!legacy_device.shows_compact_pwm_bar);
        assert!(!legacy_device.shows_secondary_safety_metrics);
        assert_eq!(legacy_device.compact_trailing_role, Role::Battery);
        assert!(!legacy_device.includes_headroom_in_minimal_summary);
        assert_eq!(
            legacy_device.metric_grid_roles,
            vec![Role::Battery, Role::PackVoltage, Role::Pwm]
        );
    }

    #[test]
    fn progress_pwm_severity_stale_override_and_accessibility_rules() {
        use MobileLiveActivityProgressKindDto as Kind;
        use MobileLiveActivityPwmSeverityDto as PwmSeverity;
        use MobileLiveActivityValueStateDto as State;

        assert_eq!(
            mobile_live_activity_progress(
                Kind::Percent,
                Some("%".into()),
                State::Available,
                Some(1.2)
            ),
            Some(1.0)
        );
        assert_eq!(
            mobile_live_activity_progress(
                Kind::Percent,
                Some("%".into()),
                State::Stale,
                Some(-0.2)
            ),
            Some(0.0)
        );
        assert_eq!(
            mobile_live_activity_progress(
                Kind::Percent,
                Some("V".into()),
                State::Available,
                Some(0.5)
            ),
            None
        );
        assert_eq!(
            mobile_live_activity_progress(
                Kind::Speed,
                Some("km/h".into()),
                State::Available,
                Some(0.4)
            ),
            Some(0.4)
        );
        assert_eq!(
            mobile_live_activity_progress(
                Kind::Speed,
                Some("mph".into()),
                State::Available,
                Some(f64::NAN)
            ),
            Some(0.0)
        );
        assert_eq!(
            mobile_live_activity_progress(Kind::Speed, None, State::Available, Some(0.5)),
            None
        );

        assert_eq!(
            mobile_live_activity_pwm_severity(Some(0.80)),
            PwmSeverity::Nominal
        );
        assert_eq!(
            mobile_live_activity_pwm_severity(Some(0.801)),
            PwmSeverity::Critical
        );
        assert_eq!(
            mobile_live_activity_pwm_severity(Some(1.2)),
            PwmSeverity::Critical
        );
        assert_eq!(
            mobile_live_activity_pwm_severity(Some(-0.1)),
            PwmSeverity::Nominal
        );
        assert_eq!(
            mobile_live_activity_pwm_severity(None),
            PwmSeverity::Unavailable
        );
        assert_stale_override_and_accessibility_rules();
    }

    fn assert_stale_override_and_accessibility_rules() {
        use MobileLiveActivityConnectionStateDto as Connection;
        use MobileLiveActivityHeadroomSeverityDto as Severity;
        use MobileLiveActivityMetricRoleDto as Role;
        use MobileLiveActivityPwmSeverityDto as PwmSeverity;
        use MobileLiveActivityValueStateDto as State;
        assert_eq!(
            mobile_live_activity_pwm_severity(Some(f64::NAN)),
            PwmSeverity::Unavailable
        );

        assert_eq!(
            mobile_live_activity_stale_override_state(Connection::Connected, true),
            Some(Connection::Stale)
        );
        assert_eq!(
            mobile_live_activity_stale_override_state(Connection::Connected, false),
            None
        );
        assert_eq!(
            mobile_live_activity_stale_override_state(Connection::Disconnected, true),
            None
        );
        assert_eq!(
            mobile_live_activity_stale_value_state(State::Available),
            State::Stale
        );
        assert_eq!(
            mobile_live_activity_stale_value_state(State::Deferred),
            State::Deferred
        );

        assert!(mobile_live_activity_metric_is_repeated_in_safety_footer(
            Role::Headroom
        ));
        assert!(mobile_live_activity_metric_is_repeated_in_safety_footer(
            Role::Temperature
        ));
        assert!(!mobile_live_activity_metric_is_repeated_in_safety_footer(
            Role::Battery
        ));
        assert_eq!(
            mobile_live_activity_metric_accessibility_priority(
                Role::Headroom,
                Some(Severity::ReduceAcceleration)
            ),
            2.0
        );
        assert_eq!(
            mobile_live_activity_metric_accessibility_priority(
                Role::Headroom,
                Some(Severity::Nominal)
            ),
            0.0
        );
        assert_eq!(
            mobile_live_activity_metric_accessibility_priority(
                Role::Battery,
                Some(Severity::ReduceAcceleration)
            ),
            0.0
        );
    }
}
