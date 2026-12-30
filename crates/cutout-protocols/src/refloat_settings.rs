//! Source-pinned Refloat 1.3.0 custom-configuration settings codec.
//! All decoded values and writes use the complete 282-byte serializer image from
//! Refloat source revision 58b3ccb0ba9ab026e86959460e69fb0721cf1f31.

use crate::{
    SettingAccess, SettingApplyEffect, SettingChoice, SettingControl, SettingDescriptor,
    SettingGroup, SettingUnit,
};
use cutout_core::{DeviceSettingValue, SettingCompletionStrategy, SettingId, VerificationStatus};

pub(crate) const REFLOAT_CONFIG_LEN: usize = 282;
pub(crate) const REFLOAT_CONFIG_SIGNATURE: u32 = 421_162_011;
const SIGNATURE: [u8; 4] = REFLOAT_CONFIG_SIGNATURE.to_be_bytes();

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum RefloatValueKind {
    Number,
    Boolean,
    Choice,
}

#[derive(Clone, Copy, Debug)]
struct RefloatFieldSpec {
    id: SettingId,
    field_id: u16,
    offset: usize,
    width: u8,
    signed: bool,
    semantic_per_wire: i32,
    minimum: i32,
    maximum: i32,
    wire_step: i32,
    editor_step: i32,
    precision: u8,
    unit: SettingUnit,
    kind: RefloatValueKind,
    choices: &'static [&'static str],
    group: SettingGroup,
    access: SettingAccess,
    apply_effect: SettingApplyEffect,
    order: u16,
    label_key: &'static str,
    help_key: Option<&'static str>,
    value_semantics_key: Option<&'static str>,
}

const CHOICES_REMOTE: &[&str] = &["None", "UART", "PPM"];
const CHOICES_TRANSITION: &[&str] = &["Fade", "Fade Out Fade In", "Cipher", "Mono Cipher"];
const CHOICES_EFFECT: &[&str] = &[
    "Solid",
    "Fade",
    "Pulse",
    "Strobe",
    "Knight Rider",
    "Felony",
    "Rainbow Cycle",
    "Rainbow Fade",
    "Rainbow Roll",
];
const CHOICES_PALETTE: &[&str] = &[
    "Black",
    "White (full)",
    "White (rgb)",
    "White (single)",
    "Red",
    "Ferrari",
    "Flame",
    "Coral",
    "Sunset",
    "Sunrise",
    "Gold",
    "Orange",
    "Yellow",
    "Banana",
    "Lime",
    "Acid",
    "Sage",
    "Green",
    "Mint",
    "Tiffany",
    "Cyan",
    "Steel",
    "Sky",
    "Azure",
    "Sapphire",
    "Blue",
    "Violet",
    "Amethyst",
    "Magenta",
    "Pink",
    "Fuchsia",
    "Lavender",
];
const CHOICES_HW_MODE: &[&str] = &["Off", "Internal", "External", "Internal and External"];
const CHOICES_PIN: &[&str] = &["PPM/Servo pin", "Dedicated LED pin", "JetFleet F6 v1 pin"];
const CHOICES_PIN_CONFIG: &[&str] = &["Pullup to 5V", "No Pullup"];
const CHOICES_LED_ORDER: &[&str] = &["Not Present", "1st", "2nd", "3rd"];
const CHOICES_COLOR_ORDER: &[&str] = &["GRB", "GRBW", "RGB", "WRGB"];

const HELP_PERSISTENT: Option<&str> =
    Some("settings.refloat.full_config_persistent_stationary.help");
const HELP_STARTUP: Option<&str> = Some("settings.refloat.lighting_startup_preference.help");
const HELP_PKG_DISABLE: Option<&str> = Some("settings.refloat.package_disable_read_only.help");
const HELP_VOLTAGE_BASIS: Option<&str> = Some("settings.refloat.voltage_cell_or_pack_basis.help");
const HELP_FOOTPAD_ADC: Option<&str> = Some("settings.refloat.footpad_adc_hardware.help");
const HELP_WIRING_RO: Option<&str> = Some("settings.refloat.hardware_wiring_read_only.help");

const SEM_RECEIVER: Option<&str> =
    Some("settings.refloat.receiver_reboot_and_beeper_conflict.semantics");
const SEM_LIGHTING: Option<&str> =
    Some("settings.refloat.lighting_hardware_applicability.semantics");
const SEM_VOLTAGE_BASIS: Option<&str> =
    Some("settings.refloat.voltage_cell_or_pack_basis.semantics");
const SEM_FOOTPAD_ADC: Option<&str> = Some("settings.refloat.footpad_adc_hardware.semantics");
const SEM_BMS: Option<&str> = Some("settings.refloat.bms_alert_thresholds.semantics");

macro_rules! refloat_width {
    (u8) => {
        1
    };
    (i8) => {
        1
    };
    (u16) => {
        2
    };
    (i16) => {
        2
    };
}

macro_rules! refloat_signed {
    (u8) => {
        false
    };
    (i8) => {
        true
    };
    (u16) => {
        false
    };
    (i16) => {
        true
    };
}

macro_rules! refloat_field {
    (num $id:ident ($slug:ident, $fid:literal, $off:literal, $ty:ident, $min:expr, $max:expr, $es:literal, $p:literal, $unit:ident, $grp:ident, $acc:ident, $eff:ident, $ord:literal, $help:ident, $sem:ident)) => {
        RefloatFieldSpec {
            id: SettingId::$id,
            field_id: $fid,
            offset: $off,
            width: refloat_width!($ty),
            signed: refloat_signed!($ty),
            semantic_per_wire: 1,
            minimum: $min,
            maximum: $max,
            wire_step: 1,
            editor_step: $es,
            precision: $p,
            unit: SettingUnit::$unit,
            kind: RefloatValueKind::Number,
            choices: &[],
            group: SettingGroup::$grp,
            access: SettingAccess::$acc,
            apply_effect: SettingApplyEffect::$eff,
            order: $ord,
            label_key: concat!("settings.refloat.", stringify!($slug), ".label"),
            help_key: $help,
            value_semantics_key: $sem,
        }
    };
    (scaled $id:ident ($slug:ident, $fid:literal, $off:literal, $ty:ident, $scale:literal, $min:expr, $max:expr, $es:literal, $p:literal, $unit:ident, $grp:ident, $acc:ident, $eff:ident, $ord:literal, $help:ident, $sem:ident)) => {
        RefloatFieldSpec {
            id: SettingId::$id,
            field_id: $fid,
            offset: $off,
            width: refloat_width!($ty),
            signed: refloat_signed!($ty),
            semantic_per_wire: $scale,
            minimum: $min,
            maximum: $max,
            wire_step: $scale,
            editor_step: $es,
            precision: $p,
            unit: SettingUnit::$unit,
            kind: RefloatValueKind::Number,
            choices: &[],
            group: SettingGroup::$grp,
            access: SettingAccess::$acc,
            apply_effect: SettingApplyEffect::$eff,
            order: $ord,
            label_key: concat!("settings.refloat.", stringify!($slug), ".label"),
            help_key: $help,
            value_semantics_key: $sem,
        }
    };
    (bool $id:ident ($slug:ident, $fid:literal, $off:literal, $grp:ident, $acc:ident, $eff:ident, $ord:literal, $help:ident, $sem:ident)) => {
        RefloatFieldSpec {
            id: SettingId::$id,
            field_id: $fid,
            offset: $off,
            width: 1,
            signed: false,
            semantic_per_wire: 1,
            minimum: 0,
            maximum: 1,
            wire_step: 1,
            editor_step: 1,
            precision: 0,
            unit: SettingUnit::Scalar,
            kind: RefloatValueKind::Boolean,
            choices: &[],
            group: SettingGroup::$grp,
            access: SettingAccess::$acc,
            apply_effect: SettingApplyEffect::$eff,
            order: $ord,
            label_key: concat!("settings.refloat.", stringify!($slug), ".label"),
            help_key: $help,
            value_semantics_key: $sem,
        }
    };
    (choice $id:ident ($slug:ident, $fid:literal, $off:literal, $max:literal, $ch:ident, $grp:ident, $acc:ident, $eff:ident, $ord:literal, $help:ident, $sem:ident)) => {
        RefloatFieldSpec {
            id: SettingId::$id,
            field_id: $fid,
            offset: $off,
            width: 1,
            signed: false,
            semantic_per_wire: 1,
            minimum: 0,
            maximum: $max,
            wire_step: 1,
            editor_step: 1,
            precision: 0,
            unit: SettingUnit::Scalar,
            kind: RefloatValueKind::Choice,
            choices: $ch,
            group: SettingGroup::$grp,
            access: SettingAccess::$acc,
            apply_effect: SettingApplyEffect::$eff,
            order: $ord,
            label_key: concat!("settings.refloat.", stringify!($slug), ".label"),
            help_key: $help,
            value_semantics_key: $sem,
        }
    };
}

macro_rules! refloat_catalog {
    ( $( $kind:ident $id:ident ( $($args:tt)* ); )* ) => {
        // 91 source-selected General settings. The 80 ride-feel/tune fields remain opaque.
        const FIELDS: &[RefloatFieldSpec] = &[
            $( refloat_field!($kind $id ( $($args)* )), )*
        ];

        const SUPPORTED_IDS: &[SettingId] = &[
            $( SettingId::$id, )*
        ];
    };
}

refloat_catalog! {
    scaled TiltbackSpeed (tiltback_speed, 0x9006, 83, u8, 10, 50, 1000, 50, 1, KilometresPerHour, Limits, Writable, Immediate, 0, HELP_PERSISTENT, None);
    num PwmTiltback (pwm_tiltback, 0x9005, 68, i16, 0, 99, 1, 0, PwmDutyPercent, Limits, Writable, Immediate, 1, HELP_PERSISTENT, None);
    num PushbackDutyAngle (pushback_duty_angle, 0x9102, 64, i16, 0, 3000, 100, 2, Degrees, Limits, Writable, Immediate, 2, HELP_PERSISTENT, None);
    num PushbackDutySpeed (pushback_duty_speed, 0x9103, 66, i16, 0, 3000, 50, 2, DegreesPerSecond, Limits, Writable, Immediate, 3, HELP_PERSISTENT, None);
    num PushbackReturnSpeed (pushback_return_speed, 0x9104, 84, i16, 0, 1000, 50, 2, DegreesPerSecond, Limits, Writable, Immediate, 4, HELP_PERSISTENT, None);
    bool PushbackDutyBeepEnabled (pushback_duty_beep_enabled, 0x9105, 70, Limits, Writable, Immediate, 5, HELP_PERSISTENT, None);
    bool PushbackPersistentFatalError (pushback_persistent_fatal_error, 0x9106, 86, Limits, Writable, Immediate, 6, HELP_PERSISTENT, None);
    num PushbackHighVoltageAngle (pushback_high_voltage_angle, 0x9107, 71, i16, 0, 3000, 100, 2, Degrees, Limits, Writable, Immediate, 7, HELP_PERSISTENT, None);
    num PushbackHighVoltageSpeed (pushback_high_voltage_speed, 0x9108, 73, i16, 0, 3000, 50, 2, DegreesPerSecond, Limits, Writable, Immediate, 8, HELP_PERSISTENT, None);
    num PushbackLowVoltageAngle (pushback_low_voltage_angle, 0x9109, 77, i16, 0, 3000, 100, 2, Degrees, Limits, Writable, Immediate, 9, HELP_PERSISTENT, None);
    num PushbackLowVoltageSpeed (pushback_low_voltage_speed, 0x910a, 79, i16, 0, 3000, 50, 2, DegreesPerSecond, Limits, Writable, Immediate, 10, HELP_PERSISTENT, None);
    num HapticsDutyFrequency (haptics_duty_frequency, 0x910b, 250, u16, 300, 1000, 20, 0, Hertz, Haptics, Writable, Immediate, 11, HELP_PERSISTENT, None);
    num HapticsDutyStrength (haptics_duty_strength, 0x910c, 252, i16, 0, 120, 5, 1, Volts, Haptics, Writable, Immediate, 12, HELP_PERSISTENT, None);
    num HapticsErrorFrequency (haptics_error_frequency, 0x910d, 254, u16, 300, 1000, 20, 0, Hertz, Haptics, Writable, Immediate, 13, HELP_PERSISTENT, None);
    num HapticsErrorStrength (haptics_error_strength, 0x910e, 256, i16, 0, 120, 5, 1, Volts, Haptics, Writable, Immediate, 14, HELP_PERSISTENT, None);
    num HapticsVibrateFrequency (haptics_vibrate_frequency, 0x910f, 258, u16, 10, 200, 5, 0, Hertz, Haptics, Writable, Immediate, 15, HELP_PERSISTENT, None);
    num HapticsVibrateStrength (haptics_vibrate_strength, 0x9110, 260, i16, 0, 250, 20, 1, Amperes, Haptics, Writable, Immediate, 16, HELP_PERSISTENT, None);
    num HapticsDutySolidOffset (haptics_duty_solid_offset, 0x9111, 262, i16, 0, 10000, 100, 2, Percent, Haptics, Writable, Immediate, 17, HELP_PERSISTENT, None);
    num HapticsCurrentThreshold (haptics_current_threshold, 0x9112, 264, i16, 0, 10000, 500, 2, Percent, Haptics, Writable, Immediate, 18, HELP_PERSISTENT, None);
    num HapticsMinStrength (haptics_min_strength, 0x9113, 266, i16, 0, 10000, 500, 2, Percent, Haptics, Writable, Immediate, 19, HELP_PERSISTENT, None);
    num HapticsMaxStrengthSpeed (haptics_max_strength_speed, 0x9114, 268, u8, 10, 100, 5, 0, KilometresPerHour, Haptics, Writable, Immediate, 20, HELP_PERSISTENT, None);
    num HapticsStrengthCurvature (haptics_strength_curvature, 0x9115, 269, i16, 0, 1000, 100, 3, Scalar, Haptics, Writable, Immediate, 21, HELP_PERSISTENT, None);
    choice RemoteReceiverType (remote_receiver_type, 0x9116, 99, 2, CHOICES_REMOTE, Remote, Writable, RestartRequired, 22, HELP_PERSISTENT, SEM_RECEIVER);
    num RemoteInputDeadband (remote_input_deadband, 0x9117, 103, i16, 0, 5000, 100, 2, Percent, Remote, Writable, Immediate, 23, HELP_PERSISTENT, None);
    bool LightingOn (lighting_on, 0x9118, 180, Lighting, Writable, Unspecified, 24, HELP_STARTUP, SEM_LIGHTING);
    bool LightingHeadlightsOn (lighting_headlights_on, 0x9119, 181, Lighting, Writable, Unspecified, 25, HELP_STARTUP, SEM_LIGHTING);
    choice LightingHeadlightsTransition (lighting_headlights_transition, 0x911a, 182, 3, CHOICES_TRANSITION, Lighting, Writable, Immediate, 26, HELP_PERSISTENT, SEM_LIGHTING);
    choice LightingDirectionTransition (lighting_direction_transition, 0x911b, 183, 3, CHOICES_TRANSITION, Lighting, Writable, Immediate, 27, HELP_PERSISTENT, SEM_LIGHTING);
    bool LightingLightsOffWhenLifted (lighting_lights_off_when_lifted, 0x911c, 184, Lighting, Writable, Immediate, 28, HELP_PERSISTENT, SEM_LIGHTING);
    bool LightingStatusOnFrontWhenLifted (lighting_status_on_front_when_lifted, 0x911d, 185, Lighting, Writable, Immediate, 29, HELP_PERSISTENT, SEM_LIGHTING);
    choice LightingFrontMode (lighting_front_mode, 0x911e, 186, 8, CHOICES_EFFECT, Lighting, Writable, Immediate, 30, HELP_PERSISTENT, SEM_LIGHTING);
    num LightingFrontBrightness (lighting_front_brightness, 0x911f, 187, i16, 0, 10000, 500, 2, Percent, Lighting, Writable, Immediate, 31, HELP_PERSISTENT, SEM_LIGHTING);
    choice LightingFrontColor1 (lighting_front_color1, 0x9120, 189, 31, CHOICES_PALETTE, Lighting, Writable, Immediate, 32, HELP_PERSISTENT, SEM_LIGHTING);
    choice LightingFrontColor2 (lighting_front_color2, 0x9121, 190, 31, CHOICES_PALETTE, Lighting, Writable, Immediate, 33, HELP_PERSISTENT, SEM_LIGHTING);
    num LightingFrontSpeed (lighting_front_speed, 0x9122, 191, i16, 0, 15000, 500, 3, Scalar, Lighting, Writable, Immediate, 34, HELP_PERSISTENT, SEM_LIGHTING);
    choice LightingRearMode (lighting_rear_mode, 0x9123, 193, 8, CHOICES_EFFECT, Lighting, Writable, Immediate, 35, HELP_PERSISTENT, SEM_LIGHTING);
    num LightingRearBrightness (lighting_rear_brightness, 0x9124, 194, i16, 0, 10000, 500, 2, Percent, Lighting, Writable, Immediate, 36, HELP_PERSISTENT, SEM_LIGHTING);
    choice LightingRearColor1 (lighting_rear_color1, 0x9125, 196, 31, CHOICES_PALETTE, Lighting, Writable, Immediate, 37, HELP_PERSISTENT, SEM_LIGHTING);
    choice LightingRearColor2 (lighting_rear_color2, 0x9126, 197, 31, CHOICES_PALETTE, Lighting, Writable, Immediate, 38, HELP_PERSISTENT, SEM_LIGHTING);
    num LightingRearSpeed (lighting_rear_speed, 0x9127, 198, i16, 0, 15000, 500, 3, Scalar, Lighting, Writable, Immediate, 39, HELP_PERSISTENT, SEM_LIGHTING);
    choice LightingHeadlightsMode (lighting_headlights_mode, 0x9128, 200, 8, CHOICES_EFFECT, Lighting, Writable, Immediate, 40, HELP_PERSISTENT, SEM_LIGHTING);
    num LightingHeadlightsBrightness (lighting_headlights_brightness, 0x9129, 201, i16, 0, 10000, 500, 2, Percent, Lighting, Writable, Immediate, 41, HELP_PERSISTENT, SEM_LIGHTING);
    choice LightingHeadlightsColor1 (lighting_headlights_color1, 0x912a, 203, 31, CHOICES_PALETTE, Lighting, Writable, Immediate, 42, HELP_PERSISTENT, SEM_LIGHTING);
    choice LightingHeadlightsColor2 (lighting_headlights_color2, 0x912b, 204, 31, CHOICES_PALETTE, Lighting, Writable, Immediate, 43, HELP_PERSISTENT, SEM_LIGHTING);
    num LightingHeadlightsSpeed (lighting_headlights_speed, 0x912c, 205, i16, 0, 15000, 500, 3, Scalar, Lighting, Writable, Immediate, 44, HELP_PERSISTENT, SEM_LIGHTING);
    choice LightingTaillightsMode (lighting_taillights_mode, 0x912d, 207, 8, CHOICES_EFFECT, Lighting, Writable, Immediate, 45, HELP_PERSISTENT, SEM_LIGHTING);
    num LightingTaillightsBrightness (lighting_taillights_brightness, 0x912e, 208, i16, 0, 10000, 500, 2, Percent, Lighting, Writable, Immediate, 46, HELP_PERSISTENT, SEM_LIGHTING);
    choice LightingTaillightsColor1 (lighting_taillights_color1, 0x912f, 210, 31, CHOICES_PALETTE, Lighting, Writable, Immediate, 47, HELP_PERSISTENT, SEM_LIGHTING);
    choice LightingTaillightsColor2 (lighting_taillights_color2, 0x9130, 211, 31, CHOICES_PALETTE, Lighting, Writable, Immediate, 48, HELP_PERSISTENT, SEM_LIGHTING);
    num LightingTaillightsSpeed (lighting_taillights_speed, 0x9131, 212, i16, 0, 15000, 500, 3, Scalar, Lighting, Writable, Immediate, 49, HELP_PERSISTENT, SEM_LIGHTING);
    num LightingStatusBrightnessHeadlightsOff (lighting_status_brightness_headlights_off, 0x9132, 214, i16, 0, 10000, 500, 2, Percent, Lighting, Writable, Immediate, 50, HELP_PERSISTENT, SEM_LIGHTING);
    num LightingStatusBrightnessHeadlightsOn (lighting_status_brightness_headlights_on, 0x9133, 216, i16, 0, 10000, 500, 2, Percent, Lighting, Writable, Immediate, 51, HELP_PERSISTENT, SEM_LIGHTING);
    bool LightingStatusShowSensorsWhileRunning (lighting_status_show_sensors_while_running, 0x9134, 218, Lighting, Writable, Immediate, 52, HELP_PERSISTENT, SEM_LIGHTING);
    num LightingStatusMotorUtilizationThreshold (lighting_status_motor_utilization_threshold, 0x9135, 219, i16, 1500, 10000, 500, 2, Percent, Lighting, Writable, Immediate, 53, HELP_PERSISTENT, SEM_LIGHTING);
    num LightingStatusRedBarPercentage (lighting_status_red_bar_percentage, 0x9136, 221, i16, 0, 5000, 500, 2, Percent, Lighting, Writable, Immediate, 54, HELP_PERSISTENT, SEM_LIGHTING);
    num LightingStatusIdleTimeout (lighting_status_idle_timeout, 0x9137, 223, u16, 0, 300, 10, 0, Scalar, Lighting, Writable, Immediate, 55, HELP_PERSISTENT, SEM_LIGHTING);
    choice LightingStatusIdleMode (lighting_status_idle_mode, 0x9138, 225, 8, CHOICES_EFFECT, Lighting, Writable, Immediate, 56, HELP_PERSISTENT, SEM_LIGHTING);
    num LightingStatusIdleBrightness (lighting_status_idle_brightness, 0x9139, 226, i16, 0, 10000, 500, 2, Percent, Lighting, Writable, Immediate, 57, HELP_PERSISTENT, SEM_LIGHTING);
    choice LightingStatusIdleColor1 (lighting_status_idle_color1, 0x913a, 228, 31, CHOICES_PALETTE, Lighting, Writable, Immediate, 58, HELP_PERSISTENT, SEM_LIGHTING);
    choice LightingStatusIdleColor2 (lighting_status_idle_color2, 0x913b, 229, 31, CHOICES_PALETTE, Lighting, Writable, Immediate, 59, HELP_PERSISTENT, SEM_LIGHTING);
    num LightingStatusIdleSpeed (lighting_status_idle_speed, 0x913c, 230, i16, 0, 15000, 500, 3, Scalar, Lighting, Writable, Immediate, 60, HELP_PERSISTENT, SEM_LIGHTING);
    bool PackageDisabled (package_disabled, 0x913d, 249, Hardware, ReadOnly, Unspecified, 61, HELP_PKG_DISABLE, None);
    num PushbackHv (pushback_hv, 0x913e, 75, i16, 0, 15000, 5, 2, Volts, Limits, ReadOnly, Unspecified, 62, HELP_VOLTAGE_BASIS, SEM_VOLTAGE_BASIS);
    num PushbackLv (pushback_lv, 0x913f, 81, i16, 0, 15000, 5, 2, Volts, Limits, ReadOnly, Unspecified, 63, HELP_VOLTAGE_BASIS, SEM_VOLTAGE_BASIS);
    num SensorsAdcchannel1 (sensors_adcchannel1, 0x9140, 44, i16, 0, 3300, 100, 3, Volts, Hardware, ReadOnly, Unspecified, 64, HELP_FOOTPAD_ADC, SEM_FOOTPAD_ADC);
    num SensorsAdcchannel2 (sensors_adcchannel2, 0x9141, 46, i16, 0, 3300, 100, 3, Volts, Hardware, ReadOnly, Unspecified, 65, HELP_FOOTPAD_ADC, SEM_FOOTPAD_ADC);
    bool SensorsSwapFootpadAdcs (sensors_swap_footpad_adcs, 0x9142, 247, Hardware, ReadOnly, Unspecified, 66, HELP_FOOTPAD_ADC, None);
    bool SensorsFootFaultBeepEnabled (sensors_foot_fault_beep_enabled, 0x9143, 48, Hardware, Writable, Immediate, 67, HELP_PERSISTENT, None);
    bool HardwareBeeperEnabled (hardware_beeper_enabled, 0x9144, 248, Hardware, Writable, Immediate, 68, HELP_PERSISTENT, None);
    choice LightingHardwareMode (lighting_hardware_mode, 0x9145, 232, 3, CHOICES_HW_MODE, Hardware, ReadOnly, RestartRequired, 69, HELP_WIRING_RO, SEM_LIGHTING);
    choice LightingHardwarePin (lighting_hardware_pin, 0x9146, 233, 2, CHOICES_PIN, Hardware, ReadOnly, RestartRequired, 70, HELP_WIRING_RO, SEM_LIGHTING);
    choice LightingHardwarePinConfig (lighting_hardware_pin_config, 0x9147, 234, 1, CHOICES_PIN_CONFIG, Hardware, ReadOnly, RestartRequired, 71, HELP_WIRING_RO, SEM_LIGHTING);
    choice LightingHardwareStatusOrder (lighting_hardware_status_order, 0x9148, 235, 3, CHOICES_LED_ORDER, Hardware, ReadOnly, RestartRequired, 72, HELP_WIRING_RO, SEM_LIGHTING);
    num LightingHardwareStatusCount (lighting_hardware_status_count, 0x9149, 236, u8, 0, 30, 1, 0, Scalar, Hardware, ReadOnly, RestartRequired, 73, HELP_WIRING_RO, SEM_LIGHTING);
    choice LightingHardwareStatusColorOrder (lighting_hardware_status_color_order, 0x914a, 237, 3, CHOICES_COLOR_ORDER, Hardware, ReadOnly, RestartRequired, 74, HELP_WIRING_RO, SEM_LIGHTING);
    bool LightingHardwareStatusReverse (lighting_hardware_status_reverse, 0x914b, 238, Hardware, ReadOnly, RestartRequired, 75, HELP_WIRING_RO, SEM_LIGHTING);
    choice LightingHardwareFrontOrder (lighting_hardware_front_order, 0x914c, 239, 3, CHOICES_LED_ORDER, Hardware, ReadOnly, RestartRequired, 76, HELP_WIRING_RO, SEM_LIGHTING);
    num LightingHardwareFrontCount (lighting_hardware_front_count, 0x914d, 240, u8, 0, 30, 1, 0, Scalar, Hardware, ReadOnly, RestartRequired, 77, HELP_WIRING_RO, SEM_LIGHTING);
    choice LightingHardwareFrontColorOrder (lighting_hardware_front_color_order, 0x914e, 241, 3, CHOICES_COLOR_ORDER, Hardware, ReadOnly, RestartRequired, 78, HELP_WIRING_RO, SEM_LIGHTING);
    bool LightingHardwareFrontReverse (lighting_hardware_front_reverse, 0x914f, 242, Hardware, ReadOnly, RestartRequired, 79, HELP_WIRING_RO, SEM_LIGHTING);
    choice LightingHardwareRearOrder (lighting_hardware_rear_order, 0x9150, 243, 3, CHOICES_LED_ORDER, Hardware, ReadOnly, RestartRequired, 80, HELP_WIRING_RO, SEM_LIGHTING);
    num LightingHardwareRearCount (lighting_hardware_rear_count, 0x9151, 244, u8, 0, 30, 1, 0, Scalar, Hardware, ReadOnly, RestartRequired, 81, HELP_WIRING_RO, SEM_LIGHTING);
    choice LightingHardwareRearColorOrder (lighting_hardware_rear_color_order, 0x9152, 245, 3, CHOICES_COLOR_ORDER, Hardware, ReadOnly, RestartRequired, 82, HELP_WIRING_RO, SEM_LIGHTING);
    bool LightingHardwareRearReverse (lighting_hardware_rear_reverse, 0x9153, 246, Hardware, ReadOnly, RestartRequired, 83, HELP_WIRING_RO, SEM_LIGHTING);
    bool BmsEnabled (bms_enabled, 0x9154, 271, Battery, Writable, RestartRequired, 84, HELP_PERSISTENT, SEM_BMS);
    num BmsCellLvThreshold (bms_cell_lv_threshold, 0x9155, 272, i16, 2500, 4500, 100, 3, Volts, Battery, Writable, Immediate, 85, HELP_PERSISTENT, SEM_BMS);
    num BmsCellHvThreshold (bms_cell_hv_threshold, 0x9156, 274, i16, 2500, 4500, 100, 3, Volts, Battery, Writable, Immediate, 86, HELP_PERSISTENT, SEM_BMS);
    num BmsCellBalanceThreshold (bms_cell_balance_threshold, 0x9157, 276, i16, 10, 1000, 50, 3, Volts, Battery, Writable, Immediate, 87, HELP_PERSISTENT, SEM_BMS);
    num BmsCellHtThreshold (bms_cell_ht_threshold, 0x9158, 278, i8, 0, 60, 5, 0, Celsius, Battery, Writable, Immediate, 88, HELP_PERSISTENT, SEM_BMS);
    num BmsCellLtThreshold (bms_cell_lt_threshold, 0x9159, 279, i8, -20, 20, 1, 0, Celsius, Battery, Writable, Immediate, 89, HELP_PERSISTENT, SEM_BMS);
    num BmsBmsHtThreshold (bms_bms_ht_threshold, 0x915a, 280, i8, 0, 80, 5, 0, Celsius, Battery, Writable, Immediate, 90, HELP_PERSISTENT, SEM_BMS);
}

pub(crate) const fn supported_setting_ids() -> &'static [SettingId] {
    SUPPORTED_IDS
}

fn spec(id: SettingId) -> Option<&'static RefloatFieldSpec> {
    FIELDS.iter().find(|field| field.id == id)
}

pub(crate) fn field_id(id: SettingId) -> Option<u16> {
    spec(id).map(|field| field.field_id)
}
pub(crate) fn access(id: SettingId) -> SettingAccess {
    spec(id).map_or(SettingAccess::ReadOnly, |field| field.access)
}
pub(crate) fn apply_effect(id: SettingId) -> SettingApplyEffect {
    spec(id).map_or(SettingApplyEffect::Unspecified, |field| field.apply_effect)
}
/// Applicability of lighting settings under the configured Refloat LED mode.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RefloatSettingApplicability {
    /// The current LED mode uses this setting.
    Applicable,
    /// The setting is valid but LED output is disabled.
    ConfiguredButInactive,
    /// The selected external controller ignores this setting.
    ExternalControllerIgnoresSetting,
    /// The LED mode is unknown or unsupported.
    UnknownHardware,
    /// The setting is independent of LED mode.
    NotLighting,
}

/// Projects the observed package's LED routing mode without exposing wire data.
pub(crate) fn lighting_mode(config: &RefloatSettings) -> crate::RefloatLightingMode {
    match spec(SettingId::LightingHardwareMode).and_then(|field| read_raw(&config.bytes, field)) {
        Some(0) => crate::RefloatLightingMode::Off,
        Some(1) => crate::RefloatLightingMode::Internal,
        Some(2) => crate::RefloatLightingMode::External,
        Some(3) => crate::RefloatLightingMode::InternalAndExternal,
        _ => crate::RefloatLightingMode::Unknown,
    }
}

/// Reports mode-dependent LED applicability from the complete observed config.
pub(crate) fn applicability(
    id: SettingId,
    mode: crate::RefloatLightingMode,
) -> RefloatSettingApplicability {
    let Some(field) = spec(id) else {
        return RefloatSettingApplicability::UnknownHardware;
    };
    if field.group != SettingGroup::Lighting {
        return RefloatSettingApplicability::NotLighting;
    }
    match mode {
        crate::RefloatLightingMode::Off => RefloatSettingApplicability::ConfiguredButInactive,
        crate::RefloatLightingMode::Internal | crate::RefloatLightingMode::InternalAndExternal => {
            RefloatSettingApplicability::Applicable
        }
        crate::RefloatLightingMode::External => match id {
            SettingId::LightingOn
            | SettingId::LightingHeadlightsOn
            | SettingId::LightingFrontBrightness
            | SettingId::LightingHeadlightsBrightness
            | SettingId::LightingStatusBrightnessHeadlightsOff
            | SettingId::LightingStatusBrightnessHeadlightsOn => {
                RefloatSettingApplicability::Applicable
            }
            _ => RefloatSettingApplicability::ExternalControllerIgnoresSetting,
        },
        crate::RefloatLightingMode::Unknown => RefloatSettingApplicability::UnknownHardware,
    }
}

pub(crate) fn control(id: SettingId) -> Option<SettingControl> {
    let field = spec(id)?;
    Some(match field.kind {
        RefloatValueKind::Boolean => SettingControl::Boolean,
        RefloatValueKind::Choice => SettingControl::Choices(
            field
                .choices
                .iter()
                .enumerate()
                .filter_map(|(index, _)| {
                    Some(SettingChoice {
                        id: u16::try_from(index).ok()?.checked_add(1)?,
                        label_key: choice_label_key(field.id, index),
                        writable: field.access == SettingAccess::Writable,
                    })
                })
                .collect(),
        ),
        RefloatValueKind::Number => SettingControl::Number {
            minimum: field.minimum,
            maximum: field.maximum,
            step: field.wire_step,
            editor_step: field.editor_step,
            precision: field.precision,
            unit: field.unit,
            can_disable: match field.id {
                SettingId::PwmTiltback | SettingId::TiltbackSpeed => true,
                _ => false,
            },
        },
    })
}

/// Normalizes a shared readback entry. Readback values are already semantic
/// integers, unlike serializer-native values decoded by [`RefloatSettings::value`].
pub(crate) fn normalize_raw(id: SettingId, raw: i64) -> Option<DeviceSettingValue> {
    let field = spec(id)?;
    let raw = i32::try_from(raw).ok()?;
    match field.kind {
        RefloatValueKind::Boolean => match raw {
            0 => Some(DeviceSettingValue::Boolean(false)),
            1 => Some(DeviceSettingValue::Boolean(true)),
            _ => None,
        },
        RefloatValueKind::Choice => {
            if raw <= 0 || usize::try_from(raw).ok()? > field.choices.len() {
                return None;
            }
            Some(DeviceSettingValue::Choice(u16::try_from(raw).ok()?))
        }
        RefloatValueKind::Number if id == SettingId::PwmTiltback => {
            if raw == 100 {
                Some(DeviceSettingValue::Disabled)
            } else if accepts(id, DeviceSettingValue::Number(raw)) {
                Some(DeviceSettingValue::Number(raw))
            } else {
                None
            }
        }
        RefloatValueKind::Number if id == SettingId::TiltbackSpeed => {
            if raw == 0 {
                Some(DeviceSettingValue::Disabled)
            } else if accepts(id, DeviceSettingValue::Number(raw)) {
                Some(DeviceSettingValue::Number(raw))
            } else {
                None
            }
        }
        RefloatValueKind::Number if accepts(id, DeviceSettingValue::Number(raw)) => {
            Some(DeviceSettingValue::Number(raw))
        }
        RefloatValueKind::Number => None,
    }
}

fn decode_wire_value(id: SettingId, raw: i32) -> Option<DeviceSettingValue> {
    let field = spec(id)?;
    match field.kind {
        RefloatValueKind::Boolean => match raw {
            0 => Some(DeviceSettingValue::Boolean(false)),
            1 => Some(DeviceSettingValue::Boolean(true)),
            _ => None,
        },
        RefloatValueKind::Choice => {
            let id = u16::try_from(raw).ok()?.checked_add(1)?;
            if usize::from(id) <= field.choices.len() {
                Some(DeviceSettingValue::Choice(id))
            } else {
                None
            }
        }
        RefloatValueKind::Number if id == SettingId::PwmTiltback => {
            if raw == 1000 {
                Some(DeviceSettingValue::Disabled)
            } else if (0..=990).contains(&raw) && raw % 10 == 0 {
                Some(DeviceSettingValue::Number(raw / 10))
            } else {
                None
            }
        }
        RefloatValueKind::Number if id == SettingId::TiltbackSpeed => {
            if raw == 0 {
                Some(DeviceSettingValue::Disabled)
            } else {
                let value = raw.checked_mul(field.semantic_per_wire)?;
                if accepts(id, DeviceSettingValue::Number(value)) {
                    Some(DeviceSettingValue::Number(value))
                } else {
                    None
                }
            }
        }
        RefloatValueKind::Number => {
            let value = raw.checked_mul(field.semantic_per_wire)?;
            if accepts(id, DeviceSettingValue::Number(value)) {
                Some(DeviceSettingValue::Number(value))
            } else {
                None
            }
        }
    }
}

const REMOTE_CHOICES: &[&str] = &[
    "settings.refloat.choice.receiver.none",
    "settings.refloat.choice.receiver.uart",
    "settings.refloat.choice.receiver.ppm",
];
const TRANSITION_CHOICES: &[&str] = &[
    "settings.refloat.choice.transition.fade",
    "settings.refloat.choice.transition.fade_out_in",
    "settings.refloat.choice.transition.cipher",
    "settings.refloat.choice.transition.mono_cipher",
];
const LIGHTING_EFFECT_CHOICES: &[&str] = &[
    "settings.refloat.choice.effect.solid",
    "settings.refloat.choice.effect.fade",
    "settings.refloat.choice.effect.pulse",
    "settings.refloat.choice.effect.strobe",
    "settings.refloat.choice.effect.knight_rider",
    "settings.refloat.choice.effect.felony",
    "settings.refloat.choice.effect.rainbow_cycle",
    "settings.refloat.choice.effect.rainbow_fade",
    "settings.refloat.choice.effect.rainbow_roll",
];
const PALETTE_CHOICES: &[&str] = &[
    "settings.refloat.choice.palette.black",
    "settings.refloat.choice.palette.white_full",
    "settings.refloat.choice.palette.white_rgb",
    "settings.refloat.choice.palette.white_single",
    "settings.refloat.choice.palette.red",
    "settings.refloat.choice.palette.ferrari",
    "settings.refloat.choice.palette.flame",
    "settings.refloat.choice.palette.coral",
    "settings.refloat.choice.palette.sunset",
    "settings.refloat.choice.palette.sunrise",
    "settings.refloat.choice.palette.gold",
    "settings.refloat.choice.palette.orange",
    "settings.refloat.choice.palette.yellow",
    "settings.refloat.choice.palette.banana",
    "settings.refloat.choice.palette.lime",
    "settings.refloat.choice.palette.acid",
    "settings.refloat.choice.palette.sage",
    "settings.refloat.choice.palette.green",
    "settings.refloat.choice.palette.mint",
    "settings.refloat.choice.palette.tiffany",
    "settings.refloat.choice.palette.cyan",
    "settings.refloat.choice.palette.steel",
    "settings.refloat.choice.palette.sky",
    "settings.refloat.choice.palette.azure",
    "settings.refloat.choice.palette.sapphire",
    "settings.refloat.choice.palette.blue",
    "settings.refloat.choice.palette.violet",
    "settings.refloat.choice.palette.amethyst",
    "settings.refloat.choice.palette.magenta",
    "settings.refloat.choice.palette.pink",
    "settings.refloat.choice.palette.fuchsia",
    "settings.refloat.choice.palette.lavender",
];
const HARDWARE_MODE_CHOICES: &[&str] = &[
    "settings.refloat.choice.hardware_mode.off",
    "settings.refloat.choice.hardware_mode.internal",
    "settings.refloat.choice.hardware_mode.external",
    "settings.refloat.choice.hardware_mode.internal_and_external",
];
const PIN_CHOICES: &[&str] = &[
    "settings.refloat.choice.hardware_pin.servo",
    "settings.refloat.choice.hardware_pin.dedicated_led",
    "settings.refloat.choice.hardware_pin.jetfleet_f6_v1",
];
const PIN_CONFIG_CHOICES: &[&str] = &[
    "settings.refloat.choice.pin_config.pullup_5v",
    "settings.refloat.choice.pin_config.no_pullup",
];
const LED_ORDER_CHOICES: &[&str] = &[
    "settings.refloat.choice.led_order.not_present",
    "settings.refloat.choice.led_order.first",
    "settings.refloat.choice.led_order.second",
    "settings.refloat.choice.led_order.third",
];
const COLOR_ORDER_CHOICES: &[&str] = &[
    "settings.refloat.choice.color_order.grb",
    "settings.refloat.choice.color_order.grbw",
    "settings.refloat.choice.color_order.rgb",
    "settings.refloat.choice.color_order.wrgb",
];

fn choice_label_key(id: SettingId, index: usize) -> &'static str {
    // Shared semantic choice groups keep repeated palettes/effects consistent.
    let choices = match id {
        SettingId::RemoteReceiverType => REMOTE_CHOICES,
        SettingId::LightingHeadlightsTransition | SettingId::LightingDirectionTransition => {
            TRANSITION_CHOICES
        }
        SettingId::LightingFrontMode
        | SettingId::LightingRearMode
        | SettingId::LightingHeadlightsMode
        | SettingId::LightingTaillightsMode
        | SettingId::LightingStatusIdleMode => LIGHTING_EFFECT_CHOICES,
        SettingId::LightingFrontColor1
        | SettingId::LightingFrontColor2
        | SettingId::LightingRearColor1
        | SettingId::LightingRearColor2
        | SettingId::LightingHeadlightsColor1
        | SettingId::LightingHeadlightsColor2
        | SettingId::LightingTaillightsColor1
        | SettingId::LightingTaillightsColor2
        | SettingId::LightingStatusIdleColor1
        | SettingId::LightingStatusIdleColor2 => PALETTE_CHOICES,
        SettingId::LightingHardwareMode => HARDWARE_MODE_CHOICES,
        SettingId::LightingHardwarePin => PIN_CHOICES,
        SettingId::LightingHardwarePinConfig => PIN_CONFIG_CHOICES,
        SettingId::LightingHardwareStatusOrder
        | SettingId::LightingHardwareFrontOrder
        | SettingId::LightingHardwareRearOrder => LED_ORDER_CHOICES,
        SettingId::LightingHardwareStatusColorOrder
        | SettingId::LightingHardwareFrontColorOrder
        | SettingId::LightingHardwareRearColorOrder => COLOR_ORDER_CHOICES,
        _ => &[],
    };
    choices
        .get(index)
        .copied()
        .unwrap_or("settings.refloat.choice.unknown")
}

pub(crate) fn descriptor(id: SettingId) -> Option<SettingDescriptor> {
    let field = spec(id)?;
    Some(SettingDescriptor {
        id,
        label_key: field.label_key,
        help_key: field.help_key,
        value_semantics_key: field.value_semantics_key,
        group: field.group,
        order: field.order,
        control: control(id)?,
        access: field.access,
        write_verification: VerificationStatus::SourceVerified,
        completion: SettingCompletionStrategy::MatchingReadback,
        apply_effect: apply_effect(id),
    })
}

pub(crate) fn accepts(id: SettingId, value: DeviceSettingValue) -> bool {
    control(id).is_some_and(|control| control.accepts_value(value))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub(crate) enum RefloatSettingsError {
    #[error("unsupported Refloat custom-config length")]
    UnsupportedLength,
    #[error("unsupported Refloat custom-config signature")]
    UnsupportedSignature,
    #[error("unsupported Refloat setting")]
    UnsupportedSetting,
    #[error("invalid Refloat setting value")]
    InvalidValue,
    #[error("inconsistent Refloat settings combination")]
    InvalidCombination,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct RefloatSettings {
    bytes: [u8; REFLOAT_CONFIG_LEN],
}

impl RefloatSettings {
    pub(crate) fn is_same_except_default(&self, other: &Self) -> bool {
        self.bytes()
            .iter()
            .zip(other.bytes().iter())
            .enumerate()
            .all(|(i, (a, b))| a == b || (i == REFLOAT_CONFIG_LEN - 1 && *a == 1 && *b == 0))
    }
    pub(crate) fn decode(bytes: &[u8]) -> Result<Self, RefloatSettingsError> {
        if bytes.len() != REFLOAT_CONFIG_LEN {
            return Err(RefloatSettingsError::UnsupportedLength);
        }
        if bytes.get(..4) != Some(SIGNATURE.as_slice()) {
            return Err(RefloatSettingsError::UnsupportedSignature);
        }
        let mut image = [0; REFLOAT_CONFIG_LEN];
        image.copy_from_slice(bytes);
        Ok(Self { bytes: image })
    }
    pub(crate) const fn bytes(&self) -> &[u8; REFLOAT_CONFIG_LEN] {
        &self.bytes
    }
    pub(crate) fn value(&self, id: SettingId) -> Option<DeviceSettingValue> {
        let raw = read_raw(&self.bytes, spec(id)?)?;
        decode_wire_value(id, raw)
    }
    pub(crate) fn changed(
        &self,
        id: SettingId,
        value: DeviceSettingValue,
    ) -> Result<Self, RefloatSettingsError> {
        let f = spec(id).ok_or(RefloatSettingsError::UnsupportedSetting)?;
        if !accepts(id, value) {
            return Err(RefloatSettingsError::InvalidValue);
        }
        let raw = match (f.kind, value) {
            (RefloatValueKind::Boolean, DeviceSettingValue::Boolean(v)) => i32::from(v),
            (RefloatValueKind::Choice, DeviceSettingValue::Choice(v)) => i32::from(v - 1),
            (RefloatValueKind::Number, DeviceSettingValue::Number(v))
                if id == SettingId::PwmTiltback =>
            {
                v.checked_mul(10)
                    .ok_or(RefloatSettingsError::InvalidValue)?
            }
            (RefloatValueKind::Number, DeviceSettingValue::Number(v))
                if id == SettingId::TiltbackSpeed =>
            {
                v / 10
            }
            (RefloatValueKind::Number, DeviceSettingValue::Number(v)) => v / f.semantic_per_wire,
            (RefloatValueKind::Number, DeviceSettingValue::Disabled)
                if id == SettingId::PwmTiltback =>
            {
                1000
            }
            (RefloatValueKind::Number, DeviceSettingValue::Disabled)
                if id == SettingId::TiltbackSpeed =>
            {
                0
            }
            _ => return Err(RefloatSettingsError::InvalidValue),
        };
        let mut updated = self.clone();
        write_raw(&mut updated.bytes, f, raw)?;
        updated.validate_couplings()?;
        Ok(updated)
    }
    fn validate_couplings(&self) -> Result<(), RefloatSettingsError> {
        let raw = |id| spec(id).and_then(|f| read_raw(&self.bytes, f));
        if raw(SettingId::RemoteReceiverType) == Some(2)
            && raw(SettingId::HardwareBeeperEnabled) == Some(1)
        {
            return Err(RefloatSettingsError::InvalidCombination);
        }
        if let (Some(low), Some(high)) = (
            raw(SettingId::BmsCellLtThreshold),
            raw(SettingId::BmsCellHtThreshold),
        ) && low > high
        {
            return Err(RefloatSettingsError::InvalidCombination);
        }
        if let (Some(low), Some(high)) = (
            raw(SettingId::BmsCellLvThreshold),
            raw(SettingId::BmsCellHvThreshold),
        ) && low >= high
        {
            return Err(RefloatSettingsError::InvalidCombination);
        }
        Ok(())
    }
    pub(crate) fn write_command_payload(&self) -> [u8; REFLOAT_CONFIG_LEN + 2] {
        let mut p = [0; REFLOAT_CONFIG_LEN + 2];
        p[0] = 95;
        p[1] = 0;
        p[2..].copy_from_slice(&self.bytes);
        p
    }
}

fn read_raw(bytes: &[u8], f: &RefloatFieldSpec) -> Option<i32> {
    match f.width {
        1 => {
            let b = *bytes.get(f.offset)?;
            Some(if f.signed {
                i32::from(i8::from_be_bytes([b]))
            } else {
                i32::from(b)
            })
        }
        2 => {
            let b: [u8; 2] = bytes
                .get(f.offset..f.offset.checked_add(2)?)?
                .try_into()
                .ok()?;
            Some(if f.signed {
                i32::from(i16::from_be_bytes(b))
            } else {
                i32::from(u16::from_be_bytes(b))
            })
        }
        _ => None,
    }
}
fn write_raw(
    bytes: &mut [u8],
    f: &RefloatFieldSpec,
    value: i32,
) -> Result<(), RefloatSettingsError> {
    match (f.width, f.signed) {
        (1, false) => {
            *bytes
                .get_mut(f.offset)
                .ok_or(RefloatSettingsError::InvalidValue)? =
                u8::try_from(value).map_err(|_| RefloatSettingsError::InvalidValue)?;
        }
        (1, true) => {
            *bytes
                .get_mut(f.offset)
                .ok_or(RefloatSettingsError::InvalidValue)? = i8::try_from(value)
                .map_err(|_| RefloatSettingsError::InvalidValue)?
                .cast_unsigned();
        }
        (2, false) => {
            let b = u16::try_from(value)
                .map_err(|_| RefloatSettingsError::InvalidValue)?
                .to_be_bytes();
            bytes
                .get_mut(f.offset..f.offset + 2)
                .ok_or(RefloatSettingsError::InvalidValue)?
                .copy_from_slice(&b);
        }
        (2, true) => {
            let b = i16::try_from(value)
                .map_err(|_| RefloatSettingsError::InvalidValue)?
                .to_be_bytes();
            bytes
                .get_mut(f.offset..f.offset + 2)
                .ok_or(RefloatSettingsError::InvalidValue)?
                .copy_from_slice(&b);
        }
        _ => return Err(RefloatSettingsError::InvalidValue),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // Independently serialized by Refloat 1.3.0's pinned C implementation.
    const DEFAULT_CONFIG: &[u8; REFLOAT_CONFIG_LEN] =
        include_bytes!("../tests/fixtures/refloat-settings/refloat-1.3.0-default.bin");

    #[test]
    fn independent_default_fixture_decodes_the_complete_supported_catalog() {
        assert_eq!(&DEFAULT_CONFIG[..4], &SIGNATURE);
        assert_eq!(supported_setting_ids().len(), 91);
        let config = RefloatSettings::decode(DEFAULT_CONFIG).expect("pinned default image");
        for id in supported_setting_ids() {
            assert!(field_id(*id).is_some(), "missing field id for {id:?}");
            assert!(descriptor(*id).is_some(), "missing descriptor for {id:?}");
            assert!(
                config.value(*id).is_some(),
                "unrecognized default for {id:?}"
            );
        }
        assert_eq!(
            config.value(SettingId::PwmTiltback),
            Some(DeviceSettingValue::Number(80))
        );
        assert_eq!(
            config.value(SettingId::TiltbackSpeed),
            Some(DeviceSettingValue::Disabled)
        );
    }

    #[test]
    fn same_value_roundtrip_preserves_every_field_in_the_complete_image() {
        let original = RefloatSettings::decode(DEFAULT_CONFIG).expect("pinned default image");
        for id in supported_setting_ids() {
            let value = original.value(*id).expect("default field decodes");
            let changed = original
                .changed(*id, value)
                .expect("same field value is encodable");
            assert_eq!(
                changed.bytes(),
                original.bytes(),
                "same-value rewrite for {id:?}"
            );
        }
    }

    #[test]
    fn one_field_changes_preserve_every_other_byte_including_deferred_tunes() {
        let original = RefloatSettings::decode(DEFAULT_CONFIG).expect("pinned default image");
        let id = SettingId::HapticsDutyFrequency;
        let field = spec(id).expect("haptic catalog field");
        let changed = original
            .changed(id, DeviceSettingValue::Number(520))
            .expect("valid frequency");
        assert_eq!(changed.value(id), Some(DeviceSettingValue::Number(520)));
        for offset in 0..REFLOAT_CONFIG_LEN {
            if !(field.offset..field.offset + usize::from(field.width)).contains(&offset) {
                assert_eq!(
                    changed.bytes()[offset],
                    original.bytes()[offset],
                    "unexpected byte change at {offset}"
                );
            }
        }
        // These offsets contain deferred ride-feel fields; they stay opaque.
        for offset in [4, 6, 42, 43, 50, 52, 54, 56, 58, 60, 62] {
            assert_eq!(changed.bytes()[offset], original.bytes()[offset]);
        }
    }

    #[test]
    fn reads_ignore_editor_step_but_writes_require_exact_wire_representability() {
        let original = RefloatSettings::decode(DEFAULT_CONFIG).expect("pinned default image");
        let speed = spec(SettingId::TiltbackSpeed).expect("speed field");
        let mut bytes = *DEFAULT_CONFIG;
        write_raw(&mut bytes, speed, 53).expect("in-bounds raw speed");
        let observed = RefloatSettings::decode(&bytes).expect("valid complete config");
        assert_eq!(
            observed.value(SettingId::TiltbackSpeed),
            Some(DeviceSettingValue::Number(530))
        );
        assert!(accepts(
            SettingId::TiltbackSpeed,
            DeviceSettingValue::Number(530)
        ));
        assert!(!accepts(
            SettingId::TiltbackSpeed,
            DeviceSettingValue::Number(531)
        ));
        assert!(!accepts(
            SettingId::TiltbackSpeed,
            DeviceSettingValue::Number(525)
        ));
        assert_eq!(
            original.value(SettingId::TiltbackSpeed),
            Some(DeviceSettingValue::Disabled)
        );
    }

    #[test]
    fn serializer_quantum_and_editor_increment_are_separate() {
        let offset = spec(SettingId::HapticsDutySolidOffset).expect("solid offset field");
        assert_eq!(offset.wire_step, 1);
        assert_eq!(offset.editor_step, 100);
        assert!(accepts(
            SettingId::HapticsDutySolidOffset,
            DeviceSettingValue::Number(101),
        ));
        let control = control(SettingId::HapticsDutySolidOffset).expect("numeric control");
        match control {
            SettingControl::Number {
                step,
                editor_step,
                precision,
                ..
            } => {
                assert_eq!(step, 1);
                assert_eq!(editor_step, 100);
                assert_eq!(precision, 2);
            }
            _ => panic!("expected fixed-point number control"),
        }
    }

    #[test]
    fn semantic_readback_normalizes_all_catalog_fields() {
        let config = RefloatSettings::decode(DEFAULT_CONFIG).expect("pinned default image");
        for id in supported_setting_ids() {
            let field = spec(*id).expect("catalog field");
            let raw_wire = read_raw(config.bytes(), field).expect("field bytes");
            let value = decode_wire_value(*id, raw_wire).expect("wire value decodes");
            let raw_semantic = match value {
                DeviceSettingValue::Number(value) => i64::from(value),
                DeviceSettingValue::Boolean(value) => i64::from(value),
                DeviceSettingValue::Choice(value) => i64::from(value),
                DeviceSettingValue::Disabled if *id == SettingId::PwmTiltback => 100,
                DeviceSettingValue::Disabled if *id == SettingId::TiltbackSpeed => 0,
                DeviceSettingValue::Disabled => panic!("unexpected disabled field {id:?}"),
            };
            assert_eq!(
                normalize_raw(*id, raw_semantic),
                Some(value),
                "semantic normalization for {id:?}"
            );
        }
        assert_eq!(
            normalize_raw(SettingId::PwmTiltback, 80),
            Some(DeviceSettingValue::Number(80))
        );
        assert_eq!(
            normalize_raw(SettingId::PwmTiltback, 100),
            Some(DeviceSettingValue::Disabled)
        );
        assert_eq!(
            normalize_raw(SettingId::TiltbackSpeed, 50),
            Some(DeviceSettingValue::Number(50))
        );
        assert_eq!(
            normalize_raw(SettingId::TiltbackSpeed, 0),
            Some(DeviceSettingValue::Disabled)
        );
        assert_eq!(normalize_raw(SettingId::TiltbackSpeed, 40), None);
        assert_eq!(normalize_raw(SettingId::TiltbackSpeed, 55), None);
        assert_eq!(normalize_raw(SettingId::RemoteReceiverType, 0), None);
        assert_eq!(normalize_raw(SettingId::RemoteReceiverType, 4), None);
    }

    #[test]
    fn shared_control_and_codec_acceptance_have_the_same_value_domain() {
        let config = RefloatSettings::decode(DEFAULT_CONFIG).expect("pinned default image");
        for id in supported_setting_ids() {
            let value = config.value(*id).expect("fixture semantic value");
            let control = control(*id).expect("shared control");
            assert_eq!(
                accepts(*id, value),
                control.accepts_value(value),
                "value-domain parity for {id:?}"
            );
        }

        // A read-only choice remains decodable and semantically valid without
        // being advertised as writable by its descriptor.
        let id = SettingId::LightingHardwareMode;
        assert_eq!(access(id), SettingAccess::ReadOnly);
        assert!(accepts(id, DeviceSettingValue::Choice(1)));
        assert!(descriptor(id).is_some_and(|row| row.access == SettingAccess::ReadOnly));
    }

    #[test]
    fn pwm_keeps_whole_percent_precision_and_explicit_disabled_sentinel() {
        let original = RefloatSettings::decode(DEFAULT_CONFIG).expect("pinned default image");
        let changed = original
            .changed(SettingId::PwmTiltback, DeviceSettingValue::Number(81))
            .expect("whole percent");
        assert_eq!(
            read_raw(changed.bytes(), spec(SettingId::PwmTiltback).unwrap()),
            Some(810)
        );
        assert_eq!(
            changed.value(SettingId::PwmTiltback),
            Some(DeviceSettingValue::Number(81))
        );
        assert_eq!(
            original
                .changed(SettingId::PwmTiltback, DeviceSettingValue::Disabled)
                .unwrap()
                .value(SettingId::PwmTiltback),
            Some(DeviceSettingValue::Disabled)
        );
        assert!(!accepts(
            SettingId::PwmTiltback,
            DeviceSettingValue::Number(100)
        ));
    }

    #[test]
    fn enums_are_opaque_one_based_choices_and_unknown_bytes_stay_unknown() {
        let original = RefloatSettings::decode(DEFAULT_CONFIG).expect("pinned default image");
        let id = SettingId::RemoteReceiverType;
        match original.value(id) {
            Some(DeviceSettingValue::Choice(choice)) => assert!(choice > 0),
            other => panic!("expected known receiver choice, got {other:?}"),
        }
        assert!(!accepts(id, DeviceSettingValue::Choice(0)));
        assert!(!accepts(id, DeviceSettingValue::Choice(u16::MAX)));
        let mut bytes = *DEFAULT_CONFIG;
        let field = spec(id).expect("remote field");
        write_raw(&mut bytes, field, 255).expect("one-byte raw enum");
        assert_eq!(RefloatSettings::decode(&bytes).unwrap().value(id), None);

        let boolean_id = SettingId::LightingOn;
        let mut bytes = *DEFAULT_CONFIG;
        write_raw(
            &mut bytes,
            spec(boolean_id).expect("lighting boolean field"),
            2,
        )
        .expect("one-byte raw boolean");
        assert_eq!(
            RefloatSettings::decode(&bytes).unwrap().value(boolean_id),
            None
        );
        assert_eq!(normalize_raw(boolean_id, 2), None);
    }

    #[test]
    fn signed_low_temperature_roundtrips_as_signed_int8() {
        let original = RefloatSettings::decode(DEFAULT_CONFIG).expect("pinned default image");
        let changed = original
            .changed(
                SettingId::BmsCellLtThreshold,
                DeviceSettingValue::Number(-10),
            )
            .expect("valid low temperature");
        assert_eq!(
            read_raw(
                changed.bytes(),
                spec(SettingId::BmsCellLtThreshold).unwrap()
            ),
            Some(-10)
        );
        assert_eq!(
            changed.value(SettingId::BmsCellLtThreshold),
            Some(DeviceSettingValue::Number(-10))
        );
    }

    #[test]
    fn coupled_bms_and_ppm_beeper_values_are_validated_without_mutating_other_fields() {
        let original = RefloatSettings::decode(DEFAULT_CONFIG).expect("pinned default image");
        assert_eq!(
            original.changed(
                SettingId::BmsCellLvThreshold,
                DeviceSettingValue::Number(4_400)
            ),
            Err(RefloatSettingsError::InvalidCombination)
        );
        let beeper_on = original
            .changed(
                SettingId::HardwareBeeperEnabled,
                DeviceSettingValue::Boolean(true),
            )
            .expect("beeper enabled under default UART receiver");
        assert_eq!(
            beeper_on.changed(SettingId::RemoteReceiverType, DeviceSettingValue::Choice(3)),
            Err(RefloatSettingsError::InvalidCombination)
        );
        assert_eq!(original.bytes(), DEFAULT_CONFIG);
    }

    #[test]
    fn hardware_and_package_disable_fields_remain_readable_but_read_only() {
        for id in [
            SettingId::PackageDisabled,
            SettingId::LightingHardwarePin,
            SettingId::SensorsSwapFootpadAdcs,
            SettingId::SensorsAdcchannel1,
            SettingId::PushbackHv,
            SettingId::PushbackLv,
        ] {
            assert_eq!(access(id), SettingAccess::ReadOnly);
            assert!(descriptor(id).is_some());
        }
        assert_eq!(
            descriptor(SettingId::PushbackHv).and_then(|row| row.value_semantics_key),
            Some("settings.refloat.voltage_cell_or_pack_basis.semantics")
        );
        assert_eq!(
            descriptor(SettingId::SensorsAdcchannel1).and_then(|row| row.value_semantics_key),
            Some("settings.refloat.footpad_adc_hardware.semantics")
        );
        assert_eq!(
            descriptor(SettingId::SensorsAdcchannel1).and_then(|row| row.help_key),
            Some("settings.refloat.footpad_adc_hardware.help")
        );
        for id in [SettingId::LightingOn, SettingId::LightingHeadlightsOn] {
            assert_eq!(apply_effect(id), SettingApplyEffect::Unspecified);
            assert_eq!(
                descriptor(id).and_then(|row| row.help_key),
                Some("settings.refloat.lighting_startup_preference.help")
            );
        }
        assert_eq!(
            descriptor(SettingId::PackageDisabled).and_then(|row| row.help_key),
            Some("settings.refloat.package_disable_read_only.help")
        );
        assert_eq!(
            apply_effect(SettingId::LightingFrontBrightness),
            SettingApplyEffect::Immediate
        );
        assert_eq!(
            descriptor(SettingId::LightingFrontBrightness).and_then(|row| row.help_key),
            Some("settings.refloat.full_config_persistent_stationary.help")
        );
        assert_eq!(
            apply_effect(SettingId::BmsEnabled),
            SettingApplyEffect::RestartRequired
        );
        let config = RefloatSettings::decode(DEFAULT_CONFIG).expect("pinned default image");
        assert_eq!(
            applicability(SettingId::LightingFrontMode, lighting_mode(&config)),
            RefloatSettingApplicability::ConfiguredButInactive
        );
        assert_eq!(
            applicability(SettingId::LightingHardwareMode, lighting_mode(&config)),
            RefloatSettingApplicability::NotLighting
        );
        let external = config
            .changed(
                SettingId::LightingHardwareMode,
                DeviceSettingValue::Choice(3),
            )
            .expect("external mode");
        assert_eq!(
            applicability(SettingId::LightingFrontBrightness, lighting_mode(&external)),
            RefloatSettingApplicability::Applicable
        );
        assert_eq!(
            applicability(SettingId::LightingFrontMode, lighting_mode(&external)),
            RefloatSettingApplicability::ExternalControllerIgnoresSetting
        );
        let mut unknown_bytes = *DEFAULT_CONFIG;
        write_raw(
            &mut unknown_bytes,
            spec(SettingId::LightingHardwareMode).expect("lighting mode field"),
            4,
        )
        .expect("preserve unknown mode for readback classification");
        let unknown = RefloatSettings::decode(&unknown_bytes).expect("complete image");
        assert_eq!(lighting_mode(&unknown), crate::RefloatLightingMode::Unknown);
        assert_eq!(
            applicability(SettingId::LightingFrontMode, lighting_mode(&unknown)),
            RefloatSettingApplicability::UnknownHardware
        );
    }

    #[test]
    fn decoder_and_command_keep_signature_size_and_only_clear_default_marker_on_save() {
        let original = RefloatSettings::decode(DEFAULT_CONFIG).expect("pinned default image");
        let mut saved_bytes = *DEFAULT_CONFIG;
        saved_bytes[REFLOAT_CONFIG_LEN - 1] = 0;
        let saved = RefloatSettings::decode(&saved_bytes).expect("valid image");
        assert!(original.is_same_except_default(&saved));
        saved_bytes[20] ^= 1;
        assert!(!original.is_same_except_default(&RefloatSettings::decode(&saved_bytes).unwrap()));
        assert_eq!(
            RefloatSettings::decode(&DEFAULT_CONFIG[..REFLOAT_CONFIG_LEN - 1]),
            Err(RefloatSettingsError::UnsupportedLength)
        );
        let mut invalid = *DEFAULT_CONFIG;
        invalid[0] ^= 0xff;
        assert_eq!(
            RefloatSettings::decode(&invalid),
            Err(RefloatSettingsError::UnsupportedSignature)
        );
        let payload = original.write_command_payload();
        assert_eq!(payload.get(..2), Some([95_u8, 0].as_slice()));
        assert_eq!(payload.get(2..), Some(original.bytes().as_slice()));
    }
}
