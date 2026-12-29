//! `UniFFI` bindings for configurable Ride cockpit preferences, rolling headroom trace,
//! and live session peaks.

mod frame;
pub use frame::*;
mod live_activity;
pub use live_activity::*;
mod live_recording;
pub use live_recording::*;
mod recording_metrics;
pub use recording_metrics::*;
mod watch_instruments;
pub use watch_instruments::*;
mod watch_complications;
pub use watch_complications::*;
mod watch_delivery;
pub use watch_delivery::*;
mod preferences;
pub use preferences::*;
mod vehicle_context;
pub use vehicle_context::*;

use std::sync::{Arc, Mutex, PoisonError};

use cutout_core::{
    BatteryCurrent as CoreBatteryCurrent, BatteryLevel as CoreBatteryLevel,
    DutyCycle as CoreDutyCycle, HeadroomPermille, HeadroomTraceBuffer, HeadroomTracePoint,
    HeadroomTraceProjection, HeadroomTrend, Measured, MonotonicTimestamp, Power as CorePower,
    RideDisplayPreferences, RideDisplayTarget, RideFaceStyle, RidePalette, RideSessionPeaks,
    RideSessionPeaksTracker, RideTelemetryTileKind, Speed as CoreSpeed, TelemetrySnapshot,
    Temperature as CoreTemperature, VehicleKind, Voltage as CoreVoltage,
    horizon_ride_shows_footpad_stop,
};

use crate::{
    MobileMonotonicMillisDto, MobileRideDatabaseError, MobileTelemetrySnapshotDto,
    MobileValueQualityDto, MobileValueSourceDto, MobileVehicleKindDto, MobileVescRideWarningDto,
    RideDatabaseHandle, TemperatureReading, core_battery_level, core_measured,
    core_measured_battery_current, core_measured_voltage, core_temperature,
    map_ride_database_error,
};

/// Component whose measured temperature is selected for the shared Ride summary.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, uniffi::Enum)]
pub enum MobileRideTemperatureComponentDto {
    /// No component is selected because a generic temperature pushback warning is active.
    Unavailable,
    /// The hottest eligible reported temperature across available components.
    Hottest,
    /// The controller temperature selected by a MOSFET warning.
    Controller,
    /// The motor temperature selected by a motor warning.
    Motor,
}

/// Temperature telemetry considered by the shared Ride summary policy.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, uniffi::Record)]
pub struct MobileRideTemperatureInputDto {
    pub warning: Option<MobileVescRideWarningDto>,
    /// True when typed snapshot telemetry is present, even if a component value is missing.
    pub has_typed_telemetry: bool,
    pub controller_temperature: Option<TemperatureReading>,
    pub controller_temperature_observed_at_ms: Option<MobileMonotonicMillisDto>,
    pub motor_temperature: Option<TemperatureReading>,
    pub motor_temperature_observed_at_ms: Option<MobileMonotonicMillisDto>,
    pub battery_temperature: Option<TemperatureReading>,
    pub battery_temperature_observed_at_ms: Option<MobileMonotonicMillisDto>,
    /// Legacy VESC snapshot values without source or quality metadata. Used only when typed
    /// telemetry is absent, and only while the legacy snapshot timestamp is fresh.
    pub legacy_controller_temperature_millicelsius: Option<i32>,
    pub legacy_motor_temperature_millicelsius: Option<i32>,
    pub legacy_observed_at_ms: Option<MobileMonotonicMillisDto>,
}

/// The shared Ride summary temperature selection and its component-specific warning identity.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileRideTemperatureProjectionDto {
    pub component: MobileRideTemperatureComponentDto,
    /// Measured temperature in millicelsius. `Some(0)` is an actual measured zero.
    pub value_millicelsius: Option<i32>,
}

fn qualified_temperature(
    reading: Option<TemperatureReading>,
    observed_at: Option<MobileMonotonicMillisDto>,
    now_ms: u64,
) -> Option<i32> {
    let reading = reading?;
    (reading.source == MobileValueSourceDto::Reported
        && reading.quality == MobileValueQualityDto::Known
        && crate::ride_activity_work::telemetry_sample_is_fresh(
            Some(observed_at?.milliseconds),
            now_ms,
        ))
    .then_some(reading.value.value)
}

/// Selects the temperature value and component label shared by the iOS and Android Ride screens.
///
/// Component warnings take priority and select only their named component. Generic temperature
/// pushback withholds the summary value. Otherwise the hottest reported, known, fresh component
/// wins. Missing, stale, estimated, and unknown-quality measurements are omitted.
#[uniffi::export]
#[must_use]
pub fn mobile_project_ride_temperature(
    input: MobileRideTemperatureInputDto,
    is_stale: bool,
    now_ms: u64,
) -> MobileRideTemperatureProjectionDto {
    use MobileRideTemperatureComponentDto::{Controller, Hottest, Motor, Unavailable};

    let component = match input.warning {
        Some(MobileVescRideWarningDto::MotorTemperature) => Motor,
        Some(MobileVescRideWarningDto::MosfetTemperature) => Controller,
        Some(MobileVescRideWarningDto::TemperaturePushback) => Unavailable,
        _ => Hottest,
    };
    if is_stale || component == Unavailable {
        return MobileRideTemperatureProjectionDto {
            component,
            value_millicelsius: None,
        };
    }

    let reported_known_fresh = |reading, at| qualified_temperature(reading, at, now_ms);

    let typed_value_millicelsius = match component {
        Controller => reported_known_fresh(
            input.controller_temperature,
            input.controller_temperature_observed_at_ms,
        ),
        Motor => reported_known_fresh(
            input.motor_temperature,
            input.motor_temperature_observed_at_ms,
        ),
        Hottest => [
            reported_known_fresh(
                input.controller_temperature,
                input.controller_temperature_observed_at_ms,
            ),
            reported_known_fresh(
                input.motor_temperature,
                input.motor_temperature_observed_at_ms,
            ),
            reported_known_fresh(
                input.battery_temperature,
                input.battery_temperature_observed_at_ms,
            ),
        ]
        .into_iter()
        .flatten()
        .max(),
        Unavailable => None,
    };
    let value_millicelsius = typed_value_millicelsius.or_else(|| {
        if input.has_typed_telemetry
            || !crate::ride_activity_work::telemetry_sample_is_fresh(
                input.legacy_observed_at_ms.map(|at| at.milliseconds),
                now_ms,
            )
        {
            return None;
        }
        match component {
            Hottest => [
                input.legacy_controller_temperature_millicelsius,
                input.legacy_motor_temperature_millicelsius,
            ]
            .into_iter()
            .flatten()
            .max(),
            Controller | Motor | Unavailable => None,
        }
    });

    MobileRideTemperatureProjectionDto {
        component,
        value_millicelsius,
    }
}

/// Whether a retained Refloat switch stop belongs in the live Ride warning banner.
///
/// Ready boards can keep the last dismount reason until the next engagement.
/// Leave the diagnostic stop reason intact. Motion overrides a parked state.
#[uniffi::export]
#[must_use]
pub fn mobile_ride_shows_footpad_stop(
    operating_state: crate::RideOperatingState,
    speed_mm_per_s: Option<i32>,
) -> bool {
    horizon_ride_shows_footpad_stop(
        crate::core_ride_operating_state(operating_state),
        speed_mm_per_s.map(CoreSpeed::from_millimetres_per_second),
    )
}

/// Shared telemetry staleness window in monotonic milliseconds.
///
/// Backed by [`cutout_ride_maps::TELEMETRY_FRESHNESS_MILLISECONDS`]. An observation is fresh
/// while `now_ms.saturating_sub(observed_at_ms) <= window` and stale strictly after (`>`).
#[must_use]
#[uniffi::export]
pub fn mobile_ride_telemetry_stale_after_ms() -> u64 {
    cutout_ride_maps::TELEMETRY_FRESHNESS_MILLISECONDS
}

/// Returns `true` only when `observed_at_ms` is not in the future and is strictly older than
/// [`mobile_ride_telemetry_stale_after_ms`], matching [`cutout_ride_maps::telemetry_freshness`].
#[must_use]
#[uniffi::export]
pub fn mobile_ride_telemetry_is_stale(observed_at_ms: u64, now_ms: u64) -> bool {
    cutout_ride_maps::telemetry_freshness(
        Some(cutout_ride_maps::MonotonicMilliseconds::new(observed_at_ms)),
        cutout_ride_maps::MonotonicMilliseconds::new(now_ms),
    ) == cutout_ride_maps::TelemetryFreshness::Stale
}

/// Configurable primary Ride instrument presentation.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, uniffi::Enum)]
pub enum MobileRideFaceStyleDto {
    /// Scenic sunset landscape over headroom and battery pair.
    Horizon,
}

impl From<RideFaceStyle> for MobileRideFaceStyleDto {
    fn from(value: RideFaceStyle) -> Self {
        match value {
            RideFaceStyle::Horizon => Self::Horizon,
        }
    }
}

impl From<MobileRideFaceStyleDto> for RideFaceStyle {
    fn from(value: MobileRideFaceStyleDto) -> Self {
        match value {
            MobileRideFaceStyleDto::Horizon => Self::Horizon,
        }
    }
}

/// Configurable visual palette for the Ride cockpit.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, uniffi::Enum)]
pub enum MobileRidePaletteDto {
    /// Pine-black and warm bone in Dark; off-white and deep forest in Daylight.
    TrailPine,
    /// Matte graphite and signal yellow in Dark; warm chalk and near-black in Daylight.
    GraphiteSignal,
    /// Adaptive OS high-contrast palette.
    SystemAdaptive,
}

impl From<RidePalette> for MobileRidePaletteDto {
    fn from(value: RidePalette) -> Self {
        match value {
            RidePalette::TrailPine => Self::TrailPine,
            RidePalette::GraphiteSignal => Self::GraphiteSignal,
            RidePalette::SystemAdaptive => Self::SystemAdaptive,
        }
    }
}

impl From<MobileRidePaletteDto> for RidePalette {
    fn from(value: MobileRidePaletteDto) -> Self {
        match value {
            MobileRidePaletteDto::TrailPine => Self::TrailPine,
            MobileRidePaletteDto::GraphiteSignal => Self::GraphiteSignal,
            MobileRidePaletteDto::SystemAdaptive => Self::SystemAdaptive,
        }
    }
}

/// Configurable secondary telemetry tile displayed on the Ride instrument deck.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, uniffi::Enum)]
pub enum MobileRideTelemetryTileKindDto {
    /// Pack voltage in volts.
    PackVoltage,
    /// Battery/input current in amps.
    BatteryCurrent,
    /// Motor/phase current in amps.
    MotorCurrent,
    /// Electrical power in watts or kilowatts.
    Power,
    /// Hottest available vehicle temperature.
    Temperature,
    /// Controller/board temperature.
    ControllerTemperature,
    /// Motor temperature.
    MotorTemperature,
    /// Vehicle pitch angle in degrees.
    Pitch,
    /// Vehicle roll angle in degrees.
    Roll,
    /// Cumulative vehicle odometer distance.
    Odometer,
    /// Current trip distance.
    TripDistance,
    /// Phone GPS speed alongside wheel speed.
    GpsSpeed,
    /// BMS cell voltage spread in millivolts.
    CellSpread,
}

impl From<RideTelemetryTileKind> for MobileRideTelemetryTileKindDto {
    fn from(value: RideTelemetryTileKind) -> Self {
        match value {
            RideTelemetryTileKind::PackVoltage => Self::PackVoltage,
            RideTelemetryTileKind::BatteryCurrent => Self::BatteryCurrent,
            RideTelemetryTileKind::MotorCurrent => Self::MotorCurrent,
            RideTelemetryTileKind::Power => Self::Power,
            RideTelemetryTileKind::Temperature => Self::Temperature,
            RideTelemetryTileKind::ControllerTemperature => Self::ControllerTemperature,
            RideTelemetryTileKind::MotorTemperature => Self::MotorTemperature,
            RideTelemetryTileKind::Pitch => Self::Pitch,
            RideTelemetryTileKind::Roll => Self::Roll,
            RideTelemetryTileKind::Odometer => Self::Odometer,
            RideTelemetryTileKind::TripDistance => Self::TripDistance,
            RideTelemetryTileKind::GpsSpeed => Self::GpsSpeed,
            RideTelemetryTileKind::CellSpread => Self::CellSpread,
        }
    }
}

impl From<MobileRideTelemetryTileKindDto> for RideTelemetryTileKind {
    fn from(value: MobileRideTelemetryTileKindDto) -> Self {
        match value {
            MobileRideTelemetryTileKindDto::PackVoltage => Self::PackVoltage,
            MobileRideTelemetryTileKindDto::BatteryCurrent => Self::BatteryCurrent,
            MobileRideTelemetryTileKindDto::MotorCurrent => Self::MotorCurrent,
            MobileRideTelemetryTileKindDto::Power => Self::Power,
            MobileRideTelemetryTileKindDto::Temperature => Self::Temperature,
            MobileRideTelemetryTileKindDto::ControllerTemperature => Self::ControllerTemperature,
            MobileRideTelemetryTileKindDto::MotorTemperature => Self::MotorTemperature,
            MobileRideTelemetryTileKindDto::Pitch => Self::Pitch,
            MobileRideTelemetryTileKindDto::Roll => Self::Roll,
            MobileRideTelemetryTileKindDto::Odometer => Self::Odometer,
            MobileRideTelemetryTileKindDto::TripDistance => Self::TripDistance,
            MobileRideTelemetryTileKindDto::GpsSpeed => Self::GpsSpeed,
            MobileRideTelemetryTileKindDto::CellSpread => Self::CellSpread,
        }
    }
}

/// Per-vehicle configurable Ride cockpit display preferences.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileRideDisplayPreferencesDto {
    /// Selected primary headroom instrument face.
    pub face_style: MobileRideFaceStyleDto,
    /// Selected Dark/Daylight visual palette.
    pub palette: MobileRidePaletteDto,
    /// Ordered, deduplicated secondary telemetry tiles.
    pub tiles: Vec<MobileRideTelemetryTileKindDto>,
    /// Whether the live session peaks strip is shown.
    pub show_session_strip: bool,
    /// Prefer estimated range over temperature in the final Ride summary slot.
    pub show_estimated_range: bool,
    /// Use kilometres and kilometres per hour for this vehicle's Ride readings.
    pub use_metric_units: bool,
    /// Remaining headroom permille threshold for the visual alarm gate (`50..=500`).
    pub alarm_headroom_permille: u16,
}

impl From<RideDisplayPreferences> for MobileRideDisplayPreferencesDto {
    fn from(value: RideDisplayPreferences) -> Self {
        let alarm_headroom_permille = value.alarm_headroom().as_permille();
        Self {
            face_style: value.face_style.into(),
            palette: value.palette.into(),
            tiles: value.tiles.into_iter().map(Into::into).collect(),
            show_session_strip: value.show_session_strip,
            show_estimated_range: value.show_estimated_range,
            use_metric_units: value.use_metric_units,
            alarm_headroom_permille,
        }
    }
}

impl From<MobileRideDisplayPreferencesDto> for RideDisplayPreferences {
    fn from(value: MobileRideDisplayPreferencesDto) -> Self {
        Self {
            face_style: value.face_style.into(),
            palette: value.palette.into(),
            tiles: value.tiles.into_iter().map(Into::into).collect(),
            show_session_strip: value.show_session_strip,
            show_estimated_range: value.show_estimated_range,
            use_metric_units: value.use_metric_units,
            alarm_headroom_permille: HeadroomPermille::alarm_clamped(value.alarm_headroom_permille)
                .as_permille(),
        }
    }
}

/// Direction of remaining headroom over the recent rolling trace.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileHeadroomTrendDto {
    /// No fresh headroom trace is available.
    Unavailable,
    /// Headroom is at or below the configured alarm threshold.
    NearLimit,
    /// Headroom has dropped meaningfully over the recent window.
    Dipping,
    /// Headroom has climbed meaningfully over the recent window.
    Recovering,
    /// Headroom is holding steady above the alarm threshold.
    Steady,
}

impl From<HeadroomTrend> for MobileHeadroomTrendDto {
    fn from(value: HeadroomTrend) -> Self {
        match value {
            HeadroomTrend::Unavailable => Self::Unavailable,
            HeadroomTrend::NearLimit => Self::NearLimit,
            HeadroomTrend::Dipping => Self::Dipping,
            HeadroomTrend::Recovering => Self::Recovering,
            HeadroomTrend::Steady => Self::Steady,
        }
    }
}

/// One projected point inside the rolling headroom trace window.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileHeadroomTracePointDto {
    /// Milliseconds from the start of the rolling window.
    pub offset_ms: u32,
    /// Remaining headroom in permille (`0..=1_000`).
    pub headroom_permille: u16,
    /// False when preceded by a dropout gap.
    pub connected_to_previous: bool,
}

impl From<HeadroomTracePoint> for MobileHeadroomTracePointDto {
    fn from(value: HeadroomTracePoint) -> Self {
        Self {
            offset_ms: value.offset_ms,
            headroom_permille: value.headroom_permille,
            connected_to_previous: value.connected_to_previous,
        }
    }
}

/// Projected 10-second rolling headroom trace ready for native Canvas rendering.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileHeadroomTraceProjectionDto {
    /// Total time window covered by `offset_ms`.
    pub window_ms: u32,
    /// Ordered trace points within the rolling window.
    pub points: Vec<MobileHeadroomTracePointDto>,
    /// Latest fresh headroom permille when available and not stale.
    pub latest_headroom_permille: Option<u16>,
    /// Trailing gap duration in milliseconds when silence exceeds the gap threshold.
    pub trailing_gap_ms: Option<u32>,
    /// True when the latest sample is older than the caller's freshness threshold.
    pub is_stale: bool,
    /// Summary trend derived from recent samples and the alarm gate.
    pub trend: MobileHeadroomTrendDto,
    /// Configured remaining-headroom alarm threshold in permille.
    pub alarm_threshold_permille: u16,
}

impl From<HeadroomTraceProjection> for MobileHeadroomTraceProjectionDto {
    fn from(value: HeadroomTraceProjection) -> Self {
        Self {
            window_ms: value.window_ms,
            points: value.points.into_iter().map(Into::into).collect(),
            latest_headroom_permille: value.latest_headroom_permille,
            trailing_gap_ms: value.trailing_gap_ms,
            is_stale: value.is_stale,
            trend: value.trend.into(),
            alarm_threshold_permille: value.alarm_threshold_permille,
        }
    }
}

/// Live peaks and energy usage accumulated over the current connected ride session.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, uniffi::Record)]
pub struct MobileRideSessionPeaksDto {
    /// Highest observed speed magnitude in millimetres per second.
    pub max_speed_mm_per_s: Option<i32>,
    /// Lowest observed remaining headroom permille (`0..=1_000`).
    pub min_headroom_permille: Option<u16>,
    /// Highest observed PWM/duty usage permille (`0..=1_000`).
    pub peak_pwm_permille: Option<u16>,
    /// First observed battery percentage during this session.
    pub start_battery_percent: Option<u8>,
    /// Latest observed battery percentage during this session.
    pub latest_battery_percent: Option<u8>,
    /// Saturated battery percentage depleted since the start of this session.
    pub battery_used_percent: Option<u8>,
    /// Highest observed electrical power in milliwatts.
    pub max_power_milliwatts: Option<i64>,
    /// Highest observed vehicle temperature in millicelsius.
    pub max_temperature_millicelsius: Option<i32>,
}

impl From<RideSessionPeaks> for MobileRideSessionPeaksDto {
    fn from(value: RideSessionPeaks) -> Self {
        Self {
            max_speed_mm_per_s: value.max_speed.map(CoreSpeed::as_millimetres_per_second),
            min_headroom_permille: value.min_headroom_permille,
            peak_pwm_permille: value.peak_pwm_permille,
            start_battery_percent: value.start_battery_percent,
            latest_battery_percent: value.latest_battery_percent,
            battery_used_percent: value.battery_used_percent(),
            max_power_milliwatts: value.max_power.map(CorePower::as_milliwatts),
            max_temperature_millicelsius: value
                .max_temperature
                .map(CoreTemperature::as_millicelsius),
        }
    }
}

/// Returns capability-appropriate default Ride cockpit preferences for one vehicle class.
#[uniffi::export]
#[must_use]
pub fn mobile_default_ride_display_preferences(
    vehicle_kind: MobileVehicleKindDto,
) -> MobileRideDisplayPreferencesDto {
    RideDisplayPreferences::default_for_vehicle(VehicleKind::from(vehicle_kind)).into()
}

/// Normalizes Ride cockpit preferences (deduplicating tiles and clamping alarm headroom).
#[uniffi::export]
#[must_use]
pub fn mobile_normalize_ride_display_preferences(
    preferences: MobileRideDisplayPreferencesDto,
) -> MobileRideDisplayPreferencesDto {
    RideDisplayPreferences::from(preferences)
        .normalized()
        .into()
}

/// Returns the canonical ordered list of all configurable Ride telemetry tiles.
#[uniffi::export]
#[must_use]
pub fn mobile_all_ride_telemetry_tiles() -> Vec<MobileRideTelemetryTileKindDto> {
    RideTelemetryTileKind::ALL
        .into_iter()
        .map(Into::into)
        .collect()
}

#[derive(Debug, Default)]
struct RideCockpitTrackerState {
    scope: Option<(crate::MobileConnectionAttemptTokenDto, MobileVehicleKindDto)>,
    last_sample: Option<(TelemetrySnapshot, u64)>,
    headroom_trace: HeadroomTraceBuffer,
    session_peaks: RideSessionPeaksTracker,
    latest_pwm_at_ms: Option<u64>,
}

impl RideCockpitTrackerState {
    fn observe(&mut self, snapshot: &TelemetrySnapshot, fallback_at: MonotonicTimestamp) {
        self.headroom_trace.observe_snapshot(snapshot, fallback_at);
        let pwm_at_ms = snapshot
            .pwm_observed_at_ms
            .or(snapshot.at_ms)
            .unwrap_or(fallback_at)
            .as_milliseconds();
        let pwm_is_stale = self
            .latest_pwm_at_ms
            .is_some_and(|latest| pwm_at_ms < latest);
        if snapshot.pwm.is_some() || self.latest_pwm_at_ms.is_some() {
            self.latest_pwm_at_ms = Some(
                self.latest_pwm_at_ms
                    .map_or(pwm_at_ms, |latest| latest.max(pwm_at_ms)),
            );
        }
        // Peaks share the snapshot clock, so a retained older PWM must not raise them.
        let mut peaks_snapshot = *snapshot;
        if pwm_is_stale {
            peaks_snapshot.pwm = None;
        }
        self.session_peaks
            .observe_with_fallback(&peaks_snapshot, fallback_at);
    }
}

/// Compact live telemetry values for feeding [`MobileRideCockpitTracker`] from native wrappers.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, uniffi::Record)]
pub struct MobileRideCockpitValuesDto {
    /// Speed in millimetres per second.
    pub speed_mm_per_s: Option<i32>,
    /// Reported PWM / duty usage in permille (`-1_000..=1_000`).
    pub pwm_permille: Option<i16>,
    /// Monotonic timestamp of the PWM observation when tracked separately from `observed_at_ms`.
    pub pwm_observed_at_ms: Option<u64>,
    /// Reported or estimated battery percentage (`0..=100`).
    pub battery_percent: Option<u8>,
    /// Pack voltage in millivolts.
    pub voltage_millivolts: Option<i32>,
    /// Signed battery current in milliamps (positive = discharging out of pack, negative = regen in).
    pub battery_current_milliamps: Option<i32>,
    /// Reported electrical power in milliwatts.
    pub power_milliwatts: Option<i64>,
    /// Hottest vehicle temperature in millicelsius.
    pub temperature_millicelsius: Option<i32>,
}

/// Rust-owned live Ride cockpit tracker retaining the rolling 10-second headroom trace
/// and session peaks for the active connected ride.
#[derive(Debug, uniffi::Object)]
pub struct MobileRideCockpitTracker {
    state: Mutex<RideCockpitTrackerState>,
}

#[uniffi::export]
impl MobileRideCockpitTracker {
    /// Creates an empty live cockpit tracker.
    #[uniffi::constructor]
    #[must_use]
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(RideCockpitTrackerState::default()),
        })
    }

    /// Clears retained rolling trace samples, session peaks, and the PWM freshness watermark.
    pub fn reset(&self) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        *state = RideCockpitTrackerState::default();
    }

    /// Fallback for feeds without a session-owned cockpit. Re-rendering the same
    /// sample cannot advance the trace, and an attempt or vehicle change clears it.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI records are passed by value"
    )]
    pub fn observe_scoped(
        &self,
        attempt: crate::MobileConnectionAttemptTokenDto,
        vehicle_kind: MobileVehicleKindDto,
        snapshot: Option<MobileTelemetrySnapshotDto>,
        now_ms: u64,
    ) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let scope = Some((attempt, vehicle_kind));
        if state.scope != scope {
            *state = RideCockpitTrackerState {
                scope,
                ..Default::default()
            };
        }
        if let Some(snapshot) = snapshot {
            let at = snapshot.at_ms.map_or(now_ms, |v| v.milliseconds);
            let sample = core_snapshot_for_cockpit(&snapshot);
            if state.last_sample != Some((sample, at)) {
                state.observe(&sample, MonotonicTimestamp::from_milliseconds(at));
                state.last_sample = Some((sample, at));
            }
        }
    }

    /// Observes one mobile telemetry snapshot at the given monotonic timestamp.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI record arguments cross this boundary by value"
    )]
    pub fn observe_snapshot(&self, snapshot: MobileTelemetrySnapshotDto, observed_at_ms: u64) {
        let core_snapshot = core_snapshot_for_cockpit(&snapshot);
        let fallback_at = MonotonicTimestamp::from_milliseconds(observed_at_ms);
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.observe(&core_snapshot, fallback_at);
    }

    /// Observes compact live telemetry values at the given monotonic timestamp.
    pub fn observe_values(&self, values: MobileRideCockpitValuesDto, observed_at_ms: u64) {
        let battery_current = values.battery_current_milliamps.map(|milliamps| {
            let current = match milliamps.cmp(&0) {
                std::cmp::Ordering::Greater => {
                    CoreBatteryCurrent::current_out(milliamps.unsigned_abs())
                }
                std::cmp::Ordering::Less => {
                    CoreBatteryCurrent::current_in(milliamps.unsigned_abs())
                }
                std::cmp::Ordering::Equal => CoreBatteryCurrent::Zero,
            };
            Measured::reported(current)
        });
        let core_snapshot = TelemetrySnapshot {
            at_ms: Some(MonotonicTimestamp::from_milliseconds(observed_at_ms)),
            pwm_observed_at_ms: values
                .pwm_observed_at_ms
                .map(MonotonicTimestamp::from_milliseconds),
            speed: values
                .speed_mm_per_s
                .map(|value| Measured::reported(CoreSpeed::from_millimetres_per_second(value))),
            voltage: values
                .voltage_millivolts
                .map(|value| Measured::reported(CoreVoltage::from_millivolts(value))),
            battery_current,
            power: values
                .power_milliwatts
                .map(|value| Measured::reported(CorePower::from_milliwatts(value))),
            controller_temperature: values
                .temperature_millicelsius
                .map(|value| Measured::reported(CoreTemperature::from_millicelsius(value))),
            pwm: values
                .pwm_permille
                .map(|value| Measured::reported(CoreDutyCycle::from_permille(value))),
            battery_level_reported: values
                .battery_percent
                .map(|value| Measured::reported(CoreBatteryLevel::from_percent(value))),
            ..TelemetrySnapshot::default()
        };
        let fallback_at = MonotonicTimestamp::from_milliseconds(observed_at_ms);
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.observe(&core_snapshot, fallback_at);
    }

    /// Projects the rolling 10-second headroom trace ending at `now_ms`.
    #[must_use]
    pub fn project_headroom_trace(
        &self,
        now_ms: u64,
        stale_after_ms: u64,
        alarm_threshold_permille: u16,
    ) -> MobileHeadroomTraceProjectionDto {
        let alarm_threshold = HeadroomPermille::alarm_clamped(alarm_threshold_permille);
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state
            .headroom_trace
            .project(
                MonotonicTimestamp::from_milliseconds(now_ms),
                stale_after_ms,
                alarm_threshold.as_permille(),
            )
            .into()
    }

    /// Returns the accumulated live session peaks.
    #[must_use]
    pub fn session_peaks(&self) -> MobileRideSessionPeaksDto {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.session_peaks.snapshot().into()
    }
}

fn core_snapshot_for_cockpit(snapshot: &MobileTelemetrySnapshotDto) -> TelemetrySnapshot {
    let mut core_snapshot = TelemetrySnapshot {
        pwm_observed_at_ms: snapshot
            .pwm_observed_at_ms
            .map(|value| MonotonicTimestamp::from_milliseconds(value.milliseconds)),
        speed: snapshot.speed.map(|reading| {
            core_measured(
                CoreSpeed::from_millimetres_per_second(reading.value.value),
                reading.source,
                reading.quality,
                reading.verification,
            )
        }),
        voltage: snapshot.voltage.map(core_measured_voltage),
        battery_current: snapshot.battery_current.map(core_measured_battery_current),
        power: snapshot.power.map(|reading| {
            core_measured(
                CorePower::from_milliwatts(reading.value.value),
                reading.source,
                reading.quality,
                reading.verification,
            )
        }),
        controller_temperature: snapshot.controller_temperature.map(core_temperature),
        motor_temperature: snapshot.motor_temperature.map(core_temperature),
        battery_temperature: snapshot.battery_temperature.map(core_temperature),
        pwm: snapshot
            .pwm
            .map(|duty| Measured::reported(CoreDutyCycle::from_permille(duty.permille))),
        battery_level_reported: snapshot.battery_level_reported.map(core_battery_level),
        battery_level_estimated: snapshot.battery_level_estimated.map(core_battery_level),
        ..TelemetrySnapshot::default()
    };

    cutout_core::apply_cockpit_observation_times(
        &mut core_snapshot,
        cutout_core::CockpitTelemetryObservationTimes {
            power_ms: snapshot
                .power_observed_at_ms
                .map(|value| value.milliseconds),
            controller_temperature_ms: snapshot
                .controller_temperature_observed_at_ms
                .map(|value| value.milliseconds),
            motor_temperature_ms: snapshot
                .motor_temperature_observed_at_ms
                .map(|value| value.milliseconds),
            battery_temperature_ms: snapshot
                .battery_temperature_observed_at_ms
                .map(|value| value.milliseconds),
            battery_level_reported_ms: snapshot
                .battery_level_reported_observed_at_ms
                .map(|value| value.milliseconds),
            battery_level_estimated_ms: snapshot
                .battery_level_estimated_observed_at_ms
                .map(|value| value.milliseconds),
        },
    );
    // Field deltas advance the clock even when the source has no overall timestamp.
    core_snapshot.at_ms = snapshot
        .at_ms
        .map(|value| MonotonicTimestamp::from_milliseconds(value.milliseconds));
    core_snapshot
}

fn parse_ride_display_target(
    device_identity: &str,
) -> Result<RideDisplayTarget, MobileRideDatabaseError> {
    RideDisplayTarget::parse(device_identity).ok_or(MobileRideDatabaseError::StorageFailure)
}

#[uniffi::export]
impl RideDatabaseHandle {
    /// Loads durable Ride cockpit display preferences for one device identity, falling back to
    /// capability-appropriate defaults for `vehicle_kind` when none have been saved yet.
    ///
    /// # Errors
    ///
    /// Returns a typed database error when the identity is empty or SQLite read fails.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI owns boundary strings"
    )]
    pub fn ride_display_preferences(
        &self,
        device_identity: String,
        vehicle_kind: MobileVehicleKindDto,
    ) -> Result<MobileRideDisplayPreferencesDto, MobileRideDatabaseError> {
        let target = parse_ride_display_target(&device_identity)?;
        self.inner
            .ride_display_preferences_for_target(target, VehicleKind::from(vehicle_kind))
            .map(Into::into)
            .map_err(map_ride_database_error)
    }

    /// Saves normalized Ride cockpit display preferences for one device identity and returns
    /// the stored normalized preferences.
    ///
    /// # Errors
    ///
    /// Returns a typed database error when the identity is empty or SQLite write fails.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI owns boundary strings and records"
    )]
    pub fn save_ride_display_preferences(
        &self,
        device_identity: String,
        preferences: MobileRideDisplayPreferencesDto,
    ) -> Result<MobileRideDisplayPreferencesDto, MobileRideDatabaseError> {
        self.save_ride_display_settings(device_identity, preferences, None)
    }

    /// Persists the complete Ride display edit for one device. An unchanged scene
    /// should be omitted so a separate scene edit cannot be overwritten.
    ///
    /// # Errors
    /// Returns a typed database error if the identity is invalid or the edit cannot commit.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI owns boundary strings and records"
    )]
    pub fn save_ride_display_settings(
        &self,
        device_identity: String,
        preferences: MobileRideDisplayPreferencesDto,
        scene: Option<crate::MobileHorizonScenePreferencesDto>,
    ) -> Result<MobileRideDisplayPreferencesDto, MobileRideDatabaseError> {
        let target = parse_ride_display_target(&device_identity)?;
        self.inner
            .save_ride_display_settings(target, preferences.into(), scene.map(Into::into))
            .map(Into::into)
            .map_err(map_ride_database_error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retained_switch_stop_is_history_only_when_parked_without_motion() {
        use crate::RideOperatingState::{Charging, Parked, Riding, Standing, Unknown};
        for state in [Parked, Charging] {
            for speed in [None, Some(0), Some(-1), Some(1)] {
                assert!(!mobile_ride_shows_footpad_stop(state, speed));
            }
            for speed in [-5_000, -500, 500, 5_000] {
                assert!(mobile_ride_shows_footpad_stop(state, Some(speed)));
            }
        }
        for state in [Riding, Standing, Unknown] {
            assert!(mobile_ride_shows_footpad_stop(state, Some(0)));
            assert!(mobile_ride_shows_footpad_stop(state, None));
        }
    }
    use crate::{
        BatteryCurrent, BatteryCurrentReading, BatteryLevel, BatteryLevelReading, DutyCycle,
        MobileMonotonicMillisDto, MobileValueQualityDto, MobileValueSourceDto,
        MobileVerificationStatusDto, Power, PowerReading, RideOperatingState, Speed, SpeedReading,
        Temperature, TemperatureReading, Voltage, VoltageReading,
    };

    fn temperature_reading(
        value: i32,
        source: MobileValueSourceDto,
        quality: MobileValueQualityDto,
    ) -> TemperatureReading {
        TemperatureReading {
            value: Temperature { value },
            source,
            quality,
            verification: MobileVerificationStatusDto::HardwareVerified,
        }
    }

    fn temperature_input() -> MobileRideTemperatureInputDto {
        MobileRideTemperatureInputDto {
            warning: None,
            has_typed_telemetry: true,
            controller_temperature: Some(temperature_reading(
                40_000,
                MobileValueSourceDto::Reported,
                MobileValueQualityDto::Known,
            )),
            controller_temperature_observed_at_ms: Some(MobileMonotonicMillisDto {
                milliseconds: 10_000,
            }),
            motor_temperature: Some(temperature_reading(
                60_000,
                MobileValueSourceDto::Reported,
                MobileValueQualityDto::Known,
            )),
            motor_temperature_observed_at_ms: Some(MobileMonotonicMillisDto {
                milliseconds: 10_000,
            }),
            battery_temperature: Some(temperature_reading(
                20_000,
                MobileValueSourceDto::Reported,
                MobileValueQualityDto::Known,
            )),
            battery_temperature_observed_at_ms: Some(MobileMonotonicMillisDto {
                milliseconds: 10_000,
            }),
            legacy_controller_temperature_millicelsius: None,
            legacy_motor_temperature_millicelsius: None,
            legacy_observed_at_ms: None,
        }
    }

    #[test]
    fn ride_temperature_projection_applies_the_same_component_warning_rules() {
        let mut input = temperature_input();
        input.warning = Some(MobileVescRideWarningDto::MotorTemperature);
        assert_eq!(
            mobile_project_ride_temperature(input, false, 10_100),
            MobileRideTemperatureProjectionDto {
                component: MobileRideTemperatureComponentDto::Motor,
                value_millicelsius: Some(60_000),
            }
        );

        input.warning = Some(MobileVescRideWarningDto::MosfetTemperature);
        assert_eq!(
            mobile_project_ride_temperature(input, false, 10_100),
            MobileRideTemperatureProjectionDto {
                component: MobileRideTemperatureComponentDto::Controller,
                value_millicelsius: Some(40_000),
            }
        );

        input.warning = Some(MobileVescRideWarningDto::TemperaturePushback);
        assert_eq!(
            mobile_project_ride_temperature(input, false, 10_100),
            MobileRideTemperatureProjectionDto {
                component: MobileRideTemperatureComponentDto::Unavailable,
                value_millicelsius: None,
            }
        );
    }

    #[test]
    fn ride_temperature_projection_filters_source_quality_freshness_and_keeps_zero() {
        let mut input = temperature_input();
        input.motor_temperature = Some(temperature_reading(
            90_000,
            MobileValueSourceDto::Estimated,
            MobileValueQualityDto::Known,
        ));
        input.controller_temperature = Some(temperature_reading(
            80_000,
            MobileValueSourceDto::Reported,
            MobileValueQualityDto::Inferred,
        ));
        input.battery_temperature = Some(temperature_reading(
            0,
            MobileValueSourceDto::Reported,
            MobileValueQualityDto::Known,
        ));
        input.battery_temperature_observed_at_ms = Some(MobileMonotonicMillisDto {
            milliseconds: 10_000,
        });
        assert_eq!(
            mobile_project_ride_temperature(input, false, 10_000),
            MobileRideTemperatureProjectionDto {
                component: MobileRideTemperatureComponentDto::Hottest,
                value_millicelsius: Some(0),
            }
        );

        assert_eq!(
            mobile_project_ride_temperature(input, true, 10_000).value_millicelsius,
            None
        );
        input.battery_temperature_observed_at_ms = None;
        assert_eq!(
            mobile_project_ride_temperature(input, false, 10_000).value_millicelsius,
            None
        );
    }

    #[test]
    fn ride_temperature_legacy_fallback_is_blocked_by_any_typed_snapshot() {
        let mut input = MobileRideTemperatureInputDto {
            has_typed_telemetry: false,
            legacy_controller_temperature_millicelsius: Some(35_000),
            legacy_observed_at_ms: Some(MobileMonotonicMillisDto {
                milliseconds: 10_000,
            }),
            ..MobileRideTemperatureInputDto::default()
        };
        assert_eq!(
            mobile_project_ride_temperature(input, false, 10_000).value_millicelsius,
            Some(35_000)
        );
        input.has_typed_telemetry = true;
        assert_eq!(
            mobile_project_ride_temperature(input, false, 10_000).value_millicelsius,
            None
        );
    }

    #[test]
    fn ride_temperature_thermal_warnings_do_not_cross_fallback_or_accept_ineligible_readings() {
        use cutout_ride_maps::TELEMETRY_FRESHNESS_MILLISECONDS;

        let fresh_at = 10_000_u64;
        let deadline = fresh_at + TELEMETRY_FRESHNESS_MILLISECONDS;
        let mut motor_warning = temperature_input();
        motor_warning.warning = Some(MobileVescRideWarningDto::MotorTemperature);
        motor_warning.motor_temperature = None;
        motor_warning.motor_temperature_observed_at_ms = None;
        // Must not borrow controller or battery temperature when motor is missing.
        assert_eq!(
            mobile_project_ride_temperature(motor_warning, false, fresh_at),
            MobileRideTemperatureProjectionDto {
                component: MobileRideTemperatureComponentDto::Motor,
                value_millicelsius: None,
            }
        );

        let mut mosfet_warning = temperature_input();
        mosfet_warning.warning = Some(MobileVescRideWarningDto::MosfetTemperature);
        mosfet_warning.controller_temperature = Some(temperature_reading(
            0,
            MobileValueSourceDto::Reported,
            MobileValueQualityDto::Known,
        ));
        assert_eq!(
            mobile_project_ride_temperature(mosfet_warning, false, deadline),
            MobileRideTemperatureProjectionDto {
                component: MobileRideTemperatureComponentDto::Controller,
                value_millicelsius: Some(0),
            }
        );
        assert_eq!(
            mobile_project_ride_temperature(mosfet_warning, false, deadline + 1),
            MobileRideTemperatureProjectionDto {
                component: MobileRideTemperatureComponentDto::Controller,
                value_millicelsius: None,
            }
        );
        assert_eq!(
            mobile_project_ride_temperature(mosfet_warning, false, fresh_at - 1),
            MobileRideTemperatureProjectionDto {
                component: MobileRideTemperatureComponentDto::Controller,
                value_millicelsius: None,
            }
        );
        assert_eq!(
            mobile_project_ride_temperature(mosfet_warning, true, fresh_at),
            MobileRideTemperatureProjectionDto {
                component: MobileRideTemperatureComponentDto::Controller,
                value_millicelsius: None,
            }
        );

        // Calculated, estimated, inferred, and untimestamped readings are ineligible for thermal warnings.
        for (source, quality, observed_at) in [
            (
                MobileValueSourceDto::Calculated,
                MobileValueQualityDto::Known,
                Some(MobileMonotonicMillisDto {
                    milliseconds: fresh_at,
                }),
            ),
            (
                MobileValueSourceDto::Estimated,
                MobileValueQualityDto::Known,
                Some(MobileMonotonicMillisDto {
                    milliseconds: fresh_at,
                }),
            ),
            (
                MobileValueSourceDto::Reported,
                MobileValueQualityDto::Inferred,
                Some(MobileMonotonicMillisDto {
                    milliseconds: fresh_at,
                }),
            ),
            (
                MobileValueSourceDto::Reported,
                MobileValueQualityDto::Known,
                None,
            ),
        ] {
            let mut input = temperature_input();
            input.warning = Some(MobileVescRideWarningDto::MotorTemperature);
            input.motor_temperature = Some(temperature_reading(95_000, source, quality));
            input.motor_temperature_observed_at_ms = observed_at;
            assert_eq!(
                mobile_project_ride_temperature(input, false, fresh_at),
                MobileRideTemperatureProjectionDto {
                    component: MobileRideTemperatureComponentDto::Motor,
                    value_millicelsius: None,
                }
            );
        }

        // Legacy fallback never supplies a component-specific thermal warning even without typed telemetry.
        assert_thermal_warning_legacy_and_non_component(fresh_at);
    }

    fn assert_thermal_warning_legacy_and_non_component(fresh_at: u64) {
        let legacy_only = MobileRideTemperatureInputDto {
            warning: Some(MobileVescRideWarningDto::MotorTemperature),
            has_typed_telemetry: false,
            legacy_controller_temperature_millicelsius: Some(80_000),
            legacy_motor_temperature_millicelsius: Some(95_000),
            legacy_observed_at_ms: Some(MobileMonotonicMillisDto {
                milliseconds: fresh_at,
            }),
            ..MobileRideTemperatureInputDto::default()
        };
        assert_eq!(
            mobile_project_ride_temperature(legacy_only, false, fresh_at),
            MobileRideTemperatureProjectionDto {
                component: MobileRideTemperatureComponentDto::Motor,
                value_millicelsius: None,
            }
        );

        // Non-component warnings remain Hottest (not Motor or Controller).
        for warning in [
            None,
            Some(MobileVescRideWarningDto::None),
            Some(MobileVescRideWarningDto::LowVoltage),
            Some(MobileVescRideWarningDto::Current),
            Some(MobileVescRideWarningDto::DutyPushback),
            Some(MobileVescRideWarningDto::Error),
        ] {
            let mut input = temperature_input();
            input.warning = warning;
            assert_eq!(
                mobile_project_ride_temperature(input, false, fresh_at).component,
                MobileRideTemperatureComponentDto::Hottest
            );
        }
    }

    fn empty_snapshot() -> MobileTelemetrySnapshotDto {
        MobileTelemetrySnapshotDto {
            pack_capacity_wh: None,
            at_ms: None,
            speed_observed_at_ms: None,
            battery_current_observed_at_ms: None,
            voltage_observed_at_ms: None,
            pwm_observed_at_ms: None,
            speed: None,
            vesc_drivetrain_context: None,
            configured_vesc_drivetrains: Vec::new(),
            operating_state: RideOperatingState::Riding,
            vesc_operating_mode: None,
            ebike_assist_level: None,
            ebike_assist_level_observed_at_ms: None,
            vesc_warning: None,
            ride_warning_severity: None,
            vesc_fault_code: None,
            refloat_fault_code: None,
            vesc_stop_reason: None,
            voltage: None,
            battery_current: None,
            charge_mode: None,
            motor_current: None,
            power: None,
            power_domain: crate::MobilePowerMeasurementDomainDto::Unknown,
            power_observed_at_ms: None,
            power_flow: None,
            voltage_sag: None,
            controller_temperature: None,
            controller_temperature_observed_at_ms: None,
            motor_temperature: None,
            motor_temperature_observed_at_ms: None,
            battery_temperature: None,
            battery_temperature_observed_at_ms: None,
            pwm: None,
            distance: None,
            trip_distance: None,
            limp_home_range: None,
            pitch: None,
            balance_angle: None,
            roll: None,
            footpad: None,
            footpad_contact_observed_at_ms: None,
            footpad_adc1_observed_at_ms: None,
            footpad_adc2_observed_at_ms: None,
            battery_level_reported: None,
            battery_level_reported_observed_at_ms: None,
            battery_level_estimated: None,
            battery_level_estimated_observed_at_ms: None,
        }
    }

    #[test]
    fn ride_frame_uses_independent_inclusive_deadlines_and_preserves_zero() {
        let at = |milliseconds| Some(MobileMonotonicMillisDto { milliseconds });
        let mut s = empty_snapshot();
        s.at_ms = at(5_000);
        s.speed = Some(SpeedReading {
            value: Speed { value: 0 },
            source: MobileValueSourceDto::Reported,
            quality: MobileValueQualityDto::Known,
            verification: MobileVerificationStatusDto::HardwareVerified,
        });
        s.speed_observed_at_ms = at(3_000);
        s.battery_level_reported_observed_at_ms = at(3_100);
        s.battery_level_estimated_observed_at_ms = at(3_200);
        s.footpad_adc1_observed_at_ms = at(3_300);
        s.footpad_adc2_observed_at_ms = at(3_400);
        s.footpad_contact_observed_at_ms = at(3_500);
        s.power_observed_at_ms = at(4_000);
        s.voltage_observed_at_ms = at(u64::MAX);
        let frame = |now| {
            mobile_ride_frame(
                Some(s.clone()),
                now,
                true,
                MobileVehicleKindDto::Onewheel,
                None,
                false,
            )
        };
        assert_eq!(frame(5_000).speed_mm_per_s, Some(0));
        assert_eq!(frame(5_001).speed_mm_per_s, None);
        for now in [5_000, 5_100, 5_200, 5_300, 5_400, 5_500, 7_000, 9_000] {
            assert_eq!(frame(now).refresh_at_ms, Some(now + 1));
        }
        assert!(frame(7_001).stale);
        assert_eq!(frame(9_001).refresh_at_ms, None);
        assert_eq!(frame(u64::MAX).refresh_at_ms, None);
    }

    #[test]
    fn skateboard_ignores_footpad_data_and_switch_stops_even_with_refloat() {
        let mut s = empty_snapshot();
        s.at_ms = Some(MobileMonotonicMillisDto { milliseconds: 5000 });
        s.footpad_contact_observed_at_ms = Some(MobileMonotonicMillisDto { milliseconds: 3100 });
        s.vesc_warning = Some(MobileVescRideWarningDto::None);
        s.vesc_stop_reason = Some(crate::MobileVescRideStopReasonDto::SwitchFull);
        let vehicle = crate::mobile_ride_vehicle(
            MobileVehicleKindDto::Eskate,
            Some(crate::MobileProtocolFamilyDto::Vesc),
            Some(crate::MobileVescApplicationDiscoveryDto::Refloat),
        );
        assert!(!vehicle.shows_footpad);
        let kind = vehicle.vehicle_kind;
        let frame = mobile_ride_frame(Some(s), 5000, true, kind, None, false);
        assert_eq!(frame.refresh_at_ms, Some(7001));
        assert_eq!(frame.diagnostic_title_key, None);
        assert!(!frame.warning_active);
        let current = mobile_ride_warning_card(
            kind,
            MobileVescRideWarningDto::DutyPushback,
            crate::MobileVescRideStopReasonDto::SwitchHalf,
            RideOperatingState::Riding,
            Some(5000),
        )
        .unwrap();
        assert!(!current.shows_footpad);
        assert_eq!(current.title_key, "vesc.warning.duty_pushback");
    }

    #[test]
    fn wrist_switch_warnings_require_a_balance_board_and_never_hide_other_alarms() {
        use crate::{MobileHorizonMarginSeverityDto as M, MobileVescRideStopReasonDto as S};
        use MobileVehicleKindDto as K;
        use MobileVescRideWarningDto as W;
        let wrist = |kind, warning, speed, margin| {
            mobile_ride_wrist_warning(
                kind,
                warning,
                S::SwitchHalf,
                RideOperatingState::Parked,
                Some(speed),
                margin,
                true,
            )
        };
        assert_eq!(wrist(K::Eskate, W::None, 1000, M::Healthy), None);
        assert_eq!(wrist(K::Onewheel, W::None, 0, M::Healthy), None);
        assert_eq!(
            wrist(K::Onewheel, W::None, 1000, M::Healthy).unwrap().title,
            "Footpad off"
        );
        let alarm = wrist(K::Eskate, W::None, 1000, M::Alarm).unwrap();
        assert_eq!(alarm.title, "Duty low");
        assert!(alarm.critical);
        assert_eq!(
            wrist(K::Eskate, W::LowVoltage, 1000, M::Alarm)
                .unwrap()
                .title,
            "Low voltage"
        );
    }

    #[test]
    fn ride_frame_warning_admission_preserves_protocol_and_demo_boundaries() {
        use crate::MobileVescRideStopReasonDto as Stop;
        let mut s = empty_snapshot();
        s.at_ms = Some(MobileMonotonicMillisDto { milliseconds: 101 });
        s.vesc_warning = Some(MobileVescRideWarningDto::None);
        s.vesc_stop_reason = Some(Stop::SwitchHalf);
        s.operating_state = RideOperatingState::Parked;
        let parked = mobile_ride_frame(
            Some(s.clone()),
            101,
            true,
            MobileVehicleKindDto::Onewheel,
            None,
            false,
        );
        assert!(!parked.warning_active && parked.warning.is_none());
        assert_eq!(
            parked.diagnostic_title_key.as_deref(),
            Some("vesc.stop.switch_half")
        );
        s.vesc_warning = Some(MobileVescRideWarningDto::Sensors);
        let frame = mobile_ride_frame(
            Some(s.clone()),
            101,
            true,
            MobileVehicleKindDto::Onewheel,
            None,
            false,
        );
        let warning = frame
            .warning
            .expect("warning supersedes the retained dismount");
        assert_eq!(warning.title_key, "vesc.warning.sensors");
        assert!(warning.shows_footpad);
        assert!(
            !mobile_ride_frame(
                Some(s.clone()),
                101,
                false,
                MobileVehicleKindDto::Onewheel,
                None,
                false
            )
            .warning_active
        );
        let demo = mobile_ride_frame(
            Some(s),
            101,
            true,
            MobileVehicleKindDto::Onewheel,
            Some(true),
            true,
        );
        assert!(demo.stale && demo.warning_active);
        assert!(demo.warning.is_none() && !demo.demo_warning && demo.refresh_at_ms.is_none());
        let waiting =
            mobile_ride_frame(None, 101, true, MobileVehicleKindDto::Onewheel, None, true);
        assert!(!waiting.live && !waiting.stale && !waiting.warning_active);
    }

    #[test]
    fn fallback_cockpit_replaces_samples_with_its_attempt_or_vehicle() {
        let tracker = MobileRideCockpitTracker::new();
        let token = |generation| crate::MobileConnectionAttemptTokenDto {
            generation,
            platform_identifier: "same-board".to_owned(),
        };
        let has_sample = || tracker.state.lock().unwrap().last_sample.is_some();
        let kind = MobileVehicleKindDto::Onewheel;
        tracker.observe_scoped(token(1), kind, Some(empty_snapshot()), 100);
        tracker.observe_scoped(token(1), kind, None, 200);
        assert!(has_sample());
        tracker.observe_scoped(token(2), kind, None, 300);
        assert!(!has_sample());
        tracker.observe_scoped(token(2), kind, Some(empty_snapshot()), 400);
        tracker.observe_scoped(token(2), MobileVehicleKindDto::Scooter, None, 500);
        assert!(!has_sample());
    }

    #[test]
    fn tracker_projects_headroom_trace_gaps_and_session_peaks() {
        let tracker = MobileRideCockpitTracker::new();

        let mut first = empty_snapshot();
        first.at_ms = Some(MobileMonotonicMillisDto {
            milliseconds: 1_000,
        });
        first.speed = Some(SpeedReading {
            value: Speed { value: 9_000 },
            source: MobileValueSourceDto::Reported,
            quality: MobileValueQualityDto::Known,
            verification: MobileVerificationStatusDto::HardwareVerified,
        });
        first.pwm = Some(DutyCycle { permille: 300 });
        first.battery_level_reported = Some(BatteryLevelReading {
            value: BatteryLevel { value: 85 },
            source: MobileValueSourceDto::Reported,
            quality: MobileValueQualityDto::Known,
            verification: MobileVerificationStatusDto::HardwareVerified,
        });
        first.voltage = Some(VoltageReading {
            value: Voltage { value: 120_000 },
            source: MobileValueSourceDto::Reported,
            quality: MobileValueQualityDto::Known,
            verification: MobileVerificationStatusDto::HardwareVerified,
        });
        first.battery_current = Some(BatteryCurrentReading {
            value: BatteryCurrent::CurrentOut { milliamps: 20_000 },
            source: MobileValueSourceDto::Reported,
            quality: MobileValueQualityDto::Known,
            verification: MobileVerificationStatusDto::HardwareVerified,
        });
        first.controller_temperature = Some(TemperatureReading {
            value: Temperature { value: 42_000 },
            source: MobileValueSourceDto::Reported,
            quality: MobileValueQualityDto::Known,
            verification: MobileVerificationStatusDto::HardwareVerified,
        });
        tracker.observe_snapshot(first, 1_000);

        // 2.5s dropout gap, then heavier load.
        let mut second = empty_snapshot();
        second.at_ms = Some(MobileMonotonicMillisDto {
            milliseconds: 3_500,
        });
        second.speed = Some(SpeedReading {
            value: Speed { value: 14_500 },
            source: MobileValueSourceDto::Reported,
            quality: MobileValueQualityDto::Known,
            verification: MobileVerificationStatusDto::HardwareVerified,
        });
        second.pwm = Some(DutyCycle { permille: 820 });
        second.battery_level_reported = Some(BatteryLevelReading {
            value: BatteryLevel { value: 81 },
            source: MobileValueSourceDto::Reported,
            quality: MobileValueQualityDto::Known,
            verification: MobileVerificationStatusDto::HardwareVerified,
        });
        second.power = Some(PowerReading {
            value: Power { value: 3_100_000 },
            source: MobileValueSourceDto::Reported,
            quality: MobileValueQualityDto::Known,
            verification: MobileVerificationStatusDto::HardwareVerified,
        });
        tracker.observe_snapshot(second, 3_500);

        let projection = tracker.project_headroom_trace(3_600, 3_000, 200);
        assert!(!projection.is_stale);
        assert_eq!(projection.latest_headroom_permille, Some(180));
        assert_eq!(projection.trend, MobileHeadroomTrendDto::NearLimit);
        assert_eq!(projection.points.len(), 2);
        assert!(!projection.points[0].connected_to_previous);
        assert!(!projection.points[1].connected_to_previous);

        let stale = tracker.project_headroom_trace(7_500, 3_000, 200);
        assert!(stale.is_stale);
        assert_eq!(stale.latest_headroom_permille, None);
        assert_eq!(stale.trend, MobileHeadroomTrendDto::Unavailable);

        let peaks = tracker.session_peaks();
        assert_eq!(peaks.max_speed_mm_per_s, Some(14_500));
        assert_eq!(peaks.peak_pwm_permille, Some(820));
        assert_eq!(peaks.min_headroom_permille, Some(180));
        assert_eq!(peaks.battery_used_percent, Some(4));
        assert_eq!(peaks.max_power_milliwatts, Some(3_100_000));
        assert_eq!(peaks.max_temperature_millicelsius, Some(42_000));
    }

    #[test]
    fn observe_values_updates_trace_and_session_peaks() {
        let tracker = MobileRideCockpitTracker::new();
        tracker.observe_values(
            MobileRideCockpitValuesDto {
                speed_mm_per_s: Some(11_000),
                pwm_permille: Some(450),
                pwm_observed_at_ms: Some(2_000),
                battery_percent: Some(90),
                voltage_millivolts: Some(100_000),
                battery_current_milliamps: Some(18_000),
                power_milliwatts: None,
                temperature_millicelsius: Some(38_000),
            },
            2_000,
        );
        let projection = tracker.project_headroom_trace(2_100, 3_000, 200);
        assert_eq!(projection.latest_headroom_permille, Some(550));
        let peaks = tracker.session_peaks();
        assert_eq!(peaks.max_speed_mm_per_s, Some(11_000));
        assert_eq!(peaks.peak_pwm_permille, Some(450));
        assert_eq!(peaks.max_power_milliwatts, Some(1_800_000));
        assert_eq!(peaks.max_temperature_millicelsius, Some(38_000));
    }

    #[test]
    fn session_peaks_ignore_pwm_older_than_the_last_pwm_observation() {
        let tracker = MobileRideCockpitTracker::new();
        let mut first = empty_snapshot();
        first.at_ms = Some(MobileMonotonicMillisDto {
            milliseconds: 1_000,
        });
        first.pwm_observed_at_ms = Some(MobileMonotonicMillisDto {
            milliseconds: 1_000,
        });
        first.pwm = Some(DutyCycle { permille: 800 });
        tracker.observe_snapshot(first, 1_000);
        assert_eq!(tracker.session_peaks().peak_pwm_permille, Some(800));

        // A newer packet retaining an older PWM reading updates only non-PWM peaks.
        let mut stale = empty_snapshot();
        stale.at_ms = Some(MobileMonotonicMillisDto {
            milliseconds: 2_000,
        });
        stale.pwm_observed_at_ms = Some(MobileMonotonicMillisDto { milliseconds: 500 });
        stale.pwm = Some(DutyCycle { permille: 900 });
        stale.speed = Some(SpeedReading {
            value: Speed { value: 20_000 },
            source: MobileValueSourceDto::Reported,
            quality: MobileValueQualityDto::Known,
            verification: MobileVerificationStatusDto::HardwareVerified,
        });
        tracker.observe_snapshot(stale, 2_000);
        let peaks = tracker.session_peaks();
        assert_eq!(peaks.peak_pwm_permille, Some(800));
        assert_eq!(peaks.min_headroom_permille, Some(200));
        assert_eq!(peaks.max_speed_mm_per_s, Some(20_000));

        // Reset clears the watermark so a new session accepts early PWM again.
        tracker.reset();
        let mut replay = empty_snapshot();
        replay.at_ms = Some(MobileMonotonicMillisDto { milliseconds: 500 });
        replay.pwm_observed_at_ms = Some(MobileMonotonicMillisDto { milliseconds: 500 });
        replay.pwm = Some(DutyCycle { permille: 900 });
        tracker.observe_snapshot(replay, 500);
        assert_eq!(tracker.session_peaks().peak_pwm_permille, Some(900));
    }

    #[test]
    fn initial_non_pwm_snapshot_does_not_block_first_pwm_peak() {
        let tracker = MobileRideCockpitTracker::new();
        let mut initial = empty_snapshot();
        initial.at_ms = Some(MobileMonotonicMillisDto {
            milliseconds: 10_000,
        });
        initial.speed = Some(SpeedReading {
            value: Speed { value: 3_000 },
            source: MobileValueSourceDto::Reported,
            quality: MobileValueQualityDto::Known,
            verification: MobileVerificationStatusDto::HardwareVerified,
        });
        tracker.observe_snapshot(initial, 10_000);

        let mut first_pwm = empty_snapshot();
        first_pwm.at_ms = Some(MobileMonotonicMillisDto {
            milliseconds: 10_000,
        });
        first_pwm.pwm_observed_at_ms = Some(MobileMonotonicMillisDto {
            milliseconds: 9_990,
        });
        first_pwm.pwm = Some(DutyCycle { permille: 300 });
        tracker.observe_snapshot(first_pwm, 10_000);

        let peaks = tracker.session_peaks();
        assert_eq!(peaks.peak_pwm_permille, Some(300));
        assert_eq!(peaks.min_headroom_permille, Some(700));
        assert_eq!(
            tracker
                .project_headroom_trace(10_050, 2_000, 200)
                .latest_headroom_permille,
            Some(700)
        );
    }

    #[test]
    fn defaults_and_normalization_round_trip_through_ffi_dtos() {
        let euc_defaults =
            mobile_default_ride_display_preferences(MobileVehicleKindDto::ElectricUnicycle);
        assert_eq!(euc_defaults.face_style, MobileRideFaceStyleDto::Horizon);
        assert_eq!(euc_defaults.palette, MobileRidePaletteDto::TrailPine);
        assert!(euc_defaults.show_estimated_range);
        assert!(!euc_defaults.use_metric_units);
        assert!(
            euc_defaults
                .tiles
                .contains(&MobileRideTelemetryTileKindDto::Pitch)
        );
        assert!(
            euc_defaults
                .tiles
                .contains(&MobileRideTelemetryTileKindDto::Roll)
        );

        let normalized =
            mobile_normalize_ride_display_preferences(MobileRideDisplayPreferencesDto {
                face_style: MobileRideFaceStyleDto::Horizon,
                palette: MobileRidePaletteDto::GraphiteSignal,
                tiles: vec![
                    MobileRideTelemetryTileKindDto::Power,
                    MobileRideTelemetryTileKindDto::Power,
                ],
                show_session_strip: false,
                show_estimated_range: true,
                use_metric_units: true,
                alarm_headroom_permille: 999,
            });
        assert_eq!(normalized.face_style, MobileRideFaceStyleDto::Horizon);
        assert_eq!(
            normalized.tiles,
            vec![MobileRideTelemetryTileKindDto::Power]
        );
        assert_eq!(normalized.alarm_headroom_permille, 500);
        assert!(normalized.show_estimated_range);
        assert!(normalized.use_metric_units);
        let hidden = mobile_normalize_ride_display_preferences(MobileRideDisplayPreferencesDto {
            show_estimated_range: false,
            ..euc_defaults
        });
        assert!(!hidden.show_estimated_range);
        assert!(hidden.show_session_strip);
    }

    #[test]
    fn vehicle_defaults_are_deduplicated_known_tiles_that_normalize_unchanged() {
        let all = mobile_all_ride_telemetry_tiles();
        for kind in [
            MobileVehicleKindDto::Unknown,
            MobileVehicleKindDto::ElectricUnicycle,
            MobileVehicleKindDto::Onewheel,
            MobileVehicleKindDto::Scooter,
            MobileVehicleKindDto::Eskate,
            MobileVehicleKindDto::Ebike,
            MobileVehicleKindDto::Emoto,
        ] {
            let defaults = mobile_default_ride_display_preferences(kind);
            assert_eq!(defaults.face_style, MobileRideFaceStyleDto::Horizon);
            assert_eq!(defaults.palette, MobileRidePaletteDto::TrailPine);
            assert!(defaults.show_session_strip);
            assert!(defaults.show_estimated_range);
            assert!(!defaults.use_metric_units);
            assert_eq!(defaults.alarm_headroom_permille, 200);
            assert_ne!(defaults.tiles, [] as [MobileRideTelemetryTileKindDto; 0]);
            let mut seen = Vec::new();
            for tile in &defaults.tiles {
                assert!(
                    all.contains(tile),
                    "{kind:?} default contains an unknown tile"
                );
                assert!(!seen.contains(tile), "{kind:?} default repeats a tile");
                seen.push(*tile);
            }
            assert_eq!(
                mobile_normalize_ride_display_preferences(defaults.clone()),
                defaults
            );
        }
    }

    #[test]
    fn display_preference_round_trip_preserves_fields_and_clamps_alarm_gate() {
        let ordered = vec![
            MobileRideTelemetryTileKindDto::GpsSpeed,
            MobileRideTelemetryTileKindDto::Power,
            MobileRideTelemetryTileKindDto::PackVoltage,
        ];
        for (raw, expected) in [
            (0_u16, 50_u16),
            (49, 50),
            (50, 50),
            (200, 200),
            (500, 500),
            (501, 500),
            (u16::MAX, 500),
        ] {
            let normalized =
                mobile_normalize_ride_display_preferences(MobileRideDisplayPreferencesDto {
                    face_style: MobileRideFaceStyleDto::Horizon,
                    palette: MobileRidePaletteDto::SystemAdaptive,
                    tiles: ordered.clone(),
                    show_session_strip: false,
                    show_estimated_range: false,
                    use_metric_units: true,
                    alarm_headroom_permille: raw,
                });
            assert_eq!(normalized.alarm_headroom_permille, expected);
            assert_eq!(normalized.face_style, MobileRideFaceStyleDto::Horizon);
            assert_eq!(normalized.palette, MobileRidePaletteDto::SystemAdaptive);
            assert_eq!(normalized.tiles, ordered);
            assert!(!normalized.show_session_strip);
            assert!(!normalized.show_estimated_range);
            assert!(normalized.use_metric_units);
        }

        // The full 13-tile catalog exceeds MAX_RIDE_TELEMETRY_TILES (12); order is preserved.
        let all = mobile_all_ride_telemetry_tiles();
        let capped = mobile_normalize_ride_display_preferences(MobileRideDisplayPreferencesDto {
            tiles: all.clone(),
            ..mobile_default_ride_display_preferences(MobileVehicleKindDto::ElectricUnicycle)
        });
        assert_eq!(capped.tiles, all[..12].to_vec());
    }

    #[test]
    fn cockpit_values_reject_out_of_order_samples_and_reset_all_state() {
        let tracker = MobileRideCockpitTracker::new();
        tracker.observe_values(
            MobileRideCockpitValuesDto {
                speed_mm_per_s: Some(10_000),
                pwm_permille: Some(300),
                pwm_observed_at_ms: Some(1_000),
                battery_percent: Some(88),
                voltage_millivolts: Some(100_000),
                battery_current_milliamps: Some(20_000),
                power_milliwatts: None,
                temperature_millicelsius: Some(40_000),
            },
            1_000,
        );
        let peaks = tracker.session_peaks();
        assert_eq!(peaks.max_speed_mm_per_s, Some(10_000));
        assert_eq!(peaks.peak_pwm_permille, Some(300));
        assert_eq!(peaks.min_headroom_permille, Some(700));
        assert_eq!(peaks.battery_used_percent, Some(0));
        assert_eq!(peaks.max_power_milliwatts, Some(2_000_000));

        let low_alarm = tracker.project_headroom_trace(1_100, 3_000, 0);
        assert_eq!(low_alarm.alarm_threshold_permille, 50);
        assert_eq!(low_alarm.latest_headroom_permille, Some(700));

        // Older callback with larger values must not move peaks or the trace.
        tracker.observe_values(
            MobileRideCockpitValuesDto {
                speed_mm_per_s: Some(99_000),
                pwm_permille: Some(900),
                pwm_observed_at_ms: Some(500),
                battery_percent: Some(10),
                voltage_millivolts: Some(50_000),
                battery_current_milliamps: Some(50_000),
                power_milliwatts: Some(9_999_999),
                temperature_millicelsius: Some(90_000),
            },
            500,
        );
        assert_eq!(tracker.session_peaks(), peaks);
        let high_alarm = tracker.project_headroom_trace(1_100, 3_000, 1_000);
        assert_eq!(high_alarm.alarm_threshold_permille, 500);
        assert_eq!(high_alarm.latest_headroom_permille, Some(700));
        assert_eq!(high_alarm.points.len(), 1);

        tracker.reset();
        assert_eq!(
            tracker.session_peaks(),
            MobileRideSessionPeaksDto::default()
        );
        let reset = tracker.project_headroom_trace(1_100, 3_000, 200);
        assert_eq!(reset.points, [] as [MobileHeadroomTracePointDto; 0]);
        assert_eq!(reset.latest_headroom_permille, None);
        assert_eq!(reset.trend, MobileHeadroomTrendDto::Unavailable);
        assert_eq!(reset.alarm_threshold_permille, 200);
    }

    #[test]
    fn cockpit_values_keep_peak_magnitudes_for_regen_zero_and_clamped_inputs() {
        let tracker = MobileRideCockpitTracker::new();
        tracker.observe_values(
            MobileRideCockpitValuesDto {
                speed_mm_per_s: Some(-12_000),
                pwm_permille: Some(-900),
                pwm_observed_at_ms: Some(1_000),
                battery_percent: Some(250),
                voltage_millivolts: Some(100_000),
                battery_current_milliamps: Some(-18_000),
                power_milliwatts: None,
                temperature_millicelsius: Some(35_000),
            },
            1_000,
        );
        let peaks = tracker.session_peaks();
        assert_eq!(peaks.max_speed_mm_per_s, Some(12_000));
        assert_eq!(peaks.peak_pwm_permille, Some(900));
        assert_eq!(peaks.min_headroom_permille, Some(100));
        assert_eq!(peaks.start_battery_percent, Some(100));
        assert_eq!(peaks.latest_battery_percent, Some(100));
        assert_eq!(peaks.battery_used_percent, Some(0));
        assert_eq!(peaks.max_power_milliwatts, Some(1_800_000));
        assert_eq!(peaks.max_temperature_millicelsius, Some(35_000));

        tracker.observe_values(
            MobileRideCockpitValuesDto {
                pwm_permille: Some(0),
                pwm_observed_at_ms: Some(2_000),
                voltage_millivolts: Some(100_000),
                battery_current_milliamps: Some(0),
                ..MobileRideCockpitValuesDto::default()
            },
            2_000,
        );
        let after_zero = tracker.session_peaks();
        assert_eq!(after_zero.peak_pwm_permille, Some(900));
        assert_eq!(after_zero.min_headroom_permille, Some(100));
        assert_eq!(after_zero.max_power_milliwatts, Some(1_800_000));
        let live = tracker.project_headroom_trace(2_100, 3_000, 200);
        assert_eq!(live.latest_headroom_permille, Some(1_000));
    }

    #[test]
    fn ride_display_preferences_validate_target_and_round_trip_through_database_handle() {
        let _guard = crate::tests::RIDE_DATABASE_TEST_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let path = std::env::temp_dir().join(format!(
            "cutout-ride-display-{}.sqlite3",
            uuid::Uuid::new_v4()
        ));
        let db = crate::open_ride_database(path.to_string_lossy().into_owned()).unwrap();

        assert_eq!(
            db.ride_display_preferences("   ".to_owned(), MobileVehicleKindDto::ElectricUnicycle),
            Err(MobileRideDatabaseError::StorageFailure)
        );
        assert_eq!(
            db.save_ride_display_preferences(
                String::new(),
                mobile_default_ride_display_preferences(MobileVehicleKindDto::ElectricUnicycle)
            ),
            Err(MobileRideDatabaseError::StorageFailure)
        );

        let default_prefs = MobileRideDisplayPreferencesDto {
            palette: MobileRidePaletteDto::GraphiteSignal,
            alarm_headroom_permille: 10,
            ..mobile_default_ride_display_preferences(MobileVehicleKindDto::ElectricUnicycle)
        };
        let saved_default = db
            .save_ride_display_preferences("  default  ".to_owned(), default_prefs)
            .unwrap();
        assert_eq!(saved_default.alarm_headroom_permille, 50);

        let loaded_for_new = db
            .ride_display_preferences(
                "  wheel-ffi  ".to_owned(),
                MobileVehicleKindDto::ElectricUnicycle,
            )
            .unwrap();
        assert_eq!(loaded_for_new, saved_default);

        db.shutdown().unwrap();
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn ride_display_preferences_are_scoped_per_vehicle_with_capability_defaults() {
        let _guard = crate::tests::RIDE_DATABASE_TEST_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let path = std::env::temp_dir().join(format!(
            "cutout-ride-display-scope-{}.sqlite3",
            uuid::Uuid::new_v4()
        ));
        let db = crate::open_ride_database(path.to_string_lossy().into_owned()).unwrap();

        // No saved row for a new vehicle: use that vehicle class's defaults.
        assert_eq!(
            db.ride_display_preferences("wheel-a".to_owned(), MobileVehicleKindDto::Onewheel)
                .unwrap(),
            mobile_default_ride_display_preferences(MobileVehicleKindDto::Onewheel)
        );

        let metric = MobileRideDisplayPreferencesDto {
            palette: MobileRidePaletteDto::SystemAdaptive,
            show_session_strip: false,
            use_metric_units: true,
            alarm_headroom_permille: 350,
            ..mobile_default_ride_display_preferences(MobileVehicleKindDto::ElectricUnicycle)
        };
        let saved_a = db
            .save_ride_display_preferences("wheel-a".to_owned(), metric)
            .unwrap();
        let saved_b = db
            .save_ride_display_preferences(
                "wheel-b".to_owned(),
                mobile_default_ride_display_preferences(MobileVehicleKindDto::Scooter),
            )
            .unwrap();

        // A vehicle's row is independent of the kind supplied for fallback defaults.
        assert_eq!(
            db.ride_display_preferences("wheel-a".to_owned(), MobileVehicleKindDto::Scooter)
                .unwrap(),
            saved_a
        );
        assert_eq!(
            db.ride_display_preferences(
                "wheel-b".to_owned(),
                MobileVehicleKindDto::ElectricUnicycle
            )
            .unwrap(),
            saved_b
        );
        assert_eq!(
            db.ride_display_preferences("wheel-c".to_owned(), MobileVehicleKindDto::Eskate)
                .unwrap(),
            mobile_default_ride_display_preferences(MobileVehicleKindDto::Eskate)
        );

        db.shutdown().unwrap();
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn mobile_ride_telemetry_staleness_matches_session_snapshot_and_boundary() {
        let stale_after_ms = mobile_ride_telemetry_stale_after_ms();
        assert_eq!(
            stale_after_ms,
            cutout_ride_maps::TELEMETRY_FRESHNESS_MILLISECONDS
        );
        assert_eq!(
            stale_after_ms,
            crate::CutoutSessionStateHandle::new()
                .ride_session_snapshot()
                .stale_after_ms
        );

        let observed_at_ms = 10_000_u64;
        assert!(!mobile_ride_telemetry_is_stale(
            observed_at_ms,
            observed_at_ms - 1
        ));
        assert!(!mobile_ride_telemetry_is_stale(
            observed_at_ms,
            observed_at_ms + stale_after_ms - 1
        ));
        assert!(!mobile_ride_telemetry_is_stale(
            observed_at_ms,
            observed_at_ms + stale_after_ms
        ));
        assert!(mobile_ride_telemetry_is_stale(
            observed_at_ms,
            observed_at_ms + stale_after_ms + 1
        ));
    }
}
