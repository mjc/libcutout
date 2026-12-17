//! Rust-owned ride cockpit preferences, rolling headroom trace, and live session peaks.

use std::collections::VecDeque;

use crate::{
    MonotonicTimestamp, Power, Speed, TelemetrySnapshot, Temperature, VehicleKind,
    rider_dashboard::{RiderMetricValue, pwm_headroom_permille},
};

/// Rolling time window retained by the live headroom trace in milliseconds.
pub const HEADROOM_TRACE_WINDOW_MS: u64 = 10_000;

/// Silent interval between samples that breaks the headroom trace into an explicit gap.
pub const HEADROOM_TRACE_GAP_THRESHOLD_MS: u64 = 1_500;

/// Minimum interval between stored points in the rolling headroom trace.
pub const HEADROOM_TRACE_COALESCE_MS: u64 = 100;

/// Maximum retained samples inside one rolling headroom buffer.
pub const MAX_HEADROOM_TRACE_SAMPLES: usize = 128;

/// Maximum valid remaining headroom in permille (`100%` remaining).
pub const MAX_HEADROOM_PERMILLE: u16 = 1_000;

/// Minimum configurable remaining-headroom alarm marker in permille (5%).
pub const MIN_ALARM_HEADROOM_PERMILLE: u16 = 50;

/// Maximum configurable remaining-headroom alarm marker in permille (50%).
pub const MAX_ALARM_HEADROOM_PERMILLE: u16 = 500;

/// Default remaining-headroom alarm marker in permille (20%, i.e. 80% PWM).
pub const DEFAULT_ALARM_HEADROOM_PERMILLE: u16 = 200;

/// Maximum UTF-8 character length permitted for a persisted Ride display target identity.
pub const MAX_RIDE_DISPLAY_DEVICE_IDENTITY_CHARS: usize = 512;

/// Canonical storage key representing the pre-connection shared `"default"` Ride profile.
pub const DEFAULT_RIDE_DISPLAY_TARGET_KEY: &str = "default";

/// Bounded remaining-headroom quantity in permille (`0..=1_000`).
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct HeadroomPermille(u16);

impl HeadroomPermille {
    /// Minimum valid remaining headroom permille (`0`, i.e. 0%).
    pub const MIN: Self = Self(0);

    /// Maximum valid remaining headroom permille (`1_000`, i.e. 100%).
    pub const MAX: Self = Self(MAX_HEADROOM_PERMILLE);

    /// Minimum configurable visual-alarm threshold (`50`, i.e. 5%).
    pub const MIN_ALARM: Self = Self(MIN_ALARM_HEADROOM_PERMILLE);

    /// Maximum configurable visual-alarm threshold (`500`, i.e. 50%).
    pub const MAX_ALARM: Self = Self(MAX_ALARM_HEADROOM_PERMILLE);

    /// Default visual-alarm threshold (`200`, i.e. 20% headroom / 80% PWM).
    pub const DEFAULT_ALARM: Self = Self(DEFAULT_ALARM_HEADROOM_PERMILLE);

    /// Constructs a [`HeadroomPermille`] when `raw` lies within `0..=1_000`.
    #[must_use]
    pub const fn new(raw: u16) -> Option<Self> {
        if raw <= MAX_HEADROOM_PERMILLE {
            Some(Self(raw))
        } else {
            None
        }
    }

    /// Clamps `raw` into the valid headroom domain `0..=1_000`.
    #[must_use]
    pub const fn clamped(raw: u16) -> Self {
        if raw > MAX_HEADROOM_PERMILLE {
            Self::MAX
        } else {
            Self(raw)
        }
    }

    /// Constructs a [`HeadroomPermille`] when `raw` lies within the alarm range `50..=500`.
    #[must_use]
    pub const fn checked_alarm(raw: u16) -> Option<Self> {
        if raw >= MIN_ALARM_HEADROOM_PERMILLE && raw <= MAX_ALARM_HEADROOM_PERMILLE {
            Some(Self(raw))
        } else {
            None
        }
    }

    /// Clamps `raw` into the configurable visual-alarm range `50..=500`.
    #[must_use]
    pub const fn alarm_clamped(raw: u16) -> Self {
        if raw < MIN_ALARM_HEADROOM_PERMILLE {
            Self::MIN_ALARM
        } else if raw > MAX_ALARM_HEADROOM_PERMILLE {
            Self::MAX_ALARM
        } else {
            Self(raw)
        }
    }

    /// Clamps this value into the configurable visual-alarm range `50..=500`.
    #[must_use]
    pub const fn clamp_alarm(self) -> Self {
        Self::alarm_clamped(self.0)
    }

    /// Returns the underlying permille value (`0..=1_000`).
    #[must_use]
    pub const fn get(self) -> u16 {
        self.0
    }

    /// Returns the underlying permille value (`0..=1_000`).
    #[must_use]
    pub const fn as_permille(self) -> u16 {
        self.0
    }
}

impl From<HeadroomPermille> for u16 {
    fn from(value: HeadroomPermille) -> Self {
        value.0
    }
}

/// Typed target identifying either the shared `"default"` profile or one physical vehicle.
#[derive(Clone, Debug, Default, Eq, Hash, PartialEq)]
pub enum RideDisplayTarget {
    /// Shared fallback profile edited before connecting to a specific vehicle.
    #[default]
    Default,
    /// Stable trimmed device identity (`1..=512` chars, excluding `"default"`).
    Device(String),
}

impl RideDisplayTarget {
    /// Parses a raw target string into a validated [`RideDisplayTarget`].
    ///
    /// Surrounding whitespace is trimmed. `"default"` maps to [`RideDisplayTarget::Default`],
    /// blank strings or values exceeding `512` characters return `None`, and any other bounded
    /// non-empty identity maps to [`RideDisplayTarget::Device`].
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.chars().count() > MAX_RIDE_DISPLAY_DEVICE_IDENTITY_CHARS {
            return None;
        }
        if trimmed == DEFAULT_RIDE_DISPLAY_TARGET_KEY {
            Some(Self::Default)
        } else {
            Some(Self::Device(trimmed.to_owned()))
        }
    }

    /// Returns the canonical storage key (`"default"` for [`RideDisplayTarget::Default`], or the
    /// device identity string for [`RideDisplayTarget::Device`]).
    #[must_use]
    pub fn as_storage_key(&self) -> &str {
        match self {
            Self::Default => DEFAULT_RIDE_DISPLAY_TARGET_KEY,
            Self::Device(id) => id.as_str(),
        }
    }

    /// Returns `true` when this target refers to the shared `"default"` profile.
    #[must_use]
    pub const fn is_default(&self) -> bool {
        match self {
            Self::Default => true,
            Self::Device(_) => false,
        }
    }
}

/// Maximum number of telemetry tiles retained in one ride display configuration.
pub const MAX_RIDE_TELEMETRY_TILES: usize = 12;

/// Configurable primary Ride instrument presentation.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum RideFaceStyle {
    /// Scenic sunset landscape over headroom and battery pair.
    #[default]
    Horizon,
}

impl RideFaceStyle {
    /// Stable storage key for SQLite persistence.
    #[must_use]
    pub const fn storage_key(self) -> &'static str {
        match self {
            Self::Horizon => "horizon",
        }
    }

    /// Parses a storage key back into a face style.
    #[must_use]
    pub fn from_storage_key(key: &str) -> Option<Self> {
        match key {
            "horizon" => Some(Self::Horizon),
            _ => None,
        }
    }
}

/// Configurable visual palette for the Ride cockpit (each supports Dark and Daylight).
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum RidePalette {
    /// Pine-black and warm bone in Dark; off-white and deep forest in Daylight.
    #[default]
    TrailPine,
    /// Matte graphite and signal yellow in Dark; warm chalk and near-black in Daylight.
    GraphiteSignal,
    /// Adaptive OS high-contrast palette.
    SystemAdaptive,
}

impl RidePalette {
    /// Stable storage key for SQLite persistence.
    #[must_use]
    pub const fn storage_key(self) -> &'static str {
        match self {
            Self::TrailPine => "trail_pine",
            Self::GraphiteSignal => "graphite_signal",
            Self::SystemAdaptive => "system_adaptive",
        }
    }

    /// Parses a storage key back into a palette.
    #[must_use]
    pub fn from_storage_key(key: &str) -> Option<Self> {
        match key {
            "trail_pine" => Some(Self::TrailPine),
            "graphite_signal" => Some(Self::GraphiteSignal),
            "system_adaptive" => Some(Self::SystemAdaptive),
            _ => None,
        }
    }
}

/// Configurable secondary telemetry tile displayed on the Ride instrument deck.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum RideTelemetryTileKind {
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

impl RideTelemetryTileKind {
    /// Canonical ordered catalog of all configurable Ride telemetry tiles.
    pub const ALL: [Self; 13] = [
        Self::PackVoltage,
        Self::BatteryCurrent,
        Self::MotorCurrent,
        Self::Power,
        Self::Temperature,
        Self::ControllerTemperature,
        Self::MotorTemperature,
        Self::Pitch,
        Self::Roll,
        Self::Odometer,
        Self::TripDistance,
        Self::GpsSpeed,
        Self::CellSpread,
    ];

    /// Stable storage token for comma-separated persistence.
    #[must_use]
    pub const fn storage_key(self) -> &'static str {
        match self {
            Self::PackVoltage => "pack_voltage",
            Self::BatteryCurrent => "battery_current",
            Self::MotorCurrent => "motor_current",
            Self::Power => "power",
            Self::Temperature => "temperature",
            Self::ControllerTemperature => "controller_temperature",
            Self::MotorTemperature => "motor_temperature",
            Self::Pitch => "pitch",
            Self::Roll => "roll",
            Self::Odometer => "odometer",
            Self::TripDistance => "trip_distance",
            Self::GpsSpeed => "gps_speed",
            Self::CellSpread => "cell_spread",
        }
    }

    /// Parses a storage token back into a tile kind.
    #[must_use]
    pub fn from_storage_key(key: &str) -> Option<Self> {
        match key {
            "pack_voltage" => Some(Self::PackVoltage),
            "battery_current" => Some(Self::BatteryCurrent),
            "motor_current" => Some(Self::MotorCurrent),
            "power" => Some(Self::Power),
            "temperature" => Some(Self::Temperature),
            "controller_temperature" => Some(Self::ControllerTemperature),
            "motor_temperature" => Some(Self::MotorTemperature),
            "pitch" => Some(Self::Pitch),
            "roll" => Some(Self::Roll),
            "odometer" => Some(Self::Odometer),
            "trip_distance" => Some(Self::TripDistance),
            "gps_speed" => Some(Self::GpsSpeed),
            "cell_spread" => Some(Self::CellSpread),
            _ => None,
        }
    }
}

/// Validated per-vehicle or default Ride cockpit display configuration.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RideDisplayPreferences {
    /// Selected primary headroom instrument face.
    pub face_style: RideFaceStyle,
    /// Selected Dark/Daylight visual palette.
    pub palette: RidePalette,
    /// Ordered, deduplicated secondary telemetry tiles.
    pub tiles: Vec<RideTelemetryTileKind>,
    /// Whether the live session peaks strip (ride distance, max speed, peak PWM, used %) is shown.
    pub show_session_strip: bool,
    /// Prefer estimated range over temperature in the final Ride summary slot.
    pub show_estimated_range: bool,
    /// Use kilometres and kilometres per hour for this vehicle's Ride readings.
    pub use_metric_units: bool,
    /// Remaining headroom permille threshold for the visual alarm gate (`50..=500`).
    pub alarm_headroom_permille: u16,
}

impl Default for RideDisplayPreferences {
    fn default() -> Self {
        Self::default_for_vehicle(VehicleKind::ElectricUnicycle)
    }
}

impl RideDisplayPreferences {
    /// Returns capability-appropriate defaults for one physical vehicle class.
    #[must_use]
    pub fn default_for_vehicle(vehicle_kind: VehicleKind) -> Self {
        let tiles = match vehicle_kind {
            VehicleKind::ElectricUnicycle => vec![
                RideTelemetryTileKind::PackVoltage,
                RideTelemetryTileKind::BatteryCurrent,
                RideTelemetryTileKind::Power,
                RideTelemetryTileKind::Temperature,
                RideTelemetryTileKind::Pitch,
                RideTelemetryTileKind::Roll,
                RideTelemetryTileKind::Odometer,
                RideTelemetryTileKind::TripDistance,
                RideTelemetryTileKind::GpsSpeed,
            ],
            VehicleKind::Onewheel => vec![
                RideTelemetryTileKind::PackVoltage,
                RideTelemetryTileKind::MotorCurrent,
                RideTelemetryTileKind::Power,
                RideTelemetryTileKind::ControllerTemperature,
                RideTelemetryTileKind::MotorTemperature,
                RideTelemetryTileKind::Pitch,
                RideTelemetryTileKind::Odometer,
                RideTelemetryTileKind::TripDistance,
                RideTelemetryTileKind::GpsSpeed,
            ],
            VehicleKind::Eskate => vec![
                RideTelemetryTileKind::PackVoltage,
                RideTelemetryTileKind::BatteryCurrent,
                RideTelemetryTileKind::MotorCurrent,
                RideTelemetryTileKind::ControllerTemperature,
                RideTelemetryTileKind::MotorTemperature,
                RideTelemetryTileKind::TripDistance,
                RideTelemetryTileKind::Odometer,
            ],
            VehicleKind::Scooter
            | VehicleKind::Ebike
            | VehicleKind::Emoto
            | VehicleKind::Unknown => {
                vec![
                    RideTelemetryTileKind::PackVoltage,
                    RideTelemetryTileKind::BatteryCurrent,
                    RideTelemetryTileKind::Power,
                    RideTelemetryTileKind::Temperature,
                    RideTelemetryTileKind::TripDistance,
                    RideTelemetryTileKind::Odometer,
                    RideTelemetryTileKind::GpsSpeed,
                ]
            }
        };

        Self {
            face_style: RideFaceStyle::Horizon,
            palette: RidePalette::TrailPine,
            tiles,
            show_session_strip: true,
            show_estimated_range: true,
            use_metric_units: false,
            alarm_headroom_permille: DEFAULT_ALARM_HEADROOM_PERMILLE,
        }
    }

    /// Returns the alarm headroom threshold clamped to the configurable `50..=500` domain.
    #[must_use]
    pub const fn alarm_headroom(&self) -> HeadroomPermille {
        HeadroomPermille::alarm_clamped(self.alarm_headroom_permille)
    }

    /// Returns a copy of these preferences with the alarm headroom threshold clamped and updated.
    #[must_use]
    pub const fn with_alarm_headroom(mut self, threshold: HeadroomPermille) -> Self {
        self.alarm_headroom_permille = threshold.clamp_alarm().as_permille();
        self
    }

    /// Deduplicates tiles, enforces the tile cap, and clamps the alarm headroom gate.
    #[must_use]
    pub fn normalized(self) -> Self {
        let mut tiles = Vec::with_capacity(self.tiles.len().min(MAX_RIDE_TELEMETRY_TILES));
        for tile in self.tiles {
            if tiles.len() >= MAX_RIDE_TELEMETRY_TILES {
                break;
            }
            if !tiles.contains(&tile) {
                tiles.push(tile);
            }
        }
        Self {
            face_style: self.face_style,
            palette: self.palette,
            tiles,
            show_session_strip: self.show_session_strip,
            show_estimated_range: self.show_estimated_range,
            use_metric_units: self.use_metric_units,
            alarm_headroom_permille: HeadroomPermille::alarm_clamped(self.alarm_headroom_permille)
                .as_permille(),
        }
    }

    /// Encodes the ordered tile list into a compact comma-separated string.
    #[must_use]
    pub fn encode_tiles_csv(&self) -> String {
        self.tiles
            .iter()
            .map(|tile| tile.storage_key())
            .collect::<Vec<_>>()
            .join(",")
    }

    /// Decodes a comma-separated tile list, rejecting unknown tokens, duplicate entries, or
    /// lists exceeding [`MAX_RIDE_TELEMETRY_TILES`].
    #[must_use]
    pub fn decode_tiles_csv(csv: &str) -> Option<Vec<RideTelemetryTileKind>> {
        if csv.is_empty() {
            return Some(Vec::new());
        }
        let mut tiles = Vec::new();
        for token in csv.split(',') {
            let tile = RideTelemetryTileKind::from_storage_key(token)?;
            if tiles.len() >= MAX_RIDE_TELEMETRY_TILES || tiles.contains(&tile) {
                return None;
            }
            tiles.push(tile);
        }
        Some(tiles)
    }
}

/// Direction of remaining headroom over the recent rolling trace.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum HeadroomTrend {
    /// No fresh headroom trace is available.
    #[default]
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

/// One projected point inside the rolling headroom trace window.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HeadroomTracePoint {
    /// Milliseconds from the start of the window (`0..=HEADROOM_TRACE_WINDOW_MS`).
    pub offset_ms: u32,
    /// Remaining headroom in permille (`0..=1_000`).
    pub headroom_permille: u16,
    /// False when preceded by a dropout gap longer than [`HEADROOM_TRACE_GAP_THRESHOLD_MS`].
    pub connected_to_previous: bool,
}

/// Projected 10-second rolling headroom trace ready for native rendering.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct HeadroomTraceProjection {
    /// Total time window covered by `offset_ms`.
    pub window_ms: u32,
    /// Ordered trace points within `[now - window_ms, now]`.
    pub points: Vec<HeadroomTracePoint>,
    /// Latest fresh headroom permille when available and not stale.
    pub latest_headroom_permille: Option<u16>,
    /// Duration in milliseconds since the last sample when it exceeds the gap threshold.
    pub trailing_gap_ms: Option<u32>,
    /// True when the latest sample is older than the caller's freshness threshold.
    pub is_stale: bool,
    /// Summary trend derived from recent samples and the alarm gate.
    pub trend: HeadroomTrend,
    /// Configured remaining-headroom alarm threshold in permille.
    pub alarm_threshold_permille: u16,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct StoredHeadroomSample {
    bucket_start_ms: u64,
    at_ms: u64,
    headroom_permille: u16,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum LiveHeadroomState {
    #[default]
    Empty,
    Live {
        at_ms: u64,
        headroom_permille: u16,
    },
    Invalidated {
        last_sample_at_ms: u64,
        invalidated_at_ms: u64,
    },
}

impl LiveHeadroomState {
    const fn latest_sample_at_ms(self) -> Option<u64> {
        match self {
            Self::Empty => None,
            Self::Live { at_ms, .. } => Some(at_ms),
            Self::Invalidated {
                last_sample_at_ms, ..
            } => Some(last_sample_at_ms),
        }
    }

    const fn live_headroom_permille(self) -> Option<u16> {
        match self {
            Self::Live {
                headroom_permille, ..
            } => Some(headroom_permille),
            Self::Empty | Self::Invalidated { .. } => None,
        }
    }
}

/// Bounded rolling buffer for live remaining-headroom samples.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct HeadroomTraceBuffer {
    samples: VecDeque<StoredHeadroomSample>,
    live_state: LiveHeadroomState,
}

impl HeadroomTraceBuffer {
    /// Creates an empty headroom trace buffer.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            samples: VecDeque::new(),
            live_state: LiveHeadroomState::Empty,
        }
    }

    /// Clears all retained samples (e.g. on disconnect or new session).
    pub fn clear(&mut self) {
        self.samples.clear();
        self.live_state = LiveHeadroomState::Empty;
    }

    /// Records one monotonic remaining-headroom sample in permille (`0..=1_000`).
    ///
    /// Out-of-order timestamps older than the latest retained sample or at/before an explicit
    /// invalidation watermark are ignored so stale callbacks cannot corrupt the trace or resurrect
    /// cleared live headroom. Samples within [`HEADROOM_TRACE_COALESCE_MS`] of the active bucket's
    /// start preserve the lowest plotted headroom inside that fixed slice while keeping the live
    /// latest observation separate so recovery surfaces immediately.
    pub fn record(&mut self, at: MonotonicTimestamp, headroom_permille: u16) {
        let at_ms = at.as_milliseconds();
        let clamped = HeadroomPermille::clamped(headroom_permille).as_permille();
        let is_rejected = match self.live_state {
            LiveHeadroomState::Empty => false,
            LiveHeadroomState::Live { at_ms: prev, .. } => at_ms < prev,
            LiveHeadroomState::Invalidated {
                last_sample_at_ms,
                invalidated_at_ms,
            } => at_ms < last_sample_at_ms || at_ms <= invalidated_at_ms,
        };
        if is_rejected {
            return;
        }
        self.live_state = LiveHeadroomState::Live {
            at_ms,
            headroom_permille: clamped,
        };

        if let Some(last) = self.samples.back_mut()
            && at_ms.saturating_sub(last.bucket_start_ms) < HEADROOM_TRACE_COALESCE_MS
        {
            // Keep the lowest headroom observed within this fixed coalescing slice so brief
            // spikes toward cutout remain visible on the trace without sliding the slice forward.
            last.at_ms = at_ms;
            last.headroom_permille = last.headroom_permille.min(clamped);
            return;
        }
        self.samples.push_back(StoredHeadroomSample {
            bucket_start_ms: at_ms,
            at_ms,
            headroom_permille: clamped,
        });
        self.trim_for(at_ms);
    }

    /// Extracts remaining headroom from a telemetry snapshot and records it when available.
    ///
    /// Uses `pwm_observed_at_ms` when present so unrelated packets that retain an older PWM reading
    /// cannot refresh headroom freshness, and clears the live headroom value when PWM is explicitly
    /// absent/invalidated while preserving historical trace points. Initial non-PWM packets before
    /// any PWM reading arrives leave the buffer empty without arming an invalidation watermark.
    pub fn observe_snapshot(
        &mut self,
        snapshot: &TelemetrySnapshot,
        fallback_at: MonotonicTimestamp,
    ) {
        let at = snapshot
            .pwm_observed_at_ms
            .or(snapshot.at_ms)
            .unwrap_or(fallback_at);
        let RiderMetricValue::Available(headroom) = pwm_headroom_permille(snapshot.pwm) else {
            let at_ms = at.as_milliseconds();
            match self.live_state {
                LiveHeadroomState::Live {
                    at_ms: last_sample_at_ms,
                    ..
                } if at_ms >= last_sample_at_ms => {
                    self.live_state = LiveHeadroomState::Invalidated {
                        last_sample_at_ms,
                        invalidated_at_ms: at_ms,
                    };
                }
                LiveHeadroomState::Invalidated {
                    last_sample_at_ms,
                    invalidated_at_ms,
                } if at_ms >= last_sample_at_ms => {
                    self.live_state = LiveHeadroomState::Invalidated {
                        last_sample_at_ms,
                        invalidated_at_ms: invalidated_at_ms.max(at_ms),
                    };
                }
                LiveHeadroomState::Empty
                | LiveHeadroomState::Live { .. }
                | LiveHeadroomState::Invalidated { .. } => {}
            }
            return;
        };
        self.record(at, headroom);
    }

    /// Projects the rolling window ending at `now`, surfacing explicit dropout gaps and staleness.
    #[must_use]
    pub fn project(
        &self,
        now: MonotonicTimestamp,
        stale_after_ms: u64,
        alarm_threshold_permille: u16,
    ) -> HeadroomTraceProjection {
        let now_ms = now.as_milliseconds();
        let window_start = now_ms.saturating_sub(HEADROOM_TRACE_WINDOW_MS);
        let alarm_threshold =
            HeadroomPermille::alarm_clamped(alarm_threshold_permille).as_permille();
        let window_ms = u32::try_from(HEADROOM_TRACE_WINDOW_MS).unwrap_or(u32::MAX);

        let mut points = Vec::new();
        let mut previous_at_ms: Option<u64> = None;
        let mut prev_before_window: Option<&StoredHeadroomSample> = None;
        for sample in &self.samples {
            if sample.at_ms > now_ms {
                continue;
            }
            let age = now_ms.saturating_sub(sample.at_ms);
            if age > HEADROOM_TRACE_WINDOW_MS {
                prev_before_window = Some(sample);
                continue;
            }
            let offset_ms = window_ms.saturating_sub(u32::try_from(age).unwrap_or(window_ms));
            if points.is_empty()
                && offset_ms > 0
                && let Some(prev) = prev_before_window
                && sample.bucket_start_ms.saturating_sub(prev.at_ms)
                    <= HEADROOM_TRACE_GAP_THRESHOLD_MS
                && sample.at_ms > prev.at_ms
                && now_ms >= HEADROOM_TRACE_WINDOW_MS
            {
                let span = sample.at_ms - prev.at_ms;
                let into_span = window_start.saturating_sub(prev.at_ms).min(span);
                let interpolated = interpolate_permille(
                    prev.headroom_permille,
                    sample.headroom_permille,
                    into_span,
                    span,
                );
                points.push(HeadroomTracePoint {
                    offset_ms: 0,
                    headroom_permille: interpolated,
                    connected_to_previous: false,
                });
                previous_at_ms = Some(prev.at_ms);
            }
            let connected = previous_at_ms.is_some_and(|prev| {
                sample.bucket_start_ms.saturating_sub(prev) <= HEADROOM_TRACE_GAP_THRESHOLD_MS
            });
            points.push(HeadroomTracePoint {
                offset_ms,
                headroom_permille: sample.headroom_permille,
                connected_to_previous: connected,
            });
            previous_at_ms = Some(sample.at_ms);
        }

        let latest_sample_at_ms = self.live_state.latest_sample_at_ms();
        let latest_in_future = latest_sample_at_ms.is_some_and(|latest_at| latest_at > now_ms);
        let age_ms = if latest_in_future {
            None
        } else {
            latest_sample_at_ms.map(|latest_at| now_ms.saturating_sub(latest_at))
        };
        let is_stale = age_ms.is_some_and(|age| age > stale_after_ms);
        let trailing_gap_ms = age_ms.and_then(|age| {
            if age > HEADROOM_TRACE_GAP_THRESHOLD_MS {
                Some(u32::try_from(age.min(HEADROOM_TRACE_WINDOW_MS)).unwrap_or(window_ms))
            } else {
                None
            }
        });
        let latest_headroom_permille = if is_stale || latest_in_future {
            None
        } else {
            self.live_state.live_headroom_permille()
        };
        let trend = compute_trend(&points, latest_headroom_permille, alarm_threshold);

        HeadroomTraceProjection {
            window_ms,
            points,
            latest_headroom_permille,
            trailing_gap_ms,
            is_stale,
            trend,
            alarm_threshold_permille: alarm_threshold,
        }
    }

    fn trim_for(&mut self, now_ms: u64) {
        let cutoff = now_ms.saturating_sub(HEADROOM_TRACE_WINDOW_MS);
        while self.samples.len() > 1 {
            let drop_for_age = self
                .samples
                .get(1)
                .is_some_and(|second| second.at_ms <= cutoff);
            if drop_for_age || self.samples.len() > MAX_HEADROOM_TRACE_SAMPLES {
                let _ = self.samples.pop_front();
            } else {
                break;
            }
        }
    }
}

fn interpolate_permille(start: u16, end: u16, numerator: u64, denominator: u64) -> u16 {
    if denominator == 0 || numerator == 0 {
        return start;
    }
    if numerator >= denominator {
        return end;
    }
    let delta = i128::from(end) - i128::from(start);
    let scaled = delta * i128::from(numerator);
    let rounded = if scaled >= 0 {
        (scaled + i128::from(denominator) / 2) / i128::from(denominator)
    } else {
        (scaled - i128::from(denominator) / 2) / i128::from(denominator)
    };
    let value = (i128::from(start) + rounded).clamp(0, 1_000);
    u16::try_from(value).unwrap_or(start)
}

fn compute_trend(
    points: &[HeadroomTracePoint],
    latest_headroom_permille: Option<u16>,
    alarm_threshold_permille: u16,
) -> HeadroomTrend {
    let Some(latest) = latest_headroom_permille else {
        return HeadroomTrend::Unavailable;
    };
    if latest <= alarm_threshold_permille {
        return HeadroomTrend::NearLimit;
    }
    let Some(last_point) = points.last() else {
        return HeadroomTrend::Steady;
    };
    // Compare against the oldest point in the latest connected segment (up to 3s back),
    // requiring at least two points in that active segment so single-bucket jitter after
    // a dropout gap cannot falsely report Recovering.
    let lookback_start = last_point.offset_ms.saturating_sub(3_000);
    let mut reference = last_point.headroom_permille;
    let mut visited_count = 0_usize;
    for point in points.iter().rev() {
        if point.offset_ms < lookback_start {
            break;
        }
        reference = point.headroom_permille;
        visited_count += 1;
        if !point.connected_to_previous {
            break;
        }
    }
    if visited_count < 2 {
        return HeadroomTrend::Steady;
    }
    let delta = i32::from(latest) - i32::from(reference);
    if delta <= -60 {
        HeadroomTrend::Dipping
    } else if delta >= 60 {
        HeadroomTrend::Recovering
    } else {
        HeadroomTrend::Steady
    }
}

/// Live peaks and energy usage accumulated over the current connected ride session.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RideSessionPeaks {
    /// Highest observed speed magnitude during this session.
    pub max_speed: Option<Speed>,
    /// Lowest observed remaining headroom permille (`0..=1_000`).
    pub min_headroom_permille: Option<u16>,
    /// Highest observed PWM/duty usage permille (`0..=1_000`).
    pub peak_pwm_permille: Option<u16>,
    /// First observed battery percentage during this session.
    pub start_battery_percent: Option<u8>,
    /// Latest observed battery percentage during this session.
    pub latest_battery_percent: Option<u8>,
    /// Highest observed electrical power magnitude.
    pub max_power: Option<Power>,
    /// Highest observed vehicle temperature.
    pub max_temperature: Option<Temperature>,
}

impl RideSessionPeaks {
    /// Saturated battery percentage depleted since the first reading in this session.
    #[must_use]
    pub fn battery_used_percent(&self) -> Option<u8> {
        let start = self.start_battery_percent?;
        let latest = self.latest_battery_percent?;
        Some(start.saturating_sub(latest))
    }
}

/// Stateful tracker that updates [`RideSessionPeaks`] from live telemetry snapshots.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RideSessionPeaksTracker {
    peaks: RideSessionPeaks,
    latest_at_ms: Option<u64>,
}

impl RideSessionPeaksTracker {
    /// Creates an empty session peaks tracker.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            peaks: RideSessionPeaks {
                max_speed: None,
                min_headroom_permille: None,
                peak_pwm_permille: None,
                start_battery_percent: None,
                latest_battery_percent: None,
                max_power: None,
                max_temperature: None,
            },
            latest_at_ms: None,
        }
    }

    /// Clears all session peaks (e.g. on disconnect or new session).
    pub fn reset(&mut self) {
        self.peaks = RideSessionPeaks::default();
        self.latest_at_ms = None;
    }

    /// Returns the accumulated session peaks.
    #[must_use]
    pub const fn snapshot(&self) -> RideSessionPeaks {
        self.peaks
    }

    /// Updates session peaks from one truthful telemetry snapshot.
    pub fn observe(&mut self, snapshot: &TelemetrySnapshot) {
        self.observe_inner(snapshot, snapshot.at_ms);
    }

    /// Updates session peaks from one truthful telemetry snapshot, using `fallback_at` when
    /// `snapshot.at_ms` is absent so monotonic ordering still rejects out-of-order updates.
    pub fn observe_with_fallback(
        &mut self,
        snapshot: &TelemetrySnapshot,
        fallback_at: MonotonicTimestamp,
    ) {
        self.observe_inner(snapshot, snapshot.at_ms.or(Some(fallback_at)));
    }

    fn observe_inner(
        &mut self,
        snapshot: &TelemetrySnapshot,
        observed_at: Option<MonotonicTimestamp>,
    ) {
        if let Some(at_ms) = observed_at.map(MonotonicTimestamp::as_milliseconds) {
            if self.latest_at_ms.is_some_and(|prev| at_ms < prev) {
                return;
            }
            self.latest_at_ms = Some(at_ms);
        }
        if let Some(speed) = snapshot.speed {
            let abs_mm_s = speed.value.as_millimetres_per_second().saturating_abs();
            let candidate = Speed::from_millimetres_per_second(abs_mm_s);
            let replace = self.peaks.max_speed.is_none_or(|current| {
                abs_mm_s > current.as_millimetres_per_second().saturating_abs()
            });
            if replace {
                self.peaks.max_speed = Some(candidate);
            }
        }

        if let RiderMetricValue::Available(headroom) = pwm_headroom_permille(snapshot.pwm) {
            let used = 1_000_u16.saturating_sub(headroom);
            self.peaks.min_headroom_permille = Some(
                self.peaks
                    .min_headroom_permille
                    .map_or(headroom, |current| current.min(headroom)),
            );
            self.peaks.peak_pwm_permille = Some(
                self.peaks
                    .peak_pwm_permille
                    .map_or(used, |current| current.max(used)),
            );
        }

        let battery = snapshot
            .battery_level_reported
            .or(snapshot.battery_level_estimated)
            .map(|reading| reading.value.as_percent());
        if let Some(percent) = battery {
            if self.peaks.start_battery_percent.is_none() {
                self.peaks.start_battery_percent = Some(percent);
            }
            self.peaks.latest_battery_percent = Some(percent);
        }

        let computed_power =
            snapshot
                .voltage
                .zip(snapshot.battery_current)
                .and_then(|(voltage, current)| {
                    Power::from_pack_voltage_current(voltage.value, current.value)
                });
        let power = computed_power.or_else(|| snapshot.power.map(|reading| reading.value));
        if let Some(power) = power {
            let abs_mw = power.as_milliwatts().saturating_abs();
            let candidate = Power::from_milliwatts(abs_mw);
            let replace = self
                .peaks
                .max_power
                .is_none_or(|current| abs_mw > current.as_milliwatts().saturating_abs());
            if replace {
                self.peaks.max_power = Some(candidate);
            }
        }

        let hottest = [
            snapshot.controller_temperature,
            snapshot.motor_temperature,
            snapshot.battery_temperature,
        ]
        .into_iter()
        .flatten()
        .map(|reading| reading.value)
        .max_by_key(|temperature| temperature.as_millicelsius());
        if let Some(temp) = hottest {
            let replace = self
                .peaks
                .max_temperature
                .is_none_or(|current| temp.as_millicelsius() > current.as_millicelsius());
            if replace {
                self.peaks.max_temperature = Some(temp);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BatteryCurrent, BatteryLevel, DutyCycle, Measured, Voltage};

    fn measured<T>(value: T) -> Measured<T> {
        Measured::reported(value)
    }

    #[test]
    fn vehicle_defaults_match_physical_class_capabilities() {
        let euc = RideDisplayPreferences::default_for_vehicle(VehicleKind::ElectricUnicycle);
        assert_eq!(euc.face_style, RideFaceStyle::Horizon);
        assert_eq!(euc.palette, RidePalette::TrailPine);
        assert!(euc.tiles.contains(&RideTelemetryTileKind::Pitch));
        assert!(euc.tiles.contains(&RideTelemetryTileKind::Roll));
        assert!(euc.tiles.contains(&RideTelemetryTileKind::GpsSpeed));

        let onewheel = RideDisplayPreferences::default_for_vehicle(VehicleKind::Onewheel);
        assert!(
            onewheel
                .tiles
                .contains(&RideTelemetryTileKind::MotorCurrent)
        );
        assert!(
            onewheel
                .tiles
                .contains(&RideTelemetryTileKind::ControllerTemperature)
        );
        assert!(
            onewheel
                .tiles
                .contains(&RideTelemetryTileKind::MotorTemperature)
        );

        let eskate = RideDisplayPreferences::default_for_vehicle(VehicleKind::Eskate);
        assert!(!eskate.tiles.contains(&RideTelemetryTileKind::Pitch));
        assert!(
            eskate
                .tiles
                .contains(&RideTelemetryTileKind::BatteryCurrent)
        );
    }

    #[test]
    fn range_visibility_is_independent_of_the_tile_order_and_session_strip() {
        for kind in VehicleKind::USER_SELECTABLE {
            let defaults = RideDisplayPreferences::default_for_vehicle(kind);
            assert!(defaults.show_estimated_range);
            assert!(!defaults.use_metric_units);
            let hidden = RideDisplayPreferences {
                show_estimated_range: false,
                ..defaults.clone()
            }
            .normalized();
            assert!(!hidden.show_estimated_range);
            assert_eq!(hidden.show_session_strip, defaults.show_session_strip);
            assert_eq!(hidden.tiles, defaults.tiles);
        }
    }

    #[test]
    fn preferences_normalize_deduplicates_tiles_and_clamps_alarm_gate() {
        let prefs = RideDisplayPreferences {
            face_style: RideFaceStyle::Horizon,
            palette: RidePalette::GraphiteSignal,
            tiles: vec![
                RideTelemetryTileKind::PackVoltage,
                RideTelemetryTileKind::Power,
                RideTelemetryTileKind::PackVoltage,
            ],
            show_session_strip: false,
            show_estimated_range: true,
            use_metric_units: true,
            alarm_headroom_permille: 950,
        }
        .normalized();

        assert_eq!(
            prefs.tiles,
            vec![
                RideTelemetryTileKind::PackVoltage,
                RideTelemetryTileKind::Power
            ]
        );
        assert_eq!(prefs.alarm_headroom_permille, MAX_ALARM_HEADROOM_PERMILLE);
        assert!(prefs.use_metric_units);

        let csv = prefs.encode_tiles_csv();
        assert_eq!(
            RideDisplayPreferences::decode_tiles_csv(&csv),
            Some(prefs.tiles)
        );
        assert_eq!(
            RideDisplayPreferences::decode_tiles_csv("unknown_tile"),
            None
        );
    }

    #[test]
    fn headroom_trace_records_explicit_dropout_gaps_and_staleness() {
        let mut trace = HeadroomTraceBuffer::new();
        trace.record(MonotonicTimestamp::from_milliseconds(1_000), 700);
        trace.record(MonotonicTimestamp::from_milliseconds(1_500), 650);
        // 2.5s silent gap -> next sample must not connect across the dropout.
        trace.record(MonotonicTimestamp::from_milliseconds(4_000), 420);
        trace.record(MonotonicTimestamp::from_milliseconds(4_500), 390);
        // Backwards timestamp must be ignored.
        trace.record(MonotonicTimestamp::from_milliseconds(3_000), 999);

        let live = trace.project(MonotonicTimestamp::from_milliseconds(4_700), 3_000, 200);
        assert!(!live.is_stale);
        assert_eq!(live.trailing_gap_ms, None);
        assert_eq!(live.latest_headroom_permille, Some(390));
        assert_eq!(live.points.len(), 4);
        assert!(!live.points[0].connected_to_previous);
        assert!(live.points[1].connected_to_previous);
        assert!(!live.points[2].connected_to_previous);
        assert!(live.points[3].connected_to_previous);
        assert_eq!(live.trend, HeadroomTrend::Steady);

        // Advance clock past staleness threshold -> clears live headroom and surfaces trailing gap.
        let stale = trace.project(MonotonicTimestamp::from_milliseconds(8_500), 3_000, 200);
        assert!(stale.is_stale);
        assert_eq!(stale.latest_headroom_permille, None);
        assert_eq!(stale.trailing_gap_ms, Some(4_000));
        assert_eq!(stale.trend, HeadroomTrend::Unavailable);
    }

    #[test]
    fn headroom_trace_detects_dipping_recovering_and_near_limit_trends() {
        let mut trace = HeadroomTraceBuffer::new();
        trace.record(MonotonicTimestamp::from_milliseconds(1_000), 600);
        trace.record(MonotonicTimestamp::from_milliseconds(2_000), 480);
        let dipping = trace.project(MonotonicTimestamp::from_milliseconds(2_100), 3_000, 200);
        assert_eq!(dipping.trend, HeadroomTrend::Dipping);

        trace.record(MonotonicTimestamp::from_milliseconds(2_600), 150);
        let near = trace.project(MonotonicTimestamp::from_milliseconds(2_700), 3_000, 200);
        assert_eq!(near.trend, HeadroomTrend::NearLimit);

        // Start a fresh segment after a gap so recovery measures within the new segment.
        trace.record(MonotonicTimestamp::from_milliseconds(5_000), 400);
        trace.record(MonotonicTimestamp::from_milliseconds(6_000), 540);
        let recovering = trace.project(MonotonicTimestamp::from_milliseconds(6_100), 3_000, 200);
        assert_eq!(recovering.trend, HeadroomTrend::Recovering);
    }

    #[test]
    fn headroom_trace_coalescing_preserves_lowest_headroom_dip() {
        let mut trace = HeadroomTraceBuffer::new();
        trace.record(MonotonicTimestamp::from_milliseconds(1_000), 500);
        trace.record(MonotonicTimestamp::from_milliseconds(1_030), 220);
        trace.record(MonotonicTimestamp::from_milliseconds(1_060), 480);

        let proj = trace.project(MonotonicTimestamp::from_milliseconds(1_080), 3_000, 200);
        assert_eq!(proj.points.len(), 1);
        assert_eq!(proj.points[0].headroom_permille, 220);
        // Live latest reading reflects immediate recovery even inside the same coalescing slice.
        assert_eq!(proj.latest_headroom_permille, Some(480));
    }

    #[test]
    fn headroom_trace_anchors_right_edge_and_interpolates_left_window_boundary() {
        let mut trace = HeadroomTraceBuffer::new();
        // Early timestamps (< 10s window) still anchor `now` at offset_ms == window_ms.
        trace.record(MonotonicTimestamp::from_milliseconds(0), 800);
        trace.record(MonotonicTimestamp::from_milliseconds(500), 750);
        let early = trace.project(MonotonicTimestamp::from_milliseconds(500), 2_000, 200);
        assert_eq!(early.points.len(), 2);
        assert_eq!(early.points[0].offset_ms, 9_500);
        assert_eq!(early.points[1].offset_ms, 10_000);

        // Once samples cross the 10s left boundary, an interpolated anchor at offset_ms == 0
        // keeps the left edge steady instead of jumping by a sample interval.
        for t in (1_000..=10_500).step_by(500) {
            let val = if t == 1_000 { 600 } else { 700 };
            trace.record(MonotonicTimestamp::from_milliseconds(t), val);
        }
        let rolling = trace.project(MonotonicTimestamp::from_milliseconds(10_750), 2_000, 200);
        assert_eq!(rolling.points[0].offset_ms, 0);
        assert!(!rolling.points[0].connected_to_previous);
        assert!(rolling.points[1].connected_to_previous);
        assert_eq!(rolling.points[1].offset_ms, 250);
        // Halfway between t=500 (750) and t=1000 (600) -> 675.
        assert_eq!(rolling.points[0].headroom_permille, 675);
    }

    #[test]
    fn headroom_trace_uses_pwm_observation_timestamp_and_clears_invalidated_live_value() {
        let mut trace = HeadroomTraceBuffer::new();
        let mut snapshot = TelemetrySnapshot::default();
        snapshot.apply_delta(crate::TelemetryDelta {
            pwm: crate::TelemetryFieldUpdate::Set(measured(DutyCycle::from_permille(350))),
            ..crate::TelemetryDelta::empty(MonotonicTimestamp::from_milliseconds(1_000))
        });
        trace.observe_snapshot(&snapshot, MonotonicTimestamp::from_milliseconds(1_000));

        // Non-PWM delta at 5_000ms retains old PWM value but keeps pwm_observed_at_ms = 1_000ms.
        snapshot.apply_delta(crate::TelemetryDelta {
            speed: Some(measured(Speed::from_millimetres_per_second(8_000))),
            ..crate::TelemetryDelta::empty(MonotonicTimestamp::from_milliseconds(5_000))
        });
        assert_eq!(
            snapshot.pwm_observed_at_ms,
            Some(MonotonicTimestamp::from_milliseconds(1_000))
        );
        trace.observe_snapshot(&snapshot, MonotonicTimestamp::from_milliseconds(5_000));

        let stale = trace.project(MonotonicTimestamp::from_milliseconds(5_100), 2_000, 200);
        assert!(stale.is_stale);
        assert_eq!(stale.latest_headroom_permille, None);

        // Fresh PWM observation followed by explicit PWM invalidation clears live value while preserving points.
        snapshot.apply_delta(crate::TelemetryDelta {
            pwm: crate::TelemetryFieldUpdate::Set(measured(DutyCycle::from_permille(350))),
            ..crate::TelemetryDelta::empty(MonotonicTimestamp::from_milliseconds(6_000))
        });
        trace.observe_snapshot(&snapshot, MonotonicTimestamp::from_milliseconds(6_000));
        let fresh = trace.project(MonotonicTimestamp::from_milliseconds(6_100), 2_000, 200);
        assert_eq!(fresh.latest_headroom_permille, Some(650));

        snapshot.apply_delta(crate::TelemetryDelta {
            pwm: crate::TelemetryFieldUpdate::Invalid,
            ..crate::TelemetryDelta::empty(MonotonicTimestamp::from_milliseconds(6_200))
        });
        assert_eq!(snapshot.pwm_observed_at_ms, None);
        trace.observe_snapshot(&snapshot, MonotonicTimestamp::from_milliseconds(6_200));

        let invalidated = trace.project(MonotonicTimestamp::from_milliseconds(6_300), 2_000, 200);
        assert!(!invalidated.is_stale);
        assert_eq!(invalidated.latest_headroom_permille, None);
        assert_ne!(invalidated.points.len(), 0);
    }

    #[test]
    fn headroom_trace_high_frequency_stream_closes_buckets_and_recovers() {
        let mut trace = HeadroomTraceBuffer::new();
        // 20 Hz continuous stream (50 ms interval) across 1,000 ms with a mid-stream dip.
        for step in 0_u64..=20 {
            let at_ms = 10_000 + step * 50;
            let headroom = match step {
                0..=3 => 700,
                4..=6 => 150,
                _ => 860,
            };
            trace.record(MonotonicTimestamp::from_milliseconds(at_ms), headroom);
        }

        let proj = trace.project(MonotonicTimestamp::from_milliseconds(11_050), 3_000, 200);
        // Fixed 100 ms buckets must emit multiple points instead of collapsing to 1.
        assert!(
            proj.points.len() >= 10,
            "expected >= 10 buckets for 1s @ 20Hz, got {}",
            proj.points.len()
        );
        // The transient dip remains visible on the plotted trace.
        assert!(proj.points.iter().any(|p| p.headroom_permille == 150));
        // Live headroom recovers immediately and does not stay latched at 150.
        assert_eq!(proj.latest_headroom_permille, Some(860));
        assert_eq!(proj.trend, HeadroomTrend::Recovering);
        assert!(!proj.is_stale);
    }

    #[test]
    fn session_peaks_tracker_accumulates_peaks_and_battery_used() {
        let mut tracker = RideSessionPeaksTracker::new();
        tracker.observe(&TelemetrySnapshot {
            speed: Some(measured(Speed::from_millimetres_per_second(8_000))),
            pwm: Some(measured(DutyCycle::from_permille(420))),
            battery_level_reported: Some(measured(BatteryLevel::from_percent(92))),
            voltage: Some(measured(Voltage::from_millivolts(116_000))),
            battery_current: Some(measured(BatteryCurrent::current_out(15_000))),
            controller_temperature: Some(measured(Temperature::from_millicelsius(38_000))),
            ..TelemetrySnapshot::default()
        });
        tracker.observe(&TelemetrySnapshot {
            speed: Some(measured(Speed::from_millimetres_per_second(-14_500))),
            pwm: Some(measured(DutyCycle::from_permille(710))),
            battery_level_reported: Some(measured(BatteryLevel::from_percent(78))),
            controller_temperature: Some(measured(Temperature::from_millicelsius(46_000))),
            ..TelemetrySnapshot::default()
        });

        let peaks = tracker.snapshot();
        assert_eq!(
            peaks.max_speed,
            Some(Speed::from_millimetres_per_second(14_500))
        );
        assert_eq!(peaks.min_headroom_permille, Some(290));
        assert_eq!(peaks.peak_pwm_permille, Some(710));
        assert_eq!(peaks.battery_used_percent(), Some(14));
        assert_eq!(
            peaks.max_temperature,
            Some(Temperature::from_millicelsius(46_000))
        );
        assert!(peaks.max_power.is_some());

        tracker.reset();
        assert_eq!(tracker.snapshot(), RideSessionPeaks::default());
    }

    #[test]
    fn headroom_trace_bucket_coalescing_preserves_exact_gap_threshold() {
        let mut trace = HeadroomTraceBuffer::new();
        trace.record(MonotonicTimestamp::from_milliseconds(1_000), 800);
        trace.record(MonotonicTimestamp::from_milliseconds(2_500), 750);
        trace.record(MonotonicTimestamp::from_milliseconds(2_590), 700);
        trace.record(MonotonicTimestamp::from_milliseconds(4_091), 650);

        let projection = trace.project(
            MonotonicTimestamp::from_milliseconds(4_100),
            HEADROOM_TRACE_GAP_THRESHOLD_MS,
            200,
        );
        assert_eq!(projection.points.len(), 3);
        assert!(!projection.points[0].connected_to_previous);
        assert!(
            projection.points[1].connected_to_previous,
            "coalesced second bucket whose start was within 1500 ms must stay connected"
        );
        assert!(
            !projection.points[2].connected_to_previous,
            "gap exceeding 1500 ms from previous bucket end must break continuity"
        );
    }

    #[test]
    fn headroom_trace_rejects_pre_invalidation_samples_after_clear() {
        let mut trace = HeadroomTraceBuffer::new();
        trace.observe_snapshot(
            &TelemetrySnapshot {
                at_ms: Some(MonotonicTimestamp::from_milliseconds(6_000)),
                pwm_observed_at_ms: Some(MonotonicTimestamp::from_milliseconds(6_000)),
                pwm: Some(measured(DutyCycle::from_permille(350))),
                ..TelemetrySnapshot::default()
            },
            MonotonicTimestamp::from_milliseconds(6_000),
        );
        // Explicit PWM invalidation at t=6200 clears live headroom.
        trace.observe_snapshot(
            &TelemetrySnapshot {
                at_ms: Some(MonotonicTimestamp::from_milliseconds(6_200)),
                pwm_observed_at_ms: None,
                pwm: None,
                ..TelemetrySnapshot::default()
            },
            MonotonicTimestamp::from_milliseconds(6_200),
        );
        // Delayed/re-delivered pre-invalidation samples (t=6000..=6200) must not resurrect it.
        for delayed_ms in [6_000, 6_100, 6_200] {
            trace.observe_snapshot(
                &TelemetrySnapshot {
                    at_ms: Some(MonotonicTimestamp::from_milliseconds(delayed_ms)),
                    pwm_observed_at_ms: Some(MonotonicTimestamp::from_milliseconds(delayed_ms)),
                    pwm: Some(measured(DutyCycle::from_permille(300))),
                    ..TelemetrySnapshot::default()
                },
                MonotonicTimestamp::from_milliseconds(delayed_ms),
            );
        }
        let still_cleared = trace.project(
            MonotonicTimestamp::from_milliseconds(6_300),
            HEADROOM_TRACE_GAP_THRESHOLD_MS,
            200,
        );
        assert_eq!(still_cleared.latest_headroom_permille, None);
        assert!(!still_cleared.is_stale);

        // Fresh post-invalidation sample (t=6250) recovers live headroom.
        trace.observe_snapshot(
            &TelemetrySnapshot {
                at_ms: Some(MonotonicTimestamp::from_milliseconds(6_250)),
                pwm_observed_at_ms: Some(MonotonicTimestamp::from_milliseconds(6_250)),
                pwm: Some(measured(DutyCycle::from_permille(250))),
                ..TelemetrySnapshot::default()
            },
            MonotonicTimestamp::from_milliseconds(6_250),
        );
        let recovered = trace.project(
            MonotonicTimestamp::from_milliseconds(6_300),
            HEADROOM_TRACE_GAP_THRESHOLD_MS,
            200,
        );
        assert_eq!(recovered.latest_headroom_permille, Some(750));
    }

    #[test]
    fn session_peaks_tracker_ignores_out_of_order_snapshots() {
        let mut tracker = RideSessionPeaksTracker::new();
        tracker.observe(&TelemetrySnapshot {
            at_ms: Some(MonotonicTimestamp::from_milliseconds(5_000)),
            battery_level_reported: Some(measured(BatteryLevel::from_percent(90))),
            ..TelemetrySnapshot::default()
        });
        tracker.observe(&TelemetrySnapshot {
            at_ms: Some(MonotonicTimestamp::from_milliseconds(10_000)),
            battery_level_reported: Some(measured(BatteryLevel::from_percent(82))),
            ..TelemetrySnapshot::default()
        });
        // Out-of-order older packet must not regress latest battery percent.
        tracker.observe(&TelemetrySnapshot {
            at_ms: Some(MonotonicTimestamp::from_milliseconds(7_000)),
            battery_level_reported: Some(measured(BatteryLevel::from_percent(88))),
            ..TelemetrySnapshot::default()
        });
        assert_eq!(tracker.snapshot().latest_battery_percent, Some(82));
        assert_eq!(tracker.snapshot().battery_used_percent(), Some(8));
    }

    #[test]
    fn headroom_trace_initial_non_pwm_snapshot_does_not_drop_first_pwm_or_leak_future() {
        let mut trace = HeadroomTraceBuffer::new();
        // Initial non-PWM snapshot before PWM arrives must not arm an invalidation watermark.
        trace.observe_snapshot(
            &TelemetrySnapshot {
                at_ms: Some(MonotonicTimestamp::from_milliseconds(10_000)),
                speed: Some(measured(Speed::from_millimetres_per_second(3_000))),
                ..TelemetrySnapshot::default()
            },
            MonotonicTimestamp::from_milliseconds(10_000),
        );
        // First PWM sample in the same millisecond (or slightly earlier observation) must be accepted.
        trace.observe_snapshot(
            &TelemetrySnapshot {
                at_ms: Some(MonotonicTimestamp::from_milliseconds(10_000)),
                pwm_observed_at_ms: Some(MonotonicTimestamp::from_milliseconds(9_990)),
                pwm: Some(measured(DutyCycle::from_permille(300))),
                ..TelemetrySnapshot::default()
            },
            MonotonicTimestamp::from_milliseconds(10_000),
        );
        let live = trace.project(MonotonicTimestamp::from_milliseconds(10_050), 2_000, 200);
        assert_eq!(live.latest_headroom_permille, Some(700));
        assert!(!live.is_stale);

        // Projecting earlier than the latest recorded sample must not leak the future value.
        let earlier = trace.project(MonotonicTimestamp::from_milliseconds(9_000), 2_000, 200);
        assert_eq!(earlier.latest_headroom_permille, None);
        assert!(!earlier.is_stale);
        assert_eq!(earlier.trend, HeadroomTrend::Unavailable);
    }

    #[test]
    fn headroom_trace_single_bucket_jitter_stays_steady() {
        let mut trace = HeadroomTraceBuffer::new();
        trace.record(MonotonicTimestamp::from_milliseconds(1_000), 500);
        trace.record(MonotonicTimestamp::from_milliseconds(1_030), 220);
        trace.record(MonotonicTimestamp::from_milliseconds(1_060), 480);

        let proj = trace.project(MonotonicTimestamp::from_milliseconds(1_080), 2_000, 200);
        assert_eq!(proj.points.len(), 1);
        assert_eq!(proj.latest_headroom_permille, Some(480));
        assert_eq!(proj.trend, HeadroomTrend::Steady);

        // Single-bucket jitter immediately after a > 1500 ms dropout gap must also stay Steady.
        let mut post_gap = HeadroomTraceBuffer::new();
        post_gap.record(MonotonicTimestamp::from_milliseconds(1_000), 700);
        post_gap.record(MonotonicTimestamp::from_milliseconds(4_000), 500);
        post_gap.record(MonotonicTimestamp::from_milliseconds(4_030), 220);
        post_gap.record(MonotonicTimestamp::from_milliseconds(4_060), 480);

        let post_gap_proj =
            post_gap.project(MonotonicTimestamp::from_milliseconds(4_080), 2_000, 200);
        assert_eq!(post_gap_proj.points.len(), 2);
        assert!(!post_gap_proj.points[1].connected_to_previous);
        assert_eq!(post_gap_proj.latest_headroom_permille, Some(480));
        assert_eq!(post_gap_proj.trend, HeadroomTrend::Steady);
    }

    #[test]
    fn session_peaks_tracker_stores_non_negative_power_magnitude_and_respects_fallback_order() {
        let mut tracker = RideSessionPeaksTracker::new();
        tracker.observe_with_fallback(
            &TelemetrySnapshot {
                power: Some(measured(Power::from_milliwatts(-4_000_000))),
                battery_level_reported: Some(measured(BatteryLevel::from_percent(85))),
                ..TelemetrySnapshot::default()
            },
            MonotonicTimestamp::from_milliseconds(10_000),
        );
        // Out-of-order snapshot without snapshot.at_ms must be ignored via fallback_at.
        tracker.observe_with_fallback(
            &TelemetrySnapshot {
                battery_level_reported: Some(measured(BatteryLevel::from_percent(95))),
                ..TelemetrySnapshot::default()
            },
            MonotonicTimestamp::from_milliseconds(8_000),
        );
        let peaks = tracker.snapshot();
        assert_eq!(peaks.max_power, Some(Power::from_milliwatts(4_000_000)));
        assert_eq!(peaks.latest_battery_percent, Some(85));
    }

    #[test]
    fn decode_tiles_csv_rejects_duplicates_and_oversized_lists() {
        assert_eq!(
            RideDisplayPreferences::decode_tiles_csv("pack_voltage,pack_voltage"),
            None
        );
        let all_thirteen = RideTelemetryTileKind::ALL
            .iter()
            .map(|tile| tile.storage_key())
            .collect::<Vec<_>>()
            .join(",");
        assert_eq!(
            RideDisplayPreferences::decode_tiles_csv(&all_thirteen),
            None
        );
    }

    #[test]
    fn ride_face_style_round_trips_horizon_and_rejects_unknown_keys() {
        assert_eq!(RideFaceStyle::Horizon.storage_key(), "horizon");
        assert_eq!(
            RideFaceStyle::from_storage_key("horizon"),
            Some(RideFaceStyle::Horizon)
        );
        assert_eq!(RideFaceStyle::from_storage_key("unknown_face"), None);
    }

    #[test]
    fn headroom_permille_enforces_domain_and_alarm_bounds() {
        assert_eq!(HeadroomPermille::MIN.get(), 0);
        assert_eq!(HeadroomPermille::MAX.get(), 1_000);
        assert_eq!(HeadroomPermille::MIN_ALARM.as_permille(), 50);
        assert_eq!(HeadroomPermille::MAX_ALARM.as_permille(), 500);
        assert_eq!(HeadroomPermille::DEFAULT_ALARM.as_permille(), 200);

        assert_eq!(HeadroomPermille::new(0), Some(HeadroomPermille::MIN));
        assert_eq!(HeadroomPermille::new(1_000), Some(HeadroomPermille::MAX));
        assert_eq!(HeadroomPermille::new(1_001), None);

        assert_eq!(HeadroomPermille::clamped(0), HeadroomPermille::MIN);
        assert_eq!(HeadroomPermille::clamped(1_500), HeadroomPermille::MAX);
        assert_eq!(u16::from(HeadroomPermille::clamped(325)), 325);

        assert_eq!(HeadroomPermille::checked_alarm(49), None);
        assert_eq!(
            HeadroomPermille::checked_alarm(50),
            Some(HeadroomPermille::MIN_ALARM)
        );
        assert_eq!(
            HeadroomPermille::checked_alarm(500),
            Some(HeadroomPermille::MAX_ALARM)
        );
        assert_eq!(HeadroomPermille::checked_alarm(501), None);

        assert_eq!(
            HeadroomPermille::alarm_clamped(0),
            HeadroomPermille::MIN_ALARM
        );
        assert_eq!(
            HeadroomPermille::alarm_clamped(900),
            HeadroomPermille::MAX_ALARM
        );
        assert_eq!(HeadroomPermille::clamped(900).clamp_alarm().get(), 500);

        let updated = RideDisplayPreferences::default_for_vehicle(VehicleKind::ElectricUnicycle)
            .with_alarm_headroom(HeadroomPermille::clamped(10));
        assert_eq!(updated.alarm_headroom(), HeadroomPermille::MIN_ALARM);
        assert_eq!(updated.alarm_headroom_permille, 50);
    }

    #[test]
    fn ride_display_target_parses_default_and_bounded_device_identities() {
        assert_eq!(
            RideDisplayTarget::parse("default"),
            Some(RideDisplayTarget::Default)
        );
        assert_eq!(
            RideDisplayTarget::parse("  default \t "),
            Some(RideDisplayTarget::Default)
        );
        assert!(RideDisplayTarget::Default.is_default());
        assert_eq!(RideDisplayTarget::Default.as_storage_key(), "default");

        let device = RideDisplayTarget::parse("  wheel-1  ").unwrap();
        assert_eq!(device, RideDisplayTarget::Device("wheel-1".to_owned()));
        assert!(!device.is_default());
        assert_eq!(device.as_storage_key(), "wheel-1");

        assert_eq!(RideDisplayTarget::parse(""), None);
        assert_eq!(RideDisplayTarget::parse("   \n\t "), None);

        let max_chars = "é".repeat(MAX_RIDE_DISPLAY_DEVICE_IDENTITY_CHARS);
        assert_eq!(
            RideDisplayTarget::parse(&max_chars),
            Some(RideDisplayTarget::Device(max_chars))
        );
        let oversized = "é".repeat(MAX_RIDE_DISPLAY_DEVICE_IDENTITY_CHARS + 1);
        assert_eq!(RideDisplayTarget::parse(&oversized), None);
    }
}
