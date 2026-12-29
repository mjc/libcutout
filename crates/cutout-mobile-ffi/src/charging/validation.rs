use super::dto::{MobileChargingCostDto, MobileChargingPriceBasisDto, MobileChargingPriceDto};
use super::{MobileChargingInputDto, conversion};

/// Result of parsing the transient amount and currency fields in the editor.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileChargingPriceDraftDto {
    /// No price has been entered. Paid terms may still be present independently.
    Absent,
    /// A complete price accepted by the charging domain constructor.
    Valid { price: MobileChargingPriceDto },
    /// A non-empty or partially entered price cannot yet be saved.
    Invalid,
}

/// Parses the editor's decimal amount and currency using shared Rust rules.
/// Both `.` and `,` are accepted as the single decimal separator. Grouping,
/// signs, exponent notation, and mixed separators are rejected.
#[must_use]
#[uniffi::export]
#[allow(clippy::needless_pass_by_value, reason = "UniFFI exports own strings")]
pub fn mobile_charging_parse_price_draft(
    cost: MobileChargingCostDto,
    amount: String,
    currency: String,
    basis: Option<MobileChargingPriceBasisDto>,
) -> MobileChargingPriceDraftDto {
    if cost == MobileChargingCostDto::Free {
        return if amount.trim().is_empty() && currency.trim().is_empty() && basis.is_none() {
            MobileChargingPriceDraftDto::Absent
        } else {
            MobileChargingPriceDraftDto::Invalid
        };
    }

    let amount = amount.trim();
    let currency = currency.trim().to_ascii_uppercase();
    if amount.is_empty() {
        return if (currency.is_empty() || currency == "USD") && basis.is_none() {
            MobileChargingPriceDraftDto::Absent
        } else {
            MobileChargingPriceDraftDto::Invalid
        };
    }
    let Some(basis) = basis else {
        return MobileChargingPriceDraftDto::Invalid;
    };
    if currency.len() != 3 || !currency.bytes().all(|byte| byte.is_ascii_uppercase()) {
        return MobileChargingPriceDraftDto::Invalid;
    }
    let exponent = currency_exponent(&currency);
    let normalized = amount.replace(',', ".");
    if amount.contains(',') && amount.contains('.') {
        return MobileChargingPriceDraftDto::Invalid;
    }
    let mut parts = normalized.split('.');
    let Some(whole) = parts.next().filter(|part| !part.is_empty()) else {
        return MobileChargingPriceDraftDto::Invalid;
    };
    let fraction = match (parts.next(), parts.next()) {
        (None, None) => "",
        (Some(value), None) if !value.is_empty() => value,
        _ => return MobileChargingPriceDraftDto::Invalid,
    };
    if !whole.bytes().all(|byte| byte.is_ascii_digit())
        || !fraction.bytes().all(|byte| byte.is_ascii_digit())
        || fraction.len() > usize::from(exponent)
            && !fraction[usize::from(exponent)..]
                .bytes()
                .all(|byte| byte == b'0')
    {
        return MobileChargingPriceDraftDto::Invalid;
    }
    let minor_text = format!(
        "{whole}{:0<width$}",
        &fraction[..fraction.len().min(usize::from(exponent))],
        width = usize::from(exponent)
    );
    let Some(amount_minor) = minor_text.parse::<u64>().ok() else {
        return MobileChargingPriceDraftDto::Invalid;
    };
    let price = MobileChargingPriceDto {
        amount_minor,
        currency,
        minor_unit_exponent: exponent,
        basis,
    };
    let input = MobileChargingInputDto {
        coordinate: crate::MobileMapCoordinateDto {
            latitude_degrees: 0.0,
            longitude_degrees: 0.0,
        },
        access_note: "Outlet".into(),
        cost,
        name: None,
        venue: None,
        hours: None,
        terms: None,
        price: Some(price.clone()),
        supplies: Vec::new(),
    };
    match conversion::input_checked(input) {
        Ok(_) => MobileChargingPriceDraftDto::Valid { price },
        Err(_) => MobileChargingPriceDraftDto::Invalid,
    }
}

fn currency_exponent(currency: &str) -> u8 {
    match currency {
        "BIF" | "CLP" | "DJF" | "GNF" | "ISK" | "JPY" | "KMF" | "KRW" | "PYG" | "RWF" | "UGX"
        | "VND" | "VUV" | "XAF" | "XOF" | "XPF" => 0,
        "BHD" | "IQD" | "JOD" | "KWD" | "LYD" | "OMR" | "TND" => 3,
        "CLF" | "UYW" => 4,
        _ => 2,
    }
}

/// Editor field containing an invalid value.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileChargingValidationFieldDto {
    /// Map coordinate.
    Coordinate,
    /// Required access instructions.
    AccessNote,
    /// Optional public name.
    Name,
    /// Optional opening hours.
    Hours,
    /// Paid price and payment terms.
    Payment,
    /// A paired voltage and connector group.
    Supply,
}

/// Why an editor field is invalid according to the charging constructors.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileChargingValidationReasonDto {
    /// Value is malformed or outside its domain bounds.
    Invalid,
    /// Required value is missing.
    Required,
    /// Text exceeds its byte limit.
    TooLong,
    /// Text contains a forbidden control character.
    ControlCharacter,
    /// The row count exceeds the supported limit.
    TooMany,
    /// A connector appears more than once.
    Duplicate,
    /// Unknown connector cannot be combined with other connectors.
    UnknownCombined,
    /// Payment information is present for a free spot.
    PaymentForFree,
    /// The rider is still entering a value that cannot yet be encoded.
    Incomplete,
}

/// One typed editor field issue. Supply indices are zero-based.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileChargingFieldIssueDto {
    /// Invalid field.
    pub field: MobileChargingValidationFieldDto,
    /// Constructor-level reason.
    pub reason: MobileChargingValidationReasonDto,
    /// Supply row, when `field` is `Supply`.
    pub supply_index: Option<u32>,
}

/// Rust-normalized input or the first typed issue, as a mutually exclusive result.
#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
pub enum MobileChargingValidationDto {
    /// All fields passed the save constructors.
    Valid { input: MobileChargingInputDto },
    /// The first field rejected by the save constructors.
    Invalid { issue: MobileChargingFieldIssueDto },
}

/// Validates editor input through the exact constructor pipeline used for saving.
#[must_use]
#[uniffi::export]
pub fn mobile_charging_validate_editor(
    input: MobileChargingInputDto,
) -> MobileChargingValidationDto {
    match conversion::input_checked(input) {
        Ok(value) => MobileChargingValidationDto::Valid {
            input: conversion::input_dto(&value),
        },
        Err(issue) => MobileChargingValidationDto::Invalid { issue },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        MobileChargingConnectorDto, MobileChargingCostDto, MobileChargingPriceBasisDto,
        MobileChargingPriceDto, MobileChargingSupplyDto, MobileMapCoordinateDto,
    };

    fn input() -> MobileChargingInputDto {
        MobileChargingInputDto {
            coordinate: MobileMapCoordinateDto {
                latitude_degrees: 40.0,
                longitude_degrees: -105.0,
            },
            access_note: "Ask staff".into(),
            cost: MobileChargingCostDto::Free,
            name: None,
            venue: None,
            hours: None,
            terms: None,
            price: None,
            supplies: Vec::new(),
        }
    }

    fn supply(connector: MobileChargingConnectorDto) -> MobileChargingSupplyDto {
        MobileChargingSupplyDto {
            voltage_volts: Some(120),
            connectors: vec![connector],
            outlet_count: None,
        }
    }

    fn first_issue(input: MobileChargingInputDto) -> MobileChargingFieldIssueDto {
        match mobile_charging_validate_editor(input) {
            MobileChargingValidationDto::Invalid { issue } => issue,
            MobileChargingValidationDto::Valid { .. } => panic!("expected invalid input"),
        }
    }

    #[test]
    fn typed_access_note_validation_uses_trimmed_utf8_bytes_and_controls() {
        let mut value = input();
        value.access_note = "é".repeat(1_001);
        assert_eq!(
            first_issue(value).reason,
            MobileChargingValidationReasonDto::TooLong
        );

        let mut value = input();
        value.access_note = "Ask\0staff".into();
        assert_eq!(
            first_issue(value).reason,
            MobileChargingValidationReasonDto::ControlCharacter
        );
    }

    #[test]
    fn typed_supply_validation_keeps_the_eight_row_and_connector_constructor_limits() {
        let mut value = input();
        value.supplies = (0..8)
            .map(|_| supply(MobileChargingConnectorDto::Nema5_15))
            .collect();
        assert!(matches!(
            mobile_charging_validate_editor(value.clone()),
            MobileChargingValidationDto::Valid { .. }
        ));

        value
            .supplies
            .push(supply(MobileChargingConnectorDto::Nema5_15));
        assert_eq!(
            first_issue(value).reason,
            MobileChargingValidationReasonDto::TooMany
        );

        let mut value = input();
        value.supplies = vec![MobileChargingSupplyDto {
            voltage_volts: None,
            connectors: vec![
                MobileChargingConnectorDto::TypeA,
                MobileChargingConnectorDto::TypeC,
                MobileChargingConnectorDto::TypeD,
                MobileChargingConnectorDto::TypeE,
                MobileChargingConnectorDto::TypeF,
                MobileChargingConnectorDto::TypeG,
                MobileChargingConnectorDto::TypeH,
                MobileChargingConnectorDto::TypeI,
                MobileChargingConnectorDto::TypeJ,
                MobileChargingConnectorDto::TypeK,
                MobileChargingConnectorDto::TypeL,
                MobileChargingConnectorDto::TypeM,
                MobileChargingConnectorDto::TypeN,
                MobileChargingConnectorDto::TypeO,
                MobileChargingConnectorDto::Nema5_15,
                MobileChargingConnectorDto::Nema5_20,
                MobileChargingConnectorDto::Nema14_50,
            ],
            outlet_count: None,
        }];
        assert_eq!(
            first_issue(value).reason,
            MobileChargingValidationReasonDto::TooMany
        );
    }

    #[test]
    fn zero_outlet_count_is_rejected_at_the_mobile_boundary() {
        let mut value = input();
        value.supplies = vec![MobileChargingSupplyDto {
            voltage_volts: None,
            connectors: Vec::new(),
            outlet_count: Some(0),
        }];
        assert_eq!(
            first_issue(value).field,
            MobileChargingValidationFieldDto::Supply
        );
    }

    #[test]
    fn typed_payment_validation_matches_price_and_free_cost_rules() {
        let mut value = input();
        value.cost = MobileChargingCostDto::Paid;
        value.price = Some(MobileChargingPriceDto {
            amount_minor: 125,
            currency: "USD".into(),
            minor_unit_exponent: 2,
            basis: MobileChargingPriceBasisDto::PerHour,
        });
        assert!(matches!(
            mobile_charging_validate_editor(value.clone()),
            MobileChargingValidationDto::Valid { .. }
        ));

        value.cost = MobileChargingCostDto::Free;
        assert_eq!(
            first_issue(value).reason,
            MobileChargingValidationReasonDto::PaymentForFree
        );

        let mut value = input();
        value.cost = MobileChargingCostDto::Paid;
        value.price = Some(MobileChargingPriceDto {
            amount_minor: 125,
            currency: "usd".into(),
            minor_unit_exponent: 2,
            basis: MobileChargingPriceBasisDto::PerHour,
        });
        assert_eq!(
            first_issue(value).field,
            MobileChargingValidationFieldDto::Payment
        );
    }

    #[test]
    fn paid_terms_do_not_require_a_price() {
        assert_eq!(
            mobile_charging_parse_price_draft(
                MobileChargingCostDto::Paid,
                "  ".into(),
                "USD".into(),
                None,
            ),
            MobileChargingPriceDraftDto::Absent
        );
        let mut value = input();
        value.cost = MobileChargingCostDto::Paid;
        value.terms = Some(crate::MobileChargingTermsDto::DirectFee);
        assert!(matches!(
            mobile_charging_validate_editor(value),
            MobileChargingValidationDto::Valid { .. }
        ));
    }

    #[test]
    fn price_draft_parses_dot_and_comma_with_currency_minor_units() {
        for amount in ["1.25", "1,25"] {
            assert_eq!(
                mobile_charging_parse_price_draft(
                    MobileChargingCostDto::Paid,
                    amount.into(),
                    "usd".into(),
                    Some(MobileChargingPriceBasisDto::PerHour),
                ),
                MobileChargingPriceDraftDto::Valid {
                    price: MobileChargingPriceDto {
                        amount_minor: 125,
                        currency: "USD".into(),
                        minor_unit_exponent: 2,
                        basis: MobileChargingPriceBasisDto::PerHour,
                    }
                }
            );
        }
        assert!(matches!(
            mobile_charging_parse_price_draft(
                MobileChargingCostDto::Paid,
                "100".into(),
                "JPY".into(),
                Some(MobileChargingPriceBasisDto::Purchase),
            ),
            MobileChargingPriceDraftDto::Valid {
                price: MobileChargingPriceDto {
                    amount_minor: 100,
                    minor_unit_exponent: 0,
                    ..
                }
            }
        ));
        assert!(matches!(
            mobile_charging_parse_price_draft(
                MobileChargingCostDto::Paid,
                "90000000000000.00".into(),
                "USD".into(),
                Some(MobileChargingPriceBasisDto::PerCharge),
            ),
            MobileChargingPriceDraftDto::Valid {
                price: MobileChargingPriceDto {
                    amount_minor: 9_000_000_000_000_000,
                    ..
                }
            }
        ));
    }

    #[test]
    fn price_draft_rejects_invalid_currency_amount_and_domain_bounds() {
        for (amount, currency) in [
            ("1.00", ""),
            ("1.00", "US"),
            ("1.00", "US$"),
            ("1.00", "USD"),
            ("1,234.56", "USD"),
            ("1.234", "USD"),
            ("0", "USD"),
            ("90000000000000.01", "USD"),
        ] {
            let actual = mobile_charging_parse_price_draft(
                MobileChargingCostDto::Paid,
                amount.into(),
                currency.into(),
                Some(MobileChargingPriceBasisDto::PerCharge),
            );
            if amount == "1.00" && currency == "USD" {
                assert!(matches!(actual, MobileChargingPriceDraftDto::Valid { .. }));
            } else {
                assert_eq!(
                    actual,
                    MobileChargingPriceDraftDto::Invalid,
                    "{amount} {currency}"
                );
            }
        }
    }
}
