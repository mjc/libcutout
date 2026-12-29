//! Shared remembered-device lookup and legacy preference migration.

use crate::{MobileRideDatabaseError, RideDatabaseHandle};

/// Canonical saved-device view and migration receipts for platform preference adapters.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileRememberedDeviceDto {
    /// Selected platform-local identifier, if one is saved.
    pub platform_identifier: Option<String>,
    /// Canonical persisted display name, if one is available.
    pub display_name: Option<String>,
    /// The platform may remove its legacy selection key after this succeeds.
    pub migrated_selection: bool,
    /// The platform may remove its legacy name key after this succeeds.
    pub migrated_name: bool,
}

#[uniffi::export]
impl RideDatabaseHandle {
    /// Resolves the saved device in SQLite and imports old platform defaults by policy.
    /// Existing SQLite values win; legacy values are only used to fill missing state.
    pub fn resolve_remembered_device(
        &self,
        requested_platform_identifier: Option<String>,
        legacy_platform_identifier: Option<String>,
        legacy_display_name: Option<String>,
        updated_at_milliseconds: u64,
    ) -> Result<MobileRememberedDeviceDto, MobileRideDatabaseError> {
        let stored = self.selected_device()?;
        let (identifier, migrated_selection) = match stored {
            Some(identifier) => (Some(identifier), false),
            None => {
                let normalized = legacy_platform_identifier
                    .as_deref()
                    .map(str::trim)
                    .filter(|identifier| !identifier.is_empty())
                    .map(str::to_owned);
                if let Some(identifier) = &normalized {
                    self.remember_selected_device(
                        identifier.clone(),
                        legacy_display_name.clone(),
                        updated_at_milliseconds,
                    )?;
                }
                (normalized, legacy_platform_identifier.is_some())
            }
        };

        let legacy_name_matches = legacy_platform_identifier
            .as_deref()
            .map(str::trim)
            .filter(|candidate| !candidate.is_empty())
            .is_some_and(|candidate| {
                requested_platform_identifier.is_some() || identifier.as_deref() == Some(candidate)
            });
        let legacy_display_name = legacy_display_name.filter(|_| legacy_name_matches);
        let mut migrated_name = false;
        let name_identifier = requested_platform_identifier
            .as_ref()
            .or(identifier.as_ref());
        let display_name = if let Some(identifier) = name_identifier {
            match self.device_name(identifier.clone())? {
                Some(name) => {
                    migrated_name = legacy_display_name.is_some();
                    Some(name)
                }
                None => {
                    if let Some(name) = legacy_display_name {
                        let migrated = self.migrate_device_name(
                            identifier.clone(),
                            name,
                            updated_at_milliseconds,
                        )?;
                        migrated_name = true;
                        migrated
                    } else {
                        None
                    }
                }
            }
        } else {
            None
        };

        Ok(MobileRememberedDeviceDto {
            platform_identifier: identifier,
            display_name,
            migrated_selection,
            migrated_name,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use std::time::{SystemTime, UNIX_EPOCH};

    static DATABASE_TEST_LOCK: Mutex<()> = Mutex::new(());

    fn database() -> (std::sync::Arc<RideDatabaseHandle>, std::path::PathBuf) {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock")
            .as_nanos();
        let path = std::env::temp_dir().join(format!("cutout-remembered-{nonce}.sqlite"));
        let handle = crate::open_ride_database(path.to_string_lossy().into_owned())
            .expect("open isolated test database");
        (handle, path)
    }

    #[test]
    fn migrates_trimmed_legacy_identity_and_name_then_prefers_database() {
        let _guard = DATABASE_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (database, path) = database();
        let migrated = database
            .resolve_remembered_device(
                None,
                Some("  board-a  ".to_owned()),
                Some("Trail Board".to_owned()),
                1_000,
            )
            .expect("migrate legacy selection");
        assert_eq!(migrated.platform_identifier.as_deref(), Some("board-a"));
        assert_eq!(migrated.display_name.as_deref(), Some("Trail Board"));
        assert!(migrated.migrated_selection);
        assert!(migrated.migrated_name);

        let ignored_legacy = database
            .resolve_remembered_device(
                None,
                Some("board-b".to_owned()),
                Some("Other".to_owned()),
                2_000,
            )
            .expect("read database selection");
        assert_eq!(
            ignored_legacy.platform_identifier.as_deref(),
            Some("board-a")
        );
        assert_eq!(ignored_legacy.display_name.as_deref(), Some("Trail Board"));
        assert!(ignored_legacy.migrated_selection);
        assert!(ignored_legacy.migrated_name);
        database
            .clear_selected_device()
            .expect("clear test selection");
        database
            .remember_selected_device("board-a".to_owned(), None, 1_000)
            .expect("save selected device");
        let resolved = database
            .resolve_remembered_device(
                Some("board-b".to_owned()),
                None,
                Some("Second Board".to_owned()),
                2_000,
            )
            .expect("migrate requested display name");
        assert_eq!(resolved.platform_identifier.as_deref(), Some("board-a"));
        assert_eq!(resolved.display_name.as_deref(), Some("Second Board"));
        assert_eq!(
            database
                .selected_device()
                .expect("read selection")
                .as_deref(),
            Some("board-a")
        );

        database
            .clear_selected_device()
            .expect("clear test selection");
        database
            .remember_selected_device("board-b".to_owned(), None, 3_000)
            .expect("select replacement device");
        let mismatched_legacy = database
            .resolve_remembered_device(
                None,
                Some("board-a".to_owned()),
                Some("Nickname for A".to_owned()),
                4_000,
            )
            .expect("ignore mismatched legacy nickname");
        assert_eq!(
            mismatched_legacy.platform_identifier.as_deref(),
            Some("board-b")
        );
        assert_eq!(mismatched_legacy.display_name, None);
        assert!(!mismatched_legacy.migrated_name);
        let _ = std::fs::remove_file(path);
    }
}
