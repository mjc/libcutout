//! Local photo copies attached to an individual saved ride.

use uuid::Uuid;

use crate::{
    MobileRideDatabaseError, MobileRideIdDto, RideDatabaseHandle, map_ride_database_error,
    parse_mobile_ride_id,
};

/// A normalized image. No original path, platform library identifier or access token is stored.
#[derive(Clone, Eq, PartialEq, uniffi::Record)]
pub struct MobileRidePhotoDto {
    /// Stable identifier for removal from this ride.
    pub id: String,
    /// Re-encoded JPEG data.
    pub jpeg: Vec<u8>,
}

impl std::fmt::Debug for MobileRidePhotoDto {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MobileRidePhotoDto")
            .field("bytes", &self.jpeg.len())
            .finish_non_exhaustive()
    }
}

/// Storage bounds used by the native photo pickers.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileRidePhotoLimitsDto {
    /// Photos per ride.
    pub count: u32,
    /// Maximum size of a single JPEG.
    pub bytes_per_photo: u32,
}

/// Return the same limits enforced by the database writer.
#[uniffi::export]
#[must_use]
pub fn mobile_ride_photo_limits() -> MobileRidePhotoLimitsDto {
    MobileRidePhotoLimitsDto {
        count: u32::try_from(libcutout_persistence::MAX_RIDE_PHOTOS).unwrap_or(u32::MAX),
        bytes_per_photo: u32::try_from(libcutout_persistence::MAX_RIDE_PHOTO_BYTES)
            .unwrap_or(u32::MAX),
    }
}

#[uniffi::export]
impl RideDatabaseHandle {
    /// Attach a JPEG re-encoded by the platform without the source metadata.
    ///
    /// # Errors
    /// Returns an error for an unknown ride, invalid image, or storage limit.
    pub fn add_ride_photo(
        &self,
        ride_id: &MobileRideIdDto,
        jpeg: &[u8],
    ) -> Result<String, MobileRideDatabaseError> {
        self.inner
            .add_ride_photo(parse_mobile_ride_id(ride_id)?, jpeg)
            .map(|id| id.to_string())
            .map_err(map_ride_database_error)
    }

    /// Read one ride's local photos in attachment order.
    ///
    /// # Errors
    /// Returns an error for an unknown ride or a failed database read.
    pub fn ride_photos(
        &self,
        ride_id: &MobileRideIdDto,
    ) -> Result<Vec<MobileRidePhotoDto>, MobileRideDatabaseError> {
        let photos = self
            .inner
            .ride_photos(parse_mobile_ride_id(ride_id)?)
            .map_err(map_ride_database_error)?;
        Ok(photos
            .into_iter()
            .map(|photo| MobileRidePhotoDto {
                id: photo.id.to_string(),
                jpeg: photo.jpeg,
            })
            .collect())
    }

    /// Remove only a matching attachment. The rider's original image is untouched.
    ///
    /// # Errors
    /// Returns an error for malformed identifiers or a failed database write.
    pub fn remove_ride_photo(
        &self,
        ride_id: &MobileRideIdDto,
        photo_id: &str,
    ) -> Result<bool, MobileRideDatabaseError> {
        let photo =
            Uuid::parse_str(photo_id).map_err(|_| MobileRideDatabaseError::InvalidIdentifier)?;
        self.inner
            .remove_ride_photo(parse_mobile_ride_id(ride_id)?, photo)
            .map_err(map_ride_database_error)
    }
}

#[cfg(test)]
mod tests {
    use crate::{MobileRideDatabaseError, MobileRideSourceDto, open_ride_database};
    use uuid::Uuid;

    #[test]
    fn ride_photos_are_scoped_to_the_ride_and_removable_after_reopen() {
        let _guard = crate::tests::RIDE_DATABASE_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let directory = std::env::temp_dir().join(format!("cutout-photos-{}", Uuid::new_v4()));
        std::fs::create_dir(&directory).unwrap();
        let path = directory
            .join("photos.sqlite")
            .to_string_lossy()
            .into_owned();
        let db = open_ride_database(path.clone()).unwrap();
        let ride = db.create_ride(MobileRideSourceDto::Live, 1_000).unwrap();
        let other = db.create_ride(MobileRideSourceDto::Live, 2_000).unwrap();
        let jpeg = vec![0xff, 0xd8, 0xff, 0xd9];
        let id = db.add_ride_photo(&ride, &jpeg).unwrap();
        assert!(Uuid::parse_str(&id).is_ok());
        db.shutdown().unwrap();
        drop(db);
        let db = open_ride_database(path).unwrap();
        assert_eq!(db.ride_photos(&other).unwrap().len(), 0);
        assert!(!db.remove_ride_photo(&other, &id).unwrap());
        assert_eq!(
            db.remove_ride_photo(&ride, "invalid"),
            Err(MobileRideDatabaseError::InvalidIdentifier)
        );
        let photos = db.ride_photos(&ride).unwrap();
        assert_eq!(photos.len(), 1);
        assert_eq!(photos[0].id, id);
        assert_eq!(photos[0].jpeg, jpeg);
        assert!(db.remove_ride_photo(&ride, &id).unwrap());
        assert_eq!(db.ride_photos(&ride).unwrap().len(), 0);
        db.shutdown().unwrap();
        drop(db);
        std::fs::remove_dir_all(directory).unwrap();
    }
}
