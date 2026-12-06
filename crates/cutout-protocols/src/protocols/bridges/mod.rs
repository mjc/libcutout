//! BLE-to-UART / CAN telemetry bridge and logger protocols.
//!
//! Bridges stay explicitly separated from the inner motor controller and physical
//! vehicle class (`ProtocolEndpointRole::Bridge`, `inherent_vehicle_kind() == None`).

pub mod robogotchi;
