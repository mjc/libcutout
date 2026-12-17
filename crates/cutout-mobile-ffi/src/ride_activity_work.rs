//! Bounded platform presentation ownership; recording lifecycle is reduced independently.

use cutout_application::ride_activity as application;

use crate::{
    MobileActivityProjectionStateDto, MobileRideSessionEffectDto, MobileRideSessionIdentityDto,
    MobileRideSessionInputDto, MobileRideSessionPhaseDto, MobileRideSessionSnapshotDto,
};

/// Retains a recovered start obligation when a newer native snapshot replaces its payload.
#[uniffi::export]
#[must_use]
pub fn ride_activity_pending_start_effect(
    snapshot: MobileRideSessionSnapshotDto,
) -> MobileRideSessionEffectDto {
    if application::pending_start(&observation(snapshot.clone())) {
        snapshot
            .identity
            .map_or(MobileRideSessionEffectDto::None, |identity| {
                MobileRideSessionEffectDto::StartActivity { identity }
            })
    } else {
        MobileRideSessionEffectDto::None
    }
}

/// Projects current lifecycle state without treating a background snapshot as fresh telemetry.
#[uniffi::export]
#[must_use]
pub fn ride_activity_background_projection_effect(
    snapshot: MobileRideSessionSnapshotDto,
) -> MobileRideSessionEffectDto {
    match application::background_projection(&observation(snapshot.clone())) {
        application::BackgroundProjection::Update => snapshot
            .identity
            .map_or(MobileRideSessionEffectDto::None, |identity| {
                MobileRideSessionEffectDto::UpdateActivity { identity }
            }),
        application::BackgroundProjection::Stale => snapshot
            .identity
            .map_or(MobileRideSessionEffectDto::None, |identity| {
                MobileRideSessionEffectDto::MarkActivityStale { identity }
            }),
        application::BackgroundProjection::None => MobileRideSessionEffectDto::None,
    }
}

/// Independent semantic effects that cannot be superseded by ordinary presentation.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileRideActivityLifecycleRequestDto {
    /// Entering the background requires a capture checkpoint.
    Background,
    /// Returning to the foreground updates app presence.
    Foreground,
    /// Ending a logical ride retains its identity cleanup.
    Terminal,
    /// Actual transport loss, independently ordered against received telemetry.
    TransportDisconnected { at_ms: u64 },
}

/// Native effects admitted by the Rust semantic request fence.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileRideActivityLifecycleAdmissionDto {
    /// Reduce the corresponding Rust lifecycle input.
    Reduce,
    /// Record scene presence and checkpoint capture before a ride identity exists.
    ReduceAndFlush,
    /// A newer foreground transition won, but the required checkpoint remains due.
    FlushOnly,
    /// A duplicate or an event from an earlier ride cannot affect this ride.
    Rejected,
}

/// Replays only newer actual telemetry, without reviving disconnected or terminal rides.
#[uniffi::export]
#[must_use]
#[allow(clippy::needless_pass_by_value)] // UniFFI exports owned boundary records.
pub fn ride_activity_admitted_telemetry_input(
    snapshot: MobileRideSessionSnapshotDto,
    telemetry_at_ms: u64,
) -> Option<MobileRideSessionInputDto> {
    application::admits_telemetry(&observation(snapshot), telemetry_at_ms).then_some(
        MobileRideSessionInputDto::TelemetryObserved {
            at_ms: telemetry_at_ms,
        },
    )
}

/// Keeps a startup marker until the lifecycle has explicitly ended.
#[uniffi::export]
#[must_use]
#[allow(clippy::needless_pass_by_value)] // UniFFI exports owned boundary records.
pub fn ride_activity_may_clear_marker(snapshot: MobileRideSessionSnapshotDto) -> bool {
    application::may_clear_marker(&observation(snapshot))
}

/// One platform operation admitted by Rust. Apple snapshot payloads remain native-owned.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileRideActivityWorkDto {
    /// Replaceable presentation of the latest requested ride snapshot.
    Presentation { request_id: u64 },
    /// Required cleanup of the exact Rust-issued ride identity.
    Terminal {
        request_id: u64,
        effect: MobileRideSessionEffectDto,
        stale_after_ms: u64,
    },
}

/// Native dispatch effect for an admitted request.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileRideActivityWorkAdmissionDto {
    /// This caller owns the sole platform worker until matching completion.
    Run { work: MobileRideActivityWorkDto },
    /// No caller waits; retain only the latest native presentation payload.
    Queued { replaced_request_id: Option<u64> },
    /// An old request or nonterminal effect cannot enter this queue.
    Rejected,
}

/// Constant-size queue readback for dispatch and behavioral diagnostics.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileRideActivityWorkSnapshotDto {
    /// Request currently owning the platform worker.
    pub in_flight_request_id: Option<u64>,
    /// Latest native snapshot awaiting the worker.
    pub pending_presentation_request_id: Option<u64>,
    /// Fixed identity cleanup awaiting the worker.
    pub pending_terminal_request_id: Option<u64>,
}

type ApplicationQueue = application::ActivityWorkQueue<
    MobileRideSessionIdentityDto,
    crate::MobileRideSessionEndReasonDto,
>;

impl application::ActivityIdentity for MobileRideSessionIdentityDto {
    fn platform_identifier(&self) -> &str {
        &self.platform_identifier
    }
}

fn observation(
    snapshot: MobileRideSessionSnapshotDto,
) -> application::ActivityObservation<MobileRideSessionIdentityDto> {
    application::ActivityObservation {
        identity: snapshot.identity,
        phase: match snapshot.phase {
            MobileRideSessionPhaseDto::Idle => application::RidePhase::Idle,
            MobileRideSessionPhaseDto::Starting => application::RidePhase::Starting,
            MobileRideSessionPhaseDto::Active => application::RidePhase::Active,
            MobileRideSessionPhaseDto::Reconnecting => application::RidePhase::Reconnecting,
            MobileRideSessionPhaseDto::Stale => application::RidePhase::Stale,
            MobileRideSessionPhaseDto::Ending { .. } => application::RidePhase::Ending,
            MobileRideSessionPhaseDto::Ended { .. } => application::RidePhase::Ended,
        },
        projection: match snapshot.activity {
            MobileActivityProjectionStateDto::Starting => application::ProjectionState::Starting,
            MobileActivityProjectionStateDto::Active { .. } => application::ProjectionState::Active,
            MobileActivityProjectionStateDto::Stale { .. } => application::ProjectionState::Stale,
            _ => application::ProjectionState::Other,
        },
        last_telemetry_at_ms: snapshot.last_telemetry_at_ms,
    }
}

impl
    From<
        application::ActivityWork<
            MobileRideSessionIdentityDto,
            crate::MobileRideSessionEndReasonDto,
        >,
    > for MobileRideActivityWorkDto
{
    fn from(
        work: application::ActivityWork<
            MobileRideSessionIdentityDto,
            crate::MobileRideSessionEndReasonDto,
        >,
    ) -> Self {
        match work {
            application::ActivityWork::Presentation { request_id } => {
                Self::Presentation { request_id }
            }
            application::ActivityWork::Terminal {
                request_id,
                effect,
                stale_after_ms,
            } => Self::Terminal {
                request_id,
                effect: MobileRideSessionEffectDto::EndActivity {
                    identity: effect.identity,
                    reason: effect.reason,
                },
                stale_after_ms,
            },
        }
    }
}

impl
    From<
        application::ActivityWorkAdmission<
            MobileRideSessionIdentityDto,
            crate::MobileRideSessionEndReasonDto,
        >,
    > for MobileRideActivityWorkAdmissionDto
{
    fn from(
        value: application::ActivityWorkAdmission<
            MobileRideSessionIdentityDto,
            crate::MobileRideSessionEndReasonDto,
        >,
    ) -> Self {
        match value {
            application::ActivityWorkAdmission::Run { work } => Self::Run { work: work.into() },
            application::ActivityWorkAdmission::Queued {
                replaced_request_id,
            } => Self::Queued {
                replaced_request_id,
            },
            application::ActivityWorkAdmission::Rejected => Self::Rejected,
        }
    }
}

/// Bounded application work, adapted to native request and effect records.
#[derive(Debug, Default, uniffi::Object)]
pub struct MobileRideActivityWorkQueue {
    inner: ApplicationQueue,
}

#[uniffi::export]
impl MobileRideActivityWorkQueue {
    #[uniffi::constructor]
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn accept_request(&self, request_id: u64) -> bool {
        self.inner.accept_request(request_id)
    }

    pub fn accept_presentation_request(
        &self,
        request_id: u64,
        platform_identifier: String,
        snapshot: MobileRideSessionSnapshotDto,
        telemetry_at_ms: u64,
    ) -> bool {
        self.inner.accept_presentation_request(
            request_id,
            platform_identifier,
            observation(snapshot),
            telemetry_at_ms,
        )
    }

    pub fn note_session_start(&self, request_id: u64, identity: MobileRideSessionIdentityDto) {
        self.inner.note_session_start(request_id, identity);
    }

    #[must_use]
    pub fn accept_lifecycle_request(
        &self,
        request_id: u64,
        kind: MobileRideActivityLifecycleRequestDto,
        snapshot: MobileRideSessionSnapshotDto,
    ) -> MobileRideActivityLifecycleAdmissionDto {
        let kind = match kind {
            MobileRideActivityLifecycleRequestDto::Background => {
                application::LifecycleRequest::Background
            }
            MobileRideActivityLifecycleRequestDto::Foreground => {
                application::LifecycleRequest::Foreground
            }
            MobileRideActivityLifecycleRequestDto::Terminal => {
                application::LifecycleRequest::Terminal
            }
            MobileRideActivityLifecycleRequestDto::TransportDisconnected { at_ms } => {
                application::LifecycleRequest::TransportDisconnected { at_ms }
            }
        };
        match self
            .inner
            .accept_lifecycle_request(request_id, kind, observation(snapshot))
        {
            application::LifecycleAdmission::Reduce => {
                MobileRideActivityLifecycleAdmissionDto::Reduce
            }
            application::LifecycleAdmission::ReduceAndFlush => {
                MobileRideActivityLifecycleAdmissionDto::ReduceAndFlush
            }
            application::LifecycleAdmission::FlushOnly => {
                MobileRideActivityLifecycleAdmissionDto::FlushOnly
            }
            application::LifecycleAdmission::Rejected => {
                MobileRideActivityLifecycleAdmissionDto::Rejected
            }
        }
    }

    #[must_use]
    pub fn enqueue_lifecycle_projection(
        &self,
        request_id: u64,
    ) -> MobileRideActivityWorkAdmissionDto {
        self.inner.enqueue_lifecycle_projection(request_id).into()
    }

    #[must_use]
    pub fn presentation_requires_renewal(&self, telemetry_at_ms: u64, stale_after_ms: u64) -> bool {
        self.inner
            .presentation_requires_renewal(telemetry_at_ms, stale_after_ms)
    }

    pub fn presentation_updated(&self, telemetry_at_ms: u64) {
        self.inner.presentation_updated(telemetry_at_ms);
    }

    #[must_use]
    pub fn enqueue_presentation(&self, request_id: u64) -> MobileRideActivityWorkAdmissionDto {
        self.inner.enqueue_presentation(request_id).into()
    }

    #[must_use]
    pub fn enqueue_terminal(
        &self,
        request_id: u64,
        effect: MobileRideSessionEffectDto,
        stale_after_ms: u64,
    ) -> MobileRideActivityWorkAdmissionDto {
        let MobileRideSessionEffectDto::EndActivity { identity, reason } = effect else {
            return MobileRideActivityWorkAdmissionDto::Rejected;
        };
        self.inner
            .enqueue_terminal(
                request_id,
                application::TerminalEffect { identity, reason },
                stale_after_ms,
            )
            .into()
    }

    #[must_use]
    pub fn finish_work(&self, request_id: u64) -> Option<MobileRideActivityWorkDto> {
        self.inner.finish_work(request_id).map(Into::into)
    }

    #[must_use]
    pub fn snapshot(&self) -> MobileRideActivityWorkSnapshotDto {
        let snapshot = self.inner.snapshot();
        MobileRideActivityWorkSnapshotDto {
            in_flight_request_id: snapshot.in_flight_request_id,
            pending_presentation_request_id: snapshot.pending_presentation_request_id,
            pending_terminal_request_id: snapshot.pending_terminal_request_id,
        }
    }
}

/// Unit selected with the rounded display number.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileRideDisplayUnitDto {
    /// Statute miles per hour.
    MilesPerHour,
    /// Statute miles.
    Miles,
    /// Kilowatts.
    Kilowatts,
    /// Percent produced by truncating permille by ten.
    Percent,
    /// Kilometres per hour.
    KilometresPerHour,
    /// Kilometres.
    Kilometres,
}

/// Rounded ride quantity. Platforms show `text` and may localize `unit`.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct MobileRideQuantityDisplayDto {
    /// Canonical decimal text, including the sign and a `.` decimal point.
    pub text: String,
    /// Signed integer of the last displayed digit.
    pub scaled: i64,
    /// Digits after the decimal point.
    pub fraction_digits: u8,
    /// Unit already applied to `text` and `scaled`.
    pub unit: MobileRideDisplayUnitDto,
}

/// Unit selected for extended ride and telemetry display quantities.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileRideTelemetryDisplayUnitDto {
    /// Watt-hours.
    WattHours,
    /// Feet.
    Feet,
    /// Metres.
    Metres,
    /// Watts.
    Watts,
    /// Kilowatts.
    Kilowatts,
    /// Volts.
    Volts,
    /// Amperes.
    Amps,
    /// Degrees Celsius.
    DegreesCelsius,
    /// Degrees of angle.
    Degrees,
    /// Standard gravity (`g`).
    GravityG,
    /// Watt-hours per mile.
    WattHoursPerMile,
    /// Watt-hours per kilometre.
    WattHoursPerKilometre,
}

/// Rounded telemetry or analytics quantity with its canonical unit symbol.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileRideTelemetryDisplayDto {
    /// Canonical decimal text, including sign and a `.` decimal point.
    pub text: String,
    /// Canonical unit symbol corresponding to `unit`.
    pub unit_symbol: String,
    /// Signed integer of the last displayed digit.
    pub scaled: i64,
    /// Digits after the decimal point. Zero means `text` is an integer.
    pub fraction_digits: u8,
    /// Typed unit already applied to `text` and `scaled`.
    pub unit: MobileRideTelemetryDisplayUnitDto,
}

/// One displayed pack current. A pack index is present only for paired values.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct MobileDisplayedPackCurrentDto {
    /// One-based pack index. Absent for the legacy pack current.
    pub pack_index: Option<u8>,
    /// Physical current, including a measured zero.
    pub current: crate::BatteryCurrent,
}

fn quantity_dto(value: cutout_core::RideQuantityDisplay) -> MobileRideQuantityDisplayDto {
    let unit = match value.unit {
        cutout_core::RideDisplayUnit::MilesPerHour => MobileRideDisplayUnitDto::MilesPerHour,
        cutout_core::RideDisplayUnit::Miles => MobileRideDisplayUnitDto::Miles,
        cutout_core::RideDisplayUnit::Kilowatts => MobileRideDisplayUnitDto::Kilowatts,
        cutout_core::RideDisplayUnit::Percent => MobileRideDisplayUnitDto::Percent,
        cutout_core::RideDisplayUnit::KilometresPerHour => {
            MobileRideDisplayUnitDto::KilometresPerHour
        }
        cutout_core::RideDisplayUnit::Kilometres => MobileRideDisplayUnitDto::Kilometres,
    };
    MobileRideQuantityDisplayDto {
        text: value.text,
        scaled: value.scaled,
        fraction_digits: value.fraction_digits,
        unit,
    }
}

/// Speed in miles per hour, one fractional digit, from millimetres per second.
#[must_use]
#[uniffi::export]
pub fn ride_speed_display(millimetres_per_second: i64) -> MobileRideQuantityDisplayDto {
    quantity_dto(cutout_core::ride_speed_display(millimetres_per_second))
}

/// Distance in miles, one fractional digit, from millimetres.
#[must_use]
#[uniffi::export]
pub fn ride_distance_display(millimetres: i64) -> MobileRideQuantityDisplayDto {
    quantity_dto(cutout_core::ride_distance_display(millimetres))
}

/// Speed in the vehicle's selected Ride units, from millimetres per second.
#[must_use]
#[uniffi::export]
pub fn ride_speed_display_for_units(
    millimetres_per_second: i64,
    use_metric_units: bool,
) -> MobileRideQuantityDisplayDto {
    quantity_dto(cutout_core::ride_speed_display_for_units(
        millimetres_per_second,
        use_metric_units,
    ))
}

/// Distance in the vehicle's selected Ride units, from millimetres.
#[must_use]
#[uniffi::export]
pub fn ride_distance_display_for_units(
    millimetres: i64,
    use_metric_units: bool,
) -> MobileRideQuantityDisplayDto {
    quantity_dto(cutout_core::ride_distance_display_for_units(
        millimetres,
        use_metric_units,
    ))
}

/// Power in kilowatts. Two fractional digits below one kilowatt, otherwise one.
#[must_use]
#[uniffi::export]
pub fn ride_power_display(milliwatts: i64) -> MobileRideQuantityDisplayDto {
    quantity_dto(cutout_core::ride_power_display(milliwatts))
}

/// Percent label for permille, using truncating division by ten.
#[must_use]
#[uniffi::export]
pub fn ride_permille_percent_label(permille: i64) -> MobileRideQuantityDisplayDto {
    quantity_dto(cutout_core::ride_permille_percent_label(permille))
}

/// Duration from whole seconds: `m:ss` under one hour and `h:mm:ss` from one hour.
#[must_use]
#[uniffi::export]
pub fn ride_duration_text(milliseconds: u64) -> String {
    cutout_core::ride_duration_text(milliseconds)
}

fn telemetry_display_dto(
    value: cutout_core::RideTelemetryDisplay,
) -> MobileRideTelemetryDisplayDto {
    let unit = match value.unit {
        cutout_core::RideTelemetryDisplayUnit::WattHours => {
            MobileRideTelemetryDisplayUnitDto::WattHours
        }
        cutout_core::RideTelemetryDisplayUnit::Feet => MobileRideTelemetryDisplayUnitDto::Feet,
        cutout_core::RideTelemetryDisplayUnit::Metres => MobileRideTelemetryDisplayUnitDto::Metres,
        cutout_core::RideTelemetryDisplayUnit::Watts => MobileRideTelemetryDisplayUnitDto::Watts,
        cutout_core::RideTelemetryDisplayUnit::Kilowatts => {
            MobileRideTelemetryDisplayUnitDto::Kilowatts
        }
        cutout_core::RideTelemetryDisplayUnit::Volts => MobileRideTelemetryDisplayUnitDto::Volts,
        cutout_core::RideTelemetryDisplayUnit::Amps => MobileRideTelemetryDisplayUnitDto::Amps,
        cutout_core::RideTelemetryDisplayUnit::DegreesCelsius => {
            MobileRideTelemetryDisplayUnitDto::DegreesCelsius
        }
        cutout_core::RideTelemetryDisplayUnit::Degrees => {
            MobileRideTelemetryDisplayUnitDto::Degrees
        }
        cutout_core::RideTelemetryDisplayUnit::GravityG => {
            MobileRideTelemetryDisplayUnitDto::GravityG
        }
        cutout_core::RideTelemetryDisplayUnit::WattHoursPerMile => {
            MobileRideTelemetryDisplayUnitDto::WattHoursPerMile
        }
        cutout_core::RideTelemetryDisplayUnit::WattHoursPerKilometre => {
            MobileRideTelemetryDisplayUnitDto::WattHoursPerKilometre
        }
    };
    MobileRideTelemetryDisplayDto {
        text: value.text,
        unit_symbol: value.unit_symbol.to_owned(),
        scaled: value.scaled,
        fraction_digits: value.fraction_digits,
        unit,
    }
}

/// Unsigned energy in watt-hours with one fractional digit, from microwatt-hours.
#[must_use]
#[uniffi::export]
pub fn ride_energy_wh_display(microwatt_hours: u64) -> MobileRideTelemetryDisplayDto {
    telemetry_display_dto(cutout_core::ride_energy_wh_display(microwatt_hours))
}

/// Signed energy delta in watt-hours with one fractional digit (`+`, `-`, or `0.0`), without
/// overflowing `i64::MIN`.
#[must_use]
#[uniffi::export]
pub fn ride_signed_energy_wh_display(microwatt_hours: i64) -> MobileRideTelemetryDisplayDto {
    telemetry_display_dto(cutout_core::ride_signed_energy_wh_display(microwatt_hours))
}

/// Elevation in whole feet or whole metres from millimetres.
#[must_use]
#[uniffi::export]
pub fn ride_elevation_display_for_units(
    millimetres: u64,
    use_metric_units: bool,
) -> MobileRideTelemetryDisplayDto {
    telemetry_display_dto(cutout_core::ride_elevation_display_for_units(
        millimetres,
        use_metric_units,
    ))
}

/// Horizon power flow formatting: whole watts below 1 kW (`< 1_000_000 mW`) and two-decimal
/// kilowatts at or above 1 kW, using the Horizon minus sign (`−`) for negative rounded values.
#[must_use]
#[uniffi::export]
pub fn ride_horizon_power_flow_display(milliwatts: i64) -> MobileRideTelemetryDisplayDto {
    telemetry_display_dto(cutout_core::ride_horizon_power_flow_display(milliwatts))
}

/// Voltage in volts with one fractional digit, from millivolts.
#[must_use]
#[uniffi::export]
pub fn ride_voltage_display(millivolts: i32) -> MobileRideTelemetryDisplayDto {
    telemetry_display_dto(cutout_core::ride_voltage_display(millivolts))
}

/// Current in amperes with one fractional digit, from milliamperes.
#[must_use]
#[uniffi::export]
pub fn ride_current_display(milliamps: i32) -> MobileRideTelemetryDisplayDto {
    telemetry_display_dto(cutout_core::ride_current_display(milliamps))
}

/// Temperature in whole degrees Celsius, from millicelsius.
#[must_use]
#[uniffi::export]
pub fn ride_temperature_display(millicelsius: i32) -> MobileRideTelemetryDisplayDto {
    telemetry_display_dto(cutout_core::ride_temperature_display(millicelsius))
}

/// Angle in degrees with one fractional digit, from millidegrees.
#[must_use]
#[uniffi::export]
pub fn ride_angle_display(millidegrees: i32) -> MobileRideTelemetryDisplayDto {
    telemetry_display_dto(cutout_core::ride_angle_display(millidegrees))
}

/// Acceleration in `g` with two fractional digits, from milli-g.
#[must_use]
#[uniffi::export]
pub fn ride_accel_g_display(milli_g: i32) -> MobileRideTelemetryDisplayDto {
    telemetry_display_dto(cutout_core::ride_accel_g_display(milli_g))
}

/// Efficiency in watt-hours per mile or kilometre with one fractional digit, from tenths.
#[must_use]
#[uniffi::export]
pub fn ride_efficiency_display_for_units(
    wh_per_mile_tenths: u32,
    wh_per_km_tenths: u32,
    use_metric_units: bool,
) -> MobileRideTelemetryDisplayDto {
    telemetry_display_dto(cutout_core::ride_efficiency_display_for_units(
        wh_per_mile_tenths,
        wh_per_km_tenths,
        use_metric_units,
    ))
}

/// Telemetry is fresh only inside the shared two-second receipt window.
#[must_use]
#[uniffi::export]
pub fn telemetry_sample_is_fresh(observed_at_ms: Option<u64>, now_ms: u64) -> bool {
    application::telemetry_sample_is_fresh(observed_at_ms, now_ms)
}

/// Dashboard recording statistics are for this connection only when the vehicle ids match.
#[must_use]
#[uniffi::export]
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI string inputs are owned"
)]
pub fn recording_matches_connected_vehicle(
    associated_vehicle: Option<String>,
    connected_platform_id: String,
) -> bool {
    application::recording_matches_connected_vehicle(
        associated_vehicle.as_deref(),
        &connected_platform_id,
    )
}

/// Publish when the current ride is absent, the ride id changed, or the revision is not older.
#[must_use]
#[uniffi::export]
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI string inputs are owned"
)]
pub fn should_publish_ride_snapshot(
    current_ride: Option<String>,
    incoming_ride: String,
    current_revision: u64,
    incoming_revision: u64,
) -> bool {
    application::should_publish_ride_snapshot(
        current_ride.as_deref(),
        &incoming_ride,
        current_revision,
        incoming_revision,
    )
}

/// Freshness window passed to the charge estimator, in milliseconds.
#[must_use]
#[uniffi::export]
pub fn charge_estimate_freshness_milliseconds() -> u64 {
    cutout_application::charging::estimate::CHARGE_ESTIMATE_FRESHNESS_MILLISECONDS
}

/// Live Activity PWM usage is critical only above 800 permille.
#[must_use]
#[uniffi::export]
pub fn live_activity_pwm_is_critical(usage_permille: u16) -> bool {
    cutout_core::live_activity_pwm_is_critical(usage_permille)
}

/// Permille boundary used by [`live_activity_pwm_is_critical`]. Exactly this value is nominal.
#[must_use]
#[uniffi::export]
pub fn live_activity_pwm_critical_permille() -> u16 {
    cutout_core::LIVE_ACTIVITY_PWM_CRITICAL_PERMILLE
}

/// Paired pack currents when any exist; otherwise the legacy current.
#[must_use]
#[uniffi::export]
pub fn displayed_pack_currents(
    pack_0: Option<crate::BatteryCurrent>,
    pack_1: Option<crate::BatteryCurrent>,
    legacy: Option<crate::BatteryCurrent>,
) -> Vec<MobileDisplayedPackCurrentDto> {
    cutout_core::displayed_pack_currents(
        pack_0.map(cutout_core::BatteryCurrent::from),
        pack_1.map(cutout_core::BatteryCurrent::from),
        legacy.map(cutout_core::BatteryCurrent::from),
    )
    .into_iter()
    .map(|reading| MobileDisplayedPackCurrentDto {
        pack_index: reading.pack_index,
        current: reading.current.into(),
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MobileRideSessionEndReasonDto;

    fn terminal() -> MobileRideSessionEffectDto {
        MobileRideSessionEffectDto::EndActivity {
            identity: MobileRideSessionIdentityDto {
                platform_identifier: "wheel".into(),
                session_id: "00000000-0000-0000-0000-000000000001".into(),
            },
            reason: MobileRideSessionEndReasonDto::UserDisconnect,
        }
    }

    fn started_queue() -> (MobileRideActivityWorkQueue, MobileRideSessionSnapshotDto) {
        let queue = MobileRideActivityWorkQueue::new();
        let source = crate::CutoutSessionStateHandle::new();
        assert!(queue.accept_presentation_request(
            1,
            "wheel".into(),
            source.ride_session_snapshot(),
            0
        ));
        let snapshot = source
            .reduce_ride_session(MobileRideSessionInputDto::Start {
                platform_identifier: "wheel".into(),
            })
            .expect("start")
            .snapshot;
        queue.note_session_start(1, snapshot.identity.clone().expect("identity"));
        (queue, snapshot)
    }

    #[test]
    fn newer_same_ride_presentation_cannot_discard_background_or_terminal() {
        for kind in [
            MobileRideActivityLifecycleRequestDto::Background,
            MobileRideActivityLifecycleRequestDto::Terminal,
        ] {
            let (queue, snapshot) = started_queue();
            assert!(queue.accept_presentation_request(3, "wheel".into(), snapshot.clone(), 0));
            assert_eq!(
                queue.accept_lifecycle_request(2, kind, snapshot),
                MobileRideActivityLifecycleAdmissionDto::Reduce
            );
            if kind == MobileRideActivityLifecycleRequestDto::Terminal {
                assert!(matches!(
                    queue.enqueue_terminal(2, terminal(), 2_000),
                    MobileRideActivityWorkAdmissionDto::Run { .. }
                ));
            }
        }
    }

    #[test]
    fn late_background_checkpoint_survives_foreground_without_reverting_presence() {
        let (queue, snapshot) = started_queue();
        assert_eq!(
            queue.accept_lifecycle_request(
                3,
                MobileRideActivityLifecycleRequestDto::Foreground,
                snapshot.clone()
            ),
            MobileRideActivityLifecycleAdmissionDto::Reduce
        );
        assert_eq!(
            queue.accept_lifecycle_request(
                2,
                MobileRideActivityLifecycleRequestDto::Background,
                snapshot.clone()
            ),
            MobileRideActivityLifecycleAdmissionDto::FlushOnly
        );
        assert_eq!(
            queue.accept_lifecycle_request(
                2,
                MobileRideActivityLifecycleRequestDto::Background,
                snapshot
            ),
            MobileRideActivityLifecycleAdmissionDto::Rejected
        );
    }

    #[test]
    fn old_terminal_cannot_end_distinct_platform_intent_or_new_same_platform_uuid() {
        let (queue, snapshot) = started_queue();
        assert!(queue.accept_presentation_request(3, "another-wheel".into(), snapshot.clone(), 0));
        assert_eq!(
            queue.accept_lifecycle_request(
                2,
                MobileRideActivityLifecycleRequestDto::Terminal,
                snapshot.clone()
            ),
            MobileRideActivityLifecycleAdmissionDto::Rejected
        );
        let (queue, snapshot) = started_queue();
        let mut identity = snapshot.identity.clone().expect("identity");
        identity.session_id = "00000000-0000-0000-0000-000000000002".into();
        queue.note_session_start(3, identity);
        assert_eq!(
            queue.accept_lifecycle_request(
                2,
                MobileRideActivityLifecycleRequestDto::Terminal,
                snapshot
            ),
            MobileRideActivityLifecycleAdmissionDto::Rejected
        );
    }

    #[test]
    fn scene_can_replay_newer_actual_receipt_but_never_old_or_disconnected_data() {
        let (_, mut snapshot) = started_queue();
        snapshot.phase = MobileRideSessionPhaseDto::Stale;
        snapshot.last_telemetry_at_ms = Some(1_000);
        assert!(matches!(
            ride_activity_admitted_telemetry_input(snapshot.clone(), 2_000),
            Some(MobileRideSessionInputDto::TelemetryObserved { at_ms: 2_000 })
        ));
        assert!(ride_activity_admitted_telemetry_input(snapshot.clone(), 1_000).is_none());
        snapshot.phase = MobileRideSessionPhaseDto::Reconnecting;
        assert!(ride_activity_admitted_telemetry_input(snapshot, 2_000).is_none());
    }

    #[test]
    fn background_before_first_presentation_checkpoints_without_discarding_start() {
        let queue = MobileRideActivityWorkQueue::new();
        let source = crate::CutoutSessionStateHandle::new();
        let idle = source.ride_session_snapshot();
        assert_eq!(
            queue.accept_lifecycle_request(
                2,
                MobileRideActivityLifecycleRequestDto::Background,
                idle.clone()
            ),
            MobileRideActivityLifecycleAdmissionDto::ReduceAndFlush
        );
        assert!(queue.accept_presentation_request(1, "wheel".into(), idle, 90));
        assert!(matches!(
            queue.enqueue_presentation(1),
            MobileRideActivityWorkAdmissionDto::Run { .. }
        ));
    }

    #[test]
    fn startup_scene_presence_survives_start_and_recovery_but_explicit_stop_is_terminal() {
        let source = crate::CutoutSessionStateHandle::new();
        let idle = source.ride_session_snapshot();
        assert!(!ride_activity_may_clear_marker(idle));
        let background = source
            .reduce_ride_session(MobileRideSessionInputDto::AppBackgrounded)
            .expect("background");
        assert_eq!(
            background.snapshot.app_presence,
            crate::MobileRideSessionAppPresenceDto::Background
        );
        let started = source
            .reduce_ride_session(MobileRideSessionInputDto::Start {
                platform_identifier: "wheel".into(),
            })
            .expect("start");
        assert_eq!(
            started.snapshot.app_presence,
            crate::MobileRideSessionAppPresenceDto::Background
        );
        let marker = source
            .export_ride_session_marker()
            .expect("export")
            .expect("marker");
        let restored = crate::CutoutSessionStateHandle::new();
        let _ = restored
            .reduce_ride_session(MobileRideSessionInputDto::AppBackgrounded)
            .expect("background");
        let recovery = restored
            .recover_ride_session_marker(marker, Some("wheel".into()))
            .expect("recover");
        assert_eq!(
            recovery.snapshot.app_presence,
            crate::MobileRideSessionAppPresenceDto::Background
        );
        let empty = crate::CutoutSessionStateHandle::new();
        let stopped = empty
            .reduce_ride_session(MobileRideSessionInputDto::UserStopped)
            .expect("stop");
        assert_eq!(
            stopped.snapshot.phase,
            MobileRideSessionPhaseDto::Ended {
                reason: MobileRideSessionEndReasonDto::UserStop
            }
        );
        assert!(ride_activity_may_clear_marker(stopped.snapshot));
        let queue = MobileRideActivityWorkQueue::new();
        assert_eq!(
            queue.accept_lifecycle_request(
                2,
                MobileRideActivityLifecycleRequestDto::Terminal,
                empty.ride_session_snapshot()
            ),
            MobileRideActivityLifecycleAdmissionDto::Reduce
        );
        assert!(!queue.accept_request(1));
    }

    #[test]
    fn actual_disconnect_survives_newer_old_data_and_prunes_queued_presentation() {
        let (queue, snapshot) = started_queue();
        let _ = queue.enqueue_presentation(1);
        assert!(queue.accept_presentation_request(3, "wheel".into(), snapshot.clone(), 90));
        let _ = queue.enqueue_presentation(3);
        assert_eq!(
            queue.accept_lifecycle_request(
                2,
                MobileRideActivityLifecycleRequestDto::TransportDisconnected { at_ms: 100 },
                snapshot
            ),
            MobileRideActivityLifecycleAdmissionDto::Reduce
        );
        assert_eq!(queue.snapshot().pending_presentation_request_id, None);
        assert!(queue.finish_work(1).is_none());
    }

    #[test]
    fn only_actual_newer_receipt_supersedes_disconnection_and_allows_reconnect() {
        let (queue, snapshot) = started_queue();
        assert!(queue.accept_presentation_request(3, "wheel".into(), snapshot.clone(), 200));
        assert_eq!(
            queue.accept_lifecycle_request(
                2,
                MobileRideActivityLifecycleRequestDto::TransportDisconnected { at_ms: 100 },
                snapshot.clone()
            ),
            MobileRideActivityLifecycleAdmissionDto::Rejected
        );
        assert_eq!(
            queue.accept_lifecycle_request(
                4,
                MobileRideActivityLifecycleRequestDto::TransportDisconnected { at_ms: 300 },
                snapshot.clone()
            ),
            MobileRideActivityLifecycleAdmissionDto::Reduce
        );
        let mut reconnecting = snapshot;
        reconnecting.phase = MobileRideSessionPhaseDto::Reconnecting;
        assert!(!queue.accept_presentation_request(5, "wheel".into(), reconnecting.clone(), 200));
        assert!(queue.accept_presentation_request(6, "wheel".into(), reconnecting, 400));
    }

    #[test]
    fn uninitialized_terminal_admission_still_owns_orphan_platform_cleanup() {
        let queue = MobileRideActivityWorkQueue::new();
        let source = crate::CutoutSessionStateHandle::new();
        assert_eq!(
            queue.accept_lifecycle_request(
                2,
                MobileRideActivityLifecycleRequestDto::Terminal,
                source.ride_session_snapshot()
            ),
            MobileRideActivityLifecycleAdmissionDto::Reduce
        );
        assert!(matches!(
            queue.enqueue_presentation(2),
            MobileRideActivityWorkAdmissionDto::Run { .. }
        ));
        assert!(!queue.accept_request(1));
    }

    #[test]
    fn late_background_before_ride_initialization_still_checkpoints_without_reverting_scene() {
        let queue = MobileRideActivityWorkQueue::new();
        let source = crate::CutoutSessionStateHandle::new();
        let idle = source.ride_session_snapshot();
        assert_eq!(
            queue.accept_lifecycle_request(
                3,
                MobileRideActivityLifecycleRequestDto::Foreground,
                idle.clone()
            ),
            MobileRideActivityLifecycleAdmissionDto::Reduce
        );
        assert_eq!(
            queue.accept_lifecycle_request(
                2,
                MobileRideActivityLifecycleRequestDto::Background,
                idle
            ),
            MobileRideActivityLifecycleAdmissionDto::FlushOnly
        );
        assert!(queue.accept_request(1));
    }

    #[test]
    fn replacement_of_pending_same_wheel_start_does_not_fence_earlier_lifecycle() {
        for kind in [
            MobileRideActivityLifecycleRequestDto::Terminal,
            MobileRideActivityLifecycleRequestDto::TransportDisconnected { at_ms: 100 },
        ] {
            let queue = MobileRideActivityWorkQueue::new();
            let source = crate::CutoutSessionStateHandle::new();
            let idle = source.ride_session_snapshot();
            assert!(queue.accept_presentation_request(1, "wheel".into(), idle.clone(), 90));
            assert!(queue.accept_presentation_request(3, "wheel".into(), idle.clone(), 90));
            assert_eq!(
                queue.accept_lifecycle_request(2, kind, idle),
                MobileRideActivityLifecycleAdmissionDto::Reduce
            );
        }
        let queue = MobileRideActivityWorkQueue::new();
        let source = crate::CutoutSessionStateHandle::new();
        let idle = source.ride_session_snapshot();
        assert!(queue.accept_presentation_request(1, "wheel".into(), idle.clone(), 90));
        assert!(queue.accept_presentation_request(3, "wheel".into(), idle, 90));
        let started = source
            .reduce_ride_session(MobileRideSessionInputDto::Start {
                platform_identifier: "wheel".into(),
            })
            .expect("start");
        queue.note_session_start(3, started.snapshot.identity.clone().expect("identity"));
        assert_eq!(
            queue.accept_lifecycle_request(
                2,
                MobileRideActivityLifecycleRequestDto::Terminal,
                started.snapshot
            ),
            MobileRideActivityLifecycleAdmissionDto::Reduce
        );
    }

    #[test]
    fn stalled_worker_retains_only_latest_presentation_and_releases_ownership_once() {
        let queue = MobileRideActivityWorkQueue::new();
        assert!(queue.accept_request(1));
        assert!(matches!(
            queue.enqueue_presentation(1),
            MobileRideActivityWorkAdmissionDto::Run { .. }
        ));
        for request_id in 2..=2_000 {
            assert!(queue.accept_request(request_id));
            assert!(matches!(
                queue.enqueue_presentation(request_id),
                MobileRideActivityWorkAdmissionDto::Queued { .. }
            ));
        }
        assert_eq!(queue.snapshot().in_flight_request_id, Some(1));
        assert_eq!(
            queue.snapshot().pending_presentation_request_id,
            Some(2_000)
        );
        assert_eq!(
            queue.finish_work(1),
            Some(MobileRideActivityWorkDto::Presentation { request_id: 2_000 })
        );
        assert!(queue.finish_work(1).is_none());
        assert_eq!(queue.snapshot().in_flight_request_id, Some(2_000));
        assert!(queue.finish_work(2_000).is_none());
        assert_eq!(queue.snapshot().in_flight_request_id, None);
    }

    #[test]
    fn terminal_identity_survives_newer_presentation_and_runs_before_it() {
        let queue = MobileRideActivityWorkQueue::new();
        assert!(queue.accept_request(1));
        let _ = queue.enqueue_presentation(1);
        assert!(queue.accept_request(2));
        let _ = queue.enqueue_presentation(2);
        assert!(queue.accept_request(3));
        let expected = terminal();
        assert_eq!(
            queue.enqueue_terminal(3, expected.clone(), 0),
            MobileRideActivityWorkAdmissionDto::Queued {
                replaced_request_id: Some(2)
            }
        );
        assert!(queue.accept_request(4));
        let _ = queue.enqueue_presentation(4);
        assert_eq!(
            queue.finish_work(1),
            Some(MobileRideActivityWorkDto::Terminal {
                request_id: 3,
                effect: expected,
                stale_after_ms: 0
            })
        );
        assert_eq!(
            queue.finish_work(3),
            Some(MobileRideActivityWorkDto::Presentation { request_id: 4 })
        );
    }

    #[test]
    fn stale_requests_flush_effects_and_old_completions_cannot_replace_terminal() {
        let queue = MobileRideActivityWorkQueue::new();
        assert!(!queue.accept_request(0));
        assert!(queue.accept_request(5));
        assert!(!queue.accept_request(4));
        assert_eq!(
            queue.enqueue_presentation(4),
            MobileRideActivityWorkAdmissionDto::Rejected
        );
        assert_eq!(
            queue.enqueue_terminal(5, MobileRideSessionEffectDto::None, 0),
            MobileRideActivityWorkAdmissionDto::Rejected
        );
        let _ = queue.enqueue_terminal(5, terminal(), 0);
        assert!(queue.finish_work(4).is_none());
        assert_eq!(queue.snapshot().in_flight_request_id, Some(5));
    }

    #[test]
    fn a_later_terminal_cannot_discard_required_identity_cleanup() {
        let queue = MobileRideActivityWorkQueue::new();
        assert!(queue.accept_request(1));
        let _ = queue.enqueue_presentation(1);
        assert!(queue.accept_request(2));
        let expected = terminal();
        let _ = queue.enqueue_terminal(2, expected.clone(), 0);
        assert!(queue.accept_request(3));
        let mut newer = terminal();
        if let MobileRideSessionEffectDto::EndActivity { identity, .. } = &mut newer {
            identity.session_id = "00000000-0000-0000-0000-000000000002".into();
        }
        let _ = queue.enqueue_terminal(3, newer, 0);
        assert_eq!(
            queue.finish_work(1),
            Some(MobileRideActivityWorkDto::Terminal {
                request_id: 2,
                effect: expected,
                stale_after_ms: 0,
            })
        );
    }

    #[test]
    fn recovered_start_remains_owned_by_the_original_identity() {
        let source = crate::CutoutSessionStateHandle::new();
        let started = source
            .reduce_ride_session(MobileRideSessionInputDto::Start {
                platform_identifier: "wheel".into(),
            })
            .expect("valid start");
        assert_eq!(
            ride_activity_pending_start_effect(started.snapshot.clone()),
            started.effect
        );
        let mut ending = started.snapshot;
        ending.phase = MobileRideSessionPhaseDto::Ending {
            reason: MobileRideSessionEndReasonDto::UserDisconnect,
        };
        assert_eq!(
            ride_activity_pending_start_effect(ending),
            MobileRideSessionEffectDto::None
        );
    }

    #[test]
    fn background_projection_does_not_convert_disconnect_into_fresh_telemetry() {
        let source = crate::CutoutSessionStateHandle::new();
        let started = source
            .reduce_ride_session(MobileRideSessionInputDto::Start {
                platform_identifier: "wheel".into(),
            })
            .expect("valid start");
        let identity = started.snapshot.identity.expect("start identity");
        let _ = source
            .reduce_ride_session(MobileRideSessionInputDto::ActivityStarted {
                identity: identity.clone(),
                activity_id: "activity-1".into(),
            })
            .expect("valid acknowledgement");
        let disconnected = source
            .reduce_ride_session(MobileRideSessionInputDto::BluetoothDisconnected { at_ms: 100 })
            .expect("valid disconnect");
        assert_eq!(
            ride_activity_background_projection_effect(disconnected.snapshot),
            MobileRideSessionEffectDto::MarkActivityStale { identity }
        );
        assert_eq!(
            source.ride_session_snapshot().phase,
            MobileRideSessionPhaseDto::Reconnecting
        );
    }

    #[test]
    fn equal_content_renewal_requires_new_received_telemetry_and_successful_presentation() {
        let queue = MobileRideActivityWorkQueue::new();
        queue.presentation_updated(1_000);
        assert!(!queue.presentation_requires_renewal(1_000, 2_000));
        assert!(!queue.presentation_requires_renewal(999, 2_000));
        assert!(!queue.presentation_requires_renewal(1_999, 2_000));
        assert!(queue.presentation_requires_renewal(2_000, 2_000));
        assert!(queue.presentation_requires_renewal(2_000, 2_000));
        queue.presentation_updated(2_000);
        queue.presentation_updated(1_999);
        assert!(!queue.presentation_requires_renewal(2_000, 2_000));
        assert!(queue.presentation_requires_renewal(3_000, 2_000));
    }

    #[test]
    fn observation_without_platform_work_invalidates_stale_presentation_but_not_cleanup() {
        let queue = MobileRideActivityWorkQueue::new();
        assert!(queue.accept_request(1));
        let _ = queue.enqueue_presentation(1);
        assert!(queue.accept_request(2));
        let _ = queue.enqueue_terminal(2, terminal(), 0);
        assert!(queue.accept_request(3));
        let _ = queue.enqueue_presentation(3);
        assert!(queue.accept_request(4));
        assert!(matches!(
            queue.finish_work(1),
            Some(MobileRideActivityWorkDto::Terminal { request_id: 2, .. })
        ));
        assert!(queue.finish_work(2).is_none());
        assert!(queue.snapshot().pending_presentation_request_id.is_none());
    }

    #[test]
    fn marker_recovery_cannot_replace_or_restart_a_lifecycle_that_still_owns_work() {
        use crate::MobileRideSessionInputDto;
        let source = crate::CutoutSessionStateHandle::new();
        let _ = source
            .reduce_ride_session(MobileRideSessionInputDto::Start {
                platform_identifier: "wheel".into(),
            })
            .expect("valid source start");
        let distinct_marker = source
            .export_ride_session_marker()
            .expect("encode marker")
            .expect("live marker");
        for phase in [
            MobileRideSessionPhaseDto::Starting,
            MobileRideSessionPhaseDto::Active,
            MobileRideSessionPhaseDto::Reconnecting,
            MobileRideSessionPhaseDto::Stale,
            MobileRideSessionPhaseDto::Ending {
                reason: MobileRideSessionEndReasonDto::UserDisconnect,
            },
        ] {
            let handle = crate::CutoutSessionStateHandle::new();
            let started = handle
                .reduce_ride_session(MobileRideSessionInputDto::Start {
                    platform_identifier: "wheel".into(),
                })
                .expect("valid start");
            let identity = started.snapshot.identity.expect("start identity");
            let matching_marker = handle
                .export_ride_session_marker()
                .expect("encode marker")
                .expect("live marker");
            if phase != MobileRideSessionPhaseDto::Starting {
                let _ = handle
                    .reduce_ride_session(MobileRideSessionInputDto::ActivityStarted {
                        identity,
                        activity_id: "activity-1".into(),
                    })
                    .expect("valid acknowledgement");
            }
            match phase {
                MobileRideSessionPhaseDto::Reconnecting => {
                    let _ = handle
                        .reduce_ride_session(MobileRideSessionInputDto::BluetoothDisconnected {
                            at_ms: 100,
                        })
                        .expect("disconnect");
                }
                MobileRideSessionPhaseDto::Stale => {
                    let _ = handle
                        .reduce_ride_session(MobileRideSessionInputDto::TelemetryObserved {
                            at_ms: 100,
                        })
                        .expect("telemetry");
                    let _ = handle
                        .reduce_ride_session(MobileRideSessionInputDto::FreshnessChecked {
                            now_ms: 2_100,
                        })
                        .expect("freshness");
                }
                MobileRideSessionPhaseDto::Ending { .. } => {
                    let _ = handle
                        .reduce_ride_session(MobileRideSessionInputDto::UserDisconnected)
                        .expect("disconnect");
                }
                _ => {}
            }
            let before = handle.ride_session_snapshot();
            assert_eq!(before.phase, phase);
            for marker in [&matching_marker, &distinct_marker] {
                for restored in [Some("wheel".into()), None] {
                    let decision = handle
                        .recover_ride_session_marker(marker.clone(), restored)
                        .expect("valid marker");
                    assert_eq!(decision.snapshot, before);
                    assert_eq!(decision.effect, MobileRideSessionEffectDto::None);
                    assert_eq!(
                        handle.export_ride_session_marker().expect("encode marker"),
                        Some(matching_marker.clone())
                    );
                }
            }
        }
    }

    #[test]
    fn display_policy_exports_speed_freshness_vehicle_and_snapshot_revision() {
        let speed = ride_speed_display(1_234);
        assert_eq!(speed.text, "2.8");
        assert_eq!(speed.unit, MobileRideDisplayUnitDto::MilesPerHour);
        assert_eq!(ride_distance_display(1_609_344).text, "1.0");
        assert_eq!(ride_speed_display_for_units(1_234, false), speed);
        assert_eq!(
            ride_distance_display_for_units(1_609_344, false),
            ride_distance_display(1_609_344)
        );
        let metric_speed = ride_speed_display_for_units(10_000, true);
        assert_eq!(metric_speed.text, "36.0");
        assert_eq!(
            metric_speed.unit,
            MobileRideDisplayUnitDto::KilometresPerHour
        );
        let metric_distance = ride_distance_display_for_units(1_609_344, true);
        assert_eq!(metric_distance.text, "1.6");
        assert_eq!(metric_distance.unit, MobileRideDisplayUnitDto::Kilometres);
        assert_eq!(ride_duration_text(3_661_000), "1:01:01");
        assert!(!telemetry_sample_is_fresh(None, 2_000));
        assert!(telemetry_sample_is_fresh(Some(1_000), 3_000));
        assert!(!telemetry_sample_is_fresh(Some(1_000), 3_001));
        assert!(recording_matches_connected_vehicle(
            Some("wheel".to_owned()),
            "wheel".to_owned()
        ));
        assert!(!recording_matches_connected_vehicle(
            None,
            "wheel".to_owned()
        ));
        assert!(should_publish_ride_snapshot(None, "ride".to_owned(), 4, 1));
        assert!(!should_publish_ride_snapshot(
            Some("ride".to_owned()),
            "ride".to_owned(),
            5,
            4
        ));
        assert!(should_publish_ride_snapshot(
            Some("ride-a".to_owned()),
            "ride-b".to_owned(),
            9,
            1
        ));
        assert_eq!(charge_estimate_freshness_milliseconds(), 30_000);
        assert_eq!(live_activity_pwm_critical_permille(), 800);
        assert!(!live_activity_pwm_is_critical(800));
        assert!(live_activity_pwm_is_critical(801));
        let paired = displayed_pack_currents(
            Some(crate::BatteryCurrent::CurrentOut { milliamps: 5_000 }),
            None,
            Some(crate::BatteryCurrent::CurrentOut { milliamps: 10_000 }),
        );
        assert_eq!(paired.len(), 1);
        assert_eq!(paired[0].pack_index, Some(1));

        let energy = ride_energy_wh_display(1_000_000);
        assert_eq!(energy.text, "1.0");
        assert_eq!(energy.unit_symbol, "Wh");
        assert_eq!(energy.unit, MobileRideTelemetryDisplayUnitDto::WattHours);
        assert_eq!(ride_signed_energy_wh_display(500_000).text, "+0.5");
        assert_eq!(ride_signed_energy_wh_display(-500_000).text, "-0.5");
        assert_eq!(ride_signed_energy_wh_display(0).text, "0.0");
        assert_eq!(
            ride_signed_energy_wh_display(i64::MIN).text,
            "-9223372036854.8"
        );
        assert_eq!(
            ride_elevation_display_for_units(304_800, false).unit,
            MobileRideTelemetryDisplayUnitDto::Feet
        );
        assert_eq!(ride_elevation_display_for_units(180_500, true).text, "181");
        assert_eq!(ride_horizon_power_flow_display(-640_000).text, "−640");
        assert_eq!(
            ride_horizon_power_flow_display(1_420_000).unit,
            MobileRideTelemetryDisplayUnitDto::Kilowatts
        );
        assert_eq!(ride_voltage_display(84_000).text, "84.0");
        assert_eq!(ride_current_display(45_300).text, "45.3");
        assert_eq!(ride_temperature_display(41_000).text, "41");
        assert_eq!(ride_angle_display(12_300).text, "12.3");
        assert_eq!(ride_accel_g_display(520).text, "0.52");
        assert_eq!(
            ride_efficiency_display_for_units(296, 184, true).unit_symbol,
            "Wh/km"
        );
    }
}
