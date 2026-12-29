//! Operating state is shared by all readers of the same Ride attempt.

use std::sync::{Arc, Mutex};

use super::{
    MobileHorizonConnectionConditionDto, MobileHorizonFootpadRidgeDto,
    MobileHorizonOperatingInputDto, MobileHorizonOperatingProjectionDto,
    MobileHorizonPowerFlowInputDto, MobileHorizonPowerFlowStateDto, MobileRideDisplayKindDto,
    core_operating_input, mobile_project_horizon_power_flow,
};
use crate::{
    MobileChargeModeDto, MobileConnectionAttemptTokenDto, MobileVehicleKindDto,
    ride_activity_work::telemetry_sample_is_fresh,
};
use cutout_core::HorizonOperatingTracker;

/// Only signed power with consistent, fresh direction evidence can label motion.
#[uniffi::export]
#[must_use]
pub fn mobile_ride_operating_input(
    condition: MobileHorizonConnectionConditionDto,
    vehicle_kind: MobileVehicleKindDto,
    display_kind: MobileRideDisplayKindDto,
    flow: Option<MobileHorizonPowerFlowInputDto>,
    charge_mode: Option<MobileChargeModeDto>,
    battery_percent: Option<u8>,
    ridge: MobileHorizonFootpadRidgeDto,
) -> MobileHorizonOperatingInputDto {
    use MobileHorizonPowerFlowStateDto as State;
    let power_milliwatts = flow.and_then(|input| {
        let projection = mobile_project_horizon_power_flow(input);
        match projection.state {
            State::Draw | State::Coasting | State::Regen | State::Idle | State::StoppedZero => {
                projection.power_milliwatts
            }
            State::Charging | State::UnknownDirection | State::Unavailable => None,
        }
    });
    MobileHorizonOperatingInputDto {
        condition,
        vehicle_kind,
        charge_mode,
        power_milliwatts,
        operating_state: flow.map(|v| v.operating_state),
        speed_mm_per_s: flow
            .filter(|v| telemetry_sample_is_fresh(v.speed_observed_at_ms, v.now_ms))
            .and_then(|v| v.speed_mm_per_s),
        battery_percent: battery_percent.map(|value| value.min(100)),
        is_refloat_package: display_kind == MobileRideDisplayKindDto::BalanceVesc,
        footpad_active: cutout_core::ride_supports_footpad(vehicle_kind.into())
            && (ridge.left_contact || ridge.right_contact),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileRideOperatingFrameDto {
    pub input: MobileHorizonOperatingInputDto,
    pub projection: MobileHorizonOperatingProjectionDto,
}

#[derive(Debug, Default)]
struct OperatingSession {
    tracker: HorizonOperatingTracker,
    attempt: Option<MobileConnectionAttemptTokenDto>,
    frame: Option<MobileRideOperatingFrameDto>,
    trip_mm: Option<u64>,
}

impl OperatingSession {
    fn observe(
        &mut self,
        input: MobileHorizonOperatingInputDto,
        attempt: Option<MobileConnectionAttemptTokenDto>,
        now_ms: u64,
    ) -> MobileRideOperatingFrameDto {
        if self.attempt != attempt {
            *self = Self {
                attempt,
                ..Self::default()
            };
        }
        if let Some(previous) = &mut self.frame
            && previous.input == input
        {
            if previous
                .projection
                .restored_until_ms
                .is_some_and(|end| end <= now_ms)
            {
                previous.projection.restored_until_ms = None;
                previous.projection.is_restored_transition = false;
            }
            return previous.clone();
        }
        let projection = self.tracker.update(core_operating_input(input));
        let restored_until_ms = if projection.is_missing {
            None
        } else if projection.is_restored_transition {
            Some(now_ms.saturating_add(2500))
        } else {
            self.frame
                .as_ref()
                .filter(|last| {
                    last.input.vehicle_kind == input.vehicle_kind
                        && last.input.is_refloat_package == input.is_refloat_package
                })
                .and_then(|last| last.projection.restored_until_ms)
                .filter(|until| *until > now_ms)
        };
        let frame = MobileRideOperatingFrameDto {
            input,
            projection: MobileHorizonOperatingProjectionDto {
                restored_until_ms,
                ..projection.into()
            },
        };
        self.frame = Some(frame.clone());
        frame
    }
}

#[derive(Debug, Default, uniffi::Object)]
pub struct MobileHorizonOperatingTrackerHandle {
    inner: Mutex<OperatingSession>,
}

#[uniffi::export]
impl MobileHorizonOperatingTrackerHandle {
    #[uniffi::constructor]
    #[must_use]
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    pub fn reset(&self) {
        *self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = OperatingSession::default();
    }

    pub fn update(
        &self,
        input: MobileHorizonOperatingInputDto,
    ) -> MobileHorizonOperatingProjectionDto {
        self.observe(input, None, 0).projection
    }

    /// Multiple native consumers can read a transition without consuming it again.
    pub fn observe(
        &self,
        input: MobileHorizonOperatingInputDto,
        attempt: Option<MobileConnectionAttemptTokenDto>,
        now_ms: u64,
    ) -> MobileRideOperatingFrameDto {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .observe(input, attempt, now_ms)
    }

    /// Recorded distance wins over the board. A demo never borrows a live recording.
    /// Brief gaps keep this attempt's last known trip, including across classification.
    #[must_use]
    pub fn trip_distance_mm(
        &self,
        recorded_mm: Option<u64>,
        recorded_points: u64,
        demo_mm: Option<u64>,
        board_mm: Option<u64>,
        telemetry_fresh: bool,
    ) -> Option<u64> {
        let mut session = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        session.trip_mm = demo_mm
            .or(recorded_mm.filter(|_| recorded_points > 0))
            .or(board_mm.filter(|_| telemetry_fresh))
            .or(session.trip_mm);
        session.trip_mm
    }

    #[must_use]
    pub fn snapshot(&self) -> Option<MobileRideOperatingFrameDto> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .frame
            .clone()
    }
}

impl MobileHorizonOperatingTrackerHandle {
    /// Resolves this attempt's trip distance from an already-qualified recording projection.
    /// Demo mode is isolated and never borrows a live recording, board trip, or prior attempt.
    pub(crate) fn resolve_trip_distance_mm(
        &self,
        is_demo: bool,
        recorded_mm: Option<u64>,
        recorded_points: u64,
        demo_mm: Option<u64>,
        board_mm: Option<u64>,
        telemetry_fresh: bool,
    ) -> Option<u64> {
        if is_demo {
            let mut session = self
                .inner
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            session.trip_mm = demo_mm;
            return demo_mm;
        }
        self.trip_distance_mm(
            recorded_mm,
            recorded_points,
            None,
            board_mm,
            telemetry_fresh,
        )
    }
}
