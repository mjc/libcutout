use crate::{MobileGeoBoundsDto, MobileMapCoordinateDto};

use super::MobileChargingFilterDto;

/// One automatic nearby query selected by charging-map discovery policy.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct MobileChargingDiscoveryRequestDto {
    /// Search bounds around the origin, including antimeridian crossing when needed.
    pub bounds: MobileGeoBoundsDto,
    /// Location used to rank nearby spots.
    pub origin: MobileMapCoordinateDto,
    /// Current charging-map filters.
    pub filter: MobileChargingFilterDto,
    /// Number of nearest results requested.
    pub limit: u32,
}
