//! Rust-owned per-vehicle accessory selection and durable collection.

use cutout_application::lighting::{accessory::AccessoryRecord, store::AccessoryStore};
use cutout_core::RgbLightingProfileKind;
use serde::Deserialize;
#[cfg(test)]
use serde::Serialize;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::{
    MobileMelkLightingRestoreStateDto, MobileRgbLightingAccessoryRecord,
    MobileRgbLightingEnsureReceipt, MobileRgbLightingIdentifierPolicy,
    MobileRgbLightingRecordError, MobileRgbLightingStorageReceipt,
    storage::{same_identifier, validate_identifier},
};

/// An opted-in request for one compatible accessory; it is not device-state evidence.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileRgbLightingRestoreCandidate {
    /// Stored platform-scoped identity that must match the connected accessory.
    pub platform_identifier: String,
    /// Last saved user intent to replay.
    pub requested_state: MobileMelkLightingRestoreStateDto,
}

#[cfg(test)]
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WireStore {
    version: u8,
    entries: Vec<WireEntry>,
    adopt_legacy: bool,
}

#[cfg(test)]
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WireEntry {
    record: Vec<u8>,
    fingerprint: Option<String>,
    #[serde(default)]
    retired: bool,
}

#[derive(Deserialize)]
struct WireStoreHeader {
    #[serde(default)]
    adopt_legacy: bool,
}

#[derive(Debug, Default)]
struct StoreSession {
    selected_vehicle: Option<String>,
    active_record: Option<Arc<AccessoryRecord>>,
    load_error: Option<String>,
    may_adopt_legacy: bool,
}

/// Accessories retained across vehicle changes and app restarts.
#[derive(Debug, uniffi::Object)]
pub struct MobileRgbLightingAccessoryStore {
    inner: AccessoryStore,
    session: Mutex<StoreSession>,
}

impl MobileRgbLightingAccessoryStore {
    pub(super) fn empty(load_error: Option<String>) -> Arc<Self> {
        Arc::new(Self {
            inner: AccessoryStore::new(
                super::mobile_melk_lighting_profile_version(),
                super::mobile_melk_lighting_capabilities_fingerprint(),
            ),
            session: Mutex::new(StoreSession {
                load_error,
                ..StoreSession::default()
            }),
        })
    }

    fn lock_session(&self) -> MutexGuard<'_, StoreSession> {
        self.session.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn set_load_error(&self, message: String) {
        self.lock_session().load_error = Some(message);
    }

    pub(super) fn import_legacy_with_active(
        &self,
        record: Arc<AccessoryRecord>,
        fingerprint: Option<String>,
    ) {
        let mut session = self.lock_session();
        let may_adopt = record.vehicle_identifier().is_none();
        self.inner.import_legacy(Arc::clone(&record), fingerprint);
        session.active_record = Some(record);
        session.may_adopt_legacy = may_adopt;
        session.load_error = None;
    }
}

#[uniffi::export]
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI methods require owned boundary inputs"
)]
impl MobileRgbLightingAccessoryStore {
    /// Creates an empty collection.
    #[uniffi::constructor]
    #[must_use]
    pub fn new() -> Arc<Self> {
        Self::empty(None)
    }

    /// Loads a versioned collection, rejecting invalid or duplicate identities.
    ///
    /// # Errors
    /// Returns a record error for malformed or unsupported persisted data.
    #[uniffi::constructor]
    pub fn decode(bytes: Vec<u8>) -> Result<Arc<Self>, MobileRgbLightingRecordError> {
        let adopt_legacy = serde_json::from_slice::<WireStoreHeader>(&bytes)
            .is_ok_and(|header| header.adopt_legacy);
        Ok(Arc::new(Self {
            inner: AccessoryStore::decode(
                &bytes,
                super::mobile_melk_lighting_profile_version(),
                super::mobile_melk_lighting_capabilities_fingerprint(),
            )
            .map_err(MobileRgbLightingRecordError::from)?,
            session: Mutex::new(StoreSession {
                may_adopt_legacy: adopt_legacy,
                ..StoreSession::default()
            }),
        }))
    }

    /// Loads the durable collection, falling back to an empty collection when storage is absent
    /// or unreadable. Keeping this recovery policy here prevents platform clients from deciding
    /// whether corrupt product state should be discarded.
    #[uniffi::constructor]
    #[must_use]
    pub fn load(bytes: Option<Vec<u8>>) -> Arc<Self> {
        match bytes {
            None => Self::new(),
            Some(bytes) => {
                Self::decode(bytes).unwrap_or_else(|error| Self::empty(Some(error.to_string())))
            }
        }
    }

    /// Report the original decoding failure without requiring a second decode or a platform fallback.
    #[must_use]
    pub fn load_error_message(&self) -> Option<String> {
        self.lock_session().load_error.clone()
    }

    /// Returns the currently selected vehicle identifier owned by this store.
    #[must_use]
    pub fn selected_vehicle(&self) -> Option<String> {
        self.lock_session().selected_vehicle.clone()
    }

    /// Returns the currently selected accessory record owned by this store.
    #[must_use]
    pub fn active_record(&self) -> Option<Arc<MobileRgbLightingAccessoryRecord>> {
        self.lock_session()
            .active_record
            .clone()
            .map(|record| Arc::new(MobileRgbLightingAccessoryRecord::from_application(record)))
    }

    /// Switches the active vehicle, adopts an unassigned legacy accessory once, and returns the
    /// storage receipt to execute.
    #[must_use]
    pub fn switch_vehicle(
        &self,
        vehicle_identifier: Option<String>,
    ) -> MobileRgbLightingStorageReceipt {
        let mut session = self.lock_session();
        let before = if vehicle_identifier.is_some() && session.may_adopt_legacy {
            self.inner.encode().ok()
        } else {
            None
        };
        match self.inner.select_vehicle(vehicle_identifier.as_deref()) {
            Ok(selected) => {
                session.selected_vehicle = vehicle_identifier;
                session.active_record = selected;
                session.load_error = None;
                if before.is_some() {
                    let after = self.inner.encode().ok();
                    session.may_adopt_legacy = false;
                    if after.is_some() && before != after {
                        return MobileRgbLightingStorageReceipt {
                            store_bytes_to_write: after,
                            remove_legacy_record_keys: true,
                            remove_legacy_restore_keys: false,
                        };
                    }
                }
                MobileRgbLightingStorageReceipt::default()
            }
            Err(error) => {
                session.selected_vehicle = vehicle_identifier;
                session.active_record = None;
                session.load_error = Some(MobileRgbLightingRecordError::from(error).to_string());
                MobileRgbLightingStorageReceipt::default()
            }
        }
    }

    /// Ensures a persisted record for the connected accessory identity, backfilling missing
    /// capability fingerprint evidence without replacing a present stale fingerprint.
    #[must_use]
    pub fn ensure_record(
        &self,
        platform_identifier: String,
        identifier_policy: MobileRgbLightingIdentifierPolicy,
    ) -> MobileRgbLightingEnsureReceipt {
        let Some(canonical_id) = validate_identifier(&platform_identifier, identifier_policy)
        else {
            return MobileRgbLightingEnsureReceipt::default();
        };

        let mut session = self.lock_session();
        if let Some(existing) = session.active_record.as_ref() {
            let existing_id = existing.platform_identifier();
            if same_identifier(&existing_id, &canonical_id) {
                let needs_backfill = existing.profile() == RgbLightingProfileKind::MelkOc21
                    && existing.profile_version() == super::mobile_melk_lighting_profile_version()
                    && self.inner.fingerprint(&existing_id).is_none();
                if needs_backfill {
                    self.inner.backfill_fingerprint(
                        &existing_id,
                        super::mobile_melk_lighting_capabilities_fingerprint(),
                    );
                    return match self.inner.encode() {
                        Ok(bytes) => {
                            session.load_error = None;
                            MobileRgbLightingEnsureReceipt {
                                created: false,
                                storage: MobileRgbLightingStorageReceipt {
                                    store_bytes_to_write: Some(bytes),
                                    remove_legacy_record_keys: true,
                                    remove_legacy_restore_keys: false,
                                },
                                error_message: None,
                            }
                        }
                        Err(error) => {
                            let message = MobileRgbLightingRecordError::from(error).to_string();
                            session.load_error = Some(message.clone());
                            MobileRgbLightingEnsureReceipt {
                                created: false,
                                storage: MobileRgbLightingStorageReceipt::default(),
                                error_message: Some(message),
                            }
                        }
                    };
                }
                return MobileRgbLightingEnsureReceipt::default();
            }
        }

        match self.inner.pair(
            canonical_id,
            session.selected_vehicle.as_deref(),
            super::mobile_melk_lighting_capabilities_fingerprint(),
        ) {
            Ok(record) => {
                session.active_record = Some(record);
                session.may_adopt_legacy = false;
                match self.inner.encode() {
                    Ok(bytes) => {
                        session.load_error = None;
                        MobileRgbLightingEnsureReceipt {
                            created: true,
                            storage: MobileRgbLightingStorageReceipt {
                                store_bytes_to_write: Some(bytes),
                                remove_legacy_record_keys: true,
                                remove_legacy_restore_keys: false,
                            },
                            error_message: None,
                        }
                    }
                    Err(error) => {
                        let message = MobileRgbLightingRecordError::from(error).to_string();
                        session.load_error = Some(message.clone());
                        MobileRgbLightingEnsureReceipt {
                            created: true,
                            storage: MobileRgbLightingStorageReceipt::default(),
                            error_message: Some(message),
                        }
                    }
                }
            }
            Err(error) => {
                let message = MobileRgbLightingRecordError::from(error).to_string();
                session.load_error = Some(message.clone());
                MobileRgbLightingEnsureReceipt {
                    created: false,
                    storage: MobileRgbLightingStorageReceipt::default(),
                    error_message: Some(message),
                }
            }
        }
    }

    /// Checks profile and capability evidence for the currently selected accessory.
    #[must_use]
    pub fn is_selected_compatible_with_current_profile(&self) -> bool {
        self.lock_session()
            .active_record
            .as_ref()
            .is_some_and(|record| self.inner.is_compatible(&record.platform_identifier()))
    }

    /// Returns opted-in saved intent for the currently selected accessory when compatible.
    #[must_use]
    pub fn selected_restore_candidate(&self) -> Option<MobileRgbLightingRestoreCandidate> {
        let identifier = self
            .lock_session()
            .active_record
            .as_ref()?
            .platform_identifier();
        self.restore_candidate(identifier)
    }

    /// Removes the currently selected accessory and emits a full cleanup receipt.
    #[must_use]
    pub fn forget_selected(&self) -> MobileRgbLightingStorageReceipt {
        let mut session = self.lock_session();
        if let Some(record) = session.active_record.take() {
            self.inner.forget(&record.platform_identifier());
        }
        match self.inner.encode() {
            Ok(bytes) => {
                session.load_error = None;
                MobileRgbLightingStorageReceipt {
                    store_bytes_to_write: Some(bytes),
                    remove_legacy_record_keys: true,
                    remove_legacy_restore_keys: true,
                }
            }
            Err(error) => {
                session.load_error = Some(MobileRgbLightingRecordError::from(error).to_string());
                MobileRgbLightingStorageReceipt::default()
            }
        }
    }

    /// Encodes every accessory and its profile fingerprint atomically.
    ///
    /// # Errors
    /// Returns a record error when serialization fails.
    pub fn encode(&self) -> Result<Vec<u8>, MobileRgbLightingRecordError> {
        self.inner.encode().map_err(Into::into)
    }

    /// Imports the previous single-accessory format once.
    pub fn import_legacy(
        &self,
        record: Arc<MobileRgbLightingAccessoryRecord>,
        fingerprint: Option<String>,
    ) {
        let may_adopt = record.inner.vehicle_identifier().is_none();
        self.inner
            .import_legacy(Arc::clone(&record.inner), fingerprint);
        if may_adopt {
            self.lock_session().may_adopt_legacy = true;
        }
    }

    /// Chooses the accessory saved for this vehicle. A legacy unassigned accessory is adopted once.
    ///
    /// # Errors
    /// Returns a record error for an invalid vehicle identifier.
    pub fn select_vehicle(
        &self,
        vehicle_identifier: Option<String>,
    ) -> Result<Option<Arc<MobileRgbLightingAccessoryRecord>>, MobileRgbLightingRecordError> {
        let mut session = self.lock_session();
        let selected = self
            .inner
            .select_vehicle(vehicle_identifier.as_deref())
            .map_err(MobileRgbLightingRecordError::from)?;
        session.selected_vehicle = vehicle_identifier;
        session.active_record.clone_from(&selected);
        session.load_error = None;
        Ok(selected
            .map(|record| Arc::new(MobileRgbLightingAccessoryRecord::from_application(record))))
    }

    /// Saves a verified accessory against the current vehicle, retaining its settings.
    ///
    /// # Errors
    /// Returns a record error for invalid identifiers or a full collection.
    pub fn pair(
        &self,
        platform_identifier: String,
        vehicle_identifier: Option<String>,
        fingerprint: String,
    ) -> Result<Arc<MobileRgbLightingAccessoryRecord>, MobileRgbLightingRecordError> {
        let record = self
            .inner
            .pair(
                platform_identifier,
                vehicle_identifier.as_deref(),
                fingerprint,
            )
            .map_err(MobileRgbLightingRecordError::from)?;
        self.lock_session().may_adopt_legacy = false;
        Ok(Arc::new(
            MobileRgbLightingAccessoryRecord::from_application(record),
        ))
    }

    /// Returns the saved capability fingerprint for one accessory.
    #[must_use]
    pub fn fingerprint(&self, platform_identifier: String) -> Option<String> {
        self.inner.fingerprint(&platform_identifier)
    }

    /// Checks persisted profile and capability evidence for this accessory identity.
    #[must_use]
    pub fn is_compatible_with_current_profile(&self, platform_identifier: String) -> bool {
        self.inner.is_compatible(&platform_identifier)
    }

    /// Returns opted-in saved intent only for a valid identity and compatible profile.
    ///
    /// Confirmation is independent: replay never upgrades a request to a device acknowledgement.
    #[must_use]
    pub fn restore_candidate(
        &self,
        platform_identifier: String,
    ) -> Option<MobileRgbLightingRestoreCandidate> {
        let candidate = self.inner.restore_candidate(&platform_identifier)?;
        Some(MobileRgbLightingRestoreCandidate {
            platform_identifier: candidate.platform_identifier,
            requested_state: candidate.requested_state.into(),
        })
    }

    /// Backfills the fingerprint for an old record without replacing present evidence.
    pub fn backfill_fingerprint(&self, platform_identifier: String, fingerprint: String) {
        self.inner
            .backfill_fingerprint(&platform_identifier, fingerprint);
    }

    /// Removes only the selected accessory; other vehicles keep their settings.
    pub fn forget(&self, platform_identifier: String) {
        let mut session = self.lock_session();
        self.inner.forget(&platform_identifier);
        if session.active_record.as_ref().is_some_and(|record| {
            same_identifier(&record.platform_identifier(), &platform_identifier)
        }) {
            session.active_record = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MobileRgbLightingProfileKindDto;
    const A: &str = "11111111-1111-1111-1111-111111111111";
    const B: &str = "22222222-2222-2222-2222-222222222222";

    #[test]
    fn pairing_the_same_uuid_in_another_case_preserves_saved_settings() {
        let identifier = "aabbccdd-1111-2222-3333-444444444444";
        let store = MobileRgbLightingAccessoryStore::new();
        let record = store
            .pair(identifier.into(), Some("aero".into()), "fingerprint".into())
            .unwrap();
        record.set_alias(Some("aero lights".into())).unwrap();
        record.set_restore_enabled(true);
        let reopened = MobileRgbLightingAccessoryStore::decode(store.encode().unwrap()).unwrap();
        let paired = reopened
            .pair(
                identifier.to_uppercase(),
                Some("aero".into()),
                "fingerprint".into(),
            )
            .unwrap();
        assert_eq!(paired.alias().as_deref(), Some("aero lights"));
        assert!(paired.restore_enabled());
    }

    #[test]
    fn durable_load_uses_one_rust_owned_empty_fallback_for_missing_and_corrupt_bytes() {
        let absent = MobileRgbLightingAccessoryStore::load(None);
        assert_eq!(absent.load_error_message(), None);
        assert!(absent.select_vehicle(None).unwrap().is_none());

        let corrupt = MobileRgbLightingAccessoryStore::load(Some(vec![0xff, 0x00]));
        assert!(corrupt.load_error_message().is_some());
        assert!(corrupt.select_vehicle(None).unwrap().is_none());

        let populated = MobileRgbLightingAccessoryStore::new();
        populated
            .pair(A.into(), None, "fingerprint".into())
            .unwrap();
        let reopened = MobileRgbLightingAccessoryStore::load(Some(populated.encode().unwrap()));
        assert_eq!(reopened.load_error_message(), None);
        assert_eq!(
            reopened
                .select_vehicle(None)
                .unwrap()
                .unwrap()
                .platform_identifier(),
            A
        );
    }

    #[test]
    fn saved_accessory_operations_match_uuid_identity_across_case() {
        let identifier = "aabbccdd-1111-2222-3333-444444444444";
        let store = MobileRgbLightingAccessoryStore::new();
        let record = MobileRgbLightingAccessoryRecord::new(
            identifier.into(),
            MobileRgbLightingProfileKindDto::MelkOc21,
            1,
        )
        .unwrap();
        store.import_legacy(record, None);
        store.backfill_fingerprint(identifier.to_uppercase(), "fingerprint".into());
        assert_eq!(
            store.fingerprint(identifier.to_uppercase()).as_deref(),
            Some("fingerprint")
        );
        store.forget(identifier.to_uppercase());
        assert!(store.select_vehicle(None).unwrap().is_none());
    }

    #[test]
    fn decoding_rejects_duplicate_uuid_identities_in_different_cases() {
        let identifier = "aabbccdd-1111-2222-3333-444444444444";
        let entries = [identifier.to_owned(), identifier.to_uppercase()]
            .into_iter()
            .map(|id| WireEntry {
                record: MobileRgbLightingAccessoryRecord::new(
                    id,
                    MobileRgbLightingProfileKindDto::MelkOc21,
                    1,
                )
                .unwrap()
                .encode()
                .unwrap(),
                fingerprint: None,
                retired: false,
            })
            .collect();
        let bytes = serde_json::to_vec(&WireStore {
            version: 1,
            entries,
            adopt_legacy: false,
        })
        .unwrap();
        assert!(matches!(
            MobileRgbLightingAccessoryStore::decode(bytes),
            Err(MobileRgbLightingRecordError::InvalidEncoding)
        ));
    }

    #[test]
    fn opaque_platform_ids_restore_by_exact_identity_after_restart() {
        use super::super::MobileMelkLightingRestoreStateDto;

        let fingerprint = super::super::mobile_melk_lighting_capabilities_fingerprint();
        let state = MobileMelkLightingRestoreStateDto {
            power_on: true,
            red: 12,
            green: 34,
            blue: 56,
            brightness: 78,
            playback: None,
        };

        for identifier in ["AA:BB:CC:DD:EE:FF", "android-local-device-7"] {
            let store = MobileRgbLightingAccessoryStore::new();
            let record = store
                .pair(identifier.into(), None, fingerprint.clone())
                .unwrap();
            record.set_requested_state(Some(state)).unwrap();
            record.set_restore_enabled(true);

            let reopened =
                MobileRgbLightingAccessoryStore::decode(store.encode().unwrap()).unwrap();
            assert!(reopened.is_compatible_with_current_profile(identifier.into()));
            let candidate = reopened.restore_candidate(identifier.into()).unwrap();
            assert_eq!(candidate.platform_identifier, identifier);
            assert_eq!(candidate.requested_state, state);
            if identifier != identifier.to_lowercase() {
                assert!(
                    reopened
                        .restore_candidate(identifier.to_lowercase())
                        .is_none()
                );
            }

            reopened.forget(identifier.into());
            assert!(!reopened.is_compatible_with_current_profile(identifier.into()));
            assert!(reopened.restore_candidate(identifier.into()).is_none());
        }
    }

    #[test]
    fn duplicate_opaque_ids_are_exact_while_uuid_ids_remain_case_insensitive() {
        let exact_duplicate = ["AA:BB:CC:DD:EE:FF", "AA:BB:CC:DD:EE:FF"]
            .map(str::to_owned)
            .into_iter()
            .map(|id| WireEntry {
                record: MobileRgbLightingAccessoryRecord::new(
                    id,
                    MobileRgbLightingProfileKindDto::MelkOc21,
                    1,
                )
                .unwrap()
                .encode()
                .unwrap(),
                fingerprint: None,
                retired: false,
            })
            .collect();
        let bytes = serde_json::to_vec(&WireStore {
            version: 1,
            entries: exact_duplicate,
            adopt_legacy: false,
        })
        .unwrap();
        assert!(matches!(
            MobileRgbLightingAccessoryStore::decode(bytes),
            Err(MobileRgbLightingRecordError::InvalidEncoding)
        ));

        let case_variants = ["AA:BB:CC:DD:EE:FF", "aa:bb:cc:dd:ee:ff"]
            .map(str::to_owned)
            .into_iter()
            .map(|id| WireEntry {
                record: MobileRgbLightingAccessoryRecord::new(
                    id,
                    MobileRgbLightingProfileKindDto::MelkOc21,
                    1,
                )
                .unwrap()
                .encode()
                .unwrap(),
                fingerprint: None,
                retired: false,
            })
            .collect();
        let bytes = serde_json::to_vec(&WireStore {
            version: 1,
            entries: case_variants,
            adopt_legacy: false,
        })
        .unwrap();
        assert!(MobileRgbLightingAccessoryStore::decode(bytes).is_ok());
    }

    #[test]
    fn restore_requires_valid_same_profile_identity_and_preserves_evidence() {
        use super::super::{
            MobileMelkLightingRestoreStateDto, MobileRgbLightingConfirmationStateDto,
        };
        let store = MobileRgbLightingAccessoryStore::new();
        let record = store
            .pair(
                A.into(),
                Some("aero".into()),
                super::super::mobile_melk_lighting_capabilities_fingerprint(),
            )
            .unwrap();
        let requested = MobileMelkLightingRestoreStateDto {
            power_on: true,
            red: 1,
            green: 2,
            blue: 3,
            brightness: 42,
            playback: None,
        };
        assert!(store.restore_candidate(A.into()).is_none());
        record.set_requested_state(Some(requested)).unwrap();
        assert!(store.restore_candidate(A.into()).is_none());
        record.set_restore_enabled(true);
        let restored = MobileRgbLightingAccessoryStore::decode(store.encode().unwrap()).unwrap();
        let candidate = restored.restore_candidate(A.into()).unwrap();
        assert_eq!(candidate.platform_identifier, A);
        assert_eq!(candidate.requested_state, requested);
        assert!(restored.restore_candidate(B.into()).is_none());
        assert!(!restored.is_compatible_with_current_profile(B.into()));
        assert_eq!(
            record.confirmation(),
            MobileRgbLightingConfirmationStateDto::Unknown
        );
        assert!(record.confirmed_state().is_none());

        let stale = MobileRgbLightingAccessoryStore::new();
        stale.import_legacy(Arc::clone(&record), Some("old-fingerprint".into()));
        assert!(stale.restore_candidate(A.into()).is_none());
        assert!(!stale.is_compatible_with_current_profile(A.into()));
        let missing = MobileRgbLightingAccessoryStore::new();
        missing.import_legacy(record, None);
        assert!(missing.restore_candidate(A.into()).is_none());

        let opaque = MobileRgbLightingAccessoryStore::new();
        let opaque_record = MobileRgbLightingAccessoryRecord::new(
            "not-a-bluetooth-id".into(),
            MobileRgbLightingProfileKindDto::MelkOc21,
            1,
        )
        .unwrap();
        opaque_record.set_restore_enabled(true);
        opaque_record.set_requested_state(Some(requested)).unwrap();
        opaque.import_legacy(
            opaque_record,
            Some(super::super::mobile_melk_lighting_capabilities_fingerprint()),
        );
        assert!(opaque.is_compatible_with_current_profile("not-a-bluetooth-id".into()));
        assert!(
            opaque
                .restore_candidate("not-a-bluetooth-id".into())
                .is_some()
        );
    }

    #[test]
    fn vehicle_switch_and_restart_recall_each_accessory_and_alias() {
        let store = MobileRgbLightingAccessoryStore::new();
        let aero = store
            .pair(A.into(), Some("aero".into()), "fingerprint".into())
            .unwrap();
        aero.set_alias(Some("aero lights".into())).unwrap();
        let pev = store
            .pair(B.into(), Some("pev".into()), "fingerprint".into())
            .unwrap();
        pev.set_restore_enabled(true);
        let restored = MobileRgbLightingAccessoryStore::decode(store.encode().unwrap()).unwrap();
        assert_eq!(
            restored
                .select_vehicle(Some("aero".into()))
                .unwrap()
                .unwrap()
                .alias()
                .as_deref(),
            Some("aero lights")
        );
        assert!(
            restored
                .select_vehicle(Some("pev".into()))
                .unwrap()
                .unwrap()
                .restore_enabled()
        );
        assert!(
            restored
                .select_vehicle(Some("other".into()))
                .unwrap()
                .is_none()
        );
        assert!(restored.select_vehicle(None).unwrap().is_none());
        restored.forget(A.into());
        assert!(
            restored
                .select_vehicle(Some("aero".into()))
                .unwrap()
                .is_none()
        );
        assert!(
            restored
                .select_vehicle(Some("pev".into()))
                .unwrap()
                .is_some()
        );
    }

    #[test]
    fn legacy_accessory_is_associated_once_and_preserves_its_alias() {
        let store = MobileRgbLightingAccessoryStore::new();
        let record = MobileRgbLightingAccessoryRecord::new(
            A.into(),
            MobileRgbLightingProfileKindDto::MelkOc21,
            1,
        )
        .unwrap();
        record.set_alias(Some("aero lights".into())).unwrap();
        store.import_legacy(record, None);
        let selected = store.select_vehicle(Some("aero".into())).unwrap().unwrap();
        assert_eq!(selected.vehicle_identifier().as_deref(), Some("aero"));
        assert!(
            store
                .select_vehicle(Some("other".into()))
                .unwrap()
                .is_none()
        );
        assert_eq!(selected.alias().as_deref(), Some("aero lights"));
    }
    #[test]
    fn replacing_and_forgetting_lights_does_not_restore_an_old_vehicle_binding() {
        let store = MobileRgbLightingAccessoryStore::new();
        store
            .pair(A.into(), Some("aero".into()), "fingerprint".into())
            .unwrap();
        store
            .pair(B.into(), Some("aero".into()), "fingerprint".into())
            .unwrap();
        store.forget(B.into());
        assert!(store.select_vehicle(Some("aero".into())).unwrap().is_none());
    }

    #[test]
    fn replaced_vehicle_lights_do_not_become_standalone_after_restart() {
        let store = MobileRgbLightingAccessoryStore::new();
        let old = store
            .pair(A.into(), Some("aero".into()), "fingerprint".into())
            .unwrap();
        old.set_alias(Some("old aero lights".into())).unwrap();
        store
            .pair(B.into(), Some("aero".into()), "fingerprint".into())
            .unwrap();
        let reopened = MobileRgbLightingAccessoryStore::decode(store.encode().unwrap()).unwrap();
        assert!(reopened.select_vehicle(None).unwrap().is_none());
        reopened.forget(B.into());
        assert!(
            reopened
                .select_vehicle(Some("aero".into()))
                .unwrap()
                .is_none()
        );
        assert!(reopened.select_vehicle(None).unwrap().is_none());
        let paired_again = reopened
            .pair(A.into(), Some("aero".into()), "fingerprint".into())
            .unwrap();
        assert_eq!(paired_again.alias().as_deref(), Some("old aero lights"));
        assert!(reopened.select_vehicle(None).unwrap().is_none());
        reopened.pair(B.into(), None, "fingerprint".into()).unwrap();
        assert_eq!(reopened.load_error_message(), None);
        assert_eq!(
            reopened
                .select_vehicle(None)
                .unwrap()
                .unwrap()
                .platform_identifier(),
            B
        );
        assert_eq!(reopened.load_error_message(), None);
        assert_eq!(
            reopened
                .select_vehicle(Some("aero".into()))
                .unwrap()
                .unwrap()
                .platform_identifier(),
            A
        );
    }
}
