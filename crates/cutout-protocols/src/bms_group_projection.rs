use cutout_core::{
    BmsVoltageObservation, ValueQualityDto, ValueSourceDto, VerificationStatusDto, Voltage,
    VoltageReadingDto,
};

/// Domain projection for one BMS voltage group before mobile DTO conversion.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BmsGroupProjection {
    /// One-based group index used by the mobile presentation.
    pub index: u16,
    /// One-based pack number when the protocol assigned one.
    pub pack_number: Option<u8>,
    /// One-based observation position within its pack when known.
    pub pack_reading_index: Option<u16>,
    /// Human-readable group label selected from available protocol identity.
    pub label: String,
    /// Stabilized group voltage and its provenance.
    pub voltage: VoltageReadingDto,
    /// Most recent raw voltage before stabilization.
    pub latest_voltage: Voltage,
    /// Oldest-to-newest bounded voltage history.
    pub recent_voltages: Vec<Voltage>,
    /// Host monotonic receipt times parallel to `recent_voltages`.
    pub recent_observation_milliseconds: Vec<u64>,
}

/// Projects ungrouped cell readings to sequential one-based BMS groups.
#[must_use]
pub fn bms_groups_from_cell_voltages(
    cell_voltages: &[VoltageReadingDto],
    first_observation_index: Option<u16>,
) -> Vec<BmsGroupProjection> {
    cell_voltages
        .iter()
        .enumerate()
        .filter_map(|(offset, voltage)| {
            let index = first_observation_index
                .unwrap_or_default()
                .checked_add(u16::try_from(offset).ok()?)?
                .checked_add(1)?;
            Some(BmsGroupProjection {
                index,
                pack_number: None,
                pack_reading_index: None,
                label: format!("group {index}"),
                voltage: *voltage,
                latest_voltage: Voltage::from_millivolts(voltage.value),
                recent_voltages: vec![Voltage::from_millivolts(voltage.value)],
                recent_observation_milliseconds: Vec::new(),
            })
        })
        .collect()
}

/// Projects decoder-assigned observations using protocol identities and history.
#[must_use]
pub fn bms_groups_from_observations(
    observations: &[BmsVoltageObservation],
) -> Vec<BmsGroupProjection> {
    observations
        .iter()
        .filter_map(|observation| {
            let index = observation.index.get().checked_add(1)?;
            let pack_number = observation
                .pack_index
                .and_then(|pack| pack.get().checked_add(1));
            let pack_reading_index = observation
                .pack_observation_index
                .and_then(|reading| reading.get().checked_add(1));
            let label = match (pack_number, pack_reading_index) {
                (Some(pack), Some(reading)) => format!("Pack {pack} · cell {reading}"),
                _ => format!("Reading {index}"),
            };
            Some(BmsGroupProjection {
                index,
                pack_number,
                pack_reading_index,
                label,
                voltage: VoltageReadingDto {
                    value: observation.voltage.as_millivolts(),
                    source: ValueSourceDto::Calculated,
                    quality: ValueQualityDto::Known,
                    verification: VerificationStatusDto::SourceVerified,
                },
                latest_voltage: observation.latest_voltage,
                recent_voltages: observation
                    .samples
                    .iter()
                    .map(|sample| sample.voltage)
                    .collect(),
                recent_observation_milliseconds: observation
                    .samples
                    .iter()
                    .map(|sample| sample.observed_at.as_milliseconds())
                    .collect(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use cutout_core::{ValueQualityDto, ValueSourceDto, VerificationStatusDto};

    use super::bms_groups_from_cell_voltages;

    #[test]
    fn cell_group_projection_preserves_indices_and_labels() {
        let groups = bms_groups_from_cell_voltages(
            &[cutout_core::VoltageReadingDto {
                value: 3_600,
                source: ValueSourceDto::Reported,
                quality: ValueQualityDto::Known,
                verification: VerificationStatusDto::Unverified,
            }],
            Some(2),
        );

        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].index, 3);
        assert_eq!(groups[0].label, "group 3");
        assert_eq!(groups[0].voltage.value, 3_600);
        assert_eq!(groups[0].voltage.source, ValueSourceDto::Reported);
    }
}
