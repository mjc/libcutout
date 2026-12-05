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
    MonotonicTimestamp, ProtocolSelector, ReadOnlyResponse, SessionOutput, TelemetryDelta,
    Temperature, VerificationStatus, Voltage,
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
    /// Individual series cell voltages in millivolts (up to 48S).
    pub cell_voltages: ArrayVec<Voltage, MAX_STANDALONE_BMS_CELLS>,
    /// Starting 0-based series cell index for multi-page protocols such as Greenway page 2.
    pub cell_voltage_offset: u16,
    /// Temperature sensor readings in millicelsius (up to 12 sensors).
    pub temperatures: ArrayVec<Temperature, MAX_STANDALONE_BMS_TEMPERATURES>,
}

impl StandaloneBmsSnapshot {
    /// Returns whether this snapshot carries at least one usable measurement.
    #[must_use]
    pub fn has_any_measurement(&self) -> bool {
        self.pack_voltage.is_some()
            || self.pack_current.is_some()
            || self.soc.is_some()
            || !self.cell_voltages.is_empty()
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
                ProtocolSelector::new(0),
                VerificationStatus::SourceVerified,
            );
            let readback = BatteryReadback::available(BatteryPagePayload::raw(meta_page, raw_info));
            output.push(SessionOutput::Event(DeviceEvent::ReadOnlyResponse(
                ReadOnlyResponse::Battery(readback),
            )));
        }

        // Emit cell voltages in 15-cell pages so BmsObservationSummary stabilizes all cells up to 48S.
        let base_page = usize::from(self.cell_voltage_offset) / BATTERY_CELL_VOLTAGE_VALUES_MAX;
        for (page_idx, chunk) in self
            .cell_voltages
            .chunks(BATTERY_CELL_VOLTAGE_VALUES_MAX)
            .enumerate()
        {
            let mut page_cells = BatteryCellVoltages::new();
            for &cell in chunk {
                let _ = page_cells.try_push(cell);
            }
            let selector_num = u8::try_from(base_page.saturating_add(page_idx).saturating_add(1))
                .unwrap_or(u8::MAX);
            let first_cell = self.cell_voltage_offset.saturating_add(
                u16::try_from(page_idx.saturating_mul(BATTERY_CELL_VOLTAGE_VALUES_MAX))
                    .unwrap_or(u16::MAX),
            );
            let page_meta = BatteryPageMetadata::cell_voltage(
                ProtocolSelector::new(selector_num),
                VerificationStatus::SourceVerified,
            );
            let readback = BatteryReadback::available(BatteryPagePayload::cell_voltage(
                page_meta,
                battery_info,
                page_cells,
            ))
            .with_first_observation_index(BmsObservationIndex::new(first_cell))
            .with_observation_pack(BmsPackIndex::new(0), BmsCellIndex::new(first_cell));
            output.push(SessionOutput::Event(DeviceEvent::ReadOnlyResponse(
                ReadOnlyResponse::Battery(readback),
            )));
        }

        // Emit temperature pages (up to 6 sensors per page) so BmsTemperatureSummary retains all sensors.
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
            let page_meta = BatteryPageMetadata::temperature(
                ProtocolSelector::new(selector_num),
                VerificationStatus::SourceVerified,
            );
            let readback = BatteryReadback::available(BatteryPagePayload::temperature_values(
                page_meta,
                battery_info,
                slot_values,
            ));
            output.push(SessionOutput::Event(DeviceEvent::ReadOnlyResponse(
                ReadOnlyResponse::Battery(readback),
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
                    .try_push(Voltage::from_millivolts(3_690 + i * 2));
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
