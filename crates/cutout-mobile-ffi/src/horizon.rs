//! `UniFFI` surface for Horizon Ride projections and scene preferences.

use std::sync::{Arc, Mutex};

use cutout_core::{
    ChargeMode, FootpadAdcReading, FootpadContactState, FootpadTelemetry, HeadroomTrend,
    HorizonBatteryReading, HorizonConnectionCondition, HorizonConnectionState,
    HorizonFootpadContactSummary, HorizonFootpadRidgeInput, HorizonFootpadRidgeMode,
    HorizonFootpadRidgeProjection, HorizonMarginInput, HorizonMarginSeverity,
    HorizonOperatingInput, HorizonOperatingLabel, HorizonOperatingProjection,
    HorizonOperatingTracker, HorizonPowerDisplayUnit, HorizonPowerFlowFreshness,
    HorizonPowerFlowInput, HorizonPowerFlowState, HorizonPowerSource, HorizonRangeLearningInput,
    HorizonRangeSlotDecision, HorizonRangeSlotInput, HorizonRideLayoutInput,
    HorizonRideLayoutProjection, HorizonRideMode, HorizonRideWarningSeverity,
    HorizonScenePreferences, HorizonSeason, HorizonSkyTime, HorizonWristMarginPolicy,
    HorizonWristMarginProjection, Power, RideEfficiencyProjection, RideEfficiencyStatus,
    RideEfficiencyTracker, RideOperatingState as CoreRideOperatingState, RideWarning,
    RiderPowerValue, VehicleKind, horizon_ride_mode, is_range_learning_eligible,
    is_thermal_ride_warning, project_horizon_footpad_ridge_input, project_horizon_power_flow,
    resolve_horizon_battery, resolve_horizon_connection_condition, resolve_horizon_margin_severity,
    resolve_horizon_range_slot_decision, resolve_horizon_ride_layout, resolve_horizon_vehicle_kind,
    resolve_horizon_wrist_margin,
};

use crate::{
    MobileChargeModeDto, MobileHeadroomTrendDto, MobileRideDatabaseError, MobileVehicleKindDto,
    MobileVescRideWarningDto, RideDatabaseHandle, RideOperatingState, map_ride_database_error,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileHorizonRideModeDto {
    Unavailable,
    Balance,
    Drive,
}

impl From<HorizonRideMode> for MobileHorizonRideModeDto {
    fn from(v: HorizonRideMode) -> Self {
        match v {
            HorizonRideMode::Unavailable => Self::Unavailable,
            HorizonRideMode::Balance => Self::Balance,
            HorizonRideMode::Drive => Self::Drive,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileHorizonPowerFlowStateDto {
    Draw,
    Coasting,
    Regen,
    Charging,
    Idle,
    StoppedZero,
    UnknownDirection,
    Unavailable,
}

impl From<HorizonPowerFlowState> for MobileHorizonPowerFlowStateDto {
    fn from(v: HorizonPowerFlowState) -> Self {
        match v {
            HorizonPowerFlowState::Draw => Self::Draw,
            HorizonPowerFlowState::Coasting => Self::Coasting,
            HorizonPowerFlowState::Regen => Self::Regen,
            HorizonPowerFlowState::Charging => Self::Charging,
            HorizonPowerFlowState::Idle => Self::Idle,
            HorizonPowerFlowState::StoppedZero => Self::StoppedZero,
            HorizonPowerFlowState::UnknownDirection => Self::UnknownDirection,
            HorizonPowerFlowState::Unavailable => Self::Unavailable,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileHorizonPowerFlowFreshnessDto {
    Fresh,
    Stale,
    Unavailable,
}

impl From<HorizonPowerFlowFreshness> for MobileHorizonPowerFlowFreshnessDto {
    fn from(v: HorizonPowerFlowFreshness) -> Self {
        match v {
            HorizonPowerFlowFreshness::Fresh => Self::Fresh,
            HorizonPowerFlowFreshness::Stale => Self::Stale,
            HorizonPowerFlowFreshness::Unavailable => Self::Unavailable,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileHorizonPowerDisplayUnitDto {
    Watts,
    Kilowatts,
}

impl From<HorizonPowerDisplayUnit> for MobileHorizonPowerDisplayUnitDto {
    fn from(v: HorizonPowerDisplayUnit) -> Self {
        match v {
            HorizonPowerDisplayUnit::Watts => Self::Watts,
            HorizonPowerDisplayUnit::Kilowatts => Self::Kilowatts,
        }
    }
}

impl From<HorizonPowerSource> for crate::MobileRiderPowerSourceDto {
    fn from(v: HorizonPowerSource) -> Self {
        match v {
            HorizonPowerSource::CalculatedPackCurrent => Self::CalculatedPackCurrent,
            HorizonPowerSource::Reported => Self::Reported,
            HorizonPowerSource::Calculated => Self::Calculated,
            HorizonPowerSource::Estimated => Self::Estimated,
        }
    }
}

/// Typed power and independently timestamped inputs for Horizon flow projection.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileHorizonPowerFlowInputDto {
    /// Signed battery power in milliwatts, selected by the shared rider dashboard.
    pub power_milliwatts: Option<i64>,
    /// Source of `power_milliwatts`; absent means there is no usable power value.
    pub power_source: Option<crate::MobileRiderPowerSourceDto>,
    /// Physical domain represented by `power_milliwatts` and its reported fallback.
    pub power_domain: crate::MobilePowerMeasurementDomainDto,
    /// Observation time for directly reported or domain-calculated power.
    ///
    /// Calculated pack power derives its effective time from current and voltage independently.
    pub power_observed_at_ms: Option<u64>,
    /// Fresh directly-reported power fallback used when calculated pack-current dependencies are stale.
    #[uniffi(default = None)]
    pub reported_power_fallback_milliwatts: Option<i64>,
    /// Observation time for `reported_power_fallback_milliwatts`.
    #[uniffi(default = None)]
    pub reported_power_fallback_observed_at_ms: Option<u64>,
    /// Physical battery-current polarity, including measured zero and unknown direction.
    pub battery_current: Option<crate::BatteryCurrent>,
    /// Observation time for battery current, not callback receipt time.
    pub battery_current_observed_at_ms: Option<u64>,
    /// Observation time for pack voltage, not callback receipt time.
    pub voltage_observed_at_ms: Option<u64>,
    /// Resolved operating state from currently admitted evidence.
    pub operating_state: RideOperatingState,
    /// Speed in millimetres per second, when available.
    pub speed_mm_per_s: Option<u32>,
    /// Observation time for speed, not callback receipt time.
    pub speed_observed_at_ms: Option<u64>,
    /// Current monotonic time in milliseconds.
    pub now_ms: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileHorizonPowerFlowDto {
    /// Signed battery power in milliwatts. Direction is supplied independently by `state`.
    pub power_milliwatts: Option<i64>,
    /// Original source of the selected signed power value.
    pub power_source: Option<crate::MobileRiderPowerSourceDto>,
    /// Physical domain declared for the selected power metric.
    pub power_domain: crate::MobilePowerMeasurementDomainDto,
    /// Effective power observation time; calculated pack power uses the older dependency time.
    pub power_observed_at_ms: Option<u64>,
    /// Independent battery-current observation time.
    pub battery_current_observed_at_ms: Option<u64>,
    /// Physical battery-current polarity used for flow classification.
    pub battery_current: Option<crate::BatteryCurrent>,
    /// Independent pack-voltage observation time.
    pub voltage_observed_at_ms: Option<u64>,
    /// Independent speed observation time.
    pub speed_observed_at_ms: Option<u64>,
    /// Freshness of the selected signed power value.
    pub power_freshness: MobileHorizonPowerFlowFreshnessDto,
    /// Freshness of physical battery current and its direction.
    pub current_freshness: MobileHorizonPowerFlowFreshnessDto,
    /// Unit chosen for the numeric value.
    pub display_unit: Option<MobileHorizonPowerDisplayUnitDto>,
    /// Square-root illustrative track magnitude, clamped to `0..=1000`.
    pub normalized_magnitude_permille: u16,
    /// Fixed full-scale basis for the track, in milliwatts.
    pub scale_basis_milliwatts: u32,
    /// Display state.
    pub state: MobileHorizonPowerFlowStateDto,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileHorizonFootpadRidgeModeDto {
    Hidden,
    Unavailable,
    ContactOnly,
    Analog,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileHorizonFootpadContactSummaryDto {
    BothActive,
    LeftOnly,
    RightOnly,
    NoContact,
    Unavailable,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "UniFFI record mirrors independent footpad contact and channel flags"
)]
pub struct MobileHorizonFootpadRidgeDto {
    pub mode: MobileHorizonFootpadRidgeModeDto,
    pub contact_summary: MobileHorizonFootpadContactSummaryDto,
    pub left_contact: bool,
    pub right_contact: bool,
    pub left_glow_permille: u16,
    pub right_glow_permille: u16,
    #[uniffi(default = false)]
    pub left_channel_available: bool,
    #[uniffi(default = false)]
    pub right_channel_available: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileRideEfficiencyStatusDto {
    Learning,
    Ready,
    Unavailable,
    Recovering,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileRideEfficiencyProjectionDto {
    pub status: MobileRideEfficiencyStatusDto,
    pub wh_per_km_tenths: Option<u32>,
    pub wh_per_mile_tenths: Option<u32>,
    pub estimated_range_meters: Option<u32>,
}

impl From<RideEfficiencyProjection> for MobileRideEfficiencyProjectionDto {
    fn from(v: RideEfficiencyProjection) -> Self {
        Self {
            status: match v.status {
                RideEfficiencyStatus::Learning => MobileRideEfficiencyStatusDto::Learning,
                RideEfficiencyStatus::Ready => MobileRideEfficiencyStatusDto::Ready,
                RideEfficiencyStatus::Unavailable => MobileRideEfficiencyStatusDto::Unavailable,
                RideEfficiencyStatus::Recovering => MobileRideEfficiencyStatusDto::Recovering,
            },
            wh_per_km_tenths: v.wh_per_km_tenths,
            wh_per_mile_tenths: v.wh_per_mile_tenths,
            estimated_range_meters: v.estimated_range_meters,
        }
    }
}

/// Session identity bounding a rolling ride-efficiency estimate.
///
/// Mirrors `CockpitIdentity` so a VESC application change (for example Refloat vs non-Refloat)
/// resets rolling efficiency even when the attempt token, vehicle kind, and pack revision match.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileRideEfficiencyScopeDto {
    pub attempt: Option<crate::MobileConnectionAttemptTokenDto>,
    pub vehicle_kind: MobileVehicleKindDto,
    pub pack_revision: Option<u64>,
    #[uniffi(default = None)]
    pub vesc_application: Option<crate::MobileVescApplicationDiscoveryDto>,
}

#[derive(Debug, Default)]
struct ScopedRideEfficiencyTracker {
    scope: Option<MobileRideEfficiencyScopeDto>,
    tracker: RideEfficiencyTracker,
}

impl ScopedRideEfficiencyTracker {
    fn select(&mut self, scope: &MobileRideEfficiencyScopeDto) {
        if self.scope.as_ref() != Some(scope) {
            self.tracker.reset();
            self.scope = Some(scope.clone());
        }
    }
}

#[derive(Debug, Default, uniffi::Object)]
pub struct MobileRideEfficiencyTrackerHandle {
    inner: Mutex<ScopedRideEfficiencyTracker>,
}

#[uniffi::export]
impl MobileRideEfficiencyTrackerHandle {
    #[uniffi::constructor]
    #[must_use]
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Apply a partial session update before rendering, even without live telemetry.
    /// A missing battery setup retains only the current connection's known revision.
    #[must_use]
    pub fn prepare_scope(
        &self,
        mut scope: MobileRideEfficiencyScopeDto,
    ) -> MobileRideEfficiencyScopeDto {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if scope.pack_revision.is_none()
            && let Some(last) = &inner.scope
            && last.attempt == scope.attempt
        {
            scope.pack_revision = last.pack_revision;
        }
        inner.select(&scope);
        scope
    }

    /// Project the rail and admit at most one measured interval for both native clients.
    #[must_use]
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI exports own scope records"
    )]
    pub fn observe_horizon(
        &self,
        input: MobileHorizonPowerFlowInputDto,
        scope: MobileRideEfficiencyScopeDto,
        charge_mode: Option<MobileChargeModeDto>,
        battery_percent: Option<u8>,
        pack_capacity_wh: Option<u32>,
        battery_observed_at_ms: Option<u64>,
    ) -> MobileHorizonPowerFlowDto {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let resolved_kind = resolve_horizon_vehicle_kind(
            VehicleKind::from(scope.vehicle_kind),
            is_balance_package(scope.vesc_application),
        );
        inner.select(&scope);
        if horizon_ride_mode(resolved_kind) == HorizonRideMode::Unavailable {
            inner.tracker.reset();
            drop(inner);
            return project_horizon_power_flow(input.into()).into();
        }
        inner
            .tracker
            .observe_horizon(
                input.into(),
                charge_mode.map(core_charge_mode),
                battery_percent.zip(battery_observed_at_ms),
                pack_capacity_wh,
            )
            .into()
    }

    /// Dashboard-only rolling history. Stale sessions always withhold it.
    #[must_use]
    pub fn ride_projection(
        &self,
        now_ms: u64,
        is_stale: bool,
    ) -> MobileRideEfficiencyProjectionDto {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .tracker
            .ride_projection(now_ms, is_stale)
            .into()
    }

    /// Returns the rolling projection at the supplied monotonic time.
    pub fn projection(&self, now_ms: u64, is_stale: bool) -> MobileRideEfficiencyProjectionDto {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .tracker
            .projection(now_ms, is_stale)
            .into()
    }

    /// Breaks integration across charging or unavailable telemetry.
    pub fn pause(&self) {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .tracker
            .pause();
    }

    /// Clears the rolling estimate for a new ride session.
    pub fn reset(&self) {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        inner.scope = None;
        inner.tracker.reset();
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileHorizonSeasonDto {
    Spring,
    Summer,
    Autumn,
    Winter,
}

impl From<HorizonSeason> for MobileHorizonSeasonDto {
    fn from(v: HorizonSeason) -> Self {
        match v {
            HorizonSeason::Spring => Self::Spring,
            HorizonSeason::Summer => Self::Summer,
            HorizonSeason::Autumn => Self::Autumn,
            HorizonSeason::Winter => Self::Winter,
        }
    }
}
impl From<MobileHorizonSeasonDto> for HorizonSeason {
    fn from(v: MobileHorizonSeasonDto) -> Self {
        match v {
            MobileHorizonSeasonDto::Spring => Self::Spring,
            MobileHorizonSeasonDto::Summer => Self::Summer,
            MobileHorizonSeasonDto::Autumn => Self::Autumn,
            MobileHorizonSeasonDto::Winter => Self::Winter,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileHorizonSkyTimeDto {
    Dawn,
    Sunrise,
    Morning,
    Noon,
    Afternoon,
    Sunset,
    Dusk,
    Night,
}

impl From<HorizonSkyTime> for MobileHorizonSkyTimeDto {
    fn from(v: HorizonSkyTime) -> Self {
        match v {
            HorizonSkyTime::Dawn => Self::Dawn,
            HorizonSkyTime::Sunrise => Self::Sunrise,
            HorizonSkyTime::Morning => Self::Morning,
            HorizonSkyTime::Noon => Self::Noon,
            HorizonSkyTime::Afternoon => Self::Afternoon,
            HorizonSkyTime::Sunset => Self::Sunset,
            HorizonSkyTime::Dusk => Self::Dusk,
            HorizonSkyTime::Night => Self::Night,
        }
    }
}
impl From<MobileHorizonSkyTimeDto> for HorizonSkyTime {
    fn from(v: MobileHorizonSkyTimeDto) -> Self {
        match v {
            MobileHorizonSkyTimeDto::Dawn => Self::Dawn,
            MobileHorizonSkyTimeDto::Sunrise => Self::Sunrise,
            MobileHorizonSkyTimeDto::Morning => Self::Morning,
            MobileHorizonSkyTimeDto::Noon => Self::Noon,
            MobileHorizonSkyTimeDto::Afternoon => Self::Afternoon,
            MobileHorizonSkyTimeDto::Sunset => Self::Sunset,
            MobileHorizonSkyTimeDto::Dusk => Self::Dusk,
            MobileHorizonSkyTimeDto::Night => Self::Night,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileHorizonScenePreferencesDto {
    pub season: MobileHorizonSeasonDto,
    pub sky_time: MobileHorizonSkyTimeDto,
}

impl Default for MobileHorizonScenePreferencesDto {
    fn default() -> Self {
        HorizonScenePreferences::default().into()
    }
}
impl From<HorizonScenePreferences> for MobileHorizonScenePreferencesDto {
    fn from(v: HorizonScenePreferences) -> Self {
        Self {
            season: v.season.into(),
            sky_time: v.sky_time.into(),
        }
    }
}
impl From<MobileHorizonScenePreferencesDto> for HorizonScenePreferences {
    fn from(v: MobileHorizonScenePreferencesDto) -> Self {
        Self {
            season: v.season.into(),
            sky_time: v.sky_time.into(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileHorizonConnectionConditionDto {
    Live,
    Connecting,
    WaitingForData,
    Reconnecting,
    DataStale,
    SignalLost,
}

impl From<MobileHorizonConnectionConditionDto> for HorizonConnectionCondition {
    fn from(v: MobileHorizonConnectionConditionDto) -> Self {
        match v {
            MobileHorizonConnectionConditionDto::Live => Self::Live,
            MobileHorizonConnectionConditionDto::Connecting => Self::Connecting,
            MobileHorizonConnectionConditionDto::WaitingForData => Self::WaitingForData,
            MobileHorizonConnectionConditionDto::Reconnecting => Self::Reconnecting,
            MobileHorizonConnectionConditionDto::DataStale => Self::DataStale,
            MobileHorizonConnectionConditionDto::SignalLost => Self::SignalLost,
        }
    }
}

impl From<HorizonConnectionCondition> for MobileHorizonConnectionConditionDto {
    fn from(v: HorizonConnectionCondition) -> Self {
        match v {
            HorizonConnectionCondition::Live => Self::Live,
            HorizonConnectionCondition::Connecting => Self::Connecting,
            HorizonConnectionCondition::WaitingForData => Self::WaitingForData,
            HorizonConnectionCondition::Reconnecting => Self::Reconnecting,
            HorizonConnectionCondition::DataStale => Self::DataStale,
            HorizonConnectionCondition::SignalLost => Self::SignalLost,
        }
    }
}

/// Structured connection and telemetry readiness state for Horizon operating-state projection.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileHorizonConnectionStateDto {
    /// Demo playback session is active.
    Demo {
        /// True when the simulated demo connection is currently in a dropout.
        is_lost: bool,
    },
    /// BLE transport is actively connecting, discovering, or verifying.
    Connecting,
    /// BLE transport is attempting to re-establish a dropped link.
    Reconnecting,
    /// BLE transport is disconnected or lost before verification.
    Disconnected,
    /// Transport is verified and awaiting the first visible telemetry frame.
    WaitingForData,
    /// Transport is verified with visible telemetry.
    VerifiedTelemetry {
        /// True when the latest telemetry has aged past the freshness budget.
        is_stale: bool,
    },
}

impl From<MobileHorizonConnectionStateDto> for HorizonConnectionState {
    fn from(v: MobileHorizonConnectionStateDto) -> Self {
        match v {
            MobileHorizonConnectionStateDto::Demo { is_lost } => Self::Demo { is_lost },
            MobileHorizonConnectionStateDto::Connecting => Self::Connecting,
            MobileHorizonConnectionStateDto::Reconnecting => Self::Reconnecting,
            MobileHorizonConnectionStateDto::Disconnected => Self::Disconnected,
            MobileHorizonConnectionStateDto::WaitingForData => Self::WaitingForData,
            MobileHorizonConnectionStateDto::VerifiedTelemetry { is_stale } => {
                Self::VerifiedTelemetry { is_stale }
            }
        }
    }
}

/// Severity classification for Horizon headroom and banner status presentation.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileHorizonMarginSeverityDto {
    Healthy,
    Caution,
    Alarm,
    Stale,
    Unavailable,
}

/// Warning severity selected by Rust for the effective ride warning.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum, serde::Serialize)]
pub enum MobileHorizonWarningSeverityDto {
    /// Amber caution warning.
    Caution,
    /// Critical fault or temperature warning.
    Critical,
}

impl From<HorizonRideWarningSeverity> for MobileHorizonWarningSeverityDto {
    fn from(severity: HorizonRideWarningSeverity) -> Self {
        match severity {
            HorizonRideWarningSeverity::Caution => Self::Caution,
            HorizonRideWarningSeverity::Critical => Self::Critical,
        }
    }
}

impl From<HorizonMarginSeverity> for MobileHorizonMarginSeverityDto {
    fn from(v: HorizonMarginSeverity) -> Self {
        match v {
            HorizonMarginSeverity::Healthy => Self::Healthy,
            HorizonMarginSeverity::Caution => Self::Caution,
            HorizonMarginSeverity::Alarm => Self::Alarm,
            HorizonMarginSeverity::Stale => Self::Stale,
            HorizonMarginSeverity::Unavailable => Self::Unavailable,
        }
    }
}

/// Inputs used to evaluate Horizon's margin and banner severity.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileHorizonMarginInputDto {
    pub headroom_permille: Option<u16>,
    pub alarm_threshold_permille: u16,
    pub trend: MobileHeadroomTrendDto,
    pub is_stale: bool,
    pub has_active_warning: bool,
}

/// Wrist display threshold policy for Watch and Wear headroom gauges.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileHorizonWristMarginPolicyDto {
    WearBands,
    EvaluatedAlarm { alarm_threshold_permille: u16 },
    LegacyDutyLimit { alarm_limit_percent: Option<u8> },
}

impl From<MobileHorizonWristMarginPolicyDto> for HorizonWristMarginPolicy {
    fn from(v: MobileHorizonWristMarginPolicyDto) -> Self {
        match v {
            MobileHorizonWristMarginPolicyDto::WearBands => Self::WearBands,
            MobileHorizonWristMarginPolicyDto::EvaluatedAlarm {
                alarm_threshold_permille,
            } => Self::EvaluatedAlarm {
                alarm_threshold_permille,
            },
            MobileHorizonWristMarginPolicyDto::LegacyDutyLimit {
                alarm_limit_percent,
            } => Self::LegacyDutyLimit {
                alarm_limit_percent,
            },
        }
    }
}

/// Wrist headroom severity and border-ring projection for Watch and Wear faces.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileHorizonWristMarginProjectionDto {
    pub severity: MobileHorizonMarginSeverityDto,
    pub shows_warning_ring: bool,
}

impl From<HorizonWristMarginProjection> for MobileHorizonWristMarginProjectionDto {
    fn from(v: HorizonWristMarginProjection) -> Self {
        Self {
            severity: v.severity.into(),
            shows_warning_ring: v.shows_warning_ring,
        }
    }
}

/// Decision for Horizon's estimated-range / thermal-fallback metric slot.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileHorizonRangeSlotDecisionDto {
    ShowRange,
    HideForThermalWarning,
    LearningEligible,
    Unavailable,
}

impl From<HorizonRangeSlotDecision> for MobileHorizonRangeSlotDecisionDto {
    fn from(v: HorizonRangeSlotDecision) -> Self {
        match v {
            HorizonRangeSlotDecision::ShowRange => Self::ShowRange,
            HorizonRangeSlotDecision::HideForThermalWarning => Self::HideForThermalWarning,
            HorizonRangeSlotDecision::LearningEligible => Self::LearningEligible,
            HorizonRangeSlotDecision::Unavailable => Self::Unavailable,
        }
    }
}

/// Battery level reading and monotonic observation timestamp for range eligibility.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileHorizonBatteryReadingDto {
    pub percent: u8,
    pub observed_at_ms: Option<u64>,
}

impl From<MobileHorizonBatteryReadingDto> for HorizonBatteryReading {
    fn from(v: MobileHorizonBatteryReadingDto) -> Self {
        Self {
            percent: v.percent,
            observed_at_ms: v.observed_at_ms,
        }
    }
}

/// The percentage, provenance and source clock selected by the Ride session policy.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileHorizonBatterySampleDto {
    pub percent: u8,
    pub is_estimated: bool,
    pub observed_at_ms: u64,
}

/// Resolve both sources together so freshness and provenance cannot diverge.
#[must_use]
#[uniffi::export]
pub fn mobile_resolve_horizon_battery(
    reported: Option<MobileHorizonBatteryReadingDto>,
    estimated: Option<MobileHorizonBatteryReadingDto>,
    now_ms: u64,
) -> Option<MobileHorizonBatterySampleDto> {
    resolve_horizon_battery(reported.map(Into::into), estimated.map(Into::into), now_ms)
        .map(Into::into)
}

impl From<cutout_core::HorizonBatterySample> for MobileHorizonBatterySampleDto {
    fn from(sample: cutout_core::HorizonBatterySample) -> Self {
        Self {
            percent: sample.percent,
            is_estimated: sample.is_estimated,
            observed_at_ms: sample.observed_at_ms,
        }
    }
}

/// A compact transport input. Avoid copying an entire telemetry snapshot for each watch.
#[derive(Clone, Debug, uniffi::Record)]
pub struct MobileHorizonWristInputDto {
    /// Used only when the caller has no connection-attempt snapshot (the live Ride projection).
    pub display_is_live: bool,
    pub connection: Option<crate::MobileConnectionAttemptSnapshotDto>,
    pub speed_mm_per_s: Option<i32>,
    pub speed_at_ms: Option<u64>,
    pub pwm_permille: Option<i16>,
    pub pwm_at_ms: Option<u64>,
    pub trip_distance_mm: Option<u64>,
    pub reported: Option<MobileHorizonBatteryReadingDto>,
    pub estimated: Option<MobileHorizonBatteryReadingDto>,
    pub sample_at_ms: Option<u64>,
    pub voltage_at_ms: Option<u64>,
    pub current_at_ms: Option<u64>,
    pub power_at_ms: Option<u64>,
    pub motor_temperature_at_ms: Option<u64>,
    pub controller_temperature_at_ms: Option<u64>,
    pub footpad_contact_at_ms: Option<u64>,
    pub footpad_adc1_at_ms: Option<u64>,
    pub footpad_adc2_at_ms: Option<u64>,
    pub now_ms: u64,
    pub now_epoch_ms: i64,
}

/// Maximum forward skew between phone and watch wall clocks when converting a
/// Rust-issued publication deadline to watch monotonic time.
const HORIZON_WRIST_MAX_CLOCK_SKEW_MS: u64 = 10_000;

/// Both wrist transports encode this single publication and share its deadline.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "UniFFI record exposes independent per-field wrist freshness flags"
)]
pub struct MobileHorizonWristFrameDto {
    pub generation: Option<u64>,
    pub connected: bool,
    pub speed_mm_per_s: Option<i32>,
    pub pwm_permille: Option<i16>,
    pub sample_fresh: bool,
    pub voltage_fresh: bool,
    pub current_fresh: bool,
    pub power_fresh: bool,
    pub motor_temperature_fresh: bool,
    pub controller_temperature_fresh: bool,
    pub footpad_contact_fresh: bool,
    pub footpad_adc1_fresh: bool,
    pub footpad_adc2_fresh: bool,
    pub trip_distance_mm: Option<u64>,
    pub battery: Option<MobileHorizonBatterySampleDto>,
    pub now_ms: u64,
    pub now_epoch_ms: i64,
    pub observed_epoch_ms: i64,
    pub valid_until_epoch_ms: i64,
    /// Maximum allowed observation age for this frame, derived from Rust session staleness policy.
    pub max_age_ms: u64,
    /// Maximum allowed forward clock skew when converting `now_epoch_ms`/`valid_until_epoch_ms`
    /// onto a companion watch's monotonic clock.
    pub max_clock_skew_ms: u64,
}

#[must_use]
#[uniffi::export]
pub fn mobile_resolve_horizon_wrist_frame(
    input: MobileHorizonWristInputDto,
) -> MobileHorizonWristFrameDto {
    let attempt_connected = input.connection.as_ref().is_some_and(verified_attempt);
    let connected = attempt_connected || (input.display_is_live && input.connection.is_none());
    let timing = cutout_core::resolve_horizon_wrist_timing_with_fields(
        connected,
        input.speed_mm_per_s.and(input.speed_at_ms),
        input.pwm_permille.and(input.pwm_at_ms),
        input.reported.map(Into::into),
        input.estimated.map(Into::into),
        cutout_core::HorizonWristAdditionalTimes {
            sample_at_ms: input.sample_at_ms,
            voltage_at_ms: input.voltage_at_ms,
            current_at_ms: input.current_at_ms,
            power_at_ms: input.power_at_ms,
            motor_temperature_at_ms: input.motor_temperature_at_ms,
            controller_temperature_at_ms: input.controller_temperature_at_ms,
            footpad_contact_at_ms: input.footpad_contact_at_ms,
            footpad_adc1_at_ms: input.footpad_adc1_at_ms,
            footpad_adc2_at_ms: input.footpad_adc2_at_ms,
        },
        input.now_ms,
    );
    MobileHorizonWristFrameDto {
        generation: input
            .connection
            .and_then(|link| link.token)
            .map(|token| token.generation),
        connected,
        speed_mm_per_s: input.speed_mm_per_s.filter(|_| timing.speed_fresh),
        pwm_permille: input.pwm_permille.filter(|_| timing.pwm_fresh),
        sample_fresh: timing.sample_fresh,
        voltage_fresh: timing.voltage_fresh,
        current_fresh: timing.current_fresh,
        power_fresh: timing.power_fresh,
        motor_temperature_fresh: timing.motor_temperature_fresh,
        controller_temperature_fresh: timing.controller_temperature_fresh,
        footpad_contact_fresh: timing.footpad_contact_fresh,
        footpad_adc1_fresh: timing.footpad_adc1_fresh,
        footpad_adc2_fresh: timing.footpad_adc2_fresh,
        trip_distance_mm: input.trip_distance_mm.filter(|_| connected),
        battery: timing.battery.map(Into::into),
        now_ms: input.now_ms,
        now_epoch_ms: input.now_epoch_ms,
        observed_epoch_ms: input.now_epoch_ms.saturating_sub_unsigned(timing.age_ms),
        valid_until_epoch_ms: input
            .now_epoch_ms
            .saturating_add_unsigned(timing.remaining_ms),
        max_age_ms: cutout_core::RIDE_SESSION_STALE_AFTER.as_milliseconds(),
        max_clock_skew_ms: HORIZON_WRIST_MAX_CLOCK_SKEW_MS,
    }
}

/// Inputs required to determine whether estimated range learning and calculation are eligible.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileHorizonRangeLearningInputDto {
    pub is_live: bool,
    pub is_stale: bool,
    pub operating_state: Option<RideOperatingState>,
    pub charge_mode: Option<MobileChargeModeDto>,
    pub pack_capacity_wh: Option<u32>,
    pub battery_reported: Option<MobileHorizonBatteryReadingDto>,
    pub battery_estimated: Option<MobileHorizonBatteryReadingDto>,
    pub now_ms: u64,
}

/// Inputs for resolving Horizon's estimated-range / thermal-fallback metric slot.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileHorizonRangeSlotInputDto {
    pub show_estimated_range: bool,
    pub warning: Option<MobileVescRideWarningDto>,
    pub learning: MobileHorizonRangeLearningInputDto,
    pub efficiency_status: Option<MobileRideEfficiencyStatusDto>,
    pub estimated_range_meters: Option<u32>,
}

const fn core_operating_state(state: RideOperatingState) -> CoreRideOperatingState {
    match state {
        RideOperatingState::Unknown => CoreRideOperatingState::Unknown,
        RideOperatingState::Parked => CoreRideOperatingState::Parked,
        RideOperatingState::Standing => CoreRideOperatingState::Standing,
        RideOperatingState::Riding => CoreRideOperatingState::Riding,
        RideOperatingState::Charging => CoreRideOperatingState::Charging,
    }
}

const fn core_charge_mode(mode: MobileChargeModeDto) -> ChargeMode {
    match mode {
        MobileChargeModeDto::Unknown => ChargeMode::Unknown,
        MobileChargeModeDto::Charging => ChargeMode::Charging,
        MobileChargeModeDto::NotCharging => ChargeMode::NotCharging,
    }
}

const fn core_headroom_trend(trend: MobileHeadroomTrendDto) -> HeadroomTrend {
    match trend {
        MobileHeadroomTrendDto::Unavailable => HeadroomTrend::Unavailable,
        MobileHeadroomTrendDto::NearLimit => HeadroomTrend::NearLimit,
        MobileHeadroomTrendDto::Dipping => HeadroomTrend::Dipping,
        MobileHeadroomTrendDto::Recovering => HeadroomTrend::Recovering,
        MobileHeadroomTrendDto::Steady => HeadroomTrend::Steady,
    }
}

const fn core_efficiency_status(status: MobileRideEfficiencyStatusDto) -> RideEfficiencyStatus {
    match status {
        MobileRideEfficiencyStatusDto::Learning => RideEfficiencyStatus::Learning,
        MobileRideEfficiencyStatusDto::Ready => RideEfficiencyStatus::Ready,
        MobileRideEfficiencyStatusDto::Unavailable => RideEfficiencyStatus::Unavailable,
        MobileRideEfficiencyStatusDto::Recovering => RideEfficiencyStatus::Recovering,
    }
}

fn core_range_learning_input(v: MobileHorizonRangeLearningInputDto) -> HorizonRangeLearningInput {
    HorizonRangeLearningInput {
        is_live: v.is_live,
        is_stale: v.is_stale,
        operating_state: v.operating_state.map(core_operating_state),
        charge_mode: v.charge_mode.map(core_charge_mode),
        pack_capacity_wh: v.pack_capacity_wh,
        battery_reported: v.battery_reported.map(Into::into),
        battery_estimated: v.battery_estimated.map(Into::into),
        now_ms: v.now_ms,
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileHorizonOperatingLabelDto {
    Ready,
    Balancing,
    Parked,
    Charging,
    BatteryFull,
    ChargingStopped,
    Riding,
    Coasting,
    Regen,
    Stopped,
    IdleDraw,
    Connecting,
    WaitingForData,
    DataStale,
    SignalLost,
    Reconnecting,
    SignalRestored,
}

impl From<HorizonOperatingLabel> for MobileHorizonOperatingLabelDto {
    fn from(v: HorizonOperatingLabel) -> Self {
        match v {
            HorizonOperatingLabel::Ready => Self::Ready,
            HorizonOperatingLabel::Balancing => Self::Balancing,
            HorizonOperatingLabel::Parked => Self::Parked,
            HorizonOperatingLabel::Charging => Self::Charging,
            HorizonOperatingLabel::BatteryFull => Self::BatteryFull,
            HorizonOperatingLabel::ChargingStopped => Self::ChargingStopped,
            HorizonOperatingLabel::Riding => Self::Riding,
            HorizonOperatingLabel::Coasting => Self::Coasting,
            HorizonOperatingLabel::Regen => Self::Regen,
            HorizonOperatingLabel::Stopped => Self::Stopped,
            HorizonOperatingLabel::IdleDraw => Self::IdleDraw,
            HorizonOperatingLabel::Connecting => Self::Connecting,
            HorizonOperatingLabel::WaitingForData => Self::WaitingForData,
            HorizonOperatingLabel::DataStale => Self::DataStale,
            HorizonOperatingLabel::SignalLost => Self::SignalLost,
            HorizonOperatingLabel::Reconnecting => Self::Reconnecting,
            HorizonOperatingLabel::SignalRestored => Self::SignalRestored,
        }
    }
}

#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileHorizonOperatingProjectionDto {
    pub label: MobileHorizonOperatingLabelDto,
    pub display_text: String,
    pub is_missing: bool,
    pub is_offline_desaturated: bool,
    pub is_restored_transition: bool,
    pub uses_charge_hero: bool,
    pub uses_charge_panel: bool,
    pub charge_spark_active: bool,
    pub is_moving: bool,
    pub pad_glow_engaged: bool,
    /// Absolute monotonic deadline, present only while the recovery banner is visible.
    pub restored_until_ms: Option<u64>,
}

impl From<HorizonOperatingProjection> for MobileHorizonOperatingProjectionDto {
    fn from(v: HorizonOperatingProjection) -> Self {
        Self {
            label: v.label.into(),
            display_text: v.display_text.to_owned(),
            is_missing: v.is_missing,
            is_offline_desaturated: v.is_offline_desaturated,
            is_restored_transition: v.is_restored_transition,
            uses_charge_hero: v.uses_charge_hero,
            uses_charge_panel: v.uses_charge_panel,
            charge_spark_active: v.charge_spark_active,
            is_moving: v.is_moving,
            pad_glow_engaged: v.pad_glow_engaged,
            restored_until_ms: None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileHorizonOperatingInputDto {
    pub condition: MobileHorizonConnectionConditionDto,
    pub vehicle_kind: MobileVehicleKindDto,
    pub operating_state: Option<RideOperatingState>,
    pub charge_mode: Option<MobileChargeModeDto>,
    pub speed_mm_per_s: Option<u32>,
    pub power_milliwatts: Option<i64>,
    pub battery_percent: Option<u8>,
    pub is_refloat_package: bool,
    pub footpad_active: bool,
}

fn core_operating_input(v: MobileHorizonOperatingInputDto) -> HorizonOperatingInput {
    HorizonOperatingInput {
        condition: v.condition.into(),
        vehicle_kind: VehicleKind::from(v.vehicle_kind),
        operating_state: v.operating_state.map(core_operating_state),
        charge_mode: v.charge_mode.map(core_charge_mode),
        speed_mm_per_s: v.speed_mm_per_s,
        power_milliwatts: v.power_milliwatts,
        battery_percent: v.battery_percent,
        is_refloat_package: v.is_refloat_package,
        footpad_active: v.footpad_active,
    }
}

mod operating;
pub use operating::*;

#[uniffi::export]
#[must_use]
pub fn mobile_project_horizon_operating_state(
    input: MobileHorizonOperatingInputDto,
) -> MobileHorizonOperatingProjectionDto {
    HorizonOperatingTracker::new()
        .update(core_operating_input(input))
        .into()
}

#[uniffi::export]
#[must_use]
pub fn mobile_horizon_ride_mode(vehicle_kind: MobileVehicleKindDto) -> MobileHorizonRideModeDto {
    horizon_ride_mode(VehicleKind::from(vehicle_kind)).into()
}

/// Generation-bound inputs for resolving Horizon's layout mode and field availability.
#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileHorizonRideLayoutInputDto {
    pub connection_generation: u64,
    pub vehicle_kind: MobileVehicleKindDto,
    pub is_refloat_package: bool,
    pub speed_available: bool,
    pub battery_available: bool,
    pub headroom_available: bool,
    pub power_available: bool,
    pub footpad_available: bool,
    /// Dashboard guidance before applying the active Ride layout and freshness.
    #[uniffi(default = None)]
    pub acceleration_guidance: Option<crate::MobileRiderAccelerationGuidanceDto>,
}

impl From<MobileHorizonRideLayoutInputDto> for HorizonRideLayoutInput {
    fn from(v: MobileHorizonRideLayoutInputDto) -> Self {
        Self {
            connection_generation: v.connection_generation,
            vehicle_kind: VehicleKind::from(v.vehicle_kind),
            is_refloat_package: v.is_refloat_package,
            speed_available: v.speed_available,
            battery_available: v.battery_available,
            headroom_available: v.headroom_available,
            power_available: v.power_available,
            acceleration_guidance: v.acceleration_guidance.map(|value| match value {
                crate::MobileRiderAccelerationGuidanceDto::NoWarning => {
                    cutout_core::RiderAccelerationGuidance::NoWarning
                }
                crate::MobileRiderAccelerationGuidanceDto::ReduceAcceleration => {
                    cutout_core::RiderAccelerationGuidance::ReduceAcceleration
                }
            }),
            footpad_available: v.footpad_available,
        }
    }
}

/// Generation-bound Horizon layout visibility and availability projection.
#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileHorizonRideLayoutProjectionDto {
    pub connection_generation: u64,
    pub resolved_vehicle_kind: MobileVehicleKindDto,
    pub mode: MobileHorizonRideModeDto,
    pub speed_available: bool,
    pub battery_available: bool,
    pub shows_headroom: bool,
    pub shows_power_flow: bool,
    pub shows_footpad: bool,
    pub allows_headroom_warnings: bool,
    pub shows_efficiency_and_range: bool,
    pub shows_trip: bool,
    pub headroom_available: bool,
    pub power_available: bool,
    pub footpad_available: bool,
    /// Dashboard guidance after applying the active Ride layout and freshness.
    pub acceleration_guidance: crate::MobileRiderAccelerationGuidanceDto,
}

impl From<HorizonRideLayoutProjection> for MobileHorizonRideLayoutProjectionDto {
    fn from(v: HorizonRideLayoutProjection) -> Self {
        Self {
            connection_generation: v.connection_generation,
            resolved_vehicle_kind: v.resolved_vehicle_kind.into(),
            mode: v.mode.into(),
            speed_available: v.speed_available,
            battery_available: v.battery_available,
            shows_headroom: v.shows_headroom,
            shows_power_flow: v.shows_power_flow,
            shows_footpad: v.shows_footpad,
            allows_headroom_warnings: v.allows_headroom_warnings,
            acceleration_guidance: v.acceleration_guidance.into(),
            shows_efficiency_and_range: v.shows_efficiency_and_range,
            shows_trip: v.shows_trip,
            headroom_available: v.headroom_available,
            power_available: v.power_available,
            footpad_available: v.footpad_available,
        }
    }
}

/// The controller's reading set is separate from the vehicle's physical capabilities.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileRideDisplayKindDto {
    Euc,
    StandardVesc,
    BalanceVesc,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileRideVehicleDto {
    pub vehicle_kind: MobileVehicleKindDto,
    pub display_kind: MobileRideDisplayKindDto,
    pub shows_footpad: bool,
}

fn is_balance_package(application: Option<crate::MobileVescApplicationDiscoveryDto>) -> bool {
    use crate::MobileVescApplicationDiscoveryDto as App;
    match application {
        Some(App::Refloat | App::Float) => true,
        _ => false,
    }
}

/// Resolve the identity once for Ride, Watch, diagnostics and vehicle preferences.
/// Raw sensor values are deliberately absent from this interface.
#[uniffi::export]
#[must_use]
pub fn mobile_ride_vehicle(
    vehicle_kind: MobileVehicleKindDto,
    protocol_family: Option<crate::MobileProtocolFamilyDto>,
    vesc_application: Option<crate::MobileVescApplicationDiscoveryDto>,
) -> MobileRideVehicleDto {
    use crate::{MobileProtocolFamilyDto as Protocol, MobileVescApplicationDiscoveryDto as App};
    use MobileRideDisplayKindDto as Display;
    let display_kind = match protocol_family {
        Some(Protocol::VeteranLeaperkimNosfet | Protocol::BegodeGotway) => Display::Euc,
        Some(Protocol::Catalog) if vehicle_kind == MobileVehicleKindDto::ElectricUnicycle => {
            Display::Euc
        }
        Some(Protocol::Vesc) if is_balance_package(vesc_application) => Display::BalanceVesc,
        Some(Protocol::Vesc) if vesc_application == Some(App::Absent) => Display::StandardVesc,
        Some(Protocol::Vesc | Protocol::Backfire | Protocol::Catalog) | None => Display::Unknown,
    };
    let kind =
        resolve_horizon_vehicle_kind(vehicle_kind.into(), display_kind == Display::BalanceVesc);
    MobileRideVehicleDto {
        vehicle_kind: kind.into(),
        display_kind,
        shows_footpad: cutout_core::ride_supports_footpad(kind),
    }
}

/// Balance firmware reports direction in the motor speed. Other instruments retain signed speed.
#[uniffi::export]
#[must_use]
pub fn mobile_ride_display_speed(raw_mm_per_s: i32, display_kind: MobileRideDisplayKindDto) -> i32 {
    match display_kind {
        MobileRideDisplayKindDto::BalanceVesc => raw_mm_per_s.saturating_abs(),
        _ => raw_mm_per_s,
    }
}

/// Resolves Horizon's generation-bound layout visibility and availability projection in Rust.
#[uniffi::export]
#[must_use]
pub fn mobile_resolve_horizon_ride_layout(
    input: MobileHorizonRideLayoutInputDto,
) -> MobileHorizonRideLayoutProjectionDto {
    resolve_horizon_ride_layout(input.into()).into()
}

/// Presentation for a link before Ride has a visible instrument reading.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileRideLinkProgress {
    Idle,
    Connecting,
    Discovering,
    Identifying,
}

/// Render navigation and instruments from the same attempt and link facts.
#[derive(Clone, Copy, Debug, uniffi::Record)]
pub struct MobileRideLinkProjection {
    pub transport_active: bool,
    pub verified: bool,
    /// Navigation effect identity. Repeated frames of the same ride must not reopen Ride.
    pub open_ride_generation: Option<u64>,
    pub return_to_picker: bool,
    pub progress: MobileRideLinkProgress,
    pub condition: MobileHorizonConnectionConditionDto,
}

pub(crate) fn verified_attempt(link: &crate::MobileConnectionAttemptSnapshotDto) -> bool {
    link.readiness == crate::MobileConnectionReadinessDto::Verified
        && link.transport == crate::MobileConnectionTransportStateDto::Connected
        && link
            .token
            .as_ref()
            .is_some_and(|token| token.generation == link.generation)
}

/// Project a live transport or a demo. A verified link can enter Ride before telemetry.
#[uniffi::export]
#[must_use]
#[allow(
    clippy::needless_pass_by_value,
    clippy::similar_names,
    reason = "UniFFI exports own option records and parameter names are part of the Swift/Kotlin ABI"
)]
pub fn mobile_ride_link_projection(
    stage: Option<crate::MobileLinkStageDto>,
    attempt: Option<crate::MobileConnectionAttemptSnapshotDto>,
    demo_lost: Option<bool>,
    has_readings: bool,
    stale: bool,
) -> MobileRideLinkProjection {
    use crate::MobileLinkStageDto as Stage;
    use MobileHorizonConnectionStateDto as HorizonState;
    use MobileRideLinkProgress as Progress;
    let verified = attempt
        .as_ref()
        .map_or(stage == Some(Stage::Live), verified_attempt);
    let progress = match stage {
        Some(Stage::Connecting | Stage::Retrying) => Progress::Connecting,
        Some(Stage::Discovering) => Progress::Discovering,
        Some(Stage::Identified | Stage::Subscribing | Stage::Live) => Progress::Identifying,
        Some(
            Stage::Starting
            | Stage::Scanning
            | Stage::PermissionDenied
            | Stage::Unavailable
            | Stage::Failed
            | Stage::Capturing,
        )
        | None => Progress::Idle,
    };
    let connection_state = if let Some(is_lost) = demo_lost {
        HorizonState::Demo { is_lost }
    } else if verified {
        if has_readings {
            HorizonState::VerifiedTelemetry { is_stale: stale }
        } else {
            HorizonState::WaitingForData
        }
    } else if stage == Some(Stage::Retrying) {
        HorizonState::Reconnecting
    } else if progress == Progress::Idle {
        HorizonState::Disconnected
    } else {
        HorizonState::Connecting
    };
    MobileRideLinkProjection {
        transport_active: attempt.as_ref().is_some_and(|link| {
            link.transport != crate::MobileConnectionTransportStateDto::Disconnected
        }),
        open_ride_generation: attempt
            .as_ref()
            .filter(|_| verified && demo_lost.is_none())
            .map(|link| link.generation),
        verified,
        return_to_picker: demo_lost.is_none() && !verified && progress == Progress::Idle,
        progress,
        condition: mobile_resolve_horizon_connection_condition(connection_state),
    }
}

/// A zero reading is present. A timestamp alone does not make an empty snapshot visible.
#[derive(Clone, Copy, Debug, Default, uniffi::Record)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "UniFFI record exposes independent telemetry reading presence flags"
)]
pub struct MobileRideReadingPresence {
    pub speed: bool,
    pub voltage: bool,
    pub battery_current: bool,
    pub motor_current: bool,
    pub power: bool,
    pub controller_temperature: bool,
    pub motor_temperature: bool,
    pub battery_temperature: bool,
    pub pwm: bool,
    pub footpad: bool,
    pub pitch: bool,
    pub roll: bool,
    pub reported_level: bool,
    pub estimated_level: bool,
}

#[uniffi::export]
#[must_use]
pub fn mobile_ride_has_readings(values: MobileRideReadingPresence) -> bool {
    values.speed
        || values.voltage
        || values.battery_current
        || values.motor_current
        || values.power
        || values.controller_temperature
        || values.motor_temperature
        || values.battery_temperature
        || values.pwm
        || values.footpad
        || values.pitch
        || values.roll
        || values.reported_level
        || values.estimated_level
}

#[cfg(test)]
mod mobile_link_tests {
    use super::*;
    use crate::MobileLinkStageDto as Stage;
    use MobileHorizonConnectionConditionDto as Condition;

    #[test]
    fn late_attempt_and_demo_dropouts_cannot_open_a_live_ride() {
        let mut attempt = crate::MobileConnectionAttemptSnapshotDto {
            generation: 4,
            revision: 1,
            token: Some(crate::MobileConnectionAttemptTokenDto {
                generation: 3,
                platform_identifier: "wheel".into(),
            }),
            readiness: crate::MobileConnectionReadinessDto::Verified,
            transport: crate::MobileConnectionTransportStateDto::Connected,
            deadline_ms: None,
        };
        let project = |attempt| {
            mobile_ride_link_projection(Some(Stage::Live), Some(attempt), None, false, false)
        };
        let late = project(attempt.clone());
        assert!(!late.verified);
        assert_eq!(late.open_ride_generation, None);
        attempt.generation = 3;
        let current = project(attempt);
        assert!(current.verified);
        assert_eq!(current.open_ride_generation, Some(3));
        let demo = mobile_ride_link_projection(None, None, Some(true), true, false);
        assert!(!demo.verified && !demo.return_to_picker);
        assert_eq!(demo.condition, Condition::SignalLost);
    }

    #[test]
    fn live_before_speed_and_reconnect_are_distinct_from_disconnect() {
        let project =
            |stage, data, stale| mobile_ride_link_projection(Some(stage), None, None, data, stale);
        let waiting = project(Stage::Live, false, true);
        assert!(waiting.verified);
        assert!(!waiting.return_to_picker);
        assert_eq!(waiting.condition, Condition::WaitingForData);
        assert_eq!(project(Stage::Live, true, false).condition, Condition::Live);
        assert_eq!(
            project(Stage::Live, true, true).condition,
            Condition::DataStale
        );
        assert_eq!(
            project(Stage::Retrying, false, true).condition,
            Condition::Reconnecting
        );
        assert!(project(Stage::Failed, true, false).return_to_picker);
        assert!(!project(Stage::Subscribing, false, false).return_to_picker);
        assert!(!mobile_ride_has_readings(
            MobileRideReadingPresence::default()
        ));
        assert!(mobile_ride_has_readings(MobileRideReadingPresence {
            speed: true,
            ..Default::default()
        }));
    }
}

/// Resolves Horizon connection readiness from a structured [`MobileHorizonConnectionStateDto`].
#[uniffi::export]
#[must_use]
pub fn mobile_resolve_horizon_connection_condition(
    state: MobileHorizonConnectionStateDto,
) -> MobileHorizonConnectionConditionDto {
    resolve_horizon_connection_condition(state.into()).into()
}

/// Resolves Horizon cockpit margin or banner severity in Rust.
#[uniffi::export]
#[must_use]
pub fn mobile_resolve_horizon_margin_severity(
    input: MobileHorizonMarginInputDto,
) -> MobileHorizonMarginSeverityDto {
    resolve_horizon_margin_severity(HorizonMarginInput {
        headroom_permille: input.headroom_permille,
        alarm_threshold_permille: input.alarm_threshold_permille,
        trend: core_headroom_trend(input.trend),
        is_stale: input.is_stale,
        has_active_warning: input.has_active_warning,
    })
    .into()
}

/// Resolves Watch and Wear headroom severity and border-ring state in Rust.
#[uniffi::export]
#[must_use]
pub fn mobile_resolve_horizon_wrist_margin(
    headroom_permille: Option<u16>,
    is_stale: bool,
    policy: MobileHorizonWristMarginPolicyDto,
) -> MobileHorizonWristMarginProjectionDto {
    resolve_horizon_wrist_margin(headroom_permille, is_stale, policy.into()).into()
}

/// Returns true when live non-charging telemetry has pack and fresh `0..=100` battery evidence.
#[uniffi::export]
#[must_use]
pub fn mobile_horizon_range_learning_eligible(input: MobileHorizonRangeLearningInputDto) -> bool {
    is_range_learning_eligible(core_range_learning_input(input))
}

/// Returns true when the VESC warning indicates a thermal limit or thermal pushback.
#[uniffi::export]
#[must_use]
pub fn mobile_is_thermal_ride_warning(warning: MobileVescRideWarningDto) -> bool {
    is_thermal_ride_warning(RideWarning::from(warning))
}

/// Resolves whether Horizon's final summary slot shows range, hides it for a thermal warning,
/// stays learning-eligible, or is unavailable.
#[uniffi::export]
#[must_use]
pub fn mobile_resolve_horizon_range_slot_decision(
    input: MobileHorizonRangeSlotInputDto,
) -> MobileHorizonRangeSlotDecisionDto {
    resolve_horizon_range_slot_decision(HorizonRangeSlotInput {
        show_estimated_range: input.show_estimated_range,
        warning: input.warning.map(RideWarning::from),
        learning: core_range_learning_input(input.learning),
        efficiency_status: input.efficiency_status.map(core_efficiency_status),
        estimated_range_meters: input.estimated_range_meters,
    })
    .into()
}

#[uniffi::export]
#[must_use]
pub fn mobile_project_horizon_power_flow(
    input: MobileHorizonPowerFlowInputDto,
) -> MobileHorizonPowerFlowDto {
    project_horizon_power_flow(input.into()).into()
}

impl From<MobileHorizonPowerFlowInputDto> for HorizonPowerFlowInput {
    fn from(input: MobileHorizonPowerFlowInputDto) -> Self {
        Self {
            power: core_horizon_power_value(input.power_milliwatts, input.power_source),
            power_domain: input.power_domain.into(),
            power_observed_at_ms: input.power_observed_at_ms,
            reported_power_fallback: input
                .reported_power_fallback_milliwatts
                .map(Power::from_milliwatts),
            reported_power_fallback_observed_at_ms: input.reported_power_fallback_observed_at_ms,
            battery_current: input.battery_current.map(cutout_core::BatteryCurrent::from),
            battery_current_observed_at_ms: input.battery_current_observed_at_ms,
            voltage_observed_at_ms: input.voltage_observed_at_ms,
            operating_state: core_operating_state(input.operating_state),
            speed_mm_per_s: input.speed_mm_per_s,
            speed_observed_at_ms: input.speed_observed_at_ms,
            now_ms: input.now_ms,
        }
    }
}

impl From<cutout_core::HorizonPowerFlowProjection> for MobileHorizonPowerFlowDto {
    fn from(v: cutout_core::HorizonPowerFlowProjection) -> Self {
        Self {
            power_milliwatts: v.power_milliwatts,
            power_source: v.power_source.map(Into::into),
            power_domain: v.power_domain.into(),
            power_observed_at_ms: v.power_observed_at_ms,
            battery_current_observed_at_ms: v.battery_current_observed_at_ms,
            battery_current: v.battery_current.map(Into::into),
            voltage_observed_at_ms: v.voltage_observed_at_ms,
            speed_observed_at_ms: v.speed_observed_at_ms,
            power_freshness: v.power_freshness.into(),
            current_freshness: v.current_freshness.into(),
            display_unit: v.display_unit.map(Into::into),
            normalized_magnitude_permille: v.normalized_magnitude_permille,
            scale_basis_milliwatts: v.scale_basis_milliwatts,
            state: v.state.into(),
        }
    }
}

fn core_horizon_power_value(
    power_milliwatts: Option<i64>,
    source: Option<crate::MobileRiderPowerSourceDto>,
) -> RiderPowerValue {
    let Some(power_milliwatts) = power_milliwatts else {
        return RiderPowerValue::Unavailable;
    };
    let power = Power::from_milliwatts(power_milliwatts);
    match source {
        Some(crate::MobileRiderPowerSourceDto::CalculatedPackCurrent) => {
            RiderPowerValue::CalculatedPackCurrent(power)
        }
        Some(crate::MobileRiderPowerSourceDto::Reported) => RiderPowerValue::Reported(power),
        Some(crate::MobileRiderPowerSourceDto::Calculated) => {
            RiderPowerValue::Measured(cutout_core::Measured::calculated(power))
        }
        Some(crate::MobileRiderPowerSourceDto::Estimated) => {
            RiderPowerValue::Measured(cutout_core::Measured::estimated(power))
        }
        None => RiderPowerValue::Unavailable,
    }
}

/// Mobile footpad ADC reading with optional trusted normalization scale.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileFootpadAdcReadingDto {
    pub milliunits: i32,
    pub scale_max_milliunits: Option<u16>,
}

/// Mobile footpad telemetry with trusted ADC scale metadata.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileFootpadTelemetryV2Dto {
    pub state: u8,
    pub contact_state: Option<crate::MobileFootpadContactState>,
    pub adc1: Option<MobileFootpadAdcReadingDto>,
    pub adc2: Option<MobileFootpadAdcReadingDto>,
}

/// Typed input for footpad ridge projection with independent observation times.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileHorizonFootpadRidgeInputDto {
    pub vehicle_kind: MobileVehicleKindDto,
    pub footpad: Option<MobileFootpadTelemetryV2Dto>,
    pub contact_observed_at_ms: Option<u64>,
    pub adc1_observed_at_ms: Option<u64>,
    pub adc2_observed_at_ms: Option<u64>,
    pub now_ms: u64,
}

fn horizon_footpad_ridge_to_mobile(
    v: HorizonFootpadRidgeProjection,
) -> MobileHorizonFootpadRidgeDto {
    MobileHorizonFootpadRidgeDto {
        mode: match v.mode {
            HorizonFootpadRidgeMode::Hidden => MobileHorizonFootpadRidgeModeDto::Hidden,
            HorizonFootpadRidgeMode::Unavailable => MobileHorizonFootpadRidgeModeDto::Unavailable,
            HorizonFootpadRidgeMode::ContactOnly => MobileHorizonFootpadRidgeModeDto::ContactOnly,
            HorizonFootpadRidgeMode::Analog => MobileHorizonFootpadRidgeModeDto::Analog,
        },
        contact_summary: match v.contact_summary {
            HorizonFootpadContactSummary::BothActive => {
                MobileHorizonFootpadContactSummaryDto::BothActive
            }
            HorizonFootpadContactSummary::LeftOnly => {
                MobileHorizonFootpadContactSummaryDto::LeftOnly
            }
            HorizonFootpadContactSummary::RightOnly => {
                MobileHorizonFootpadContactSummaryDto::RightOnly
            }
            HorizonFootpadContactSummary::NoContact => {
                MobileHorizonFootpadContactSummaryDto::NoContact
            }
            HorizonFootpadContactSummary::Unavailable => {
                MobileHorizonFootpadContactSummaryDto::Unavailable
            }
        },
        left_contact: v.left_contact,
        right_contact: v.right_contact,
        left_glow_permille: v.left_glow_permille,
        right_glow_permille: v.right_glow_permille,
        left_channel_available: v.left_channel_available,
        right_channel_available: v.right_channel_available,
    }
}

#[uniffi::export]
#[must_use]
pub fn mobile_project_horizon_footpad_ridge_timed(
    input: MobileHorizonFootpadRidgeInputDto,
) -> MobileHorizonFootpadRidgeDto {
    let footpad = input.footpad.map(|v| FootpadTelemetry {
        state: v.state,
        contact_state: v.contact_state.map(|contact| match contact {
            crate::MobileFootpadContactState::None => FootpadContactState::None,
            crate::MobileFootpadContactState::Left => FootpadContactState::Left,
            crate::MobileFootpadContactState::Right => FootpadContactState::Right,
            crate::MobileFootpadContactState::Both => FootpadContactState::Both,
        }),
        adc1: v.adc1.map(|r| FootpadAdcReading {
            milliunits: r.milliunits,
            scale_max_milliunits: r.scale_max_milliunits,
        }),
        adc2: v.adc2.map(|r| FootpadAdcReading {
            milliunits: r.milliunits,
            scale_max_milliunits: r.scale_max_milliunits,
        }),
    });
    let v = project_horizon_footpad_ridge_input(HorizonFootpadRidgeInput {
        vehicle_kind: VehicleKind::from(input.vehicle_kind),
        footpad,
        contact_observed_at_ms: input.contact_observed_at_ms,
        adc1_observed_at_ms: input.adc1_observed_at_ms,
        adc2_observed_at_ms: input.adc2_observed_at_ms,
        now_ms: input.now_ms,
    });
    horizon_footpad_ridge_to_mobile(v)
}

#[uniffi::export]
impl RideDatabaseHandle {
    /// Loads the per-device Horizon scene, defaulting to Summer at Sunset.
    ///
    /// # Errors
    /// Returns [`MobileRideDatabaseError`] when the device identity is invalid, the database is
    /// closed, or stored scene values cannot be decoded.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI exported methods take owned String parameters"
    )]
    pub fn horizon_scene_preferences(
        &self,
        device_identity: String,
    ) -> Result<MobileHorizonScenePreferencesDto, MobileRideDatabaseError> {
        self.inner
            .horizon_scene_preferences(&device_identity)
            .map(Into::into)
            .map_err(map_ride_database_error)
    }

    /// Saves the per-device Horizon scene selection.
    ///
    /// # Errors
    /// Returns [`MobileRideDatabaseError`] when the device identity is invalid, the database is
    /// closed, or SQLite cannot persist the preference row.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI exported methods take owned String parameters"
    )]
    pub fn save_horizon_scene_preferences(
        &self,
        device_identity: String,
        preferences: MobileHorizonScenePreferencesDto,
    ) -> Result<MobileHorizonScenePreferencesDto, MobileRideDatabaseError> {
        self.inner
            .save_horizon_scene_preferences(&device_identity, preferences.into())
            .map(Into::into)
            .map_err(map_ride_database_error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrist_frame_rejects_replaced_tokens_and_uses_one_clock_for_both_transports() {
        let mut input = MobileHorizonWristInputDto {
            display_is_live: false,
            connection: Some(crate::MobileConnectionAttemptSnapshotDto {
                generation: 3,
                revision: 7,
                token: Some(crate::MobileConnectionAttemptTokenDto {
                    generation: 3,
                    platform_identifier: "board".to_owned(),
                }),
                readiness: crate::MobileConnectionReadinessDto::Verified,
                transport: crate::MobileConnectionTransportStateDto::Connected,
                deadline_ms: None,
            }),
            speed_mm_per_s: Some(0),
            speed_at_ms: Some(4_950),
            pwm_permille: None,
            pwm_at_ms: Some(3_010),
            trip_distance_mm: Some(10_000),
            reported: None,
            estimated: Some(MobileHorizonBatteryReadingDto {
                percent: 72,
                observed_at_ms: Some(4_200),
            }),
            sample_at_ms: Some(4_900),
            voltage_at_ms: Some(4_800),
            current_at_ms: None,
            power_at_ms: None,
            motor_temperature_at_ms: None,
            controller_temperature_at_ms: None,
            footpad_contact_at_ms: None,
            footpad_adc1_at_ms: None,
            footpad_adc2_at_ms: None,
            now_ms: 5_000,
            now_epoch_ms: 50_000,
        };
        let frame = mobile_resolve_horizon_wrist_frame(input.clone());
        assert_eq!(frame.speed_mm_per_s, Some(0));
        assert_eq!(frame.battery.unwrap().percent, 72);
        assert!(frame.sample_fresh);
        assert!(frame.voltage_fresh);
        assert!(!frame.current_fresh);
        assert_eq!(frame.observed_epoch_ms, 49_200);
        assert_eq!(frame.valid_until_epoch_ms, 51_200);
        assert_eq!(
            frame.max_age_ms,
            cutout_core::RIDE_SESSION_STALE_AFTER.as_milliseconds()
        );
        assert_eq!(frame.max_clock_skew_ms, HORIZON_WRIST_MAX_CLOCK_SKEW_MS);
        assert!(
            u64::try_from(frame.valid_until_epoch_ms - frame.now_epoch_ms)
                .is_ok_and(|remaining| remaining <= frame.max_age_ms)
        );
        input.connection.as_mut().unwrap().generation += 1;
        let stale = mobile_resolve_horizon_wrist_frame(input);
        assert!(!stale.connected);
        assert_eq!(stale.speed_mm_per_s, None);
        assert_eq!(stale.battery, None);
        assert_eq!(stale.trip_distance_mm, None);
        assert_eq!(stale.valid_until_epoch_ms, stale.now_epoch_ms);
        assert_eq!(stale.max_age_ms, frame.max_age_ms);
        assert_eq!(stale.max_clock_skew_ms, frame.max_clock_skew_ms);
    }

    #[test]
    fn ride_mode_selects_balance_and_drive_for_vehicle_catalog() {
        assert_eq!(
            mobile_horizon_ride_mode(MobileVehicleKindDto::Unknown),
            MobileHorizonRideModeDto::Unavailable
        );
        for (kind, expected) in [
            (
                MobileVehicleKindDto::ElectricUnicycle,
                MobileHorizonRideModeDto::Balance,
            ),
            (
                MobileVehicleKindDto::Onewheel,
                MobileHorizonRideModeDto::Balance,
            ),
            (
                MobileVehicleKindDto::Eskate,
                MobileHorizonRideModeDto::Drive,
            ),
            (
                MobileVehicleKindDto::Scooter,
                MobileHorizonRideModeDto::Drive,
            ),
            (MobileVehicleKindDto::Ebike, MobileHorizonRideModeDto::Drive),
            (MobileVehicleKindDto::Emoto, MobileHorizonRideModeDto::Drive),
        ] {
            assert_eq!(mobile_horizon_ride_mode(kind), expected);
        }
    }

    #[test]
    fn vehicle_kind_resolution_preserves_all_six_kinds_and_promotes_only_identified_refloat() {
        use crate::{MobileProtocolFamilyDto as P, MobileVescApplicationDiscoveryDto as App};
        use MobileRideDisplayKindDto as D;
        use MobileVehicleKindDto as K;
        for kind in [
            K::ElectricUnicycle,
            K::Onewheel,
            K::Eskate,
            K::Scooter,
            K::Ebike,
            K::Emoto,
            K::Unknown,
        ] {
            for (application, display) in [
                (Some(App::Refloat), D::BalanceVesc),
                (Some(App::Float), D::BalanceVesc),
                (Some(App::Absent), D::StandardVesc),
                (Some(App::Pending), D::Unknown),
                (None, D::Unknown),
            ] {
                let result = mobile_ride_vehicle(kind, Some(P::Vesc), application);
                let expected = if kind == K::Unknown && display == D::BalanceVesc {
                    K::Onewheel
                } else {
                    kind
                };
                assert_eq!(result.vehicle_kind, expected);
                assert_eq!(result.display_kind, display);
                assert_eq!(result.shows_footpad, expected == K::Onewheel);
            }
            let catalog = mobile_ride_vehicle(kind, Some(P::Catalog), Some(App::Refloat));
            assert_eq!(catalog.vehicle_kind, kind);
            assert_eq!(
                catalog.display_kind,
                if kind == K::ElectricUnicycle {
                    D::Euc
                } else {
                    D::Unknown
                }
            );
        }
        assert_eq!(mobile_ride_display_speed(-100, D::StandardVesc), -100);
        assert_eq!(mobile_ride_display_speed(-100, D::BalanceVesc), 100);
        assert_eq!(
            mobile_ride_display_speed(i32::MIN, D::BalanceVesc),
            i32::MAX
        );
    }

    fn power_flow_input() -> MobileHorizonPowerFlowInputDto {
        MobileHorizonPowerFlowInputDto {
            power_milliwatts: Some(900_000),
            power_source: Some(crate::MobileRiderPowerSourceDto::Reported),
            power_domain: crate::MobilePowerMeasurementDomainDto::BatteryPack,
            power_observed_at_ms: Some(9_000),
            reported_power_fallback_milliwatts: None,
            reported_power_fallback_observed_at_ms: None,
            battery_current: Some(crate::BatteryCurrent::CurrentOut { milliamps: 100 }),
            battery_current_observed_at_ms: Some(9_000),
            voltage_observed_at_ms: Some(9_000),
            operating_state: RideOperatingState::Riding,
            speed_mm_per_s: Some(5_000),
            speed_observed_at_ms: Some(9_000),
            now_ms: 10_000,
        }
    }

    fn efficiency_scope(
        generation: u64,
        vehicle_kind: MobileVehicleKindDto,
        pack_revision: Option<u64>,
    ) -> MobileRideEfficiencyScopeDto {
        MobileRideEfficiencyScopeDto {
            attempt: Some(crate::MobileConnectionAttemptTokenDto {
                generation,
                platform_identifier: "wheel-a".to_owned(),
            }),
            vehicle_kind,
            pack_revision,
            vesc_application: None,
        }
    }

    fn default_efficiency_scope() -> MobileRideEfficiencyScopeDto {
        efficiency_scope(1, MobileVehicleKindDto::Onewheel, Some(1))
    }

    fn observe_efficiency(
        tracker: &MobileRideEfficiencyTrackerHandle,
        scope: MobileRideEfficiencyScopeDto,
        at: u64,
        power_mw: i64,
        speed_mm_per_s: u32,
        battery: Option<(u8, Option<u64>)>,
        pack_capacity_wh: Option<u32>,
    ) -> MobileHorizonPowerFlowDto {
        let battery_current = match power_mw.cmp(&0) {
            std::cmp::Ordering::Greater => crate::BatteryCurrent::CurrentOut { milliamps: 100 },
            std::cmp::Ordering::Less => crate::BatteryCurrent::CurrentIn { milliamps: 100 },
            std::cmp::Ordering::Equal => crate::BatteryCurrent::Zero,
        };
        let (battery_percent, battery_observed_at_ms) = match battery {
            Some((percent, observed_at_ms)) => (Some(percent), observed_at_ms),
            None => (None, None),
        };
        tracker.observe_horizon(
            MobileHorizonPowerFlowInputDto {
                power_milliwatts: Some(power_mw),
                power_source: Some(crate::MobileRiderPowerSourceDto::Reported),
                power_domain: crate::MobilePowerMeasurementDomainDto::BatteryPack,
                power_observed_at_ms: Some(at),
                reported_power_fallback_milliwatts: None,
                reported_power_fallback_observed_at_ms: None,
                battery_current: Some(battery_current),
                battery_current_observed_at_ms: Some(at),
                voltage_observed_at_ms: Some(at),
                operating_state: RideOperatingState::Riding,
                speed_mm_per_s: Some(speed_mm_per_s),
                speed_observed_at_ms: Some(at),
                now_ms: at,
            },
            scope,
            None,
            battery_percent,
            pack_capacity_wh,
            battery_observed_at_ms,
        )
    }

    #[test]
    fn ride_efficiency_uses_the_speed_clock_and_preserves_the_independent_rail() {
        let tracker = MobileRideEfficiencyTrackerHandle::new();
        let scope = default_efficiency_scope();
        let mut input = power_flow_input();
        input.speed_observed_at_ms = Some(input.now_ms - 2_001);
        let rail = tracker.observe_horizon(input, scope.clone(), None, None, None, None);
        assert_eq!(rail, mobile_project_horizon_power_flow(input));
        assert_eq!(
            tracker.ride_projection(input.now_ms, false).status,
            MobileRideEfficiencyStatusDto::Unavailable
        );
        input.speed_observed_at_ms = Some(input.now_ms - 2_000);
        let _ = tracker.observe_horizon(input, scope, None, None, None, None);
        assert_eq!(
            tracker.ride_projection(input.now_ms, false).status,
            MobileRideEfficiencyStatusDto::Learning
        );
    }

    #[test]
    fn contradictory_reported_power_sign_withholds_direction_and_track() {
        let mut input = power_flow_input();
        input.power_milliwatts = Some(-1_250_000);
        let draw = mobile_project_horizon_power_flow(input);
        assert_eq!(draw.state, MobileHorizonPowerFlowStateDto::UnknownDirection);
        assert_eq!(draw.power_milliwatts, Some(-1_250_000));
        assert_eq!(
            draw.power_source,
            Some(crate::MobileRiderPowerSourceDto::Reported)
        );
        assert_eq!(
            draw.power_freshness,
            MobileHorizonPowerFlowFreshnessDto::Fresh
        );
        assert_eq!(
            draw.current_freshness,
            MobileHorizonPowerFlowFreshnessDto::Fresh
        );
        assert_eq!(
            draw.display_unit,
            Some(MobileHorizonPowerDisplayUnitDto::Kilowatts)
        );
        assert_eq!(draw.normalized_magnitude_permille, 0);
        assert_eq!(draw.scale_basis_milliwatts, 5_000_000);
        assert_eq!(draw.power_observed_at_ms, Some(9_000));
        assert_eq!(draw.battery_current_observed_at_ms, Some(9_000));

        let mut input = power_flow_input();
        input.power_milliwatts = Some(5);
        let tiny = mobile_project_horizon_power_flow(input);
        assert_eq!(tiny.normalized_magnitude_permille, 1);
        assert_eq!(
            tiny.display_unit,
            Some(MobileHorizonPowerDisplayUnitDto::Watts)
        );
        assert_eq!(tiny.state, MobileHorizonPowerFlowStateDto::Draw);
    }

    #[test]
    fn signed_power_changes_units_symmetrically_and_preserves_saturated_values() {
        use MobileHorizonPowerDisplayUnitDto::{Kilowatts, Watts};
        for (sign, current, state) in [
            (
                1_i64,
                crate::BatteryCurrent::CurrentOut { milliamps: 100 },
                MobileHorizonPowerFlowStateDto::Draw,
            ),
            (
                -1,
                crate::BatteryCurrent::CurrentIn { milliamps: 100 },
                MobileHorizonPowerFlowStateDto::Regen,
            ),
        ] {
            for (magnitude, unit, track) in [
                (999_999, Watts, 447),
                (1_000_000, Kilowatts, 447),
                (7_000_000, Kilowatts, 1_000),
            ] {
                let power = Some(sign * magnitude);
                let rail = mobile_project_horizon_power_flow(MobileHorizonPowerFlowInputDto {
                    power_milliwatts: power,
                    battery_current: Some(current),
                    ..power_flow_input()
                });
                assert_eq!(rail.power_milliwatts, power);
                assert_eq!(rail.state, state);
                assert_eq!(rail.display_unit, Some(unit));
                assert_eq!(rail.normalized_magnitude_permille, track);
            }
        }
    }

    #[test]
    fn power_flow_distinguishes_coasting_regen_charging_idle_and_measured_zero() {
        let mut input = power_flow_input();
        input.power_milliwatts = Some(0);
        input.battery_current = Some(crate::BatteryCurrent::Zero);
        assert_eq!(
            mobile_project_horizon_power_flow(input).state,
            MobileHorizonPowerFlowStateDto::Coasting
        );

        let mut input = power_flow_input();
        input.power_milliwatts = Some(-640_000);
        input.battery_current = Some(crate::BatteryCurrent::CurrentIn { milliamps: 100 });
        assert_eq!(
            mobile_project_horizon_power_flow(input).state,
            MobileHorizonPowerFlowStateDto::Regen
        );

        let mut input = power_flow_input();
        input.power_milliwatts = Some(-640_000);
        input.battery_current = Some(crate::BatteryCurrent::CurrentIn { milliamps: 100 });
        input.operating_state = RideOperatingState::Charging;
        input.speed_mm_per_s = Some(0);
        let charging = mobile_project_horizon_power_flow(input);
        assert_eq!(charging.state, MobileHorizonPowerFlowStateDto::Charging);
        assert_eq!(charging.normalized_magnitude_permille, 0);

        let mut input = power_flow_input();
        input.power_milliwatts = Some(18_000);
        input.battery_current = Some(crate::BatteryCurrent::CurrentOut { milliamps: 100 });
        input.operating_state = RideOperatingState::Standing;
        input.speed_mm_per_s = Some(0);
        let idle = mobile_project_horizon_power_flow(input);
        assert_eq!(idle.state, MobileHorizonPowerFlowStateDto::Idle);
        assert_ne!(idle.normalized_magnitude_permille, 0);

        let mut input = power_flow_input();
        input.power_milliwatts = Some(0);
        input.battery_current = Some(crate::BatteryCurrent::Zero);
        input.operating_state = RideOperatingState::Standing;
        input.speed_mm_per_s = Some(0);
        let stopped = mobile_project_horizon_power_flow(input);
        assert_eq!(stopped.state, MobileHorizonPowerFlowStateDto::StoppedZero);
        assert_eq!(stopped.normalized_magnitude_permille, 0);
    }

    #[test]
    fn charging_state_does_not_override_battery_current_flow_direction() {
        let mut input = power_flow_input();
        input.operating_state = RideOperatingState::Charging;
        input.battery_current = Some(crate::BatteryCurrent::CurrentOut { milliamps: 100 });
        assert_eq!(
            mobile_project_horizon_power_flow(input).state,
            MobileHorizonPowerFlowStateDto::Draw
        );

        input.battery_current = Some(crate::BatteryCurrent::Unknown { milliamps: 100 });
        assert_eq!(
            mobile_project_horizon_power_flow(input).state,
            MobileHorizonPowerFlowStateDto::UnknownDirection
        );

        input.power_milliwatts = Some(0);
        input.battery_current = Some(crate::BatteryCurrent::Zero);
        assert_eq!(
            mobile_project_horizon_power_flow(input).state,
            MobileHorizonPowerFlowStateDto::Coasting
        );

        input.power_milliwatts = Some(-640_000);
        input.battery_current = Some(crate::BatteryCurrent::CurrentIn { milliamps: 100 });
        input.speed_mm_per_s = Some(0);
        assert_eq!(
            mobile_project_horizon_power_flow(input).state,
            MobileHorizonPowerFlowStateDto::Charging
        );

        input.battery_current_observed_at_ms = Some(4_999);
        assert_eq!(
            mobile_project_horizon_power_flow(input).state,
            MobileHorizonPowerFlowStateDto::UnknownDirection
        );
    }

    #[test]
    fn power_flow_preserves_unknown_direction_value_and_clears_stale_track() {
        let mut input = power_flow_input();
        input.power_milliwatts = Some(-500_000);
        input.battery_current = Some(crate::BatteryCurrent::Unknown { milliamps: 100 });
        let unknown = mobile_project_horizon_power_flow(input);
        assert_eq!(
            unknown.state,
            MobileHorizonPowerFlowStateDto::UnknownDirection
        );
        assert_eq!(unknown.power_milliwatts, Some(-500_000));
        assert_eq!(
            unknown.current_freshness,
            MobileHorizonPowerFlowFreshnessDto::Fresh
        );
        assert_eq!(unknown.normalized_magnitude_permille, 0);

        let mut input = power_flow_input();
        input.battery_current_observed_at_ms = Some(4_999);
        let stale_current = mobile_project_horizon_power_flow(input);
        assert_eq!(
            stale_current.state,
            MobileHorizonPowerFlowStateDto::UnknownDirection
        );
        assert_eq!(stale_current.power_milliwatts, Some(900_000));
        assert_eq!(
            stale_current.current_freshness,
            MobileHorizonPowerFlowFreshnessDto::Stale
        );
        assert_eq!(stale_current.normalized_magnitude_permille, 0);

        let mut input = power_flow_input();
        input.power_observed_at_ms = Some(4_999);
        let stale_power = mobile_project_horizon_power_flow(input);
        assert_eq!(
            stale_power.state,
            MobileHorizonPowerFlowStateDto::Unavailable
        );
        assert_eq!(stale_power.power_milliwatts, None);
        assert_eq!(
            stale_power.power_freshness,
            MobileHorizonPowerFlowFreshnessDto::Stale
        );
        assert_eq!(stale_power.normalized_magnitude_permille, 0);

        let mut input = power_flow_input();
        input.power_observed_at_ms = Some(10_001);
        let future_power = mobile_project_horizon_power_flow(input);
        assert_eq!(
            future_power.state,
            MobileHorizonPowerFlowStateDto::Unavailable
        );
        assert_eq!(
            future_power.power_freshness,
            MobileHorizonPowerFlowFreshnessDto::Stale
        );
        assert_eq!(future_power.normalized_magnitude_permille, 0);
    }

    #[test]
    fn calculated_power_uses_both_dependency_timestamps_and_fallback_source() {
        let mut input = power_flow_input();
        input.power_source = Some(crate::MobileRiderPowerSourceDto::CalculatedPackCurrent);
        input.power_observed_at_ms = None;
        input.battery_current_observed_at_ms = Some(8_000);
        input.voltage_observed_at_ms = Some(9_500);
        let calculated = mobile_project_horizon_power_flow(input);
        assert_eq!(
            calculated.power_source,
            Some(crate::MobileRiderPowerSourceDto::CalculatedPackCurrent)
        );
        assert_eq!(calculated.power_observed_at_ms, Some(8_000));
        assert_eq!(
            calculated.power_freshness,
            MobileHorizonPowerFlowFreshnessDto::Fresh
        );

        input.battery_current_observed_at_ms = Some(4_999);
        let stale_dependency = mobile_project_horizon_power_flow(input);
        assert_eq!(
            stale_dependency.power_freshness,
            MobileHorizonPowerFlowFreshnessDto::Stale
        );
        assert_eq!(stale_dependency.power_milliwatts, None);
        assert_eq!(stale_dependency.normalized_magnitude_permille, 0);

        let mut fallback = power_flow_input();
        fallback.power_source = Some(crate::MobileRiderPowerSourceDto::Estimated);
        fallback.power_observed_at_ms = Some(9_500);
        fallback.battery_current = Some(crate::BatteryCurrent::Unknown { milliamps: 100 });
        let fallback = mobile_project_horizon_power_flow(fallback);
        assert_eq!(
            fallback.power_source,
            Some(crate::MobileRiderPowerSourceDto::Estimated)
        );
        assert_eq!(fallback.power_milliwatts, Some(900_000));
        assert_eq!(
            fallback.state,
            MobileHorizonPowerFlowStateDto::UnknownDirection
        );
    }

    #[test]
    fn stale_calculated_pack_power_fallback_rejects_sign_conflict() {
        let mut input = power_flow_input();
        input.power_milliwatts = Some(1_250_000);
        input.power_source = Some(crate::MobileRiderPowerSourceDto::CalculatedPackCurrent);
        input.power_observed_at_ms = Some(9_900);
        input.reported_power_fallback_milliwatts = Some(-640_000);
        input.reported_power_fallback_observed_at_ms = Some(9_800);
        input.battery_current = Some(crate::BatteryCurrent::CurrentOut { milliamps: 100 });
        input.battery_current_observed_at_ms = Some(4_999);
        input.voltage_observed_at_ms = Some(9_500);

        let fallback = mobile_project_horizon_power_flow(input);
        assert_eq!(
            fallback.power_source,
            Some(crate::MobileRiderPowerSourceDto::Reported)
        );
        assert_eq!(fallback.power_milliwatts, Some(-640_000));
        assert_eq!(fallback.power_observed_at_ms, Some(9_800));
        assert_eq!(
            fallback.power_freshness,
            MobileHorizonPowerFlowFreshnessDto::Fresh
        );
        assert_eq!(
            fallback.current_freshness,
            MobileHorizonPowerFlowFreshnessDto::Stale
        );
        assert_eq!(
            fallback.state,
            MobileHorizonPowerFlowStateDto::UnknownDirection
        );
        assert_eq!(fallback.normalized_magnitude_permille, 0);

        input.battery_current_observed_at_ms = Some(9_000);
        input.voltage_observed_at_ms = Some(4_999);
        let directed = mobile_project_horizon_power_flow(input);
        assert_eq!(
            directed.state,
            MobileHorizonPowerFlowStateDto::UnknownDirection
        );
        assert_eq!(directed.normalized_magnitude_permille, 0);

        input.reported_power_fallback_observed_at_ms = Some(4_999);
        let stale_fallback = mobile_project_horizon_power_flow(input);
        assert_eq!(
            stale_fallback.state,
            MobileHorizonPowerFlowStateDto::Unavailable
        );
        assert_eq!(stale_fallback.power_milliwatts, None);
    }

    #[test]
    fn reported_power_is_only_a_pack_fallback_for_battery_pack_domain() {
        for domain in [
            crate::MobilePowerMeasurementDomainDto::Unknown,
            crate::MobilePowerMeasurementDomainDto::Motor,
            crate::MobilePowerMeasurementDomainDto::Rider,
        ] {
            let mut input = power_flow_input();
            input.power_domain = domain;
            input.power_milliwatts = Some(700_000);
            input.power_source = Some(crate::MobileRiderPowerSourceDto::Reported);
            input.power_observed_at_ms = Some(9_000);
            input.reported_power_fallback_milliwatts = Some(700_000);
            input.reported_power_fallback_observed_at_ms = Some(9_000);
            input.battery_current = None;
            input.battery_current_observed_at_ms = None;
            input.voltage_observed_at_ms = None;

            let projected = mobile_project_horizon_power_flow(input);
            assert_eq!(projected.power_milliwatts, None, "domain {domain:?}");
        }

        let mut pack = power_flow_input();
        pack.power_domain = crate::MobilePowerMeasurementDomainDto::BatteryPack;
        pack.power_milliwatts = Some(700_000);
        pack.power_source = Some(crate::MobileRiderPowerSourceDto::Reported);
        pack.power_observed_at_ms = Some(9_000);
        pack.battery_current = None;
        pack.battery_current_observed_at_ms = None;
        pack.voltage_observed_at_ms = None;
        let projected = mobile_project_horizon_power_flow(pack);
        assert_eq!(projected.power_milliwatts, Some(700_000));
        assert_eq!(
            projected.power_source,
            Some(crate::MobileRiderPowerSourceDto::Reported)
        );
    }

    #[test]
    fn footpad_projection_timed_uses_independent_observation_times_and_trusted_scale() {
        let projection =
            mobile_project_horizon_footpad_ridge_timed(MobileHorizonFootpadRidgeInputDto {
                vehicle_kind: MobileVehicleKindDto::Onewheel,
                footpad: Some(MobileFootpadTelemetryV2Dto {
                    state: 3,
                    contact_state: Some(crate::MobileFootpadContactState::Both),
                    adc1: Some(MobileFootpadAdcReadingDto {
                        milliunits: 0,
                        scale_max_milliunits: Some(4095),
                    }),
                    adc2: Some(MobileFootpadAdcReadingDto {
                        milliunits: 2048,
                        scale_max_milliunits: Some(4095),
                    }),
                }),
                contact_observed_at_ms: Some(10_000),
                adc1_observed_at_ms: Some(10_000),
                adc2_observed_at_ms: Some(7_999),
                now_ms: 10_000,
            });
        assert_eq!(projection.mode, MobileHorizonFootpadRidgeModeDto::Analog);
        assert_eq!(projection.left_glow_permille, 0);
        assert_eq!(
            projection.right_glow_permille, 0,
            "stale ADC2 loses only its own glow"
        );
        assert!(projection.left_contact && projection.right_contact);
    }

    fn timed_footpad_input() -> MobileHorizonFootpadRidgeInputDto {
        MobileHorizonFootpadRidgeInputDto {
            vehicle_kind: MobileVehicleKindDto::Onewheel,
            footpad: Some(MobileFootpadTelemetryV2Dto {
                state: 3,
                contact_state: Some(crate::MobileFootpadContactState::Left),
                adc1: Some(MobileFootpadAdcReadingDto {
                    milliunits: 1_650,
                    scale_max_milliunits: Some(3_300),
                }),
                adc2: Some(MobileFootpadAdcReadingDto {
                    milliunits: 3_300,
                    scale_max_milliunits: Some(3_300),
                }),
            }),
            contact_observed_at_ms: Some(10_000),
            adc1_observed_at_ms: Some(10_000),
            adc2_observed_at_ms: Some(10_000),
            now_ms: 10_000,
        }
    }

    #[test]
    fn footpad_ridge_timed_hides_for_every_kind_that_is_not_a_onewheel() {
        for kind in [
            MobileVehicleKindDto::Unknown,
            MobileVehicleKindDto::ElectricUnicycle,
            MobileVehicleKindDto::Eskate,
            MobileVehicleKindDto::Scooter,
            MobileVehicleKindDto::Ebike,
            MobileVehicleKindDto::Emoto,
        ] {
            let projection =
                mobile_project_horizon_footpad_ridge_timed(MobileHorizonFootpadRidgeInputDto {
                    vehicle_kind: kind,
                    ..timed_footpad_input()
                });
            assert_eq!(
                projection.mode,
                MobileHorizonFootpadRidgeModeDto::Hidden,
                "{kind:?} must not render a footpad surface"
            );
            assert_eq!(
                projection.contact_summary,
                MobileHorizonFootpadContactSummaryDto::Unavailable
            );
            assert_eq!(
                (
                    projection.left_glow_permille,
                    projection.right_glow_permille
                ),
                (0, 0)
            );
            assert!(!projection.left_contact && !projection.right_contact);
        }
    }

    #[test]
    fn footpad_ridge_timed_expires_each_channel_at_the_staleness_boundary() {
        let at_boundary =
            mobile_project_horizon_footpad_ridge_timed(MobileHorizonFootpadRidgeInputDto {
                now_ms: 12_000,
                ..timed_footpad_input()
            });
        assert_eq!(at_boundary.mode, MobileHorizonFootpadRidgeModeDto::Analog);
        assert_eq!(
            (
                at_boundary.left_glow_permille,
                at_boundary.right_glow_permille
            ),
            (500, 1_000)
        );

        let expired =
            mobile_project_horizon_footpad_ridge_timed(MobileHorizonFootpadRidgeInputDto {
                now_ms: 12_001,
                ..timed_footpad_input()
            });
        assert_eq!(expired.mode, MobileHorizonFootpadRidgeModeDto::Unavailable);
        assert_eq!(
            expired.contact_summary,
            MobileHorizonFootpadContactSummaryDto::Unavailable
        );
        assert_eq!(
            (expired.left_glow_permille, expired.right_glow_permille),
            (0, 0)
        );

        let future_adc1 =
            mobile_project_horizon_footpad_ridge_timed(MobileHorizonFootpadRidgeInputDto {
                adc1_observed_at_ms: Some(10_001),
                ..timed_footpad_input()
            });
        assert_eq!(future_adc1.mode, MobileHorizonFootpadRidgeModeDto::Analog);
        assert_eq!(
            future_adc1.left_glow_permille, 0,
            "future ADC1 is not fresh"
        );
        assert_eq!(future_adc1.right_glow_permille, 1_000);
        assert!(!future_adc1.left_channel_available && future_adc1.right_channel_available);
        assert!(future_adc1.left_contact, "contact stays independent");
    }

    #[test]
    fn footpad_ridge_timed_clamps_trusted_readings_and_keeps_zero_valid() {
        let clamped =
            mobile_project_horizon_footpad_ridge_timed(MobileHorizonFootpadRidgeInputDto {
                footpad: Some(MobileFootpadTelemetryV2Dto {
                    state: 3,
                    contact_state: Some(crate::MobileFootpadContactState::Right),
                    adc1: Some(MobileFootpadAdcReadingDto {
                        milliunits: -500,
                        scale_max_milliunits: Some(4_000),
                    }),
                    adc2: Some(MobileFootpadAdcReadingDto {
                        milliunits: 8_000,
                        scale_max_milliunits: Some(4_000),
                    }),
                }),
                ..timed_footpad_input()
            });
        assert_eq!(clamped.mode, MobileHorizonFootpadRidgeModeDto::Analog);
        assert_eq!(
            clamped.contact_summary,
            MobileHorizonFootpadContactSummaryDto::RightOnly
        );
        assert!(!clamped.left_contact && clamped.right_contact);
        assert!(clamped.left_channel_available && clamped.right_channel_available);
        assert_eq!(
            (clamped.left_glow_permille, clamped.right_glow_permille),
            (0, 1_000)
        );

        let untrusted =
            mobile_project_horizon_footpad_ridge_timed(MobileHorizonFootpadRidgeInputDto {
                footpad: Some(MobileFootpadTelemetryV2Dto {
                    state: 3,
                    contact_state: Some(crate::MobileFootpadContactState::Both),
                    adc1: Some(MobileFootpadAdcReadingDto {
                        milliunits: 1_234,
                        scale_max_milliunits: None,
                    }),
                    adc2: Some(MobileFootpadAdcReadingDto {
                        milliunits: 1_234,
                        scale_max_milliunits: Some(0),
                    }),
                }),
                ..timed_footpad_input()
            });
        assert_eq!(
            untrusted.mode,
            MobileHorizonFootpadRidgeModeDto::ContactOnly
        );
        assert_eq!(
            (untrusted.left_glow_permille, untrusted.right_glow_permille),
            (0, 0)
        );
        assert!(untrusted.left_contact && untrusted.right_contact);

        let untrusted_without_contact =
            mobile_project_horizon_footpad_ridge_timed(MobileHorizonFootpadRidgeInputDto {
                footpad: Some(MobileFootpadTelemetryV2Dto {
                    state: 0,
                    contact_state: None,
                    adc1: Some(MobileFootpadAdcReadingDto {
                        milliunits: 3_300,
                        scale_max_milliunits: None,
                    }),
                    adc2: Some(MobileFootpadAdcReadingDto {
                        milliunits: 1_650,
                        scale_max_milliunits: None,
                    }),
                }),
                ..timed_footpad_input()
            });
        assert_eq!(
            untrusted_without_contact.mode,
            MobileHorizonFootpadRidgeModeDto::Unavailable,
            "untrusted ADC without contact is neither analog nor a contact surface"
        );
        assert_eq!(
            untrusted_without_contact.contact_summary,
            MobileHorizonFootpadContactSummaryDto::Unavailable
        );
        assert!(
            !untrusted_without_contact.left_contact && !untrusted_without_contact.right_contact
        );
        assert_eq!(
            (
                untrusted_without_contact.left_glow_permille,
                untrusted_without_contact.right_glow_permille
            ),
            (0, 0)
        );
        assert_footpad_zero_reading_stays_analog();
    }

    fn assert_footpad_zero_reading_stays_analog() {
        let zero = mobile_project_horizon_footpad_ridge_timed(MobileHorizonFootpadRidgeInputDto {
            footpad: Some(MobileFootpadTelemetryV2Dto {
                state: 3,
                contact_state: None,
                adc1: Some(MobileFootpadAdcReadingDto {
                    milliunits: 0,
                    scale_max_milliunits: Some(3_300),
                }),
                adc2: None,
            }),
            ..timed_footpad_input()
        });
        assert_eq!(
            zero.mode,
            MobileHorizonFootpadRidgeModeDto::Analog,
            "zero with a trusted scale is a real analog reading"
        );
        assert_eq!((zero.left_glow_permille, zero.right_glow_permille), (0, 0));
        assert_eq!(
            zero.contact_summary,
            MobileHorizonFootpadContactSummaryDto::Unavailable
        );
    }

    #[test]
    fn footpad_ridge_timed_maps_every_contact_state_and_missing_sensor() {
        let missing =
            mobile_project_horizon_footpad_ridge_timed(MobileHorizonFootpadRidgeInputDto {
                footpad: None,
                ..timed_footpad_input()
            });
        assert_eq!(missing.mode, MobileHorizonFootpadRidgeModeDto::Unavailable);
        assert_eq!(
            missing.contact_summary,
            MobileHorizonFootpadContactSummaryDto::Unavailable
        );

        for (contact, summary, left, right) in [
            (
                crate::MobileFootpadContactState::None,
                MobileHorizonFootpadContactSummaryDto::NoContact,
                false,
                false,
            ),
            (
                crate::MobileFootpadContactState::Left,
                MobileHorizonFootpadContactSummaryDto::LeftOnly,
                true,
                false,
            ),
            (
                crate::MobileFootpadContactState::Right,
                MobileHorizonFootpadContactSummaryDto::RightOnly,
                false,
                true,
            ),
            (
                crate::MobileFootpadContactState::Both,
                MobileHorizonFootpadContactSummaryDto::BothActive,
                true,
                true,
            ),
        ] {
            let projection =
                mobile_project_horizon_footpad_ridge_timed(MobileHorizonFootpadRidgeInputDto {
                    footpad: Some(MobileFootpadTelemetryV2Dto {
                        state: 3,
                        contact_state: Some(contact),
                        adc1: None,
                        adc2: None,
                    }),
                    ..timed_footpad_input()
                });
            assert_eq!(
                projection.mode,
                MobileHorizonFootpadRidgeModeDto::ContactOnly
            );
            assert_eq!(projection.contact_summary, summary);
            assert_eq!(
                (projection.left_contact, projection.right_contact),
                (left, right)
            );
        }
    }

    #[test]
    fn efficiency_pause_prevents_integration_across_unusable_inputs() {
        let tracker = MobileRideEfficiencyTrackerHandle::new();
        let scope = default_efficiency_scope();
        let ride = |at, watts| {
            let _ = observe_efficiency(
                &tracker,
                scope.clone(),
                at,
                watts,
                50_000,
                Some((50, Some(at))),
                Some(900),
            );
        };
        ride(0, 3_600_000);
        ride(5_000, 3_600_000);
        let before = tracker.projection(5_000, false);
        assert_eq!(before.wh_per_km_tenths, Some(200));
        tracker.pause();
        ride(5_000, -7_200_000);
        assert_eq!(
            tracker.projection(5_100, false).status,
            MobileRideEfficiencyStatusDto::Unavailable
        );
        ride(6_000, -7_200_000);
        assert_eq!(tracker.projection(6_000, false), before);
        ride(11_000, -7_200_000);
        assert_eq!(
            tracker.projection(11_000, false).status,
            MobileRideEfficiencyStatusDto::Recovering
        );
        tracker.reset();
        ride(0, 3_600_000);
        assert_eq!(
            tracker.projection(0, false).status,
            MobileRideEfficiencyStatusDto::Learning
        );
    }

    #[test]
    fn range_expires_between_speed_packets_without_losing_efficiency() {
        let tracker = MobileRideEfficiencyTrackerHandle::new();
        let scope = default_efficiency_scope();
        let _ = observe_efficiency(
            &tracker,
            scope.clone(),
            0,
            720_000,
            50_000,
            Some((50, Some(0))),
            Some(900),
        );
        let _ = observe_efficiency(
            &tracker,
            scope.clone(),
            5_000,
            720_000,
            50_000,
            Some((50, Some(3_000))),
            Some(900),
        );
        let ready = tracker.projection(5_000, false);
        assert!(ready.estimated_range_meters.is_some());
        let expired = tracker.projection(5_001, false);
        assert_eq!(expired.estimated_range_meters, None);
        assert_eq!(expired.wh_per_mile_tenths, ready.wh_per_mile_tenths);
        assert_eq!(expired.wh_per_km_tenths, ready.wh_per_km_tenths);
        let _ = observe_efficiency(
            &tracker,
            scope.clone(),
            6_000,
            720_000,
            50_000,
            Some((0, Some(6_000))),
            Some(900),
        );
        assert_eq!(
            tracker.projection(6_000, false).estimated_range_meters,
            Some(0)
        );
        for (at, observed_at) in [(7_000, None), (8_000, Some(8_001))] {
            let _ = observe_efficiency(
                &tracker,
                scope.clone(),
                at,
                720_000,
                50_000,
                Some((50, observed_at)),
                Some(900),
            );
            assert_eq!(tracker.projection(at + 1, false), expired);
        }
    }

    #[test]
    fn efficiency_tracker_learns_then_readies_and_resets() {
        let tracker = MobileRideEfficiencyTrackerHandle::new();
        let scope = default_efficiency_scope();
        let _ = observe_efficiency(
            &tracker,
            scope.clone(),
            0,
            1_000_000,
            100_000,
            Some((50, Some(0))),
            Some(1_000),
        );
        assert_eq!(
            tracker.projection(0, false).status,
            MobileRideEfficiencyStatusDto::Learning
        );
        let _ = observe_efficiency(
            &tracker,
            scope.clone(),
            5_000,
            1_000_000,
            100_000,
            Some((50, Some(3_000))),
            Some(1_000),
        );
        assert_eq!(
            tracker.projection(5_000, false).status,
            MobileRideEfficiencyStatusDto::Ready
        );
        assert_eq!(
            tracker.projection(5_000, true).status,
            MobileRideEfficiencyStatusDto::Unavailable
        );
        assert!(
            tracker
                .projection(5_000, false)
                .estimated_range_meters
                .is_some()
        );
        let _ = observe_efficiency(
            &tracker,
            scope,
            5_001,
            1_000_000,
            100_000,
            Some((50, Some(3_000))),
            Some(1_000),
        );
        let stale_battery = tracker.projection(5_001, false);
        assert!(stale_battery.wh_per_km_tenths.is_some());
        assert_eq!(stale_battery.estimated_range_meters, None);
        tracker.reset();
        assert_eq!(
            tracker.ride_projection(35_000, false).status,
            MobileRideEfficiencyStatusDto::Unavailable
        );
        assert_eq!(
            tracker.projection(5_000, false).status,
            MobileRideEfficiencyStatusDto::Unavailable
        );
    }

    #[test]
    fn efficiency_tracker_resets_across_scope_changes_even_with_same_capacity() {
        let tracker = MobileRideEfficiencyTrackerHandle::new();
        let scopes = [
            efficiency_scope(1, MobileVehicleKindDto::Onewheel, Some(1)),
            efficiency_scope(2, MobileVehicleKindDto::Onewheel, Some(1)),
            efficiency_scope(2, MobileVehicleKindDto::Scooter, Some(1)),
            efficiency_scope(2, MobileVehicleKindDto::Scooter, Some(2)),
            efficiency_scope(2, MobileVehicleKindDto::Scooter, None),
            MobileRideEfficiencyScopeDto {
                attempt: None,
                vehicle_kind: MobileVehicleKindDto::Scooter,
                pack_revision: None,
                vesc_application: None,
            },
        ];
        for (index, scope) in scopes.into_iter().enumerate() {
            let base = (index as u64) * 6_000;
            let _ = observe_efficiency(
                &tracker,
                scope.clone(),
                base,
                720_000,
                50_000,
                Some((50, Some(base))),
                Some(900),
            );
            assert_eq!(
                tracker.projection(base, false).status,
                MobileRideEfficiencyStatusDto::Learning,
                "scope change {scope:?} must reset even with unchanged capacity"
            );
            let _ = observe_efficiency(
                &tracker,
                scope.clone(),
                base + 5_000,
                720_000,
                50_000,
                Some((50, Some(base + 5_000))),
                Some(900),
            );
            assert_eq!(
                tracker.projection(base + 5_000, false).status,
                MobileRideEfficiencyStatusDto::Ready,
                "unchanged scope {scope:?} must continue integrating"
            );
            assert_eq!(
                tracker.projection(base + 5_000, false).wh_per_km_tenths,
                Some(40)
            );
        }
        tracker.reset();
        assert_eq!(
            tracker.ride_projection(35_000, false).status,
            MobileRideEfficiencyStatusDto::Unavailable
        );
    }

    #[test]
    fn efficiency_tracker_withholds_unresolved_unknown_vehicle_kind() {
        let tracker = MobileRideEfficiencyTrackerHandle::new();
        let unresolved = efficiency_scope(1, MobileVehicleKindDto::Unknown, Some(1));
        let _ = observe_efficiency(
            &tracker,
            unresolved.clone(),
            0,
            720_000,
            50_000,
            Some((50, Some(0))),
            Some(900),
        );
        let _ = observe_efficiency(
            &tracker,
            unresolved,
            5_000,
            720_000,
            50_000,
            Some((50, Some(5_000))),
            Some(900),
        );
        assert_eq!(
            tracker.projection(5_000, false).status,
            MobileRideEfficiencyStatusDto::Unavailable
        );
        assert_eq!(
            tracker.ride_projection(5_000, false).status,
            MobileRideEfficiencyStatusDto::Unavailable
        );
    }

    #[test]
    fn efficiency_tracker_resets_on_vesc_application_change_with_same_kind_and_pack() {
        use crate::MobileVescApplicationDiscoveryDto::{Absent, Pending, Refloat};
        let tracker = MobileRideEfficiencyTrackerHandle::new();
        let base_scope = efficiency_scope(1, MobileVehicleKindDto::Onewheel, Some(1));
        for (index, application) in [
            Some(Refloat),
            Some(Pending),
            Some(Absent),
            Some(Refloat),
            None,
        ]
        .into_iter()
        .enumerate()
        {
            let base = (index as u64) * 6_000;
            let scope = MobileRideEfficiencyScopeDto {
                vesc_application: application,
                ..base_scope.clone()
            };
            let _ = observe_efficiency(
                &tracker,
                scope.clone(),
                base,
                720_000,
                50_000,
                Some((50, Some(base))),
                Some(900),
            );
            assert_eq!(
                tracker.projection(base, false).status,
                MobileRideEfficiencyStatusDto::Learning,
                "application {application:?} must reset rolling efficiency"
            );
            let _ = observe_efficiency(
                &tracker,
                scope,
                base + 5_000,
                720_000,
                50_000,
                Some((50, Some(base + 5_000))),
                Some(900),
            );
            assert_eq!(
                tracker.projection(base + 5_000, false).status,
                MobileRideEfficiencyStatusDto::Ready
            );
        }

        // Unknown + Refloat resolves to Balance and integrates; losing Refloat resets and withholds.
        assert_efficiency_unknown_refloat_transitions(&tracker, base_scope);
    }

    fn assert_efficiency_unknown_refloat_transitions(
        tracker: &MobileRideEfficiencyTrackerHandle,
        base_scope: MobileRideEfficiencyScopeDto,
    ) {
        use crate::MobileVescApplicationDiscoveryDto::{Absent, Pending, Refloat};
        let unknown_refloat = MobileRideEfficiencyScopeDto {
            vehicle_kind: MobileVehicleKindDto::Unknown,
            vesc_application: Some(Refloat),
            ..base_scope.clone()
        };
        let _ = observe_efficiency(
            tracker,
            unknown_refloat.clone(),
            40_000,
            720_000,
            50_000,
            Some((50, Some(40_000))),
            Some(900),
        );
        let _ = observe_efficiency(
            tracker,
            unknown_refloat,
            45_000,
            720_000,
            50_000,
            Some((50, Some(45_000))),
            Some(900),
        );
        assert_eq!(
            tracker.ride_projection(45_000, false).status,
            MobileRideEfficiencyStatusDto::Ready
        );
        let unknown_pending = MobileRideEfficiencyScopeDto {
            vehicle_kind: MobileVehicleKindDto::Unknown,
            vesc_application: Some(Pending),
            ..base_scope.clone()
        };
        let _ = observe_efficiency(
            tracker,
            unknown_pending,
            46_000,
            720_000,
            50_000,
            Some((50, Some(46_000))),
            Some(900),
        );
        assert_eq!(
            tracker.ride_projection(46_000, false).status,
            MobileRideEfficiencyStatusDto::Unavailable
        );
        let unknown_absent = MobileRideEfficiencyScopeDto {
            vehicle_kind: MobileVehicleKindDto::Unknown,
            vesc_application: Some(Absent),
            ..base_scope.clone()
        };
        let _ = observe_efficiency(
            tracker,
            unknown_absent,
            47_000,
            720_000,
            50_000,
            Some((50, Some(47_000))),
            Some(900),
        );
        assert_eq!(
            tracker.ride_projection(47_000, false).status,
            MobileRideEfficiencyStatusDto::Unavailable
        );
        // Late Scooter classification on the same attempt starts cleanly from Learning.
        let scooter = MobileRideEfficiencyScopeDto {
            vehicle_kind: MobileVehicleKindDto::Scooter,
            vesc_application: Some(Absent),
            ..base_scope
        };
        let _ = observe_efficiency(
            tracker,
            scooter.clone(),
            48_000,
            720_000,
            50_000,
            Some((50, Some(48_000))),
            Some(900),
        );
        assert_eq!(
            tracker.ride_projection(48_000, false).status,
            MobileRideEfficiencyStatusDto::Learning
        );
        let _ = observe_efficiency(
            tracker,
            scooter,
            53_000,
            720_000,
            50_000,
            Some((50, Some(53_000))),
            Some(900),
        );
        assert_eq!(
            tracker.ride_projection(53_000, false).status,
            MobileRideEfficiencyStatusDto::Ready
        );
    }

    #[test]
    fn scene_defaults_and_conversion_are_stable() {
        assert_eq!(
            MobileHorizonScenePreferencesDto::default(),
            MobileHorizonScenePreferencesDto {
                season: MobileHorizonSeasonDto::Summer,
                sky_time: MobileHorizonSkyTimeDto::Sunset
            }
        );
    }

    #[test]
    fn scene_preferences_persist_through_database_handle() {
        let _guard = crate::tests::RIDE_DATABASE_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let path = std::env::temp_dir().join(format!(
            "cutout-horizon-scene-{}.sqlite3",
            uuid::Uuid::new_v4()
        ));
        let db = crate::open_ride_database(path.to_string_lossy().into_owned()).unwrap();
        assert_eq!(
            db.horizon_scene_preferences("wheel-a".to_owned()).unwrap(),
            MobileHorizonScenePreferencesDto::default()
        );
        let saved = MobileHorizonScenePreferencesDto {
            season: MobileHorizonSeasonDto::Winter,
            sky_time: MobileHorizonSkyTimeDto::Dawn,
        };
        assert_eq!(
            db.save_horizon_scene_preferences("wheel-a".to_owned(), saved)
                .unwrap(),
            saved
        );
        assert_eq!(
            db.horizon_scene_preferences("wheel-a".to_owned()).unwrap(),
            saved
        );
        db.shutdown().unwrap();
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn connection_condition_resolves_in_rust() {
        assert_eq!(
            mobile_resolve_horizon_connection_condition(
                MobileHorizonConnectionStateDto::WaitingForData
            ),
            MobileHorizonConnectionConditionDto::WaitingForData
        );
        assert_eq!(
            mobile_resolve_horizon_connection_condition(
                MobileHorizonConnectionStateDto::VerifiedTelemetry { is_stale: true }
            ),
            MobileHorizonConnectionConditionDto::DataStale
        );
        assert_eq!(
            mobile_resolve_horizon_connection_condition(
                MobileHorizonConnectionStateDto::Disconnected
            ),
            MobileHorizonConnectionConditionDto::SignalLost
        );
        assert_eq!(
            mobile_resolve_horizon_connection_condition(
                MobileHorizonConnectionStateDto::Connecting
            ),
            MobileHorizonConnectionConditionDto::Connecting
        );
        assert_eq!(
            mobile_resolve_horizon_connection_condition(MobileHorizonConnectionStateDto::Demo {
                is_lost: true
            }),
            MobileHorizonConnectionConditionDto::SignalLost
        );
        assert_eq!(
            mobile_resolve_horizon_connection_condition(MobileHorizonConnectionStateDto::Demo {
                is_lost: false
            }),
            MobileHorizonConnectionConditionDto::Live
        );
        assert_eq!(
            mobile_resolve_horizon_connection_condition(
                MobileHorizonConnectionStateDto::Reconnecting
            ),
            MobileHorizonConnectionConditionDto::Reconnecting
        );
        assert_eq!(
            mobile_resolve_horizon_connection_condition(
                MobileHorizonConnectionStateDto::VerifiedTelemetry { is_stale: true }
            ),
            MobileHorizonConnectionConditionDto::DataStale
        );
        assert_eq!(
            mobile_resolve_horizon_connection_condition(
                MobileHorizonConnectionStateDto::VerifiedTelemetry { is_stale: false }
            ),
            MobileHorizonConnectionConditionDto::Live
        );
    }

    fn operating_input(kind: MobileVehicleKindDto) -> MobileHorizonOperatingInputDto {
        MobileHorizonOperatingInputDto {
            condition: MobileHorizonConnectionConditionDto::Live,
            vehicle_kind: kind,
            operating_state: Some(RideOperatingState::Riding),
            charge_mode: None,
            speed_mm_per_s: Some(0),
            power_milliwatts: None,
            battery_percent: Some(50),
            is_refloat_package: false,
            footpad_active: false,
        }
    }

    #[test]
    fn partial_ride_updates_preserve_pack_and_distance_only_for_the_same_attempt() {
        let tracker = MobileHorizonOperatingTrackerHandle::new();
        let efficiency = MobileRideEfficiencyTrackerHandle::new();
        let kind = MobileVehicleKindDto::Onewheel;
        let first = efficiency.prepare_scope(efficiency_scope(1, kind, Some(7)));
        tracker.observe(operating_input(kind), first.attempt, 10);
        assert_eq!(tracker.retain_trip(Some(50), false), Some(50));
        assert_eq!(tracker.retain_trip(Some(80), false), Some(80));
        let second =
            efficiency.prepare_scope(efficiency_scope(1, MobileVehicleKindDto::Scooter, None));
        assert_eq!(second.pack_revision, Some(7));
        tracker.observe(operating_input(second.vehicle_kind), second.attempt, 20);
        assert_eq!(tracker.retain_trip(None, false), Some(80));
        let replacement = efficiency.prepare_scope(efficiency_scope(2, kind, None));
        assert_eq!(replacement.pack_revision, None);
        tracker.observe(operating_input(kind), replacement.attempt, 30);
        assert_eq!(tracker.retain_trip(None, false), None);
        assert_eq!(tracker.retain_trip(Some(20), true), Some(20));
    }

    #[test]
    fn operating_readers_share_recovery_until_a_new_attempt_or_loss() {
        let tracker = MobileHorizonOperatingTrackerHandle::new();
        let token = |generation| {
            Some(crate::MobileConnectionAttemptTokenDto {
                generation,
                platform_identifier: "wheel".into(),
            })
        };
        let live = operating_input(MobileVehicleKindDto::Onewheel);
        let lost = MobileHorizonOperatingInputDto {
            condition: MobileHorizonConnectionConditionDto::DataStale,
            ..live
        };
        assert!(tracker.observe(lost, token(1), 100).projection.is_missing);
        let restored = tracker.observe(live, token(1), 200);
        assert!(restored.projection.is_restored_transition);
        assert_eq!(restored.projection.restored_until_ms, Some(2700));
        assert_eq!(tracker.observe(live, token(1), 700), restored);
        let expiry = MobileHorizonOperatingTrackerHandle::new();
        expiry.observe(lost, token(1), 100);
        expiry.observe(live, token(1), 200);
        assert_eq!(
            expiry
                .observe(live, token(1), 2699)
                .projection
                .restored_until_ms,
            Some(2700)
        );
        let expired = expiry.observe(live, token(1), 2700);
        assert_eq!(expired.projection.restored_until_ms, None);
        assert!(!expired.projection.is_restored_transition);
        assert_eq!(expiry.snapshot(), Some(expired));
        let moving = MobileHorizonOperatingInputDto {
            speed_mm_per_s: Some(7000),
            ..live
        };
        let next = tracker.observe(moving, token(1), 1200);
        assert!(!next.projection.is_restored_transition);
        assert_eq!(next.projection.restored_until_ms, Some(2700));
        assert_eq!(
            tracker
                .observe(lost, token(1), 1300)
                .projection
                .restored_until_ms,
            None
        );
        assert!(
            !tracker
                .observe(live, token(2), 1400)
                .projection
                .is_restored_transition
        );
        tracker.reset();
        assert!(tracker.snapshot().is_none());
    }

    #[test]
    fn operating_readings_require_independent_speed_and_signed_power_evidence() {
        let ridge = mobile_project_horizon_footpad_ridge_timed(timed_footpad_input());
        let input = |flow| {
            mobile_ride_operating_input(
                MobileHorizonConnectionConditionDto::Live,
                MobileVehicleKindDto::Eskate,
                MobileRideDisplayKindDto::StandardVesc,
                Some(flow),
                None,
                Some(70),
                ridge,
            )
        };
        let mut flow = power_flow_input();
        flow.power_milliwatts = Some(-300_000);
        let contradictory = input(flow);
        assert_eq!(contradictory.power_milliwatts, None);
        assert!(!contradictory.footpad_active);
        flow.battery_current = Some(crate::BatteryCurrent::CurrentIn { milliamps: 200 });
        assert_eq!(input(flow).power_milliwatts, Some(-300_000));
        flow.speed_observed_at_ms = None;
        assert_eq!(input(flow).speed_mm_per_s, None);
        flow.speed_mm_per_s = Some(0);
        flow.speed_observed_at_ms = Some(flow.now_ms);
        assert_eq!(input(flow).speed_mm_per_s, Some(0));
        flow.speed_observed_at_ms = Some(flow.now_ms + 1);
        assert_eq!(input(flow).speed_mm_per_s, None);
    }

    #[test]
    fn operating_header_uses_balance_semantics_only_for_balance_kinds() {
        for kind in [
            MobileVehicleKindDto::Onewheel,
            MobileVehicleKindDto::ElectricUnicycle,
        ] {
            let projection = mobile_project_horizon_operating_state(operating_input(kind));
            assert_eq!(
                projection.label,
                MobileHorizonOperatingLabelDto::Balancing,
                "{kind:?}"
            );
            assert_eq!(projection.display_text, "Balancing");
            assert!(projection.pad_glow_engaged);
        }
        for kind in [
            MobileVehicleKindDto::Eskate,
            MobileVehicleKindDto::Scooter,
            MobileVehicleKindDto::Ebike,
            MobileVehicleKindDto::Emoto,
            MobileVehicleKindDto::Unknown,
        ] {
            let projection = mobile_project_horizon_operating_state(operating_input(kind));
            assert_eq!(
                projection.label,
                MobileHorizonOperatingLabelDto::Stopped,
                "{kind:?}"
            );
            assert_eq!(projection.display_text, "Stopped");
            assert!(!projection.pad_glow_engaged);
        }
        let refloat_unknown =
            mobile_project_horizon_operating_state(MobileHorizonOperatingInputDto {
                is_refloat_package: true,
                ..operating_input(MobileVehicleKindDto::Unknown)
            });
        assert_eq!(
            refloat_unknown.label,
            MobileHorizonOperatingLabelDto::Balancing
        );
    }

    #[test]
    fn operating_header_clears_missing_data_and_tracks_refloat_ready_and_parked() {
        let stale = mobile_project_horizon_operating_state(MobileHorizonOperatingInputDto {
            condition: MobileHorizonConnectionConditionDto::DataStale,
            ..operating_input(MobileVehicleKindDto::Onewheel)
        });
        assert_eq!(stale.label, MobileHorizonOperatingLabelDto::DataStale);
        assert_eq!(stale.display_text, "Data stale");
        assert!(stale.is_missing);
        assert!(stale.is_offline_desaturated);
        assert!(!stale.pad_glow_engaged);

        let tracker = MobileHorizonOperatingTrackerHandle::new();
        let ready = tracker.update(MobileHorizonOperatingInputDto {
            operating_state: Some(RideOperatingState::Parked),
            is_refloat_package: true,
            ..operating_input(MobileVehicleKindDto::Onewheel)
        });
        assert_eq!(ready.label, MobileHorizonOperatingLabelDto::Ready);

        let riding = tracker.update(MobileHorizonOperatingInputDto {
            is_refloat_package: true,
            speed_mm_per_s: Some(2_000),
            ..operating_input(MobileVehicleKindDto::Onewheel)
        });
        assert_eq!(riding.label, MobileHorizonOperatingLabelDto::Riding);

        let parked = tracker.update(MobileHorizonOperatingInputDto {
            operating_state: Some(RideOperatingState::Parked),
            is_refloat_package: true,
            ..operating_input(MobileVehicleKindDto::Onewheel)
        });
        assert_eq!(parked.label, MobileHorizonOperatingLabelDto::Parked);

        let contact = tracker.update(MobileHorizonOperatingInputDto {
            operating_state: Some(RideOperatingState::Parked),
            is_refloat_package: true,
            footpad_active: true,
            ..operating_input(MobileVehicleKindDto::Onewheel)
        });
        assert_eq!(contact.label, MobileHorizonOperatingLabelDto::Ready);
    }

    #[test]
    fn margin_severity_wrist_bands_and_range_slot_export_through_ffi() {
        assert_eq!(
            mobile_resolve_horizon_margin_severity(MobileHorizonMarginInputDto {
                headroom_permille: Some(320),
                alarm_threshold_permille: 200,
                trend: MobileHeadroomTrendDto::Steady,
                is_stale: false,
                has_active_warning: false,
            }),
            MobileHorizonMarginSeverityDto::Caution
        );
        assert_eq!(
            mobile_resolve_horizon_margin_severity(MobileHorizonMarginInputDto {
                headroom_permille: Some(321),
                alarm_threshold_permille: 200,
                trend: MobileHeadroomTrendDto::Steady,
                is_stale: false,
                has_active_warning: false,
            }),
            MobileHorizonMarginSeverityDto::Healthy
        );
        assert_eq!(
            mobile_resolve_horizon_margin_severity(MobileHorizonMarginInputDto {
                headroom_permille: Some(200),
                alarm_threshold_permille: 200,
                trend: MobileHeadroomTrendDto::Steady,
                is_stale: false,
                has_active_warning: false,
            }),
            MobileHorizonMarginSeverityDto::Alarm
        );
        assert_eq!(
            mobile_resolve_horizon_margin_severity(MobileHorizonMarginInputDto {
                headroom_permille: Some(100),
                alarm_threshold_permille: 200,
                trend: MobileHeadroomTrendDto::NearLimit,
                is_stale: true,
                has_active_warning: true,
            }),
            MobileHorizonMarginSeverityDto::Stale
        );

        let wear_caution_ring = mobile_resolve_horizon_wrist_margin(
            Some(140),
            false,
            MobileHorizonWristMarginPolicyDto::WearBands,
        );
        assert_eq!(
            wear_caution_ring.severity,
            MobileHorizonMarginSeverityDto::Caution
        );
        assert!(wear_caution_ring.shows_warning_ring);

        let wear_caution_no_ring = mobile_resolve_horizon_wrist_margin(
            Some(200),
            false,
            MobileHorizonWristMarginPolicyDto::WearBands,
        );
        assert_eq!(
            wear_caution_no_ring.severity,
            MobileHorizonMarginSeverityDto::Caution
        );
        assert!(!wear_caution_no_ring.shows_warning_ring);
    }

    #[test]
    fn ride_layout_exports_through_ffi_for_all_vehicles_and_generation_transitions() {
        let base = MobileHorizonRideLayoutInputDto {
            connection_generation: 42,
            vehicle_kind: MobileVehicleKindDto::Unknown,
            is_refloat_package: false,
            speed_available: true,
            battery_available: true,
            headroom_available: true,
            power_available: true,
            footpad_available: true,
            acceleration_guidance: Some(
                crate::MobileRiderAccelerationGuidanceDto::ReduceAcceleration,
            ),
        };

        let unknown = mobile_resolve_horizon_ride_layout(base);
        assert_eq!(
            unknown,
            MobileHorizonRideLayoutProjectionDto {
                connection_generation: 42,
                resolved_vehicle_kind: MobileVehicleKindDto::Unknown,
                mode: MobileHorizonRideModeDto::Unavailable,
                speed_available: true,
                battery_available: true,
                shows_headroom: false,
                shows_power_flow: false,
                shows_footpad: false,
                allows_headroom_warnings: false,
                shows_efficiency_and_range: false,
                shows_trip: true,
                headroom_available: false,
                power_available: false,
                footpad_available: false,
                acceleration_guidance: crate::MobileRiderAccelerationGuidanceDto::NoWarning,
            }
        );

        let refloat = mobile_resolve_horizon_ride_layout(MobileHorizonRideLayoutInputDto {
            is_refloat_package: true,
            ..base
        });
        assert_eq!(
            refloat.resolved_vehicle_kind,
            MobileVehicleKindDto::Onewheel
        );
        assert_eq!(refloat.mode, MobileHorizonRideModeDto::Balance);
        assert_eq!(
            refloat.acceleration_guidance,
            crate::MobileRiderAccelerationGuidanceDto::ReduceAcceleration
        );
        assert!(refloat.shows_headroom);
        assert!(refloat.shows_footpad);
        assert!(!refloat.shows_power_flow);
        assert!(refloat.headroom_available);
        assert!(!refloat.power_available);
        assert!(refloat.footpad_available);

        let scooter = mobile_resolve_horizon_ride_layout(MobileHorizonRideLayoutInputDto {
            vehicle_kind: MobileVehicleKindDto::Scooter,
            ..base
        });
        assert_eq!(scooter.connection_generation, 42);
        assert_eq!(scooter.resolved_vehicle_kind, MobileVehicleKindDto::Scooter);
        assert_eq!(scooter.mode, MobileHorizonRideModeDto::Drive);
        assert_eq!(
            scooter.acceleration_guidance,
            crate::MobileRiderAccelerationGuidanceDto::NoWarning
        );
        assert!(!scooter.shows_headroom);
        assert!(!scooter.allows_headroom_warnings);
        assert!(scooter.shows_power_flow);
        assert!(!scooter.shows_footpad);
        assert!(scooter.shows_efficiency_and_range);
        assert!(scooter.shows_trip);
        assert!(!scooter.headroom_available);
        assert!(scooter.power_available);
        assert!(!scooter.footpad_available);

        let replacement = MobileHorizonRideLayoutInputDto {
            connection_generation: base.connection_generation + 1,
            speed_available: false,
            battery_available: false,
            ..base
        };
        assert_ride_layout_generation_transition(replacement, unknown, scooter);
    }

    fn assert_ride_layout_generation_transition(
        replacement: MobileHorizonRideLayoutInputDto,
        unknown: MobileHorizonRideLayoutProjectionDto,
        scooter: MobileHorizonRideLayoutProjectionDto,
    ) {
        let pending = mobile_resolve_horizon_ride_layout(replacement);
        assert_eq!(
            pending,
            MobileHorizonRideLayoutProjectionDto {
                connection_generation: 43,
                speed_available: false,
                battery_available: false,
                ..unknown
            }
        );
        let resolved = mobile_resolve_horizon_ride_layout(MobileHorizonRideLayoutInputDto {
            vehicle_kind: MobileVehicleKindDto::Scooter,
            power_available: false,
            ..replacement
        });
        assert_eq!(
            resolved,
            MobileHorizonRideLayoutProjectionDto {
                connection_generation: 43,
                speed_available: false,
                battery_available: false,
                power_available: false,
                ..scooter
            }
        );
    }

    #[test]
    fn ride_layout_ffi_covers_all_six_vehicle_kinds_and_unknown_footpad_operating_state() {
        let base = MobileHorizonRideLayoutInputDto {
            connection_generation: 42,
            vehicle_kind: MobileVehicleKindDto::Unknown,
            is_refloat_package: false,
            speed_available: true,
            battery_available: true,
            headroom_available: false,
            power_available: true,
            footpad_available: true,
            acceleration_guidance: Some(
                crate::MobileRiderAccelerationGuidanceDto::ReduceAcceleration,
            ),
        };

        for (kind, mode, shows_headroom, shows_power_flow, shows_footpad) in [
            (
                MobileVehicleKindDto::Onewheel,
                MobileHorizonRideModeDto::Balance,
                true,
                false,
                true,
            ),
            (
                MobileVehicleKindDto::ElectricUnicycle,
                MobileHorizonRideModeDto::Balance,
                true,
                false,
                false,
            ),
            (
                MobileVehicleKindDto::Eskate,
                MobileHorizonRideModeDto::Drive,
                false,
                true,
                false,
            ),
            (
                MobileVehicleKindDto::Scooter,
                MobileHorizonRideModeDto::Drive,
                false,
                true,
                false,
            ),
            (
                MobileVehicleKindDto::Ebike,
                MobileHorizonRideModeDto::Drive,
                false,
                true,
                false,
            ),
            (
                MobileVehicleKindDto::Emoto,
                MobileHorizonRideModeDto::Drive,
                false,
                true,
                false,
            ),
        ] {
            let layout = mobile_resolve_horizon_ride_layout(MobileHorizonRideLayoutInputDto {
                vehicle_kind: kind,
                headroom_available: false,
                ..base
            });
            assert_eq!(layout.resolved_vehicle_kind, kind);
            assert_eq!(layout.mode, mode);
            assert_eq!(layout.shows_headroom, shows_headroom);
            assert_eq!(layout.allows_headroom_warnings, shows_headroom);
            assert_eq!(layout.shows_power_flow, shows_power_flow);
            assert_eq!(layout.shows_footpad, shows_footpad);
            assert!(layout.shows_efficiency_and_range);
            assert!(layout.shows_trip);
            assert!(layout.speed_available);
            assert!(layout.battery_available);
            assert!(!layout.headroom_available);
            assert_eq!(
                layout.acceleration_guidance,
                crate::MobileRiderAccelerationGuidanceDto::NoWarning
            );
            assert_eq!(layout.power_available, shows_power_flow);
            assert_eq!(layout.footpad_available, shows_footpad);
        }

        let operating_unknown =
            mobile_project_horizon_operating_state(MobileHorizonOperatingInputDto {
                condition: MobileHorizonConnectionConditionDto::Live,
                vehicle_kind: MobileVehicleKindDto::Unknown,
                operating_state: Some(RideOperatingState::Riding),
                charge_mode: None,
                speed_mm_per_s: Some(0),
                power_milliwatts: None,
                battery_percent: None,
                is_refloat_package: false,
                footpad_active: true,
            });
        assert_eq!(
            operating_unknown.label,
            MobileHorizonOperatingLabelDto::Stopped
        );
        assert!(!operating_unknown.pad_glow_engaged);
    }

    #[test]
    fn range_slot_decision_exports_through_ffi() {
        let learning = MobileHorizonRangeLearningInputDto {
            is_live: true,
            is_stale: false,
            operating_state: Some(RideOperatingState::Riding),
            charge_mode: Some(MobileChargeModeDto::NotCharging),
            pack_capacity_wh: Some(900),
            battery_reported: Some(MobileHorizonBatteryReadingDto {
                percent: 75,
                observed_at_ms: Some(10_000),
            }),
            battery_estimated: None,
            now_ms: 11_000,
        };
        assert!(mobile_horizon_range_learning_eligible(learning));
        assert!(mobile_is_thermal_ride_warning(
            MobileVescRideWarningDto::MosfetTemperature
        ));
        assert!(!mobile_is_thermal_ride_warning(
            MobileVescRideWarningDto::LowVoltage
        ));
        assert_eq!(
            mobile_resolve_horizon_range_slot_decision(MobileHorizonRangeSlotInputDto {
                show_estimated_range: true,
                warning: Some(MobileVescRideWarningDto::TemperaturePushback),
                learning,
                efficiency_status: Some(MobileRideEfficiencyStatusDto::Ready),
                estimated_range_meters: Some(12_000),
            }),
            MobileHorizonRangeSlotDecisionDto::HideForThermalWarning
        );
        assert_eq!(
            mobile_resolve_horizon_range_slot_decision(MobileHorizonRangeSlotInputDto {
                show_estimated_range: true,
                warning: Some(MobileVescRideWarningDto::DutyPushback),
                learning,
                efficiency_status: Some(MobileRideEfficiencyStatusDto::Ready),
                estimated_range_meters: Some(12_000),
            }),
            MobileHorizonRangeSlotDecisionDto::ShowRange
        );
        assert_eq!(
            mobile_resolve_horizon_range_slot_decision(MobileHorizonRangeSlotInputDto {
                show_estimated_range: true,
                warning: None,
                learning,
                efficiency_status: Some(MobileRideEfficiencyStatusDto::Learning),
                estimated_range_meters: Some(12_000),
            }),
            MobileHorizonRangeSlotDecisionDto::LearningEligible
        );
    }

    #[test]
    fn telemetry_projection_classifies_every_effective_ride_warning() {
        let inactive = crate::MobileTelemetrySnapshotDto::from(
            cutout_core::TelemetrySnapshotDto::from(cutout_core::TelemetrySnapshot::default()),
        );
        assert_eq!(inactive.ride_warning_severity, None);

        for (warning, expected) in [
            (RideWarning::None, None),
            (
                RideWarning::LowVoltage,
                Some(MobileHorizonWarningSeverityDto::Caution),
            ),
            (
                RideWarning::HighVoltage,
                Some(MobileHorizonWarningSeverityDto::Caution),
            ),
            (
                RideWarning::MosfetTemperature,
                Some(MobileHorizonWarningSeverityDto::Critical),
            ),
            (
                RideWarning::MotorTemperature,
                Some(MobileHorizonWarningSeverityDto::Critical),
            ),
            (
                RideWarning::Current,
                Some(MobileHorizonWarningSeverityDto::Caution),
            ),
            (
                RideWarning::DutyPushback,
                Some(MobileHorizonWarningSeverityDto::Caution),
            ),
            (
                RideWarning::SpeedPushback,
                Some(MobileHorizonWarningSeverityDto::Caution),
            ),
            (
                RideWarning::TemperaturePushback,
                Some(MobileHorizonWarningSeverityDto::Critical),
            ),
            (
                RideWarning::Wheelslip,
                Some(MobileHorizonWarningSeverityDto::Caution),
            ),
            (
                RideWarning::Sensors,
                Some(MobileHorizonWarningSeverityDto::Caution),
            ),
            (
                RideWarning::LowBattery,
                Some(MobileHorizonWarningSeverityDto::Caution),
            ),
            (
                RideWarning::Error,
                Some(MobileHorizonWarningSeverityDto::Critical),
            ),
            (
                RideWarning::BmsConnection,
                Some(MobileHorizonWarningSeverityDto::Caution),
            ),
            (
                RideWarning::Unknown,
                Some(MobileHorizonWarningSeverityDto::Critical),
            ),
        ] {
            let snapshot = cutout_core::TelemetrySnapshot {
                ride_warning: Some(warning),
                ..cutout_core::TelemetrySnapshot::default()
            };
            let projected = crate::MobileTelemetrySnapshotDto::from(
                cutout_core::TelemetrySnapshotDto::from(snapshot),
            );
            assert_eq!(projected.ride_warning_severity, expected, "{warning:?}");
        }
    }

    #[test]
    fn telemetry_projection_severity_follows_warning_source_priority() {
        let mut snapshot = cutout_core::TelemetrySnapshot::default();
        snapshot.apply_delta(cutout_core::TelemetryDelta {
            ride_warning: Some(RideWarning::TemperaturePushback),
            vesc_fault: cutout_core::TelemetryFieldUpdate::Set(
                cutout_core::VescControllerFaultState {
                    raw_code: 1,
                    warning: Some(RideWarning::DutyPushback),
                },
            ),
            refloat_warning: Some(RideWarning::Error),
            ..cutout_core::TelemetryDelta::empty(cutout_core::MonotonicTimestamp::new(1))
        });
        assert_eq!(snapshot.ride_warning, Some(RideWarning::DutyPushback));
        let projected = crate::MobileTelemetrySnapshotDto::from(
            cutout_core::TelemetrySnapshotDto::from(snapshot),
        );
        assert_eq!(
            projected.ride_warning_severity,
            Some(MobileHorizonWarningSeverityDto::Caution)
        );

        snapshot.apply_delta(cutout_core::TelemetryDelta {
            ride_warning: Some(RideWarning::LowBattery),
            vesc_fault: cutout_core::TelemetryFieldUpdate::Invalid,
            refloat_warning: Some(RideWarning::Error),
            ..cutout_core::TelemetryDelta::empty(cutout_core::MonotonicTimestamp::new(2))
        });
        assert_eq!(snapshot.ride_warning, Some(RideWarning::Error));
        let projected = crate::MobileTelemetrySnapshotDto::from(
            cutout_core::TelemetrySnapshotDto::from(snapshot),
        );
        assert_eq!(
            projected.ride_warning_severity,
            Some(MobileHorizonWarningSeverityDto::Critical)
        );

        snapshot.apply_delta(cutout_core::TelemetryDelta {
            refloat_warning: Some(RideWarning::None),
            ..cutout_core::TelemetryDelta::empty(cutout_core::MonotonicTimestamp::new(3))
        });
        assert_eq!(snapshot.ride_warning, Some(RideWarning::LowBattery));
        let projected = crate::MobileTelemetrySnapshotDto::from(
            cutout_core::TelemetrySnapshotDto::from(snapshot),
        );
        assert_eq!(
            projected.ride_warning_severity,
            Some(MobileHorizonWarningSeverityDto::Caution)
        );
    }
}
