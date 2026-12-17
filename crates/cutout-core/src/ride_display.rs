//! Shared ride display quantities. Platforms render the returned number and unit.

/// Tenths of a mile per hour for one millimetre per second.
///
/// `10 * 3_600 / 1_609_344` reduces to `125 / 5_588`. The reduced ratio keeps a
/// value that is exactly halfway on the displayed digit on the away-from-zero side.
const SPEED_TENTHS_NUMERATOR: i128 = 125;
const SPEED_TENTHS_DENOMINATOR: i128 = 5_588;

/// Millimetres in one mile. One fractional digit is `millimetres * 10 / MILES_IN_MILLIMETRES`.
const MILES_IN_MILLIMETRES: i128 = 1_609_344;

/// Milliwatts in one kilowatt. Below this absolute value, power shows two fractional digits.
const KILOWATT_MILLIWATTS: u64 = 1_000_000;

/// Live Activity PWM usage above this permille is critical. Exactly this value stays nominal.
pub const LIVE_ACTIVITY_PWM_CRITICAL_PERMILLE: u16 = 800;

/// Unit selected by the display policy. Platforms may localize the word, not the choice.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RideDisplayUnit {
    /// Statute miles per hour.
    MilesPerHour,
    /// Statute miles.
    Miles,
    /// Kilowatts.
    Kilowatts,
    /// Percent from permille, after truncating division by ten.
    Percent,
    /// Kilometres per hour.
    KilometresPerHour,
    /// Kilometres.
    Kilometres,
}

/// Unit selected for extended ride and telemetry display quantities.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RideTelemetryDisplayUnit {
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

impl RideTelemetryDisplayUnit {
    /// Canonical unit symbol used on Ride and Horizon surfaces.
    #[must_use]
    pub const fn symbol(self) -> &'static str {
        match self {
            Self::WattHours => "Wh",
            Self::Feet => "ft",
            Self::Metres => "m",
            Self::Watts => "W",
            Self::Kilowatts => "kW",
            Self::Volts => "V",
            Self::Amps => "A",
            Self::DegreesCelsius => "°C",
            Self::Degrees => "°",
            Self::GravityG => "g",
            Self::WattHoursPerMile => "Wh/mi",
            Self::WattHoursPerKilometre => "Wh/km",
        }
    }
}

/// A rounded telemetry or analytics display quantity with its canonical unit symbol.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RideTelemetryDisplay {
    /// Canonical decimal text. The decimal point is `.` and sign is preserved.
    pub text: String,
    /// Canonical unit symbol corresponding to `unit`.
    pub unit_symbol: &'static str,
    /// Signed integer of the last displayed digit.
    pub scaled: i64,
    /// Digits after the decimal point. Zero means `text` is an integer.
    pub fraction_digits: u8,
    /// Typed unit already applied to `text` and `scaled`.
    pub unit: RideTelemetryDisplayUnit,
}

/// A rounded display quantity. `scaled` is the integer of the last shown digit.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RideQuantityDisplay {
    /// Canonical decimal text. The point is `.` and the sign is preserved.
    pub text: String,
    /// Signed integer of the last displayed digit. Speed and distance use tenths.
    pub scaled: i64,
    /// Digits after the decimal point. Zero means `text` is an integer.
    pub fraction_digits: u8,
    /// Unit that `text` and `scaled` already use.
    pub unit: RideDisplayUnit,
}

/// Speed in miles per hour, one fractional digit, from millimetres per second.
#[must_use]
pub fn ride_speed_display(millimetres_per_second: i64) -> RideQuantityDisplay {
    ride_speed_display_for_units(millimetres_per_second, false)
}

/// Convert once from signed millimetres per second to tenths in the selected units.
#[must_use]
pub fn ride_speed_display_for_units(
    millimetres_per_second: i64,
    use_metric_units: bool,
) -> RideQuantityDisplay {
    let (numerator, denominator, unit) = if use_metric_units {
        // 1 mm/s = 0.036 tenths of a kilometre per hour.
        (9, 250, RideDisplayUnit::KilometresPerHour)
    } else {
        (
            SPEED_TENTHS_NUMERATOR,
            SPEED_TENTHS_DENOMINATOR,
            RideDisplayUnit::MilesPerHour,
        )
    };
    let scaled = fit_i64(round_half_away_from_zero(
        i128::from(millimetres_per_second) * numerator,
        denominator,
    ));
    quantity(scaled, 1, unit)
}

/// Distance in miles, one fractional digit, from millimetres.
#[must_use]
pub fn ride_distance_display(millimetres: i64) -> RideQuantityDisplay {
    ride_distance_display_for_units(millimetres, false)
}

/// Convert once from millimetres to tenths of a kilometre or mile.
#[must_use]
pub fn ride_distance_display_for_units(
    millimetres: i64,
    use_metric_units: bool,
) -> RideQuantityDisplay {
    let (divisor, unit) = if use_metric_units {
        (1_000_000, RideDisplayUnit::Kilometres)
    } else {
        (MILES_IN_MILLIMETRES, RideDisplayUnit::Miles)
    };
    let scaled = fit_i64(round_half_away_from_zero(
        i128::from(millimetres) * 10,
        divisor,
    ));
    quantity(scaled, 1, unit)
}

/// Power in kilowatts. Two fractional digits below one kilowatt, one digit at or above it.
#[must_use]
pub fn ride_power_display(milliwatts: i64) -> RideQuantityDisplay {
    let fine = milliwatts.unsigned_abs() < KILOWATT_MILLIWATTS;
    let (divisor, places) = if fine {
        (10_000_i128, 2_u8)
    } else {
        (100_000_i128, 1_u8)
    };
    let scaled = fit_i64(round_half_away_from_zero(i128::from(milliwatts), divisor));
    quantity(scaled, places, RideDisplayUnit::Kilowatts)
}

/// Percent label for a permille value. Integer division truncates toward zero.
#[must_use]
pub fn ride_permille_percent_label(permille: i64) -> RideQuantityDisplay {
    let percent = permille / 10;
    RideQuantityDisplay {
        text: percent.to_string(),
        scaled: percent,
        fraction_digits: 0,
        unit: RideDisplayUnit::Percent,
    }
}

/// Duration from whole seconds: `m:ss` under one hour and `h:mm:ss` at or above it.
#[must_use]
pub fn ride_duration_text(milliseconds: u64) -> String {
    let seconds = milliseconds / 1_000;
    let hours = seconds / 3_600;
    let minutes = (seconds % 3_600) / 60;
    let remainder = seconds % 60;
    if hours == 0 {
        format!("{minutes}:{remainder:02}")
    } else {
        format!("{hours}:{minutes:02}:{remainder:02}")
    }
}

/// Live Activity PWM is critical only when usage is strictly above 800 permille.
#[must_use]
pub fn live_activity_pwm_is_critical(usage_permille: u16) -> bool {
    usage_permille > LIVE_ACTIVITY_PWM_CRITICAL_PERMILLE
}

/// Unsigned energy in watt-hours with one fractional digit, from microwatt-hours.
#[must_use]
pub fn ride_energy_wh_display(microwatt_hours: u64) -> RideTelemetryDisplay {
    let scaled = fit_i64(round_half_away_from_zero(
        i128::from(microwatt_hours),
        100_000,
    ));
    telemetry_quantity(scaled, 1, RideTelemetryDisplayUnit::WattHours)
}

/// Signed energy delta in watt-hours with one fractional digit (`+`, `-`, or `0.0`), without
/// overflowing `i64::MIN`.
#[must_use]
pub fn ride_signed_energy_wh_display(microwatt_hours: i64) -> RideTelemetryDisplay {
    let scaled = fit_i64(round_half_away_from_zero(
        i128::from(microwatt_hours),
        100_000,
    ));
    let text = if scaled > 0 {
        format!("+{}", decimal_text(scaled, 1))
    } else {
        decimal_text(scaled, 1)
    };
    RideTelemetryDisplay {
        text,
        unit_symbol: RideTelemetryDisplayUnit::WattHours.symbol(),
        scaled,
        fraction_digits: 1,
        unit: RideTelemetryDisplayUnit::WattHours,
    }
}

/// Elevation in whole feet or whole metres from millimetres.
#[must_use]
pub fn ride_elevation_display_for_units(
    millimetres: u64,
    use_metric_units: bool,
) -> RideTelemetryDisplay {
    let (numerator, divisor, unit) = if use_metric_units {
        (1_i128, 1_000_i128, RideTelemetryDisplayUnit::Metres)
    } else {
        // 1 international foot = 304.8 mm = 1_524 / 5 mm.
        (5_i128, 1_524_i128, RideTelemetryDisplayUnit::Feet)
    };
    let scaled = fit_i64(round_half_away_from_zero(
        i128::from(millimetres) * numerator,
        divisor,
    ));
    telemetry_quantity(scaled, 0, unit)
}

/// Horizon power flow formatting: whole watts below 1 kW (`< 1_000_000 mW`) and two-decimal
/// kilowatts at or above 1 kW, using the Horizon minus sign (`−`) for negative rounded values.
#[must_use]
pub fn ride_horizon_power_flow_display(milliwatts: i64) -> RideTelemetryDisplay {
    let fine = milliwatts.unsigned_abs() < KILOWATT_MILLIWATTS;
    let (divisor, places, unit) = if fine {
        (1_000_i128, 0_u8, RideTelemetryDisplayUnit::Watts)
    } else {
        (10_000_i128, 2_u8, RideTelemetryDisplayUnit::Kilowatts)
    };
    let scaled = fit_i64(round_half_away_from_zero(i128::from(milliwatts), divisor));
    RideTelemetryDisplay {
        text: decimal_text_signed(scaled, places, "−"),
        unit_symbol: unit.symbol(),
        scaled,
        fraction_digits: places,
        unit,
    }
}

/// Voltage in volts with one fractional digit, from millivolts.
#[must_use]
pub fn ride_voltage_display(millivolts: i32) -> RideTelemetryDisplay {
    let scaled = fit_i64(round_half_away_from_zero(i128::from(millivolts), 100));
    telemetry_quantity(scaled, 1, RideTelemetryDisplayUnit::Volts)
}

/// Current in amperes with one fractional digit, from milliamperes.
#[must_use]
pub fn ride_current_display(milliamps: i32) -> RideTelemetryDisplay {
    let scaled = fit_i64(round_half_away_from_zero(i128::from(milliamps), 100));
    telemetry_quantity(scaled, 1, RideTelemetryDisplayUnit::Amps)
}

/// Temperature in whole degrees Celsius, from millicelsius.
#[must_use]
pub fn ride_temperature_display(millicelsius: i32) -> RideTelemetryDisplay {
    let scaled = fit_i64(round_half_away_from_zero(i128::from(millicelsius), 1_000));
    telemetry_quantity(scaled, 0, RideTelemetryDisplayUnit::DegreesCelsius)
}

/// Angle in degrees with one fractional digit, from millidegrees.
#[must_use]
pub fn ride_angle_display(millidegrees: i32) -> RideTelemetryDisplay {
    let scaled = fit_i64(round_half_away_from_zero(i128::from(millidegrees), 100));
    telemetry_quantity(scaled, 1, RideTelemetryDisplayUnit::Degrees)
}

/// Acceleration in `g` with two fractional digits, from milli-g.
#[must_use]
pub fn ride_accel_g_display(milli_g: i32) -> RideTelemetryDisplay {
    let scaled = fit_i64(round_half_away_from_zero(i128::from(milli_g), 10));
    telemetry_quantity(scaled, 2, RideTelemetryDisplayUnit::GravityG)
}

/// Efficiency in watt-hours per mile or kilometre with one fractional digit, from tenths.
#[must_use]
pub fn ride_efficiency_display_for_units(
    wh_per_mile_tenths: u32,
    wh_per_km_tenths: u32,
    use_metric_units: bool,
) -> RideTelemetryDisplay {
    let (tenths, unit) = if use_metric_units {
        (
            wh_per_km_tenths,
            RideTelemetryDisplayUnit::WattHoursPerKilometre,
        )
    } else {
        (
            wh_per_mile_tenths,
            RideTelemetryDisplayUnit::WattHoursPerMile,
        )
    };
    telemetry_quantity(i64::from(tenths), 1, unit)
}

fn telemetry_quantity(
    scaled: i64,
    fraction_digits: u8,
    unit: RideTelemetryDisplayUnit,
) -> RideTelemetryDisplay {
    RideTelemetryDisplay {
        text: decimal_text(scaled, fraction_digits),
        unit_symbol: unit.symbol(),
        scaled,
        fraction_digits,
        unit,
    }
}

fn quantity(scaled: i64, fraction_digits: u8, unit: RideDisplayUnit) -> RideQuantityDisplay {
    RideQuantityDisplay {
        text: decimal_text(scaled, fraction_digits),
        scaled,
        fraction_digits,
        unit,
    }
}

fn decimal_text(scaled: i64, places: u8) -> String {
    decimal_text_signed(scaled, places, "-")
}

fn decimal_text_signed(scaled: i64, places: u8, minus_sign: &str) -> String {
    let negative = scaled < 0;
    let magnitude = scaled.unsigned_abs();
    if places == 0 {
        return if negative {
            format!("{minus_sign}{magnitude}")
        } else {
            magnitude.to_string()
        };
    }
    let factor = 10_u64.saturating_pow(u32::from(places));
    let whole = magnitude / factor;
    let fraction = magnitude % factor;
    let width = usize::from(places);
    if negative {
        format!("{minus_sign}{whole}.{fraction:0width$}")
    } else {
        format!("{whole}.{fraction:0width$}")
    }
}

fn round_half_away_from_zero(numerator: i128, denominator: i128) -> i128 {
    if denominator <= 0 {
        return 0;
    }
    let negative = numerator < 0;
    let magnitude = numerator.unsigned_abs();
    let divisor = denominator.unsigned_abs();
    let quotient = magnitude / divisor;
    let remainder = magnitude % divisor;
    let rounded = if remainder.saturating_mul(2) >= divisor {
        quotient.saturating_add(1)
    } else {
        quotient
    };
    let Some(positive) = i128::try_from(rounded).ok() else {
        return if negative { i128::MIN } else { i128::MAX };
    };
    if negative {
        positive.checked_neg().unwrap_or(i128::MIN)
    } else {
        positive
    }
}

fn fit_i64(value: i128) -> i64 {
    i64::try_from(value).unwrap_or(if value < 0 { i64::MIN } else { i64::MAX })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ride_units_select_both_value_and_label_from_the_same_sample() {
        let speed = ride_speed_display_for_units(10_000, true);
        assert_eq!(speed.text, "36.0");
        assert_eq!(speed.scaled, 360);
        assert_eq!(speed.unit, RideDisplayUnit::KilometresPerHour);
        let distance = ride_distance_display_for_units(1_609_344, true);
        assert_eq!(distance.text, "1.6");
        assert_eq!(distance.unit, RideDisplayUnit::Kilometres);
        assert_eq!(ride_speed_display_for_units(-1_234, true).text, "-4.4");
        assert_eq!(ride_distance_display_for_units(-50_000, true).text, "-0.1");
        assert_eq!(ride_distance_display_for_units(49_999, true).text, "0.0");
        for raw in [i64::MIN, -2_794, 0, 2_794, 1_609_344, i64::MAX] {
            assert_eq!(
                ride_speed_display_for_units(raw, false),
                ride_speed_display(raw)
            );
            assert_eq!(
                ride_distance_display_for_units(raw, false),
                ride_distance_display(raw)
            );
        }
    }

    #[test]
    fn display_policy_formats_speed_with_one_mile_per_hour_digit() {
        let stopped = ride_speed_display(0);
        assert_eq!(stopped.text, "0.0");
        assert_eq!(stopped.scaled, 0);
        assert_eq!(stopped.unit, RideDisplayUnit::MilesPerHour);

        let known = ride_speed_display(1_234);
        assert_eq!(known.text, "2.8");
        assert_eq!(known.scaled, 28);

        let ten = ride_speed_display(4_470);
        assert_eq!(ten.text, "10.0");
        assert_eq!(ten.scaled, 100);

        assert_eq!(ride_speed_display(-1_234).text, "-2.8");

        // 2_794 mm/s is exactly 6.25 mph, so one fractional digit rounds away from zero.
        assert_eq!(ride_speed_display(2_794).text, "6.3");
        assert_eq!(ride_speed_display(2_794).scaled, 63);
        assert_eq!(ride_speed_display(-2_794).text, "-6.3");
        assert_eq!(ride_speed_display(-2_794).scaled, -63);
    }

    #[test]
    fn display_policy_formats_distance_as_miles() {
        assert_eq!(ride_distance_display(0).text, "0.0");
        let mile = ride_distance_display(1_609_344);
        assert_eq!(mile.text, "1.0");
        assert_eq!(mile.scaled, 10);
        assert_eq!(mile.unit, RideDisplayUnit::Miles);
        assert_eq!(ride_distance_display(402_336).text, "0.3");
        assert_eq!(ride_distance_display(-1_609_344).text, "-1.0");
    }

    #[test]
    fn display_policy_formats_duration_power_and_permille() {
        assert_eq!(ride_duration_text(0), "0:00");
        assert_eq!(ride_duration_text(65_000), "1:05");
        assert_eq!(ride_duration_text(3_599_000), "59:59");
        assert_eq!(ride_duration_text(3_600_000), "1:00:00");
        assert_eq!(ride_duration_text(3_661_000), "1:01:01");

        let small = ride_power_display(673_320);
        assert_eq!(small.text, "0.67");
        assert_eq!(small.fraction_digits, 2);
        assert_eq!(small.unit, RideDisplayUnit::Kilowatts);
        assert_eq!(ride_power_display(999_999).text, "1.00");
        let one = ride_power_display(1_000_000);
        assert_eq!(one.text, "1.0");
        assert_eq!(one.fraction_digits, 1);
        assert_eq!(ride_power_display(1_500_000).text, "1.5");
        assert_eq!(ride_power_display(1_250_000).text, "1.3");
        assert_eq!(ride_power_display(-673_320).text, "-0.67");
        assert_eq!(ride_power_display(-1_250_000).text, "-1.3");

        assert_eq!(ride_permille_percent_label(0).text, "0");
        assert_eq!(ride_permille_percent_label(80).text, "8");
        assert_eq!(ride_permille_percent_label(1_000).text, "100");
        assert_eq!(ride_permille_percent_label(9).text, "0");
        assert_eq!(ride_permille_percent_label(-25).text, "-2");
        assert_eq!(
            ride_permille_percent_label(80).unit,
            RideDisplayUnit::Percent
        );
    }

    #[test]
    fn display_policy_pwm_is_critical_only_above_800_permille() {
        assert!(!live_activity_pwm_is_critical(0));
        assert!(!live_activity_pwm_is_critical(
            LIVE_ACTIVITY_PWM_CRITICAL_PERMILLE
        ));
        assert!(live_activity_pwm_is_critical(801));
        assert!(live_activity_pwm_is_critical(1_000));
    }

    #[test]
    fn telemetry_display_formats_energy_and_signed_energy_without_overflow() {
        let zero = ride_energy_wh_display(0);
        assert_eq!(zero.text, "0.0");
        assert_eq!(zero.unit_symbol, "Wh");
        assert_eq!(zero.unit, RideTelemetryDisplayUnit::WattHours);
        assert_eq!(ride_energy_wh_display(49_999).text, "0.0");
        assert_eq!(ride_energy_wh_display(50_000).text, "0.1");
        assert_eq!(ride_energy_wh_display(1_250_000).text, "1.3");
        assert_eq!(ride_energy_wh_display(u64::MAX).text, "18446744073709.6");

        assert_eq!(ride_signed_energy_wh_display(0).text, "0.0");
        assert_eq!(ride_signed_energy_wh_display(49_999).text, "0.0");
        assert_eq!(ride_signed_energy_wh_display(-49_999).text, "0.0");
        assert_eq!(ride_signed_energy_wh_display(500_000).text, "+0.5");
        assert_eq!(ride_signed_energy_wh_display(-500_000).text, "-0.5");
        let min_energy = ride_signed_energy_wh_display(i64::MIN);
        assert_eq!(min_energy.text, "-9223372036854.8");
        assert_eq!(min_energy.scaled, -92_233_720_368_548);
    }

    #[test]
    fn telemetry_display_formats_elevation_horizon_power_electrical_and_efficiency() {
        let imperial_elev = ride_elevation_display_for_units(180_000, false);
        assert_eq!(imperial_elev.text, "591");
        assert_eq!(imperial_elev.unit_symbol, "ft");
        assert_eq!(imperial_elev.unit, RideTelemetryDisplayUnit::Feet);
        assert_eq!(
            ride_elevation_display_for_units(304_800, false).text,
            "1000"
        );
        let metric_elev = ride_elevation_display_for_units(180_500, true);
        assert_eq!(metric_elev.text, "181");
        assert_eq!(metric_elev.unit_symbol, "m");
        assert_eq!(metric_elev.unit, RideTelemetryDisplayUnit::Metres);

        let flow_zero = ride_horizon_power_flow_display(0);
        assert_eq!((flow_zero.text.as_str(), flow_zero.unit_symbol), ("0", "W"));
        assert_eq!(ride_horizon_power_flow_display(-499).text, "0");
        let flow_watts = ride_horizon_power_flow_display(680_400);
        assert_eq!(
            (
                flow_watts.text.as_str(),
                flow_watts.unit_symbol,
                flow_watts.fraction_digits
            ),
            ("680", "W", 0)
        );
        let flow_regen = ride_horizon_power_flow_display(-640_000);
        assert_eq!(
            (flow_regen.text.as_str(), flow_regen.unit_symbol),
            ("−640", "W")
        );
        let flow_kw = ride_horizon_power_flow_display(1_420_000);
        assert_eq!(
            (
                flow_kw.text.as_str(),
                flow_kw.unit_symbol,
                flow_kw.fraction_digits
            ),
            ("1.42", "kW", 2)
        );
        let flow_neg_kw = ride_horizon_power_flow_display(-1_255_000);
        assert_eq!(
            (flow_neg_kw.text.as_str(), flow_neg_kw.unit_symbol),
            ("−1.26", "kW")
        );

        let volts = ride_voltage_display(83_950);
        assert_eq!((volts.text.as_str(), volts.unit_symbol), ("84.0", "V"));
        let amps = ride_current_display(-45_350);
        assert_eq!((amps.text.as_str(), amps.unit_symbol), ("-45.4", "A"));
        let temp = ride_temperature_display(41_500);
        assert_eq!((temp.text.as_str(), temp.unit_symbol), ("42", "°C"));
        assert_eq!(ride_temperature_display(-499).text, "0");
        let angle = ride_angle_display(-12_350);
        assert_eq!((angle.text.as_str(), angle.unit_symbol), ("-12.4", "°"));
        let accel = ride_accel_g_display(525);
        assert_eq!((accel.text.as_str(), accel.unit_symbol), ("0.53", "g"));

        let eff_imp = ride_efficiency_display_for_units(296, 184, false);
        assert_eq!(
            (eff_imp.text.as_str(), eff_imp.unit_symbol, eff_imp.unit),
            ("29.6", "Wh/mi", RideTelemetryDisplayUnit::WattHoursPerMile)
        );
        let eff_met = ride_efficiency_display_for_units(296, 184, true);
        assert_eq!(
            (eff_met.text.as_str(), eff_met.unit_symbol, eff_met.unit),
            (
                "18.4",
                "Wh/km",
                RideTelemetryDisplayUnit::WattHoursPerKilometre
            )
        );
    }
}
