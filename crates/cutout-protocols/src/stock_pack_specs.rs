use cutout_core::{BatteryEstimatorChemistry, ModelRegistryEntry};

/// Basis used for a published battery voltage figure.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VoltageBasis {
    /// Voltage used in the manufacturer's marketing name or specification.
    Marketed,
    /// Pack voltage at full charge.
    FullCharge,
    /// Published nominal pack voltage.
    Nominal,
    /// Published voltage whose meaning is not established.
    Unknown,
}

/// Published voltage value and its meaning.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PackVoltage {
    /// Published value in millivolts, if one was provided.
    pub value_millivolts: Option<u32>,
    /// Meaning assigned by the source evidence.
    pub basis: VoltageBasis,
    /// Source-specific explanation for this value.
    pub source_note: Option<&'static str>,
}

/// Source supporting an advertised stock-pack detail.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BatterySpecSource {
    /// Source URL.
    pub url: &'static str,
    /// Source publisher or repository evidence owner.
    pub publisher: &'static str,
    /// Source category as recorded in the research catalog.
    pub source_type: &'static str,
    /// Claims this source supports.
    pub supports: &'static [&'static str],
    /// Additional source context.
    pub note: Option<&'static str>,
}

/// One evidence-backed stock pack option for a repository model identity.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StockPackVariant {
    /// Repository model manufacturer key.
    pub manufacturer: &'static str,
    /// Repository model key.
    pub model: &'static str,
    /// Support tier recorded for this repository identity.
    pub support_tier: &'static str,
    /// Veteran firmware model IDs that resolve to this repository identity.
    pub veteran_model_ids: &'static [u16],
    /// `InMotion` V2 decoder model ID for this repository identity, if present.
    pub inmotion_v2_model_id: Option<u8>,
    /// Advertised variant name, if the maker names variants.
    pub name: Option<&'static str>,
    /// Whether this is a stock option.
    pub stock: bool,
    /// Advertised battery energy in watt-hours; never calculated from topology.
    pub advertised_wh: Option<u32>,
    /// Exact advertised energy in milliwatt-hours, preserving fractional Wh values.
    pub advertised_milliwatt_hours: Option<u32>,
    /// Advertised amp-hours, if explicitly published.
    /// Advertised amp-hours in milliamp-hours, preserving fractional Ah values.
    pub amp_hours_milliamp_hours: Option<u32>,
    /// Series cell count where repository/source evidence establishes it.
    pub series_cells: Option<u16>,
    /// Parallel cell strings where repository/source evidence establishes it.
    pub parallel_strings: Option<u16>,
    /// Number of battery groups when separately described by the source.
    pub battery_groups: Option<u16>,
    /// Cell chemistry or model, if established.
    pub cell_chemistry: Option<&'static str>,
    /// Evidence supporting topology fields.
    pub topology_evidence: Option<&'static str>,
    /// Repository file or source location containing topology evidence.
    pub repository_topology_evidence: Option<&'static str>,
    /// Published voltage figures, each retaining its stated basis.
    pub voltages: &'static [PackVoltage],
    /// Sources for this variant.
    pub sources: &'static [BatterySpecSource],
    /// Known interpretation caveats.
    pub caveats: &'static [&'static str],
}

impl StockPackVariant {
    /// Returns the verified estimator chemistry for this stock pack variant when its catalog
    /// `cell_chemistry` string establishes a single unambiguous chemistry.
    #[must_use]
    pub fn estimator_chemistry(&self) -> Option<BatteryEstimatorChemistry> {
        const LI_ION_MARKERS: [&str; 9] = [
            "nmc", "inr21700", "ncr18650", "molicel", "50s", "50gb", "50e", "50g", "40t",
        ];
        let chemistry = self.cell_chemistry?.to_ascii_lowercase();
        if chemistry.contains("not asserted") || chemistry.contains("unknown") {
            return None;
        }
        if chemistry.contains("lifepo4") || chemistry.contains("lfp") {
            return Some(BatteryEstimatorChemistry::LiFePO4);
        }
        if chemistry.contains("lipo") {
            return Some(BatteryEstimatorChemistry::LiPo);
        }
        if LI_ION_MARKERS
            .iter()
            .any(|marker| chemistry.contains(marker))
        {
            return Some(BatteryEstimatorChemistry::LiIon);
        }
        None
    }
}

include!(concat!(env!("OUT_DIR"), "/battery_specs.rs"));

/// BMS-reported topology used to disambiguate or cross-check stock variants.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct BatteryTopologyEvidence {
    /// Reported series-connected cell count.
    pub series_cells: Option<u16>,
    /// Reported parallel cell strings, not modules or packs.
    pub parallel_strings: Option<u16>,
}

/// Published cell-level reference that does not identify a complete pack.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BatteryCellReference {
    /// Cell manufacturer or design attribution.
    pub manufacturer: &'static str,
    /// Cell model identifier.
    pub cell_model: &'static str,
    /// Nominal single-cell voltage in millivolts, if sourced.
    pub nominal_voltage_millivolts: Option<u32>,
    /// Supporting sources.
    pub sources: &'static [BatterySpecSource],
    /// Limits on applying the cell data to a complete pack.
    pub caveats: &'static [&'static str],
}

/// Outcome of resolving advertised stock energy for a model and BMS topology.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StockPackResolution {
    /// The model has no matching entry in the evidence catalog.
    UnknownModel,
    /// The model has entries, but none are stock variants.
    NoStockVariant,
    /// No variant agrees with the reported topology.
    TopologyMismatch,
    /// A matching variant has no explicit advertised Wh value.
    CapacityNotAdvertised,
    /// A single compatible variant was resolved.
    Selected(&'static StockPackVariant),
    /// Several variants remain, but all publish the same Wh capacity.
    EquivalentCapacity(u32),
    /// Several compatible variants remain and publish different capacities.
    Ambiguous,
}

/// Returns all catalog variants matching an exact registered repository identity.
pub fn stock_pack_variants_for_model(
    model: &ModelRegistryEntry,
) -> impl Iterator<Item = &'static StockPackVariant> {
    let manufacturer = model.manufacturer.as_str();
    let model_name = model.model.as_str();
    STOCK_PACK_VARIANTS
        .iter()
        .filter(move |variant| variant.manufacturer == manufacturer && variant.model == model_name)
}

/// Resolves a stock variant using exact model identity and any reported cell topology.
#[must_use]
pub fn resolve_stock_pack(
    model: &ModelRegistryEntry,
    observed: BatteryTopologyEvidence,
) -> StockPackResolution {
    resolve_stock_pack_for_identity(model.manufacturer.as_str(), model.model.as_str(), observed)
}

/// Resolves a verified estimator chemistry when at least one compatible stock variant exists and
/// every compatible stock variant resolves to the exact same chemistry.
#[must_use]
pub fn resolve_stock_pack_chemistry(
    model: &ModelRegistryEntry,
    observed: BatteryTopologyEvidence,
) -> Option<BatteryEstimatorChemistry> {
    let manufacturer = model.manufacturer.as_str();
    let model_name = model.model.as_str();
    let mut resolved = None;

    for variant in STOCK_PACK_VARIANTS {
        if variant.manufacturer != manufacturer
            || variant.model != model_name
            || !variant.stock
            || !topology_matches(variant, observed)
        {
            continue;
        }
        let chemistry = variant.estimator_chemistry()?;
        match resolved {
            None => resolved = Some(chemistry),
            Some(existing) if existing == chemistry => {}
            Some(_) => return None,
        }
    }

    resolved
}

fn resolve_stock_pack_for_identity(
    manufacturer: &str,
    model_name: &str,
    observed: BatteryTopologyEvidence,
) -> StockPackResolution {
    let mut model_exists = false;
    let mut stock_variant_exists = false;
    let mut first_compatible = None;
    let mut compatible_count = 0usize;
    let mut common_capacity = None;
    let mut capacities_agree = true;

    for variant in STOCK_PACK_VARIANTS {
        if variant.manufacturer != manufacturer || variant.model != model_name {
            continue;
        }
        model_exists = true;
        if !variant.stock {
            continue;
        }
        stock_variant_exists = true;
        if !topology_matches(variant, observed) {
            continue;
        }
        compatible_count += 1;
        first_compatible.get_or_insert(variant);
        match (common_capacity, variant.advertised_wh) {
            (None, Some(capacity)) => common_capacity = Some(capacity),
            (Some(expected), Some(capacity)) if expected == capacity => {}
            _ => capacities_agree = false,
        }
    }

    if compatible_count == 0 {
        return if !model_exists {
            StockPackResolution::UnknownModel
        } else if !stock_variant_exists {
            StockPackResolution::NoStockVariant
        } else {
            StockPackResolution::TopologyMismatch
        };
    }
    if compatible_count == 1 {
        return first_compatible.map_or(StockPackResolution::UnknownModel, |variant| {
            variant
                .advertised_wh
                .map_or(StockPackResolution::CapacityNotAdvertised, |_| {
                    StockPackResolution::Selected(variant)
                })
        });
    }
    if !capacities_agree || common_capacity.is_none() {
        return if common_capacity.is_none() {
            StockPackResolution::CapacityNotAdvertised
        } else {
            StockPackResolution::Ambiguous
        };
    }
    common_capacity.map_or(StockPackResolution::Ambiguous, |capacity| {
        StockPackResolution::EquivalentCapacity(capacity)
    })
}

/// Returns explicit advertised Wh when model and reported topology resolve it safely.
#[must_use]
pub fn stock_pack_capacity_wh(
    model: &ModelRegistryEntry,
    series_cells: Option<u16>,
    parallel_strings: Option<u16>,
) -> Option<u32> {
    stock_pack_capacity_wh_for_identity(
        model.manufacturer.as_str(),
        model.model.as_str(),
        series_cells,
        parallel_strings,
    )
}

/// Returns advertised Wh for an exact repository manufacturer/model identity.
#[must_use]
pub fn stock_pack_capacity_wh_for_identity(
    manufacturer: &str,
    model: &str,
    series_cells: Option<u16>,
    parallel_strings: Option<u16>,
) -> Option<u32> {
    match resolve_stock_pack_for_identity(
        manufacturer,
        model,
        BatteryTopologyEvidence {
            series_cells,
            parallel_strings,
        },
    ) {
        StockPackResolution::Selected(variant) => variant.advertised_wh,
        StockPackResolution::EquivalentCapacity(capacity) => Some(capacity),
        StockPackResolution::UnknownModel
        | StockPackResolution::NoStockVariant
        | StockPackResolution::TopologyMismatch
        | StockPackResolution::CapacityNotAdvertised
        | StockPackResolution::Ambiguous => None,
    }
}

fn topology_matches(variant: &StockPackVariant, observed: BatteryTopologyEvidence) -> bool {
    observed.series_cells.is_none_or(|series| {
        variant
            .series_cells
            .is_none_or(|expected| expected == series)
    }) && observed.parallel_strings.is_none_or(|parallel| {
        variant
            .parallel_strings
            .is_none_or(|expected| expected == parallel)
    })
}

/// Returns advertised capacity for a confirmed Veteran firmware model ID.
#[must_use]
pub fn veteran_stock_pack_capacity_wh(
    model_id: u16,
    series_cells: Option<u16>,
    parallel_strings: Option<u16>,
) -> Option<u32> {
    crate::VeteranModelProfile::from_model_id(crate::VeteranModelId::new(model_id))?;
    let variant = STOCK_PACK_VARIANTS
        .iter()
        .find(|variant| variant.veteran_model_ids.contains(&model_id))?;
    match resolve_stock_pack_for_identity(
        variant.manufacturer,
        variant.model,
        BatteryTopologyEvidence {
            series_cells,
            parallel_strings,
        },
    ) {
        StockPackResolution::Selected(variant) => variant.advertised_wh,
        StockPackResolution::EquivalentCapacity(capacity) => Some(capacity),
        StockPackResolution::UnknownModel
        | StockPackResolution::NoStockVariant
        | StockPackResolution::TopologyMismatch
        | StockPackResolution::CapacityNotAdvertised
        | StockPackResolution::Ambiguous => None,
    }
}

/// Returns advertised Wh for an identified `InMotion` V2 model ID.
#[must_use]
pub fn inmotion_v2_stock_pack_capacity_wh(
    model_id: u8,
    series_cells: Option<u16>,
    parallel_strings: Option<u16>,
) -> Option<u32> {
    let variant = STOCK_PACK_VARIANTS
        .iter()
        .find(|variant| variant.inmotion_v2_model_id == Some(model_id))?;
    match resolve_stock_pack_for_identity(
        variant.manufacturer,
        variant.model,
        BatteryTopologyEvidence {
            series_cells,
            parallel_strings,
        },
    ) {
        StockPackResolution::Selected(variant) => variant.advertised_wh,
        StockPackResolution::EquivalentCapacity(capacity) => Some(capacity),
        StockPackResolution::UnknownModel
        | StockPackResolution::NoStockVariant
        | StockPackResolution::TopologyMismatch
        | StockPackResolution::CapacityNotAdvertised
        | StockPackResolution::Ambiguous => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BEGODE_FALCON_REGISTRY_ENTRY, NOSFET_AERO_REGISTRY_ENTRY};

    #[test]
    fn catalog_preserves_voltage_basis_and_explicit_advertised_capacity() {
        let aero = stock_pack_variants_for_model(&NOSFET_AERO_REGISTRY_ENTRY).collect::<Vec<_>>();
        assert_eq!(aero.len(), 1);
        assert_eq!(aero[0].advertised_wh, Some(1110));
        assert_eq!(aero[0].series_cells, Some(30));
        assert_eq!(aero[0].parallel_strings, Some(2));
        assert!(aero[0].voltages.iter().any(|voltage| {
            voltage.value_millivolts == Some(126_000) && voltage.basis == VoltageBasis::Marketed
        }));
        assert!(aero[0].voltages.iter().any(|voltage| {
            voltage.value_millivolts.is_none() && voltage.basis == VoltageBasis::Nominal
        }));
    }

    #[test]
    fn model_and_bms_topology_resolve_or_reject_advertised_capacity() {
        assert_eq!(
            stock_pack_capacity_wh(&NOSFET_AERO_REGISTRY_ENTRY, Some(30), Some(2)),
            Some(1110)
        );
        assert_eq!(
            stock_pack_capacity_wh(&NOSFET_AERO_REGISTRY_ENTRY, Some(30), Some(3)),
            None
        );
        assert_eq!(
            stock_pack_capacity_wh(&NOSFET_AERO_REGISTRY_ENTRY, Some(24), None),
            None
        );
    }

    #[test]
    fn distinct_cell_variants_with_equal_advertised_wh_need_no_topology_guess() {
        assert_eq!(
            resolve_stock_pack(
                &BEGODE_FALCON_REGISTRY_ENTRY,
                BatteryTopologyEvidence {
                    series_cells: Some(24),
                    parallel_strings: None,
                },
            ),
            StockPackResolution::EquivalentCapacity(900)
        );
        assert_eq!(
            stock_pack_capacity_wh(&BEGODE_FALCON_REGISTRY_ENTRY, Some(24), None),
            Some(900)
        );
        assert_eq!(
            stock_pack_capacity_wh(&BEGODE_FALCON_REGISTRY_ENTRY, Some(30), None),
            None
        );
    }

    #[test]
    fn veteran_lookup_requires_a_known_profile_and_matching_catalog_topology() {
        assert_eq!(
            veteran_stock_pack_capacity_wh(43, Some(30), Some(2)),
            Some(1110)
        );
        assert_eq!(veteran_stock_pack_capacity_wh(43, Some(30), Some(3)), None);
        assert_eq!(
            veteran_stock_pack_capacity_wh(4, Some(30), Some(2)),
            Some(2220)
        );
        assert_eq!(veteran_stock_pack_capacity_wh(999, None, None), None);
    }

    #[test]
    fn non_registry_firmware_ids_resolve_catalog_variants_without_guessing_topology() {
        // Firmware IDs 0 and 1 collapse to one protocol profile, while the sourced
        // catalog contains distinct 3200 Wh and 3600 Wh generations for that identity.
        assert_eq!(veteran_stock_pack_capacity_wh(0, Some(24), None), None);
        assert_eq!(veteran_stock_pack_capacity_wh(1, Some(24), None), None);
        assert_eq!(veteran_stock_pack_capacity_wh(0, Some(30), None), None);

        // The Patton's three cell variants remain indistinguishable without BMS chemistry,
        // but each advertises the same 2220 Wh capacity.
        assert_eq!(
            veteran_stock_pack_capacity_wh(4, Some(30), None),
            Some(2220)
        );
        assert_eq!(
            veteran_stock_pack_capacity_wh(4, Some(30), Some(2)),
            Some(2220)
        );
    }

    #[test]
    fn inmotion_v2_lookup_uses_decoder_ids_and_shared_capacity_only() {
        assert_eq!(
            inmotion_v2_stock_pack_capacity_wh(6, None, None),
            Some(1500)
        );
        assert_eq!(
            inmotion_v2_stock_pack_capacity_wh(7, None, None),
            Some(1750)
        );
        assert_eq!(
            inmotion_v2_stock_pack_capacity_wh(8, None, None),
            Some(3024)
        );
        assert_eq!(
            inmotion_v2_stock_pack_capacity_wh(9, None, None),
            Some(2400)
        );
        assert_eq!(inmotion_v2_stock_pack_capacity_wh(255, None, None), None);
    }

    #[test]
    fn compiled_reference_inventory_is_not_eligible_for_pack_selection() {
        assert!(STOCK_PACK_VARIANTS.iter().any(|variant| {
            variant.manufacturer == "Fiido"
                && variant.model == "Fiido model family"
                && !variant.stock
                && variant.advertised_milliwatt_hours == Some(280_800)
        }));
        assert_eq!(
            stock_pack_capacity_wh_for_identity("Fiido", "Fiido model family", None, None,),
            None
        );
        assert!(BATTERY_CELL_REFERENCES.iter().any(|cell| {
            cell.cell_model == "US18650VTC6" && cell.nominal_voltage_millivolts == Some(3600)
        }));
    }

    fn test_model_entry(manufacturer: &'static str, model: &'static str) -> ModelRegistryEntry {
        ModelRegistryEntry {
            manufacturer: cutout_core::ManufacturerKey::new(manufacturer),
            model: cutout_core::ModelKey::new(model),
            protocol_family: cutout_core::ProtocolFamily::VeteranLeaperkimNosfet,
            advertised_name_hints: &[],
            wire_model_id: None,
            battery: None,
            bms: None,
            gatt: &[],
            capabilities: cutout_core::Capabilities::from_supported_commands([]),
            verification: cutout_core::VerificationStatus::Unverified,
        }
    }

    #[test]
    fn resolve_stock_pack_chemistry_returns_only_unambiguous_verified_matches() {
        assert_eq!(
            resolve_stock_pack_chemistry(
                &NOSFET_AERO_REGISTRY_ENTRY,
                BatteryTopologyEvidence::default(),
            ),
            Some(BatteryEstimatorChemistry::LiIon)
        );
        assert_eq!(
            resolve_stock_pack_chemistry(
                &BEGODE_FALCON_REGISTRY_ENTRY,
                BatteryTopologyEvidence {
                    series_cells: Some(24),
                    parallel_strings: None,
                },
            ),
            Some(BatteryEstimatorChemistry::LiIon)
        );

        let onewheel_original = test_model_entry("Future Motion", "Onewheel Original");
        assert_eq!(
            resolve_stock_pack_chemistry(&onewheel_original, BatteryTopologyEvidence::default()),
            Some(BatteryEstimatorChemistry::LiFePO4)
        );

        let inmotion_v11 = test_model_entry("INMOTION", "V11");
        assert_eq!(
            resolve_stock_pack_chemistry(&inmotion_v11, BatteryTopologyEvidence::default()),
            None
        );

        let unknown_model = test_model_entry("Unknown", "Unregistered Wheel");
        assert_eq!(
            resolve_stock_pack_chemistry(&unknown_model, BatteryTopologyEvidence::default()),
            None
        );
    }
}
