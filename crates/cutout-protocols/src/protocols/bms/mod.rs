//! Shared standalone Smart BMS endpoint contract and projection helpers.
//!
//! Standalone BLE Smart BMS peripherals (JBD, Daly, JK/Jikong, ANT, Greenway, ENNOID)
//! report pack voltage, pack current, SOC/SOH, MOSFET state, cell voltages, and
//! temperatures independently of any vehicle controller. A standalone BMS never
//! implies a `VehicleKind` or an OEM vehicle model.

pub mod ant;
pub mod daly;
pub mod ennoid;
pub mod greenway;
pub mod jbd;
pub mod jikong;

use arrayvec::ArrayVec;
use cutout_core::{
    BATTERY_CELL_VOLTAGE_VALUES_MAX, BATTERY_TEMPERATURE_VALUES_PER_PAGE, BatteryCellVoltages,
    BatteryCurrent, BatteryInfo, BatteryLevel, BatteryPageMetadata, BatteryPagePayload,
    BatteryReadback, BmsCellIndex, BmsObservationIndex, BmsPackIndex, DeviceEvent, Measured,
    MonotonicTimestamp, ProtocolSelector, ProtocolTag, ReadOnlyResponse, SessionOutput,
    TelemetryDelta, Temperature, VerificationStatus, Voltage,
};

use crate::protocols::source_verified;

/// Maximum series cell count accepted from a standalone Smart BMS snapshot.
pub const MAX_STANDALONE_BMS_CELLS: usize = 48;

/// Maximum temperature sensor count accepted from a standalone Smart BMS snapshot.
pub const MAX_STANDALONE_BMS_TEMPERATURES: usize = 12;

/// Converts a signed milliamp reading where positive means current entering the battery
/// (charging) and negative means current leaving the battery (discharging).
#[must_use]
pub const fn current_from_positive_charge_milliamps(milliamps: i32) -> BatteryCurrent {
    if milliamps >= 0 {
        BatteryCurrent::current_in(milliamps.unsigned_abs())
    } else {
        BatteryCurrent::current_out(milliamps.unsigned_abs())
    }
}

/// Normalized, protocol-agnostic snapshot emitted by any standalone Smart BMS decoder.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct StandaloneBmsSnapshot {
    /// Explicit whole-pack series count, independent of the populated voltage slots.
    pub reported_series_cells: Option<cutout_core::SeriesCount>,
    /// Total pack voltage, when reported in this frame.
    pub pack_voltage: Option<Voltage>,
    /// Pack current with verified polarity, when reported in this frame.
    pub pack_current: Option<Measured<BatteryCurrent>>,
    /// Reported state of charge (`0..=100`%).
    pub soc: Option<BatteryLevel>,
    /// Reported state of health (`0..=100`%).
    pub soh_percent: Option<u8>,
    /// Remaining pack charge in milliamp-hours.
    pub remaining_capacity_mah: Option<u32>,
    /// Design / nominal pack capacity in milliamp-hours.
    pub design_capacity_mah: Option<u32>,
    /// Charge cycle count.
    pub cycle_count: Option<u32>,
    /// Whether the charge MOSFET is reported enabled.
    pub charge_mosfet_enabled: Option<bool>,
    /// Whether the discharge MOSFET is reported enabled.
    pub discharge_mosfet_enabled: Option<bool>,
    /// Whether active or passive cell balancing is reported active.
    pub balancer_active: Option<bool>,
    /// Raw protocol fault / protection bitmask.
    pub fault_flags: Option<u64>,
    /// Individual series cell slots in millivolts (`None` = unpopulated slot up to 48S).
    pub cell_voltages: ArrayVec<Option<Voltage>, MAX_STANDALONE_BMS_CELLS>,
    /// Starting 0-based series cell index for multi-page protocols such as Greenway page 2.
    pub cell_voltage_offset: u16,
    /// Protocol-native raw summary page selector so partial register replies do not overwrite each other.
    pub raw_page_selector: u8,
    /// Temperature sensor readings in millicelsius (up to 12 sensors).
    pub temperatures: ArrayVec<Temperature, MAX_STANDALONE_BMS_TEMPERATURES>,
}

fn reported_series(count: usize) -> Option<cutout_core::SeriesCount> {
    (1..=MAX_STANDALONE_BMS_CELLS)
        .contains(&count)
        .then(|| u8::try_from(count).ok().map(cutout_core::SeriesCount::new))
        .flatten()
}

impl StandaloneBmsSnapshot {
    /// Appends one cell slot (`0` mV records an unpopulated `None` slot to preserve indices).
    pub fn push_cell_slot(&mut self, millivolts: u16) {
        let entry = (millivolts > 0).then(|| Voltage::from_millivolts(i32::from(millivolts)));
        let _ = self.cell_voltages.try_push(entry);
    }

    /// Removes trailing empty (`None`) slots while preserving interior gaps.
    pub fn trim_trailing_empty_cell_slots(&mut self) {
        while self.cell_voltages.last() == Some(&None) {
            let _ = self.cell_voltages.pop();
        }
    }

    /// Returns whether this snapshot carries at least one usable measurement.
    #[must_use]
    pub fn has_any_measurement(&self) -> bool {
        self.pack_voltage.is_some()
            || self.pack_current.is_some()
            || self.soc.is_some()
            || self.soh_percent.is_some()
            || self.remaining_capacity_mah.is_some()
            || self.design_capacity_mah.is_some()
            || self.cycle_count.is_some()
            || self.cell_voltages.iter().any(Option::is_some)
            || !self.temperatures.is_empty()
    }

    /// Projects this snapshot into standard `cutout_core` telemetry and BMS readback events.
    ///
    /// Never populates vehicle speed, odometer, or `VehicleKind`.
    pub fn emit_events(&self, at_ms: MonotonicTimestamp, output: &mut Vec<SessionOutput>) {
        if !self.has_any_measurement() {
            return;
        }

        let highest_temp = self
            .temperatures
            .iter()
            .copied()
            .max_by_key(|t| t.as_millicelsius());

        let mut delta = TelemetryDelta::empty(at_ms);
        if let Some(voltage) = self.pack_voltage {
            delta.voltage = Some(source_verified(voltage));
        }
        if let Some(current) = self.pack_current {
            delta.battery_current = Some(current);
        }
        if let Some(soc) = self.soc {
            delta.battery_level_reported = Some(source_verified(soc));
        }
        if let Some(temp) = highest_temp {
            delta.battery_temperature = Some(source_verified(temp));
        }
        output.push(SessionOutput::Event(DeviceEvent::Telemetry(delta)));

        let battery_info = BatteryInfo {
            voltage: self.pack_voltage.map(source_verified),
            current: self.pack_current,
            level_reported: self.soc.map(source_verified),
            level_estimated: None,
            temperature: highest_temp.map(source_verified),
            raw_state: None,
        };

        // Emit pack metadata/current raw page so BmsCurrentSummary retains pack current.
        // Omit scalar temperature on the Raw page whenever typed Temperature pages are emitted,
        // avoiding double-counting in BmsTemperatureSummary.
        if self.pack_voltage.is_some() || self.pack_current.is_some() || self.soc.is_some() {
            let mut raw_info = battery_info;
            if !self.temperatures.is_empty() {
                raw_info.temperature = None;
            }
            let meta_page = BatteryPageMetadata::raw(
                ProtocolSelector::new(self.raw_page_selector),
                VerificationStatus::SourceVerified,
            );
            let readback = BatteryReadback::available(BatteryPagePayload::raw(meta_page, raw_info));
            output.push(SessionOutput::Event(DeviceEvent::ReadOnlyResponse(
                ReadOnlyResponse::Battery(
                    readback.with_reported_series_cells(self.reported_series_cells),
                ),
            )));
        }

        self.emit_cell_voltage_pages(battery_info, output);
        self.emit_temperature_pages(battery_info, output);
    }

    fn emit_cell_voltage_pages(&self, battery_info: BatteryInfo, output: &mut Vec<SessionOutput>) {
        // Emit populated cell runs in up to 15-cell pages so interior gaps preserve physical indices.
        // Tag cell runs distinctly by physical `first_cell` index so adjacent 16-cell register
        // banks (`0..16` and `16..32`) never collide in `same_bms_page` retention.
        let base_page = usize::from(self.cell_voltage_offset) / BATTERY_CELL_VOLTAGE_VALUES_MAX;
        let mut emitted_pages = 0_usize;
        let mut idx = 0_usize;
        while idx < self.cell_voltages.len() {
            if self.cell_voltages.get(idx).copied().flatten().is_none() {
                idx += 1;
                continue;
            }
            let run_start = idx;
            let mut page_cells = BatteryCellVoltages::new();
            while idx < self.cell_voltages.len()
                && page_cells.len() < BATTERY_CELL_VOLTAGE_VALUES_MAX
            {
                let Some(voltage) = self.cell_voltages.get(idx).copied().flatten() else {
                    break;
                };
                if page_cells.try_push(voltage).is_err() {
                    break;
                }
                idx += 1;
            }
            let selector_num =
                u8::try_from(base_page.saturating_add(emitted_pages).saturating_add(1))
                    .unwrap_or(u8::MAX);
            emitted_pages = emitted_pages.saturating_add(1);
            let first_cell = self
                .cell_voltage_offset
                .saturating_add(u16::try_from(run_start).unwrap_or(u16::MAX));
            let cell_tag = ProtocolTag::new(0x0100_u16.saturating_add(first_cell));
            let page_meta = BatteryPageMetadata::cell_voltage(
                ProtocolSelector::new(selector_num),
                VerificationStatus::SourceVerified,
            )
            .with_tag(cell_tag);
            let readback = BatteryReadback::available(BatteryPagePayload::cell_voltage(
                page_meta,
                battery_info,
                page_cells,
            ))
            .with_first_observation_index(BmsObservationIndex::new(first_cell))
            .with_observation_pack(BmsPackIndex::new(0), BmsCellIndex::new(first_cell));
            output.push(SessionOutput::Event(DeviceEvent::ReadOnlyResponse(
                ReadOnlyResponse::Battery(
                    readback.with_reported_series_cells(self.reported_series_cells),
                ),
            )));
        }
    }

    fn emit_temperature_pages(&self, battery_info: BatteryInfo, output: &mut Vec<SessionOutput>) {
        // Emit temperature pages (up to 6 sensors per page) with disjoint `0x0200+` tags so they
        // never collide with untagged raw pack metadata pages even when registers overlap.
        for (page_idx, chunk) in self
            .temperatures
            .chunks(BATTERY_TEMPERATURE_VALUES_PER_PAGE)
            .enumerate()
        {
            let mut slot_values = [None; BATTERY_TEMPERATURE_VALUES_PER_PAGE];
            for (slot, &temp) in slot_values.iter_mut().zip(chunk.iter()) {
                *slot = Some(source_verified(temp));
            }
            let selector_num = u8::try_from(page_idx.saturating_add(16)).unwrap_or(u8::MAX);
            let temp_tag = ProtocolTag::new(
                0x0200_u16.saturating_add(u16::try_from(page_idx).unwrap_or(u16::MAX)),
            );
            let page_meta = BatteryPageMetadata::temperature(
                ProtocolSelector::new(selector_num),
                VerificationStatus::SourceVerified,
            )
            .with_tag(temp_tag);
            let readback = BatteryReadback::available(BatteryPagePayload::temperature_values(
                page_meta,
                battery_info,
                slot_values,
            ));
            output.push(SessionOutput::Event(DeviceEvent::ReadOnlyResponse(
                ReadOnlyResponse::Battery(
                    readback.with_reported_series_cells(self.reported_series_cells),
                ),
            )));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cutout_core::{Capabilities, CommandKind, GattChannel, HostSession, SessionInput};

    use crate::protocols::{GenericReadOnlySession, ProtocolEndpointRole, ReadOnlyProtocolCodec};

    #[derive(Debug, Default)]
    struct FixtureBmsCodec;

    impl ReadOnlyProtocolCodec for FixtureBmsCodec {
        fn protocol_id(&self) -> &'static str {
            "fixture-bms"
        }

        fn display_name(&self) -> &'static str {
            "Fixture Smart BMS"
        }

        fn endpoint_role(&self) -> ProtocolEndpointRole {
            ProtocolEndpointRole::StandaloneBms
        }

        fn capabilities(&self) -> Capabilities {
            Capabilities::from_supported_commands([CommandKind::RequestBatteryInfo])
        }

        fn subscribe_channels(&self) -> &'static [GattChannel] {
            &[]
        }

        fn reset(&mut self) {}

        fn ingest_notification(
            &mut self,
            _channel: GattChannel,
            _service: Option<GattChannel>,
            _bytes: &[u8],
            monotonic_ms: MonotonicTimestamp,
            output: &mut Vec<SessionOutput>,
        ) {
            let mut snapshot = StandaloneBmsSnapshot {
                reported_series_cells: reported_series(20),
                pack_voltage: Some(Voltage::from_millivolts(74_000)),
                pack_current: Some(source_verified(current_from_positive_charge_milliamps(
                    -12_500,
                ))),
                soc: BatteryLevel::try_from_percent(82),
                ..StandaloneBmsSnapshot::default()
            };
            for i in 0..20_i32 {
                let _ = snapshot
                    .cell_voltages
                    .try_push(Some(Voltage::from_millivolts(3_690 + i * 2)));
            }
            let _ = snapshot
                .temperatures
                .try_push(Temperature::from_millicelsius(24_500));
            let _ = snapshot
                .temperatures
                .try_push(Temperature::from_millicelsius(31_200));
            snapshot.emit_events(monotonic_ms, output);
        }
    }

    #[test]
    fn standalone_bms_snapshot_projects_into_bms_summaries_without_vehicle_speed() {
        let mut host = HostSession::new(GenericReadOnlySession::new(FixtureBmsCodec));
        let channel = GattChannel::from_bytes([0; 16]);
        host.ingest(SessionInput::Notification {
            channel,
            service: None,
            bytes: &[1],
            monotonic_ms: MonotonicTimestamp::new(1_000),
        });

        let telemetry = host.session_state().telemetry();
        assert_eq!(
            telemetry.current.voltage.map(|m| m.value),
            Some(Voltage::from_millivolts(74_000))
        );
        assert_eq!(
            telemetry.current.battery_level_reported.map(|m| m.value),
            BatteryLevel::try_from_percent(82)
        );
        assert_eq!(telemetry.current.speed, None);
        assert_eq!(telemetry.current.distance, None);

        let obs = telemetry.bms.observation_summary();
        assert_eq!(obs.observed_count, 20);
        assert!(
            telemetry
                .bms
                .pages
                .iter()
                .all(|page| page.reported_series_cells() == reported_series(20))
        );
        assert_eq!(obs.lowest_index, Some(BmsObservationIndex::new(0)));
        assert_eq!(obs.highest_index, Some(BmsObservationIndex::new(19)));
        assert_eq!(
            obs.voltage_spread,
            Some(cutout_core::VoltageDelta::from_millivolts(38))
        );

        let temps = telemetry.bms.temperature_summary();
        assert_eq!(temps.readings.len(), 2);
        assert_eq!(
            temps.highest_temperature,
            Some(Temperature::from_millicelsius(31_200))
        );

        let currents = telemetry.bms.current_summary();
        assert!(currents.current.is_some());
    }
}
