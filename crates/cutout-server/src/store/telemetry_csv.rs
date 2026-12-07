//! Durable storage for authenticated telemetry CSV drops.
//! Rows record metadata and byte counts; raw CSV files live beside the database.

use super::{
    Store, begin_write,
    capture_submissions::{create_private, staging_directory, sync_directory},
    db_error, hash, now_ms,
};
use crate::Error;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use std::{
    collections::HashSet,
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
};
use uuid::Uuid;

pub(crate) const MAX_TELEMETRY_CSV_BYTES: usize = 5 * 1024 * 1024;
const MAX_NOTE_BYTES: usize = 256;
const MAX_SHORT_META_BYTES: usize = 64;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct TelemetryCsvId(String);

impl TelemetryCsvId {
    pub(crate) fn parse(value: &str) -> Result<Self, Error> {
        let bytes = value.as_bytes();
        if bytes.len() != 28
            || bytes[8] != b'T'
            || bytes[18] != b'Z'
            || bytes[19] != b'-'
            || !bytes[..8].iter().all(u8::is_ascii_digit)
            || !bytes[9..18].iter().all(u8::is_ascii_digit)
            || !bytes[20..28]
                .iter()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(byte))
        {
            return Err(Error::Invalid);
        }
        Ok(Self(value.to_owned()))
    }

    fn generate(epoch_ms: u64) -> Result<Self, Error> {
        let parts = utc_parts(epoch_ms)?;
        let uuid = Uuid::new_v4();
        let suffix = &uuid.as_bytes()[..4];
        let id = format!(
            "{:04}{:02}{:02}T{:02}{:02}{:02}{:03}Z-{:02x}{:02x}{:02x}{:02x}",
            parts.year,
            parts.month,
            parts.day,
            parts.hour,
            parts.minute,
            parts.second,
            parts.millis,
            suffix[0],
            suffix[1],
            suffix[2],
            suffix[3]
        );
        Self::parse(&id)
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct TelemetryCsvMetadata {
    pub(crate) note: Option<String>,
    pub(crate) source: Option<String>,
    pub(crate) board: Option<String>,
    pub(crate) config_crc: Option<String>,
}

impl TelemetryCsvMetadata {
    pub(crate) fn validate(
        note: Option<String>,
        source: Option<String>,
        board: Option<String>,
        config_crc: Option<String>,
    ) -> Result<Self, Error> {
        Ok(Self {
            note: sanitize_text(note, MAX_NOTE_BYTES)?,
            source: sanitize_text(source, MAX_SHORT_META_BYTES)?,
            board: sanitize_text(board, MAX_SHORT_META_BYTES)?,
            config_crc: sanitize_config_crc(config_crc)?,
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub(crate) struct TelemetryCsvRecord {
    pub(crate) id: String,
    pub(crate) received_at: String,
    pub(crate) bytes: u64,
    pub(crate) rows: u64,
    pub(crate) sha256: String,
    pub(crate) note: Option<String>,
    pub(crate) source: Option<String>,
    pub(crate) board: Option<String>,
    pub(crate) config_crc: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum TelemetryCsvTarget {
    Latest,
    Id(TelemetryCsvId),
}

struct PublishedTelemetryCsv {
    path: PathBuf,
}

impl PublishedTelemetryCsv {
    fn keep(mut self) {
        self.path.clear();
    }
}

impl Drop for PublishedTelemetryCsv {
    fn drop(&mut self) {
        if !self.path.as_os_str().is_empty() {
            let _ = fs::remove_file(&self.path);
        }
    }
}

pub(super) fn objects_directory(database: &Path) -> PathBuf {
    let mut name = database.as_os_str().to_owned();
    name.push(".telemetry-csv");
    PathBuf::from(name)
}

pub(super) fn migrate_telemetry_csv(connection: &mut Connection) -> Result<(), Error> {
    let transaction = connection.transaction().map_err(db_error)?;
    transaction
        .execute_batch(include_str!("../../migrations/009_telemetry_csv.sql"))
        .map_err(db_error)?;
    transaction.commit().map_err(db_error)
}

pub(super) fn reconcile_telemetry_csv_objects(
    connection: &Connection,
    directory: &Path,
) -> Result<(), Error> {
    staging_directory(directory)?;
    let mut statement = connection
        .prepare("SELECT id FROM telemetry_csv_uploads")
        .map_err(db_error)?;
    let live = statement
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(db_error)?
        .collect::<Result<HashSet<_>, _>>()
        .map_err(db_error)?;
    drop(statement);
    for entry in fs::read_dir(directory).map_err(|_| Error::Unavailable)? {
        let entry = entry.map_err(|_| Error::Unavailable)?;
        let Some(name) = entry.file_name().into_string().ok() else {
            continue;
        };
        if name.ends_with(".partial")
            || (TelemetryCsvId::parse(&name).is_ok() && !live.contains(name.as_str()))
        {
            fs::remove_file(entry.path()).map_err(|_| Error::Unavailable)?;
        }
    }
    Ok(())
}

pub(super) fn copy_telemetry_csv_objects(source: &Path, output: &Path) -> Result<(), Error> {
    if !source.exists() {
        return Ok(());
    }
    let destination = objects_directory(&output.canonicalize().map_err(|_| Error::Unavailable)?);
    staging_directory(&destination)?;
    for entry in fs::read_dir(source).map_err(|_| Error::Unavailable)? {
        let entry = entry.map_err(|_| Error::Unavailable)?;
        let Some(name) = entry.file_name().into_string().ok() else {
            continue;
        };
        if TelemetryCsvId::parse(&name).is_err() {
            continue;
        }
        let target = destination.join(&name);
        fs::copy(entry.path(), &target).map_err(|_| Error::Unavailable)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&target, fs::Permissions::from_mode(0o600))
                .map_err(|_| Error::Unavailable)?;
        }
        File::open(&target)
            .and_then(|file| file.sync_all())
            .map_err(|_| Error::Unavailable)?;
    }
    sync_directory(&destination)
}

impl Store {
    pub(crate) async fn insert_telemetry_csv(
        &self,
        payload: Vec<u8>,
        rows: u64,
        metadata: TelemetryCsvMetadata,
    ) -> Result<TelemetryCsvRecord, Error> {
        if payload.is_empty() || payload.len() > MAX_TELEMETRY_CSV_BYTES || rows == 0 {
            return Err(Error::Invalid);
        }
        let bytes = u64::try_from(payload.len()).map_err(|_| Error::CaptureTooLarge)?;
        let sha256 = hash(&payload);
        let directory = self.telemetry_csv_objects.clone();
        let received_at_ms = now_ms()?;
        let received_at = format_utc_rfc3339_ms(received_at_ms)?;
        let (id, published) = tokio::task::spawn_blocking(move || {
            for _ in 0..3 {
                let candidate = TelemetryCsvId::generate(received_at_ms)?;
                match write_telemetry_file(&directory, &candidate, &payload) {
                    Ok(published) => return Ok((candidate, published)),
                    Err(Error::Conflict) => {}
                    Err(error) => return Err(error),
                }
            }
            Err(Error::Unavailable)
        })
        .await
        .map_err(|_| Error::Unavailable)??;

        self.call(move |connection| {
            let transaction = begin_write(connection)?;
            transaction
                .execute(
                    "INSERT INTO telemetry_csv_uploads(
                        id, received_at_ms, bytes, rows, sha256, note, source, board, config_crc
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                    params![
                        id.as_str(),
                        received_at_ms,
                        bytes,
                        rows,
                        sha256,
                        metadata.note,
                        metadata.source,
                        metadata.board,
                        metadata.config_crc
                    ],
                )
                .map_err(db_error)?;
            transaction.commit().map_err(db_error)?;
            published.keep();

            Ok(TelemetryCsvRecord {
                id: id.0,
                received_at,
                bytes,
                rows,
                sha256,
                note: metadata.note,
                source: metadata.source,
                board: metadata.board,
                config_crc: metadata.config_crc,
            })
        })
        .await
    }

    pub(crate) async fn list_telemetry_csv(
        &self,
        limit: u32,
    ) -> Result<Vec<TelemetryCsvRecord>, Error> {
        self.call(move |connection| {
            let mut statement = connection
                .prepare(
                    "SELECT id, received_at_ms, bytes, rows, sha256, note, source, board, config_crc
                     FROM telemetry_csv_uploads
                     ORDER BY received_at_ms DESC, seq DESC
                     LIMIT ?1",
                )
                .map_err(db_error)?;
            let rows = statement
                .query_map([limit], row_to_record)
                .map_err(db_error)?;
            let mut records = Vec::new();
            for row in rows {
                records.push(row.map_err(db_error)??);
            }
            Ok(records)
        })
        .await
    }

    pub(crate) async fn fetch_telemetry_csv(
        &self,
        target: TelemetryCsvTarget,
    ) -> Result<(TelemetryCsvRecord, Vec<u8>), Error> {
        let record = self
            .call(move |connection| match target {
                TelemetryCsvTarget::Latest => connection
                    .query_row(
                        "SELECT id, received_at_ms, bytes, rows, sha256, note, source, board, config_crc
                         FROM telemetry_csv_uploads
                         ORDER BY received_at_ms DESC, seq DESC
                         LIMIT 1",
                        [],
                        row_to_record,
                    )
                    .optional()
                    .map_err(db_error)?
                    .transpose()?
                    .ok_or(Error::NotFound),
                TelemetryCsvTarget::Id(id) => connection
                    .query_row(
                        "SELECT id, received_at_ms, bytes, rows, sha256, note, source, board, config_crc
                         FROM telemetry_csv_uploads
                         WHERE id = ?1",
                        [id.as_str()],
                        row_to_record,
                    )
                    .optional()
                    .map_err(db_error)?
                    .transpose()?
                    .ok_or(Error::NotFound),
            })
            .await?;

        let validated_id = TelemetryCsvId::parse(&record.id)?;
        let path = self.telemetry_csv_objects.join(validated_id.as_str());
        let expected_bytes = record.bytes;
        let payload =
            tokio::task::spawn_blocking(move || read_telemetry_file(&path, expected_bytes))
                .await
                .map_err(|_| Error::Unavailable)??;
        Ok((record, payload))
    }
}

fn row_to_record(row: &rusqlite::Row<'_>) -> rusqlite::Result<Result<TelemetryCsvRecord, Error>> {
    let id: String = row.get(0)?;
    let received_at_ms: u64 = row.get(1)?;
    let bytes: u64 = row.get(2)?;
    let rows: u64 = row.get(3)?;
    let sha256: String = row.get(4)?;
    let note: Option<String> = row.get(5)?;
    let source: Option<String> = row.get(6)?;
    let board: Option<String> = row.get(7)?;
    let config_crc: Option<String> = row.get(8)?;
    Ok(
        format_utc_rfc3339_ms(received_at_ms).map(|received_at| TelemetryCsvRecord {
            id,
            received_at,
            bytes,
            rows,
            sha256,
            note,
            source,
            board,
            config_crc,
        }),
    )
}

fn write_telemetry_file(
    directory: &Path,
    id: &TelemetryCsvId,
    payload: &[u8],
) -> Result<PublishedTelemetryCsv, Error> {
    staging_directory(directory)?;
    let partial = directory.join(format!("{}.{}.partial", id.as_str(), Uuid::new_v4()));
    let destination = directory.join(id.as_str());
    let write_result = (|| -> Result<(), Error> {
        let mut file = create_private(&partial)?;
        file.write_all(payload).map_err(|_| Error::Unavailable)?;
        file.sync_all().map_err(|_| Error::Unavailable)?;
        drop(file);
        match fs::hard_link(&partial, &destination) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                return Err(Error::Conflict);
            }
            Err(_) => return Err(Error::Unavailable),
        }
        let _ = fs::remove_file(&partial);
        sync_directory(directory)?;
        Ok(())
    })();
    if let Err(error) = write_result {
        let _ = fs::remove_file(&partial);
        return Err(error);
    }
    Ok(PublishedTelemetryCsv { path: destination })
}

fn read_telemetry_file(path: &Path, expected_bytes: u64) -> Result<Vec<u8>, Error> {
    let bytes = fs::read(path).map_err(|_| Error::Unavailable)?;
    let actual_bytes = u64::try_from(bytes.len()).map_err(|_| Error::Unavailable)?;
    if actual_bytes != expected_bytes {
        return Err(Error::Unavailable);
    }
    Ok(bytes)
}

fn sanitize_text(value: Option<String>, max_bytes: usize) -> Result<Option<String>, Error> {
    let Some(value) = value else {
        return Ok(None);
    };
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.len() > max_bytes || trimmed.chars().any(char::is_control) {
        return Err(Error::Invalid);
    }
    Ok(Some(trimmed.to_owned()))
}

fn sanitize_config_crc(value: Option<String>) -> Result<Option<String>, Error> {
    let Some(value) = value else {
        return Ok(None);
    };
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.len() > MAX_SHORT_META_BYTES
        || !trimmed
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_.:,-".contains(&byte))
    {
        return Err(Error::Invalid);
    }
    Ok(Some(trimmed.to_owned()))
}

struct UtcParts {
    year: i64,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
    second: u32,
    millis: u32,
}

fn utc_parts(epoch_ms: u64) -> Result<UtcParts, Error> {
    let total_secs = i64::try_from(epoch_ms / 1_000).map_err(|_| Error::Unavailable)?;
    let millis = u32::try_from(epoch_ms % 1_000).map_err(|_| Error::Unavailable)?;
    let days = total_secs.div_euclid(86_400);
    let day_secs = u32::try_from(total_secs.rem_euclid(86_400)).map_err(|_| Error::Unavailable)?;
    let hour = day_secs / 3_600;
    let minute = (day_secs % 3_600) / 60;
    let second = day_secs % 60;

    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = u64::try_from(z.rem_euclid(146_097)).map_err(|_| Error::Unavailable)?;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = i64::try_from(yoe).map_err(|_| Error::Unavailable)? + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = u32::try_from(doy - (153 * mp + 2) / 5 + 1).map_err(|_| Error::Unavailable)?;
    let month =
        u32::try_from(if mp < 10 { mp + 3 } else { mp - 9 }).map_err(|_| Error::Unavailable)?;
    let year = y + i64::from(month <= 2);
    if !(0..=9999).contains(&year) {
        return Err(Error::Unavailable);
    }
    Ok(UtcParts {
        year,
        month,
        day,
        hour,
        minute,
        second,
        millis,
    })
}

fn format_utc_rfc3339_ms(epoch_ms: u64) -> Result<String, Error> {
    let parts = utc_parts(epoch_ms)?;
    Ok(format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        parts.year, parts.month, parts.day, parts.hour, parts.minute, parts.second, parts.millis
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utc_formatting_matches_known_epoch_timestamps() {
        assert_eq!(
            format_utc_rfc3339_ms(0).expect("unix epoch"),
            "1970-01-01T00:00:00.000Z"
        );
        // 2024-02-29T23:59:59.456Z (leap year) -> 1709251199456 ms
        assert_eq!(
            format_utc_rfc3339_ms(1_709_251_199_456).expect("leap day"),
            "2024-02-29T23:59:59.456Z"
        );
    }

    #[test]
    fn id_parser_rejects_traversal_and_accepts_generated_ids() {
        let generated = TelemetryCsvId::generate(1_709_251_199_456).expect("id");
        assert!(generated.as_str().starts_with("20240229T235959456Z-"));
        assert_eq!(
            TelemetryCsvId::parse(generated.as_str()).expect("roundtrip"),
            generated
        );
        for invalid in [
            "latest",
            "../etc/passwd",
            "20240229T235959456Z-ABCDEF01",
            "20240229T235959456Z-1234567",
            "20240229T235959456Z/12345678",
        ] {
            assert_eq!(TelemetryCsvId::parse(invalid), Err(Error::Invalid));
        }
    }

    #[test]
    fn metadata_sanitization_bounds_and_cleans_fields() {
        let valid = TelemetryCsvMetadata::validate(
            Some("  hill climb test  ".into()),
            Some("trail-feel-qml".into()),
            Some("float-out-boy".into()),
            Some("0x1a2b3c4d".into()),
        )
        .expect("valid metadata");
        assert_eq!(valid.note.as_deref(), Some("hill climb test"));
        assert_eq!(valid.source.as_deref(), Some("trail-feel-qml"));
        assert_eq!(valid.board.as_deref(), Some("float-out-boy"));
        assert_eq!(valid.config_crc.as_deref(), Some("0x1a2b3c4d"));

        let blank =
            TelemetryCsvMetadata::validate(Some("   ".into()), Some(String::new()), None, None)
                .expect("blank metadata");
        assert_eq!(blank, TelemetryCsvMetadata::default());

        assert_eq!(
            TelemetryCsvMetadata::validate(Some("bad\nnote".into()), None, None, None),
            Err(Error::Invalid)
        );
        assert_eq!(
            TelemetryCsvMetadata::validate(Some("x".repeat(MAX_NOTE_BYTES + 1)), None, None, None),
            Err(Error::Invalid)
        );
        assert_eq!(
            TelemetryCsvMetadata::validate(None, None, None, Some("bad crc!".into())),
            Err(Error::Invalid)
        );
    }

    #[tokio::test]
    async fn insert_list_and_fetch_round_trip_and_order_newest_first() {
        let directory = tempfile::TempDir::new().expect("tempdir");
        let store = Store::open(&directory.path().join("server.sqlite")).expect("store");
        let first = store
            .insert_telemetry_csv(
                b"t_ms,erpm\n0,100\n".to_vec(),
                2,
                TelemetryCsvMetadata {
                    note: Some("first".into()),
                    ..Default::default()
                },
            )
            .await
            .expect("first insert");
        let second = store
            .insert_telemetry_csv(
                b"t_ms,erpm\n0,200\n100,300\n".to_vec(),
                3,
                TelemetryCsvMetadata {
                    note: Some("second".into()),
                    source: Some("vesc-tool".into()),
                    board: Some("float-out-boy".into()),
                    config_crc: Some("0xdeadbeef".into()),
                },
            )
            .await
            .expect("second insert");

        let listed = store.list_telemetry_csv(10).await.expect("list");
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0], second);
        assert_eq!(listed[1], first);

        let (latest_rec, latest_bytes) = store
            .fetch_telemetry_csv(TelemetryCsvTarget::Latest)
            .await
            .expect("latest");
        assert_eq!(latest_rec, second);
        assert_eq!(latest_bytes, b"t_ms,erpm\n0,200\n100,300\n");

        let (first_rec, first_bytes) = store
            .fetch_telemetry_csv(TelemetryCsvTarget::Id(
                TelemetryCsvId::parse(&first.id).expect("id"),
            ))
            .await
            .expect("by id");
        assert_eq!(first_rec, first);
        assert_eq!(first_bytes, b"t_ms,erpm\n0,100\n");
    }
}
