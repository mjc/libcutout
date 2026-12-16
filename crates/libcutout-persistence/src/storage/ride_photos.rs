use super::{RideId, StorageError};
use rusqlite::{Connection, params};
use uuid::Uuid;

/// Maximum number of locally stored photos attached to one ride.
pub const MAX_RIDE_PHOTOS: usize = 6;
/// Maximum encoded JPEG size accepted for one ride photo.
pub const MAX_RIDE_PHOTO_BYTES: usize = 1024 * 1024;

/// A small, locally stored JPEG attachment for a ride.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RidePhoto {
    /// Stable photo identifier.
    pub id: Uuid,
    /// Normalized JPEG bytes supplied by the native client.
    pub jpeg: Vec<u8>,
}

pub(super) fn ensure_schema(connection: &Connection) -> Result<(), StorageError> {
    connection.execute_batch(
        "CREATE TABLE IF NOT EXISTS ride_photos (
            id TEXT PRIMARY KEY NOT NULL,
            ride_id TEXT NOT NULL REFERENCES rides(id) ON DELETE CASCADE,
            position INTEGER NOT NULL CHECK (position >= 0),
            jpeg BLOB NOT NULL CHECK (length(jpeg) BETWEEN 4 AND 1048576),
            UNIQUE (ride_id, position)
        );
        CREATE INDEX IF NOT EXISTS ride_photos_by_ride ON ride_photos(ride_id, position);",
    )?;
    Ok(())
}

pub(super) fn add(
    connection: &Connection,
    ride_id: RideId,
    jpeg: &[u8],
) -> Result<Uuid, StorageError> {
    if jpeg.len() < 4 || jpeg.len() > MAX_RIDE_PHOTO_BYTES || !has_jpeg_markers(jpeg) {
        return Err(StorageError::RidePhotoInvalid);
    }
    let ride_key = ride_id.uuid().to_string();
    let photo_count: i64 = connection.query_row(
        "SELECT COUNT(*) FROM ride_photos WHERE ride_id = ?1",
        [&ride_key],
        |row| row.get(0),
    )?;
    if usize::try_from(photo_count).unwrap_or(usize::MAX) >= MAX_RIDE_PHOTOS {
        return Err(StorageError::RidePhotoLimitExceeded);
    }
    let next_position: i64 = connection.query_row(
        "SELECT COALESCE(MAX(position) + 1, 0) FROM ride_photos WHERE ride_id = ?1",
        [&ride_key],
        |row| row.get(0),
    )?;
    let photo_id = Uuid::new_v4();
    let inserted = connection.execute(
        "INSERT INTO ride_photos (id, ride_id, position, jpeg) \
         SELECT ?1, id, ?2, ?3 FROM rides WHERE id = ?4",
        params![photo_id.to_string(), next_position, jpeg, ride_key],
    )?;
    if inserted == 0 {
        return Err(StorageError::NotFound);
    }
    Ok(photo_id)
}

pub(super) fn list(
    connection: &Connection,
    ride_id: RideId,
) -> Result<Vec<RidePhoto>, StorageError> {
    let ride_key = ride_id.uuid().to_string();
    let ride_exists: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM rides WHERE id = ?1)",
        [&ride_key],
        |row| row.get(0),
    )?;
    if !ride_exists {
        return Err(StorageError::NotFound);
    }
    let mut statement = connection
        .prepare("SELECT id, jpeg FROM ride_photos WHERE ride_id = ?1 ORDER BY position ASC")?;
    let rows = statement.query_map([ride_key], |row| {
        let raw_id: String = row.get(0)?;
        let id = Uuid::parse_str(&raw_id).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(
                raw_id.len(),
                rusqlite::types::Type::Text,
                Box::new(error),
            )
        })?;
        Ok(RidePhoto {
            id,
            jpeg: row.get(1)?,
        })
    })?;
    rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
}

pub(super) fn remove(
    connection: &Connection,
    ride_id: RideId,
    photo_id: Uuid,
) -> Result<bool, StorageError> {
    let ride_key = ride_id.uuid().to_string();
    let photo_key = photo_id.to_string();
    let removed = connection.execute(
        "DELETE FROM ride_photos WHERE ride_id = ?1 AND id = ?2",
        params![ride_key, photo_key],
    )?;
    Ok(removed > 0)
}

fn has_jpeg_markers(jpeg: &[u8]) -> bool {
    jpeg.starts_with(&[0xff, 0xd8]) && jpeg.ends_with(&[0xff, 0xd9])
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;
    use std::fs;

    #[test]
    fn add_list_remove_preserve_order_and_isolate_rides() {
        let connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(
                "CREATE TABLE rides (id TEXT PRIMARY KEY NOT NULL);
                 PRAGMA foreign_keys = ON;",
            )
            .unwrap();
        ensure_schema(&connection).unwrap();
        let first_ride = RideId::new();
        let other_ride = RideId::new();
        connection
            .execute(
                "INSERT INTO rides (id) VALUES (?1), (?2)",
                params![first_ride.uuid().to_string(), other_ride.uuid().to_string()],
            )
            .unwrap();
        let first = add(&connection, first_ride, &[0xff, 0xd8, 1, 0xff, 0xd9]).unwrap();
        let second = add(&connection, first_ride, &[0xff, 0xd8, 2, 0xff, 0xd9]).unwrap();
        let other = add(&connection, other_ride, &[0xff, 0xd8, 3, 0xff, 0xd9]).unwrap();
        assert_eq!(
            list(&connection, first_ride)
                .unwrap()
                .iter()
                .map(|photo| photo.id)
                .collect::<Vec<_>>(),
            [first, second]
        );
        assert!(!remove(&connection, other_ride, first).unwrap());
        assert_eq!(list(&connection, other_ride).unwrap()[0].id, other);
        assert!(remove(&connection, first_ride, first).unwrap());
        assert_eq!(list(&connection, first_ride).unwrap()[0].id, second);
        let third = add(&connection, first_ride, &[0xff, 0xd8, 4, 0xff, 0xd9]).unwrap();
        assert_eq!(
            list(&connection, first_ride)
                .unwrap()
                .iter()
                .map(|photo| photo.id)
                .collect::<Vec<_>>(),
            [second, third]
        );
        connection
            .execute(
                "DELETE FROM rides WHERE id = ?1",
                [other_ride.uuid().to_string()],
            )
            .unwrap();
        assert_eq!(
            connection
                .query_row(
                    "SELECT COUNT(*) FROM ride_photos WHERE ride_id = ?1",
                    [other_ride.uuid().to_string()],
                    |row| row.get::<_, i64>(0)
                )
                .unwrap(),
            0
        );
        assert!(matches!(
            list(&connection, other_ride),
            Err(StorageError::NotFound)
        ));
    }

    #[test]
    fn rejects_invalid_jpeg_and_enforces_photo_and_byte_limits() {
        let connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch("CREATE TABLE rides (id TEXT PRIMARY KEY NOT NULL);")
            .unwrap();
        ensure_schema(&connection).unwrap();
        let ride_id = RideId::new();
        connection
            .execute(
                "INSERT INTO rides (id) VALUES (?1)",
                [ride_id.uuid().to_string()],
            )
            .unwrap();
        assert!(matches!(
            add(&connection, ride_id, &[1, 2, 3, 4]),
            Err(StorageError::RidePhotoInvalid)
        ));
        assert!(matches!(
            add(&connection, ride_id, &vec![0xff; MAX_RIDE_PHOTO_BYTES + 1]),
            Err(StorageError::RidePhotoInvalid)
        ));
        for _ in 0..MAX_RIDE_PHOTOS {
            add(&connection, ride_id, &[0xff, 0xd8, 1, 0xff, 0xd9]).unwrap();
        }
        assert!(matches!(
            add(&connection, ride_id, &[0xff, 0xd8, 1, 0xff, 0xd9]),
            Err(StorageError::RidePhotoLimitExceeded)
        ));
        assert!(matches!(
            add(&connection, RideId::new(), &[0xff, 0xd8, 1, 0xff, 0xd9]),
            Err(StorageError::NotFound)
        ));
    }

    #[test]
    fn database_migrates_reopens_and_keeps_photos_out_of_ride_export() {
        use super::super::{RideDatabase, RideSource};

        let directory = tempfile::tempdir().unwrap();
        let database_path = directory.path().join("ride.sqlite");
        let export_path = directory.path().join("ride.json");
        let database = RideDatabase::open(&database_path).unwrap();
        let ride_id = database.create_ride(RideSource::Live, 100).unwrap();
        let photo_id = database
            .add_ride_photo(ride_id, &[0xff, 0xd8, 1, 0xff, 0xd9])
            .unwrap();
        database.export_ride_json(ride_id, &export_path).unwrap();
        let export = fs::read_to_string(&export_path).unwrap();
        assert!(!export.contains("ride_photos"));
        assert!(!export.contains(&photo_id.to_string()));
        database.shutdown().unwrap();

        // Model a prior schema that predates the photo table, then exercise the v67 migration.
        Connection::open(&database_path)
            .unwrap()
            .execute_batch("DROP TABLE ride_photos; PRAGMA user_version = 67;")
            .unwrap();
        let migrated = RideDatabase::open(&database_path).unwrap();
        assert_eq!(
            migrated.ride_photos(ride_id).unwrap(),
            Vec::<RidePhoto>::new()
        );
        let second_photo = migrated
            .add_ride_photo(ride_id, &[0xff, 0xd8, 2, 0xff, 0xd9])
            .unwrap();
        migrated.shutdown().unwrap();

        let reopened = RideDatabase::open(&database_path).unwrap();
        assert_eq!(reopened.ride_photos(ride_id).unwrap()[0].id, second_photo);
        reopened.shutdown().unwrap();
    }
}
