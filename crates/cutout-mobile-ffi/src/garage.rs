//! `UniFFI` bindings for durable multi-vehicle garage snapshots.

use cutout_core::VehicleKind;
use libcutout_persistence::GarageVehicleRecord;

use crate::{
    MobileRideDatabaseError, MobileVehicleKindDto, RideDatabaseHandle, map_ride_database_error,
};

/// Persisted snapshot for one previously connected vehicle in the user's garage.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileGarageVehicleDto {
    /// Stable platform-local Bluetooth or device identifier.
    pub platform_identifier: String,
    /// Display name advertised by the device or resolved at last connection.
    pub display_name: String,
    /// Optional user-assigned short label.
    pub nickname: Option<String>,
    /// Physical vehicle category.
    pub vehicle_kind: MobileVehicleKindDto,
    /// Wall-clock Unix epoch timestamp in milliseconds of the latest connection.
    pub last_connected_at_ms: u64,
    /// Last observed battery percentage (`0..=100`), if known.
    pub last_battery_percent: Option<u8>,
    /// Last observed pack voltage in millivolts, if known.
    pub last_voltage_mv: Option<u32>,
    /// Last observed cumulative odometer in millimetres, if known.
    pub last_odometer_mm: Option<u64>,
    /// Wall-clock Unix epoch timestamp in milliseconds when `last_battery_percent` was observed.
    pub battery_observed_at_ms: Option<u64>,
}

impl From<GarageVehicleRecord> for MobileGarageVehicleDto {
    fn from(value: GarageVehicleRecord) -> Self {
        Self {
            platform_identifier: value.platform_identifier,
            display_name: value.display_name,
            nickname: value.nickname,
            vehicle_kind: value.vehicle_kind.into(),
            last_connected_at_ms: value.last_connected_at_ms,
            last_battery_percent: value.last_battery_percent,
            last_voltage_mv: value.last_voltage_mv,
            last_odometer_mm: value.last_odometer_mm,
            battery_observed_at_ms: value.battery_observed_at_ms,
        }
    }
}

/// Upsert payload for recording or refreshing a vehicle in the garage.
///
/// Leaving `nickname` or `last_odometer_mm` as `None` preserves previously saved values, and
/// older `last_connected_at_ms` upserts do not regress newer names, vehicle kinds, or odometer
/// readings. When a newer `battery_observed_at_ms` is provided, `(last_battery_percent,
/// last_voltage_mv, battery_observed_at_ms)` replace atomically.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileGarageVehicleUpsertDto {
    /// Stable platform-local Bluetooth or device identifier.
    pub platform_identifier: String,
    /// Display name advertised by the device or resolved at last connection.
    pub display_name: String,
    /// Optional user-assigned short label.
    pub nickname: Option<String>,
    /// Physical vehicle category.
    pub vehicle_kind: MobileVehicleKindDto,
    /// Wall-clock Unix epoch timestamp in milliseconds of the latest connection.
    pub last_connected_at_ms: u64,
    /// Last observed battery percentage (`0..=100`), if known.
    pub last_battery_percent: Option<u8>,
    /// Last observed pack voltage in millivolts, if known.
    pub last_voltage_mv: Option<u32>,
    /// Last observed cumulative odometer in millimetres, if known.
    pub last_odometer_mm: Option<u64>,
    /// Wall-clock Unix epoch timestamp in milliseconds when `last_battery_percent` was observed.
    pub battery_observed_at_ms: Option<u64>,
}

impl From<MobileGarageVehicleUpsertDto> for GarageVehicleRecord {
    fn from(value: MobileGarageVehicleUpsertDto) -> Self {
        Self {
            platform_identifier: value.platform_identifier,
            display_name: value.display_name,
            nickname: value.nickname,
            vehicle_kind: VehicleKind::from(value.vehicle_kind),
            last_connected_at_ms: value.last_connected_at_ms,
            last_battery_percent: value.last_battery_percent,
            last_voltage_mv: value.last_voltage_mv,
            last_odometer_mm: value.last_odometer_mm,
            battery_observed_at_ms: value.battery_observed_at_ms,
        }
    }
}

#[uniffi::export]
impl RideDatabaseHandle {
    /// Lists all saved garage vehicles ordered by `last_connected_at_ms DESC, platform_identifier ASC`.
    ///
    /// # Errors
    ///
    /// Returns a typed database error when SQLite read fails or stored data is corrupt.
    pub fn list_garage_vehicles(
        &self,
    ) -> Result<Vec<MobileGarageVehicleDto>, MobileRideDatabaseError> {
        self.inner
            .list_garage_vehicles()
            .map(|vehicles| vehicles.into_iter().map(Into::into).collect())
            .map_err(map_ride_database_error)
    }

    /// Inserts or updates a garage vehicle snapshot. Older `last_connected_at_ms` upserts do not
    /// regress newer metadata or odometer values, and newer `battery_observed_at_ms` snapshots
    /// replace `(last_battery_percent, last_voltage_mv, battery_observed_at_ms)` atomically.
    ///
    /// # Errors
    ///
    /// Returns a typed database error when text/battery validation or SQLite write fails.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI owns boundary records"
    )]
    pub fn upsert_garage_vehicle(
        &self,
        record: MobileGarageVehicleUpsertDto,
    ) -> Result<(), MobileRideDatabaseError> {
        self.inner
            .upsert_garage_vehicle(record.into())
            .map_err(map_ride_database_error)
    }

    /// Assigns or clears the user-defined nickname for an existing garage vehicle.
    ///
    /// # Errors
    ///
    /// Returns [`MobileRideDatabaseError::NotFound`] if the vehicle is absent, or a typed
    /// database error when validation or SQLite write fails.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI owns boundary strings"
    )]
    pub fn rename_garage_vehicle(
        &self,
        platform_identifier: String,
        nickname: Option<String>,
    ) -> Result<(), MobileRideDatabaseError> {
        self.inner
            .rename_garage_vehicle(&platform_identifier, nickname.as_deref())
            .map_err(map_ride_database_error)
    }

    /// Removes a vehicle from the garage by `platform_identifier`.
    ///
    /// # Errors
    ///
    /// Returns a typed database error when the identifier is empty or SQLite write fails.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI owns boundary strings"
    )]
    pub fn remove_garage_vehicle(
        &self,
        platform_identifier: String,
    ) -> Result<(), MobileRideDatabaseError> {
        self.inner
            .remove_garage_vehicle(&platform_identifier)
            .map_err(map_ride_database_error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn garage_ffi_round_trip_upsert_rename_list_and_remove() {
        let _guard = crate::tests::RIDE_DATABASE_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let db_path =
            std::env::temp_dir().join(format!("cutout-ffi-garage-{}.sqlite", uuid::Uuid::new_v4()));
        let handle = crate::open_ride_database(db_path.to_string_lossy().into_owned()).unwrap();

        handle
            .upsert_garage_vehicle(MobileGarageVehicleUpsertDto {
                platform_identifier: "euc-1".to_owned(),
                display_name: "InMotion V14".to_owned(),
                nickname: None,
                vehicle_kind: MobileVehicleKindDto::ElectricUnicycle,
                last_connected_at_ms: 10_000,
                last_battery_percent: Some(77),
                last_voltage_mv: Some(118_400),
                last_odometer_mm: Some(920_000_000),
                battery_observed_at_ms: Some(9_500),
            })
            .unwrap();

        handle
            .rename_garage_vehicle("euc-1".to_owned(), Some("Trail Rig".to_owned()))
            .unwrap();

        // Reconnect without battery reading -> preserves previous nickname, battery, and timestamp.
        handle
            .upsert_garage_vehicle(MobileGarageVehicleUpsertDto {
                platform_identifier: "euc-1".to_owned(),
                display_name: "InMotion V14".to_owned(),
                nickname: None,
                vehicle_kind: MobileVehicleKindDto::ElectricUnicycle,
                last_connected_at_ms: 20_000,
                last_battery_percent: None,
                last_voltage_mv: None,
                last_odometer_mm: None,
                battery_observed_at_ms: None,
            })
            .unwrap();

        let listed = handle.list_garage_vehicles().unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].nickname.as_deref(), Some("Trail Rig"));
        assert_eq!(listed[0].last_connected_at_ms, 20_000);
        assert_eq!(listed[0].last_battery_percent, Some(77));
        assert_eq!(listed[0].battery_observed_at_ms, Some(9_500));

        assert!(matches!(
            handle.rename_garage_vehicle("missing".to_owned(), Some("X".to_owned())),
            Err(MobileRideDatabaseError::NotFound)
        ));

        handle.remove_garage_vehicle("euc-1".to_owned()).unwrap();
        assert_eq!(handle.list_garage_vehicles().unwrap(), Vec::new());

        handle.shutdown().unwrap();
        let _ = std::fs::remove_file(db_path);
    }
}
