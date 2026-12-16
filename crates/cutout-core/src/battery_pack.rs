//! Rider-confirmed installed-pack configuration and live evidence checks.

use crate::{Energy, SeriesCount};
use thiserror::Error;

/// Unit requested when parsing a rider-entered battery value.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BatteryDecimalUnit {
    /// Watt-hours; parsed to milli-watt-hours.
    WattHours,
    /// Amp-hours; parsed to milli-amp-hours.
    AmpHours,
    /// Volts; parsed to millivolts.
    Volts,
}

/// A positive decimal value represented in thousandths of its selected unit.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BatteryDecimal {
    milli_units: u64,
}

impl BatteryDecimal {
    /// Returns the value in thousandths of the selected unit.
    #[must_use]
    pub const fn milli_units(self) -> u64 {
        self.milli_units
    }
}

/// Invalid rider-entered battery number.
#[derive(Clone, Copy, Debug, Error, Eq, PartialEq)]
pub enum BatteryDecimalError {
    /// The input was empty or was not a decimal number using dot or comma.
    #[error("enter a positive decimal number")]
    InvalidFormat,
    /// The input was zero.
    #[error("the value must be greater than zero")]
    NotPositive,
    /// The input had more precision than the milli-unit representation.
    #[error("the value has more than three decimal places")]
    TooPrecise,
    /// The input exceeded the supported numeric range.
    #[error("the value is too large")]
    Overflow,
}

/// Parses a positive decimal using either a dot or comma decimal separator.
///
/// Thousands separators, mixed separators, signs and more than three fractional
/// digits are rejected. The return value is in thousandths of the selected unit.
///
/// # Errors
///
/// Returns [`BatteryDecimalError`] when the input is malformed, nonpositive,
/// too precise, or outside the supported integer range.
pub fn parse_battery_decimal(
    input: &str,
    _unit: BatteryDecimalUnit,
) -> Result<BatteryDecimal, BatteryDecimalError> {
    let input = input.trim();
    if input.is_empty() || input.starts_with(['-', '+']) {
        return Err(BatteryDecimalError::InvalidFormat);
    }
    let mut separator = false;
    let mut whole = 0_u64;
    let mut fraction = 0_u64;
    let mut fraction_digits = 0_u32;
    for byte in input.bytes() {
        match byte {
            b'0'..=b'9' => {
                if separator {
                    if fraction_digits == 3 {
                        return Err(BatteryDecimalError::TooPrecise);
                    }
                    fraction = fraction
                        .checked_mul(10)
                        .and_then(|value| value.checked_add(u64::from(byte - b'0')))
                        .ok_or(BatteryDecimalError::Overflow)?;
                    fraction_digits += 1;
                } else {
                    whole = whole
                        .checked_mul(10)
                        .and_then(|value| value.checked_add(u64::from(byte - b'0')))
                        .ok_or(BatteryDecimalError::Overflow)?;
                }
            }
            b'.' | b',' if !separator => separator = true,
            _ => return Err(BatteryDecimalError::InvalidFormat),
        }
    }
    if separator && fraction_digits == 0 {
        return Err(BatteryDecimalError::InvalidFormat);
    }
    let fractional_scale = 10_u64.pow(3 - fraction_digits);
    let milli_units = whole
        .checked_mul(1_000)
        .and_then(|value| value.checked_add(fraction * fractional_scale))
        .ok_or(BatteryDecimalError::Overflow)?;
    if milli_units == 0 {
        return Err(BatteryDecimalError::NotPositive);
    }
    Ok(BatteryDecimal { milli_units })
}

/// Rider-confirmed pack capacity and installed-pack identity basis.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum BatteryPackSelection {
    /// Exact variant selected by the rider from the verified stock catalog.
    StockVariant {
        /// Stable catalog entry and variant key.
        variant_key: String,
        /// Advertised energy for that exact variant.
        advertised_wh: u32,
    },
    /// Directly entered pack energy in milli-watt-hours before whole-Wh rounding.
    DirectWattHours {
        /// Entered energy in milli-watt-hours.
        milli_watt_hours: u64,
    },
    /// Entered amp-hours multiplied by an explicitly nominal pack voltage.
    AmpHoursAtNominalVoltage {
        /// Entered capacity in milli-amp-hours.
        milli_amp_hours: u32,
        /// Explicitly nominal pack voltage in millivolts.
        nominal_voltage_millivolts: u32,
    },
}

impl BatteryPackSelection {
    /// Returns rated energy rounded to the nearest whole Wh.
    ///
    /// # Errors
    ///
    /// Returns [`BatteryPackInputError`] when the selection is invalid or overflows.
    pub fn energy(&self) -> Result<Energy, BatteryPackInputError> {
        let watt_hours = match self {
            Self::StockVariant {
                variant_key,
                advertised_wh,
            } => {
                if variant_key.trim().is_empty() || *advertised_wh == 0 {
                    return Err(BatteryPackInputError::InvalidSelection);
                }
                *advertised_wh
            }
            Self::DirectWattHours { milli_watt_hours } => rounded_milli_wh(*milli_watt_hours)?,
            Self::AmpHoursAtNominalVoltage {
                milli_amp_hours,
                nominal_voltage_millivolts,
            } => {
                if *milli_amp_hours == 0 || *nominal_voltage_millivolts == 0 {
                    return Err(BatteryPackInputError::InvalidSelection);
                }
                let product = u128::from(*milli_amp_hours)
                    .checked_mul(u128::from(*nominal_voltage_millivolts))
                    .ok_or(BatteryPackInputError::Overflow)?;
                let rounded = product
                    .checked_add(500_000)
                    .ok_or(BatteryPackInputError::Overflow)?
                    / 1_000_000;
                u32::try_from(rounded).map_err(|_| BatteryPackInputError::Overflow)?
            }
        };
        if watt_hours == 0 {
            return Err(BatteryPackInputError::InvalidSelection);
        }
        Ok(Energy::from_watt_hours(watt_hours))
    }

    /// Identifies the rider-confirmed source basis.
    #[must_use]
    pub const fn source(&self) -> BatteryPackSource {
        match self {
            Self::StockVariant { .. } => BatteryPackSource::RiderConfirmedStockVariant,
            Self::DirectWattHours { .. } => BatteryPackSource::RiderEnteredWattHours,
            Self::AmpHoursAtNominalVoltage { .. } => {
                BatteryPackSource::RiderEnteredAmpHoursAtNominalVoltage
            }
        }
    }
}

fn rounded_milli_wh(value: u64) -> Result<u32, BatteryPackInputError> {
    if value == 0 {
        return Err(BatteryPackInputError::InvalidSelection);
    }
    let rounded = value
        .checked_add(500)
        .ok_or(BatteryPackInputError::Overflow)?
        / 1_000;
    u32::try_from(rounded).map_err(|_| BatteryPackInputError::Overflow)
}

/// Source of a rider-confirmed installed-pack capacity.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BatteryPackSource {
    /// Rider selected an exact stock variant from the sourced catalog.
    RiderConfirmedStockVariant,
    /// Rider entered energy directly in Wh.
    RiderEnteredWattHours,
    /// Rider entered Ah and explicitly nominal volts.
    RiderEnteredAmpHoursAtNominalVoltage,
}

/// Invalid rider-confirmed pack selection.
#[derive(Clone, Copy, Debug, Error, Eq, PartialEq)]
pub enum BatteryPackInputError {
    /// Selection was empty, invalid, or below minimum representable capacity.
    #[error("battery selection is invalid")]
    InvalidSelection,
    /// A selection exceeds the supported energy range.
    #[error("battery selection exceeds the supported range")]
    Overflow,
}

/// Confirmed rider configuration for one installed pack.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BatteryPackDraft {
    selection: BatteryPackSelection,
    confirmed_series_cells: Option<SeriesCount>,
    configuration_key: Option<String>,
}

impl BatteryPackDraft {
    /// Validates and creates a rider-confirmed pack draft.
    ///
    /// # Errors
    ///
    /// Returns [`BatteryPackInputError`] for zero capacity, invalid series evidence,
    /// or an invalid configuration key.
    pub fn new(
        selection: BatteryPackSelection,
        confirmed_series_cells: Option<SeriesCount>,
        configuration_key: Option<String>,
    ) -> Result<Self, BatteryPackInputError> {
        let _ = selection.energy()?;
        if confirmed_series_cells.is_some_and(|count| count.get() == 0)
            || configuration_key
                .as_ref()
                .is_some_and(|key| key.trim().is_empty() || key.len() > 256)
        {
            return Err(BatteryPackInputError::InvalidSelection);
        }
        Ok(Self {
            selection,
            confirmed_series_cells,
            configuration_key,
        })
    }

    /// Returns the selected capacity basis.
    #[must_use]
    pub const fn selection(&self) -> &BatteryPackSelection {
        &self.selection
    }

    /// Returns confirmed series-cell evidence, if supplied.
    #[must_use]
    pub const fn confirmed_series_cells(&self) -> Option<SeriesCount> {
        self.confirmed_series_cells
    }

    /// Returns a confirmed controller or pack configuration identity, if supplied.
    #[must_use]
    pub fn configuration_key(&self) -> Option<&str> {
        self.configuration_key.as_deref()
    }

    /// Returns the usable confirmed energy.
    ///
    /// # Errors
    ///
    /// Returns [`BatteryPackInputError`] if the selection has become invalid.
    pub fn energy(&self) -> Result<Energy, BatteryPackInputError> {
        self.selection.energy()
    }
}

/// Current live evidence used to check a saved rider choice.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct LiveBatteryPackEvidence<'a> {
    /// BMS or controller reported series-cell count.
    pub series_cells: Option<SeriesCount>,
    /// Stable identity of the observed configuration, when available.
    pub configuration_key: Option<&'a str>,
}

/// Why a saved rider choice conflicts with current live evidence.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BatteryPackReviewReason {
    /// Current reported series count differs from the confirmed pack.
    SeriesCountChanged {
        /// Series count confirmed with the saved pack.
        expected: SeriesCount,
        /// Current reported series count.
        reported: SeriesCount,
    },
    /// Current configuration identity differs from the confirmed pack.
    ConfigurationChanged,
    /// A prior contradiction was latched and requires rider review.
    ReviewLatched,
}

/// Result of checking a saved pack against live evidence.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BatteryPackEvaluation {
    /// No rider-confirmed pack exists; automatic lookup remains in effect.
    NoSelection,
    /// Saved rider capacity is compatible with current evidence.
    Usable {
        /// Rounded rated pack energy.
        energy: Energy,
        /// Provenance for the selected capacity.
        source: BatteryPackSource,
    },
    /// A contradiction requires rider review; no energy is usable.
    NeedsReview(BatteryPackReviewReason),
}

/// Session-local contradiction latch for a persisted rider-confirmed pack.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct BatteryPackReviewLatch {
    reason: Option<BatteryPackReviewReason>,
}

impl BatteryPackReviewLatch {
    /// Checks evidence, retaining contradictions until reset.
    #[must_use]
    pub fn evaluate(
        &mut self,
        draft: Option<&BatteryPackDraft>,
        evidence: LiveBatteryPackEvidence<'_>,
    ) -> BatteryPackEvaluation {
        let Some(draft) = draft else {
            self.reset();
            return BatteryPackEvaluation::NoSelection;
        };
        if let Some(reason) = self.reason {
            return BatteryPackEvaluation::NeedsReview(reason);
        }
        if let (Some(expected), Some(reported)) =
            (draft.confirmed_series_cells, evidence.series_cells)
            && expected != reported
        {
            self.reason = Some(BatteryPackReviewReason::SeriesCountChanged { expected, reported });
        }
        if self.reason.is_none()
            && let (Some(expected), Some(reported)) = (
                draft.configuration_key.as_deref(),
                evidence.configuration_key,
            )
            && expected != reported
        {
            self.reason = Some(BatteryPackReviewReason::ConfigurationChanged);
        }
        if let Some(reason) = self.reason {
            return BatteryPackEvaluation::NeedsReview(reason);
        }
        match draft.energy() {
            Ok(energy) => BatteryPackEvaluation::Usable {
                energy,
                source: draft.selection.source(),
            },
            Err(_) => BatteryPackEvaluation::NeedsReview(BatteryPackReviewReason::ReviewLatched),
        }
    }

    /// Clears a contradiction after a new rider save or reset to automatic lookup.
    pub fn reset(&mut self) {
        self.reason = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_dot_and_comma_with_bounded_milli_precision() {
        for value in ["10.5", "10,5"] {
            assert_eq!(
                parse_battery_decimal(value, BatteryDecimalUnit::AmpHours)
                    .expect("Ah parses")
                    .milli_units(),
                10_500
            );
        }
        assert_eq!(
            parse_battery_decimal("86,4", BatteryDecimalUnit::Volts)
                .expect("volts parse")
                .milli_units(),
            86_400
        );
    }

    #[test]
    fn decimal_parser_rejects_ambiguous_nonpositive_and_excess_precision() {
        for input in ["", "-1", "+1", "1,000.0", "1,2,3", "1.", "1.0001"] {
            assert!(
                parse_battery_decimal(input, BatteryDecimalUnit::WattHours).is_err(),
                "{input}"
            );
        }
        assert_eq!(
            parse_battery_decimal("0", BatteryDecimalUnit::WattHours),
            Err(BatteryDecimalError::NotPositive)
        );
    }

    #[test]
    fn rounds_energy_and_ah_times_explicit_nominal_voltage() {
        let direct = BatteryPackSelection::DirectWattHours {
            milli_watt_hours: 777_500,
        };
        assert_eq!(direct.energy().unwrap().as_watt_hours(), 778);
        let ah_voltage = BatteryPackSelection::AmpHoursAtNominalVoltage {
            milli_amp_hours: 10_500,
            nominal_voltage_millivolts: 20_000,
        };
        assert_eq!(ah_voltage.energy().unwrap().as_watt_hours(), 210);
    }

    #[test]
    fn contradictory_evidence_latches_until_explicit_reset() {
        let draft = BatteryPackDraft::new(
            BatteryPackSelection::DirectWattHours {
                milli_watt_hours: 777_000,
            },
            Some(SeriesCount::new(20)),
            Some("vesc:20s".to_owned()),
        )
        .unwrap();
        let mut latch = BatteryPackReviewLatch::default();
        assert!(matches!(
            latch.evaluate(
                Some(&draft),
                LiveBatteryPackEvidence {
                    series_cells: Some(SeriesCount::new(18)),
                    configuration_key: Some("vesc:18s"),
                }
            ),
            BatteryPackEvaluation::NeedsReview(BatteryPackReviewReason::SeriesCountChanged { .. })
        ));
        assert!(matches!(
            latch.evaluate(Some(&draft), LiveBatteryPackEvidence::default()),
            BatteryPackEvaluation::NeedsReview(_)
        ));
        latch.reset();
        assert!(matches!(
            latch.evaluate(Some(&draft), LiveBatteryPackEvidence::default()),
            BatteryPackEvaluation::Usable { .. }
        ));
    }
}
