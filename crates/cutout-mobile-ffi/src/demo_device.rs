//! Real in-memory fake Rust device driving [`CutoutSessionStateHandle`] for Demo Mode.

use std::sync::{Arc, Mutex, PoisonError};

use cutout_core::{
    DemoTelemetryFrame, DemoTelemetrySimulator, DemoVehicleProfile, RIDE_SESSION_STALE_AFTER,
};
use cutout_protocols::{VESC_NOTIFY_CHANNEL, VETERAN_DATA_CHANNEL};

use crate::{
    BatteryCurrent, BatteryCurrentReading, CutoutSessionStateHandle,
    MobileConnectionAttemptTokenDto, MobileDemoDropoutWindowDto, MobileDemoTelemetryFrameDto,
    MobileDemoVehicleProfileDto, MobileDeviceActionIdDto, MobileDeviceActionStepDto,
    MobileDeviceSessionStepDto, MobileGattFingerprintDto, MobileGattRoleDto,
    MobileHeadroomTraceProjectionDto, MobileMonotonicMillisDto, MobileRideSessionPeaksDto,
    MobileSessionInputDto, MobileSessionInputKindDto, MobileSessionOutputKindDto,
    MobileSettingIdDto, MobileSettingStatusDto, MobileSettingTransportStatusDto,
    MobileSettingValueDto, MobileValueQualityDto, MobileValueSourceDto, MobileVehicleKindDto,
    MobileVerificationStatusDto, MobileVescDrivetrainDraft, Power, PowerFlowDirection,
    PowerReading,
};

/// Rust-owned demo state consumed by native Demo Mode drivers.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "UniFFI record exposes independent demo status flags"
)]
pub struct MobileDemoStatusDto {
    pub in_dropout: bool,
    pub telemetry_lost: bool,
    pub parked: bool,
    pub charging: bool,
    pub charging_supported: bool,
    pub active_dropout_window: Option<MobileDemoDropoutWindowDto>,
}

const REFLOAT_DEFAULT_CONFIG: &[u8] = include_bytes!(
    "../../cutout-protocols/tests/fixtures/refloat-settings/refloat-1.3.0-default.bin"
);
const VESC_MOTOR_DEFAULT_CONFIG: &[u8] = include_bytes!(
    "../../cutout-protocols/tests/fixtures/vesc-settings/vesc-7.00-motor-default.bin"
);
const VESC_APP_DEFAULT_CONFIG: &[u8] =
    include_bytes!("../../cutout-protocols/tests/fixtures/vesc-settings/vesc-7.00-app-default.bin");

const INIT_BASE_MS: u64 = 5_000;
const AERO_MODEL_ID_WORD: u16 = 43_000;
const VESC_CONTROLLER_ID: u8 = 7;

const FIIDO_ADULT_SERVICE: [u8; 16] = [
    0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0xff, 0xe0,
];
const FIIDO_ADULT_NOTIFY: [u8; 16] = [
    0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0xff, 0xe1,
];

#[derive(Clone, Debug)]
struct AeroDemoState {
    tiltback_speed_kmh: u8,
    alarm_speed_kmh: u8,
    pwm_wire_percent: u8,
    pedal_mode: u16,
    pedal_hardness: u8,
    display_backlight: u8,
    beeper_volume: u8,
    dynamic_assist: u8,
    pedal_dip_compensation: u8,
    lateral_tilt_limit: u8,
    voltage_correction_tenths: i8,
    brake_overpressure_alarm: u8,
    max_charge_voltage_raw: u8,
    wheel_units: u8,
    high_speed_mode: u8,
    low_battery_mode: u8,
    transport_mode: u8,
    gyro_calibration_state: u8,
    trip_reset_offset_mm: u64,
}

impl Default for AeroDemoState {
    fn default() -> Self {
        Self {
            tiltback_speed_kmh: 55,
            alarm_speed_kmh: 50,
            pwm_wire_percent: 75,
            pedal_mode: 1,
            pedal_hardness: 65,
            display_backlight: 80,
            beeper_volume: 60,
            dynamic_assist: 30,
            pedal_dip_compensation: 15,
            lateral_tilt_limit: 55,
            voltage_correction_tenths: 0,
            brake_overpressure_alarm: 100,
            max_charge_voltage_raw: 46,
            wheel_units: 0,
            high_speed_mode: 0,
            low_battery_mode: 0,
            transport_mode: 0,
            gyro_calibration_state: 0,
            trip_reset_offset_mm: 0,
        }
    }
}

impl AeroDemoState {
    fn apply_setting(&mut self, id: MobileSettingIdDto, value: MobileSettingValueDto) {
        match (id, value) {
            (MobileSettingIdDto::TiltbackSpeed, MobileSettingValueDto::Number { value }) => {
                if let Ok(kmh) = u8::try_from(value / 10) {
                    self.tiltback_speed_kmh = kmh;
                }
            }
            (MobileSettingIdDto::SpeedAlarmThreshold, MobileSettingValueDto::Number { value }) => {
                if let Ok(kmh) = u8::try_from(value / 10) {
                    self.alarm_speed_kmh = kmh;
                }
            }
            (MobileSettingIdDto::PwmTiltback, MobileSettingValueDto::Disabled) => {
                self.pwm_wire_percent = 200;
            }
            (MobileSettingIdDto::PwmTiltback, MobileSettingValueDto::Number { value }) => {
                if let Ok(percent) = u8::try_from(value) {
                    self.pwm_wire_percent = percent;
                }
            }
            (MobileSettingIdDto::PedalHardness, MobileSettingValueDto::Number { value }) => {
                if let Ok(percent) = u8::try_from(value) {
                    self.pedal_hardness = percent;
                }
            }
            (MobileSettingIdDto::DisplayBrightness, MobileSettingValueDto::Number { value }) => {
                if let Ok(percent) = u8::try_from(value) {
                    self.display_backlight = percent;
                }
            }
            (MobileSettingIdDto::BeeperVolumePercent, MobileSettingValueDto::Number { value }) => {
                if let Ok(percent) = u8::try_from(value) {
                    self.beeper_volume = percent;
                }
            }
            (MobileSettingIdDto::DynamicAssist, MobileSettingValueDto::Number { value }) => {
                if let Ok(percent) = u8::try_from(value) {
                    self.dynamic_assist = percent;
                }
            }
            (MobileSettingIdDto::PedalDipCompensation, MobileSettingValueDto::Number { value }) => {
                if let Ok(percent) = u8::try_from(value) {
                    self.pedal_dip_compensation = percent;
                }
            }
            (MobileSettingIdDto::LateralTiltLimit, MobileSettingValueDto::Number { value }) => {
                if let Ok(deg) = u8::try_from(value) {
                    self.lateral_tilt_limit = deg;
                }
            }
            (MobileSettingIdDto::VoltageCorrection, MobileSettingValueDto::Number { value }) => {
                if let Ok(tenths) = i8::try_from(value) {
                    self.voltage_correction_tenths = tenths;
                }
            }
            (
                MobileSettingIdDto::BrakeOverpressureAlarm,
                MobileSettingValueDto::Number { value },
            ) => {
                if let Ok(percent) = u8::try_from(value) {
                    self.brake_overpressure_alarm = percent;
                }
            }
            (MobileSettingIdDto::DisplayUnits, MobileSettingValueDto::Choice { id }) => {
                if let Ok(units) = u8::try_from(id) {
                    self.wheel_units = units;
                }
            }
            (MobileSettingIdDto::RidingPreset, MobileSettingValueDto::Choice { id }) => {
                self.pedal_mode = id;
            }
            (MobileSettingIdDto::HighSpeedMode, MobileSettingValueDto::Boolean { value }) => {
                self.high_speed_mode = u8::from(value);
            }
            (MobileSettingIdDto::LowBatteryMode, MobileSettingValueDto::Boolean { value }) => {
                self.low_battery_mode = u8::from(value);
            }
            (MobileSettingIdDto::TransportMode, MobileSettingValueDto::Boolean { value }) => {
                self.transport_mode = u8::from(value);
            }
            _ => {}
        }
    }
}

#[derive(Clone, Debug)]
struct VescConfigImages {
    refloat: Vec<u8>,
    motor: Vec<u8>,
    app: Vec<u8>,
}

impl Default for VescConfigImages {
    fn default() -> Self {
        Self {
            refloat: REFLOAT_DEFAULT_CONFIG.to_vec(),
            motor: VESC_MOTOR_DEFAULT_CONFIG.to_vec(),
            app: VESC_APP_DEFAULT_CONFIG.to_vec(),
        }
    }
}

#[derive(Debug)]
struct FakeDemoDeviceInner {
    profile: DemoVehicleProfile,
    simulator: DemoTelemetrySimulator,
    token: MobileConnectionAttemptTokenDto,
    parked: bool,
    charging: bool,
    step_count: u64,
    base_monotonic_ms: u64,
    last_monotonic_ms: u64,
    latest_frame: DemoTelemetryFrame,
    last_supplemented_frame: Option<DemoTelemetryFrame>,
    last_supplemented_at_ms: Option<u64>,
    aero: AeroDemoState,
    vesc_configs: VescConfigImages,
    last_gyro_action_step: Option<MobileDeviceActionStepDto>,
    trip_reset_handled: bool,
}

/// Real in-memory fake Rust device backed by [`CutoutSessionStateHandle`] for Demo Mode.
///
/// Connects a simulated peripheral using genuine protocol frames and an isolated
/// in-memory persistence store, without opening or mutating any SQLite database.
#[derive(Debug, uniffi::Object)]
pub struct MobileFakeDemoDevice {
    session_state: Arc<CutoutSessionStateHandle>,
    inner: Mutex<FakeDemoDeviceInner>,
}

#[uniffi::export]
impl MobileFakeDemoDevice {
    /// Creates and connects a new isolated fake device for `profile`.
    #[uniffi::constructor]
    #[must_use]
    pub fn new(profile: MobileDemoVehicleProfileDto) -> Arc<Self> {
        Self::with_base_ms(profile, INIT_BASE_MS)
    }

    /// Creates and connects a new isolated fake device anchored to `base_monotonic_ms`.
    ///
    /// Values below the initial base anchor are raised to it so the fixed connection
    /// handshake timestamps never land after the first simulated step.
    #[uniffi::constructor]
    #[must_use]
    pub fn with_base_ms(profile: MobileDemoVehicleProfileDto, base_monotonic_ms: u64) -> Arc<Self> {
        let base_monotonic_ms = base_monotonic_ms.max(INIT_BASE_MS);
        let core_profile: DemoVehicleProfile = profile.into();
        let session_state = CutoutSessionStateHandle::new_demo_in_memory();
        let initial_frame = cutout_core::sample_demo_telemetry(core_profile, 0);
        let simulator = DemoTelemetrySimulator::new(core_profile);
        let mut state = FakeDemoDeviceInner {
            profile: core_profile,
            simulator,
            token: MobileConnectionAttemptTokenDto {
                generation: 0,
                platform_identifier: platform_identifier_for(core_profile).to_owned(),
            },
            parked: false,
            charging: false,
            step_count: 0,
            base_monotonic_ms,
            last_monotonic_ms: base_monotonic_ms,
            latest_frame: initial_frame,
            last_supplemented_frame: None,
            last_supplemented_at_ms: None,
            aero: AeroDemoState::default(),
            vesc_configs: VescConfigImages::default(),
            last_gyro_action_step: None,
            trip_reset_handled: false,
        };
        connect_fake_peripheral(&session_state, &mut state);
        Arc::new(Self {
            session_state,
            inner: Mutex::new(state),
        })
    }

    /// Returns the active simulated vehicle profile.
    #[must_use]
    pub fn profile(&self) -> MobileDemoVehicleProfileDto {
        self.lock_inner().profile.into()
    }

    /// Returns the genuine Rust-owned [`CutoutSessionStateHandle`] driven by this fake device.
    #[must_use]
    pub fn session_state(&self) -> Arc<CutoutSessionStateHandle> {
        Arc::clone(&self.session_state)
    }

    /// Returns the active connection attempt token for submitting settings/actions.
    #[must_use]
    pub fn token(&self) -> MobileConnectionAttemptTokenDto {
        self.lock_inner().token.clone()
    }

    /// Returns the latest monotonic timestamp (ms) fed into [`CutoutSessionStateHandle`].
    #[must_use]
    pub fn monotonic_ms(&self) -> u64 {
        self.lock_inner().last_monotonic_ms
    }

    /// Sets whether the fake vehicle is parked (stationary), allowing stationary-only settings writes.
    pub fn set_parked(&self, parked: bool) {
        self.lock_inner().parked = parked;
    }

    /// Returns whether the fake vehicle is currently parked.
    #[must_use]
    pub fn is_parked(&self) -> bool {
        self.lock_inner().parked
    }

    /// Returns whether this demo profile can report charging.
    ///
    /// Only Refloat on the VESC balance board has a charging fixture in Demo Mode.
    #[must_use]
    pub fn supports_charging(&self) -> bool {
        self.lock_inner().profile.supports_charging()
    }

    /// Sets whether the fake vehicle is stationary on an external charger (Refloat reports `Charging`).
    ///
    /// Ignored when the active profile does not support charging.
    pub fn set_charging(&self, charging: bool) {
        let mut inner = self.lock_inner();
        if charging && !inner.profile.supports_charging() {
            return;
        }
        inner.charging = charging;
    }

    /// Returns whether the fake vehicle is currently charging.
    #[must_use]
    pub fn is_charging(&self) -> bool {
        self.lock_inner().charging
    }

    /// Returns demo status projected from the simulator and fake-device state.
    #[must_use]
    pub fn status(&self, elapsed_ms: u64, stale_after_ms: u64) -> MobileDemoStatusDto {
        let inner = self.lock_inner();
        let active_dropout_window = inner
            .simulator
            .active_dropout_window(elapsed_ms)
            .map(|(start_ms, end_ms)| MobileDemoDropoutWindowDto { start_ms, end_ms });
        let in_dropout = active_dropout_window.is_some();
        let headroom_stale = inner.latest_frame.pwm_permille.is_some()
            && inner
                .simulator
                .project_headroom_trace(elapsed_ms, stale_after_ms, 0)
                .is_stale;
        MobileDemoStatusDto {
            in_dropout,
            telemetry_lost: in_dropout || headroom_stale,
            parked: inner.parked,
            charging: inner.charging,
            charging_supported: inner.profile.supports_charging(),
            active_dropout_window,
        }
    }

    /// Advances the demo simulation to `elapsed_ms`, processes pending setting/action writes
    /// outside a dropout, and feeds protocol telemetry (unless inside a dropout) into
    /// [`CutoutSessionStateHandle`].
    #[must_use]
    pub fn step(
        &self,
        elapsed_ms: u64,
        alarm_headroom_permille: u16,
    ) -> MobileDeviceSessionStepDto {
        let mut inner = self.lock_inner();
        let candidate_ms = inner.base_monotonic_ms.saturating_add(elapsed_ms);
        let monotonic_ms = if candidate_ms > inner.last_monotonic_ms {
            candidate_ms
        } else {
            inner.last_monotonic_ms.saturating_add(1)
        };
        inner.last_monotonic_ms = monotonic_ms;
        inner.step_count = inner.step_count.saturating_add(1);

        let stationary = inner.parked || inner.charging;
        let mut frame = inner.simulator.step_with_parked(elapsed_ms, stationary);
        if inner.charging {
            const DEMO_CHARGE_CURRENT_MA: i32 = 5_000;
            frame.battery_current_milliamps = -DEMO_CHARGE_CURRENT_MA;
            frame.power_milliwatts = -i32::try_from(
                i64::from(frame.voltage_millivolts) * i64::from(DEMO_CHARGE_CURRENT_MA) / 1_000,
            )
            .unwrap_or(0);
        } else if !stationary && let Some(pwm) = frame.pwm_permille {
            let headroom = 1_000_u16.saturating_sub(pwm);
            let warn = alarm_headroom_permille > 0 && headroom <= alarm_headroom_permille;
            frame.warning_active = warn;
            frame.warning_message = warn.then(|| "Reduce acceleration".to_owned());
        }
        if inner.profile == DemoVehicleProfile::ElectricUnicycle {
            frame.trip_distance_mm = frame
                .trip_distance_mm
                .saturating_sub(inner.aero.trip_reset_offset_mm);
        }
        let in_dropout = inner.simulator.is_in_dropout(elapsed_ms);
        inner.latest_frame = frame.clone();

        // A telemetry dropout also silences settings/action replies: processing them would
        // ingest fresh protocol frames and refresh live values in the middle of the outage.
        if !in_dropout {
            process_pending_settings_and_actions(&self.session_state, &mut inner, monotonic_ms);
        }

        if in_dropout {
            let mut step = tick_session(&self.session_state, &inner.token, monotonic_ms);
            if let (Some(frame), Some(observed_at_ms)) = (
                inner.last_supplemented_frame.as_ref(),
                inner.last_supplemented_at_ms,
            ) {
                supplement_demo_power(&mut step, frame, observed_at_ms);
                if monotonic_ms.saturating_sub(observed_at_ms)
                    > RIDE_SESSION_STALE_AFTER.as_milliseconds()
                {
                    step.telemetry.power_flow = None;
                }
            }
            return step;
        }

        let mut step =
            ingest_telemetry_for_frame(&self.session_state, &inner, &frame, monotonic_ms, false);
        if step.result.error.is_none()
            && step.telemetry.speed_observed_at_ms
                == Some(MobileMonotonicMillisDto {
                    milliseconds: monotonic_ms,
                })
        {
            // Protocol frames can expose battery-current magnitude without reliable polarity,
            // and VESC frames do not carry a separately decoded power value. The simulator
            // owns both signed current and power, so supplement this successfully ingested demo
            // sample with the values from the same frame and observation time.
            supplement_demo_power(&mut step, &frame, monotonic_ms);
            inner.last_supplemented_frame = Some(frame.clone());
            inner.last_supplemented_at_ms = Some(monotonic_ms);
        }
        step
    }

    /// Schedules a telemetry dropout window covering `[start_ms, start_ms + duration_ms)`.
    pub fn inject_dropout(&self, start_ms: u64, duration_ms: u64) {
        self.lock_inner()
            .simulator
            .inject_dropout(start_ms, duration_ms);
    }

    /// Resets simulator state, peaks, dropouts, and reconnects a fresh fake session.
    pub fn reset(&self) {
        let mut inner = self.lock_inner();
        inner.simulator.reset();
        inner.parked = false;
        inner.charging = false;
        inner.step_count = 0;
        inner.last_monotonic_ms = inner.base_monotonic_ms;
        inner.latest_frame = cutout_core::sample_demo_telemetry(inner.profile, 0);
        inner.last_supplemented_frame = None;
        inner.last_supplemented_at_ms = None;
        inner.aero = AeroDemoState::default();
        inner.vesc_configs = VescConfigImages::default();
        inner.last_gyro_action_step = None;
        inner.trip_reset_handled = false;
        connect_fake_peripheral(&self.session_state, &mut inner);
    }

    /// Projects the rolling 10-second headroom trace ending at `now_ms` in demo elapsed time.
    #[must_use]
    pub fn headroom_trace(
        &self,
        now_ms: u64,
        stale_after_ms: u64,
        alarm_threshold_permille: u16,
    ) -> MobileHeadroomTraceProjectionDto {
        self.lock_inner()
            .simulator
            .project_headroom_trace(now_ms, stale_after_ms, alarm_threshold_permille)
            .into()
    }

    /// Returns accumulated live peaks for this demo session.
    #[must_use]
    pub fn session_peaks(&self) -> MobileRideSessionPeaksDto {
        self.lock_inner().simulator.session_peaks().into()
    }

    /// Returns the latest sampled telemetry frame.
    #[must_use]
    pub fn latest_frame(&self) -> MobileDemoTelemetryFrameDto {
        self.lock_inner().latest_frame.clone().into()
    }

    /// Returns the active user-configured VESC drivetrain draft, if applicable.
    #[must_use]
    pub fn drivetrain_draft(&self) -> Option<MobileVescDrivetrainDraft> {
        let token = self.lock_inner().token.clone();
        self.session_state.connection_vesc_drivetrain(token)
    }
}

impl MobileFakeDemoDevice {
    fn lock_inner(&self) -> std::sync::MutexGuard<'_, FakeDemoDeviceInner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn supplement_demo_power(
    step: &mut MobileDeviceSessionStepDto,
    frame: &DemoTelemetryFrame,
    observed_at_ms: u64,
) {
    let at = MobileMonotonicMillisDto {
        milliseconds: observed_at_ms,
    };
    let milliamps = frame.battery_current_milliamps;
    let value = match milliamps.cmp(&0) {
        std::cmp::Ordering::Greater => BatteryCurrent::CurrentOut {
            milliamps: milliamps.unsigned_abs(),
        },
        std::cmp::Ordering::Less => BatteryCurrent::CurrentIn {
            milliamps: milliamps.unsigned_abs(),
        },
        std::cmp::Ordering::Equal => BatteryCurrent::Zero,
    };
    step.telemetry.battery_current = Some(BatteryCurrentReading {
        value,
        source: MobileValueSourceDto::Reported,
        quality: MobileValueQualityDto::Known,
        verification: MobileVerificationStatusDto::Unverified,
    });
    step.telemetry.battery_current_observed_at_ms = Some(at);
    step.telemetry.power = Some(PowerReading {
        value: Power {
            value: i64::from(frame.power_milliwatts),
        },
        source: MobileValueSourceDto::Reported,
        quality: MobileValueQualityDto::Known,
        verification: MobileVerificationStatusDto::Unverified,
    });
    step.telemetry.power_domain = crate::MobilePowerMeasurementDomainDto::BatteryPack;
    step.telemetry.power_observed_at_ms = Some(at);
    step.telemetry.power_flow = Some(match milliamps.cmp(&0) {
        std::cmp::Ordering::Greater => PowerFlowDirection::Discharge,
        std::cmp::Ordering::Less if frame.speed_mm_per_s > 0 => PowerFlowDirection::Regeneration,
        std::cmp::Ordering::Less
            if step.telemetry.operating_state == crate::RideOperatingState::Charging =>
        {
            PowerFlowDirection::Charging
        }
        std::cmp::Ordering::Less => PowerFlowDirection::Unknown,
        std::cmp::Ordering::Equal => PowerFlowDirection::Zero,
    });
}

const fn platform_identifier_for(profile: DemoVehicleProfile) -> &'static str {
    match profile {
        DemoVehicleProfile::ElectricUnicycle => "demo-euc-134v",
        DemoVehicleProfile::VescBalanceBoard => "demo-vesc-float",
        DemoVehicleProfile::ElectricSkateboard => "demo-vesc-eskate",
        DemoVehicleProfile::ElectricScooter => "demo-vesc-scooter",
        DemoVehicleProfile::ElectricBike => "demo-ebike-fiido",
        DemoVehicleProfile::ElectricMotorcycle => "demo-vesc-emoto",
    }
}

fn connect_fake_peripheral(
    session_state: &CutoutSessionStateHandle,
    inner: &mut FakeDemoDeviceInner,
) {
    let platform_id = platform_identifier_for(inner.profile).to_owned();
    // Anchor the attempt (and its deadline) to the same monotonic domain as every step.
    let attempt = session_state.begin_connection_attempt(platform_id, inner.base_monotonic_ms);
    let Some(token) = attempt.token else {
        return;
    };
    inner.token = token.clone();
    session_state.connection_link_established(token.clone());

    let mut parked_frame = cutout_core::sample_demo_telemetry(inner.profile, 0);
    parked_frame.speed_mm_per_s = 0;
    parked_frame.pwm_permille = parked_frame.pwm_permille.map(|_| 0);
    parked_frame.battery_current_milliamps = 0;
    parked_frame.motor_current_milliamps = parked_frame.motor_current_milliamps.map(|_| 0);
    parked_frame.power_milliwatts = 0;
    parked_frame.warning_active = false;
    parked_frame.warning_message = None;

    connect_fake_profile(session_state, inner, token, &parked_frame);
}

fn connect_fake_profile(
    session_state: &CutoutSessionStateHandle,
    inner: &mut FakeDemoDeviceInner,
    token: MobileConnectionAttemptTokenDto,
    parked_frame: &DemoTelemetryFrame,
) {
    match inner.profile {
        DemoVehicleProfile::ElectricUnicycle => {
            connect_fake_euc(session_state, inner, &token, parked_frame);
        }
        DemoVehicleProfile::VescBalanceBoard => {
            connect_fake_balance_board(session_state, inner, token, parked_frame);
        }
        DemoVehicleProfile::ElectricSkateboard
        | DemoVehicleProfile::ElectricScooter
        | DemoVehicleProfile::ElectricMotorcycle => {
            connect_fake_vesc_road_vehicle(session_state, inner, token, parked_frame);
        }
        DemoVehicleProfile::ElectricBike => {
            connect_fake_bike(session_state, inner, token, parked_frame);
        }
    }
}

fn connect_fake_euc(
    session_state: &CutoutSessionStateHandle,
    inner: &mut FakeDemoDeviceInner,
    token: &MobileConnectionAttemptTokenDto,
    parked_frame: &DemoTelemetryFrame,
) {
    let intro = encode_veteran_frame(parked_frame, &inner.aero, 8, 0, true);
    let _ = session_state.observe_connection_notification(token.clone(), intro);
    let _ = session_state.resolve_device_session(token.clone(), false, 1);
    let _ = session_state.ingest_device_session(token.clone(), link_up_input(1));
    let _ = ingest_telemetry_for_frame(
        session_state,
        inner,
        parked_frame,
        inner.base_monotonic_ms,
        true,
    );
}

fn connect_fake_balance_board(
    session_state: &CutoutSessionStateHandle,
    inner: &mut FakeDemoDeviceInner,
    token: MobileConnectionAttemptTokenDto,
    parked_frame: &DemoTelemetryFrame,
) {
    let fw_info = encode_vesc_fw_info(7, 0, 0);
    let _ = session_state.observe_connection_notification(token.clone(), fw_info.clone());
    let _ = session_state.resolve_device_session(token.clone(), false, 1);
    let _ = session_state.ingest_device_session(token.clone(), link_up_input(1));
    let _ = session_state.ingest_device_session(token.clone(), vesc_notification(2, fw_info));
    let _ = session_state.ingest_device_session(
        token.clone(),
        vesc_notification(3, encode_refloat_info("Refloat", [1, 3, 0])),
    );
    let _ = session_state.ingest_device_session(
        token.clone(),
        vesc_notification(4, encode_vesc_values(parked_frame, true, true)),
    );
    let _ = session_state.ingest_device_session(
        token.clone(),
        vesc_notification(5, encode_refloat_config(&inner.vesc_configs.refloat)),
    );
    let _ = session_state.ingest_device_session(
        token.clone(),
        vesc_notification(6, encode_vesc_motor_config(&inner.vesc_configs.motor)),
    );
    let _ = session_state.ingest_device_session(
        token.clone(),
        vesc_notification(7, encode_vesc_app_config(&inner.vesc_configs.app)),
    );
    let _ = session_state.ingest_device_session(
        token,
        vesc_notification(
            inner.base_monotonic_ms,
            encode_refloat_all_data(parked_frame, true, false),
        ),
    );
}

fn connect_fake_vesc_road_vehicle(
    session_state: &CutoutSessionStateHandle,
    inner: &mut FakeDemoDeviceInner,
    token: MobileConnectionAttemptTokenDto,
    parked_frame: &DemoTelemetryFrame,
) {
    let fw_info = encode_vesc_fw_info(7, 0, 0);
    let _ = session_state.observe_connection_notification(token.clone(), fw_info.clone());
    let _ = session_state.resolve_device_session(token.clone(), false, 1);
    let Some(link_step) = session_state.ingest_device_session(token.clone(), link_up_input(1))
    else {
        return;
    };
    if let Some(query) = link_step
        .result
        .outputs
        .into_iter()
        .find_map(|output| output.application_query)
    {
        let _ = session_state.mark_application_query_transport(
            token.clone(),
            query.query_id,
            0,
            1,
            crate::MobileApplicationQueryTransportStatusDto::Submitted,
            1,
        );
    }
    let _ = session_state.ingest_device_session(token.clone(), tick_input(3_000));
    let kind = MobileVehicleKindDto::from(inner.profile.vehicle_kind());
    let _ = session_state.select_connection_vehicle_kind(token.clone(), kind, 3_001);
    let draft = default_drivetrain_for(inner.profile);
    let _ = session_state.save_connection_vesc_drivetrain(token.clone(), draft, 3_002);
    let _ = session_state.ingest_device_session(token.clone(), vesc_notification(3_003, fw_info));
    let include_duty = inner.profile != DemoVehicleProfile::ElectricSkateboard;
    let _ = session_state.ingest_device_session(
        token.clone(),
        vesc_notification(3_004, encode_vesc_values(parked_frame, include_duty, true)),
    );
    let _ = session_state.ingest_device_session(
        token.clone(),
        vesc_notification(3_005, encode_vesc_motor_config(&inner.vesc_configs.motor)),
    );
    let _ = session_state.ingest_device_session(
        token,
        vesc_notification(
            inner.base_monotonic_ms,
            encode_vesc_app_config(&inner.vesc_configs.app),
        ),
    );
}

fn connect_fake_bike(
    session_state: &CutoutSessionStateHandle,
    inner: &mut FakeDemoDeviceInner,
    token: MobileConnectionAttemptTokenDto,
    parked_frame: &DemoTelemetryFrame,
) {
    let gatt = vec![MobileGattFingerprintDto {
        service: FIIDO_ADULT_SERVICE.to_vec(),
        characteristic: FIIDO_ADULT_NOTIFY.to_vec(),
        roles: vec![MobileGattRoleDto::Notify],
        verification: MobileVerificationStatusDto::SourceVerified,
    }];
    let _ = session_state.observe_connection_gatt(token.clone(), gatt);
    let battery_frame = encode_fiido_battery(parked_frame);
    let speed_frame = encode_fiido_speed(parked_frame, true);
    let _ = session_state.observe_connection_notification_on_channel(
        token.clone(),
        FIIDO_ADULT_NOTIFY.to_vec(),
        FIIDO_ADULT_SERVICE.to_vec(),
        battery_frame.clone(),
    );
    let _ = session_state.resolve_device_session(token.clone(), false, 1);
    let _ = session_state.ingest_device_session(token.clone(), link_up_input(1));
    let _ =
        session_state.ingest_device_session(token.clone(), fiido_notification(2, battery_frame));
    let _ = session_state.ingest_device_session(
        token,
        fiido_notification(inner.base_monotonic_ms, speed_frame),
    );
}

fn default_drivetrain_for(profile: DemoVehicleProfile) -> MobileVescDrivetrainDraft {
    match profile {
        DemoVehicleProfile::ElectricSkateboard => MobileVescDrivetrainDraft {
            wheel_diameter_mm: "90".to_owned(),
            motor_pole_pairs: "7".to_owned(),
            motor_to_wheel_ratio: "2.5".to_owned(),
        },
        DemoVehicleProfile::ElectricScooter => MobileVescDrivetrainDraft {
            wheel_diameter_mm: "254".to_owned(),
            motor_pole_pairs: "15".to_owned(),
            motor_to_wheel_ratio: "1.0".to_owned(),
        },
        DemoVehicleProfile::ElectricMotorcycle => MobileVescDrivetrainDraft {
            wheel_diameter_mm: "480".to_owned(),
            motor_pole_pairs: "5".to_owned(),
            motor_to_wheel_ratio: "4.5".to_owned(),
        },
        DemoVehicleProfile::ElectricUnicycle
        | DemoVehicleProfile::VescBalanceBoard
        | DemoVehicleProfile::ElectricBike => MobileVescDrivetrainDraft {
            wheel_diameter_mm: "280".to_owned(),
            motor_pole_pairs: "15".to_owned(),
            motor_to_wheel_ratio: "1.0".to_owned(),
        },
    }
}

fn process_pending_settings_and_actions(
    session_state: &CutoutSessionStateHandle,
    inner: &mut FakeDemoDeviceInner,
    monotonic_ms: u64,
) {
    let settings = session_state.settings();
    let pending: Vec<_> = settings
        .settings
        .into_iter()
        .filter(|setting| setting.status == MobileSettingStatusDto::WaitingForConfirmation)
        .filter_map(|setting| {
            let requested = setting.requested?;
            let request_id = setting.request_id?;
            Some((setting.id, requested, request_id, setting.transport))
        })
        .collect();

    for (id, requested, request_id, transport) in pending {
        match inner.profile {
            DemoVehicleProfile::ElectricUnicycle => {
                if matches_accepted_or_queued(transport) {
                    let _ = session_state.mark_setting_transport(
                        inner.token.clone(),
                        id,
                        request_id,
                        MobileSettingTransportStatusDto::Submitted,
                        monotonic_ms,
                    );
                }
                inner.aero.apply_setting(id, requested);
                // Emit Aero settings page 8 (and page 2 when lateral tilt changed) immediately for readback.
                let selector = if id == MobileSettingIdDto::LateralTiltLimit {
                    2
                } else {
                    8
                };
                let frame = encode_veteran_frame(
                    &inner.latest_frame,
                    &inner.aero,
                    selector,
                    inner.step_count,
                    inner.parked,
                );
                let _ = session_state.ingest_device_session(
                    inner.token.clone(),
                    veteran_notification(monotonic_ms, frame),
                );
            }
            DemoVehicleProfile::VescBalanceBoard
            | DemoVehicleProfile::ElectricSkateboard
            | DemoVehicleProfile::ElectricScooter
            | DemoVehicleProfile::ElectricMotorcycle => {
                process_vesc_setting_handshake(
                    session_state,
                    inner,
                    id,
                    request_id,
                    transport,
                    monotonic_ms,
                );
            }
            DemoVehicleProfile::ElectricBike => {}
        }
    }

    if inner.profile == DemoVehicleProfile::ElectricUnicycle {
        process_pending_euc_actions(session_state, inner, monotonic_ms);
    }
}

fn process_pending_euc_actions(
    session_state: &CutoutSessionStateHandle,
    inner: &mut FakeDemoDeviceInner,
    monotonic_ms: u64,
) {
    let actions = session_state.actions_snapshot();
    for action in actions.actions {
        match action.id {
            MobileDeviceActionIdDto::ResetTripMeter => {
                if action.status == crate::MobileDeviceActionStatusDto::SentWithoutConfirmation {
                    // The reported trip already had the previous offset removed, so add it
                    // back to recover the raw counter before storing the new baseline.
                    // Apply once: the protocol has no completion acknowledgement, so a
                    // second request is indistinguishable while the status stays
                    // SentWithoutConfirmation and must not keep moving the baseline.
                    if !inner.trip_reset_handled {
                        let raw_trip_mm = inner
                            .latest_frame
                            .trip_distance_mm
                            .saturating_add(inner.aero.trip_reset_offset_mm);
                        inner.aero.trip_reset_offset_mm = raw_trip_mm;
                        inner.latest_frame.trip_distance_mm = 0;
                        inner.trip_reset_handled = true;
                    }
                } else {
                    inner.trip_reset_handled = false;
                }
            }
            MobileDeviceActionIdDto::GyroCalibration => {
                if action.requested_step != inner.last_gyro_action_step {
                    inner.last_gyro_action_step = action.requested_step;
                    inner.aero.gyro_calibration_state = match action.requested_step {
                        Some(MobileDeviceActionStepDto::PrepareGyroCalibration) => 2,
                        Some(MobileDeviceActionStepDto::StartGyroCalibration) => 0,
                        _ => inner.aero.gyro_calibration_state,
                    };
                    let frame = encode_veteran_frame(
                        &inner.latest_frame,
                        &inner.aero,
                        8,
                        inner.step_count,
                        inner.parked || inner.charging,
                    );
                    let _ = session_state.ingest_device_session(
                        inner.token.clone(),
                        veteran_notification(monotonic_ms, frame),
                    );
                }
            }
            MobileDeviceActionIdDto::Horn => {}
        }
    }
}

fn process_vesc_setting_handshake(
    session_state: &CutoutSessionStateHandle,
    inner: &mut FakeDemoDeviceInner,
    id: MobileSettingIdDto,
    request_id: u64,
    transport: Option<MobileSettingTransportStatusDto>,
    monotonic_ms: u64,
) {
    let domain = vesc_setting_domain(id);
    if matches_accepted_or_queued(transport) {
        let _ = session_state.mark_setting_transport(
            inner.token.clone(),
            id,
            request_id,
            MobileSettingTransportStatusDto::Submitted,
            monotonic_ms,
        );
    }
    let preflight = encode_vesc_config_reply(domain, &inner.vesc_configs);
    let Some(preflight_step) = session_state.ingest_device_session(
        inner.token.clone(),
        vesc_notification(monotonic_ms, preflight),
    ) else {
        return;
    };

    for output in &preflight_step.result.outputs {
        if output.kind == MobileSessionOutputKindDto::Write
            && let Some(payload) = vesc_frame_payload(&output.bytes)
        {
            match payload.first().copied() {
                // COMM_SET_CUSTOM_CONFIG = 95, slot index = 0
                Some(95) if payload.get(1) == Some(&0) => {
                    if let Some(updated) = payload.get(2..) {
                        inner.vesc_configs.refloat = updated.to_vec();
                    }
                }
                // COMM_SET_MCCONF = 13
                Some(13) => {
                    if let Some(updated) = payload.get(1..) {
                        inner.vesc_configs.motor = updated.to_vec();
                    }
                }
                // COMM_SET_APPCONF = 16
                Some(16) => {
                    if let Some(updated) = payload.get(1..) {
                        inner.vesc_configs.app = updated.to_vec();
                    }
                }
                _ => {}
            }
        }
    }

    // Advance both the queued write frame and the queued verification readback frame.
    let _ = session_state.mark_setting_transport(
        inner.token.clone(),
        id,
        request_id,
        MobileSettingTransportStatusDto::Submitted,
        monotonic_ms,
    );
    let _ = session_state.mark_setting_transport(
        inner.token.clone(),
        id,
        request_id,
        MobileSettingTransportStatusDto::Submitted,
        monotonic_ms,
    );

    let verification = encode_vesc_config_reply(domain, &inner.vesc_configs);
    let _ = session_state.ingest_device_session(
        inner.token.clone(),
        vesc_notification(monotonic_ms, verification),
    );
}

fn matches_accepted_or_queued(transport: Option<MobileSettingTransportStatusDto>) -> bool {
    transport.is_some_and(|status| {
        status == MobileSettingTransportStatusDto::Accepted
            || status == MobileSettingTransportStatusDto::Queued
    })
}

#[derive(Clone, Copy)]
enum VescSettingDomain {
    Refloat,
    Motor,
    App,
}

fn vesc_setting_domain(id: MobileSettingIdDto) -> VescSettingDomain {
    let core_id: cutout_core::SettingId = id.into();
    match core_id {
        cutout_core::SettingId::MotorDriveCurrentLimit
        | cutout_core::SettingId::MotorBrakingCurrentLimit
        | cutout_core::SettingId::BatteryCurrentOutLimit
        | cutout_core::SettingId::BatteryCurrentInLimit
        | cutout_core::SettingId::AbsoluteMotorCurrentLimit
        | cutout_core::SettingId::InputVoltageMinimum
        | cutout_core::SettingId::InputVoltageMaximum
        | cutout_core::SettingId::BatteryCutbackStart
        | cutout_core::SettingId::BatteryCutbackEnd
        | cutout_core::SettingId::RegenerativeBatteryCutbackStart
        | cutout_core::SettingId::RegenerativeBatteryCutbackEnd
        | cutout_core::SettingId::FetTemperatureCutbackStart
        | cutout_core::SettingId::FetTemperatureCutbackEnd
        | cutout_core::SettingId::MotorTemperatureCutbackStart
        | cutout_core::SettingId::MotorTemperatureCutbackEnd
        | cutout_core::SettingId::MotorPowerOutLimit
        | cutout_core::SettingId::RegenerativeMotorPowerLimit
        | cutout_core::SettingId::MotorDriveCurrentLimitScale
        | cutout_core::SettingId::MotorBrakingCurrentLimitScale
        | cutout_core::SettingId::MotorPoleCount
        | cutout_core::SettingId::MotorGearRatio
        | cutout_core::SettingId::WheelDiameter
        | cutout_core::SettingId::BatteryChemistry
        | cutout_core::SettingId::BatterySeriesCellCount
        | cutout_core::SettingId::BatteryCapacity
        | cutout_core::SettingId::BmsType
        | cutout_core::SettingId::BmsLimitMode
        | cutout_core::SettingId::BmsTemperatureLimitingEnabled
        | cutout_core::SettingId::BmsSocLimitingEnabled
        | cutout_core::SettingId::BmsMinimumCellVoltageLimitingEnabled
        | cutout_core::SettingId::BmsMaximumCellVoltageLimitingEnabled
        | cutout_core::SettingId::BmsTemperatureLimitStart
        | cutout_core::SettingId::BmsTemperatureLimitEnd
        | cutout_core::SettingId::BmsSocLimitStart
        | cutout_core::SettingId::BmsSocLimitEnd
        | cutout_core::SettingId::BmsCellMinimumVoltageLimitStart
        | cutout_core::SettingId::BmsCellMinimumVoltageLimitEnd
        | cutout_core::SettingId::BmsCellMaximumVoltageLimitStart
        | cutout_core::SettingId::BmsCellMaximumVoltageLimitEnd
        | cutout_core::SettingId::BmsCanForwardMode => VescSettingDomain::Motor,
        cutout_core::SettingId::ControllerId
        | cutout_core::SettingId::CommandTimeout
        | cutout_core::SettingId::CommandTimeoutBrakeCurrent
        | cutout_core::SettingId::CanStatusRate1
        | cutout_core::SettingId::CanStatusRate2
        | cutout_core::SettingId::CanBaudRate
        | cutout_core::SettingId::CanMode
        | cutout_core::SettingId::ApplicationToUse
        | cutout_core::SettingId::KillSwitchMode
        | cutout_core::SettingId::PpmControlMode
        | cutout_core::SettingId::PpmHysteresis
        | cutout_core::SettingId::PpmPulseStart
        | cutout_core::SettingId::PpmPulseEnd
        | cutout_core::SettingId::PpmPulseCenter
        | cutout_core::SettingId::PpmSafeStart
        | cutout_core::SettingId::PpmRampTimePositive
        | cutout_core::SettingId::PpmRampTimeNegative
        | cutout_core::SettingId::AdcControlMode
        | cutout_core::SettingId::AdcHysteresis
        | cutout_core::SettingId::AdcVoltageStart
        | cutout_core::SettingId::AdcVoltageEnd
        | cutout_core::SettingId::AdcVoltageMinimum
        | cutout_core::SettingId::AdcVoltageMaximum
        | cutout_core::SettingId::AdcSafeStart
        | cutout_core::SettingId::AdcRampTimePositive
        | cutout_core::SettingId::AdcRampTimeNegative
        | cutout_core::SettingId::NunchukControlMode
        | cutout_core::SettingId::NunchukHysteresis
        | cutout_core::SettingId::NunchukRampTimePositive
        | cutout_core::SettingId::NunchukRampTimeNegative
        | cutout_core::SettingId::ImuType
        | cutout_core::SettingId::ImuMode
        | cutout_core::SettingId::ImuFilter
        | cutout_core::SettingId::ImuSampleRate
        | cutout_core::SettingId::ImuUseMagnetometer => VescSettingDomain::App,
        _ => VescSettingDomain::Refloat,
    }
}

fn encode_vesc_config_reply(domain: VescSettingDomain, configs: &VescConfigImages) -> Vec<u8> {
    match domain {
        VescSettingDomain::Refloat => encode_refloat_config(&configs.refloat),
        VescSettingDomain::Motor => encode_vesc_motor_config(&configs.motor),
        VescSettingDomain::App => encode_vesc_app_config(&configs.app),
    }
}

fn ingest_telemetry_for_frame(
    session_state: &CutoutSessionStateHandle,
    inner: &FakeDemoDeviceInner,
    frame: &DemoTelemetryFrame,
    monotonic_ms: u64,
    emit_all_bms_pages: bool,
) -> MobileDeviceSessionStepDto {
    match inner.profile {
        DemoVehicleProfile::ElectricUnicycle => {
            if emit_all_bms_pages {
                for selector in [0_u8, 3, 1, 2, 5] {
                    let bytes =
                        encode_veteran_frame(frame, &inner.aero, selector, inner.step_count, true);
                    let _ = session_state.ingest_device_session(
                        inner.token.clone(),
                        veteran_notification(monotonic_ms, bytes),
                    );
                }
                let settings_bytes =
                    encode_veteran_frame(frame, &inner.aero, 8, inner.step_count, true);
                session_state
                    .ingest_device_session(
                        inner.token.clone(),
                        veteran_notification(monotonic_ms, settings_bytes),
                    )
                    .unwrap_or_else(|| tick_session(session_state, &inner.token, monotonic_ms))
            } else {
                // Rotate BMS / Aero settings pages across steps while updating full telemetry on every step.
                let selector = match inner.step_count.saturating_sub(1) % 6 {
                    0 => 0,
                    1 => 1,
                    2 => 2,
                    3 => 5,
                    4 => 3,
                    _ => 8,
                };
                let bytes = encode_veteran_frame(
                    frame,
                    &inner.aero,
                    selector,
                    inner.step_count,
                    inner.parked,
                );
                session_state
                    .ingest_device_session(
                        inner.token.clone(),
                        veteran_notification(monotonic_ms, bytes),
                    )
                    .unwrap_or_else(|| tick_session(session_state, &inner.token, monotonic_ms))
            }
        }
        DemoVehicleProfile::VescBalanceBoard => {
            let bytes = encode_refloat_all_data(frame, inner.parked, inner.charging);
            session_state
                .ingest_device_session(inner.token.clone(), vesc_notification(monotonic_ms, bytes))
                .unwrap_or_else(|| tick_session(session_state, &inner.token, monotonic_ms))
        }
        DemoVehicleProfile::ElectricSkateboard
        | DemoVehicleProfile::ElectricScooter
        | DemoVehicleProfile::ElectricMotorcycle => {
            let include_duty = inner.profile != DemoVehicleProfile::ElectricSkateboard;
            let bytes = encode_vesc_values(frame, include_duty, inner.parked);
            session_state
                .ingest_device_session(inner.token.clone(), vesc_notification(monotonic_ms, bytes))
                .unwrap_or_else(|| tick_session(session_state, &inner.token, monotonic_ms))
        }
        DemoVehicleProfile::ElectricBike => {
            let battery_bytes = encode_fiido_battery(frame);
            let _ = session_state.ingest_device_session(
                inner.token.clone(),
                fiido_notification(monotonic_ms, battery_bytes),
            );
            let speed_bytes = encode_fiido_speed(frame, inner.parked);
            session_state
                .ingest_device_session(
                    inner.token.clone(),
                    fiido_notification(monotonic_ms, speed_bytes),
                )
                .unwrap_or_else(|| tick_session(session_state, &inner.token, monotonic_ms))
        }
    }
}

fn tick_session(
    session_state: &CutoutSessionStateHandle,
    token: &MobileConnectionAttemptTokenDto,
    monotonic_ms: u64,
) -> MobileDeviceSessionStepDto {
    session_state
        .ingest_device_session(token.clone(), tick_input(monotonic_ms))
        .unwrap_or_else(|| MobileDeviceSessionStepDto {
            session: session_state.device_session_snapshot(),
            result: crate::MobileSessionStepResultDto {
                outputs: Vec::new(),
                error: None,
            },
            telemetry: cutout_core::TelemetrySnapshot::default().into(),
            diagnostics: cutout_core::ParserDiagnostics::default().into(),
            capture_notification_evidence:
                crate::MobileCaptureNotificationEvidenceDto::Unclassified,
        })
}

fn link_up_input(monotonic_ms: u64) -> MobileSessionInputDto {
    MobileSessionInputDto {
        service: Vec::new(),
        kind: MobileSessionInputKindDto::LinkUp,
        monotonic_ms: MobileMonotonicMillisDto {
            milliseconds: monotonic_ms,
        },
        max_write_len: None,
        channel: Vec::new(),
        bytes: Vec::new(),
    }
}

fn tick_input(monotonic_ms: u64) -> MobileSessionInputDto {
    MobileSessionInputDto {
        service: Vec::new(),
        kind: MobileSessionInputKindDto::Tick,
        monotonic_ms: MobileMonotonicMillisDto {
            milliseconds: monotonic_ms,
        },
        max_write_len: None,
        channel: Vec::new(),
        bytes: Vec::new(),
    }
}

fn veteran_notification(monotonic_ms: u64, bytes: Vec<u8>) -> MobileSessionInputDto {
    MobileSessionInputDto {
        service: Vec::new(),
        kind: MobileSessionInputKindDto::Notification,
        monotonic_ms: MobileMonotonicMillisDto {
            milliseconds: monotonic_ms,
        },
        max_write_len: None,
        channel: VETERAN_DATA_CHANNEL.as_bytes().to_vec(),
        bytes,
    }
}

fn vesc_notification(monotonic_ms: u64, bytes: Vec<u8>) -> MobileSessionInputDto {
    MobileSessionInputDto {
        service: Vec::new(),
        kind: MobileSessionInputKindDto::Notification,
        monotonic_ms: MobileMonotonicMillisDto {
            milliseconds: monotonic_ms,
        },
        max_write_len: None,
        channel: VESC_NOTIFY_CHANNEL.as_bytes().to_vec(),
        bytes,
    }
}

fn fiido_notification(monotonic_ms: u64, bytes: Vec<u8>) -> MobileSessionInputDto {
    MobileSessionInputDto {
        service: FIIDO_ADULT_SERVICE.to_vec(),
        kind: MobileSessionInputKindDto::Notification,
        monotonic_ms: MobileMonotonicMillisDto {
            milliseconds: monotonic_ms,
        },
        max_write_len: None,
        channel: FIIDO_ADULT_NOTIFY.to_vec(),
        bytes,
    }
}

fn encode_veteran_frame(
    frame: &DemoTelemetryFrame,
    aero: &AeroDemoState,
    selector: u8,
    step_count: u64,
    parked: bool,
) -> Vec<u8> {
    let mut bytes = vec![0_u8; 88];
    bytes[..4].copy_from_slice(&[0xdc, 0x5a, 0x5c, 84]);

    let centivolts = u16::try_from(frame.voltage_millivolts / 10).unwrap_or(u16::MAX);
    bytes[4..6].copy_from_slice(&centivolts.to_be_bytes());

    let speed_deci_kmh = if parked {
        0_i16
    } else {
        i16::try_from((i64::from(frame.speed_mm_per_s) * 36) / 1_000).unwrap_or(0)
    };
    bytes[6..8].copy_from_slice(&speed_deci_kmh.to_be_bytes());

    let trip_m = u32::try_from(frame.trip_distance_mm / 1_000).unwrap_or(u32::MAX);
    bytes[8..12].copy_from_slice(&veteran_swapped_u32_bytes(trip_m));

    let total_m = u32::try_from(frame.odometer_mm / 1_000).unwrap_or(u32::MAX);
    bytes[12..16].copy_from_slice(&veteran_swapped_u32_bytes(total_m));

    let centiamps = i16::try_from(frame.battery_current_milliamps / 10).unwrap_or(0);
    bytes[16..18].copy_from_slice(&centiamps.to_be_bytes());

    let centicelsius = i16::try_from(frame.temperature_millicelsius / 10).unwrap_or(0);
    bytes[18..20].copy_from_slice(&centicelsius.to_be_bytes());

    bytes[20..22].copy_from_slice(&600_u16.to_be_bytes());
    bytes[22..24].copy_from_slice(&0_u16.to_be_bytes());
    bytes[24..26].copy_from_slice(&(u16::from(aero.alarm_speed_kmh) * 10).to_be_bytes());
    bytes[26..28].copy_from_slice(&(u16::from(aero.tiltback_speed_kmh) * 10).to_be_bytes());
    bytes[28..30].copy_from_slice(&AERO_MODEL_ID_WORD.to_be_bytes());
    bytes[30..32].copy_from_slice(&aero.pedal_mode.to_be_bytes());

    let pitch_centi_deg = i16::try_from(frame.pitch_millidegrees.unwrap_or(0) / 10).unwrap_or(0);
    bytes[32..34].copy_from_slice(&pitch_centi_deg.to_be_bytes());

    let pwm_decipermille = if parked {
        0_u16
    } else {
        frame.pwm_permille.unwrap_or(0).saturating_mul(10)
    };
    bytes[34..36].copy_from_slice(&pwm_decipermille.to_be_bytes());

    bytes[46] = selector;
    match selector {
        0 | 4 => {
            let pack0 = centiamps / 2;
            let pack1 = centiamps - pack0;
            bytes[69..71].copy_from_slice(&pack0.to_be_bytes());
            bytes[71..73].copy_from_slice(&pack1.to_be_bytes());
        }
        1 | 2 | 5 | 6 => {
            if selector == 2 {
                bytes[47] = aero.lateral_tilt_limit;
            }
            let base_cell_mv =
                u16::try_from((frame.voltage_millivolts / 32).clamp(3_000, 4_250)).unwrap_or(4_050);
            for cell in 0..15_usize {
                let jitter =
                    u16::try_from(((cell + usize::try_from(step_count % 5).unwrap_or(0)) % 5) * 4)
                        .unwrap_or(0);
                let mv = base_cell_mv.saturating_add(jitter);
                let start = 53 + cell * 2;
                bytes[start..start + 2].copy_from_slice(&mv.to_be_bytes());
            }
        }
        3 | 7 => {
            let base_cc = centicelsius;
            for sensor in 0..6_usize {
                let delta = i16::try_from(sensor * 40).unwrap_or(0);
                let temp = base_cc.saturating_sub(delta);
                let start = 47 + sensor * 2;
                bytes[start..start + 2].copy_from_slice(&temp.to_be_bytes());
            }
        }
        8 => {
            bytes[50] = aero.pedal_hardness;
            bytes[53] = aero.pwm_wire_percent;
            bytes[55] = aero.display_backlight;
            bytes[56] = aero.gyro_calibration_state;
            bytes[57] = aero.transport_mode;
            bytes[58] = aero.wheel_units;
            bytes[59] = aero.voltage_correction_tenths.to_ne_bytes()[0];
            bytes[60] = aero.low_battery_mode;
            bytes[61] = aero.high_speed_mode;
            bytes[63] = aero.beeper_volume;
            bytes[64] = aero.max_charge_voltage_raw;
            bytes[65] = aero.brake_overpressure_alarm;
            bytes[66] = aero.dynamic_assist;
            bytes[68] = aero.pedal_dip_compensation;
        }
        _ => {}
    }

    let crc = cutout_protocols::crc32_ieee(&bytes[..84]);
    bytes[84..88].copy_from_slice(&crc.to_be_bytes());
    bytes
}

const fn veteran_swapped_u32_bytes(value: u32) -> [u8; 4] {
    let [b0, b1, b2, b3] = value.to_be_bytes();
    [b2, b3, b0, b1]
}

fn encode_vesc_fw_info(major: u8, minor: u8, test_version: u8) -> Vec<u8> {
    let mut payload = vec![157, major, minor, test_version];
    payload.extend_from_slice(b"abc123\0userhash\0");
    encode_vesc_frame(&payload)
}

fn encode_refloat_info(package: &str, version: [u8; 3]) -> Vec<u8> {
    let mut payload = vec![36, 101, 0, 2, 0];
    let mut name = [0_u8; 20];
    let len = package.len().min(name.len());
    name[..len].copy_from_slice(&package.as_bytes()[..len]);
    payload.extend_from_slice(&name);
    payload.extend_from_slice(&version);
    payload.extend_from_slice(&[0; 20]);
    payload.extend_from_slice(&0_u32.to_be_bytes());
    payload.extend_from_slice(&1_000_u32.to_be_bytes());
    payload.extend_from_slice(&0_u32.to_be_bytes());
    payload.push(0);
    encode_vesc_frame(&payload)
}

fn encode_refloat_config(config: &[u8]) -> Vec<u8> {
    let mut payload = Vec::with_capacity(2 + config.len());
    payload.extend_from_slice(&[93, 0]);
    payload.extend_from_slice(config);
    encode_vesc_frame(&payload)
}

fn encode_vesc_motor_config(config: &[u8]) -> Vec<u8> {
    let mut payload = Vec::with_capacity(1 + config.len());
    payload.push(14);
    payload.extend_from_slice(config);
    encode_vesc_frame(&payload)
}

fn encode_vesc_app_config(config: &[u8]) -> Vec<u8> {
    let mut payload = Vec::with_capacity(1 + config.len());
    payload.push(17);
    payload.extend_from_slice(config);
    encode_vesc_frame(&payload)
}

fn encode_vesc_values(frame: &DemoTelemetryFrame, include_duty: bool, parked: bool) -> Vec<u8> {
    // COMM_GET_VALUES_SELECTIVE (50) with explicit field mask:
    // TEMP_MOSFET (0), TEMP_MOTOR (1), AVG_CURRENT_MOTOR (2), AVG_CURRENT_INPUT (3),
    // optional DUTY_CYCLE (6), RPM (7), VOLTAGE_IN (8), CONTROLLER_ID (17).
    let mut mask: u32 = (1 << 0) | (1 << 1) | (1 << 2) | (1 << 3) | (1 << 7) | (1 << 8) | (1 << 17);
    if include_duty {
        mask |= 1 << 6;
    }

    let mut payload = Vec::with_capacity(32);
    payload.push(50);
    payload.extend_from_slice(&mask.to_be_bytes());

    let temp_mosfet = i16::try_from(frame.temperature_millicelsius / 100).unwrap_or(350);
    let temp_motor = temp_mosfet.saturating_add(40);
    let motor_ma = if parked {
        0
    } else {
        frame
            .motor_current_milliamps
            .unwrap_or(frame.battery_current_milliamps)
    };
    let input_ma = if parked {
        0
    } else {
        frame.battery_current_milliamps
    };
    let avg_current_motor = motor_ma / 10;
    let avg_current_input = input_ma / 10;

    payload.extend_from_slice(&temp_mosfet.to_be_bytes());
    payload.extend_from_slice(&temp_motor.to_be_bytes());
    payload.extend_from_slice(&avg_current_motor.to_be_bytes());
    payload.extend_from_slice(&avg_current_input.to_be_bytes());

    if include_duty {
        let duty = if parked {
            0_i16
        } else {
            i16::try_from(frame.pwm_permille.unwrap_or(0)).unwrap_or(0)
        };
        payload.extend_from_slice(&duty.to_be_bytes());
    }

    let erpm = if parked { 0_i32 } else { erpm_for_frame(frame) };
    payload.extend_from_slice(&erpm.to_be_bytes());

    let deci_volts = i16::try_from(frame.voltage_millivolts / 100).unwrap_or(0);
    payload.extend_from_slice(&deci_volts.to_be_bytes());
    payload.push(VESC_CONTROLLER_ID);

    encode_vesc_frame(&payload)
}

fn erpm_for_frame(frame: &DemoTelemetryFrame) -> i32 {
    let (circumference_mm, pole_pairs, ratio_milli) = match frame.profile {
        DemoVehicleProfile::ElectricSkateboard => (283_i64, 7_i64, 2_500_i64),
        DemoVehicleProfile::ElectricScooter => (798_i64, 15_i64, 1_000_i64),
        DemoVehicleProfile::ElectricMotorcycle => (1_508_i64, 5_i64, 4_500_i64),
        _ => (880_i64, 15_i64, 1_000_i64),
    };
    let numerator = i64::from(frame.speed_mm_per_s) * pole_pairs * ratio_milli * 60;
    let denominator = circumference_mm * 1_000;
    i32::try_from(numerator / denominator.max(1)).unwrap_or(0)
}

fn encode_refloat_all_data(frame: &DemoTelemetryFrame, parked: bool, charging: bool) -> Vec<u8> {
    let stationary = parked || charging;
    let mut payload = Vec::with_capacity(64);
    payload.extend_from_slice(&[36, 101, 10, 3]);

    let pitch_deci = i16::try_from(frame.pitch_millidegrees.unwrap_or(0) / 100).unwrap_or(0);
    let roll_deci = i16::try_from(frame.roll_millidegrees.unwrap_or(0) / 100).unwrap_or(0);

    payload.extend_from_slice(&0_i16.to_be_bytes()); // balance_current
    payload.extend_from_slice(&pitch_deci.to_be_bytes()); // balance_pitch
    payload.extend_from_slice(&roll_deci.to_be_bytes()); // roll

    let state_compat: u8 = if charging {
        14
    } else if parked {
        15
    } else {
        2
    };
    let sat_compat = u8::from(!stationary && frame.warning_active);
    payload.push((sat_compat << 4) | (state_compat & 0x0f));

    let switch_compat: u8 = if stationary { 0 } else { 2 };
    payload.push(switch_compat);
    payload.push(if stationary { 0 } else { 125 }); // adc_left (2.50 V on the 3.30 V scale)
    payload.push(if stationary { 0 } else { 140 }); // adc_right (2.80 V on the 3.30 V scale)
    payload.extend_from_slice(&[0; 6]); // setpoints
    payload.extend_from_slice(&pitch_deci.to_be_bytes()); // pitch
    payload.push(0); // booster

    let deci_volts = i16::try_from(frame.voltage_millivolts / 100).unwrap_or(0);
    let deci_mps = if stationary {
        0_i16
    } else {
        i16::try_from(frame.speed_mm_per_s / 100).unwrap_or(0)
    };
    let motor_deci_amps = if stationary {
        0_i16
    } else {
        i16::try_from(frame.motor_current_milliamps.unwrap_or(0) / 100).unwrap_or(0)
    };
    let batt_deci_amps = if charging {
        i16::try_from(frame.battery_current_milliamps / 100).unwrap_or(-50)
    } else if parked {
        0_i16
    } else {
        i16::try_from(frame.battery_current_milliamps / 100).unwrap_or(0)
    };
    let duty_raw = if stationary {
        128_u8
    } else {
        let duty_pct = i16::try_from(frame.pwm_permille.unwrap_or(0) / 10).unwrap_or(0);
        u8::try_from((duty_pct + 128).clamp(0, 255)).unwrap_or(128)
    };

    payload.extend_from_slice(&deci_volts.to_be_bytes());
    payload.extend_from_slice(&0_i16.to_be_bytes()); // erpm
    payload.extend_from_slice(&deci_mps.to_be_bytes());
    payload.extend_from_slice(&motor_deci_amps.to_be_bytes());
    payload.extend_from_slice(&batt_deci_amps.to_be_bytes());
    payload.push(duty_raw);
    payload.push(0); // foc_id

    #[allow(
        clippy::cast_precision_loss,
        reason = "demo distance fits well within f32 precision for display"
    )]
    let trip_metres = (frame.trip_distance_mm as f32) / 1_000.0;
    payload.extend_from_slice(&trip_metres.to_bits().to_be_bytes());

    let mosfet_half_c =
        u8::try_from((frame.temperature_millicelsius / 500).clamp(0, 255)).unwrap_or(70);
    let motor_half_c = mosfet_half_c.saturating_add(8);
    payload.push(mosfet_half_c);
    payload.push(motor_half_c);
    payload.push(60); // batt_temp

    let odometer_m = u32::try_from(frame.odometer_mm / 1_000).unwrap_or(u32::MAX);
    payload.extend_from_slice(&odometer_m.to_be_bytes());
    payload.extend_from_slice(&[0; 8]); // ah, ah_charged, wh, wh_charged
    payload.push(frame.battery_percent.saturating_mul(2).min(200));

    encode_vesc_frame(&payload)
}

fn encode_fiido_battery(frame: &DemoTelemetryFrame) -> Vec<u8> {
    let centivolts = u16::try_from(frame.voltage_millivolts / 10).unwrap_or(0);
    let neg_centiamps = i16::try_from(-(frame.battery_current_milliamps / 10)).unwrap_or(0);
    let temp_offset =
        u8::try_from((frame.temperature_millicelsius / 1_000 + 40).clamp(0, 255)).unwrap_or(65);
    let mut bytes = Vec::with_capacity(12);
    bytes.extend_from_slice(&[0x46, 0x64, 0xaa, 6, 0x01]);
    bytes.extend_from_slice(&centivolts.to_be_bytes());
    bytes.extend_from_slice(&neg_centiamps.to_be_bytes());
    bytes.push(frame.battery_percent.min(100));
    bytes.push(temp_offset);
    let checksum = bytes.iter().fold(0_u8, |acc, &b| acc ^ b);
    bytes.push(checksum);
    bytes
}

fn encode_fiido_speed(frame: &DemoTelemetryFrame, parked: bool) -> Vec<u8> {
    let speed_deci_kmh = if parked {
        0_u16
    } else {
        u16::try_from((i64::from(frame.speed_mm_per_s) * 36) / 1_000).unwrap_or(0)
    };
    let mut bytes = Vec::with_capacity(9);
    bytes.extend_from_slice(&[0x46, 0x64, 0xaa, 3, 0x02]);
    bytes.extend_from_slice(&speed_deci_kmh.to_be_bytes());
    bytes.push(2); // assist level
    let checksum = bytes.iter().fold(0_u8, |acc, &b| acc ^ b);
    bytes.push(checksum);
    bytes
}

fn encode_vesc_frame(payload: &[u8]) -> Vec<u8> {
    cutout_protocols::protocols::vesc_float::encode_vesc_frame(payload).unwrap_or_default()
}

fn vesc_frame_payload(frame: &[u8]) -> Option<&[u8]> {
    let (start, len) = match frame.first().copied()? {
        2 => (2_usize, usize::from(*frame.get(1)?)),
        3 => (
            3_usize,
            usize::from(u16::from_be_bytes([*frame.get(1)?, *frame.get(2)?])),
        ),
        _ => return None,
    };
    frame.get(start..start.checked_add(len)?)
}

#[cfg(test)]
pub(crate) fn verified_euc_bms_fixture() -> (
    Arc<CutoutSessionStateHandle>,
    MobileConnectionAttemptTokenDto,
    MobileSessionInputDto,
) {
    let device = MobileFakeDemoDevice::new(MobileDemoVehicleProfileDto::ElectricUnicycle);
    let session = device.session_state();
    let token = session
        .connection_attempt_snapshot()
        .token
        .expect("verified EUC demo token");
    let bytes = {
        let inner = device.lock_inner();
        let frame = cutout_core::sample_demo_telemetry(inner.profile, 0);
        encode_veteran_frame(&frame, &inner.aero, 1, 1, true)
    };
    let input = veteran_notification(25_000, bytes);
    (session, token, input)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        MobileConnectionReadinessDto, MobileHeadroomTrendDto, MobilePhoneControlModeDto,
        MobilePhoneDriveAvailabilityDto, MobilePhoneDriveUnavailableReasonDto,
        MobileProtocolFamilyDto, MobileVescApplicationDiscoveryDto,
    };

    fn all_six_profile_expectations() -> [(
        MobileDemoVehicleProfileDto,
        MobileVehicleKindDto,
        MobileProtocolFamilyDto,
        Option<MobileVescApplicationDiscoveryDto>,
        bool,
        bool,
    ); 6] {
        [
            (
                MobileDemoVehicleProfileDto::ElectricUnicycle,
                MobileVehicleKindDto::ElectricUnicycle,
                MobileProtocolFamilyDto::VeteranLeaperkimNosfet,
                None,
                true,
                true,
            ),
            (
                MobileDemoVehicleProfileDto::VescBalanceBoard,
                MobileVehicleKindDto::Onewheel,
                MobileProtocolFamilyDto::Vesc,
                Some(MobileVescApplicationDiscoveryDto::Refloat),
                true,
                true,
            ),
            (
                MobileDemoVehicleProfileDto::ElectricSkateboard,
                MobileVehicleKindDto::Eskate,
                MobileProtocolFamilyDto::Vesc,
                Some(MobileVescApplicationDiscoveryDto::Absent),
                false,
                true,
            ),
            (
                MobileDemoVehicleProfileDto::ElectricScooter,
                MobileVehicleKindDto::Scooter,
                MobileProtocolFamilyDto::Vesc,
                Some(MobileVescApplicationDiscoveryDto::Absent),
                true,
                true,
            ),
            (
                MobileDemoVehicleProfileDto::ElectricBike,
                MobileVehicleKindDto::Ebike,
                MobileProtocolFamilyDto::Catalog,
                None,
                false,
                false,
            ),
            (
                MobileDemoVehicleProfileDto::ElectricMotorcycle,
                MobileVehicleKindDto::Emoto,
                MobileProtocolFamilyDto::Vesc,
                Some(MobileVescApplicationDiscoveryDto::Absent),
                true,
                true,
            ),
        ]
    }

    #[test]
    fn all_six_profiles_connect_into_real_session_state_handle() {
        let expectations = all_six_profile_expectations();

        for (profile, expected_kind, expected_protocol, expected_vesc_app, has_pwm, has_settings) in
            expectations
        {
            let device = MobileFakeDemoDevice::new(profile);
            assert_eq!(device.profile(), profile);
            let session = device.session_state();
            let snapshot = session.device_session_snapshot();
            assert_eq!(
                snapshot.connection.readiness,
                MobileConnectionReadinessDto::Verified
            );
            let identity = snapshot.identity.expect("verified identity");
            assert_eq!(identity.vehicle_kind, expected_kind);
            assert_eq!(identity.protocol, expected_protocol);
            assert_eq!(identity.vesc_application, expected_vesc_app);

            let settings = session.settings();
            if has_settings {
                assert!(
                    !settings.setting_descriptors.is_empty(),
                    "{profile:?} should expose controller settings"
                );
            } else {
                assert!(
                    settings.setting_descriptors.is_empty(),
                    "{profile:?} must have zero controller settings"
                );
                assert_eq!(settings.action_descriptors.len(), 0);
            }

            if profile == MobileDemoVehicleProfileDto::ElectricUnicycle {
                let bms = session
                    .bms_snapshot()
                    .expect("EUC demo should populate BMS snapshot");
                assert!(
                    bms.observed_group_count >= 30,
                    "expected multi-page BMS cell groups, got {}",
                    bms.observed_group_count
                );
                assert_eq!(bms.groups.len(), bms.observed_group_count as usize);
            } else {
                assert_eq!(session.bms_snapshot(), None);
            }

            let step = device.step(24_000, 200);
            assert!(
                step.telemetry.speed.is_some(),
                "{profile:?} should produce live speed telemetry"
            );
            assert!(
                step.telemetry.voltage.is_some(),
                "{profile:?} should produce live voltage telemetry"
            );
            assert_eq!(step.telemetry.pwm.is_some(), has_pwm);
            assert_eq!(
                step.telemetry.footpad.is_some(),
                profile == MobileDemoVehicleProfileDto::VescBalanceBoard,
                "{profile:?} must only report footpads for the Refloat balance board"
            );
            if profile == MobileDemoVehicleProfileDto::ElectricUnicycle {
                let frame = device.latest_frame();
                assert!(
                    frame.speed_mm_per_s > 0 && frame.power_milliwatts > 0,
                    "first EUC simulator step should be moving with non-zero power"
                );
                assert!(
                    step.telemetry.battery_current.is_some(),
                    "first moving EUC step should ingest selector 0 pack current"
                );
                assert_eq!(
                    step.telemetry.power.map(|power| power.value.value),
                    Some(i64::from(frame.power_milliwatts)),
                    "returned telemetry power should follow the moving simulator frame"
                );
                assert_eq!(
                    step.telemetry.power_observed_at_ms,
                    step.telemetry.battery_current_observed_at_ms
                );
            }
        }
    }

    #[test]
    fn euc_setting_submissions_complete_in_memory_and_update_session_settings() {
        let device = MobileFakeDemoDevice::new(MobileDemoVehicleProfileDto::ElectricUnicycle);
        let session = device.session_state();
        let token = device.token();

        // Stationary PedalHardness numeric write completes with MatchingReadback confirmation.
        device.set_parked(true);
        let _ = device.step(250, 200);
        session
            .submit_setting(
                token.clone(),
                MobileSettingIdDto::PedalHardness,
                MobileSettingValueDto::Number { value: 88 },
                device.monotonic_ms(),
            )
            .expect("stationary PedalHardness write should be accepted");
        let _ = device.step(500, 200);

        let after_hardness = session.settings();
        let hardness = after_hardness
            .settings
            .iter()
            .find(|item| item.id == MobileSettingIdDto::PedalHardness)
            .expect("PedalHardness state present");
        assert_eq!(
            hardness.current,
            Some(MobileSettingValueDto::Number { value: 88 })
        );
        assert_eq!(hardness.status, MobileSettingStatusDto::Confirmed);

        // Benign HighBeam (headlight) toggle succeeds even while riding.
        device.set_parked(false);
        let _ = device.step(1_000, 200);
        session
            .submit_setting(
                token,
                MobileSettingIdDto::HighBeam,
                MobileSettingValueDto::Boolean { value: true },
                device.monotonic_ms(),
            )
            .expect("HighBeam toggle should succeed while riding");
        let _ = device.step(1_250, 200);

        let after_light = session.settings();
        let high_beam = after_light
            .settings
            .iter()
            .find(|item| item.id == MobileSettingIdDto::HighBeam)
            .expect("HighBeam state present");
        assert_eq!(
            high_beam.requested,
            Some(MobileSettingValueDto::Boolean { value: true })
        );
        assert_eq!(
            high_beam.status,
            MobileSettingStatusDto::SentWithoutConfirmation
        );
        assert_eq!(
            high_beam.transport,
            Some(MobileSettingTransportStatusDto::Submitted)
        );
    }

    #[test]
    fn refloat_setting_submission_completes_full_preflight_write_verification_in_memory() {
        let device = MobileFakeDemoDevice::with_base_ms(
            MobileDemoVehicleProfileDto::VescBalanceBoard,
            80_000_000,
        );
        let session = device.session_state();
        let token = device.token();

        device.set_parked(true);
        let _ = device.step(250, 200);
        assert_eq!(device.monotonic_ms(), 80_000_250);
        let submit_step = session
            .submit_setting(
                token,
                MobileSettingIdDto::PwmTiltback,
                MobileSettingValueDto::Number { value: 84 },
                device.monotonic_ms(),
            )
            .expect("Refloat PwmTiltback write accepted while parked");
        assert_eq!(submit_step.result.error, None);
        let _ = device.step(500, 200);

        let pwm = session
            .settings()
            .settings
            .into_iter()
            .find(|item| item.id == MobileSettingIdDto::PwmTiltback)
            .expect("Refloat PwmTiltback present");
        assert_eq!(pwm.status, MobileSettingStatusDto::Confirmed, "{pwm:?}");
        assert_eq!(
            pwm.current,
            Some(MobileSettingValueDto::Number { value: 84 })
        );
    }

    #[test]
    fn in_memory_drivetrain_vehicle_kind_and_phone_drive_work_without_sqlite() {
        let device = MobileFakeDemoDevice::new(MobileDemoVehicleProfileDto::ElectricSkateboard);
        let session = device.session_state();
        let token = device.token();

        let initial_draft = device
            .drivetrain_draft()
            .expect("E-Skate should initialize default drivetrain");
        assert_eq!(initial_draft.wheel_diameter_mm, "90");

        let updated = session
            .save_connection_vesc_drivetrain(
                token.clone(),
                MobileVescDrivetrainDraft {
                    wheel_diameter_mm: "105".to_owned(),
                    motor_pole_pairs: "7".to_owned(),
                    motor_to_wheel_ratio: "2.5".to_owned(),
                },
                10,
            )
            .expect("in-memory drivetrain save should succeed without SQLite");
        assert_eq!(updated.wheel_diameter_mm, "105");
        assert_eq!(
            session
                .restore_connection_vesc_drivetrain(token.clone())
                .expect("in-memory drivetrain restore should succeed"),
            Some(updated.clone())
        );
        assert_eq!(device.drivetrain_draft(), Some(updated));

        let phone_drive = session.phone_drive_snapshot();
        assert_eq!(
            phone_drive.availability,
            MobilePhoneDriveAvailabilityDto::Ready
        );
        let loaded = session
            .load_phone_drive_preferences(token.clone())
            .expect("in-memory phone drive prefs load should succeed");
        assert_eq!(loaded.mode, MobilePhoneControlModeDto::Disabled);
        let _ = session
            .set_phone_drive_settings_presented(token.clone(), true)
            .unwrap();
        let saved = session
            .save_phone_drive_preferences(
                token.clone(),
                MobilePhoneControlModeDto::Buttons,
                "12".to_owned(),
                "10".to_owned(),
            )
            .expect("in-memory phone drive prefs save should succeed");
        assert_eq!(saved.mode, MobilePhoneControlModeDto::Buttons);

        let updated_snapshot = session
            .select_connection_vehicle_kind(token, MobileVehicleKindDto::Scooter, 11)
            .expect("in-memory vehicle kind selection should succeed");
        assert_eq!(
            updated_snapshot.identity.unwrap().vehicle_kind,
            MobileVehicleKindDto::Scooter
        );
        assert_eq!(
            session.phone_drive_snapshot().availability,
            MobilePhoneDriveAvailabilityDto::Unavailable {
                reason: MobilePhoneDriveUnavailableReasonDto::VehicleUnsupported,
            }
        );
    }

    #[test]
    fn dropout_causes_staleness_then_recovers_and_reset_clears_peaks() {
        let device = MobileFakeDemoDevice::new(MobileDemoVehicleProfileDto::ElectricUnicycle);
        let moving = device.step(1_500, 200);
        assert_eq!(
            moving.telemetry.power.map(|power| power.value.value),
            Some(i64::from(device.latest_frame().power_milliwatts))
        );
        device.inject_dropout(2_000, 3_000);
        let dropout_step = device.step(2_000, 200);
        assert_ne!(
            dropout_step.telemetry.power_observed_at_ms,
            Some(MobileMonotonicMillisDto {
                milliseconds: device.monotonic_ms(),
            }),
            "a tick during dropout must not refresh the power observation clock"
        );
        for t in (2_500..=4_500).step_by(500) {
            let _ = device.step(t, 200);
        }
        let stale = device.headroom_trace(4_500, 2_000, 200);
        assert!(stale.is_stale);
        assert_eq!(stale.trend, MobileHeadroomTrendDto::Unavailable);

        for t in (5_000..=6_000).step_by(500) {
            let _ = device.step(t, 200);
        }
        let resumed = device.headroom_trace(6_000, 2_000, 200);
        assert!(!resumed.is_stale);
        assert!(
            resumed
                .points
                .iter()
                .skip(1)
                .any(|point| !point.connected_to_previous)
        );
        assert!(device.session_peaks().max_speed_mm_per_s.is_some());

        device.set_parked(true);
        let parked = device.step(6_250, 200);
        assert_eq!(
            parked.telemetry.power.map(|power| power.value.value),
            Some(i64::from(device.latest_frame().power_milliwatts))
        );

        device.reset();
        assert_eq!(device.headroom_trace(6_000, 2_000, 200).points.len(), 0);
        assert_eq!(device.session_peaks().max_speed_mm_per_s, None);
        assert_eq!(
            device
                .session_state()
                .device_session_snapshot()
                .connection
                .readiness,
            MobileConnectionReadinessDto::Verified
        );
    }

    #[test]
    fn engaged_refloat_demo_projects_trusted_analog_ridge_values() {
        let device = MobileFakeDemoDevice::new(MobileDemoVehicleProfileDto::VescBalanceBoard);
        let step = device.step(10_000, 200);
        let observed_at = device.monotonic_ms();
        let footpad = step
            .telemetry
            .footpad
            .expect("engaged Refloat demo should report footpad telemetry");
        let projection = crate::mobile_project_horizon_footpad_ridge_timed(
            crate::MobileHorizonFootpadRidgeInputDto {
                vehicle_kind: MobileVehicleKindDto::Onewheel,
                footpad: Some(crate::MobileFootpadTelemetryV2Dto {
                    state: footpad.state,
                    contact_state: footpad.contact_state,
                    adc1: footpad.adc1_milliunits.map(|milliunits| {
                        crate::MobileFootpadAdcReadingDto {
                            milliunits,
                            scale_max_milliunits: footpad.adc1_scale_max_milliunits,
                        }
                    }),
                    adc2: footpad.adc2_milliunits.map(|milliunits| {
                        crate::MobileFootpadAdcReadingDto {
                            milliunits,
                            scale_max_milliunits: footpad.adc2_scale_max_milliunits,
                        }
                    }),
                }),
                contact_observed_at_ms: step
                    .telemetry
                    .footpad_contact_observed_at_ms
                    .map(|at| at.milliseconds),
                adc1_observed_at_ms: step
                    .telemetry
                    .footpad_adc1_observed_at_ms
                    .map(|at| at.milliseconds),
                adc2_observed_at_ms: step
                    .telemetry
                    .footpad_adc2_observed_at_ms
                    .map(|at| at.milliseconds),
                now_ms: observed_at,
            },
        );

        assert_eq!(
            projection.mode,
            crate::MobileHorizonFootpadRidgeModeDto::Analog
        );
        assert!(projection.left_contact && projection.right_contact);
        assert!(projection.left_glow_permille > 0);
        assert!(projection.right_glow_permille > 0);
        assert!(footpad.adc1_milliunits.is_some_and(|value| value <= 3_300));
        assert!(footpad.adc2_milliunits.is_some_and(|value| value <= 3_300));
    }

    #[test]
    fn stale_regen_dropout_retains_samples_and_clears_power_flow() {
        let device = MobileFakeDemoDevice::new(MobileDemoVehicleProfileDto::ElectricSkateboard);
        let regen = device.step(52_000, 200);
        let regen_at = regen.telemetry.power_observed_at_ms;
        let regen_power = regen.telemetry.power.map(|power| power.value.value);
        let regen_current = regen.telemetry.battery_current.map(|current| current.value);
        assert_eq!(
            regen.telemetry.power_domain,
            crate::MobilePowerMeasurementDomainDto::BatteryPack
        );
        assert_eq!(
            regen.telemetry.power_flow,
            Some(PowerFlowDirection::Regeneration)
        );

        device.inject_dropout(53_000, 4_000);
        let stale = device.step(54_001, 200);
        assert_eq!(stale.telemetry.power, regen.telemetry.power);
        assert_eq!(stale.telemetry.power_domain, regen.telemetry.power_domain);
        assert_eq!(
            stale.telemetry.battery_current,
            regen.telemetry.battery_current
        );
        assert_eq!(stale.telemetry.power_observed_at_ms, regen_at);
        assert_eq!(
            stale.telemetry.battery_current_observed_at_ms,
            regen.telemetry.battery_current_observed_at_ms
        );
        assert_eq!(
            stale.telemetry.power.map(|power| power.value.value),
            regen_power
        );
        assert_eq!(
            stale.telemetry.battery_current.map(|current| current.value),
            regen_current
        );
        assert_eq!(stale.telemetry.power_flow, None);
    }

    #[test]
    #[allow(
        clippy::too_many_lines,
        reason = "asserts one complete draw coast regen and dropout demo sequence"
    )]
    fn eskate_draw_coast_regen_and_dropout_keep_typed_current_power_and_clocks() {
        // The demo loop schedules draw at 10,000 ms, coast at 45,000 ms, regen at
        // 52,000 ms, and resumed draw from 55,000 ms.
        let device = MobileFakeDemoDevice::new(MobileDemoVehicleProfileDto::ElectricSkateboard);

        let draw = device.step(10_000, 200);
        let draw_at = Some(MobileMonotonicMillisDto {
            milliseconds: device.monotonic_ms(),
        });
        let draw_current = draw
            .telemetry
            .battery_current
            .expect("draw step should decode battery current")
            .value;
        assert!(
            matches!(draw_current, BatteryCurrent::CurrentOut { milliamps } if milliamps > 0),
            "draw must decode as outgoing current, got {draw_current:?}"
        );
        let draw_power = draw
            .telemetry
            .power
            .expect("draw step should decode signed power")
            .value
            .value;
        assert!(
            draw_power > 0,
            "draw power must be positive, got {draw_power}"
        );
        assert_eq!(
            draw.telemetry.battery_current_observed_at_ms, draw_at,
            "draw current observation should use the step timestamp"
        );
        assert_eq!(
            draw.telemetry.power_observed_at_ms, draw_at,
            "draw power observation should use the step timestamp"
        );

        let coast = device.step(45_000, 200);
        let coast_at = Some(MobileMonotonicMillisDto {
            milliseconds: device.monotonic_ms(),
        });
        assert_eq!(
            coast
                .telemetry
                .battery_current
                .expect("coast step should decode battery current")
                .value,
            BatteryCurrent::Zero,
            "coast must decode as zero current, not missing data"
        );
        assert_eq!(
            coast
                .telemetry
                .power
                .expect("coast step should decode measured zero power")
                .value
                .value,
            0,
            "coast must decode as measured zero power"
        );
        assert_eq!(
            coast.telemetry.battery_current_observed_at_ms, coast_at,
            "coast current observation should use the step timestamp"
        );
        assert_eq!(
            coast.telemetry.power_observed_at_ms, coast_at,
            "coast power observation should use the step timestamp"
        );

        let regen = device.step(52_000, 200);
        let regen_at = Some(MobileMonotonicMillisDto {
            milliseconds: device.monotonic_ms(),
        });
        let regen_current = regen
            .telemetry
            .battery_current
            .expect("regen step should decode battery current")
            .value;
        assert!(
            matches!(regen_current, BatteryCurrent::CurrentIn { milliamps } if milliamps > 0),
            "regen must decode as incoming current, got {regen_current:?}"
        );
        let regen_power = regen
            .telemetry
            .power
            .expect("regen step should decode signed power")
            .value
            .value;
        assert!(
            regen_power < 0,
            "regen power must be negative, got {regen_power}"
        );
        assert_eq!(
            regen.telemetry.battery_current_observed_at_ms, regen_at,
            "regen current observation should use the step timestamp"
        );
        assert_eq!(
            regen.telemetry.power_observed_at_ms, regen_at,
            "regen power observation should use the step timestamp"
        );

        let resumed = device.step(55_500, 200);
        let resumed_at = Some(MobileMonotonicMillisDto {
            milliseconds: device.monotonic_ms(),
        });
        let resumed_current = resumed
            .telemetry
            .battery_current
            .expect("resumed draw step should decode battery current")
            .value;
        assert!(
            matches!(resumed_current, BatteryCurrent::CurrentOut { milliamps } if milliamps > 0),
            "resumed draw must decode as outgoing current, got {resumed_current:?}"
        );
        let resumed_power = resumed
            .telemetry
            .power
            .expect("resumed draw step should decode signed power")
            .value
            .value;
        assert!(
            resumed_power > 0,
            "resumed draw power must be positive, got {resumed_power}"
        );
        assert_eq!(
            resumed.telemetry.battery_current_observed_at_ms, resumed_at,
            "resumed draw current observation should use the step timestamp"
        );
        assert_eq!(
            resumed.telemetry.power_observed_at_ms, resumed_at,
            "resumed draw power observation should use the step timestamp"
        );

        // A tick inside a dropout must retain the last measured current/power and their clocks.
        device.inject_dropout(58_000, 2_000);
        let dropout = device.step(58_000, 200);
        let dropout_at = Some(MobileMonotonicMillisDto {
            milliseconds: device.monotonic_ms(),
        });
        assert_eq!(
            dropout
                .telemetry
                .battery_current
                .map(|current| current.value),
            Some(resumed_current),
            "dropout must retain the last measured battery current"
        );
        assert_eq!(
            dropout.telemetry.power.map(|power| power.value.value),
            Some(resumed_power),
            "dropout must retain the last measured power"
        );
        assert_eq!(
            dropout.telemetry.battery_current_observed_at_ms, resumed_at,
            "dropout must not refresh the battery-current clock"
        );
        assert_eq!(
            dropout.telemetry.power_observed_at_ms, resumed_at,
            "dropout must not refresh the power clock"
        );
        assert_ne!(dropout.telemetry.battery_current_observed_at_ms, dropout_at);
        assert_ne!(dropout.telemetry.power_observed_at_ms, dropout_at);

        // The first real frame after the dropout window refreshes both clocks.
        let recovered = device.step(60_000, 200);
        let recovered_at = Some(MobileMonotonicMillisDto {
            milliseconds: device.monotonic_ms(),
        });
        let recovered_current = recovered
            .telemetry
            .battery_current
            .expect("recovered step should decode battery current")
            .value;
        assert!(
            matches!(recovered_current, BatteryCurrent::CurrentOut { milliamps } if milliamps > 0),
            "recovery draw must decode as outgoing current, got {recovered_current:?}"
        );
        let recovered_power = recovered
            .telemetry
            .power
            .expect("recovered step should decode signed power")
            .value
            .value;
        assert!(
            recovered_power > 0,
            "recovery draw power must be positive, got {recovered_power}"
        );
        assert_eq!(
            recovered.telemetry.battery_current_observed_at_ms, recovered_at,
            "recovery should refresh the battery-current clock"
        );
        assert_eq!(
            recovered.telemetry.power_observed_at_ms, recovered_at,
            "recovery should refresh the power clock"
        );
        assert_eq!(
            recovered.telemetry.power_flow,
            Some(PowerFlowDirection::Discharge),
            "recovery should restore a known power-flow direction"
        );
    }

    const ALL_PROFILES: [MobileDemoVehicleProfileDto; 6] = [
        MobileDemoVehicleProfileDto::ElectricUnicycle,
        MobileDemoVehicleProfileDto::VescBalanceBoard,
        MobileDemoVehicleProfileDto::ElectricSkateboard,
        MobileDemoVehicleProfileDto::ElectricScooter,
        MobileDemoVehicleProfileDto::ElectricBike,
        MobileDemoVehicleProfileDto::ElectricMotorcycle,
    ];

    #[test]
    fn demo_frames_are_deterministic_across_base_anchors_for_all_profiles() {
        for profile in ALL_PROFILES {
            let early = MobileFakeDemoDevice::with_base_ms(profile, 5_000);
            let late = MobileFakeDemoDevice::with_base_ms(profile, 90_000);
            for elapsed_ms in [0, 1_000, 24_000, 45_000, 52_000, 59_999] {
                let _ = early.step(elapsed_ms, 200);
                let _ = late.step(elapsed_ms, 200);
                assert_eq!(
                    early.latest_frame(),
                    late.latest_frame(),
                    "{profile:?} frame at {elapsed_ms} ms must not depend on the base anchor"
                );
                assert_eq!(
                    early.session_peaks(),
                    late.session_peaks(),
                    "{profile:?} peaks at {elapsed_ms} ms must not depend on the base anchor"
                );
                assert_eq!(
                    early.headroom_trace(elapsed_ms, 2_000, 200),
                    late.headroom_trace(elapsed_ms, 2_000, 200),
                    "{profile:?} trace at {elapsed_ms} ms must not depend on the base anchor"
                );
            }
        }
    }

    #[test]
    fn parked_toggle_stops_motion_and_clears_warnings_for_all_profiles() {
        for profile in ALL_PROFILES {
            let device = MobileFakeDemoDevice::new(profile);
            let riding = device.step(24_000, 200);
            assert!(
                riding
                    .telemetry
                    .speed
                    .is_some_and(|speed| speed.value.value > 0),
                "{profile:?} should be moving before parking"
            );
            let warns_while_riding = matches!(
                profile,
                MobileDemoVehicleProfileDto::ElectricUnicycle
                    | MobileDemoVehicleProfileDto::VescBalanceBoard
            );
            assert_eq!(
                device.latest_frame().warning_active,
                warns_while_riding,
                "{profile:?} warning state during the 24 s surge"
            );

            device.set_parked(true);
            assert!(device.is_parked());
            let parked = device.step(24_050, 200);
            assert_eq!(
                parked.telemetry.speed.map(|speed| speed.value.value),
                Some(0),
                "{profile:?} parked speed"
            );
            assert!(
                parked.telemetry.pwm.is_none_or(|pwm| pwm.permille == 0),
                "{profile:?} parked duty must be zero when reported"
            );
            assert!(!device.latest_frame().warning_active, "{profile:?}");
            assert_eq!(device.latest_frame().warning_message, None, "{profile:?}");

            device.set_parked(false);
            assert!(!device.is_parked());
            let resumed = device.step(24_100, 200);
            assert!(
                resumed
                    .telemetry
                    .speed
                    .is_some_and(|speed| speed.value.value > 0),
                "{profile:?} should move again after unparking"
            );
            assert_eq!(
                device.latest_frame().warning_active,
                warns_while_riding,
                "{profile:?} warning should return while riding the surge"
            );
        }
    }

    #[test]
    fn trip_reset_applies_once_and_keeps_reported_trip_monotonic() {
        let device = MobileFakeDemoDevice::new(MobileDemoVehicleProfileDto::ElectricUnicycle);
        let session = device.session_state();
        let token = device.token();

        let _ = device.step(1_000, 200);
        let before_reset = device.latest_frame().trip_distance_mm;
        assert!(before_reset > 0);

        device.set_parked(true);
        let _ = device.step(1_250, 200);
        session
            .submit_action(
                token,
                MobileDeviceActionIdDto::ResetTripMeter,
                device.monotonic_ms(),
            )
            .expect("trip reset should be accepted while parked");
        let _ = device.step(1_500, 200);
        assert_eq!(
            device.latest_frame().trip_distance_mm,
            0,
            "the reset step should clear the reported trip"
        );

        let mut previous = 0;
        for elapsed_ms in (1_750..=3_500).step_by(250) {
            let _ = device.step(elapsed_ms, 200);
            let trip = device.latest_frame().trip_distance_mm;
            assert!(
                trip >= previous,
                "trip must not oscillate after a reset: {trip} after {previous}"
            );
            previous = trip;
        }
        assert!(previous > 0, "trip should advance after the reset");
    }

    #[test]
    fn settings_wait_for_dropout_recovery_before_applying() {
        let device = MobileFakeDemoDevice::new(MobileDemoVehicleProfileDto::ElectricUnicycle);
        let session = device.session_state();
        let token = device.token();
        device.set_parked(true);
        let _ = device.step(250, 200);
        session
            .submit_setting(
                token,
                MobileSettingIdDto::PedalHardness,
                MobileSettingValueDto::Number { value: 77 },
                device.monotonic_ms(),
            )
            .expect("stationary PedalHardness write should be accepted");

        device.inject_dropout(500, 1_000);
        let _ = device.step(500, 200);
        let during = session
            .settings()
            .settings
            .into_iter()
            .find(|item| item.id == MobileSettingIdDto::PedalHardness)
            .expect("PedalHardness state present");
        assert_eq!(
            during.status,
            MobileSettingStatusDto::WaitingForConfirmation,
            "a dropout must not confirm settings from a fresh readback"
        );

        let _ = device.step(1_500, 200);
        let after = session
            .settings()
            .settings
            .into_iter()
            .find(|item| item.id == MobileSettingIdDto::PedalHardness)
            .expect("PedalHardness state present");
        assert_eq!(after.status, MobileSettingStatusDto::Confirmed);
        assert_eq!(
            after.current,
            Some(MobileSettingValueDto::Number { value: 77 })
        );
    }

    #[test]
    fn reset_clears_parked_dropout_and_trip_state() {
        let device = MobileFakeDemoDevice::new(MobileDemoVehicleProfileDto::ElectricUnicycle);
        let _ = device.step(1_000, 200);
        device.set_parked(true);
        let _ = device.step(1_250, 200);
        device.inject_dropout(2_000, 10_000);
        let _ = device.step(2_000, 200);

        device.reset();
        assert!(!device.is_parked());
        assert_eq!(device.monotonic_ms(), 5_000);
        assert_eq!(device.headroom_trace(2_000, 2_000, 200).points.len(), 0);

        let _ = device.step(6_500, 200);
        let recovered = device.headroom_trace(6_500, 100, 200);
        assert!(
            recovered.latest_headroom_permille.is_some(),
            "reset must clear injected dropouts"
        );

        let reference = MobileFakeDemoDevice::new(MobileDemoVehicleProfileDto::ElectricUnicycle);
        let _ = reference.step(6_500, 200);
        assert_eq!(
            device.latest_frame(),
            reference.latest_frame(),
            "reset must restore the uncorrected deterministic frame"
        );
    }

    #[test]
    fn demo_devices_do_not_share_in_memory_state() {
        let first = MobileFakeDemoDevice::new(MobileDemoVehicleProfileDto::ElectricSkateboard);
        let second = MobileFakeDemoDevice::new(MobileDemoVehicleProfileDto::ElectricSkateboard);

        let saved = first
            .session_state()
            .save_connection_vesc_drivetrain(
                first.token(),
                MobileVescDrivetrainDraft {
                    wheel_diameter_mm: "120".to_owned(),
                    motor_pole_pairs: "14".to_owned(),
                    motor_to_wheel_ratio: "3.0".to_owned(),
                },
                10,
            )
            .expect("in-memory drivetrain save should succeed");
        assert_eq!(first.drivetrain_draft(), Some(saved));
        assert_eq!(
            second.drivetrain_draft(),
            Some(MobileVescDrivetrainDraft {
                wheel_diameter_mm: "90".to_owned(),
                motor_pole_pairs: "7".to_owned(),
                motor_to_wheel_ratio: "2.5".to_owned(),
            }),
            "a second demo device must keep its own default drivetrain"
        );
    }

    #[test]
    fn dropout_before_first_sample_keeps_old_clocks_and_recovers() {
        let device = MobileFakeDemoDevice::new(MobileDemoVehicleProfileDto::ElectricUnicycle);
        device.inject_dropout(0, 2_000);
        let step = device.step(500, 200);
        let during_at = Some(MobileMonotonicMillisDto {
            milliseconds: device.monotonic_ms(),
        });
        assert_ne!(step.telemetry.speed_observed_at_ms, during_at);
        assert_ne!(step.telemetry.power_observed_at_ms, during_at);

        let recovered = device.step(2_500, 200);
        let recovered_at = Some(MobileMonotonicMillisDto {
            milliseconds: device.monotonic_ms(),
        });
        assert_eq!(recovered.telemetry.speed_observed_at_ms, recovered_at);
        assert_eq!(recovered.telemetry.power_observed_at_ms, recovered_at);
    }

    #[test]
    fn parked_demo_keeps_simulator_peaks_and_trace_stationary() {
        let device = MobileFakeDemoDevice::new(MobileDemoVehicleProfileDto::ElectricUnicycle);
        device.set_parked(true);
        let _ = device.step(24_000, 200);
        let peaks = device.session_peaks();
        assert_eq!(peaks.max_speed_mm_per_s, Some(0));
        assert_eq!(peaks.peak_pwm_permille, Some(0));
        assert_eq!(
            device
                .headroom_trace(24_000, 2_000, 200)
                .latest_headroom_permille,
            Some(1_000)
        );
    }

    #[test]
    fn alarm_headroom_permille_controls_demo_warning_threshold() {
        let device = MobileFakeDemoDevice::new(MobileDemoVehicleProfileDto::ElectricUnicycle);
        let _ = device.step(24_000, 50);
        let pwm = device.latest_frame().pwm_permille.expect("EUC reports PWM");
        let headroom = 1_000_u16.saturating_sub(pwm);
        assert!(headroom > 0 && headroom < 900);

        let below = MobileFakeDemoDevice::new(MobileDemoVehicleProfileDto::ElectricUnicycle);
        let _ = below.step(24_000, headroom.saturating_sub(1));
        assert!(!below.latest_frame().warning_active);

        let exact = MobileFakeDemoDevice::new(MobileDemoVehicleProfileDto::ElectricUnicycle);
        let _ = exact.step(24_000, headroom);
        assert!(exact.latest_frame().warning_active);

        let disabled = MobileFakeDemoDevice::new(MobileDemoVehicleProfileDto::ElectricUnicycle);
        let _ = disabled.step(24_000, 0);
        assert!(!disabled.latest_frame().warning_active);
    }

    #[test]
    fn refloat_charging_state_emits_charging_mode_and_negative_current() {
        let device = MobileFakeDemoDevice::new(MobileDemoVehicleProfileDto::VescBalanceBoard);
        device.set_charging(true);
        assert!(device.is_charging());
        let step = device.step(24_000, 200);
        assert_eq!(
            step.telemetry.operating_state,
            crate::RideOperatingState::Charging
        );
        assert_eq!(step.telemetry.speed.map(|speed| speed.value.value), Some(0));
        assert!(device.latest_frame().battery_current_milliamps < 0);
        assert!(device.latest_frame().power_milliwatts < 0);
        assert!(!device.latest_frame().warning_active);

        device.reset();
        assert!(!device.is_charging());
    }

    #[test]
    fn supports_charging_is_true_only_for_refloat_balance_board() {
        for profile in ALL_PROFILES {
            let device = MobileFakeDemoDevice::new(profile);
            assert_eq!(
                device.supports_charging(),
                profile == MobileDemoVehicleProfileDto::VescBalanceBoard,
                "{profile:?} charging support"
            );
        }
    }

    #[test]
    fn demo_status_projects_dropout_expiry_and_device_state() {
        let device = MobileFakeDemoDevice::new(MobileDemoVehicleProfileDto::VescBalanceBoard);
        device.set_parked(true);
        device.set_charging(true);
        device.inject_dropout(1_000, 1_000);

        let before = device.status(999, 2_000);
        assert!(!before.in_dropout);
        assert!(!before.telemetry_lost);
        assert!(before.parked);
        assert!(before.charging);
        assert!(before.charging_supported);

        let during = device.status(1_000, 2_000);
        assert!(during.in_dropout);
        assert!(during.telemetry_lost);
        assert_eq!(
            during.active_dropout_window,
            Some(MobileDemoDropoutWindowDto {
                start_ms: 1_000,
                end_ms: 2_000,
            })
        );

        let _ = device.step(2_000, 200);
        let after = device.status(2_000, 2_000);
        assert!(!after.in_dropout);
        assert!(!after.telemetry_lost);
        assert!(after.parked);
        assert!(after.charging);
        assert_eq!(after.active_dropout_window, None);
    }

    #[test]
    fn set_charging_is_ignored_on_unsupported_profiles() {
        for profile in ALL_PROFILES {
            if profile == MobileDemoVehicleProfileDto::VescBalanceBoard {
                continue;
            }
            let device = MobileFakeDemoDevice::new(profile);
            let reference = MobileFakeDemoDevice::new(profile);
            device.set_charging(true);
            assert!(
                !device.is_charging(),
                "{profile:?} must ignore set_charging(true)"
            );

            let step = device.step(24_000, 200);
            let reference_step = reference.step(24_000, 200);
            assert_ne!(
                step.telemetry.operating_state,
                crate::RideOperatingState::Charging,
                "{profile:?} must not report fabricated charging"
            );
            assert_eq!(
                device.latest_frame(),
                reference.latest_frame(),
                "{profile:?} must simulate exactly as it does without set_charging"
            );
            assert_eq!(step.telemetry.speed, reference_step.telemetry.speed);
            assert_eq!(
                step.telemetry.battery_current,
                reference_step.telemetry.battery_current
            );
            assert_eq!(step.telemetry.power, reference_step.telemetry.power);
            assert_eq!(
                step.telemetry.power_flow,
                reference_step.telemetry.power_flow
            );
        }
    }

    #[test]
    fn refloat_charging_stop_clears_charging_state_and_charge_current() {
        let device = MobileFakeDemoDevice::new(MobileDemoVehicleProfileDto::VescBalanceBoard);
        device.set_charging(true);
        assert!(device.is_charging());

        let charging = device.step(24_000, 200);
        assert_eq!(
            charging.telemetry.operating_state,
            crate::RideOperatingState::Charging
        );
        assert_eq!(
            charging.telemetry.speed.map(|speed| speed.value.value),
            Some(0)
        );
        assert!(
            charging.telemetry.pwm.is_none_or(|pwm| pwm.permille == 0),
            "charging duty must be zero when reported"
        );
        assert!(!device.latest_frame().warning_active);
        assert_eq!(device.latest_frame().warning_message, None);
        assert!(device.latest_frame().battery_current_milliamps < 0);
        assert!(device.latest_frame().power_milliwatts < 0);
        assert_eq!(
            charging
                .telemetry
                .battery_current
                .map(|current| current.value),
            Some(BatteryCurrent::CurrentIn { milliamps: 5_000 }),
            "supplement_demo_power must keep charging current entering the pack"
        );
        assert!(
            charging
                .telemetry
                .power
                .is_some_and(|power| power.value.value < 0),
            "supplement_demo_power must keep charging power negative"
        );
        assert_eq!(
            charging.telemetry.power_flow,
            Some(PowerFlowDirection::Charging),
            "charging must classify incoming current as PowerFlowDirection::Charging"
        );

        device.set_charging(false);
        assert!(!device.is_charging());

        let reference = MobileFakeDemoDevice::new(MobileDemoVehicleProfileDto::VescBalanceBoard);
        let resumed = device.step(24_100, 200);
        let reference_step = reference.step(24_100, 200);
        assert_ne!(
            resumed.telemetry.operating_state,
            crate::RideOperatingState::Charging,
            "ending charging must leave the charging operating state"
        );
        assert_eq!(
            resumed.telemetry.operating_state,
            reference_step.telemetry.operating_state
        );
        assert_eq!(
            device.latest_frame(),
            reference.latest_frame(),
            "ending charging must not leave a stale charge current or power override"
        );
        assert_eq!(
            resumed.telemetry.battery_current,
            reference_step.telemetry.battery_current
        );
        assert_eq!(resumed.telemetry.power, reference_step.telemetry.power);
        assert_eq!(
            resumed.telemetry.power_flow,
            reference_step.telemetry.power_flow
        );
        assert!(
            resumed
                .telemetry
                .speed
                .is_some_and(|speed| speed.value.value > 0),
            "the board should resume riding after charging ends"
        );
    }

    #[test]
    fn aero_gyro_calibration_reaches_ready_to_calibrate() {
        let device = MobileFakeDemoDevice::new(MobileDemoVehicleProfileDto::ElectricUnicycle);
        let session = device.session_state();
        let token = device.token();
        device.set_parked(true);
        let _ = device.step(250, 200);

        let err = session.submit_action(
            token,
            MobileDeviceActionIdDto::GyroCalibration,
            device.monotonic_ms(),
        );
        assert_eq!(
            err.unwrap_err(),
            crate::MobileDeviceActionSubmissionError::Unverified
        );

        // Verify the simulated Aero page-8 wire state encodes ReadyToCalibrate (2).
        let mut inner = device.lock_inner();
        inner.aero.gyro_calibration_state = 2;
        let bytes =
            encode_veteran_frame(&inner.latest_frame, &inner.aero, 8, inner.step_count, true);
        assert_eq!(bytes[56], 2);
    }
}
