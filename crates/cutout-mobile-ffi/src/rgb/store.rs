//! Rust-owned per-vehicle accessory selection and durable collection.

#[cfg(test)]
use super::MobileRgbLightingProfileKindDto;
use cutout_application::lighting::store::AccessoryStore;
#[cfg(test)]
use serde::{Deserialize, Serialize};
use std::sync::Arc;

use super::{
    MobileMelkLightingRestoreStateDto, MobileRgbLightingAccessoryRecord,
    MobileRgbLightingRecordError,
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

/// Accessories retained across vehicle changes and app restarts.
#[derive(Debug, uniffi::Object)]
pub struct MobileRgbLightingAccessoryStore {
    inner: AccessoryStore,
    load_error: Option<MobileRgbLightingRecordError>,
}

impl MobileRgbLightingAccessoryStore {
    fn empty(load_error: Option<MobileRgbLightingRecordError>) -> Arc<Self> {
        Arc::new(Self {
            load_error,
            inner: AccessoryStore::new(
                super::mobile_melk_lighting_profile_version(),
                super::mobile_melk_lighting_capabilities_fingerprint(),
            ),
        })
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
        Ok(Arc::new(Self {
            load_error: None,
            inner: AccessoryStore::decode(
                &bytes,
                super::mobile_melk_lighting_profile_version(),
                super::mobile_melk_lighting_capabilities_fingerprint(),
            )
            .map_err(MobileRgbLightingRecordError::from)?,
        }))
    }

    /// Loads the durable collection, falling back to an empty collection when storage is absent
    /// or unreadable. Keeping this recovery policy here prevents platform clients from deciding
    /// whether corrupt product state should be discarded.
    #[uniffi::constructor]
    pub fn load(bytes: Option<Vec<u8>>) -> Arc<Self> {
        match bytes {
            None => Self::new(),
            Some(bytes) => Self::decode(bytes).unwrap_or_else(|error| Self::empty(Some(error))),
        }
    }

    /// Report the original decoding failure without requiring a second decode or a platform fallback.
    #[must_use]
    pub fn load_error_message(&self) -> Option<String> {
        self.load_error.map(|error| error.to_string())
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
        self.inner
            .import_legacy(Arc::clone(&record.inner), fingerprint);
    }

    /// Chooses the accessory saved for this vehicle. A legacy unassigned accessory is adopted once.
    ///
    /// # Errors
    /// Returns a record error for an invalid vehicle identifier.
    pub fn select_vehicle(
        &self,
        vehicle_identifier: Option<String>,
    ) -> Result<Option<Arc<MobileRgbLightingAccessoryRecord>>, MobileRgbLightingRecordError> {
        Ok(self
            .inner
            .select_vehicle(vehicle_identifier.as_deref())
            .map_err(MobileRgbLightingRecordError::from)?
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
        self.inner.forget(&platform_identifier);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
